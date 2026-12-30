use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};

use super::{
    configuracion::administracion::{self, Acceso, Error, Sesion, bandera, entero, opcional},
    empresas::insertar_id,
    panel::presentacion::cabecera_listado,
};
pub(super) mod api;
pub(crate) mod asientos;
pub(crate) mod balance;
mod catalogos_api;
pub(crate) mod consolidacion;
pub(in crate::modulos) mod control;
pub(crate) mod integracion;
pub(crate) mod libros;
pub(crate) mod otros_reportes;
pub(crate) mod planificacion;
pub(crate) mod reportes_periodo;
use crate::{
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

pub const RUTA_CUENTAS: &str = "/contabilidad/cuentas";
pub const RUTA_PERIODOS: &str = "/contabilidad/periodos";
pub const RUTA_CENTROS: &str = "/contabilidad/centros-costos";
const CLASES: &[(&str, &str)] = &[
    ("activo", "Activo"),
    ("pasivo", "Pasivo"),
    ("patrimonio", "Patrimonio"),
    ("ingreso", "Ingreso"),
    ("gasto", "Gasto"),
];

pub fn rutas() -> Router<Estado> {
    let cuentas = Router::new()
        .route(RUTA_CUENTAS, get(indice).post(guardar))
        .route("/contabilidad/cuentas/crear", get(crear))
        .route(
            "/contabilidad/cuentas/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route("/contabilidad/cuentas/{registro}/editar", get(editar))
        .route("/contabilidad/cuentas/codigo-auxiliar", get(sugerir))
        .route("/contabilidad/cuentas/opciones/cuentas", get(opciones))
        .layer(Extension(Seccion::Cuentas));
    let periodos = Router::new()
        .route(RUTA_PERIODOS, get(indice).post(guardar))
        .route("/contabilidad/periodos/crear", get(crear))
        .route("/contabilidad/periodos/{registro}", get(detalle))
        .route(
            "/contabilidad/periodos/{registro}/cerrar",
            get(editar).post(actualizar),
        )
        .route("/contabilidad/periodos/opciones/cuentas", get(opciones))
        .layer(Extension(Seccion::Periodos));
    let centros = Router::new()
        .route(RUTA_CENTROS, get(indice).post(guardar))
        .route("/contabilidad/centros-costos/crear", get(crear))
        .route(
            "/contabilidad/centros-costos/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route(
            "/contabilidad/centros-costos/{registro}/editar",
            get(editar),
        )
        .layer(Extension(Seccion::Centros));
    cuentas
        .merge(periodos)
        .merge(centros)
        .merge(catalogos_api::rutas())
        .merge(asientos::rutas())
        .merge(balance::rutas())
        .merge(integracion::rutas())
        .merge(libros::rutas())
        .merge(otros_reportes::rutas())
        .merge(reportes_periodo::rutas())
        .merge(consolidacion::rutas())
        .merge(planificacion::rutas())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Seccion {
    Cuentas,
    Periodos,
    Centros,
}

impl Seccion {
    fn ruta(self) -> &'static str {
        match self {
            Self::Cuentas => RUTA_CUENTAS,
            Self::Periodos => RUTA_PERIODOS,
            Self::Centros => RUTA_CENTROS,
        }
    }

    fn permiso(self) -> &'static str {
        match self {
            Self::Cuentas => "contabilidad.cuentas.index",
            Self::Periodos => "contabilidad.periodos.index",
            Self::Centros => "contabilidad.centros-costos.index",
        }
    }

    fn titulo(self) -> &'static str {
        match self {
            Self::Cuentas => "Plan de cuentas",
            Self::Periodos => "Períodos contables",
            Self::Centros => "Centros de costos",
        }
    }

    fn nuevo(self) -> &'static str {
        match self {
            Self::Cuentas => "Nueva cuenta auxiliar",
            Self::Periodos => "Nuevo período",
            Self::Centros => "Nuevo centro de costos",
        }
    }

    fn cambio(self) -> (&'static str, &'static str) {
        match self {
            Self::Cuentas => ("editar", "Editar cuenta"),
            Self::Periodos => ("cerrar", "Cerrar período"),
            Self::Centros => ("editar", "Editar centro de costos"),
        }
    }

    fn tabla(self) -> &'static str {
        match self {
            Self::Cuentas => "co_cuentas",
            Self::Periodos => "co_periodos",
            Self::Centros => "co_centros_costos",
        }
    }

    fn columnas(self) -> &'static str {
        match self {
            Self::Cuentas => {
                "'codigo', codigo, 'clase', clase, 'id_padre', id_padre, 'auxiliar', auxiliar, 'efectivo', efectivo, 'activo', activo"
            }
            Self::Periodos => {
                "'desde', desde, 'hasta', hasta, 'cerrado_at', cerrado_at, 'motivo', motivo_cierre"
            }
            Self::Centros => "'codigo', codigo, 'descripcion', descripcion, 'activo', activo",
        }
    }

    fn orden(self) -> &'static str {
        match self {
            Self::Periodos => "desde DESC, id DESC",
            _ => "codigo, id",
        }
    }

    fn estado(self, fila: &Value) -> &'static str {
        if self == Self::Periodos {
            if fila["cerrado_at"].is_null() {
                "Abierto"
            } else {
                "Cerrado"
            }
        } else if bandera(&fila["activo"]) == Some(true) {
            "Activo"
        } else {
            "Inactivo"
        }
    }

    fn modificable(self, fila: &Value) -> bool {
        match self {
            Self::Cuentas => bandera(&fila["auxiliar"]) == Some(true),
            Self::Periodos => fila["cerrado_at"].is_null(),
            Self::Centros => true,
        }
    }
}

fn convertir(fila: &str) -> Result<Value, Error> {
    serde_json::from_str(fila).map_err(|_| Error::Base)
}

fn sql_filas(db: &Conexion, seccion: Seccion) -> String {
    let json = db.sql("JSON_OBJECT", "json_build_object");
    format!(
        "SELECT {json}('id', id, 'nombre', nombre, {}) FROM {} WHERE id_empresa = ?",
        seccion.columnas(),
        seccion.tabla()
    )
}

fn fila(db: &mut Conexion, empresa: u64, seccion: Seccion, id: u64) -> Result<Value, Error> {
    validar_id(id).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    db.exec_first::<String, _>(
        format!("{} AND id = ?", sql_filas(db, seccion)),
        (empresa, id),
    )?
    .ok_or(Error::Estado(StatusCode::NOT_FOUND))
    .and_then(|fila| convertir(&fila))
}

fn validar_id(id: u64) -> Option<u64> {
    (1..=999_999_999_999_999_999).contains(&id).then_some(id)
}

fn obligatorio<'a>(valor: &'a Value, campo: &'static str, max: usize) -> Result<&'a str, Error> {
    opcional(valor, campo, max)?.ok_or(Error::Campo(campo, "Completa este campo."))
}

fn id_padre(valor: &Value) -> Result<u64, Error> {
    entero(valor).and_then(validar_id).ok_or(Error::Campo(
        "id_padre",
        "Selecciona la cuenta de grupo superior.",
    ))
}

fn texto(fila: &Value, campo: &str) -> String {
    e(fila[campo].as_str().unwrap_or_default())
}

fn filtro(q: &HashMap<String, String>) -> Result<(&str, u64, u64), Error> {
    let busqueda = q.get("q").map_or("", |valor| valor.trim());
    if busqueda.chars().count() > 120 {
        return Err(Error::Campo(
            "q",
            "Busca por un texto de hasta 120 caracteres.",
        ));
    }
    let numero = |campo, defecto, maximo| {
        q.get(campo)
            .map_or(Some(defecto), |valor| valor.parse::<u64>().ok())
            .filter(|numero| (1..=maximo).contains(numero))
    };
    let pagina =
        numero("page", 1, 100_000).ok_or(Error::Campo("page", "La página no es válida."))?;
    let limite = numero("per_page", 20, 100).ok_or(Error::Campo(
        "per_page",
        "Selecciona entre 1 y 100 registros por página.",
    ))?;
    Ok((busqueda, pagina, limite))
}

fn patron(q: &str) -> String {
    format!(
        "%{}%",
        q.to_lowercase()
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    )
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(seccion): Extension<Seccion>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(seccion.permiso(), "leer"), false, move |db, sesion| {
        let (q, pagina, limite) = filtro(&q)?;
        let base = sql_filas(db, seccion);
        let orden = seccion.orden();
        let patron = patron(q);
        let registros: Vec<String> = match seccion {
            Seccion::Cuentas => db.exec(format!("{base} ORDER BY {orden}"), (sesion.empresa,))?,
            Seccion::Periodos => db.exec(format!("{base} AND LOWER(nombre) LIKE ? ESCAPE '!' ORDER BY {orden} LIMIT ? OFFSET ?"),
                (sesion.empresa, patron, limite + 1, (pagina - 1) * limite))?,
            Seccion::Centros => db.exec(format!("{base} AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY {orden} LIMIT ? OFFSET ?"),
                (sesion.empresa, &patron, &patron, limite + 1, (pagina - 1) * limite))?,
        };
        let filas = registros.iter().map(|fila| convertir(fila)).collect::<Result<Vec<_>, _>>()?;
        let html = listado(seccion, &filas, q, pagina, limite, &sesion);
        sesion.pagina(db, seccion.titulo(), seccion.permiso(), &html)
    }).await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(seccion): Extension<Seccion>,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(seccion.permiso(), "leer"), false, move |db, sesion| {
        let registro = fila(db, sesion.empresa, seccion, id)?;
        let mut html = format!(r#"<section class="card"><h1 class="card-header h5">{}</h1><div class="card-body"><dl>"#, texto(&registro, "nombre"));
        let campos: &[(&str, &str)] = match seccion {
            Seccion::Cuentas => &[("Código", "codigo"), ("Clase", "clase")],
            Seccion::Periodos => &[("Desde", "desde"), ("Hasta", "hasta"), ("Fecha de cierre", "cerrado_at"), ("Motivo de cierre", "motivo")],
            Seccion::Centros => &[("Código", "codigo"), ("Descripción", "descripcion")],
        };
        for (etiqueta, campo) in campos {
            if !registro[campo].is_null() {
                write!(html, "<dt>{etiqueta}</dt><dd class=\"text-break\">{}</dd>", texto(&registro, campo)).unwrap();
            }
        }
        if seccion == Seccion::Cuentas {
            if let Some(padre) = entero(&registro["id_padre"]) {
                let superior = fila(db, sesion.empresa, seccion, padre)?;
                write!(html, r#"<dt>Grupo superior</dt><dd><a href="{RUTA_CUENTAS}/{padre}">{} · {}</a></dd>"#, texto(&superior, "codigo"), texto(&superior, "nombre")).unwrap();
            }
            let tipo = if bandera(&registro["auxiliar"]) == Some(true) { "Auxiliar" } else { "Grupo" };
            let efectivo = if bandera(&registro["efectivo"]) == Some(true) { "Sí" } else { "No" };
            write!(html, "<dt>Tipo</dt><dd>{tipo}</dd><dt>Efectivo o equivalente</dt><dd>{efectivo}</dd>").unwrap();
        }
        write!(html, "<dt>Estado</dt><dd>{}</dd></dl>", seccion.estado(&registro)).unwrap();
        if seccion != Seccion::Periodos {
            auditoria_registro(db, sesion.empresa, seccion, id, &mut html)?;
        }
        write!(html, r#"<a class="btn btn-outline-secondary mt-2" href="{}">Volver</a>"#, seccion.ruta()).unwrap();
        acciones(&mut html, seccion, &registro, false, sesion.cuenta.permiso(seccion.permiso(), "actualizar"));
        html.push_str("</div></section>");
        sesion.pagina(db, seccion.titulo(), seccion.permiso(), &html)
    }).await
}

fn auditoria_registro(
    db: &mut Conexion,
    empresa: u64,
    seccion: Seccion,
    id: u64,
    html: &mut String,
) -> Result<(), Error> {
    type Auditoria = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let tabla = seccion.tabla();
    let (creado, autor, editado, editor): Auditoria = db
        .exec_first(
            format!(
                "SELECT r.created_at, uc.name, r.updated_at, um.name FROM {tabla} r
            LEFT JOIN users uc ON uc.id_empresa = r.id_empresa AND uc.id = r.id_usuario_creacion
            LEFT JOIN users um ON um.id_empresa = r.id_empresa AND um.id = r.id_usuario_modificacion
            WHERE r.id_empresa = ? AND r.id = ?"
            ),
            (empresa, id),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    html.push_str(r#"<h2 class="h6 mt-3">Auditoría</h2><div class="table-responsive">
        <table class="table table-sm" aria-label="Auditoría del registro"><thead><tr>
        <th>Fecha de creación</th><th>Creado por</th><th>Última modificación</th><th>Modificado por</th></tr></thead><tbody><tr>"#);
    for (posicion, valor) in [creado, autor, editado, editor].iter().enumerate() {
        let valor = valor.as_deref().unwrap_or("—");
        let valor = if posicion % 2 == 0 {
            valor.split_once(' ').map_or(valor, |(fecha, _)| fecha)
        } else {
            valor
        };
        write!(html, "<td>{}</td>", e(valor)).unwrap();
    }
    html.push_str("</tr></tbody></table></div>");
    Ok(())
}

async fn crear(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(seccion): Extension<Seccion>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(seccion.permiso(), "escribir"),
        false,
        move |db, sesion| {
            let padre = q
                .get("id_padre")
                .and_then(|valor| valor.parse::<u64>().ok())
                .and_then(validar_id);
            let datos = json!({"id_padre": padre, "activo":true});
            mostrar_formulario(db, &sesion, seccion, None, &datos, None)
        },
    )
    .await
}

async fn editar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(seccion): Extension<Seccion>,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(seccion.permiso(), "actualizar"),
        false,
        move |db, sesion| mostrar_formulario(db, &sesion, seccion, Some(id), &Value::Null, None),
    )
    .await
}

async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(seccion): Extension<Seccion>,
    request: Request,
) -> Response {
    recibir(estado, headers, seccion, None, request).await
}

async fn actualizar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(seccion): Extension<Seccion>,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    recibir(estado, headers, seccion, Some(id), request).await
}

async fn recibir(
    estado: Estado,
    headers: HeaderMap,
    seccion: Seccion,
    id: Option<u64>,
    request: Request,
) -> Response {
    let metodo = request.method().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    if id.is_some()
        && metodo == Method::POST
        && seccion != Seccion::Periodos
        && datos["_method"] != "PUT"
    {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let accion = if id.is_some() {
        "actualizar"
    } else {
        "escribir"
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(seccion.permiso(), accion),
        true,
        move |db, sesion| match persistir(
            db,
            seccion,
            sesion.empresa,
            sesion.cuenta.usuario.id,
            id,
            &datos,
        ) {
            Ok((_, codigo)) => {
                let mensaje = match (id, codigo) {
                    (Some(_), _) => "Cambio registrado.".into(),
                    (None, Some(codigo)) => format!("Cuenta auxiliar {codigo} guardada."),
                    _ => "Registro guardado.".into(),
                };
                if sesion.json {
                    let estado = if id.is_some() {
                        StatusCode::OK
                    } else {
                        StatusCode::CREATED
                    };
                    Ok((estado, Json(json!({"message":mensaje}))).into_response())
                } else {
                    Ok(Redirect::to(seccion.ruta()).into_response())
                }
            }
            Err(Error::Campo(_, mensaje)) if !sesion.json => {
                let mut respuesta =
                    mostrar_formulario(db, &sesion, seccion, id, &datos, Some(mensaje))?;
                *respuesta.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                Ok(respuesta)
            }
            Err(error) => Err(error),
        },
    )
    .await
}

async fn sugerir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(Seccion::Cuentas.permiso(), "escribir"),
        false,
        move |db, sesion| {
            let id = id_padre(&json!(q.get("id_padre")))?;
            let padre = fila(db, sesion.empresa, Seccion::Cuentas, id)?;
            let codigo = codigo_auxiliar(db, sesion.empresa, &padre)?;
            Ok((
                [(header::CACHE_CONTROL, "no-store")],
                Json(json!({"codigo":codigo})),
            )
                .into_response())
        },
    )
    .await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(seccion): Extension<Seccion>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(seccion.permiso(), "escribir"),
        false,
        move |db, sesion| {
            opciones_cuentas(db, sesion.empresa, &q, seccion != Seccion::Cuentas, true)
        },
    )
    .await
}

fn opciones_cuentas(
    db: &mut Conexion,
    empresa: u64,
    q: &HashMap<String, String>,
    auxiliares: bool,
    solo_activas: bool,
) -> Result<Response, Error> {
    let (q_texto, pagina, _) = filtro(q)?;
    let texto = patron(q_texto);
    let mut parametros = vec![
        Sql::from(empresa),
        Sql::from(auxiliares),
        Sql::from(&texto),
        Sql::from(&texto),
    ];
    let mut sql = String::from("SELECT id, CONCAT(codigo, ' · ', nombre) FROM co_cuentas
            WHERE id_empresa = ? AND auxiliar = ? AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!')");
    if solo_activas {
        sql.push_str(" AND activo");
    }
    if let Some(clase) = q.get("clase").filter(|valor| !valor.is_empty()) {
        validar_clase(clase)?;
        sql.push_str(" AND clase = ?");
        parametros.push(clase.into());
    }
    if let Some(efectivo) = q.get("efectivo").filter(|valor| !valor.is_empty()) {
        let efectivo = bandera(&json!(efectivo))
            .ok_or(Error::Campo("efectivo", "Selecciona un valor válido."))?;
        sql.push_str(" AND efectivo = ?");
        parametros.push(efectivo.into());
    }
    sql.push_str(" ORDER BY codigo, id LIMIT 21 OFFSET ?");
    parametros.push(((pagina - 1) * 20).into());
    let filas: Vec<(u64, String)> = db.exec(sql, Params::Positional(parametros))?;
    let more = filas.len() > 20;
    let resultados: Vec<_> = filas
        .into_iter()
        .take(20)
        .map(|(id, texto)| json!({"id":id,"text":texto}))
        .collect();
    Ok(Json(json!({"results":resultados,"pagination":{"more":more}})).into_response())
}

fn validar_clase(clase: &str) -> Result<(), Error> {
    if CLASES.iter().any(|(valor, _)| clase == *valor) {
        Ok(())
    } else {
        Err(Error::Campo(
            "clase",
            "Selecciona una clase contable válida.",
        ))
    }
}

fn grupo_activo(padre: &Value) -> bool {
    bandera(&padre["activo"]) == Some(true) && bandera(&padre["auxiliar"]) == Some(false)
}

fn codigo_auxiliar(db: &mut Conexion, empresa: u64, padre: &Value) -> Result<String, Error> {
    if !grupo_activo(padre) {
        return Err(Error::Campo(
            "id_padre",
            "Selecciona una cuenta de grupo activa.",
        ));
    }
    let prefijo = format!(
        "{}.",
        padre["codigo"].as_str().unwrap_or_default().to_uppercase()
    );
    let filtro = format!(
        "{}%",
        prefijo
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    );
    let codigos: Vec<String> = db.exec(
        "SELECT codigo FROM co_cuentas WHERE id_empresa = ? AND UPPER(codigo) LIKE ? ESCAPE '!'",
        (empresa, filtro),
    )?;
    let ocupados = codigos
        .iter()
        .filter_map(|codigo| {
            let codigo = codigo.to_uppercase();
            let numero = codigo.strip_prefix(&prefijo)?;
            numero
                .bytes()
                .all(|letra| letra.is_ascii_digit())
                .then(|| numero.parse::<u64>().ok())
                .flatten()
        })
        .collect::<HashSet<_>>();
    let primer_libre = (1..).find(|numero| !ocupados.contains(numero)).unwrap();
    let codigo = format!("{prefijo}{primer_libre:02}");
    if codigo.chars().count() > 40 {
        return Err(Error::Campo(
            "id_padre",
            "El código del grupo es demasiado largo para generar un auxiliar.",
        ));
    }
    Ok(codigo)
}

fn normalizar(nombre: &str) -> String {
    nombre
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .chars()
        .filter(|letra| !('\u{0300}'..='\u{036f}').contains(letra))
        .map(|letra| match letra {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            otra => otra,
        })
        .collect()
}

fn activo(datos: &Value, obligatorio: bool) -> Result<bool, Error> {
    if !obligatorio && datos.get("activo").is_none() {
        return Ok(true);
    }
    bandera(&datos["activo"]).ok_or(Error::Campo(
        "activo",
        "Selecciona el estado de este registro.",
    ))
}

fn codigo(datos: &Value) -> Result<String, Error> {
    let codigo = obligatorio(&datos["codigo"], "codigo", 40)?.to_uppercase();
    if codigo.chars().count() > 40 {
        return Err(Error::Campo(
            "codigo",
            "El código debe tener hasta 40 caracteres en mayúsculas.",
        ));
    }
    Ok(codigo)
}

fn codigo_libre(
    db: &mut Conexion,
    seccion: Seccion,
    empresa: u64,
    id: Option<u64>,
    codigo: &str,
) -> Result<(), Error> {
    let sql = format!(
        "SELECT id FROM {} WHERE id_empresa = ? AND codigo = ? AND id <> ?",
        seccion.tabla()
    );
    if db
        .exec_first::<u64, _>(sql, (empresa, codigo, id.unwrap_or_default()))?
        .is_some()
    {
        return Err(if seccion == Seccion::Centros {
            Error::Campo(
                "codigo",
                "Ya existe un centro de costos con ese código en tu empresa.",
            )
        } else {
            Error::Conflicto("El código ya existe en el plan de cuentas de tu empresa.")
        });
    }
    Ok(())
}

fn persistir(
    db: &mut Conexion,
    seccion: Seccion,
    empresa: u64,
    actor: u64,
    id: Option<u64>,
    datos: &Value,
) -> Result<(u64, Option<String>), Error> {
    transaccion_empresa(db, empresa, |db| {
        persistir_en(db, seccion, empresa, actor, id, datos)
    })
}

fn persistir_en(
    db: &mut Conexion,
    seccion: Seccion,
    empresa: u64,
    actor: u64,
    id: Option<u64>,
    datos: &Value,
) -> Result<(u64, Option<String>), Error> {
    let anterior = id.map(|id| fila(db, empresa, seccion, id)).transpose()?;
    match seccion {
        Seccion::Cuentas => guardar_cuenta(db, empresa, actor, anterior.as_ref(), datos),
        Seccion::Periodos => {
            guardar_periodo(db, empresa, actor, anterior.as_ref(), datos).map(|id| (id, None))
        }
        Seccion::Centros => guardar_centro(db, empresa, actor, id, datos).map(|id| (id, None)),
    }
}

pub(super) fn transaccion_empresa<T>(
    db: &mut Conexion,
    empresa: u64,
    trabajo: impl FnOnce(&mut Conexion) -> Result<T, Error>,
) -> Result<T, Error> {
    db.escritura(|db| {
        db.exec_first::<u64, _>(
            "SELECT id FROM erp_empresas WHERE id = ? AND deleted_at IS NULL FOR UPDATE",
            (empresa,),
        )?
        .ok_or(Error::Estado(StatusCode::FORBIDDEN))?;
        trabajo(db)
    })
}

fn descripcion<'a>(
    valor: &'a Value,
    campo: &'static str,
    maximo: usize,
) -> Result<Option<&'a str>, Error> {
    match valor {
        Value::Null => Ok(None),
        Value::String(texto) if texto.trim().chars().count() <= maximo && !texto.contains('\0') => {
            let texto = texto.trim();
            Ok((!texto.is_empty()).then_some(texto))
        }
        _ => Err(Error::Campo(campo, "Revisa la longitud del texto.")),
    }
}

fn guardar_cuenta(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    anterior: Option<&Value>,
    datos: &Value,
) -> Result<(u64, Option<String>), Error> {
    let nombre = obligatorio(&datos["nombre"], "nombre", 160)?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let activo = activo(datos, anterior.is_some())?;
    if anterior.is_some_and(|fila| !Seccion::Cuentas.modificable(fila)) {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    let id = anterior.and_then(|fila| entero(&fila["id"]));
    let nombres: Vec<String> = db.exec(
        "SELECT nombre FROM co_cuentas WHERE id_empresa = ? AND id <> ?",
        (empresa, id.unwrap_or_default()),
    )?;
    let nombre_normalizado = normalizar(&nombre);
    if nombres
        .iter()
        .any(|otro| normalizar(otro) == nombre_normalizado)
    {
        return Err(Error::Campo(
            "nombre",
            "Ya existe una cuenta con ese nombre en tu empresa. Escribe un nombre distinto.",
        ));
    }
    if let Some(anterior) = anterior {
        let id = id.ok_or(Error::Base)?;
        let codigo = codigo(datos)?;
        codigo_libre(db, Seccion::Cuentas, empresa, Some(id), &codigo)?;
        if !activo && db.exec_first::<bool, _>("SELECT EXISTS(SELECT 1 FROM co_cuentas WHERE id_empresa = ? AND id_padre = ? AND activo)", (empresa, id))? == Some(true) {
            return Err(Error::Conflicto("Desactiva primero las subcuentas activas."));
        }
        if let Some(padre) = entero(&anterior["id_padre"]).filter(|_| activo) {
            if bandera(&fila(db, empresa, Seccion::Cuentas, padre)?["activo"]) != Some(true) {
                return Err(Error::Conflicto("Activa primero la cuenta superior."));
            }
        }
        db.exec_drop("UPDATE co_cuentas SET codigo = ?, nombre = ?, activo = ?, id_usuario_modificacion = ?, updated_at = CURRENT_TIMESTAMP
            WHERE id_empresa = ? AND id = ?", (&codigo, nombre, activo, actor, empresa, id))?;
        return Ok((id, None));
    }
    let padre_id = id_padre(&datos["id_padre"])?;
    let padre = fila(db, empresa, Seccion::Cuentas, padre_id)?;
    let clase = padre["clase"].as_str().ok_or(Error::Base)?;
    if !grupo_activo(&padre)
        || datos
            .get("clase")
            .is_some_and(|valor| valor.as_str() != Some(clase))
    {
        return Err(Error::Campo(
            "id_padre",
            "Elige una cuenta de grupo activa de la misma clase y empresa.",
        ));
    }
    if datos.get("auxiliar").is_some_and(|valor| {
        bandera(valor) != Some(true) && !matches!(valor.as_str(), Some("on" | "yes" | "true"))
    }) {
        return Err(Error::Campo(
            "auxiliar",
            "La cuenta nueva debe ser auxiliar.",
        ));
    }
    let efectivo = datos
        .get("efectivo")
        .map(|valor| {
            bandera(valor).ok_or(Error::Campo("efectivo", "Indica si es cuenta de efectivo."))
        })
        .transpose()?
        .unwrap_or(false);
    if efectivo && clase != "activo" {
        return Err(Error::Campo(
            "efectivo",
            "El efectivo debe ser una cuenta auxiliar de activo.",
        ));
    }
    let automatico = datos.get("codigo").is_none();
    let codigo = if automatico {
        codigo_auxiliar(db, empresa, &padre)?
    } else {
        codigo(datos)?
    };
    codigo_libre(db, Seccion::Cuentas, empresa, None, &codigo)?;
    let id = insertar_id(db, "INSERT INTO co_cuentas (id_empresa, id_padre, codigo, nombre, clase, auxiliar, efectivo, activo,
        id_usuario_creacion, created_at, updated_at) VALUES (?, ?, ?, ?, ?, TRUE, ?, ?, ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
        (empresa, padre_id, &codigo, nombre, clase, efectivo, activo, actor))?;
    Ok((id, automatico.then_some(codigo)))
}

fn guardar_periodo(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    anterior: Option<&Value>,
    datos: &Value,
) -> Result<u64, Error> {
    if let Some(anterior) = anterior {
        let motivo = descripcion(&datos["motivo"], "motivo", 250)?
            .ok_or(Error::Campo("motivo", "Ingresa el motivo del cierre."))?;
        if !anterior["cerrado_at"].is_null() {
            return Err(Error::Conflicto("El período ya está cerrado."));
        }
        let fecha_sql = db.sql(
            "SELECT DATE_FORMAT(UTC_TIMESTAMP(), '%Y-%m-%d')",
            "SELECT to_char(CURRENT_TIMESTAMP AT TIME ZONE 'UTC', 'YYYY-MM-DD')",
        );
        let hoy = db
            .exec_first::<String, _>(fecha_sql, ())?
            .ok_or(Error::Base)?;
        if anterior["hasta"].as_str().ok_or(Error::Base)? > hoy.as_str() {
            return Err(Error::Conflicto("El período aún no termina."));
        }
        let id = entero(&anterior["id"]).ok_or(Error::Base)?;
        db.exec_first::<u64, _>(
            "SELECT id FROM co_periodos WHERE id_empresa=? AND id=? FOR UPDATE", (empresa, id),
        )?.ok_or(Error::Base)?;
        if control::revisar_asientos(db, empresa, control::AlcanceAsientos::Periodo(id))?.cantidad > 0 {
            return Err(Error::Conflicto("El período tiene asientos inconsistentes. Revisa el control del Libro diario antes de cerrarlo."));
        }
        db.exec_drop("UPDATE co_periodos SET cerrado_at = CURRENT_TIMESTAMP, motivo_cierre = ?, id_usuario_modificacion = ?, updated_at = CURRENT_TIMESTAMP
            WHERE id_empresa = ? AND id = ?", (motivo, actor, empresa, id))?;
        return Ok(id);
    }
    let fecha = |campo| {
        datos[campo]
            .as_str()
            .filter(|valor| aitrol::fiscal::fecha_iso_valida(valor))
            .ok_or(Error::Campo(campo, "Ingresa una fecha válida."))
    };
    let nombre = obligatorio(&datos["nombre"], "nombre", 120)?;
    let desde = fecha("desde")?;
    let hasta = fecha("hasta")?;
    if hasta < desde {
        return Err(Error::Campo(
            "hasta",
            "La fecha final debe ser igual o posterior a la inicial.",
        ));
    }
    if db.exec_first::<bool, _>("SELECT EXISTS(SELECT 1 FROM co_periodos WHERE id_empresa = ? AND desde <= CAST(? AS DATE) AND hasta >= CAST(? AS DATE))", (empresa, hasta, desde))? == Some(true) {
        return Err(Error::Conflicto("Existe un período que se superpone a esas fechas."));
    }
    Ok(insertar_id(db, "INSERT INTO co_periodos (id_empresa, nombre, desde, hasta, id_usuario_creacion, created_at, updated_at)
        VALUES (?, ?, CAST(? AS DATE), CAST(? AS DATE), ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)", (empresa, nombre, desde, hasta, actor))?)
}

fn guardar_centro(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    id: Option<u64>,
    datos: &Value,
) -> Result<u64, Error> {
    let codigo = codigo(datos)?;
    if !codigo
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        || !codigo
            .bytes()
            .all(|letra| letra.is_ascii_alphanumeric() || b"._-".contains(&letra))
    {
        return Err(Error::Campo(
            "codigo",
            "Usa letras o números al inicio. Puedes incluir puntos, guiones y guiones bajos.",
        ));
    }
    let nombre = obligatorio(&datos["nombre"], "nombre", 160)?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let descripcion = descripcion(&datos["descripcion"], "descripcion", 500)?;
    let activo = activo(datos, id.is_some())?;
    codigo_libre(db, Seccion::Centros, empresa, id, &codigo)?;
    if let Some(id) = id {
        db.exec_drop("UPDATE co_centros_costos SET codigo = ?, nombre = ?,
            descripcion = CASE WHEN ? THEN ? ELSE descripcion END, activo = ?, id_usuario_modificacion = ?, updated_at = CURRENT_TIMESTAMP
            WHERE id_empresa = ? AND id = ?", (codigo, nombre, datos.get("descripcion").is_some(), descripcion, activo, actor, empresa, id))?;
        Ok(id)
    } else {
        Ok(insertar_id(db, "INSERT INTO co_centros_costos (id_empresa, codigo, nombre, descripcion, activo, id_usuario_creacion, created_at, updated_at)
            VALUES (?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)", (empresa, codigo, nombre, descripcion, activo, actor))?)
    }
}

fn listado(
    seccion: Seccion,
    filas: &[Value],
    consulta: &str,
    pagina: u64,
    limite: u64,
    sesion: &Sesion,
) -> String {
    let ruta = seccion.ruta();
    let puede_crear = sesion.cuenta.permiso(seccion.permiso(), "escribir");
    let puede_editar = sesion.cuenta.permiso(seccion.permiso(), "actualizar");
    let alta = if puede_crear {
        format!(r#"<a class="btn btn-primary" href="{ruta}/crear"><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>{}</a>"#, seccion.nuevo())
    } else {
        String::new()
    };
    let icono = match seccion {
        Seccion::Cuentas => "bi-diagram-3",
        Seccion::Periodos => "bi-calendar-range",
        Seccion::Centros => "bi-bullseye",
    };
    let mut html = cabecera_listado(seccion.titulo(), "Contabilidad", icono, &alta);
    let busqueda_arbol = if seccion == Seccion::Cuentas {
        " data-plan-busqueda"
    } else {
        ""
    };
    write!(html, r#"<section class="card clientes-directorio"><div class="card-header bg-body p-3">
        <form action="{ruta}" method="get" role="search" class="input-group clientes-busqueda"{busqueda_arbol}>
        <span class="input-group-text bg-body-tertiary"><i class="bi bi-search" aria-hidden="true"></i></span>
        <input class="form-control" type="search" aria-label="Buscar" placeholder="Buscar por código o nombre" name="q" maxlength="120" value="{}">
        <button class="btn btn-outline-primary">Buscar</button></form></div>"#, e(consulta)).unwrap();
    if seccion == Seccion::Cuentas {
        arbol(&mut html, filas, consulta, puede_crear, puede_editar);
    } else {
        let columnas = if seccion == Seccion::Periodos {
            r#"<th scope="col">Desde</th><th scope="col">Hasta</th>"#
        } else {
            r#"<th scope="col">Código</th>"#
        };
        write!(html, r#"<div class="table-responsive" role="region" tabindex="0" aria-label="{}"><table class="table table-hover align-middle mb-0">
        <thead class="clientes-tabla-cabecera"><tr><th scope="col" class="ps-3">Nombre</th>{columnas}<th scope="col">Estado</th><th scope="col" class="text-end pe-3">Acciones</th></tr></thead><tbody>"#, seccion.titulo()).unwrap();
        for fila in filas.iter().take(limite as usize) {
            write!(html, r#"<tr><th scope="row" class="ps-3">{}</th>"#, texto(fila, "nombre")).unwrap();
            if seccion == Seccion::Periodos {
                write!(
                    html,
                    "<td>{}</td><td>{}</td>",
                    texto(fila, "desde"),
                    texto(fila, "hasta")
                )
                .unwrap();
            } else {
                write!(html, "<td>{}</td>", texto(fila, "codigo")).unwrap();
            }
            write!(html, r#"<td>{}</td><td class="text-end pe-3 text-nowrap">"#, seccion.estado(fila)).unwrap();
            acciones(&mut html, seccion, fila, true, puede_editar);
            html.push_str("</td></tr>");
        }
        if filas.is_empty() {
            let cantidad = if seccion == Seccion::Periodos { 5 } else { 4 };
            write!(html, r#"<tr><td colspan="{cantidad}" class="clientes-vacio text-center text-body-secondary">No se encontraron registros.</td></tr>"#).unwrap();
        }
        html.push_str("</tbody></table></div>");
        if pagina > 1 || filas.len() > limite as usize {
            write!(html, r#"<form action="{ruta}" method="get" class="card-footer d-flex flex-wrap align-items-center gap-2">
                <input type="hidden" name="q" value="{}"><input type="hidden" name="per_page" value="{limite}">"#, e(consulta)).unwrap();
            if pagina > 1 {
                write!(html, r#"<button class="btn btn-outline-secondary" name="page" value="{}">Anterior</button>"#, pagina - 1).unwrap();
            }
            write!(html, "<span>Página {pagina}</span>").unwrap();
            if filas.len() > limite as usize && pagina < 100_000 {
                write!(html, r#"<button class="btn btn-outline-secondary" name="page" value="{}">Siguiente</button>"#, pagina + 1).unwrap();
            }
            html.push_str("</form>");
        }
    }
    html.push_str("</section>");
    html
}

fn acciones(html: &mut String, seccion: Seccion, fila: &Value, mostrar: bool, puede_editar: bool) {
    let Some(id) = entero(&fila["id"]) else {
        return;
    };
    let ruta = seccion.ruta();
    if mostrar {
        write!(
            html,
            r#"<a href="{ruta}/{id}" class="btn btn-sm btn-outline-secondary">Ver</a>"#
        )
        .unwrap();
    }
    if puede_editar && seccion.modificable(fila) {
        let (accion, titulo) = seccion.cambio();
        write!(html, r#"<a href="{ruta}/{id}/{accion}" class="btn btn-sm btn-outline-primary ms-1">{titulo}</a>"#).unwrap();
    }
}

fn arbol(
    html: &mut String,
    filas: &[Value],
    consulta: &str,
    puede_crear: bool,
    puede_editar: bool,
) {
    let mut grupos = HashMap::<Option<u64>, Vec<&Value>>::new();
    let mut padres = HashMap::new();
    for fila in filas {
        let padre = entero(&fila["id_padre"]);
        grupos.entry(padre).or_default().push(fila);
        if let Some(id) = entero(&fila["id"]) {
            padres.insert(id, padre);
        }
    }
    let filtro = normalizar(consulta);
    let mut visibles = HashSet::new();
    let mut cantidad = 0;
    for fila in filas {
        if ["codigo", "nombre"]
            .iter()
            .any(|campo| normalizar(fila[*campo].as_str().unwrap_or_default()).contains(&filtro))
        {
            cantidad += 1;
            let mut id = entero(&fila["id"]);
            while let Some(actual) = id.filter(|id| visibles.insert(*id)) {
                id = padres.get(&actual).copied().flatten();
            }
        }
    }
    let etiqueta = if filtro.is_empty() {
        "cuenta"
    } else {
        "coincidencia"
    };
    let plural = if cantidad == 1 { "" } else { "s" };
    let sin_coincidencias = if cantidad == 0 && !filtro.is_empty() {
        ""
    } else {
        " hidden"
    };
    let vacio = if cantidad == 0 && filtro.is_empty() {
        ""
    } else {
        " hidden"
    };
    write!(html, r#"<section class="plan-cuentas rounded-bottom" data-plan-cuentas aria-label="Jerarquía de cuentas">
        <div class="plan-cuentas-barra">
        <span class="text-body-secondary small" role="status" data-plan-total>{cantidad} {etiqueta}{plural}</span>
        <div class="plan-cuentas-controles flex-wrap gap-2" data-plan-controles>
        <button type="button" class="btn btn-sm btn-outline-secondary" data-plan-mostrar="true">Expandir todo</button>
        <button type="button" class="btn btn-sm btn-outline-secondary" data-plan-mostrar="false">Colapsar todo</button>
        </div></div>
        <p class="mb-0 py-3 text-center text-body-secondary" data-plan-sin-coincidencias{sin_coincidencias}>No se encontraron cuentas para esta búsqueda.</p>
        <p class="mb-0 py-3 text-center text-body-secondary" data-plan-vacio{vacio}>Todavía no hay cuentas registradas.</p>
        <ul class="plan-cuentas-raices" role="list">"#).unwrap();
    // Cada nodo se imprime una sola vez. La pila también admite planes antiguos con varios niveles.
    enum Item<'a> {
        Cuenta(&'a Value, bool),
        Cierre,
    }
    let mut pila: Vec<_> = grupos
        .get(&None)
        .into_iter()
        .flatten()
        .rev()
        .map(|fila| Item::Cuenta(fila, true))
        .collect();
    while let Some(item) = pila.pop() {
        let Item::Cuenta(fila, raiz) = item else {
            html.push_str("</ul></li>");
            continue;
        };
        let Some(id) = entero(&fila["id"]) else {
            continue;
        };
        let hijas = grupos.get(&Some(id));
        let expandida = !filtro.is_empty()
            && hijas.is_some_and(|hijas| {
                hijas
                    .iter()
                    .any(|fila| entero(&fila["id"]).is_some_and(|id| visibles.contains(&id)))
            });
        let ocultar = if filtro.is_empty() || visibles.contains(&id) {
            ""
        } else {
            " hidden"
        };
        let rama = if hijas.is_some() {
            " data-plan-rama"
        } else {
            ""
        };
        let clase = if raiz {
            format!(r#" data-plan-clase="{}""#, texto(fila, "clase"))
        } else {
            String::new()
        };
        let icono = if fila["auxiliar"].as_bool() == Some(true) {
            "bi-file-earmark-text"
        } else {
            "bi-folder2"
        };
        let nombre = texto(fila, "nombre");
        write!(html, r#"<li class="plan-cuenta" data-plan-cuenta="{id}"{clase}{ocultar}><div class="plan-cuenta-nodo"{rama}><div class="plan-cuenta-identidad">"#).unwrap();
        if hijas.is_some() {
            write!(html, r#"<button class="plan-cuenta-expansion" data-plan-expandir type="button" aria-expanded="{expandida}" aria-controls="plan-subcuentas-{id}" aria-label="Subcuentas de {nombre}"><i class="bi bi-chevron-right" aria-hidden="true"></i></button>"#).unwrap();
        } else {
            html.push_str(r#"<span class="plan-cuenta-terminal" aria-hidden="true"></span>"#);
        }
        write!(html, r#"<span class="plan-cuenta-icono"><i class="bi {icono}" aria-hidden="true"></i></span><div class="plan-cuenta-nombre">
            <span class="plan-cuenta-codigo">{}</span><span data-plan-nombre>{nombre}</span></div></div><div class="plan-cuenta-acciones">"#, texto(fila, "codigo")).unwrap();
        if bandera(&fila["activo"]) == Some(false) {
            html.push_str(r#"<span class="badge text-bg-secondary">Inactiva</span>"#);
        }
        if bandera(&fila["efectivo"]) == Some(true) {
            html.push_str(r#"<span class="plan-cuenta-efectivo" title="Cuenta de efectivo"><i class="bi bi-cash" aria-hidden="true"></i></span>"#);
        }
        acciones(html, Seccion::Cuentas, fila, true, puede_editar);
        if puede_crear && grupo_activo(fila) {
            write!(html, r#"<a class="btn btn-sm btn-outline-primary ms-1" href="{RUTA_CUENTAS}/crear?id_padre={id}" aria-label="Agregar auxiliar a {nombre}"><i class="bi bi-plus-lg" aria-hidden="true"></i></a>"#).unwrap();
        }
        html.push_str("</div></div>");
        if let Some(hijas) = hijas {
            let oculta = if expandida { "" } else { " hidden" };
            write!(
                html,
                r#"<ul class="plan-cuentas-ramas" id="plan-subcuentas-{id}" role="list"{oculta}>"#
            )
            .unwrap();
            pila.push(Item::Cierre);
            pila.extend(hijas.iter().rev().map(|fila| Item::Cuenta(fila, false)));
        } else {
            html.push_str("</li>");
        }
    }
    html.push_str("</ul></section>");
}

fn mostrar_formulario(
    db: &mut Conexion,
    sesion: &Sesion,
    seccion: Seccion,
    id: Option<u64>,
    entrada: &Value,
    error: Option<&str>,
) -> Result<Response, Error> {
    let ruta = seccion.ruta();
    let registro = id
        .map(|id| fila(db, sesion.empresa, seccion, id))
        .transpose()?
        .unwrap_or_else(|| json!({}));
    if id.is_some() && !seccion.modificable(&registro) {
        return Err(if seccion == Seccion::Periodos {
            Error::Conflicto("El período ya está cerrado.")
        } else {
            Error::Estado(StatusCode::FORBIDDEN)
        });
    }
    let (accion, titulo) = seccion.cambio();
    let titulo = if id.is_some() {
        titulo
    } else {
        seccion.nuevo()
    };
    let destino = match id {
        Some(id) if seccion == Seccion::Periodos => format!("{ruta}/{id}/{accion}"),
        Some(id) => format!("{ruta}/{id}"),
        None => ruta.into(),
    };
    let valor = |campo: &str| entrada.get(campo).unwrap_or(&registro[campo]);
    let mut html = format!(
        r#"<form method="post" action="{destino}" class="card" data-cuenta-formulario>
        <h1 class="card-header fs-5">{titulo}</h1><div class="card-body"><div class="row g-3">"#
    );
    if id.is_some() && seccion != Seccion::Periodos {
        html.push_str(r#"<input type="hidden" name="_method" value="PUT">"#);
    }
    if let Some(error) = error {
        write!(
            html,
            r#"<p class="alert alert-danger" role="alert">{}</p>"#,
            e(error)
        )
        .unwrap();
    }
    if seccion == Seccion::Periodos && id.is_some() {
        write!(
            html,
            r#"<p class="col-12 mb-0">{} · {} a {}</p>"#,
            texto(&registro, "nombre"),
            texto(&registro, "desde"),
            texto(&registro, "hasta")
        )
        .unwrap();
        write!(html, r#"<label class="col-12">Motivo<textarea name="motivo" class="form-control" maxlength="250" rows="3" required>{}</textarea></label>"#,
            e(valor("motivo").as_str().unwrap_or_default())).unwrap();
    } else {
        if seccion == Seccion::Cuentas && id.is_none() {
            let padre = entero(valor("id_padre"))
                .map(|id| fila(db, sesion.empresa, Seccion::Cuentas, id))
                .transpose()?;
            if padre.as_ref().is_some_and(|fila| !grupo_activo(fila)) && error.is_none() {
                return Err(Error::Estado(StatusCode::NOT_FOUND));
            }
            write!(html, r#"<label class="col-12">Cuenta de grupo superior
                <select id="co-padre" class="form-select" name="id_padre" required data-select2-placeholder="Buscar por código o nombre"
                data-select2-min="0" data-select2-notificar data-select2-url="{ruta}/opciones/cuentas" data-codigo-auxiliar-url="{ruta}/codigo-auxiliar"><option value=""></option>"#).unwrap();
            if let Some(padre) = &padre {
                write!(
                    html,
                    r#"<option value="{}" selected>{} · {}</option>"#,
                    entero(&padre["id"]).unwrap_or_default(),
                    texto(padre, "codigo"),
                    texto(padre, "nombre")
                )
                .unwrap();
            }
            let sugerido = padre
                .as_ref()
                .map(|padre| codigo_auxiliar(db, sesion.empresa, padre))
                .transpose();
            let (sugerido, mensaje) = match sugerido {
                Ok(Some(codigo)) => (
                    codigo,
                    "El sistema asignará el primer código libre al guardar.",
                ),
                Ok(None) => (
                    String::new(),
                    "Selecciona el grupo para ver el primer código libre.",
                ),
                Err(Error::Campo(_, mensaje)) => (String::new(), mensaje),
                Err(error) => return Err(error),
            };
            write!(html, r#"</select><small class="form-text">La cuenta auxiliar hereda la clase contable del grupo.</small></label>
                <label class="col-sm-4">Código<input id="co-codigo" class="form-control" aria-describedby="co-codigo-ayuda" value="{}" readonly>
                <small id="co-codigo-ayuda" class="form-text" role="status">{mensaje}</small></label>"#, e(&sugerido)).unwrap();
        } else if seccion != Seccion::Periodos {
            write!(html, r#"<label class="col-sm-4">Código<input class="form-control" name="codigo" maxlength="40" required value="{}"></label>"#, e(valor("codigo").as_str().unwrap_or_default())).unwrap();
        }
        let columnas = if seccion == Seccion::Periodos {
            "col-12"
        } else {
            "col-sm-8"
        };
        let limite = if seccion == Seccion::Periodos {
            120
        } else {
            160
        };
        write!(html, r#"<label class="{columnas}">Nombre<input class="form-control" name="nombre" maxlength="{limite}" value="{}" required></label>"#, e(valor("nombre").as_str().unwrap_or_default())).unwrap();
        match seccion {
            Seccion::Cuentas if id.is_none() => {
                let marcado = if bandera(valor("efectivo")) == Some(true) {
                    " checked"
                } else {
                    ""
                };
                write!(html, r#"<label class="col-auto"><input class="form-check-input" type="checkbox" name="efectivo" value="1"{marcado}> Efectivo o equivalente</label>"#).unwrap();
            }
            Seccion::Centros => {
                write!(html, r#"<label class="col-12">Descripción<textarea name="descripcion" class="form-control" maxlength="500" rows="3">{}</textarea></label>"#,
                    e(valor("descripcion").as_str().unwrap_or_default())).unwrap();
            }
            Seccion::Periodos => {
                for (campo, etiqueta) in [("desde", "Desde"), ("hasta", "Hasta")] {
                    write!(html, r#"<label class="col-sm-6">{etiqueta}<input type="date" name="{campo}" class="form-control" value="{}" required></label>"#,
                        e(valor(campo).as_str().unwrap_or_default())).unwrap();
                }
            }
            _ => {}
        }
        if seccion != Seccion::Periodos {
            let marcado = if bandera(valor("activo")).unwrap_or(true) {
                " checked"
            } else {
                ""
            };
            write!(html, r#"<label class="col-auto"><input type="hidden" name="activo" value="0">
                <input class="form-check-input" type="checkbox" name="activo" value="1"{marcado}> Activo</label>"#).unwrap();
        }
    }
    let guardar = if seccion == Seccion::Periodos && id.is_some() {
        "Cerrar período"
    } else {
        "Guardar"
    };
    write!(html, r#"</div></div><footer class="card-footer d-flex justify-content-end gap-2">
        <a href="{ruta}" class="btn btn-outline-secondary">Cancelar</a><button class="btn btn-primary" type="submit">{guardar}</button></footer></form>"#).unwrap();
    sesion.pagina(db, titulo, seccion.permiso(), &html)
}

#[cfg(test)]
mod pruebas_api;

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;

    pub(crate) fn catalogos_web(
        db: &mut Conexion,
        pedir: &impl Fn(&str, &str, &str, &str, u16) -> String,
        local: (u64, u64, &str),
        remoto: (u64, &str),
    ) {
        let (empresa, actor, sesion) = local;
        let (otra_empresa, otra_sesion) = remoto;
        pedir("GET", RUTA_CUENTAS, sesion, "", 302);
        db.exec_drop(
            "INSERT INTO erp_sucursales (id_empresa,codigo,nombre) VALUES
            (?,'MATRIZ','Sucursal de prueba'), (?,'MATRIZ','Sucursal ajena')",
            (empresa, otra_empresa),
        )
        .unwrap();
        let agregar_grupo = |db: &mut Conexion, empresa, codigo, nombre, clase| {
            db.exec_first::<u64, _>(
                "INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase,auxiliar)
                VALUES (?,?,?,?,FALSE) RETURNING id",
                (empresa, codigo, nombre, clase),
            )
            .unwrap()
            .unwrap()
        };
        let grupo = agregar_grupo(db, empresa, "AC.10", "Activos de prueba", "activo");
        let gasto = agregar_grupo(db, empresa, "GT.10", "Gastos de prueba", "gasto");
        let ajeno = agregar_grupo(db, otra_empresa, "AX.10", "Grupo contable ajeno", "activo");
        db.exec_drop("INSERT INTO co_cuentas (id_empresa,id_padre,codigo,nombre,clase)
            VALUES (?,?,'AC.10.01','Crédito sintético','activo'),(?,?,'AC.10.03','Otro auxiliar','activo')",
            (empresa,grupo,empresa,grupo)).unwrap();
        let opciones = pedir(
            "GET",
            &format!("{RUTA_CUENTAS}/opciones/cuentas?clase=activo"),
            sesion,
            "",
            200,
        );
        assert!(
            opciones.contains("Activos de prueba")
                && !opciones.contains("Grupo contable ajeno")
                && !opciones.contains("Otro auxiliar")
        );
        let formulario = pedir(
            "GET",
            &format!("{RUTA_CUENTAS}/crear?id_padre={grupo}"),
            sesion,
            "",
            200,
        );
        assert!(formulario.contains("AC.10.02") && formulario.contains("/plan-cuentas.js"));
        let codigo = pedir(
            "GET",
            &format!("{RUTA_CUENTAS}/codigo-auxiliar?id_padre={grupo}"),
            sesion,
            "",
            200,
        );
        assert!(codigo.contains("AC.10.02"));
        pedir(
            "GET",
            &format!("{RUTA_CUENTAS}/codigo-auxiliar?id_padre={ajeno}"),
            sesion,
            "",
            404,
        );
        pedir(
            "POST",
            RUTA_CUENTAS,
            sesion,
            &format!("id_padre={grupo}&nombre=credito+sintetico"),
            422,
        );
        pedir(
            "POST",
            RUTA_CUENTAS,
            sesion,
            &format!("id_padre={gasto}&nombre=Caja+de+prueba&efectivo=1"),
            422,
        );
        pedir(
            "POST",
            RUTA_CUENTAS,
            sesion,
            &format!("id_padre={grupo}&nombre=Caja+de+prueba&efectivo=1"),
            303,
        );
        let (auxiliar, creado_por, efectivo) = db.exec_first::<(u64, u64, bool), _>(
            "SELECT id,id_usuario_creacion,efectivo FROM co_cuentas WHERE id_empresa = ? AND codigo='AC.10.02'", (empresa,),
        ).unwrap().unwrap();
        assert_eq!(creado_por, actor);
        assert!(efectivo);
        let lista = pedir("GET", &format!("{RUTA_CUENTAS}?q=Caja"), sesion, "", 200);
        assert!(
            lista.contains("Caja de prueba")
                && lista.contains("Activos de prueba")
                && !lista.contains("Grupo contable ajeno")
        );
        pedir(
            "GET",
            &format!("{RUTA_CUENTAS}/{auxiliar}"),
            otra_sesion,
            "",
            404,
        );
        pedir(
            "GET",
            &format!("{RUTA_CUENTAS}/{grupo}/editar"),
            sesion,
            "",
            403,
        );
        pedir(
            "GET",
            &format!("{RUTA_CUENTAS}/{auxiliar}/editar"),
            sesion,
            "",
            200,
        );
        pedir(
            "PUT",
            &format!("{RUTA_CUENTAS}/{auxiliar}"),
            sesion,
            "nombre=Caja&codigo=AC.10.01&activo=1",
            409,
        );
        pedir(
            "PUT",
            &format!("{RUTA_CUENTAS}/{auxiliar}"),
            sesion,
            "nombre=Caja+editada&codigo=AC.10.02&activo=0",
            303,
        );
        assert_eq!(
            db.exec_first::<(bool, u64), _>(
                "SELECT activo,id_usuario_modificacion FROM co_cuentas WHERE id = ?",
                (auxiliar,)
            )
            .unwrap(),
            Some((false, actor))
        );
        let periodo = "nombre=Ejercicio+ficticio&desde=2020-01-01&hasta=2020-12-31";
        pedir("GET", &format!("{RUTA_PERIODOS}/crear"), sesion, "", 200);
        pedir("POST", RUTA_PERIODOS, sesion, periodo, 303);
        pedir(
            "POST",
            RUTA_PERIODOS,
            sesion,
            "nombre=Solapado&desde=2020-12-31&hasta=2021-01-31",
            409,
        );
        pedir(
            "POST",
            RUTA_PERIODOS,
            sesion,
            "nombre=Futuro&desde=2098-01-01&hasta=2098-12-31",
            303,
        );
        let id = |db: &mut Conexion, tabla: &str, nombre: &str| {
            db.exec_first::<u64, _>(
                format!("SELECT id FROM {tabla} WHERE id_empresa = ? AND nombre = ?"),
                (empresa, nombre),
            )
            .unwrap()
            .unwrap()
        };
        let periodo = id(db, "co_periodos", "Ejercicio ficticio");
        let futuro = id(db, "co_periodos", "Futuro");
        pedir(
            "GET",
            &format!("{RUTA_PERIODOS}?q=Ejercicio"),
            sesion,
            "",
            200,
        );
        pedir(
            "GET",
            &format!("{RUTA_PERIODOS}/opciones/cuentas?q=auxiliar"),
            sesion,
            "",
            200,
        );
        pedir(
            "GET",
            &format!("{RUTA_PERIODOS}/{periodo}"),
            sesion,
            "",
            200,
        );
        pedir(
            "GET",
            &format!("{RUTA_PERIODOS}/{periodo}/cerrar"),
            sesion,
            "",
            200,
        );
        pedir(
            "POST",
            &format!("{RUTA_PERIODOS}/{periodo}/cerrar"),
            otra_sesion,
            "motivo=Cierre",
            404,
        );
        pedir(
            "POST",
            &format!("{RUTA_PERIODOS}/{futuro}/cerrar"),
            sesion,
            "motivo=Anticipado",
            409,
        );
        let segunda_cuenta: u64 = db.exec_first(
            "SELECT id FROM co_cuentas WHERE id_empresa=? AND codigo='AC.10.01'", (empresa,),
        ).unwrap().unwrap();
        let numero: u64 = db.exec_first(
            "SELECT COALESCE(MAX(numero),0)+1 FROM co_asientos WHERE id_empresa=?", (empresa,),
        ).unwrap().unwrap();
        let asiento = insertar_id(db,
            "INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total)
             VALUES (?,?,?,'2020-12-20','Asiento legado de prueba',420)", (empresa, periodo, numero),
        ).unwrap();
        db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber)
            VALUES (?,?,?,400,10),(?,?,?,20,410)", (empresa, asiento, auxiliar, empresa, asiento, segunda_cuenta)).unwrap();
        let diario = format!("{}?desde=2020-01-01&hasta=2020-12-31", super::libros::RUTA_DIARIO);
        let informe = pedir("GET", &diario, sesion, "", 200);
        let enlace = format!("href=\"{}/{asiento}\">Revisar asiento N.º {numero}", super::asientos::RUTA_ASIENTOS);
        assert!(informe.contains(&enlace));
        assert!(!pedir("GET", &diario, otra_sesion, "", 200).contains(&enlace));
        let rechazo = pedir("POST", &format!("{RUTA_PERIODOS}/{periodo}/cerrar"), sesion, "motivo=Con+partidas+anomalas", 409);
        assert!(rechazo.contains("asientos inconsistentes"));
        assert!(db.exec_first::<bool, _>("SELECT cerrado_at IS NULL FROM co_periodos WHERE id=?", (periodo,)).unwrap().unwrap());
        assert_eq!(db.exec_first::<u64, _>("SELECT COUNT(*) FROM co_lineas WHERE id_asiento=?", (asiento,)).unwrap(), Some(2));
        db.exec_drop("UPDATE co_lineas SET debe=420,haber=0 WHERE id_asiento=? AND id_cuenta=?", (asiento, auxiliar)).unwrap();
        db.exec_drop("UPDATE co_lineas SET debe=0,haber=420 WHERE id_asiento=? AND id_cuenta=?", (asiento, segunda_cuenta)).unwrap();
        assert!(!pedir("GET", &diario, sesion, "", 200).contains(&enlace));
        pedir(
            "POST",
            &format!("{RUTA_PERIODOS}/{periodo}/cerrar"),
            sesion,
            "motivo=Cierre+de+prueba",
            303,
        );
        pedir(
            "POST",
            &format!("{RUTA_PERIODOS}/{periodo}/cerrar"),
            sesion,
            "motivo=Reintento",
            409,
        );
        assert_eq!(db.exec_first::<(String, u64), _>("SELECT motivo_cierre,id_usuario_modificacion FROM co_periodos WHERE id = ? AND cerrado_at IS NOT NULL", (periodo,)).unwrap(),
            Some(("Cierre de prueba".into(), actor)));
        db.escritura(|db| {
            db.exec_drop("DELETE FROM co_lineas WHERE id_empresa=? AND id_asiento=?", (empresa, asiento))?;
            db.exec_drop("DELETE FROM co_asientos WHERE id_empresa=? AND id=?", (empresa, asiento))
        }).unwrap();
        pedir("GET", &format!("{RUTA_CENTROS}/crear"), sesion, "", 200);
        pedir(
            "POST",
            RUTA_CENTROS,
            sesion,
            "codigo=adm-01&nombre=Administracion&descripcion=Descripcion+de+prueba",
            303,
        );
        pedir(
            "POST",
            RUTA_CENTROS,
            sesion,
            "codigo=ADM-01&nombre=Duplicado",
            422,
        );
        let centro = id(db, "co_centros_costos", "Administracion");
        pedir("GET", &format!("{RUTA_CENTROS}/{centro}"), sesion, "", 200);
        pedir(
            "GET",
            &format!("{RUTA_CENTROS}/{centro}/editar"),
            sesion,
            "",
            200,
        );
        pedir(
            "PUT",
            &format!("{RUTA_CENTROS}/{centro}"),
            otra_sesion,
            "codigo=ADM-02&nombre=Ajeno&activo=0",
            404,
        );
        pedir(
            "PUT",
            &format!("{RUTA_CENTROS}/{centro}"),
            sesion,
            "codigo=ADM-01&nombre=Administracion+editada&activo=0",
            303,
        );
        assert!(
            pedir("GET", &format!("{RUTA_CENTROS}?q=editada"), sesion, "", 200)
                .contains("Administracion editada")
        );
        db.exec_drop(
            "UPDATE users SET is_admin = FALSE WHERE id_empresa = ?",
            (otra_empresa,),
        )
        .unwrap();
        pedir("GET", RUTA_CUENTAS, otra_sesion, "", 403);
        pedir(
            "POST",
            RUTA_CENTROS,
            otra_sesion,
            "codigo=AJENO&nombre=Sin+permiso",
            403,
        );
        db.exec_drop(
            "UPDATE users SET is_admin = TRUE WHERE id_empresa = ?",
            (otra_empresa,),
        )
        .unwrap();
        super::balance::pruebas::balance_web(db, pedir, empresa, otra_empresa, sesion, periodo, actor);
        super::asientos::pruebas::asientos_web(db, pedir, empresa, actor, sesion, otra_sesion);
        super::pruebas_api::operaciones(db, pedir, empresa, otra_empresa);
    }
}
