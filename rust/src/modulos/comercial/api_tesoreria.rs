//! Acceso a caja y bancos con tokens de empresa y las mismas transacciones web.
use super::super::{conciliaciones, cuentas, operaciones};
use super::*;
use crate::modulos::contabilidad::api::{self, Accion};
use axum::{Json, extract::Request};
use serde_json::json;

const LECTURA: &str = "caja-bancos:leer";
const ESCRITURA: &str = "caja-bancos:escribir";
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
type Parametros = HashMap<String, String>;

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/api/v1/caja-bancos/{seccion}",
            get(indice)
                .post(crear)
                .layer(DefaultBodyLimit::max(cuentas::LIMITE_FORMULARIO)),
        )
        .route(
            "/api/v1/caja-bancos/{seccion}/{registro}",
            get(detalle).put(editar),
        )
        .route(
            "/api/v1/caja-bancos/{seccion}/{registro}/revertir",
            axum::routing::post(revertir),
        )
        .route(
            "/api/v1/caja-bancos/cierres/{registro}/cerrar",
            axum::routing::post(cerrar),
        )
        .route(
            "/api/v1/caja-bancos/conciliacion/{registro}/conciliar",
            axum::routing::post(conciliar),
        )
        .route(
            "/api/v1/caja-bancos/conciliacion/{registro}/desconciliar",
            axum::routing::post(desconciliar),
        )
        .route(
            "/api/v1/caja-bancos/conciliacion/{registro}/candidatos",
            get(candidatos),
        )
        .route("/api/v1/caja-bancos/reportes/exportar", get(exportar))
}

fn contexto(
    db: &mut Conexion,
    c: &api::Contexto<'_>,
    q: &Parametros,
    datos: &Value,
) -> Result<Ambito, Error> {
    let seleccion = if datos["id_sucursal"].is_null() {
        json!(q.get("id_sucursal"))
    } else {
        datos["id_sucursal"].clone()
    };
    let (_, actual) = crate::modulos::panel::infraestructura::fecha(db)?;
    let periodo = q
        .get("periodo")
        .map(|v| {
            v.parse::<u16>()
                .ok()
                .filter(|n| (1900..=actual + 1).contains(n))
                .ok_or(Error::Campo("periodo", "Selecciona un período válido."))
        })
        .transpose()?
        .unwrap_or(actual);
    Ok(Ambito {
        empresa: c.empresa,
        sucursal: c.sucursal(db, &seleccion)?,
        periodo,
    })
}

fn referencia(alias: &str, prefijo: &str, origen: &str) -> String {
    let mut campos = Vec::new();
    for (nombre, columna) in [("id", "id"), ("numero", "numero")] {
        campos.push(format!("'{nombre}_{prefijo}',(SELECT a.{columna} FROM co_asientos a WHERE a.id_empresa={alias}.id_empresa AND a.origen='tesoreria.operacion' AND a.id_origen={origen} ORDER BY a.id LIMIT 1)"));
    }
    campos.join(",")
}

fn columnas(db: &Conexion, seccion: Seccion) -> String {
    let alias = if seccion == Seccion::Cuentas {
        "c"
    } else {
        "r"
    };
    let campos: &[&str] = match seccion {
        Seccion::Cuentas => &[
            "id_sucursal",
            "codigo",
            "nombre",
            "tipo",
            "moneda",
            "banco",
            "ultimos_digitos",
            "saldo",
            "activo",
            "id_cuenta_bancaria",
            "id_cuenta_pasivo",
            "limite_credito",
        ],
        Seccion::Cierres => &[
            "id_cuenta",
            "saldo_apertura",
            "saldo_cierre",
            "efectivo_contado",
            "diferencia",
            "observacion",
            "cerrado_at",
        ],
        Seccion::Extractos => &["id_cuenta", "nombre", "importadas", "omitidas"],
        Seccion::Conciliacion => &[
            "id_extracto",
            "id_cuenta",
            "id_asiento",
            "fecha",
            "referencia",
            "descripcion",
            "importe",
        ],
        Seccion::Libro => &[
            "id_operacion",
            "id_cuenta",
            "id_cierre",
            "variacion",
            "saldo_anterior",
            "saldo",
        ],
        _ => &[
            "id_sucursal",
            "tipo",
            "fecha",
            "moneda",
            "importe",
            "concepto",
            "referencia",
            "clave_operacion",
            "id_reversa_de",
            "flujo_contable",
            "id_factura_compra",
            "id_tarjeta_debito",
        ],
    };
    let texto = db.sql("CHAR", "TEXT");
    let mut partes = Vec::new();
    let auditoria = if seccion == Seccion::Libro {
        &[][..]
    } else {
        &[
            "id_usuario_creacion",
            "id_usuario_modificacion",
            "created_at",
            "updated_at",
        ][..]
    };
    for campo in ["id", "id_empresa"]
        .into_iter()
        .chain(campos.iter().copied())
        .chain(auditoria.iter().copied())
    {
        let valor = if matches!(
            campo,
            "fecha" | "cerrado_at" | "created_at" | "updated_at" | "clave_operacion"
        ) {
            format!("CAST({alias}.{campo} AS {texto})")
        } else {
            format!("{alias}.{campo}")
        };
        partes.push(format!("'{campo}',{valor}"));
    }
    match seccion {
        Seccion::Cuentas => {
            partes.push("'saldo_disponible',CASE WHEN c.tipo='tarjeta_debito' THEN (SELECT b.saldo FROM cb_cuentas b WHERE b.id_empresa=c.id_empresa AND b.id_sucursal=c.id_sucursal AND b.id=c.id_cuenta_bancaria) WHEN c.tipo='tarjeta_credito' THEN CASE WHEN c.limite_credito IS NOT NULL THEN CASE WHEN c.limite_credito>=c.saldo THEN c.limite_credito-c.saldo ELSE 0 END END ELSE c.saldo END".into());
        }
        Seccion::Cierres => {
            partes.push("'cuenta',c.nombre,'moneda',c.moneda,'saldo_actual',c.saldo".into())
        }
        Seccion::Extractos => partes.push("'cuenta',c.nombre,'moneda',c.moneda".into()),
        Seccion::Conciliacion => {
            partes.push("'cuenta',c.nombre,'moneda',c.moneda".into());
            partes.push(referencia("r","asiento_contable","(SELECT a.id_operacion FROM cb_asientos a WHERE a.id_empresa=r.id_empresa AND a.id=r.id_asiento)"));
        }
        Seccion::Libro => {
            partes.push(format!("'tipo',m.tipo,'fecha',CAST(m.fecha AS {texto}),'moneda',m.moneda,'concepto',m.concepto,'referencia',m.referencia,'id_reversa_de',m.id_reversa_de,'id_tarjeta_debito',m.id_tarjeta_debito,'tipo_cuenta',c.tipo,'variacion_deuda',CASE WHEN c.tipo='tarjeta_credito' THEN -r.variacion END,'cuenta',c.nombre,'codigo_cuenta',c.codigo,'linea_conciliada',(SELECT x.id FROM cb_lineas_extracto x WHERE x.id_empresa=r.id_empresa AND x.id_asiento=r.id),'id_reversion',(SELECT x.id FROM cb_operaciones x WHERE x.id_empresa=m.id_empresa AND x.id_reversa_de=m.id)"));
            partes.push(referencia("r", "asiento", "r.id_operacion"));
        }
        _ => {
            partes.push(format!("'origen',{},'destino',{},'id_reversion',(SELECT x.id FROM cb_operaciones x WHERE x.id_empresa=r.id_empresa AND x.id_sucursal=r.id_sucursal AND x.id_reversa_de=r.id)",seccion.columnas()[3].1,seccion.columnas()[4].1));
            partes.push(referencia("r", "asiento", "r.id"));
            partes.push(referencia("r","asiento_reversion","(SELECT x.id FROM cb_operaciones x WHERE x.id_empresa=r.id_empresa AND x.id_sucursal=r.id_sucursal AND x.id_reversa_de=r.id)"));
        }
    }
    format!(
        "{}{}{}",
        db.sql("JSON_OBJECT(", "CAST(json_build_object("),
        partes.join(","),
        db.sql(")", ") AS TEXT)")
    )
}

fn convertir(mut fila: Value) -> Value {
    for campo in [
        "importe",
        "saldo",
        "saldo_actual",
        "saldo_disponible",
        "limite_credito",
        "variacion_deuda",
        "variacion",
        "saldo_anterior",
        "saldo_apertura",
        "saldo_cierre",
        "efectivo_contado",
        "diferencia",
    ] {
        if let Some(valor) = fila[campo].as_i64() {
            fila[campo] = json!(importe_signado(valor).replace('−', "-"));
        }
    }
    if let Some(activo) = administracion::bandera(&fila["activo"]) {
        fila["activo"] = json!(activo);
    }
    fila
}

fn filas(
    db: &mut Conexion,
    seccion: Seccion,
    c: &Seleccion,
    limite: u64,
    inicio: u64,
) -> Result<Vec<Value>, Error> {
    let mut args = c.valores.clone();
    args.extend([limite.into(), inicio.into()]);
    db.exec::<String, _>(
        format!(
            "SELECT {} {} ORDER BY {} LIMIT ? OFFSET ?",
            columnas(db, seccion),
            c.sql,
            c.orden
        ),
        Params::Positional(args),
    )?
    .into_iter()
    .map(|texto| {
        serde_json::from_str(&texto)
            .map(convertir)
            .map_err(|_| Error::Base)
    })
    .collect()
}

fn ficha(db: &mut Conexion, a: &Ambito, s: Seccion, id: u64) -> Result<Value, Error> {
    let f = Filtros::leer(Parametros::new(), s)?;
    let c = seleccion(s, a, &f, Some(id));
    let mut registro = filas(db, s, &c, 1, 0)?.pop().ok_or(NO_ENCONTRADO)?;
    if s.tipos().is_some() {
        let mut c = seleccion(Seccion::Libro, a, &f, None);
        c.sql.push_str(" AND r.id_operacion=?");
        c.valores.push(id.into());
        c.orden = "r.id";
        registro["asientos"] = json!(filas(db, Seccion::Libro, &c, 100, 0)?);
    } else if s == Seccion::Conciliacion {
        let texto = db.sql("CHAR", "TEXT");
        let inicio = db.sql("JSON_OBJECT(", "CAST(json_build_object(");
        let fin = db.sql(")", ") AS TEXT)");
        let historial:Vec<String>=db.exec(format!("SELECT {inicio}'id',h.id,'id_empresa',h.id_empresa,'id_linea_extracto',h.id_linea_extracto,'id_asiento',h.id_asiento,'accion',h.accion,'motivo',h.motivo,'id_usuario_creacion',h.id_usuario_creacion,'id_usuario_modificacion',h.id_usuario_modificacion,'created_at',CAST(h.created_at AS {texto}),'updated_at',CAST(h.updated_at AS {texto}){fin} FROM cb_conciliaciones h WHERE h.id_empresa=? AND h.id_linea_extracto=? ORDER BY h.id"),(a.empresa,id))?;
        registro["historial"] = json!(
            historial
                .into_iter()
                .map(|texto| serde_json::from_str::<Value>(&texto).map_err(|_| Error::Base))
                .collect::<Result<Vec<_>, _>>()?
        );
    }
    Ok(registro)
}

fn listado_json(
    db: &mut Conexion,
    c: &api::Contexto<'_>,
    q: &Parametros,
    s: Seccion,
    consulta: &Seleccion,
    f: &Filtros,
    ruta: &str,
) -> Result<Value, Error> {
    let (total,datos,resumen)=db.lectura::<_,Error>(|db|{
        let total=db.exec_first::<u64,_>(format!("SELECT COUNT(*) {}",consulta.sql),Params::Positional(consulta.valores.clone()))?.unwrap_or(0);
        let datos=filas(db,s,consulta,f.limite,(f.pagina-1)*f.limite)?;
        let resumen=if s==Seccion::Libro && ruta.ends_with("reportes"){
            Some(totales(db,consulta)?.into_iter().map(|(moneda,ingresos,egresos)|json!({"moneda":moneda,"ingresos":total_decimal(&ingresos),"egresos":total_decimal(&egresos)})).collect::<Vec<_>>())
        }else{None};
        Ok((total,datos,resumen))
    })?;
    let mut filtros = f.url.clone();
    for clave in ["id_sucursal", "periodo"] {
        if let Some(valor) = q.get(clave) {
            if !filtros.is_empty() {
                filtros.push('&');
            }
            write!(filtros, "{clave}={}", codificar(valor)).unwrap();
        }
    }
    if !filtros.is_empty() {
        filtros.push('&');
    }
    let mut salida = api::paginado(
        f.pagina,
        f.limite,
        total,
        &format!("{}/api/v1{ruta}", c.origen),
        &filtros,
        datos,
    );
    if let Some(resumen) = resumen {
        salida["resumen"] = json!(resumen);
    }
    Ok(salida)
}

async fn indice(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(clave): Path<String>,
    Query(q): Query<Parametros>,
) -> Response {
    let Some((s, ruta, permiso, _, _)) = pantalla(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    api::ejecutar_con_alcance(e, h, permiso, Accion::Leer, LECTURA, move |db, c| {
        let a = contexto(db, &c, &q, &Value::Null)?;
        let f = Filtros::leer(q.clone(), s)?;
        let mut consulta = seleccion_periodo(
            s,
            &a,
            &f,
            None,
            q.contains_key("periodo").then_some(a.periodo),
        );
        if s == Seccion::Cuentas {
            if let Some(id) = q.get("id_cuenta") {
                consulta.sql.push_str(" AND c.id=?");
                consulta.valores.push(
                    id_documento(id)
                        .ok_or(Error::Campo("id_cuenta", "Selecciona una cuenta válida."))?
                        .into(),
                );
            }
        }
        Ok(Json(listado_json(db, &c, &q, s, &consulta, &f, ruta)?).into_response())
    })
    .await
}

async fn detalle(
    State(e): State<Estado>,
    h: HeaderMap,
    Path((clave, id)): Path<(String, String)>,
    Query(q): Query<Parametros>,
) -> Response {
    let (Some((s, _, permiso, _, _)), Some(id)) = (
        pantalla(&clave).filter(|p| p.0 != Seccion::Libro),
        id_documento(&id),
    ) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    api::ejecutar_con_alcance(e, h, permiso, Accion::Leer, LECTURA, move |db, c| {
        let a = contexto(db, &c, &q, &Value::Null)?;
        Ok(api::registro(ficha(db, &a, s, id)?, None))
    })
    .await
}

async fn crear(
    State(e): State<Estado>,
    Path(clave): Path<String>,
    Query(q): Query<Parametros>,
    r: Request,
) -> Response {
    let Some((s, ruta, permiso, _, _)) =
        pantalla(&clave).filter(|p| !matches!(p.0, Seccion::Libro | Seccion::Conciliacion))
    else {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    };
    let h = r.headers().clone();
    let datos = match api::documento(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    api::ejecutar_con_alcance(e, h, permiso, Accion::Escribir, ESCRITURA, move |db, c| {
        let a = contexto(db, &c, &q, &datos)?;
        let (id, nuevo) = match s {
            Seccion::Cuentas => (
                cuentas::guardar_cuenta(db, &a, c.usuario, None, &datos)?,
                true,
            ),
            Seccion::Cierres => (
                cuentas::abrir(db, &a, cuentas::id_cuenta(&datos)?, c.usuario)?,
                true,
            ),
            Seccion::Extractos => (cuentas::importar(db, &a, c.usuario, &datos)?, true),
            _ => operaciones::registrar_operacion(db, &a, c.usuario, &clave, &datos)?,
        };
        Ok(api::registro(
            ficha(db, &a, s, id)?,
            nuevo.then_some((c.origen, ruta, id)),
        ))
    })
    .await
}

async fn cambiar(
    e: Estado,
    q: Parametros,
    clave: String,
    id: String,
    accion: &'static str,
    r: Request,
) -> Response {
    let (Some((s, _, permiso, _, _)), Some(id)) = (pantalla(&clave), id_documento(&id)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let permitido = match accion {
        "editar" => s == Seccion::Cuentas,
        "cerrar" => s == Seccion::Cierres,
        "conciliar" | "desconciliar" => s == Seccion::Conciliacion,
        "revertir" => s.tipos().is_some(),
        _ => false,
    };
    if !permitido {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    };
    let h = r.headers().clone();
    let datos = match api::documento(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    api::ejecutar_con_alcance(
        e,
        h,
        permiso,
        Accion::Actualizar,
        ESCRITURA,
        move |db, c| {
            let a = contexto(db, &c, &q, &datos)?;
            let (s, id) = match accion {
                "editar" => (
                    s,
                    cuentas::guardar_cuenta(db, &a, c.usuario, Some(id), &datos)?,
                ),
                "cerrar" => (s, cuentas::cerrar(db, &a, id, c.usuario, &datos)?),
                "revertir" => (
                    Seccion::Movimientos,
                    operaciones::revertir_operacion(db, &a, c.usuario, &clave, id, &datos)?,
                ),
                _ => {
                    conciliaciones::guardar_conciliacion(db, &a, c.usuario, id, accion, &datos)?;
                    (s, id)
                }
            };
            Ok(api::registro(ficha(db, &a, s, id)?, None))
        },
    )
    .await
}

async fn editar(
    State(e): State<Estado>,
    Path((clave, id)): Path<(String, String)>,
    Query(q): Query<Parametros>,
    r: Request,
) -> Response {
    cambiar(e, q, clave, id, "editar", r).await
}
async fn cerrar(
    State(e): State<Estado>,
    Path(id): Path<String>,
    Query(q): Query<Parametros>,
    r: Request,
) -> Response {
    cambiar(e, q, "cierres".into(), id, "cerrar", r).await
}
async fn conciliar(
    State(e): State<Estado>,
    Path(id): Path<String>,
    Query(q): Query<Parametros>,
    r: Request,
) -> Response {
    cambiar(e, q, "conciliacion".into(), id, "conciliar", r).await
}
async fn desconciliar(
    State(e): State<Estado>,
    Path(id): Path<String>,
    Query(q): Query<Parametros>,
    r: Request,
) -> Response {
    cambiar(e, q, "conciliacion".into(), id, "desconciliar", r).await
}
async fn revertir(
    State(e): State<Estado>,
    Path((clave, id)): Path<(String, String)>,
    Query(q): Query<Parametros>,
    r: Request,
) -> Response {
    cambiar(e, q, clave, id, "revertir", r).await
}

async fn candidatos(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<Parametros>,
) -> Response {
    let Some(id) = id_documento(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    api::ejecutar_con_alcance(e,h,"caja-bancos.conciliacion.index",Accion::Actualizar,ESCRITURA,move|db,c|{
        let a=contexto(db,&c,&q,&Value::Null)?;
        let (cuenta,importe,referencia,fecha):(u64,i64,String,String)=db.exec_first(format!("SELECT x.id_cuenta,x.importe,x.referencia,CAST(x.fecha AS {}) FROM cb_lineas_extracto x JOIN cb_cuentas c ON c.id_empresa=x.id_empresa AND c.id=x.id_cuenta WHERE x.id_empresa=? AND c.id_sucursal=? AND x.id=?",db.sql("CHAR","TEXT")),(a.empresa,a.sucursal,id))?.ok_or(NO_ENCONTRADO)?;
        let mut q=q;
        q.remove("desde");q.remove("hasta");q.insert("per_page".into(),"20".into());q.insert("id_cuenta".into(),cuenta.to_string());
        let f=Filtros::leer(q.clone(),Seccion::Libro)?;
        let mut consulta=seleccion(Seccion::Libro,&a,&f,None);
        consulta.sql.push_str(" AND r.variacion=? AND NOT EXISTS(SELECT 1 FROM cb_lineas_extracto x WHERE x.id_empresa=r.id_empresa AND x.id_asiento=r.id)");
        consulta.valores.push(importe.into());
        // Las prioridades también forman parte de la selección; se ordenan antes de paginar.
        let (total,datos)=db.lectura::<_,Error>(|db|{
            let total=db.exec_first::<u64,_>(format!("SELECT COUNT(*) {}",consulta.sql),Params::Positional(consulta.valores.clone()))?.unwrap_or(0);
            consulta.orden="CASE WHEN UPPER(m.referencia)=? THEN 0 WHEN m.fecha=? THEN 1 ELSE 2 END,m.fecha DESC,r.id DESC";
            consulta.valores.extend([referencia.into(),fecha.into()]);
            Ok((total,filas(db,Seccion::Libro,&consulta,20,(f.pagina-1)*20)?))
        })?;
        let filtros=q.iter().filter(|(k,_)|k.as_str()!="page").map(|(k,v)|format!("{}={}&",codificar(k),codificar(v))).collect::<String>();
        Ok(Json(api::paginado(f.pagina,20,total,&format!("{}/api/v1/caja-bancos/conciliacion/{id}/candidatos",c.origen),&filtros,datos)).into_response())
    }).await
}

async fn exportar(State(e): State<Estado>, h: HeaderMap, Query(q): Query<Parametros>) -> Response {
    api::ejecutar_con_alcance(
        e,
        h,
        "caja-bancos.reportes.index",
        Accion::Leer,
        LECTURA,
        move |db, c| {
            let a = contexto(db, &c, &q, &Value::Null)?;
            exportar_csv(db, &a, &Filtros::leer(q, Seccion::Libro)?)
        },
    )
    .await
}
