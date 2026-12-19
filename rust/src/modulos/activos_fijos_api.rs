//! Contrato de activos fijos para clientes con token Sanctum.
use super::*;
use crate::modulos::contabilidad::api::{self, Accion};

const LECTURA: &str = "activos-fijos:leer";
const ESCRITURA: &str = "activos-fijos:escribir";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/api/v1/activos-fijos/{seccion}", get(indice).post(crear))
        .route(
            "/api/v1/activos-fijos/{seccion}/{registro}",
            get(detalle).put(editar),
        )
        .route("/api/v1/activos-fijos/reportes/exportar", get(exportar))
}

fn contexto(
    db: &mut Conexion,
    c: &api::Contexto<'_>,
    s: Seccion,
    sucursal: &Value,
    periodo: Option<&String>,
) -> Result<ContextoActivo, Error> {
    let sucursal = if s.catalogo() {
        None
    } else {
        Some(c.sucursal(db, sucursal)?)
    };
    let periodo = periodo
        .map(|valor| {
            let (_, actual) = super::super::panel::infraestructura::fecha(db)?;
            valor
                .parse::<u16>()
                .ok()
                .filter(|n| (1900..=actual + 1).contains(n))
                .ok_or(Error::Campo("periodo", "Selecciona un período válido."))
        })
        .transpose()?;
    Ok(ContextoActivo {
        empresa: c.empresa,
        usuario: c.usuario,
        sucursal,
        periodo,
    })
}

fn columnas(db: &Conexion, s: Seccion) -> String {
    let campos: &[&str] = match s.0 {
        "movimientos" => &[
            "id_activo",
            "tipo",
            "fecha",
            "motivo",
            "id_ubicacion_anterior",
            "id_ubicacion_destino",
            "id_responsable_anterior",
            "id_responsable_destino",
        ],
        "depreciaciones" => &[
            "id_activo",
            "periodo",
            "importe",
            "acumulado",
            "valor_libros",
        ],
        "ordenes" => &[
            "id_activo",
            "tipo",
            "estado",
            "detalle",
            "fecha_programada",
            "finalizada_at",
            "resultado",
            "costo_mantenimiento",
        ],
        _ if s.catalogo() => &[
            "clase",
            "codigo",
            "nombre",
            "descripcion",
            "id_padre",
            "vida_util_meses",
            "activo",
        ],
        _ => &[
            "id_sucursal",
            "codigo",
            "nombre",
            "descripcion",
            "marca",
            "modelo",
            "serie",
            "id_subtipo",
            "id_ubicacion",
            "id_compra",
            "id_responsable",
            "fecha_adquisicion",
            "inicio_depreciacion",
            "vida_util_meses",
            "costo",
            "valor_residual",
            "depreciado",
            "fecha_baja",
        ],
    };
    let texto = db.sql("CHAR", "TEXT");
    let mut partidas = Vec::new();
    for campo in [
        "id",
        "id_empresa",
        "id_usuario_creacion",
        "id_usuario_modificacion",
        "created_at",
        "updated_at",
    ]
    .into_iter()
    .chain(campos.iter().copied())
    {
        let valor = if campo.starts_with("fecha")
            || matches!(
                campo,
                "inicio_depreciacion" | "periodo" | "finalizada_at" | "created_at" | "updated_at"
            ) {
            format!("CAST(r.{campo} AS {texto})")
        } else {
            format!("r.{campo}")
        };
        partidas.push(format!("'{campo}',{valor}"));
    }
    if s.catalogo() {
        partidas.push("'padre',p.nombre".into());
    } else if s.historial() {
        partidas.push("'codigo_activo',b.codigo,'activo',b.nombre".into());
        if s.0 == "movimientos" {
            partidas.push("'ubicacion_anterior',previo.nombre,'ubicacion_destino',destino.nombre,'responsable_anterior',ua.name,'responsable_destino',ud.name".into());
        }
    } else {
        partidas.push(format!("'subtipo',sub.nombre,'tipo',tipo.nombre,'grupo',grupo.nombre,'ubicacion',ubi.nombre,'responsable',u.name,'factura',doc.numero,'proveedor',doc.tercero,'compra_anulada_at',CAST(doc.anulado_at AS {texto}),'valor_libros',r.costo-r.depreciado,'estado',CASE WHEN r.fecha_baja IS NULL THEN 'activo' ELSE 'baja' END"));
    }
    if let Some(origen) = s.asiento() {
        for (alias, campo) in [("id_asiento", "id"), ("numero_asiento", "numero")] {
            partidas.push(format!("'{alias}',(SELECT a.{campo} FROM co_asientos a WHERE a.id_empresa=r.id_empresa AND a.origen='{origen}' AND a.id_origen=r.id LIMIT 1)"));
        }
    } else if s.0 == "reportes" {
        partidas.push("'id_asiento',(SELECT a.id FROM co_asientos a WHERE a.id_empresa=r.id_empresa AND a.origen='activos.alta' AND a.id_origen=r.id LIMIT 1),'numero_asiento',(SELECT a.numero FROM co_asientos a WHERE a.id_empresa=r.id_empresa AND a.origen='activos.alta' AND a.id_origen=r.id LIMIT 1)".into());
    }
    format!(
        "{}{}{}",
        db.sql("JSON_OBJECT(", "CAST(json_build_object("),
        partidas.join(","),
        db.sql(")", ") AS TEXT)")
    )
}

fn presentar(mut fila: Value, s: Seccion) -> Value {
    if s.catalogo() {
        fila["activo"] = json!(bandera(&fila["activo"]).unwrap_or(false));
    }
    for campo in [
        "costo",
        "valor_residual",
        "depreciado",
        "valor_libros",
        "importe",
        "acumulado",
        "costo_mantenimiento",
    ] {
        if let Some(n) = entero(&fila[campo]) {
            fila[campo] = json!(importe(n));
        }
    }
    fila
}

fn filas_api(
    db: &mut Conexion,
    c: &ConsultaActivos,
    s: Seccion,
    limite: u64,
    offset: u64,
) -> Result<Vec<Value>, Error> {
    let proyeccion = columnas(db, s);
    let mut argumentos = c.argumentos.clone();
    argumentos.extend([limite.into(), offset.into()]);
    db.exec::<String, _>(
        format!(
            "SELECT {proyeccion} {} ORDER BY {} LIMIT ? OFFSET ?",
            c.sql, c.orden
        ),
        Params::Positional(argumentos),
    )?
    .into_iter()
    .map(|fila| {
        serde_json::from_str(&fila)
            .map(|v| presentar(v, s))
            .map_err(|_| Error::Base)
    })
    .collect()
}

fn ficha(db: &mut Conexion, c: &ContextoActivo, s: Seccion, id: u64) -> Result<Value, Error> {
    let q = HashMap::new();
    let filtros = Filtros::leer(&q, s)?;
    let consulta = consulta(db, c, s, &filtros, Some(id))?;
    filas_api(db, &consulta, s, 1, 0)?
        .pop()
        .ok_or(NO_ENCONTRADO)
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(clave): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let Some(s) = seccion(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    api::ejecutar_con_alcance(estado,headers,s.4,Accion::Leer,LECTURA,move |db,c|{
        let seleccion=json!(q.get("id_sucursal"));
        let ambito=contexto(db,&c,s,&seleccion,q.get("periodo"))?;
        let f=Filtros::leer(&q,s)?;
        let consulta=consulta(db,&ambito,s,&f,None)?;
        let (total,filas,resumen)=db.lectura::<_,Error>(|db|{
            let total=db.exec_first::<u64,_>(format!("SELECT COUNT(*) {}",consulta.sql),Params::Positional(consulta.argumentos.clone()))?.unwrap_or(0);
            let filas=filas_api(db,&consulta,s,f.limite,(f.pagina-1)*f.limite)?;
            let resumen=if s.0=="reportes" {
                let texto=db.sql("CHAR","TEXT");
                let (costo,depreciado):(String,String)=db.exec_first(format!("SELECT CAST(COALESCE(SUM(r.costo),0) AS {texto}),CAST(COALESCE(SUM(r.depreciado),0) AS {texto}) {}",consulta.sql),Params::Positional(consulta.argumentos.clone()))?.ok_or(Error::Base)?;
                let costo=costo.parse::<u64>().map_err(|_|Error::Base)?;
                let depreciado=depreciado.parse::<u64>().map_err(|_|Error::Base)?;
                Some(json!({"cantidad":total,"costo":importe(costo),"depreciado":importe(depreciado),"valor_libros":importe(costo.checked_sub(depreciado).ok_or(Error::Base)?)}))
            }else{None};
            Ok((total,filas,resumen))
        })?;
        let mut filtros=f.consulta();
        for clave in ["id_sucursal","periodo"] {
            if let Some(valor)=q.get(clave) {if !filtros.is_empty(){filtros.push('&');}write!(filtros,"{clave}={}",super::super::comercial::codificar_consulta(valor)).unwrap();}
        }
        if !filtros.is_empty(){filtros.push('&');}
        let ruta=format!("{}/api/v1{BASE}/{}",c.origen,s.0);
        let mut salida=api::paginado(f.pagina,f.limite,total,&ruta,&filtros,filas);
        if let Some(resumen)=resumen{salida["resumen"]=resumen;}
        Ok(Json(salida).into_response())
    }).await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((clave, id)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let (Some(s), Some(id)) = (
        seccion(&clave).filter(|s| s.0 != "reportes"),
        buscar_id(&id),
    ) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    api::ejecutar_con_alcance(estado, headers, s.4, Accion::Leer, LECTURA, move |db, c| {
        let ambito = contexto(db, &c, s, &json!(q.get("id_sucursal")), None)?;
        Ok(api::registro(ficha(db, &ambito, s, id)?, None))
    })
    .await
}

async fn crear(
    State(estado): State<Estado>,
    Path(clave): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    r: Request,
) -> Response {
    let Some(s) = seccion(&clave).filter(|s| !s.3.is_empty()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    guardar(estado, s, None, q, r).await
}

async fn editar(
    State(estado): State<Estado>,
    Path((clave, id)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
    r: Request,
) -> Response {
    let (Some(s), Some(id)) = (seccion(&clave).filter(|s| s.editable()), buscar_id(&id)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    guardar(estado, s, Some(id), q, r).await
}

async fn guardar(
    estado: Estado,
    s: Seccion,
    id: Option<u64>,
    q: HashMap<String, String>,
    r: Request,
) -> Response {
    let headers = r.headers().clone();
    let datos = match api::documento(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let accion = if id.is_some() {
        Accion::Actualizar
    } else {
        Accion::Escribir
    };
    api::ejecutar_con_alcance(estado, headers, s.4, accion, ESCRITURA, move |db, c| {
        let seleccion = if datos["id_sucursal"].is_null() {
            json!(q.get("id_sucursal"))
        } else {
            datos["id_sucursal"].clone()
        };
        let ambito = contexto(db, &c, s, &seleccion, None)?;
        let registro = persistir(db, &ambito, s, id, &datos)?;
        let ruta = format!("{BASE}/{}", s.0);
        Ok(api::registro(
            ficha(db, &ambito, s, registro)?,
            id.is_none().then_some((c.origen, &ruta, registro)),
        ))
    })
    .await
}

async fn exportar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let s = seccion("reportes").unwrap();
    api::ejecutar_con_alcance(estado, headers, s.4, Accion::Leer, LECTURA, move |db, c| {
        let ambito = contexto(db, &c, s, &json!(q.get("id_sucursal")), None)?;
        exportar_csv(db, &ambito, &Filtros::leer(&q, s)?)
    })
    .await
}
