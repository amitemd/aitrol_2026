//! Consultas y movimientos de inventario con token de empresa.
use super::*;
use crate::modulos::contabilidad::api::{self, Accion};
use mysql::{Params, Value as Sql};
use serde_json::Value;

const LECTURA: &str = "inventarios:leer";
const ESCRITURA: &str = "inventarios:escribir";
type Filtros = HashMap<String, String>;

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/api/v1/inventarios/movimientos",
            get(listar_movimientos).post(crear_movimiento),
        )
        .route(
            "/api/v1/inventarios/ajustes",
            get(listar_ajustes).post(crear_ajuste),
        )
        .route(
            "/api/v1/inventarios/movimientos/{registro}",
            get(detalle_movimiento),
        )
        .route(
            "/api/v1/inventarios/ajustes/{registro}",
            get(detalle_ajuste),
        )
        .route("/api/v1/inventarios/existencias", get(listar_existencias))
        .route("/api/v1/inventarios/reportes", get(listar_reportes))
        .route("/api/v1/inventarios/kardex", get(listar_kardex))
        .route("/api/v1/inventarios/reportes/exportar", get(exportar))
}

#[derive(Clone, Copy)]
enum Seccion {
    Movimientos,
    Ajustes,
    Existencias,
    Reportes,
    Kardex,
}
impl Seccion {
    fn clave(self) -> &'static str {
        match self {
            Self::Movimientos => "movimientos",
            Self::Ajustes => "ajustes",
            Self::Existencias => "existencias",
            Self::Reportes => "reportes",
            Self::Kardex => "kardex",
        }
    }
    fn permiso(self) -> &'static str {
        match self {
            Self::Movimientos => PERMISO,
            Self::Ajustes => "inventarios.ajustes.index",
            Self::Existencias => "inventarios.existencias.index",
            Self::Reportes => "inventarios.reportes.index",
            Self::Kardex => "inventarios.kardex.index",
        }
    }
    fn operaciones(self) -> bool {
        matches!(self, Self::Movimientos | Self::Ajustes)
    }
    fn stock(self) -> bool {
        matches!(self, Self::Existencias | Self::Reportes)
    }
}

fn contexto_api(
    db: &mut crate::persistencia::Conexion,
    c: &api::Contexto<'_>,
    seleccion: &Value,
) -> Result<Contexto, Error> {
    Ok(Contexto {
        empresa: c.empresa,
        sucursal: c.sucursal(db, seleccion)?,
        actor: c.usuario,
    })
}

fn consulta(
    db: &mut crate::persistencia::Conexion,
    a: Contexto,
    s: Seccion,
    q: &Filtros,
    id: Option<u64>,
) -> Result<(String, Vec<Sql>), Error> {
    let fuente = if s.operaciones() {
        vista::OPERACIONES
    } else if s.stock() {
        consultas::STOCK
    } else {
        consultas::KARDEX_SQL
    };
    let alias = if s.operaciones() { "o" } else { "x" };
    let mut sql = fuente.to_owned();
    let mut args = vec![a.empresa.into(), a.sucursal.into()];
    if s.operaciones() {
        args.push(a.sucursal.into());
    }
    if matches!(s, Seccion::Ajustes) {
        sql.push_str(" AND o.tipo IN ('ajuste_entrada','ajuste_salida')");
    }
    if let Some(id) = id {
        sql.push_str(&format!(" AND {alias}.id=?"));
        args.push(id.into());
        return Ok((sql, args));
    }
    for campo in ["id_producto", "id_bodega"] {
        if let Some(id) = vista::filtro_id(q, campo)? {
            if s.operaciones() && campo == "id_bodega" {
                sql.push_str(" AND (o.id_bodega=? OR o.id_bodega_destino=?)");
                args.extend([id.into(), id.into()]);
            } else {
                sql.push_str(&format!(" AND {alias}.{campo}=?"));
                args.push(id.into());
            }
        }
    }
    if let Some(busqueda) = q.get("q") {
        if busqueda.chars().count() > 120 {
            return Err(Error::Campo("q", "Ingresa hasta 120 caracteres."));
        }
        if !busqueda.trim().is_empty() {
            sql.push_str(" AND (LOWER(p.nombre) LIKE ? ESCAPE '!' OR LOWER(p.codigo) LIKE ? ESCAPE '!' OR LOWER(b.nombre) LIKE ? ESCAPE '!')");
            let p = format!(
                "%{}%",
                busqueda
                    .trim()
                    .to_lowercase()
                    .replace('!', "!!")
                    .replace('%', "!%")
                    .replace('_', "!_")
            );
            args.extend([p.clone().into(), p.clone().into(), p.into()]);
        }
    }
    if s.stock() {
        match q.get("bajo_minimo").map(String::as_str) {
            Some("1" | "true") => sql.push_str(" AND x.cantidad<=p.stock_minimo"),
            None | Some("" | "0" | "false") => {}
            _ => return Err(Error::Campo("bajo_minimo", "Selecciona un estado válido.")),
        }
    } else {
        let mut desde = q
            .get("desde")
            .filter(|v| !v.is_empty())
            .map(String::as_str)
            .map(String::from);
        let mut hasta = q
            .get("hasta")
            .filter(|v| !v.is_empty())
            .map(String::as_str)
            .map(String::from);
        for (campo, valor) in [("desde", &desde), ("hasta", &hasta)] {
            if valor
                .as_deref()
                .is_some_and(|v| !aitrol::fiscal::fecha_iso_valida(v))
            {
                return Err(Error::Campo(campo, "Ingresa una fecha válida."));
            }
        }
        if desde
            .as_ref()
            .zip(hasta.as_ref())
            .is_some_and(|(d, h)| d > h)
        {
            return Err(Error::Campo(
                "hasta",
                "La fecha final debe ser igual o posterior a la inicial.",
            ));
        }
        if let Some(periodo) = q.get("periodo") {
            let (_, actual) = crate::modulos::panel::infraestructura::fecha(db)?;
            let periodo = periodo
                .parse::<u16>()
                .ok()
                .filter(|n| (1900..=actual + 1).contains(n))
                .ok_or(Error::Campo("periodo", "Selecciona un período válido."))?;
            let inicio = format!("{periodo}-01-01");
            let fin = format!("{periodo}-12-31");
            desde = Some(desde.map_or(inicio.clone(), |d| d.max(inicio)));
            hasta = Some(hasta.map_or(fin.clone(), |h| h.min(fin)));
        }
        if let Some(d) = desde {
            sql.push_str(" AND CAST(o.created_at AS DATE)>=CAST(? AS DATE)");
            args.push(d.into());
        }
        if let Some(h) = hasta {
            sql.push_str(" AND CAST(o.created_at AS DATE)<=CAST(? AS DATE)");
            args.push(h.into());
        }
    }
    Ok((sql, args))
}

const VINCULO_ASIENTO: &str = "FROM co_asientos a WHERE a.id_empresa=o.id_empresa AND ((a.origen='inventario.movimiento' AND a.id_origen=o.id) OR EXISTS(SELECT 1 FROM com_lineas l WHERE l.id_empresa=a.id_empresa AND l.id_documento=a.id_origen AND ((a.origen IN ('comercial.documento','comercial.recepcion') AND l.id_operacion=o.id) OR (a.origen IN ('comercial.anulacion','comercial.anulacion-recepcion') AND l.id_operacion_reversa=o.id))) OR (a.origen='comercial.importacion-liquidacion' AND EXISTS(SELECT 1 FROM com_partidas_importacion i WHERE i.id_empresa=o.id_empresa AND i.id_importacion=a.id_origen AND i.id_operacion=o.id))) ORDER BY a.id LIMIT 1";

fn proyeccion(db: &crate::persistencia::Conexion, s: Seccion) -> String {
    let texto = db.sql("CHAR", "TEXT");
    let alias = if s.operaciones() { "o" } else { "x" };
    let campos: &[&str] = if s.operaciones() {
        &[
            "id_usuario",
            "id_bodega_destino",
            "tipo",
            "cantidad",
            "costo_unitario",
            "motivo",
            "referencia",
            "clave_operacion",
            "id_traslado_original",
            "estado_recepcion",
            "observacion_recepcion",
            "recibido_at",
            "id_receptor",
            "created_at",
        ]
    } else if s.stock() {
        &["cantidad", "costo_promedio"]
    } else {
        &[
            "id_operacion",
            "variacion",
            "saldo_anterior",
            "saldo",
            "costo_unitario",
            "costo_promedio",
        ]
    };
    let mut partes = Vec::new();
    for campo in ["id", "id_empresa", "id_producto", "id_bodega"]
        .into_iter()
        .chain(campos.iter().copied())
    {
        let campo_sql = if matches!(campo, "created_at" | "recibido_at" | "clave_operacion") {
            format!("CAST({alias}.{campo} AS {texto})")
        } else {
            format!("{alias}.{campo}")
        };
        partes.push(format!("'{campo}',{campo_sql}"));
    }
    partes.push("'producto',p.nombre,'codigo_producto',p.codigo,'bodega',b.nombre".into());
    if s.stock() {
        partes.push("'unidad',p.unidad,'stock_minimo',p.stock_minimo".into());
    } else {
        partes.push(format!("'id_asiento',(SELECT a.id {VINCULO_ASIENTO}),'numero_asiento',(SELECT a.numero {VINCULO_ASIENTO})"));
        if s.operaciones() {
            partes.push(format!("'bodega_destino',d.nombre,'codigo_bodega_destino',d.codigo,'codigo_bodega_origen',b.codigo,'sucursal_origen',b.id_sucursal,'sucursal_destino',d.id_sucursal,'id_guia_remision',g.id,'numero_guia',g.numero_sri,'estado_guia',g.estado_sri,'registro_guia_at',CAST(g.created_at AS {texto}),'numero_documento',(SELECT doc.numero FROM com_lineas l JOIN com_documentos doc ON doc.id_empresa=l.id_empresa AND doc.id=l.id_documento WHERE l.id_empresa=o.id_empresa AND (l.id_operacion=o.id OR l.id_operacion_reversa=o.id) ORDER BY l.id LIMIT 1)"));
        } else {
            partes.push(format!("'tipo',o.tipo,'motivo',o.motivo,'referencia',o.referencia,'created_at',CAST(o.created_at AS {texto})"));
        }
    }
    format!(
        "{}{}{}",
        db.sql("JSON_OBJECT(", "CAST(json_build_object("),
        partes.join(","),
        db.sql(")", ") AS TEXT)")
    )
}

fn presentar(mut fila: Value) -> Value {
    if fila.get("bodega_destino").is_some() {
        let entrada = matches!(fila["tipo"].as_str(), Some("entrada" | "ajuste_entrada"));
        fila["origen_movimiento"] = if entrada {
            Value::Null
        } else {
            fila["bodega"].clone()
        };
        fila["destino_movimiento"] = if entrada {
            fila["bodega"].clone()
        } else {
            fila["bodega_destino"].clone()
        };
    }
    if let (Some(cantidad), Some(minimo), Some(costo)) = (
        fila["cantidad"].as_u64(),
        fila["stock_minimo"].as_u64(),
        fila["costo_promedio"].as_u64(),
    ) {
        fila["bajo_minimo"] = json!(cantidad <= minimo);
        let total = u128::from(cantidad) * u128::from(costo);
        fila["valor_existencia"] =
            json!(format!("{}.{:07}", total / 10_000_000, total % 10_000_000));
    }
    for campo in [
        "cantidad",
        "stock_minimo",
        "variacion",
        "saldo_anterior",
        "saldo",
        "costo_unitario",
        "costo_promedio",
    ] {
        if let Some(n) = fila[campo].as_i64() {
            let (escala, precision) = if campo.starts_with("costo") {
                (10000, 4)
            } else {
                (1000, 3)
            };
            fila[campo] = json!(format!(
                "{}{}",
                if n < 0 { "-" } else { "" },
                vista::cantidad(n.unsigned_abs(), escala, precision)
            ));
        }
    }
    fila
}

fn buscar(
    db: &mut crate::persistencia::Conexion,
    a: Contexto,
    s: Seccion,
    id: u64,
) -> Result<Value, Error> {
    let (sql, args) = consulta(db, a, s, &Filtros::new(), Some(id))?;
    let proyeccion = proyeccion(db, s);
    let texto: String = db
        .exec_first(
            format!("SELECT {proyeccion} {sql}"),
            Params::Positional(args),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let mut fila: Value = serde_json::from_str(&texto).map_err(|_| Error::Base)?;
    let columnas = db.sql("JSON_OBJECT(", "CAST(json_build_object(");
    let fin = db.sql(")", ") AS TEXT)");
    let lineas:Vec<String>=db.exec(format!("SELECT {columnas}'id',k.id,'id_empresa',k.id_empresa,'id_operacion',k.id_operacion,'id_producto',k.id_producto,'id_bodega',k.id_bodega,'variacion',k.variacion,'saldo_anterior',k.saldo_anterior,'saldo',k.saldo,'costo_unitario',k.costo_unitario,'costo_promedio',k.costo_promedio,'bodega',b.nombre{fin} FROM inv_kardex k JOIN inv_bodegas b ON b.id_empresa=k.id_empresa AND b.id=k.id_bodega WHERE k.id_empresa=? AND k.id_operacion=? ORDER BY k.id"),(a.empresa,id))?;
    let lineas = lineas
        .into_iter()
        .map(|linea| {
            serde_json::from_str(&linea)
                .map(presentar)
                .map_err(|_| Error::Base)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if fila["tipo"] == "transferencia" {
        let valor = (u128::from(fila["cantidad"].as_u64().ok_or(Error::Base)?)
            * u128::from(fila["costo_unitario"].as_u64().ok_or(Error::Base)?)
            + 50000)
            / 100000;
        fila["valor_trasladado"] = json!(format!("{}.{:02}", valor / 100, valor % 100));
    }
    fila["lineas"] = json!(lineas);
    Ok(presentar(fila))
}

async fn listar(estado: Estado, headers: HeaderMap, q: Filtros, s: Seccion) -> Response {
    api::ejecutar_con_alcance(
        estado,
        headers,
        s.permiso(),
        Accion::Leer,
        LECTURA,
        move |db, c| {
            let ambito = contexto_api(db, &c, &json!(q.get("id_sucursal")))?;
            let pagina = vista::pagina(&q)?;
            let limite = q
                .get("per_page")
                .map(|l| {
                    l.parse::<u64>()
                        .ok()
                        .filter(|n| (1..=100).contains(n))
                        .ok_or(Error::Campo("per_page", "Selecciona entre 1 y 100 filas."))
                })
                .transpose()?
                .unwrap_or(20);
            let (sql, args) = consulta(db, ambito, s, &q, None)?;
            let (total, datos) = db.lectura::<_, Error>(|db| {
                let total: u64 = db
                    .exec_first(
                        format!("SELECT COUNT(*) {sql}"),
                        Params::Positional(args.clone()),
                    )?
                    .unwrap_or(0);
                let orden = if s.operaciones() {
                    "o.id DESC"
                } else if s.stock() {
                    "p.nombre,b.nombre,x.id"
                } else {
                    "x.id DESC"
                };
                let mut args = args;
                args.extend([limite.into(), ((pagina - 1) * limite).into()]);
                let filas: Vec<String> = db.exec(
                    format!(
                        "SELECT {} {sql} ORDER BY {orden} LIMIT ? OFFSET ?",
                        proyeccion(db, s)
                    ),
                    Params::Positional(args),
                )?;
                let datos = filas
                    .into_iter()
                    .map(|f| {
                        serde_json::from_str(&f)
                            .map(presentar)
                            .map_err(|_| Error::Base)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok((total, datos))
            })?;
            let mut filtros: Vec<_> = q.iter().filter(|(k, _)| k.as_str() != "page").collect();
            filtros.sort_by_key(|(k, _)| *k);
            let filtros = filtros
                .into_iter()
                .map(|(k, v)| format!("{}={}&", vista::url(k), vista::url(v)))
                .collect::<String>();
            Ok(Json(api::paginado(
                pagina,
                limite,
                total,
                &format!("{}/api/v1/inventarios/{}", c.origen, s.clave()),
                &filtros,
                datos,
            ))
            .into_response())
        },
    )
    .await
}

async fn listar_movimientos(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(q): Query<Filtros>,
) -> Response {
    listar(e, h, q, Seccion::Movimientos).await
}
async fn listar_ajustes(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(q): Query<Filtros>,
) -> Response {
    listar(e, h, q, Seccion::Ajustes).await
}
async fn listar_existencias(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(q): Query<Filtros>,
) -> Response {
    listar(e, h, q, Seccion::Existencias).await
}
async fn listar_reportes(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(q): Query<Filtros>,
) -> Response {
    listar(e, h, q, Seccion::Reportes).await
}
async fn listar_kardex(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(q): Query<Filtros>,
) -> Response {
    listar(e, h, q, Seccion::Kardex).await
}

async fn detalle_api(
    estado: Estado,
    h: HeaderMap,
    q: Filtros,
    registro: String,
    s: Seccion,
) -> Response {
    api::ejecutar_con_alcance(
        estado,
        h,
        s.permiso(),
        Accion::Leer,
        LECTURA,
        move |db, c| {
            let ambito = contexto_api(db, &c, &json!(q.get("id_sucursal")))?;
            Ok(api::registro(buscar(db, ambito, s, id(&registro)?)?, None))
        },
    )
    .await
}
async fn detalle_movimiento(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(i): Path<String>,
    Query(q): Query<Filtros>,
) -> Response {
    detalle_api(e, h, q, i, Seccion::Movimientos).await
}
async fn detalle_ajuste(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(i): Path<String>,
    Query(q): Query<Filtros>,
) -> Response {
    detalle_api(e, h, q, i, Seccion::Ajustes).await
}

async fn crear_api(estado: Estado, q: Filtros, r: Request, s: Seccion) -> Response {
    let headers = r.headers().clone();
    let mut datos = match api::documento(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    api::ejecutar_con_alcance(
        estado,
        headers,
        s.permiso(),
        Accion::Escribir,
        ESCRITURA,
        move |db, c| {
            let seleccion = if datos["id_sucursal"].is_null() {
                json!(q.get("id_sucursal"))
            } else {
                datos["id_sucursal"].clone()
            };
            let a = contexto_api(db, &c, &seleccion)?;
            let objeto = datos.as_object_mut().ok_or(Error::Base)?;
            objeto.remove("cuenta_origen");
            objeto.remove("cuenta_destino");
            let (id, repetida) =
                if datos["tipo"] == "transferencia" && matches!(s, Seccion::Movimientos) {
                    traslados::registrar(db, a, &Traslado::validar(&datos)?)?
                } else {
                    traslados::registrar_directo(db, a, &datos, matches!(s, Seccion::Ajustes))?
                };
            let ruta = format!("/inventarios/{}", s.clave());
            Ok(api::registro(
                buscar(db, a, s, id)?,
                (!repetida).then_some((c.origen, &ruta, id)),
            ))
        },
    )
    .await
}
async fn crear_movimiento(
    State(e): State<Estado>,
    Query(q): Query<Filtros>,
    r: Request,
) -> Response {
    crear_api(e, q, r, Seccion::Movimientos).await
}
async fn crear_ajuste(State(e): State<Estado>, Query(q): Query<Filtros>, r: Request) -> Response {
    crear_api(e, q, r, Seccion::Ajustes).await
}
async fn exportar(State(e): State<Estado>, h: HeaderMap, Query(q): Query<Filtros>) -> Response {
    api::ejecutar_con_alcance(
        e,
        h,
        Seccion::Reportes.permiso(),
        Accion::Leer,
        LECTURA,
        move |db, c| {
            let a = contexto_api(db, &c, &json!(q.get("id_sucursal")))?;
            consultas::csv_stock(db, a, &q)
        },
    )
    .await
}
