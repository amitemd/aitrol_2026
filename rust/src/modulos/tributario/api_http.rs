//! Papel de trabajo tributario y respaldos para consumidores de la API v1.
use super::*;
use crate::modulos::{
    comercial::codificar_consulta,
    contabilidad::api::{self, Accion},
    selectores,
};
use mysql::Params;

const LECTURA: &str = "tributario:leer";
const ESCRITURA: &str = "tributario:escribir";
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/api/v1/tributario/{seccion}",
            get(indice)
                .post(crear)
                .layer(DefaultBodyLimit::max(15 * 1024 * 1024)),
        )
        .route("/api/v1/tributario/{seccion}/{registro}", get(detalle))
        .route(
            "/api/v1/tributario/{seccion}/{registro}/exportar",
            get(exportar),
        )
        .route(
            "/api/v1/tributario/{seccion}/{registro}/revisar",
            axum::routing::post(revisar),
        )
        .route(
            "/api/v1/tributario/{seccion}/{registro}/reabrir",
            axum::routing::post(reabrir),
        )
        .route(
            "/api/v1/tributario/{seccion}/{registro}/registrar-entrega",
            axum::routing::post(entregar),
        )
        .route(
            "/api/v1/tributario/formulario-107/nomina",
            get(listar_nomina).post(guardar_nomina),
        )
        .route(
            "/api/v1/tributario/documentos/{registro}/descargar",
            get(descargar),
        )
}

fn seccion(clave: &str) -> Option<Seccion> {
    secciones().find(|s| s.clave == clave)
}
fn declaracion(clave: &str) -> Option<Seccion> {
    seccion(clave).filter(|s| s.formato() || s.clave == "declaraciones")
}

fn contexto<'a>(c: &'a api::Contexto<'a>) -> ContextoTributario<'a> {
    ContextoTributario {
        empresa: c.empresa,
        cuenta: c.cuenta,
    }
}

fn formatos(s: &ContextoTributario<'_>, sec: Seccion) -> String {
    let claves = FORMATOS
        .into_iter()
        .filter(|f| (!sec.formato() || f.clave == sec.clave) && s.cuenta.permiso(f.permiso, "leer"))
        .map(|f| format!("'{}'", f.clave))
        .collect::<Vec<_>>();
    if claves.is_empty() {
        "NULL".into()
    } else {
        claves.join(",")
    }
}

fn presentar(mut fila: Value) -> Value {
    for campo in [
        "base",
        "tasa",
        "retenido",
        "impuesto",
        "total",
        "ingresos_gravados",
        "ingresos_exentos",
        "aporte_personal",
        "retencion",
        "base_registrada",
        "renta_retenida",
        "iva_ventas",
        "iva_compras",
        "iva_retenido_compras",
        "iva_retenido_ventas",
    ] {
        if let Some(n) = fila[campo].as_i64() {
            let a = n.unsigned_abs();
            fila[campo] = json!(format!(
                "{}{}.{:02}",
                if n < 0 { "-" } else { "" },
                a / 100,
                a % 100
            ));
        }
    }
    fila
}

fn expresion(db: &Conexion, campos: Vec<String>) -> String {
    format!(
        "{}{}{}",
        db.sql("JSON_OBJECT(", "CAST(json_build_object("),
        campos.join(","),
        db.sql(")", ") AS TEXT)")
    )
}

fn campos(db: &Conexion, alias: &str, nombres: &[&str]) -> Vec<String> {
    let t = db.sql("CHAR", "TEXT");
    nombres
        .iter()
        .map(|n| {
            let campo = if matches!(
                *n,
                "desde" | "hasta" | "fecha_externa" | "created_at" | "updated_at"
            ) {
                format!("CAST({alias}.{n} AS {t})")
            } else {
                format!("{alias}.{n}")
            };
            format!("'{n}',{campo}")
        })
        .collect()
}

const CAMPOS_PAPEL: &[&str] = &[
    "id",
    "id_empresa",
    "formato",
    "desde",
    "hasta",
    "estado",
    "referencia_externa",
    "fecha_externa",
    "created_at",
    "updated_at",
];
const CAMPOS_NOMINA: &[&str] = &[
    "id",
    "id_empresa",
    "ejercicio",
    "identificacion",
    "nombre",
    "ingresos_gravados",
    "ingresos_exentos",
    "aporte_personal",
    "retencion",
    "id_usuario_creacion",
    "id_usuario_modificacion",
    "created_at",
    "updated_at",
];
const CAMPOS_DOCUMENTO: &[&str] = &[
    "id",
    "id_declaracion",
    "id_usuario_creacion",
    "created_at",
    "nombre",
    "tipo",
    "bytes",
    "extension",
    "sha256",
];

fn papel_json(
    db: &mut Conexion,
    s: &ContextoTributario<'_>,
    p: &datos::Papel,
) -> Result<Value, Error> {
    let mut campos = campos(db, "d", CAMPOS_PAPEL);
    campos.extend([
        "'id_usuario_creacion',d.id_usuario_creacion".into(),
        "'id_usuario_modificacion',d.id_usuario_modificacion".into(),
    ]);
    let texto: String = db
        .exec_first(
            format!(
                "SELECT {} FROM tr_declaraciones d WHERE d.id_empresa=? AND d.id=?",
                expresion(db, campos)
            ),
            (s.empresa, p.id),
        )?
        .ok_or(NO_ENCONTRADO)?;
    let mut fila: Value = serde_json::from_str(&texto).map_err(|_| Error::Base)?;
    fila["resumen"] = presentar(p.resumen.clone());
    fila["detalle"] = json!(p.detalle.iter().cloned().map(presentar).collect::<Vec<_>>());
    fila["observaciones"] = json!(p.observaciones);
    Ok(fila)
}

fn ficha(
    db: &mut Conexion,
    s: &ContextoTributario<'_>,
    sec: Seccion,
    id: u64,
) -> Result<Value, Error> {
    if sec.formato() || sec.clave == "declaraciones" {
        let p = datos::obtener(db, s, None, sec, id)?;
        return papel_json(db, s, &p);
    }
    let (tabla, col) = if sec.clave == "nomina" {
        ("tr_nomina", CAMPOS_NOMINA)
    } else {
        ("tr_documentos", CAMPOS_DOCUMENTO)
    };
    let texto = db
        .exec_first::<String, _>(
            format!(
                "SELECT {} FROM {tabla} r WHERE r.id_empresa=? AND r.id=?",
                expresion(db, campos(db, "r", col))
            ),
            (s.empresa, id),
        )?
        .ok_or(NO_ENCONTRADO)?;
    serde_json::from_str(&texto)
        .map(presentar)
        .map_err(|_| Error::Base)
}

fn numero(q: &Filtros, k: &'static str, min: u64, max: u64) -> Result<Option<u64>, Error> {
    q.get(k)
        .filter(|v| !v.is_empty())
        .map(|v| {
            v.parse::<u64>()
                .ok()
                .filter(|n| (min..=max).contains(n))
                .ok_or(Error::Campo(
                    k,
                    "Ingresa un valor dentro del rango permitido.",
                ))
        })
        .transpose()
}

fn listar(
    db: &mut Conexion,
    c: &api::Contexto<'_>,
    sec: Seccion,
    q: &Filtros,
) -> Result<Value, Error> {
    let s = contexto(c);
    let (_, actual) = fecha(db)?;
    let periodo = numero(q, "periodo", 1900, u64::from(actual) + 1)?;
    let ejercicio = numero(q, "ejercicio", 1900, 2100)?;
    let pagina = numero(q, "page", 1, 100000)?.unwrap_or(1);
    let limite = numero(q, "per_page", 1, 100)?.unwrap_or(20);
    let estado = q.get("estado").filter(|v| !v.is_empty());
    if estado.is_some_and(|e| {
        !matches!(
            e.as_str(),
            "borrador" | "revisado" | "presentado" | "entregado"
        )
    }) {
        return Err(Error::Campo("estado", "Selecciona un estado válido."));
    }
    let mut args = vec![s.empresa.into()];
    let (mut sql, proyeccion, orden) = match sec.clave {
        "nomina" => (
            "FROM tr_nomina r WHERE r.id_empresa=?".into(),
            expresion(db, campos(db, "r", CAMPOS_NOMINA)),
            "r.ejercicio DESC,r.nombre,r.id",
        ),
        "documentos" | "procesos" => {
            let (tabla, nombres) = if sec.clave == "documentos" {
                ("tr_documentos", CAMPOS_DOCUMENTO)
            } else {
                (
                    "tr_eventos",
                    &[
                        "id",
                        "id_declaracion",
                        "id_usuario_creacion",
                        "created_at",
                        "accion",
                        "detalle",
                    ][..],
                )
            };
            let mut c = campos(db, "r", nombres);
            c.extend(campos(db, "d", &["formato", "desde", "hasta"]));
            (
                format!(
                    "FROM {tabla} r JOIN tr_declaraciones d ON d.id_empresa=r.id_empresa AND d.id=r.id_declaracion WHERE d.id_empresa=? AND d.formato IN ({})",
                    formatos(&s, sec)
                ),
                expresion(db, c),
                "r.id DESC",
            )
        }
        _ => (
            format!(
                "FROM tr_declaraciones d WHERE d.id_empresa=? AND d.formato IN ({})",
                formatos(&s, sec)
            ),
            expresion(db, campos(db, "d", CAMPOS_PAPEL)),
            "d.desde DESC,d.id DESC",
        ),
    };
    for anio in [periodo, ejercicio].into_iter().flatten() {
        if sec.clave == "nomina" {
            sql.push_str(" AND r.ejercicio=?");
            args.push(anio.into());
        } else {
            sql.push_str(" AND d.desde>=? AND d.desde<?");
            args.extend([
                format!("{anio}-01-01").into(),
                format!("{}-01-01", anio + 1).into(),
            ]);
        }
    }
    if let Some(estado) = estado.filter(|_| sec.formato() || sec.clave == "declaraciones") {
        sql.push_str(" AND d.estado=?");
        args.push(estado.into());
    }
    let (total, filas) = db.lectura::<_, Error>(|db| {
        let total = db
            .exec_first::<u64, _>(
                format!("SELECT COUNT(*) {sql}"),
                Params::Positional(args.clone()),
            )?
            .unwrap_or(0);
        args.extend([limite.into(), ((pagina - 1) * limite).into()]);
        let filas: Vec<String> = db.exec(
            format!("SELECT {proyeccion} {sql} ORDER BY {orden} LIMIT ? OFFSET ?"),
            Params::Positional(args),
        )?;
        let filas = filas
            .into_iter()
            .map(|f| {
                serde_json::from_str(&f)
                    .map(presentar)
                    .map_err(|_| Error::Base)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok((total, filas))
    })?;
    let filtros = q
        .iter()
        .filter(|(k, _)| k.as_str() != "page")
        .map(|(k, v)| format!("{}={}&", codificar_consulta(k), codificar_consulta(v)))
        .collect::<String>();
    Ok(api::paginado(
        pagina,
        limite,
        total,
        &format!("{}/api/v1{}", c.origen, sec.ruta),
        &filtros,
        filas,
    ))
}

async fn indice(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(clave): Path<String>,
    Query(q): Query<Filtros>,
) -> Response {
    let Some(sec) = seccion(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    listar_api(e, h, sec, q).await
}
async fn listar_nomina(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(q): Query<Filtros>,
) -> Response {
    listar_api(e, h, NOMINA, q).await
}
async fn listar_api(e: Estado, h: HeaderMap, sec: Seccion, q: Filtros) -> Response {
    api::ejecutar_con_alcance(e, h, sec.permiso, Accion::Leer, LECTURA, move |db, c| {
        Ok(Json(listar(db, &c, sec, &q)?).into_response())
    })
    .await
}

async fn detalle(
    State(e): State<Estado>,
    h: HeaderMap,
    Path((clave, id)): Path<(String, u64)>,
) -> Response {
    let Some(sec) = declaracion(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    api::ejecutar_con_alcance(e, h, sec.permiso, Accion::Leer, LECTURA, move |db, c| {
        Ok(api::registro(ficha(db, &contexto(&c), sec, id)?, None))
    })
    .await
}

async fn exportar(
    State(e): State<Estado>,
    h: HeaderMap,
    Path((clave, id)): Path<(String, u64)>,
) -> Response {
    let Some(sec) = declaracion(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    api::ejecutar_con_alcance(e, h, sec.permiso, Accion::Leer, LECTURA, move |db, c| {
        vista::exportar(&datos::obtener(db, &contexto(&c), None, sec, id)?)
    })
    .await
}

async fn descargar(State(e): State<Estado>, h: HeaderMap, Path(id): Path<u64>) -> Response {
    let raiz = e.archivos_privados.clone();
    api::ejecutar_con_alcance(
        e,
        h,
        DOCUMENTOS.permiso,
        Accion::Leer,
        LECTURA,
        move |db, c| archivos::descargar_privado(db, &contexto(&c), None, id, &raiz),
    )
    .await
}

async fn crear(State(e): State<Estado>, Path(clave): Path<String>, r: Request) -> Response {
    let Some(sec) = seccion(&clave).filter(|s| s.formato() || s.clave == "documentos") else {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    };
    guardar(e, sec, None, "crear", r).await
}
async fn guardar_nomina(State(e): State<Estado>, r: Request) -> Response {
    guardar(e, NOMINA, None, "crear", r).await
}
async fn revisar(
    State(e): State<Estado>,
    Path((clave, id)): Path<(String, u64)>,
    r: Request,
) -> Response {
    transicion_api(e, clave, id, "revisar", r).await
}
async fn reabrir(
    State(e): State<Estado>,
    Path((clave, id)): Path<(String, u64)>,
    r: Request,
) -> Response {
    transicion_api(e, clave, id, "reabrir", r).await
}
async fn entregar(
    State(e): State<Estado>,
    Path((clave, id)): Path<(String, u64)>,
    r: Request,
) -> Response {
    transicion_api(e, clave, id, "registrar-entrega", r).await
}

async fn transicion_api(
    e: Estado,
    clave: String,
    id: u64,
    accion: &'static str,
    r: Request,
) -> Response {
    let Some(sec) = declaracion(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    guardar(e, sec, Some(id), accion, r).await
}

async fn guardar(
    e: Estado,
    sec: Seccion,
    id: Option<u64>,
    accion: &'static str,
    r: Request,
) -> Response {
    let h = r.headers().clone();
    let mut entrada = match api::documento(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let raiz = e.archivos_privados.clone();
    let permiso = if id.is_some() {
        Accion::Actualizar
    } else {
        Accion::Escribir
    };
    api::ejecutar_con_alcance(e, h, sec.permiso, permiso, ESCRITURA, move |db, c| {
        let s = contexto(&c);
        if !s.cuenta.permiso(sec.permiso, "leer") {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        let (hoy, actual) = fecha(db)?;
        let mut pendiente = None;
        let resultado = db.escritura::<_, Error>(|db| {
            db.exec_first::<u64, _>(
                "SELECT id FROM erp_empresas WHERE id=? FOR UPDATE",
                (s.empresa,),
            )?
            .ok_or(Error::Base)?;
            if let Some(id) = id {
                let p = datos::obtener(db, &s, None, sec, id)?;
                datos::transicion(db, &s, &p, accion, &entrada, &hoy, &raiz)?;
                return Ok((id, false));
            }
            if sec.clave == "documentos" {
                return archivos::adjuntar(db, &s, None, &entrada, &raiz, &mut pendiente)
                    .map(|id| (id, true));
            }
            let anio = administracion::entero(&entrada["ejercicio"])
                .filter(|n| (1900..=u64::from(actual)).contains(n))
                .ok_or(Error::Campo("ejercicio", "Selecciona un ejercicio válido."))?
                as u16;
            if sec.clave == "nomina" {
                let identificacion = texto(&entrada, "identificacion", 30)?;
                if !identificacion
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-'))
                {
                    return Err(Error::Campo(
                        "identificacion",
                        "Ingresa una identificación válida.",
                    ));
                }
                entrada["identificacion"] = json!(identificacion.to_uppercase());
                datos::nomina(db, &s, anio, &entrada, &hoy).map(|id| (id, false))
            } else {
                datos::preparar(db, &s, anio, sec, &entrada, &hoy).map(|id| (id, false))
            }
        });
        if resultado.is_err()
            && let Some(path) = pendiente
        {
            let _ = std::fs::remove_file(path);
        }
        let (id, nuevo) = resultado?;
        let registro = ficha(db, &s, sec, id)?;
        Ok(if nuevo {
            (StatusCode::CREATED, Json(json!({"data":registro}))).into_response()
        } else {
            api::registro(registro, None)
        })
    })
    .await
}

pub(super) async fn opciones_web(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(q): Query<Filtros>,
) -> Response {
    administracion::ejecutar(e,h,Acceso::Permiso(DOCUMENTOS.permiso,"escribir"),false,move|db,s|{
        let s=ContextoTributario::from(&s);let t=db.sql("CHAR","TEXT");
        let busqueda=q.get("q").map_or("",String::as_str);
        if busqueda.chars().count()>120{return Err(Error::Campo("q","Usa hasta 120 caracteres."));}
        let pagina=numero(&q,"page",1,100000)?.unwrap_or(1);
        let patron=selectores::patron(busqueda);
        let filas:Vec<(u64,String,String,String)>=db.exec(format!("SELECT id,formato,CAST(desde AS {t}),CAST(hasta AS {t}) FROM tr_declaraciones WHERE id_empresa=? AND formato IN ({}) AND (LOWER(formato) LIKE ? ESCAPE '!' OR CAST(desde AS {t}) LIKE ? ESCAPE '!') ORDER BY desde DESC,id DESC LIMIT 21 OFFSET ?",formatos(&s,DECLARACIONES)),(s.empresa,&patron,&patron,(pagina-1)*20))?;
        let mas=filas.len()>20;
        let opciones=filas.into_iter().take(20).map(|(id,f,d,h)|json!({"id":id,"text":format!("{} · {d} a {h}",seccion(&f).map_or(f.as_str(),|s|s.titulo))})).collect::<Vec<_>>();
        Ok(Json(json!({"results":opciones,"pagination":{"more":mas}})).into_response())
    }).await
}
