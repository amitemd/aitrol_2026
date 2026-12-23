//! Cola persistente para las importaciones de catálogo.
use std::{
    env,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    thread,
    time::Duration,
};

use serde_json::{Value, json};

use crate::{
    modulos::panel::infraestructura::Cuenta,
    nativo,
    persistencia::{Conexion, Consulta},
};

use super::{
    Clase,
    apertura::{Error, Seleccion},
    archivo, datos, identificador, permiso, uuid_valido,
};

const COLA: &str = "aitrol-rust-importaciones";
const MAX_INTENTOS: u64 = 3;

fn error(mensaje: &str) -> mysql::Error {
    mysql::Error::IoError(io::Error::other(mensaje))
}

fn ahora(db: &mut Conexion) -> mysql::Result<u64> {
    let sql = db.sql(
        "SELECT UNIX_TIMESTAMP()",
        "SELECT CAST(EXTRACT(EPOCH FROM CURRENT_TIMESTAMP) AS BIGINT)",
    );
    db.exec_first(sql, ())?
        .ok_or_else(|| error("No se pudo obtener la hora de la cola."))
}

fn clase_texto(clase: Clase) -> &'static str {
    match clase {
        Clase::Productos => "productos",
        Clase::Personas => "personas",
    }
}

fn ruta(raiz: &Path, clase: Clase, id: &str, excel: bool, legado: bool) -> PathBuf {
    let directorio = if legado {
        raiz.join(format!("importaciones-{}", clase_texto(clase)))
    } else {
        raiz.join("importaciones-rust").join(clase_texto(clase))
    };
    directorio.join(format!("{id}.{}", if excel { "xlsx" } else { "csv" }))
}

pub(super) fn registrar(
    db: &mut Conexion,
    clase: Clase,
    id: &str,
    legado: bool,
) -> mysql::Result<()> {
    let tiempo = ahora(db)?;
    let payload = json!({"clase":clase_texto(clase),"importacion":id,"legado":legado}).to_string();
    db.exec_drop("INSERT INTO jobs (queue,payload,attempts,reserved_at,available_at,created_at) VALUES (?,?,0,NULL,?,?)",
        (COLA, payload, tiempo, tiempo))
}

pub(super) fn registrar_confirmacion(
    db: &mut Conexion,
    raiz: &Path,
    id: &str,
) -> mysql::Result<()> {
    let pendientes: Vec<(u64, String)> =
        db.exec("SELECT id,payload FROM jobs WHERE queue=?", (COLA,))?;
    for (job, payload) in pendientes {
        if Trabajo::leer(job, payload)
            .is_some_and(|t| t.clase == Clase::Productos && t.importacion == id)
        {
            retirar(db, job)?;
        }
    }
    let legado = [true, false].into_iter().any(|excel| {
        ruta(raiz, Clase::Productos, id, excel, true)
            .symlink_metadata()
            .is_ok_and(|m| m.is_file())
    });
    registrar(db, Clase::Productos, id, legado)
}

pub(super) fn guardar_y_encolar(
    db: &mut Conexion,
    raiz: &Path,
    clase: Clase,
    ambito: u64,
    usuario: u64,
    id: &str,
    nombre: &str,
    excel: bool,
    bytes: &[u8],
) -> mysql::Result<()> {
    if !uuid_valido(id)
        || bytes.is_empty()
        || bytes.len() > clase.limite()
        || raiz.as_os_str().is_empty()
    {
        return Err(error("Archivo de importación inválido."));
    }
    let archivo = ruta(raiz, clase, id, excel, false);
    fs::create_dir_all(
        archivo
            .parent()
            .ok_or_else(|| error("Sin directorio de importaciones."))?,
    )?;
    let mut opciones = OpenOptions::new();
    opciones.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opciones.mode(0o600);
    }
    let mut f = opciones.open(&archivo)?;
    let guardado = (|| -> mysql::Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    drop(f);
    if let Err(e) = guardado {
        let _ = fs::remove_file(&archivo);
        return Err(e);
    }
    #[cfg(unix)]
    File::open(archivo.parent().unwrap())?.sync_all()?;
    // Una respuesta perdida al confirmar la transacción no debe eliminar su entrada.
    db.escritura(|db| {
        datos::crear(db, clase, ambito, usuario, id, nombre, excel)?;
        registrar(db, clase, id, false)
    })
}

struct Trabajo {
    id: u64,
    clase: Clase,
    importacion: String,
    legado: bool,
    payload: String,
}

impl Trabajo {
    fn leer(id: u64, payload: String) -> Option<Self> {
        let datos: Value = serde_json::from_str(&payload).ok()?;
        let clase = match datos["clase"].as_str()? {
            "productos" => Clase::Productos,
            "personas" => Clase::Personas,
            _ => return None,
        };
        let importacion = datos["importacion"].as_str()?.to_owned();
        if !uuid_valido(&importacion) {
            return None;
        }
        Some(Self {
            id,
            clase,
            importacion,
            legado: datos["legado"].as_bool().unwrap_or(false),
            payload,
        })
    }
}

fn bloquear(db: &mut Conexion, id: &str) -> mysql::Result<bool> {
    let clave = format!("aitrol.importacion.{id}");
    if matches!(db, Conexion::Maria(_)) {
        Ok(db.exec_first::<u64, _>("SELECT COALESCE(GET_LOCK(?,0),0)", (&clave,))? == Some(1))
    } else {
        Ok(db.exec_first::<bool, _>(
            "SELECT pg_try_advisory_lock(hashtextextended(?,819723))",
            (&clave,),
        )? == Some(true))
    }
}

fn desbloquear(db: &mut Conexion, id: &str) -> mysql::Result<()> {
    let clave = format!("aitrol.importacion.{id}");
    db.exec_drop(
        db.sql(
            "SELECT RELEASE_LOCK(?)",
            "SELECT pg_advisory_unlock(hashtextextended(?,819723))",
        ),
        (&clave,),
    )
}

#[derive(Debug)]
enum ErrorTrabajo {
    Permanente(&'static str),
    Revisar(&'static str),
    Temporal,
}

impl From<mysql::Error> for ErrorTrabajo {
    fn from(_: mysql::Error) -> Self {
        Self::Temporal
    }
}
impl From<Error> for ErrorTrabajo {
    fn from(e: Error) -> Self {
        match e {
            Error::Datos(mensaje) => Self::Revisar(mensaje),
            Error::Base => Self::Temporal,
        }
    }
}

enum Resultado {
    Revision,
    Terminal,
}

struct Tarea {
    ambito: Option<u64>,
    usuario: Option<u64>,
    estado: String,
    excel: bool,
    total: u64,
    procesadas: u64,
    preparacion: Option<Value>,
    bodega: Option<u64>,
    cuenta: Option<u64>,
    confirmada: bool,
}

fn tarea(db: &mut Conexion, trabajo: &Trabajo) -> mysql::Result<Option<Tarea>> {
    type Fila = (
        Option<u64>,
        Option<u64>,
        String,
        Option<String>,
        u64,
        u64,
        Option<String>,
        Option<u64>,
        Option<u64>,
        bool,
    );
    let registro: Option<Fila> = match trabajo.clase {
        Clase::Productos => db.exec_first("SELECT id_empresa,id_usuario,estado,COALESCE(formato,CASE WHEN LOWER(archivo) LIKE '%.xlsx' THEN 'xlsx' ELSE 'csv' END),total,procesadas,preparacion,id_bodega_apertura,id_cuenta_apertura,confirmada_en IS NOT NULL FROM inv_importaciones WHERE id=?", (&trabajo.importacion,))?,
        Clase::Personas => db.exec_first("SELECT id_usuario,id_usuario,estado,'xlsx',total,procesadas,NULL,NULL,NULL,FALSE FROM personas_importaciones WHERE id=?", (&trabajo.importacion,))?,
    };
    Ok(registro.map(
        |(
            ambito,
            usuario,
            estado,
            formato,
            total,
            procesadas,
            preparacion,
            bodega,
            cuenta,
            confirmada,
        )| Tarea {
            ambito,
            usuario,
            estado,
            excel: formato.as_deref() != Some("csv"),
            total,
            procesadas,
            preparacion: preparacion.and_then(|p| serde_json::from_str(&p).ok()),
            bodega,
            cuenta,
            confirmada,
        },
    ))
}

fn autorizado(db: &mut Conexion, clase: Clase, ambito: u64, usuario: u64) -> mysql::Result<bool> {
    let Some(cuenta) = Cuenta::cargar(db, usuario)? else {
        return Ok(false);
    };
    if permiso(&cuenta, clase) != Some(ambito) {
        return Ok(false);
    }
    let Some(empresa) = cuenta.empresa else {
        return Ok(false);
    };
    Ok(db.exec_first::<bool, _>(
        "SELECT activo FROM erp_empresas WHERE id=? AND deleted_at IS NULL",
        (empresa.id,),
    )? == Some(true))
}

fn bytes_archivo(
    raiz: &Path,
    trabajo: &Trabajo,
    t: &Tarea,
) -> Result<Vec<u8>, ErrorTrabajo> {
    let archivo = ruta(
        raiz,
        trabajo.clase,
        &trabajo.importacion,
        t.excel,
        trabajo.legado,
    );
    if !archivo.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(ErrorTrabajo::Permanente(
            "El archivo de origen no está disponible. Vuelve a cargarlo para continuar.",
        ));
    }
    let mut bytes = Vec::new();
    File::open(archivo)
        .and_then(|f| {
            f.take(trabajo.clase.limite() as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|_| {
            ErrorTrabajo::Permanente("No se pudo leer el archivo guardado de la importación.")
        })?;
    if bytes.is_empty() || bytes.len() > trabajo.clase.limite() {
        return Err(ErrorTrabajo::Permanente(
            "El archivo está vacío o supera el tamaño permitido.",
        ));
    }
    Ok(bytes)
}

fn leer_archivo(
    raiz: &Path,
    trabajo: &Trabajo,
    t: &Tarea,
) -> Result<Vec<archivo::Fila>, ErrorTrabajo> {
    let bytes = bytes_archivo(raiz, trabajo, t)?;
    let personas = trabajo.clase == Clase::Personas;
    let filas = archivo::leer(&bytes, t.excel, personas).map_err(ErrorTrabajo::Permanente)?;
    let limite = if personas {
        archivo::FILAS_PERSONAS
    } else {
        archivo::FILAS_PRODUCTOS
    };
    if filas.is_empty() || filas.len() > limite {
        return Err(ErrorTrabajo::Permanente(
            "El archivo no contiene filas o supera el límite permitido.",
        ));
    }
    if t.procesadas > 0 && t.total != filas.len() as u64 {
        return Err(ErrorTrabajo::Permanente(
            "El archivo recuperado no coincide con la cantidad original de filas.",
        ));
    }
    Ok(filas)
}

fn procesar_tarea(
    db: &mut Conexion,
    raiz: &Path,
    trabajo: &Trabajo,
) -> Result<Resultado, ErrorTrabajo> {
    let Some(t) = tarea(db, trabajo)? else {
        return Ok(Resultado::Terminal);
    };
    if matches!(t.estado.as_str(), "completada" | "fallida") {
        return Ok(Resultado::Terminal);
    }
    let revisada = t
        .preparacion
        .as_ref()
        .is_some_and(|p| p["rust_filas"].is_array());
    if t.estado == "por_confirmar" && revisada {
        return Ok(Resultado::Revision);
    }
    let ambito = t.ambito.ok_or(ErrorTrabajo::Permanente(
        "La importación ya no tiene propietario.",
    ))?;
    let usuario = if t.estado == "procesando" && trabajo.clase == Clase::Productos {
        t.preparacion
            .as_ref()
            .and_then(|p| p["rust_confirmador"].as_u64())
            .or(t.usuario)
    } else {
        t.usuario
    }
    .ok_or(ErrorTrabajo::Permanente(
        "El usuario de la importación ya no existe.",
    ))?;
    if !autorizado(db, trabajo.clase, ambito, usuario)? {
        return Err(ErrorTrabajo::Permanente(
            "El usuario ya no tiene permiso para importar en esta empresa.",
        ));
    }
    let marca = super::super::persistencia::marca(db);
    if t.estado == "pendiente" {
        db.exec_drop(&format!("UPDATE {} SET estado='preparando', inicio_progreso={marca}, updated_at={marca} WHERE id=? AND estado='pendiente'", trabajo.clase.tabla()), (&trabajo.importacion,))?;
    }
    if trabajo.clase == Clase::Personas {
        let bytes = bytes_archivo(raiz, trabajo, &t)?;
        let libro = archivo::LibroPersonas::abrir(&bytes).map_err(ErrorTrabajo::Permanente)?;
        drop(bytes);
        if libro.total == 0 || t.procesadas > libro.total as u64 {
            return Err(ErrorTrabajo::Permanente("El archivo no contiene filas de personas o no coincide con el avance guardado."));
        }
        datos::procesar_personas_validando(db, ambito, usuario, &trabajo.importacion, &libro, |db| {
            if autorizado(db, trabajo.clase, ambito, usuario)? {
                Ok(())
            } else {
                Err(Error::Datos("El usuario ya no está autorizado a continuar la importación."))
            }
        })?;
        return if tarea(db, trabajo)?.is_some_and(|t| t.estado == "completada") {
            Ok(Resultado::Terminal)
        } else {
            Err(ErrorTrabajo::Temporal)
        };
    }
    let filas: Vec<archivo::Fila> =
        if t.estado == "procesando" && trabajo.clase == Clase::Productos && revisada {
            serde_json::from_value(t.preparacion.as_ref().unwrap()["rust_filas"].clone())
                .map_err(|_| ErrorTrabajo::Permanente("La preparación guardada no es válida."))?
        } else {
            leer_archivo(raiz, trabajo, &t)?
        };
    if filas.is_empty() || t.procesadas > filas.len() as u64 {
        return Err(ErrorTrabajo::Permanente(
            "No se pudo recuperar el avance de la importación.",
        ));
    }
    if trabajo.clase == Clase::Productos && t.estado != "procesando" {
        db.exec_drop(&format!("UPDATE inv_importaciones SET estado='preparando', error=NULL, inicio_progreso={marca}, updated_at={marca} WHERE id=?"), (&trabajo.importacion,))?;
        // Una revisión pendiente de la aplicación anterior se reconstruye con las filas originales.
        datos::preparar(db, ambito, usuario, &trabajo.importacion, &filas)?;
        return Ok(Resultado::Revision);
    }
    if trabajo.clase == Clase::Productos && !revisada {
        // Recupera una importación histórica que ya había comenzado. Si tenía apertura,
        // conserva su fecha y sus cuentas. La siguiente ejecución parte del contador durable.
        datos::recuperar_preparacion(db, ambito, usuario, &trabajo.importacion, &filas)?;
    }
    let seleccion = match (t.bodega, t.cuenta) {
        (Some(bodega), Some(cuenta)) if t.confirmada => Some(Seleccion { bodega, cuenta }),
        (None, None) => None,
        _ => {
            return Err(ErrorTrabajo::Revisar(
                "Confirma nuevamente la bodega y la cuenta de apertura.",
            ));
        }
    };
    datos::procesar_validando(
        db,
        trabajo.clase,
        ambito,
        usuario,
        &trabajo.importacion,
        &filas,
        seleccion,
        |db| {
            if autorizado(db, trabajo.clase, ambito, usuario)? {
                Ok(())
            } else {
                Err(Error::Datos(
                    "El usuario ya no está autorizado a continuar la importación.",
                ))
            }
        },
    )?;
    let finalizado = tarea(db, trabajo)?.is_some_and(|t| t.estado == "completada");
    if !finalizado {
        return Err(ErrorTrabajo::Temporal);
    }
    Ok(Resultado::Terminal)
}

fn limpiar_archivos(raiz: &Path, trabajo: &Trabajo) {
    for excel in [true, false] {
        if trabajo.clase == Clase::Personas && !excel {
            continue;
        }
        // El UUID se ha validado y es único para la tabla. Solo son archivos temporales de importación.
        let _ = fs::remove_file(ruta(
            raiz,
            trabajo.clase,
            &trabajo.importacion,
            excel,
            false,
        ));
        if trabajo.legado {
            let _ = fs::remove_file(ruta(raiz, trabajo.clase, &trabajo.importacion, excel, true));
        }
    }
}

fn retirar(db: &mut Conexion, id: u64) -> mysql::Result<()> {
    db.exec_drop("DELETE FROM jobs WHERE queue=? AND id=?", (COLA, id))
}

fn agotar(
    db: &mut Conexion,
    id: u64,
    payload: &str,
    motivo: &str,
    trabajo: Option<&Trabajo>,
) -> mysql::Result<()> {
    let marca = super::super::persistencia::marca(db);
    db.escritura(|db| {
        if db.exec_first::<u64,_>("SELECT id FROM jobs WHERE queue=? AND id=? FOR UPDATE", (COLA,id))?.is_none() { return Ok(()); }
        if let Some(trabajo) = trabajo {
            db.exec_drop(&format!("UPDATE {} SET estado='fallida',error=?,updated_at={marca} WHERE id=? AND estado IN ('pendiente','preparando','procesando','por_confirmar')", trabajo.clase.tabla()), (motivo,&trabajo.importacion))?;
        }
        db.exec_drop("INSERT INTO failed_jobs (uuid,connection,queue,payload,exception) VALUES (?,'rust',?,?,?)",
            (identificador().ok_or_else(||error("No se pudo registrar la incidencia."))?,COLA,payload,motivo))?;
        retirar(db,id)
    })
}

fn ejecutar_trabajo(db: &mut Conexion, raiz: &Path, trabajo: &Trabajo) -> mysql::Result<bool> {
    let tiempo = ahora(db)?;
    let Some(intentos) = db.exec_first::<u64, _>(
        "SELECT attempts FROM jobs WHERE queue=? AND id=? AND available_at<=?",
        (COLA, trabajo.id, tiempo),
    )?
    else {
        return Ok(false);
    };
    // Una interrupción después de confirmar el último lote no debe cambiar el estado a fallida.
    let t = tarea(db, trabajo)?;
    if t.as_ref()
        .is_none_or(|t| matches!(t.estado.as_str(), "completada" | "fallida"))
    {
        retirar(db, trabajo.id)?;
        limpiar_archivos(raiz, trabajo);
        return Ok(true);
    }
    if t.as_ref().is_some_and(|t| {
        t.estado == "por_confirmar"
            && t.preparacion
                .as_ref()
                .is_some_and(|p| p["rust_filas"].is_array())
    }) {
        retirar(db, trabajo.id)?;
        return Ok(true);
    }
    if intentos >= MAX_INTENTOS {
        agotar(
            db,
            trabajo.id,
            &trabajo.payload,
            "La importación agotó sus intentos. Vuelve a cargar el archivo para continuar.",
            Some(trabajo),
        )?;
        limpiar_archivos(raiz, trabajo);
        return Ok(true);
    }
    db.exec_drop(
        "UPDATE jobs SET attempts=attempts+1,reserved_at=? WHERE queue=? AND id=?",
        (tiempo, COLA, trabajo.id),
    )?;
    let resultado = procesar_tarea(db, raiz, trabajo);
    match resultado {
        Ok(Resultado::Terminal) => {
            retirar(db, trabajo.id)?;
            limpiar_archivos(raiz, trabajo);
        }
        Ok(Resultado::Revision) => retirar(db, trabajo.id)?,
        Err(ErrorTrabajo::Revisar(mensaje)) if trabajo.clase == Clase::Productos => {
            // Solo una preparación completa puede volver al formulario de revisión.
            if tarea(db, trabajo)?
                .and_then(|t| t.preparacion)
                .is_some_and(|p| p["rust_filas"].is_array())
            {
                let marca = super::super::persistencia::marca(db);
                db.escritura(|db| { db.exec_drop(&format!("UPDATE inv_importaciones SET estado='por_confirmar',error=?,confirmada_en=CASE WHEN procesadas=0 THEN NULL ELSE confirmada_en END,updated_at={marca} WHERE id=? AND estado IN ('preparando','procesando','por_confirmar')"),(mensaje,&trabajo.importacion))?; retirar(db,trabajo.id) })?;
            } else {
                agotar(db, trabajo.id, &trabajo.payload, mensaje, Some(trabajo))?;
                limpiar_archivos(raiz, trabajo);
            }
        }
        Err(ErrorTrabajo::Permanente(mensaje) | ErrorTrabajo::Revisar(mensaje)) => {
            agotar(db, trabajo.id, &trabajo.payload, mensaje, Some(trabajo))?;
            limpiar_archivos(raiz, trabajo);
        }
        Err(ErrorTrabajo::Temporal) if intentos + 1 < MAX_INTENTOS => {
            let espera = if intentos == 0 { 10 } else { 30 };
            let siguiente = ahora(db)? + espera;
            let marca = super::super::persistencia::marca(db);
            db.escritura(|db| { db.exec_drop("UPDATE jobs SET reserved_at=NULL,available_at=? WHERE queue=? AND id=?", (siguiente,COLA,trabajo.id))?;
                db.exec_drop(&format!("UPDATE {} SET error='La operación se reintentará automáticamente.',updated_at={marca} WHERE id=? AND estado IN ('pendiente','preparando','procesando')",trabajo.clase.tabla()), (&trabajo.importacion,)) })?;
        }
        Err(ErrorTrabajo::Temporal) => {
            agotar(
                db,
                trabajo.id,
                &trabajo.payload,
                "No se pudo completar la importación tras varios intentos.",
                Some(trabajo),
            )?;
            limpiar_archivos(raiz, trabajo);
        }
    }
    Ok(true)
}

pub(super) fn procesar_disponibles(db: &mut Conexion, raiz: &Path) -> mysql::Result<usize> {
    let mut total = 0;
    loop {
        let tiempo = ahora(db)?;
        let pendientes: Vec<(u64, String)> = db.exec(
            "SELECT id,payload FROM jobs WHERE queue=? AND available_at<=? ORDER BY id LIMIT 64",
            (COLA, tiempo),
        )?;
        let mut progreso = false;
        for (id, payload) in pendientes {
            let Some(trabajo) = Trabajo::leer(id, payload.clone()) else {
                agotar(
                    db,
                    id,
                    &payload,
                    "La solicitud de importación persistida es inválida.",
                    None,
                )?;
                progreso = true;
                total += 1;
                continue;
            };
            if !bloquear(db, &trabajo.importacion)? {
                continue;
            }
            let resultado = ejecutar_trabajo(db, raiz, &trabajo);
            let liberada = desbloquear(db, &trabajo.importacion);
            if resultado? {
                total += 1;
                progreso = true;
            }
            liberada?;
        }
        if !progreso {
            return Ok(total);
        }
    }
}

fn adoptar_anteriores(db: &mut Conexion, raiz: &Path) -> mysql::Result<usize> {
    let mut adoptadas = 0;
    for clase in [Clase::Productos, Clase::Personas] {
        let id_sql = db.sql("CAST(id AS CHAR)", "CAST(id AS TEXT)");
        let estado_revision = if clase == Clase::Productos {
            ",'por_confirmar'"
        } else {
            ""
        };
        let ids:Vec<String>=db.exec(format!("SELECT {id_sql} FROM {} WHERE estado IN ('pendiente','preparando','procesando'{estado_revision}) ORDER BY created_at,id",clase.tabla()),())?;
        for id in ids {
            if !uuid_valido(&id) || !bloquear(db, &id)? {
                continue;
            }
            let resultado = (|| -> mysql::Result<bool> {
                let solicitudes: Vec<(u64, String)> =
                    db.exec("SELECT id,payload FROM jobs WHERE queue=?", (COLA,))?;
                if solicitudes.into_iter().any(|(job, p)| {
                    Trabajo::leer(job, p).is_some_and(|t| t.clase == clase && t.importacion == id)
                }) {
                    return Ok(false);
                }
                let trabajo = Trabajo {
                    id: 0,
                    clase,
                    importacion: id.clone(),
                    legado: true,
                    payload: String::new(),
                };
                let Some(t) = tarea(db, &trabajo)? else {
                    return Ok(false);
                };
                if matches!(t.estado.as_str(), "completada" | "fallida") {
                    return Ok(false);
                }
                let revisada = t
                    .preparacion
                    .as_ref()
                    .is_some_and(|p| p["rust_filas"].is_array());
                if t.estado == "por_confirmar" && revisada {
                    return Ok(false);
                }
                let legado = ruta(raiz, clase, &id, t.excel, true)
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file());
                let nativo = ruta(raiz, clase, &id, t.excel, false)
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file());
                if legado
                    || nativo
                    || clase == Clase::Productos && t.estado == "procesando" && revisada
                {
                    registrar(db, clase, &id, legado)?;
                    Ok(true)
                } else {
                    let marca = super::super::persistencia::marca(db);
                    db.exec_drop(&format!("UPDATE {} SET estado='fallida',error='No se conserva el archivo de la importación anterior. Vuelve a cargarlo.',updated_at={marca} WHERE id=? AND estado IN ('pendiente','preparando','procesando','por_confirmar')",clase.tabla()), (&id,))?;
                    Ok(false)
                }
            })();
            let liberada = desbloquear(db, &id);
            if resultado? {
                adoptadas += 1;
            }
            liberada?;
        }
    }
    Ok(adoptadas)
}

pub(crate) fn ejecutar(argumentos: impl Iterator<Item = OsString>) -> io::Result<ExitCode> {
    let args: Vec<_> = argumentos
        .filter(|a| a != "--no-interaction" && a != "-n")
        .collect();
    if matches!(args.as_slice(),[a] if a=="--help"||a=="-h") {
        println!("Uso: aitrol aitrol:importaciones-procesar [--continuo | --adoptar-anteriores]");
        return Ok(ExitCode::SUCCESS);
    }
    let continuo = matches!(args.as_slice(),[a] if a=="--continuo");
    let adoptar = matches!(args.as_slice(),[a] if a=="--adoptar-anteriores");
    if !args.is_empty() && !continuo && !adoptar {
        return Err(io::Error::other(
            "Uso: aitrol aitrol:importaciones-procesar [--continuo | --adoptar-anteriores]",
        ));
    }
    let proyecto = env::var_os("AITROL_PROJECT_ROOT")
        .map(PathBuf::from)
        .map_or_else(env::current_dir, Ok)?;
    let perfil = nativo::leer_perfil(&nativo::perfil_local(&proyecto))?;
    let base = nativo::configurar_base(&perfil)?;
    let raiz = proyecto.join("storage/app/private");
    if adoptar {
        let mut db = Conexion::abrir(base.clone()).map_err(|_| {
            io::Error::other("No se pudo consultar la base de importaciones anteriores.")
        })?;
        let total = adoptar_anteriores(&mut db, &raiz)
            .map_err(|_| io::Error::other("No se pudo trasladar la cola anterior."))?;
        println!("Solicitudes anteriores recuperadas: {total}");
    }
    loop {
        let resultado =
            Conexion::abrir(base.clone()).and_then(|mut db| procesar_disponibles(&mut db, &raiz));
        match resultado {
            Ok(total) => {
                if total > 0 || !continuo {
                    println!("Solicitudes procesadas: {total}");
                }
            }
            Err(_) if continuo => {
                eprintln!("Importaciones: no se pudo consultar la cola. Se reintentará.")
            }
            Err(_) => {
                return Err(io::Error::other(
                    "No se pudo consultar la cola de importaciones.",
                ));
            }
        }
        if !continuo {
            return Ok(ExitCode::SUCCESS);
        }
        thread::sleep(Duration::from_secs(3));
    }
}

#[cfg(all(test, windows))]
mod pruebas {
    use super::*;
    use crate::modulos::empresas::insertar_id;
    use std::collections::HashMap;

    #[test]
    #[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
    fn importa_personas_con_mas_de_300000_cadenas_y_recupera_lotes() {
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
        let valores = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&valores).unwrap()).unwrap();
        assert_eq!(db.exec_first::<String,_>("SELECT current_database()", ()).unwrap().as_deref(), Some("aitrol_pruebas"));
        let pid = std::process::id();
        let empresa = insertar_id(&mut db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Personas descartables',FALSE)", (format!("6{pid:012}"),)).unwrap();
        let usuario = insertar_id(&mut db,"INSERT INTO users(id_empresa,name,email,password,is_admin,is_admin_global,activo,debe_cambiar_clave) VALUES (?,'Prueba personas',?,'prueba',TRUE,TRUE,TRUE,FALSE)", (empresa,format!("prueba-personas-{pid}@example.invalid"))).unwrap();
        db.exec_drop("INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,'M','Matriz')", (empresa,)).unwrap();
        let raiz = perfil.parent().unwrap().join(format!("personas-grandes-{pid}"));
        fs::create_dir_all(&raiz).unwrap();
        let id = identificador().unwrap();
        let identificacion = format!("PERS{pid}A");
        let bytes = archivo::libro_personas_prueba(&identificacion, 103, 27 * 1024 * 1024);
        assert!(bytes.len() > 27 * 1024 * 1024);
        guardar_y_encolar(&mut db,&raiz,Clase::Personas,usuario,usuario,&id,"personas.xlsx",true,&bytes).unwrap();
        let libro = archivo::LibroPersonas::abrir(&bytes).unwrap();
        drop(bytes);
        let mut lotes = 0;
        assert!(datos::procesar_personas_validando(&mut db, usuario, usuario, &id, &libro, |_| {
            lotes += 1;
            if lotes == 1 { Ok(()) } else { Err(Error::Base) }
        }).is_err());
        drop(libro);
        assert_eq!(db.exec_first::<(String,u64,u64,u64),_>("SELECT estado,procesadas,importadas,existentes FROM personas_importaciones WHERE id=?", (&id,)).unwrap(), Some(("procesando".into(),100,1,99)));
        procesar_disponibles(&mut db,&raiz).unwrap();
        assert_eq!(db.exec_first::<(String,u64,u64,u64),_>("SELECT estado,procesadas,importadas,existentes FROM personas_importaciones WHERE id=?", (&id,)).unwrap(), Some(("completada".into(),103,1,102)));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM personas WHERE identificacion=?", (&identificacion,)).unwrap(), Some(1));
        assert!(!ruta(&raiz, Clase::Personas, &id, true, false).exists());
    }

    #[test]
    #[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
    fn recupera_importaciones_confirmadas_sin_duplicar_inventario_ni_asientos() {
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
        let valores = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(&valores["DB_HOST"], "127.0.0.1");
        assert_eq!(&valores["DB_DATABASE"], "aitrol_pruebas");
        let base = nativo::configurar_base(&valores).unwrap();
        let mut db = Conexion::abrir(base.clone()).unwrap();
        assert_eq!(
            db.exec_first::<String, _>("SELECT current_database()", ())
                .unwrap()
                .as_deref(),
            Some("aitrol_pruebas")
        );
        let raiz = perfil
            .parent()
            .unwrap()
            .join(format!("importaciones-durables-{}", std::process::id()));
        fs::create_dir_all(&raiz).unwrap();
        let pid = u64::from(std::process::id());
        let empresa = |db: &mut Conexion, n| {
            insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Importación descartable',FALSE)",(format!("5{:012}",pid*10+n),)).unwrap()
        };
        let titular = empresa(&mut db, 1);
        let ajena = empresa(&mut db, 2);
        let usuario = |db: &mut Conexion, empresa, n| {
            insertar_id(db,"INSERT INTO users(id_empresa,name,email,password,is_admin,activo,debe_cambiar_clave) VALUES (?,'Administrador de prueba',?,'prueba',TRUE,TRUE,FALSE)",(empresa,format!("importacion-{pid}-{n}@example.invalid"))).unwrap()
        };
        let autor = usuario(&mut db, titular, 1);
        let confirmador = usuario(&mut db, titular, 2);
        let tercero = usuario(&mut db, ajena, 3);
        assert!(autorizado(&mut db, Clase::Productos, titular, autor).unwrap());
        assert!(!autorizado(&mut db, Clase::Productos, titular, tercero).unwrap());
        let sucursal = insertar_id(
            &mut db,
            "INSERT INTO erp_sucursales (id_empresa,codigo,nombre) VALUES (?,'01','Matriz')",
            (titular,),
        )
        .unwrap();
        let bodega=insertar_id(&mut db,"INSERT INTO inv_bodegas (id_empresa,id_sucursal,codigo,nombre,es_principal) VALUES (?,?,'01','Principal',TRUE)",(titular,sucursal)).unwrap();
        let inventario=insertar_id(&mut db,"INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase) VALUES (?,'1','Inventario','activo')",(titular,)).unwrap();
        let patrimonio=insertar_id(&mut db,"INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase) VALUES (?,'3','Apertura','patrimonio')",(titular,)).unwrap();
        let plantilla=insertar_id(&mut db,"INSERT INTO inv_plantillas_contables (id_empresa,codigo,nombre,cuentas) VALUES (?,'P','Prueba',?)",(titular,json!({"inventario":inventario}).to_string())).unwrap();
        db.exec_drop("INSERT INTO co_periodos (id_empresa,nombre,desde,hasta) VALUES (?,'Apertura','2000-01-01','2099-12-31')",(titular,)).unwrap();
        db.exec_drop("INSERT INTO co_integraciones (id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,'2000-01-01','{}','{}')",(titular,)).unwrap();
        let mut csv = String::from(
            "Código;Nombre;Unidad;Categoría;Cantidad inicial;Costo unitario inicial;IVA\n",
        );
        for i in 1..=105 {
            let (cantidad, costo) = match i {
                1 => (2, "3,50"),
                105 => (3, "4,00"),
                _ => (0, "0"),
            };
            csv.push_str(&format!(
                "DUR-{i:03};Producto {i};Caja;Instrumental;{cantidad};{costo};No\n"
            ));
        }
        let id = identificador().unwrap();
        let archivo = ruta(&raiz, Clase::Productos, &id, false, false);
        guardar_y_encolar(
            &mut db,
            &raiz,
            Clase::Productos,
            titular,
            autor,
            &id,
            "inventario.csv",
            false,
            csv.as_bytes(),
        )
        .unwrap();
        let buscar_estado = |db: &mut Conexion, id: &str| {
            db.exec_first::<(String, u64, u64), _>(
                "SELECT estado,procesadas,ingresos_iniciales FROM inv_importaciones WHERE id=?",
                (id,),
            )
            .unwrap()
            .unwrap()
        };
        assert_eq!(buscar_estado(&mut db, &id), ("pendiente".into(), 0, 0));
        assert!(archivo.is_file());
        drop(db);
        let mut db = Conexion::abrir(base.clone()).unwrap();
        assert_eq!(procesar_disponibles(&mut db, &raiz).unwrap(), 1);
        assert_eq!(buscar_estado(&mut db, &id), ("por_confirmar".into(), 0, 0));
        assert!(archivo.is_file());
        assert!(datos::preparada(&mut db, ajena, &id).unwrap().is_none());
        let categoria: u64 = db
            .exec_first(
                "SELECT id FROM inv_categorias WHERE id_empresa=? AND nombre='Instrumental'",
                (titular,),
            )
            .unwrap()
            .unwrap();
        let formulario: HashMap<String, String> = [
            (format!("plantillas[{categoria}]"), plantilla.to_string()),
            ("id_bodega_apertura".into(), bodega.to_string()),
            ("id_cuenta_apertura".into(), patrimonio.to_string()),
        ]
        .into();
        assert!(
            datos::confirmar(&mut db, ajena, tercero, &id, &formulario)
                .unwrap()
                .is_none()
        );
        let resultado = db
            .escritura(|db| -> Result<_, Error> {
                let resultado = datos::confirmar_en(db, titular, confirmador, &id, &formulario)?;
                registrar_confirmacion(db, &raiz, &id)?;
                Ok(resultado)
            })
            .unwrap();
        let Some(datos::Confirmacion::Importar(filas, seleccion)) = resultado else {
            panic!("No se confirmó la importación")
        };
        let mut lotes = 0;
        assert!(
            datos::procesar_validando(
                &mut db,
                Clase::Productos,
                titular,
                confirmador,
                &id,
                &filas,
                seleccion,
                |_| {
                    lotes += 1;
                    if lotes == 1 { Ok(()) } else { Err(Error::Base) }
                }
            )
            .is_err()
        );
        assert_eq!(buscar_estado(&mut db, &id), ("procesando".into(), 100, 1));
        let mut trabajador = Conexion::abrir(base.clone()).unwrap();
        assert!(bloquear(&mut db, &id).unwrap());
        assert_eq!(procesar_disponibles(&mut trabajador, &raiz).unwrap(), 0);
        desbloquear(&mut db, &id).unwrap();
        drop(db);
        assert_eq!(procesar_disponibles(&mut trabajador, &raiz).unwrap(), 1);
        assert_eq!(procesar_disponibles(&mut trabajador, &raiz).unwrap(), 0);
        assert_eq!(
            buscar_estado(&mut trabajador, &id),
            ("completada".into(), 105, 2)
        );
        assert!(!archivo.exists());
        assert_eq!(
            trabajador
                .exec_first::<u64, _>(
                    "SELECT count(*) FROM inv_productos WHERE id_empresa=?",
                    (titular,)
                )
                .unwrap(),
            Some(105)
        );
        assert_eq!(trabajador.exec::<(u64,u64),_>("SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa=? ORDER BY cantidad",(titular,)).unwrap(),vec![(2000,35000),(3000,40000)]);
        assert_eq!(trabajador.exec::<(u64,u64),_>("SELECT total,id_usuario_creacion FROM co_asientos WHERE id_empresa=? ORDER BY total",(titular,)).unwrap(),vec![(700,confirmador),(1200,confirmador)]);
        assert_eq!(trabajador.exec_first::<(u64,u64),_>("SELECT CAST(SUM(debe) AS BIGINT),CAST(SUM(haber) AS BIGINT) FROM co_lineas WHERE id_empresa=?",(titular,)).unwrap(),Some((1900,1900)));
        assert_eq!(
            trabajador
                .exec_first::<u64, _>(
                    "SELECT count(*) FROM inv_productos WHERE id_empresa=?",
                    (ajena,)
                )
                .unwrap(),
            Some(0)
        );

        // La revocación posterior a la carga impide crear el catálogo.
        let revocada = identificador().unwrap();
        guardar_y_encolar(
            &mut trabajador,
            &raiz,
            Clase::Productos,
            titular,
            autor,
            &revocada,
            "revocada.csv",
            false,
            b"Codigo;Nombre;Unidad\nREV;No autorizado;Caja\n",
        )
        .unwrap();
        trabajador
            .exec_drop("UPDATE users SET activo=FALSE WHERE id=?", (autor,))
            .unwrap();
        assert_eq!(procesar_disponibles(&mut trabajador, &raiz).unwrap(), 1);
        assert_eq!(
            buscar_estado(&mut trabajador, &revocada),
            ("fallida".into(), 0, 0)
        );
        assert_eq!(
            trabajador
                .exec_first::<u64, _>(
                    "SELECT count(*) FROM failed_jobs WHERE queue=? AND payload LIKE ?",
                    (COLA, format!("%{revocada}%"))
                )
                .unwrap(),
            Some(1)
        );
        trabajador
            .exec_drop("UPDATE users SET activo=TRUE WHERE id=?", (autor,))
            .unwrap();

        let legado = identificador().unwrap();
        let faltante = identificador().unwrap();
        for anterior in [&legado, &faltante] {
            datos::crear(
                &mut trabajador,
                Clase::Productos,
                titular,
                autor,
                anterior,
                "anterior.csv",
                false,
            )
            .unwrap();
        }
        let archivo_anterior = ruta(&raiz, Clase::Productos, &legado, false, true);
        fs::create_dir_all(archivo_anterior.parent().unwrap()).unwrap();
        fs::write(
            &archivo_anterior,
            "Código;Nombre;Unidad;IVA\nLEG;Producto anterior;Caja;No\n",
        )
        .unwrap();
        assert_eq!(adoptar_anteriores(&mut trabajador, &raiz).unwrap(), 1);
        assert_eq!(adoptar_anteriores(&mut trabajador, &raiz).unwrap(), 0);
        assert_eq!(
            buscar_estado(&mut trabajador, &faltante),
            ("fallida".into(), 0, 0)
        );
        assert_eq!(procesar_disponibles(&mut trabajador, &raiz).unwrap(), 1);
        trabajador
            .escritura(|db| -> Result<(), Error> {
                assert!(matches!(
                    datos::confirmar_en(db, titular, confirmador, &legado, &HashMap::new())?,
                    Some(datos::Confirmacion::Importar(..))
                ));
                registrar_confirmacion(db, &raiz, &legado)?;
                Ok(())
            })
            .unwrap();
        assert_eq!(procesar_disponibles(&mut trabajador, &raiz).unwrap(), 1);
        assert_eq!(
            buscar_estado(&mut trabajador, &legado),
            ("completada".into(), 1, 0)
        );
        assert!(!archivo_anterior.exists());

        // Un trabajo anterior de Laravel ya había importado la primera fila.
        let parcial = identificador().unwrap();
        datos::crear(
            &mut trabajador,
            Clase::Productos,
            titular,
            autor,
            &parcial,
            "parcial.csv",
            false,
        )
        .unwrap();
        trabajador.exec_drop("UPDATE inv_importaciones SET estado='procesando',total=2,procesadas=1,importadas=1,preparacion='{}',confirmada_en=CURRENT_TIMESTAMP WHERE id=?",(&parcial,)).unwrap();
        let archivo_parcial = ruta(&raiz, Clase::Productos, &parcial, false, true);
        fs::write(&archivo_parcial, "Código;Nombre;Unidad;IVA\nLEG;Producto anterior;Caja;No\nLEG-REST;Producto pendiente;Caja;No\n").unwrap();
        assert_eq!(adoptar_anteriores(&mut trabajador, &raiz).unwrap(), 1);
        assert_eq!(procesar_disponibles(&mut trabajador, &raiz).unwrap(), 1);
        assert_eq!(
            buscar_estado(&mut trabajador, &parcial),
            ("completada".into(), 2, 0)
        );
        assert_eq!(
            trabajador
                .exec_first::<(u64, u64), _>(
                    "SELECT importadas,existentes FROM inv_importaciones WHERE id=?",
                    (&parcial,)
                )
                .unwrap(),
            Some((2, 0))
        );
        assert_eq!(trabajador.exec_first::<u64,_>("SELECT count(*) FROM inv_productos WHERE id_empresa=? AND codigo IN ('LEG','LEG-REST')",(titular,)).unwrap(),Some(2));
        assert!(!archivo_parcial.exists());
    }
}
