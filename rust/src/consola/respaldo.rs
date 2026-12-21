//! Respaldo lógico de PostgreSQL utilizando sus herramientas oficiales.
#[path = "respaldo_integral.rs"]
pub(super) mod integral;

use std::{
    collections::HashMap,
    env,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

use sha2::{Digest, Sha256};

use crate::{
    nativo,
    persistencia::{Conexion, Consulta},
};

const USO: &str =
    "Uso: aitrol respaldo-postgresql <crear|verificar|restaurar> <archivo.dump> [perfil]";

fn error(mensaje: &str) -> io::Error {
    io::Error::other(mensaje)
}
fn fallo_db(_: mysql::Error) -> io::Error {
    error("No se pudo comprobar la base PostgreSQL del perfil.")
}

struct Herramientas {
    dump: OsString,
    restore: OsString,
}

impl Herramientas {
    fn leer(perfil: &HashMap<String, String>) -> Self {
        let herramienta = |clave: &str, nombre: &str| {
            env::var_os(clave)
                .or_else(|| perfil.get(clave).map(OsString::from))
                .unwrap_or_else(|| OsString::from(nombre))
        };
        Self {
            dump: herramienta("AITROL_PG_DUMP", "pg_dump"),
            restore: herramienta("AITROL_PG_RESTORE", "pg_restore"),
        }
    }
}

struct Destino {
    perfil: HashMap<String, String>,
    base: String,
    conexion: Conexion,
}

impl Destino {
    fn abrir(perfil: HashMap<String, String>) -> io::Result<Self> {
        let base = perfil.get("DB_DATABASE").cloned().unwrap_or_default();
        if perfil.get("DB_CONNECTION").map(String::as_str) != Some("pgsql")
            || !matches!(base.as_str(), "aitrol" | "aitrol_pruebas")
        {
            return Err(error(
                "El respaldo requiere un perfil PostgreSQL local para aitrol o aitrol_pruebas.",
            ));
        }
        let mut conexion = Conexion::abrir(nativo::configurar_base(&perfil)?).map_err(fallo_db)?;
        if conexion
            .exec_first::<String, _>("SELECT current_database()", ())
            .map_err(fallo_db)?
            .as_deref()
            != Some(base.as_str())
        {
            return Err(error("La base conectada difiere del perfil."));
        }
        Ok(Self {
            perfil,
            base,
            conexion,
        })
    }

    fn bloqueo(&mut self, compartido: bool) -> io::Result<()> {
        let consulta = if compartido {
            "SELECT pg_try_advisory_lock_shared(617241103192)"
        } else {
            "SELECT pg_try_advisory_lock(617241103192)"
        };
        if self
            .conexion
            .exec_first::<bool, _>(consulta, ())
            .map_err(fallo_db)?
            != Some(true)
        {
            return Err(error(
                "Ya hay una preparación o recuperación de PostgreSQL en curso.",
            ));
        }
        Ok(())
    }

    fn comando(&self, herramienta: &OsString) -> Command {
        let mut comando = Command::new(herramienta);
        // Evita que PGSERVICE, PGOPTIONS o PGDATABASE de la sesión cambien el destino.
        for (clave, _) in env::vars_os() {
            if clave
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("PG")
            {
                comando.env_remove(clave);
            }
        }
        let valor = |clave: &str, defecto: &'static str| {
            self.perfil
                .get(clave)
                .map(String::as_str)
                .unwrap_or(defecto)
        };
        comando
            .env("PGHOST", valor("DB_HOST", "127.0.0.1"))
            .env("PGPORT", valor("DB_PORT", "5432"))
            .env("PGUSER", valor("DB_USERNAME", ""))
            .env("PGPASSWORD", valor("DB_PASSWORD", ""))
            .env("PGDATABASE", &self.base)
            .env("PGSSLMODE", valor("DB_SSLMODE", "prefer"))
            .env("PGCONNECT_TIMEOUT", "5")
            .stdin(Stdio::null());
        comando
    }

    fn es_aitrol(&mut self) -> io::Result<bool> {
        self.conexion.exec_first::<bool, _>("SELECT to_regclass('public.users') IS NOT NULL AND to_regclass('public.migrations') IS NOT NULL", ()).map_err(fallo_db)
            .map(|v| v.unwrap_or(false))
    }

    fn vacia(&mut self) -> io::Result<bool> {
        self.conexion.exec_first::<bool, _>("SELECT NOT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname NOT IN ('public','information_schema') AND NOT starts_with(nspname,'pg_'))
            AND NOT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname='public')
            AND NOT EXISTS (SELECT 1 FROM pg_proc p JOIN pg_namespace n ON n.oid=p.pronamespace WHERE n.nspname='public')
            AND NOT EXISTS (SELECT 1 FROM pg_type t JOIN pg_namespace n ON n.oid=t.typnamespace WHERE n.nspname='public')
            AND NOT EXISTS (SELECT 1 FROM pg_largeobject_metadata)
            AND NOT EXISTS (SELECT 1 FROM pg_extension WHERE extname <> 'plpgsql')", ()).map_err(fallo_db)
            .map(|v| v.unwrap_or(false))
    }
}

#[derive(Debug)]
struct Informe {
    bytes: u64,
    sha256: String,
}

fn huella(archivo: &Path) -> io::Result<Informe> {
    if !archivo.symlink_metadata()?.is_file() {
        return Err(error("Selecciona un archivo de respaldo ordinario."));
    }
    let mut origen = File::open(archivo)?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 65536];
    let mut bytes = 0u64;
    loop {
        let leidos = origen.read(&mut buffer)?;
        if leidos == 0 {
            break;
        }
        hash.update(&buffer[..leidos]);
        bytes += leidos as u64;
    }
    Ok(Informe {
        bytes,
        sha256: format!("{:x}", hash.finalize()),
    })
}

fn ejecutar_cliente(comando: &mut Command, nombre: &str) -> io::Result<()> {
    let salida = comando.stderr(Stdio::piped()).output().map_err(|_| {
        io::Error::other(format!(
            "No se pudo iniciar {nombre}. Comprueba que esté instalado y accesible."
        ))
    })?;
    if !salida.status.success() {
        return Err(io::Error::other(format!(
            "{nombre} no pudo completar la operación (código {}). Comprueba el archivo, los permisos y la versión de PostgreSQL.",
            salida
                .status
                .code()
                .map_or("desconocido".into(), |c| c.to_string())
        )));
    }
    Ok(())
}

fn verificar_archivo(herramientas: &Herramientas, archivo: &Path) -> io::Result<Informe> {
    let informe = huella(archivo)?;
    // Sin destino de base, pg_restore lee el archivo completo y emite SQL a stdout.
    // Descartamos esa salida para que no se expongan datos y contraseñas en la consola.
    ejecutar_cliente(
        Command::new(&herramientas.restore)
            .args(["--exit-on-error", "--file=-", "--"])
            .arg(archivo)
            .stdin(Stdio::null())
            .stdout(Stdio::null()),
        "pg_restore",
    )?;
    Ok(informe)
}

fn crear(
    destino: &mut Destino,
    herramientas: &Herramientas,
    archivo: &Path,
) -> io::Result<Informe> {
    destino.bloqueo(true)?;
    crear_bloqueado(destino, herramientas, archivo)
}

fn crear_bloqueado(
    destino: &mut Destino,
    herramientas: &Herramientas,
    archivo: &Path,
) -> io::Result<Informe> {
    if !destino.es_aitrol()? {
        return Err(error("La base de origen no contiene el esquema de Aitrol."));
    }
    let mut opciones = OpenOptions::new();
    opciones.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opciones.mode(0o600);
    }
    let salida = opciones.open(archivo)?;
    let resultado = (|| -> io::Result<Informe> {
        ejecutar_cliente(
            destino
                .comando(&herramientas.dump)
                .args([
                    "--format=custom",
                    "--no-password",
                    "--lock-wait-timeout=15s",
                ])
                .stdout(Stdio::from(salida)),
            "pg_dump",
        )?;
        OpenOptions::new().write(true).open(archivo)?.sync_all()?;
        verificar_archivo(herramientas, archivo)
    })();
    if resultado.is_err() {
        let _ = fs::remove_file(archivo);
    }
    resultado
}

fn contiene_esquema_aitrol(herramientas: &Herramientas, archivo: &Path) -> io::Result<()> {
    if !archivo.symlink_metadata()?.is_file() {
        return Err(error("Selecciona un archivo de respaldo ordinario."));
    }
    let salida = Command::new(&herramientas.restore)
        .args(["--list", "--"])
        .arg(archivo)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| error("No se pudo leer el inventario de pg_restore."))?;
    if !salida.status.success() {
        return Err(error("El inventario del archivo de respaldo no es válido."));
    }
    let listado = String::from_utf8(salida.stdout)
        .map_err(|_| error("El inventario de respaldo es inválido."))?;
    let contiene = |tabla| {
        listado.lines().any(|linea| {
            let campos: Vec<_> = linea.split_whitespace().collect();
            campos
                .get(3)
                .is_some_and(|campo| matches!(*campo, "TABLE" | "VIEW"))
                && campos.get(4) == Some(&"public")
                && campos.get(5) == Some(&tabla)
        })
    };
    if !contiene("users") || !contiene("migrations") {
        return Err(error(
            "El archivo no contiene las tablas lógicas de una base Aitrol.",
        ));
    }
    Ok(())
}

fn restaurar(
    destino: &mut Destino,
    herramientas: &Herramientas,
    archivo: &Path,
) -> io::Result<Informe> {
    destino.bloqueo(false)?;
    restaurar_bloqueado(destino, herramientas, archivo)
}

fn restaurar_bloqueado(
    destino: &mut Destino,
    herramientas: &Herramientas,
    archivo: &Path,
) -> io::Result<Informe> {
    if !destino.vacia()? {
        return Err(error(
            "La base de destino debe estar vacía. La recuperación no reemplaza ni borra una instalación existente.",
        ));
    }
    contiene_esquema_aitrol(herramientas, archivo)?;
    let informe = verificar_archivo(herramientas, archivo)?;
    ejecutar_cliente(
        destino
            .comando(&herramientas.restore)
            .args([
                "--single-transaction",
                "--exit-on-error",
                "--no-owner",
                "--no-privileges",
                "--no-password",
                "--dbname",
                &destino.base,
                "--",
            ])
            .arg(archivo)
            .stdout(Stdio::null()),
        "pg_restore",
    )?;
    if !destino.es_aitrol()? {
        return Err(error(
            "La base restaurada no contiene las relaciones lógicas de Aitrol.",
        ));
    }
    Ok(informe)
}

pub(super) fn ejecutar(argumentos: impl Iterator<Item = OsString>) -> io::Result<ExitCode> {
    let argumentos: Vec<_> = argumentos.collect();
    if matches!(argumentos.as_slice(), [opcion] if opcion == "--help" || opcion == "-h") {
        println!("{USO}");
        return Ok(ExitCode::SUCCESS);
    }
    let (accion, archivo, ruta_perfil) = match argumentos.as_slice() {
        [accion, archivo] => (accion, PathBuf::from(archivo), None),
        [accion, archivo, perfil] => (accion, PathBuf::from(archivo), Some(PathBuf::from(perfil))),
        _ => return Err(error(USO)),
    };
    let proyecto = env::var_os("AITROL_PROJECT_ROOT")
        .map(PathBuf::from)
        .map_or_else(env::current_dir, Ok)?;
    let ruta_perfil = ruta_perfil.unwrap_or_else(|| nativo::perfil_local(&proyecto));
    let perfil = if accion == "verificar" && !ruta_perfil.exists() {
        HashMap::new()
    } else {
        nativo::leer_perfil(&ruta_perfil)?
    };
    let herramientas = Herramientas::leer(&perfil);
    let informe = match accion.to_str() {
        Some("crear") => crear(&mut Destino::abrir(perfil)?, &herramientas, &archivo)?,
        Some("restaurar") => restaurar(&mut Destino::abrir(perfil)?, &herramientas, &archivo)?,
        Some("verificar") => verificar_archivo(&herramientas, &archivo)?,
        _ => return Err(error(USO)),
    };
    let mut salida = io::stdout().lock();
    writeln!(
        salida,
        "Operación completada. Respaldo de {} bytes.",
        informe.bytes
    )?;
    writeln!(salida, "SHA-256: {}", informe.sha256)?;
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::modulos::empresas::insertar_id;

    #[test]
    #[ignore = "requiere dos bases PostgreSQL aitrol_pruebas descartables, origen físico y destino vacío, y pg_dump/pg_restore"]
    fn respaldo_recupera_datos_contables_nombres_fisicos_y_secuencias() {
        let perfil =
            |variable| nativo::leer_perfil(&PathBuf::from(env::var_os(variable).unwrap())).unwrap();
        let perfil_origen = perfil("AITROL_PRUEBA_PERFIL_RESPALDO_ORIGEN");
        let perfil_destino = perfil("AITROL_PRUEBA_PERFIL_RESPALDO_DESTINO");
        assert_eq!(
            perfil_origen.get("DB_DATABASE").map(String::as_str),
            Some("aitrol_pruebas")
        );
        assert_eq!(
            perfil_destino.get("DB_DATABASE").map(String::as_str),
            Some("aitrol_pruebas")
        );
        assert_ne!(perfil_origen.get("DB_PORT"), perfil_destino.get("DB_PORT"));
        let herramientas = Herramientas::leer(&perfil_origen);
        let mut origen = Destino::abrir(perfil_origen).unwrap();
        let mut destino = Destino::abrir(perfil_destino).unwrap();
        assert!(destino.vacia().unwrap());
        assert_eq!(
            origen
                .conexion
                .exec_first::<bool, _>(
                    "SELECT to_regclass('aitrol_datos.sis_mapa_nombres') IS NOT NULL",
                    ()
                )
                .unwrap(),
            Some(true)
        );
        let db = &mut origen.conexion;
        let pid = std::process::id();
        let empresa = insertar_id(db,"INSERT INTO erp_empresas (ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Recuperación descartable',FALSE)",(format!("6{:012}", u64::from(pid)),)).unwrap();
        let sucursal = insertar_id(
            db,
            "INSERT INTO erp_sucursales (id_empresa,codigo,nombre) VALUES (?,'M','Matriz')",
            (empresa,),
        )
        .unwrap();
        let periodo = insertar_id(db,"INSERT INTO co_periodos (id_empresa,nombre,desde,hasta) VALUES (?,'2026','2026-01-01','2026-12-31')",(empresa,)).unwrap();
        let cuenta = |db: &mut Conexion, codigo: &str, clase: &str, efectivo| {
            insertar_id(db,
            "INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,?,?,?,TRUE,TRUE,?)",(empresa,codigo,codigo,clase,efectivo)).unwrap()
        };
        let banco = cuenta(db, "110", "activo", true);
        let patrimonio = cuenta(db, "310", "patrimonio", false);
        let caja = insertar_id(db,"INSERT INTO cb_cuentas (id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'BAN','Banco','banco','USD',12345)",(empresa,sucursal)).unwrap();
        let asiento=insertar_id(db,"INSERT INTO co_asientos (id_empresa,id_periodo,numero,fecha,concepto,total) VALUES (?,?,1,'2026-12-20','Apertura de prueba',12345)",(empresa,periodo)).unwrap();
        db.exec_drop("INSERT INTO co_lineas (id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,12345,0),(?,?,?,0,12345)",(empresa,asiento,banco,empresa,asiento,patrimonio)).unwrap();
        let directorio = PathBuf::from(env::var_os("AITROL_PRUEBA_RESPALDO_DIR").unwrap());
        let archivo = directorio.join(format!("aitrol-respaldo-{pid}.dump"));
        let incompleto = directorio.join(format!("aitrol-incompleto-{pid}.dump"));
        let informe = crear(&mut origen, &herramientas, &archivo).unwrap();
        assert_eq!(
            verificar_archivo(&herramientas, &archivo).unwrap().sha256,
            informe.sha256
        );
        assert!(crear(&mut origen, &herramientas, &archivo).is_err());
        assert_eq!(huella(&archivo).unwrap().sha256, informe.sha256);
        let datos = fs::read(&archivo).unwrap();
        File::options()
            .create_new(true)
            .write(true)
            .open(&incompleto)
            .unwrap()
            .write_all(&datos[..datos.len() / 2])
            .unwrap();
        assert!(verificar_archivo(&herramientas, &incompleto).is_err());
        assert!(restaurar(&mut destino, &herramientas, &incompleto).is_err());
        assert!(destino.vacia().unwrap());
        let recuperado = restaurar(&mut destino, &herramientas, &archivo).unwrap();
        assert_eq!(recuperado.sha256, informe.sha256);
        assert!(restaurar(&mut destino, &herramientas, &archivo).is_err());

        let tablas = |db: &mut Conexion| {
            db.exec::<String,_>("SELECT c.relname FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname='public' AND c.relkind IN ('r','v') ORDER BY c.relname",()).unwrap()
        };
        let nombres = tablas(&mut origen.conexion);
        assert!(nombres.len() >= 147);
        assert_eq!(nombres, tablas(&mut destino.conexion));
        let citar = |nombre: &str| format!("\"{}\"", nombre.replace('"', "\"\""));
        let mut filas = 0usize;
        for tabla in &nombres {
            let consulta = format!(
                "SELECT to_jsonb(t)::text FROM public.{} t ORDER BY 1",
                citar(tabla)
            );
            let datos: Vec<String> = origen.conexion.exec(&consulta, ()).unwrap();
            let restaurados: Vec<String> = destino.conexion.exec(&consulta, ()).unwrap();
            assert_eq!(datos.len(), restaurados.len(), "{tabla}");
            assert!(datos == restaurados, "Diferencia de datos en {tabla}");
            filas += datos.len();
        }
        let secuencias = |db: &mut Conexion| {
            db.exec::<(String,String),_>("SELECT n.nspname,c.relname FROM pg_sequence s JOIN pg_class c ON c.oid=s.seqrelid JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname IN ('public','aitrol_datos') ORDER BY n.nspname,c.relname",()).unwrap()
        };
        let nombres_secuencias = secuencias(&mut origen.conexion);
        assert!(nombres_secuencias.len() >= 120);
        assert_eq!(nombres_secuencias, secuencias(&mut destino.conexion));
        for (espacio, nombre) in &nombres_secuencias {
            let consulta = format!(
                "SELECT last_value,is_called FROM {}.{}",
                citar(espacio),
                citar(nombre)
            );
            assert_eq!(
                origen
                    .conexion
                    .exec_first::<(i64, bool), _>(&consulta, ())
                    .unwrap(),
                destino
                    .conexion
                    .exec_first::<(i64, bool), _>(&consulta, ())
                    .unwrap(),
                "{nombre}"
            );
        }
        assert_eq!(
            destino
                .conexion
                .exec_first::<i64, _>(
                    "SELECT saldo FROM cb_cuentas WHERE id=? AND id_empresa=?",
                    (caja, empresa)
                )
                .unwrap(),
            Some(12345)
        );
        assert_eq!(destino.conexion.exec_first::<(i64,i64),_>("SELECT SUM(debe)::bigint,SUM(haber)::bigint FROM co_lineas WHERE id_asiento=? AND id_empresa=?",(asiento,empresa)).unwrap(),Some((12345,12345)));
        println!(
            "Respaldo de {} bytes: {} tablas, {} filas y {} secuencias conciliadas.",
            informe.bytes,
            nombres.len(),
            filas,
            nombres_secuencias.len()
        );
    }
}
