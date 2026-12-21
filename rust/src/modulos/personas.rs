use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};

use crate::{
    modulos::configuracion::administracion::{self, Acceso, Error, Sesion},
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

const ESCRITURA: &[&str] = &["escribir", "actualizar"];
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
type Ventanas = HashMap<u64, (Instant, u8)>;
static SOLICITUDES: LazyLock<Mutex<Ventanas>> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone, Copy, PartialEq, Eq)]
enum Formulario {
    Clientes,
    Proveedores,
    Usuarios,
    Empleados,
    Nomina,
    DestinatarioGuia,
}

impl Formulario {
    fn desde(clave: &str) -> Option<Self> {
        Some(match clave {
            "clientes" => Self::Clientes,
            "proveedores" => Self::Proveedores,
            "usuarios" => Self::Usuarios,
            "empleados" => Self::Empleados,
            "nomina-tributaria" => Self::Nomina,
            "guia-destinatario" => Self::DestinatarioGuia,
            _ => return None,
        })
    }

    fn acceso(self) -> Acceso {
        match self {
            Self::Clientes => Acceso::PermisoAlguno("clientes.lista", ESCRITURA),
            Self::Proveedores => Acceso::PermisoAlguno("proveedores.lista", ESCRITURA),
            Self::Usuarios => Acceso::Empresa,
            Self::Empleados => Acceso::OperativoAlguno("rrhh.empleados.index", ESCRITURA),
            Self::Nomina => Acceso::PermisoAlguno("tributario.formulario-107.index", ESCRITURA),
            Self::DestinatarioGuia => Acceso::Operativo("inventarios.movimientos.index", "escribir"),
        }
    }

    fn ruta(self) -> &'static str {
        match self {
            Self::Clientes => "/clientes",
            Self::Proveedores => "/proveedores",
            Self::Usuarios => "/configuraciones/usuarios",
            Self::Empleados => "/rrhh/empleados",
            Self::Nomina => "/tributario/formulario-107",
            Self::DestinatarioGuia => "/inventarios/movimientos",
        }
    }
}

pub fn rutas() -> Router<Estado> {
    Router::new().route("/personas/formularios/{formulario}", post(buscar))
}

fn tipo_identificacion(tipo: u64) -> &'static str {
    match tipo {
        1 => "cedula",
        2 => "ruc",
        _ => "pasaporte",
    }
}

fn limitar(usuario: u64) -> Result<bool, Error> {
    let ahora = Instant::now();
    let mut ventanas = SOLICITUDES.lock().map_err(|_| Error::Base)?;
    ventanas.retain(|_, (inicio, _)| ahora.duration_since(*inicio) < Duration::from_secs(60));
    let (_, solicitudes) = ventanas.entry(usuario).or_insert((ahora, 0));
    if *solicitudes >= 60 {
        return Ok(false);
    }
    *solicitudes += 1;
    Ok(true)
}

async fn buscar(
    State(estado): State<Estado>,
    Path(clave): Path<String>,
    request: Request,
) -> Response {
    let Some(formulario) = Formulario::desde(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, formulario.acceso(), true, move |db, sesion| {
        if !limitar(sesion.cuenta.usuario.id)? {
            return Ok((StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "60")]).into_response());
        }
        let q = datos["q"].as_str().unwrap_or_default().trim().to_ascii_uppercase();
        if !(3..=30).contains(&q.len()) || !q.as_bytes()[0].is_ascii_alphanumeric()
            || !q.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(Error::Campo("q", "Ingresa una identificación válida."));
        }
        let exacta = datos.get("exacta").map(|v| administracion::bandera(v)
            .ok_or(Error::Campo("exacta", "La opción debe ser booleana."))).transpose()?.unwrap_or(false);
        let tipo = match datos["tipo"].as_str().unwrap_or_default() {
            "cedula" => 1,
            "ruc" if formulario != Formulario::Nomina => 2,
            "pasaporte" => 3,
            "" if !exacta => 0,
            _ => return Err(Error::Campo("tipo", "Selecciona un tipo de identificación válido.")),
        };
        let data = if exacta {
            if !crate::identificacion::formato_valido(tipo_identificacion(tipo), &q).unwrap_or(false) {
                return Err(Error::Campo("q", "La identificación no cumple el formato seleccionado."));
            }
            buscar_exacta(db, &sesion, formulario, tipo, &q, &datos)?.ok_or(NO_ENCONTRADO)?
        } else {
            let filas: Vec<(String, u64, String)> = db.exec(
                "SELECT identificacion,id_tipo_identificacion,TRIM(CONCAT(COALESCE(nombre,''),' ',COALESCE(apellido,''))) FROM personas
                 WHERE identificacion LIKE ? AND id_tipo_identificacion IN (1,2,3) AND (?=0 OR id_tipo_identificacion=?)
                 AND (? OR id_tipo_identificacion<>2) ORDER BY identificacion,id_tipo_identificacion LIMIT 8",
                (format!("{q}%"), tipo, tipo, formulario != Formulario::Nomina),
            )?;
            json!(filas.into_iter().map(|(identificacion,tipo,nombre)| json!({"identificacion":identificacion,"tipo_identificacion":tipo_identificacion(tipo),"nombre":nombre})).collect::<Vec<_>>())
        };
        Ok(([(header::CACHE_CONTROL,"private, no-store")], Json(json!({"data":data}))).into_response())
    }).await
}

type Registro = (u64, Option<u64>, String, bool, bool, Option<u64>);

fn registro(
    db: &mut Conexion,
    sesion: &Sesion,
    formulario: Formulario,
    tipo: u64,
    numero: &str,
    datos: &Value,
) -> Result<Option<Registro>, Error> {
    let empresa = sesion.empresa;
    let fila = match formulario {
        Formulario::Clientes => db.exec_first(
            "SELECT c.id,c.id_persona,TRIM(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))),c.activo,c.deleted_at IS NOT NULL,NULL
             FROM erp_clientes c JOIN personas p ON p.id=c.id_persona WHERE c.id_empresa=? AND p.id_tipo_identificacion=? AND p.identificacion=? ORDER BY c.id LIMIT 1",
            (empresa,tipo,numero))?,
        Formulario::Proveedores => db.exec_first(
            "SELECT r.id,r.id_persona,r.nombre,r.activo,r.deleted_at IS NOT NULL,NULL FROM erp_proveedores r
             LEFT JOIN personas p ON p.id=r.id_persona WHERE r.id_empresa=? AND ((r.tipo_identificacion=? AND r.identificacion=?) OR (p.id_tipo_identificacion=? AND p.identificacion=?)) ORDER BY r.id LIMIT 1",
            (empresa,tipo_identificacion(tipo),numero,tipo,numero))?,
        Formulario::Usuarios => db.exec_first(
            "SELECT u.id,u.id_persona,u.name,u.activo,FALSE,NULL FROM users u JOIN personas p ON p.id=u.id_persona
             WHERE u.id_empresa=? AND p.id_tipo_identificacion=? AND p.identificacion=? ORDER BY u.id LIMIT 1",(empresa,tipo,numero))?,
        Formulario::Empleados => db.exec_first(
            "SELECT e.id,e.id_persona,e.nombre,(e.salida IS NULL OR e.salida>=CURRENT_DATE),FALSE,e.id_sucursal FROM rh_empleados e LEFT JOIN personas p ON p.id=e.id_persona
             WHERE e.id_empresa=? AND ((p.id_tipo_identificacion=? AND p.identificacion=?) OR (e.id_persona IS NULL AND UPPER(e.identificacion)=?)) ORDER BY CASE WHEN e.id_sucursal=? THEN 0 ELSE 1 END,e.id LIMIT 1",(empresa,tipo,numero,numero,sesion.sucursal()?))?,
        Formulario::Nomina => {
            let ejercicio = administracion::entero(&datos["ejercicio"]).and_then(|v|u16::try_from(v).ok()).unwrap_or(sesion.periodo(db)?);
            db.exec_first("SELECT id,NULL,nombre,TRUE,FALSE,NULL FROM tr_nomina WHERE id_empresa=? AND ejercicio=? AND identificacion=?", (empresa,ejercicio,numero))?
        }
        Formulario::DestinatarioGuia => None,
    };
    Ok(fila)
}

/// Resuelve los nombres de los directorios de la empresa antes del catálogo global.
pub(in crate::modulos) fn nombre_destinatario_guia(
    db: &mut Conexion, empresa: u64, tipo: &str, numero: &str,
) -> Result<Option<String>, Error> {
    let id_tipo = match tipo {
        "cedula" => 1u64,
        "ruc" => 2,
        "pasaporte" => 3,
        _ => return Err(Error::Campo("tipo_identificacion","Selecciona un tipo de identificación válido.")),
    };
    if let Some(nombre) = db.exec_first::<String,_>(
        "SELECT TRIM(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))) FROM erp_clientes c JOIN personas p ON p.id=c.id_persona
         WHERE c.id_empresa=? AND c.activo AND c.deleted_at IS NULL AND p.id_tipo_identificacion=? AND p.identificacion=? ORDER BY c.id LIMIT 1",
        (empresa,id_tipo,numero),
    )? {
        return Ok(Some(nombre));
    }
    if let Some(nombre) = db.exec_first::<String,_>(
        "SELECT r.nombre FROM erp_proveedores r LEFT JOIN personas p ON p.id=r.id_persona
         WHERE r.id_empresa=? AND r.activo AND r.deleted_at IS NULL AND ((r.tipo_identificacion=? AND r.identificacion=?) OR (p.id_tipo_identificacion=? AND p.identificacion=?)) ORDER BY r.id LIMIT 1",
        (empresa,tipo,numero,id_tipo,numero),
    )? {
        return Ok(Some(nombre));
    }
    Ok(db.exec_first(
        "SELECT TRIM(CONCAT(COALESCE(nombre,''),' ',COALESCE(apellido,''))) FROM personas WHERE id_tipo_identificacion=? AND identificacion=?",
        (id_tipo,numero),
    )?)
}

fn perfil(
    db: &mut Conexion,
    id: Option<u64>,
    tipo: u64,
    numero: &str,
    formulario: Formulario,
) -> Result<Option<Value>, Error> {
    let objeto = db.sql("JSON_OBJECT", "JSON_BUILD_OBJECT");
    let nombres = "'nombre',TRIM(CONCAT(COALESCE(nombre,''),' ',COALESCE(apellido,''))),'nombres',nombre,'apellidos',apellido,'primer_nombre',primer_nombre,'segundo_nombre',segundo_nombre,'primer_apellido',primer_apellido,'segundo_apellido',segundo_apellido";
    let contacto = "'email',email,'telefono',telefono,'celular',celular,'direccion',direccion,'fecha_nacimiento',fecha_nacimiento,'id_ciudad',id_ciudad,'urbanizacion',urbanizacion,'etapa',etapa,'manzana',manzana,'villa',villa,'referencia',referencia";
    let columnas = if formulario == Formulario::Nomina {
        "'nombre',TRIM(CONCAT(COALESCE(nombre,''),' ',COALESCE(apellido,'')))".to_owned()
    } else {
        format!("{nombres},{contacto}")
    };
    let sql = format!("SELECT {objeto}({columnas}) FROM personas WHERE ");
    let fila: Option<String> = if let Some(id) = id {
        db.exec_first(format!("{sql}id=?"), (id,))?
    } else {
        db.exec_first(
            format!("{sql}id_tipo_identificacion=? AND identificacion=?"),
            (tipo, numero),
        )?
    };
    fila.map(|fila| serde_json::from_str(&fila).map_err(|_| Error::Base))
        .transpose()
}

pub(in crate::modulos) fn completar_directorio(
    db: &mut Conexion,
    datos: &mut HashMap<String, String>,
) -> Result<(), Error> {
    let mut entrada = json!(datos);
    completar_alta(db, &mut entrada, Formulario::Clientes)?;
    for (campo, valor) in entrada.as_object().ok_or(Error::Base)? {
        if let Some(valor) = valor.as_str() {
            datos.insert(campo.clone(), valor.to_owned());
        } else if let Some(valor) = valor.as_u64() {
            datos.insert(campo.clone(), valor.to_string());
        }
    }
    Ok(())
}

pub(in crate::modulos) fn completar_usuario(db: &mut Conexion, datos: &mut Value) -> Result<(), Error> {
    completar_alta(db, datos, Formulario::Usuarios)
}

pub(in crate::modulos) fn completar_empleado(db: &mut Conexion, datos: &mut Value) -> Result<(), Error> {
    completar_alta(db, datos, Formulario::Empleados)
}

fn completar_alta(
    db: &mut Conexion,
    datos: &mut Value,
    formulario: Formulario,
) -> Result<(), Error> {
    let Some(numero) = datos["identificacion"]
        .as_str()
        .map(|v| v.trim().to_ascii_uppercase())
        .filter(|v| !v.is_empty())
    else {
        return Ok(());
    };
    let tipo = match datos["tipo_identificacion"]
        .as_str()
        .filter(|v| !v.is_empty())
    {
        Some("cedula") => 1,
        Some("ruc") => 2,
        Some("pasaporte") => 3,
        None if formulario == Formulario::Empleados => {
            match (numero.len(), numero.bytes().all(|b| b.is_ascii_digit())) {
                (10, true) => 1,
                (13, true) => 2,
                _ => 3,
            }
        }
        _ => return Ok(()),
    };
    if !crate::identificacion::formato_valido(tipo_identificacion(tipo), &numero).unwrap_or(false) {
        return Ok(());
    }
    let Some(persona) = perfil(db, None, tipo, &numero, formulario)? else {
        return Ok(());
    };
    let nombre_ingresado = [
        "nombres",
        "apellidos",
        "nombre",
        "name",
        "primer_nombre",
        "segundo_nombre",
        "primer_apellido",
        "segundo_apellido",
    ]
    .iter()
    .any(|campo| datos[*campo].as_str().is_some_and(|v| !v.trim().is_empty()));
    if !nombre_ingresado {
        let campo_nombre = if formulario == Formulario::Empleados {
            "nombre"
        } else {
            "nombres"
        };
        for campo in [
            campo_nombre,
            "apellidos",
            "primer_nombre",
            "segundo_nombre",
            "primer_apellido",
            "segundo_apellido",
        ] {
            if !persona[campo].is_null() {
                datos[campo] = persona[campo].clone();
            }
        }
    }
    for campo in [
        "telefono",
        "celular",
        "direccion",
        "fecha_nacimiento",
        "id_ciudad",
        "urbanizacion",
        "etapa",
        "manzana",
        "villa",
        "referencia",
        "email",
    ] {
        let destino = match (formulario, campo) {
            (Formulario::Usuarios, "email") => "email_contacto",
            (Formulario::Empleados, "email") => "correo_personal",
            (Formulario::Empleados, "telefono" | "direccion" | "id_ciudad") => campo,
            (Formulario::Empleados, _) => continue,
            _ => campo,
        };
        if (datos[destino].is_null()
            || datos[destino].as_str().is_some_and(|v| v.trim().is_empty()))
            && !persona[campo].is_null()
        {
            datos[destino] = persona[campo].clone();
        }
    }
    Ok(())
}

fn buscar_exacta(
    db: &mut Conexion,
    sesion: &Sesion,
    formulario: Formulario,
    tipo: u64,
    numero: &str,
    datos: &Value,
) -> Result<Option<Value>, Error> {
    if formulario == Formulario::DestinatarioGuia {
        let tipo = tipo_identificacion(tipo);
        return Ok(nombre_destinatario_guia(db,sesion.empresa,tipo,numero)?.map(|nombre| {
            json!({"identificacion":numero,"tipo_identificacion":tipo,"nombre":nombre,"origen":"documento"})
        }));
    }
    let existente = registro(db, sesion, formulario, tipo, numero, datos)?;
    let otra_sucursal = match &existente {
        Some((_, _, _, _, _, Some(sucursal))) if formulario == Formulario::Empleados => {
            *sucursal != sesion.sucursal()?
        }
        _ => false,
    };
    if otra_sucursal {
        return Ok(Some(
            json!({"identificacion":numero,"tipo_identificacion":tipo_identificacion(tipo),"origen":"registro","registro":{"otra_sucursal":true}}),
        ));
    }
    let persona = perfil(
        db,
        existente.as_ref().and_then(|r| r.1),
        tipo,
        numero,
        formulario,
    )?;
    let mut resultado = match (persona, &existente) {
        (Some(persona), _) => persona,
        (None, Some((_, _, nombre, _, _, _))) => json!({"nombre":nombre,"nombres":nombre}),
        (None, None) => return Ok(None),
    };
    // Los datos de acceso, nómina, historia clínica y adjuntos permanecen en su módulo.
    resultado["identificacion"] = json!(numero);
    resultado["tipo_identificacion"] = json!(tipo_identificacion(tipo));
    resultado["origen"] = json!(if existente.is_some() {
        "registro"
    } else {
        "personas"
    });
    if let Some((id, _, nombre, activo, eliminado, _)) = existente {
        let leer = match formulario {
            Formulario::Clientes => sesion.cuenta.permiso("clientes.lista", "leer"),
            Formulario::Proveedores => sesion.cuenta.permiso("proveedores.lista", "leer"),
            Formulario::Empleados => sesion.cuenta.permiso("rrhh.empleados.index", "leer"),
            Formulario::Usuarios => true,
            Formulario::Nomina => false,
            Formulario::DestinatarioGuia => false,
        };
        resultado["registro"] = json!({"id":id,"nombre":nombre,"activo":activo,"eliminado":eliminado,"url":(leer&&!eliminado).then(||format!("{}/{id}",formulario.ruta()))});
    }
    Ok(Some(resultado))
}
