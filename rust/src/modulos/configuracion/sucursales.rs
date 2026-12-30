use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{FromRequest, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};

use crate::{
    modulos::panel::{
        infraestructura::{self, Cuenta},
        presentacion,
    },
    nativo::{
        Estado, datos_web, error_json, espera_json, host_valido, id_sesion, idioma, origen_valido,
        redireccion_web,
    },
    persistencia::{Conexion, Consulta},
};

use super::{persistencia::marca, vista};

pub const RUTA_SUCURSALES: &str = "/configuraciones/sucursales";
const MENU: &str = "configuracion.sucursales.index";
const CAMPOS: [&str; 5] = [
    "codigo",
    "nombre",
    "direccion",
    "establecimiento_sri",
    "punto_emision_sri",
];

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_SUCURSALES, get(listar).post(crear))
        .route("/configuraciones/sucursales/crear", get(nueva))
        .route(
            "/configuraciones/sucursales/{sucursal}",
            get(detalle).put(editar).post(editar_formulario),
        )
        .route(
            "/configuraciones/sucursales/{sucursal}/editar",
            get(formulario),
        )
}

pub type Sucursal = (
    u64,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);
type Campos = HashMap<String, String>;

enum Pantalla {
    Lista(String),
    Ficha(u64),
    Formulario(Option<u64>),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ErrorCampo(pub &'static str, pub &'static str);

#[derive(Debug)]
enum Error {
    Estado(StatusCode),
    Campos(Vec<ErrorCampo>),
    Base,
}

impl From<mysql::Error> for Error {
    fn from(_: mysql::Error) -> Self {
        Self::Base
    }
}

async fn listar(State(estado): State<Estado>, headers: HeaderMap, Query(filtros): Query<Campos>) -> Response {
    let q = filtros.get("q").map_or("", |valor| valor.trim());
    pagina(&estado, headers, Pantalla::Lista(q.to_owned()), None).await
}

fn coincide(sucursal: &Sucursal, filtro: &str) -> bool {
    let serie = format!("{}-{}", sucursal.4.as_deref().unwrap_or(""), sucursal.5.as_deref().unwrap_or(""));
    [&sucursal.1, &sucursal.2, sucursal.3.as_deref().unwrap_or(""), serie.as_str()]
        .iter().any(|dato| dato.to_lowercase().contains(filtro))
}

async fn nueva(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    pagina(&estado, headers, Pantalla::Formulario(None), None).await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let Some(id) = id_sucursal(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    pagina(&estado, headers, Pantalla::Ficha(id), None).await
}

async fn formulario(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let Some(id) = id_sucursal(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    pagina(&estado, headers, Pantalla::Formulario(Some(id)), None).await
}

fn id_sucursal(id: &str) -> Option<u64> {
    id.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| id.parse::<i64>().ok())
        .flatten()
        .filter(|id| *id > 0)
        .map(|id| id as u64)
}

fn cuenta_administradora(db: &mut Conexion, usuario: u64) -> Result<(Cuenta, u64), Error> {
    let cuenta = Cuenta::cargar(db, usuario)?.ok_or(Error::Estado(StatusCode::UNAUTHORIZED))?;
    let empresa = cuenta
        .empresa
        .filter(|_| cuenta.usuario.administrador)
        .ok_or(Error::Estado(StatusCode::FORBIDDEN))?;
    Ok((cuenta, empresa.id))
}

fn consultar(
    db: &mut impl Consulta,
    empresa: u64,
    sucursal: Option<u64>,
) -> mysql::Result<Vec<Sucursal>> {
    let fecha_creacion = db.sql(
        "CAST(DATE(s.created_at - INTERVAL 5 HOUR) AS CHAR)",
        "to_char(s.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD')",
    );
    let fecha_edicion = db.sql(
        "CAST(DATE(s.updated_at - INTERVAL 5 HOUR) AS CHAR)",
        "to_char(s.updated_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD')",
    );
    let mut sql = format!("SELECT s.id,s.codigo,s.nombre,s.direccion,s.establecimiento_sri,s.punto_emision_sri,
        creador.name,{fecha_creacion},editor.name,CASE WHEN s.id_usuario_modificacion IS NOT NULL THEN {fecha_edicion} END
        FROM erp_sucursales s LEFT JOIN users creador ON creador.id = s.id_usuario_creacion AND creador.id_empresa = s.id_empresa
        LEFT JOIN users editor ON editor.id = s.id_usuario_modificacion AND editor.id_empresa = s.id_empresa
        WHERE s.id_empresa = ?");
    if let Some(id) = sucursal {
        sql.push_str(" AND s.id = ?");
        db.exec(sql, (empresa, id))
    } else {
        sql.push_str(" ORDER BY s.nombre,s.id");
        db.exec(sql, (empresa,))
    }
}

async fn pagina(
    estado: &Estado,
    headers: HeaderMap,
    pantalla: Pantalla,
    invalido: Option<(Campos, Vec<ErrorCampo>)>,
) -> Response {
    if !host_valido(estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(usuario) = id_sesion(estado, &headers) else {
        return sin_sesion(&headers);
    };
    let seleccion = estado.contexto(&headers);
    let base = estado.base.clone();
    let idioma = idioma(estado, &headers);
    let piloto = estado.piloto.clone();
    let nativo = estado.empresa_formularios.is_none();
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(base)?;
        let (cuenta, empresa) = cuenta_administradora(&mut db, usuario)?;
        let (_, anio) = infraestructura::fecha(&mut db)?;
        let seleccion = seleccion
            .filter(|(id, _, _)| *id == empresa)
            .map(|(_, id, periodo)| (id, periodo));
        let cabecera = cuenta.cabecera(&mut db, seleccion, anio)?;
        let id = match &pantalla {
            Pantalla::Lista(_) | Pantalla::Formulario(None) => None,
            Pantalla::Ficha(id) | Pantalla::Formulario(Some(id)) => Some(*id),
        };
        let mut registros = if matches!(&pantalla, Pantalla::Formulario(None)) {
            Vec::new()
        } else {
            consultar(&mut db, empresa, id)?
        };
        if id.is_some() && registros.is_empty() {
            return Err(Error::Estado(StatusCode::NOT_FOUND));
        }
        let (titulo, contenido) = match pantalla {
            Pantalla::Lista(q) => {
                let activo = nativo && piloto.permite_administracion(usuario, empresa);
                if activo && q.chars().count() > 160 {
                    return Err(Error::Estado(StatusCode::BAD_REQUEST));
                }
                if activo && !q.is_empty() {
                    let filtro = q.to_lowercase();
                    registros.retain(|fila| coincide(fila, &filtro));
                }
                let mut html = vista::listar_sucursales(&registros, activo.then_some(q.as_str()));
                if activo {
                    vista::montar_directorio(&mut html, RUTA_SUCURSALES);
                }
                ("Sucursales", html)
            }
            Pantalla::Ficha(_) => (
                "Detalle de sucursal",
                vista::detalle_sucursal(&registros[0]),
            ),
            Pantalla::Formulario(_) => {
                let titulo = if id.is_some() {
                    "Editar sucursal"
                } else {
                    "Nueva sucursal"
                };
                let valores = invalido
                    .as_ref()
                    .map(|(datos, errores)| (datos, errores.as_slice()));
                let mut html = vista::formulario_sucursal(titulo, registros.first(), valores);
                if nativo && piloto.permite_administracion(usuario, empresa) {
                    vista::montar_administracion(&mut html, "Ficha", RUTA_SUCURSALES);
                }
                (titulo, html)
            }
        };
        let status = if invalido.is_some() {
            StatusCode::UNPROCESSABLE_ENTITY
        } else {
            StatusCode::OK
        };
        Ok::<_, Error>(
            (
                status,
                presentacion::shell(&cabecera, idioma, titulo, MENU, &contenido),
            )
                .into_response(),
        )
    })
    .await;
    match resultado {
        Ok(Ok(respuesta)) => respuesta,
        Ok(Err(Error::Estado(StatusCode::UNAUTHORIZED))) => sin_sesion(&headers),
        Ok(Err(Error::Estado(status))) => status.into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    escritura(&estado, headers, None, req, false).await
}

async fn editar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    let Some(id) = id_sucursal(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    escritura(&estado, headers, Some(id), req, false).await
}

async fn editar_formulario(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    let Some(id) = id_sucursal(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    escritura(&estado, headers, Some(id), req, true).await
}

fn sin_sesion(headers: &HeaderMap) -> Response {
    if espera_json(headers) {
        StatusCode::UNAUTHORIZED.into_response()
    } else {
        redireccion_web("/")
    }
}

async fn datos_sucursal(req: Request) -> Result<Campos, Response> {
    if !req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|tipo| tipo.to_str().ok())
        .is_some_and(|tipo| tipo.split(';').next() == Some("application/json"))
    {
        return datos_web(req).await;
    }
    let Json(datos) = Json::<Value>::from_request(req, &())
        .await
        .map_err(IntoResponse::into_response)?;
    let mut campos = Campos::new();
    for campo in CAMPOS {
        match datos.get(campo) {
            Some(Value::String(valor)) => {
                campos.insert(campo.into(), valor.clone());
            }
            Some(Value::Null) => {
                campos.insert(campo.into(), String::new());
            }
            None => {}
            _ => {
                return Err(error_json(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    campo,
                    "Ingresa un valor de texto.",
                ));
            }
        }
    }
    Ok(campos)
}

async fn escritura(
    estado: &Estado,
    headers: HeaderMap,
    id: Option<u64>,
    req: Request,
    simular_put: bool,
) -> Response {
    if !origen_valido(estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(usuario) = id_sesion(estado, &headers) else {
        return sin_sesion(&headers);
    };
    let datos = match datos_sucursal(req).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    if simular_put
        && !datos
            .get("_method")
            .is_some_and(|metodo| metodo.eq_ignore_ascii_case("PUT"))
    {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let base = estado.base.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let operacion = (|| {
            let mut db = Conexion::abrir(base)?;
            db.escritura(|db| {
                let (_, empresa) = cuenta_administradora(db, usuario)?;
                let activa: Option<u64> = db.exec_first(
                    "SELECT id FROM erp_empresas WHERE id = ? AND deleted_at IS NULL FOR UPDATE",
                    (empresa,),
                )?;
                if activa.is_none() {
                    return Err(Error::Estado(StatusCode::FORBIDDEN));
                }
                guardar_sucursal(db, empresa, usuario, id, &datos)
            })
        })();
        (operacion, datos)
    })
    .await;
    match resultado {
        Ok((Ok(_), _)) if espera_json(&headers) => {
            Json(json!({"message":"Sucursal guardada."})).into_response()
        }
        Ok((Ok(true), _)) => redireccion_web("/"),
        Ok((Ok(false), _)) => redireccion_web(RUTA_SUCURSALES),
        Ok((Err(Error::Estado(StatusCode::UNAUTHORIZED)), _)) => sin_sesion(&headers),
        Ok((Err(Error::Estado(status)), _)) => status.into_response(),
        Ok((Err(Error::Campos(errores)), datos)) if !espera_json(&headers) => {
            pagina(
                estado,
                headers,
                Pantalla::Formulario(id),
                Some((datos, errores)),
            )
            .await
        }
        Ok((Err(Error::Campos(errores)), _)) => {
            let campos: serde_json::Map<String, Value> = errores
                .iter()
                .map(|ErrorCampo(campo, mensaje)| ((*campo).to_owned(), json!([mensaje])))
                .collect();
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"message":errores[0].1,"errors":campos})),
            )
                .into_response()
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn leer<'a>(datos: &'a Campos, campo: &str) -> Option<&'a str> {
    datos
        .get(campo)
        .map(|valor| valor.trim())
        .filter(|valor| !valor.is_empty())
}

fn validar(datos: &Campos) -> Result<(), Error> {
    let mut errores = Vec::new();
    if !leer(datos, "codigo").is_some_and(|valor| {
        valor.len() <= 30
            && valor
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    }) {
        errores.push(ErrorCampo(
            "codigo",
            "Ingresa un código de sucursal válido.",
        ));
    }
    if !leer(datos, "nombre")
        .is_some_and(|valor| valor.chars().count() <= 120 && !valor.contains('\0'))
    {
        errores.push(ErrorCampo(
            "nombre",
            "Ingresa un nombre de hasta 120 caracteres.",
        ));
    }
    if leer(datos, "direccion")
        .is_some_and(|valor| valor.chars().count() > 255 || valor.contains('\0'))
    {
        errores.push(ErrorCampo(
            "direccion",
            "Ingresa una dirección de hasta 255 caracteres.",
        ));
    }
    let establecimiento = leer(datos, "establecimiento_sri");
    let punto = leer(datos, "punto_emision_sri");
    for (campo, valor, otro, mensaje) in [
        (
            "establecimiento_sri",
            establecimiento,
            punto,
            "Ingresa el establecimiento SRI para completar la serie.",
        ),
        (
            "punto_emision_sri",
            punto,
            establecimiento,
            "Ingresa el punto de emisión SRI para completar la serie.",
        ),
    ] {
        match valor {
            None if otro.is_some() => errores.push(ErrorCampo(campo, mensaje)),
            Some(valor) if !aitrol::fiscal::serie_valida(valor) => {
                errores.push(ErrorCampo(campo, "Ingresa tres dígitos entre 001 y 999."))
            }
            _ => {}
        }
    }
    if errores.is_empty() {
        Ok(())
    } else {
        Err(Error::Campos(errores))
    }
}

fn guardar_sucursal(
    db: &mut impl Consulta,
    empresa: u64,
    usuario: u64,
    id: Option<u64>,
    datos: &Campos,
) -> Result<bool, Error> {
    validar(datos)?;
    let mut codigo = leer(datos, "codigo").unwrap().to_ascii_uppercase();
    let nombre = leer(datos, "nombre").unwrap();
    let direccion = leer(datos, "direccion");
    let establecimiento = leer(datos, "establecimiento_sri");
    let punto = leer(datos, "punto_emision_sri");
    if let Some(id) = id {
        let actual: String = db
            .exec_first(
                "SELECT codigo FROM erp_sucursales WHERE id_empresa = ? AND id = ?",
                (empresa, id),
            )?
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if actual == "PRINCIPAL" {
            codigo = actual;
        }
    }
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM erp_sucursales WHERE id_empresa = ? AND codigo = ? AND id <> ? LIMIT 1",
            (empresa, &codigo, id.unwrap_or(0)),
        )?
        .is_some()
    {
        return Err(Error::Campos(vec![ErrorCampo(
            "codigo",
            "El código ya existe en esta empresa.",
        )]));
    }
    if let (Some(establecimiento), Some(punto)) = (establecimiento, punto) {
        if db.exec_first::<u64, _>("SELECT id FROM erp_sucursales WHERE id_empresa = ? AND establecimiento_sri = ? AND punto_emision_sri = ? AND id <> ? LIMIT 1",
            (empresa, establecimiento, punto, id.unwrap_or(0)))?.is_some() {
            return Err(Error::Campos(vec![ErrorCampo("punto_emision_sri", "Esta combinación de establecimiento y punto de emisión ya está asignada a otra sucursal de la empresa.")]));
        }
    }
    let marca = marca(db);
    if let Some(id) = id {
        let cambia_serie =
            datos.contains_key("establecimiento_sri") || datos.contains_key("punto_emision_sri");
        db.exec_drop(
            &format!(
                "UPDATE erp_sucursales SET codigo = ?, nombre = ?,
            direccion = CASE WHEN ? THEN ? ELSE direccion END,
            establecimiento_sri = CASE WHEN ? THEN ? ELSE establecimiento_sri END,
            punto_emision_sri = CASE WHEN ? THEN ? ELSE punto_emision_sri END,
            id_usuario_modificacion = ?, updated_at = {marca} WHERE id_empresa = ? AND id = ?"
            ),
            (
                codigo,
                nombre,
                datos.contains_key("direccion"),
                direccion,
                cambia_serie,
                establecimiento,
                cambia_serie,
                punto,
                usuario,
                empresa,
                id,
            ),
        )?;
        return Ok(false);
    }
    let primera = db
        .exec_first::<u64, _>(
            "SELECT id FROM erp_sucursales WHERE id_empresa = ? LIMIT 1",
            (empresa,),
        )?
        .is_none();
    db.exec_drop(&format!("INSERT INTO erp_sucursales (id_empresa,codigo,nombre,direccion,establecimiento_sri,punto_emision_sri,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?,?,?,?,?,?,{marca},{marca})"), (empresa, codigo, nombre, direccion, establecimiento, punto, usuario))?;
    Ok(primera)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn datos(codigo: &str, establecimiento: &str, punto: &str) -> Campos {
        [
            ("codigo", codigo),
            ("nombre", "Matriz"),
            ("direccion", "Av. Principal"),
            ("establecimiento_sri", establecimiento),
            ("punto_emision_sri", punto),
        ]
        .into_iter()
        .map(|(campo, valor)| (campo.into(), valor.into()))
        .collect()
    }

    #[test]
    fn la_serie_es_opcional_pero_exige_dos_codigos_entre_001_y_999() {
        assert!(validar(&datos("NORTE_2", "", "")).is_ok());
        assert!(validar(&datos("norte-2", "001", "999")).is_ok());
        assert!(
            matches!(validar(&datos("CENTRO", "", "007")), Err(Error::Campos(errores))
            if errores == [ErrorCampo("establecimiento_sri", "Ingresa el establecimiento SRI para completar la serie.")])
        );
        assert!(
            matches!(validar(&datos("Sin espacios", "000", "2")), Err(Error::Campos(errores))
            if errores.iter().map(|e| e.0).collect::<Vec<_>>() == ["codigo", "establecimiento_sri", "punto_emision_sri"])
        );
        assert_eq!(id_sucursal("342"), Some(342));
        assert_eq!(id_sucursal("+342"), None);
        assert_eq!(id_sucursal("18446744073709551615"), None);
    }

    #[test]
    fn las_vistas_escapan_los_datos_y_conservan_las_acciones_de_sucursal() {
        let sucursal: Sucursal = (
            7,
            "PRINCIPAL".into(),
            "<Matriz>".into(),
            None,
            Some("001".into()),
            Some("002".into()),
            Some("Administrador".into()),
            Some("2026-12-04".into()),
            None,
            None,
        );
        let listado = vista::listar_sucursales(std::slice::from_ref(&sucursal), None);
        assert!(!listado.contains("data-ajax-search"));
        assert!(coincide(&sucursal, "matriz"));
        assert!(coincide(&sucursal, "principal"));
        assert!(coincide(&sucursal, "001-002"));
        assert!(!coincide(&sucursal, "administrador"));
        let mut resultados = vista::listar_sucursales(&[], Some("<norte>"));
        vista::montar_directorio(&mut resultados, RUTA_SUCURSALES);
        assert!(resultados.contains("Administracion/Directorio"));
        assert!(resultados.contains("&lt;norte&gt;"));
        assert!(resultados.contains("No se encontraron sucursales"));
        assert!(!resultados.contains("<norte>"));
        assert!(listado.contains("001-002"));
        assert!(listado.contains("04/12/2026"));
        assert!(listado.contains("/configuraciones/sucursales/7/editar"));
        let detalle = vista::detalle_sucursal(&sucursal);
        assert!(detalle.contains("&lt;Matriz&gt;"));
        assert!(!detalle.contains("<Matriz>"));
        let formulario = vista::formulario_sucursal("Editar sucursal", Some(&sucursal), None);
        assert!(formulario.contains("name=\"_method\" value=\"PUT\""));
        assert!(formulario.contains("value=\"PRINCIPAL\" required readonly"));
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    #[ignore = "requiere el perfil PostgreSQL local de aitrol_pruebas"]
    fn sucursales_postgresql_separan_empresas_y_protegen_la_serie_y_principal() {
        use crate::{persistencia::Base, postgresql::Configuracion};

        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores: HashMap<_, _> = dotenvy::from_path_iter(perfil)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(Base::Postgres(Configuracion {
            biblioteca: valores["AITROL_LIBPQ"].clone().into(),
            host: valores["DB_HOST"].clone(),
            puerto: valores["DB_PORT"].parse().unwrap(),
            base: valores["DB_DATABASE"].clone(),
            usuario: valores["DB_USERNAME"].clone(),
            clave: valores["DB_PASSWORD"].clone(),
            ssl: "disable".into(),
        }))
        .unwrap();
        for sql in [
            "CREATE TEMP TABLE erp_empresas (id BIGINT PRIMARY KEY, razon_social TEXT NOT NULL, nombre_comercial TEXT, configuracion_inicial_pendiente BOOL NOT NULL, deleted_at TIMESTAMP)",
            "INSERT INTO pg_temp.erp_empresas VALUES (1, 'Empresa 1', NULL, FALSE, NULL), (2, 'Empresa 2', NULL, FALSE, NULL)",
            "CREATE TEMP TABLE users (id BIGINT PRIMARY KEY, id_empresa BIGINT, name TEXT NOT NULL, email TEXT NOT NULL, is_admin BOOL NOT NULL,
                is_admin_global BOOL NOT NULL DEFAULT FALSE, activo BOOL NOT NULL DEFAULT TRUE, debe_cambiar_clave BOOL NOT NULL DEFAULT FALSE, foto TEXT)",
            "INSERT INTO pg_temp.users (id,id_empresa,name,email,is_admin) VALUES (4,1,'Ana','ana@example.test',TRUE),(5,1,'Luis','luis@example.test',TRUE),(6,1,'Operador','operador@example.test',FALSE),(7,2,'Marta','marta@example.test',TRUE)",
            "CREATE TEMP TABLE permisos (id BIGINT, id_empresa BIGINT, opcion TEXT, accion TEXT)",
            "CREATE TEMP TABLE permiso_usuario (id_usuario BIGINT,id_permiso BIGINT,id_empresa BIGINT,permitido BOOL)",
            "CREATE TEMP TABLE rol_usuario (id_usuario BIGINT,id_rol BIGINT,id_empresa BIGINT)",
            "CREATE TEMP TABLE permiso_rol (id_permiso BIGINT,id_rol BIGINT,id_empresa BIGINT)",
            "CREATE TEMP TABLE erp_sucursales (id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY, id_empresa BIGINT NOT NULL,
                codigo VARCHAR(30) NOT NULL, nombre VARCHAR(120) NOT NULL, direccion VARCHAR(255), establecimiento_sri VARCHAR(3), punto_emision_sri VARCHAR(3),
                id_usuario_creacion BIGINT, id_usuario_modificacion BIGINT, created_at TIMESTAMP, updated_at TIMESTAMP,
                UNIQUE (id_empresa,codigo), UNIQUE (id_empresa,establecimiento_sri,punto_emision_sri))",
        ] { db.exec_drop(sql, ()).unwrap(); }

        assert_eq!(cuenta_administradora(&mut db, 4).unwrap().1, 1);
        assert!(matches!(
            cuenta_administradora(&mut db, 6),
            Err(Error::Estado(StatusCode::FORBIDDEN))
        ));
        assert!(matches!(
            cuenta_administradora(&mut db, 8),
            Err(Error::Estado(StatusCode::UNAUTHORIZED))
        ));
        assert!(
            db.escritura(|db| guardar_sucursal(db, 1, 4, None, &datos("principal", "001", "002")))
                .unwrap()
        );
        assert!(
            db.escritura(|db| guardar_sucursal(db, 2, 7, None, &datos("principal", "001", "002")))
                .unwrap()
        );
        assert!(
            !db.escritura(|db| guardar_sucursal(db, 1, 4, None, &datos("SUR", "001", "003")))
                .unwrap()
        );
        let primeras = consultar(&mut db, 1, None).unwrap();
        assert_eq!(primeras.len(), 2);
        let principal = primeras
            .iter()
            .find(|fila| fila.1 == "PRINCIPAL")
            .unwrap()
            .0;
        assert_eq!(consultar(&mut db, 2, Some(principal)).unwrap().len(), 0);
        assert!(matches!(
            db.escritura(|db| guardar_sucursal(
                db,
                2,
                7,
                Some(principal),
                &datos("NORTE", "002", "003")
            )),
            Err(Error::Estado(StatusCode::NOT_FOUND))
        ));
        assert!(
            matches!(db.escritura(|db| guardar_sucursal(db, 1, 4, None, &datos("Norte", "001", "002"))),
            Err(Error::Campos(errores)) if errores[0].0 == "punto_emision_sri")
        );
        assert!(
            matches!(db.escritura(|db| guardar_sucursal(db, 1, 4, None, &datos("sur", "002", "003"))),
            Err(Error::Campos(errores)) if errores[0].0 == "codigo")
        );
        assert_eq!(consultar(&mut db, 1, None).unwrap().len(), 2);

        let cambios = [
            ("codigo".into(), "CAMBIADO".into()),
            ("nombre".into(), "Matriz nueva".into()),
        ]
        .into_iter()
        .collect();
        db.escritura(|db| guardar_sucursal(db, 1, 5, Some(principal), &cambios))
            .unwrap();
        let fila = consultar(&mut db, 1, Some(principal))
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(
            (fila.1.as_str(), fila.2.as_str(), fila.3.as_deref()),
            ("PRINCIPAL", "Matriz nueva", Some("Av. Principal"))
        );
        assert_eq!(
            (
                fila.4.as_deref(),
                fila.5.as_deref(),
                fila.6.as_deref(),
                fila.8.as_deref()
            ),
            (Some("001"), Some("002"), Some("Ana"), Some("Luis"))
        );
        db.escritura(|db| guardar_sucursal(db, 1, 5, Some(principal), &datos("principal", "", "")))
            .unwrap();
        let fila = consultar(&mut db, 1, Some(principal))
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!((fila.4, fila.5), (None, None));
        let otra = consultar(&mut db, 2, None).unwrap().pop().unwrap();
        assert_eq!(
            (otra.4.as_deref(), otra.5.as_deref()),
            (Some("001"), Some("002"))
        );
    }
}
