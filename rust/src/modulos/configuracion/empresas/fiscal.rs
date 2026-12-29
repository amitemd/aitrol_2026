use std::{collections::HashMap, fmt::Write};

use axum::{
    Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::Value;

use super::{
    Acceso, Conexion, Consulta, Error, Estado, administracion, bandera, bloquear_empresa, e,
    requerido, vista,
};

pub(crate) const RUTA: &str = "/configuraciones/empresas/parametros";
const MENU: &str = "configuracion.empresas.parametros";
const POR_PAGINA: u64 = 20;
const RUTA_TEMPORAL: &str = "/configuraciones/empresas/parametros/iva-temporal";
const CONCEPTOS: &[(&str, &str)] = &[
    ("renta", "Impuesto a la renta"),
    ("utilidades", "Participación de trabajadores en utilidades"),
    ("iva", "IVA"),
    ("ice", "ICE"),
    ("irbp", "IRBP · Botellas plásticas"),
];

type Tarifa = (u64, String, String, String, String, String, String, bool);
type Vigencia = (u64, String, String, String, bool);

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(indice).post(crear))
        .route(RUTA_TEMPORAL, axum::routing::post(guardar_temporal))
        .route(
            "/configuraciones/empresas/parametros/crear",
            get(formulario_nuevo),
        )
        .route(
            "/configuraciones/empresas/parametros/{id}/editar",
            get(formulario_editar),
        )
        .route(
            "/configuraciones/empresas/parametros/{id}",
            axum::routing::put(actualizar).post(actualizar),
        )
}

fn proyeccion(db: &Conexion) -> &'static str {
    db.sql(
        "id, concepto, codigo, nombre, unidad, CAST(valor AS CHAR), CAST(vigente_desde AS CHAR), activo",
        "id, concepto, codigo, nombre, unidad, CAST(valor AS TEXT), CAST(vigente_desde AS TEXT), activo",
    )
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura("empresas"),
        false,
        move |db, sesion| {
            let total = db
                .exec_first::<u64, _>(
                    "SELECT COUNT(*) FROM erp_parametros_fiscales WHERE id_empresa=? AND concepto<>'iva_temporal'",
                    (sesion.empresa,),
                )?
                .unwrap_or(0);
            let ultima = total.div_ceil(POR_PAGINA).max(1);
            let pagina = filtros
                .get("page")
                .and_then(|p| p.parse().ok())
                .unwrap_or(1)
                .clamp(1, ultima);
            let filas: Vec<Tarifa> = db.exec(
                format!(
                    "SELECT {} FROM erp_parametros_fiscales WHERE id_empresa=? AND concepto<>'iva_temporal'
            ORDER BY concepto, codigo, vigente_desde DESC, id DESC LIMIT ? OFFSET ?",
                    proyeccion(db)
                ),
                (sesion.empresa, POR_PAGINA, (pagina - 1) * POR_PAGINA),
            )?;
            let (hoy, _) = crate::modulos::panel::infraestructura::fecha(db)?;
            let editar = sesion.cuenta.permiso("empresas", "actualizar");
            let falta_iva = editar && falta_iva_general(db, sesion.empresa, &hoy);
            let seleccion = filtros.get("iva").and_then(|id| id.parse().ok());
            let texto = db.sql("CHAR", "TEXT");
            let vigencias: Vec<Vigencia> = db.exec(
                format!("SELECT id,codigo,CAST(vigente_desde AS {texto}),CAST(vigente_hasta AS {texto}),activo
                 FROM erp_parametros_fiscales WHERE id_empresa=? AND concepto='iva_temporal'
                 ORDER BY vigente_desde DESC,id DESC"),
                (sesion.empresa,),
            )?;
            let temporal = vista_temporal(&vigencias, seleccion, &hoy, editar,
                filtros.get("estado").is_some_and(|e| e == "iva-guardado"));
            sesion.pagina(
                db,
                "Parámetros fiscales",
                MENU,
                &listado(
                    &filas,
                    total,
                    pagina,
                    ultima,
                    editar,
                    filtros
                        .get("estado")
                        .is_some_and(|estado| estado == "guardado"),
                    &temporal,
                    falta_iva,
                ),
            )
        },
    )
    .await
}

fn falta_iva_general(db: &mut Conexion, empresa: u64, fecha: &str) -> bool {
    use crate::modulos::comercial::venta::{iva_general, tarifas};
    tarifas(db, empresa, fecha).is_ok_and(|tarifas| !tarifas.keys().copied().any(iva_general))
}

async fn formulario_nuevo(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    formulario(estado, headers, None).await
}

async fn formulario_editar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    formulario(estado, headers, Some(id)).await
}

async fn formulario(estado: Estado, headers: HeaderMap, id: Option<u64>) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso("empresas", "actualizar"),
        false,
        move |db, sesion| {
            let registro: Option<Tarifa> = if let Some(id) = id {
                Some(
                    db.exec_first(
                        format!(
                            "SELECT {} FROM erp_parametros_fiscales WHERE id=? AND id_empresa=? AND concepto<>'iva_temporal'",
                            proyeccion(db)
                        ),
                        (id, sesion.empresa),
                    )?
                    .ok_or(Error::Estado(StatusCode::NOT_FOUND))?,
                )
            } else {
                None
            };
            let titulo = if registro.is_some() {
                "Editar tarifa"
            } else {
                "Nueva tarifa"
            };
            sesion.pagina(
                db,
                titulo,
                MENU,
                &vista_formulario(titulo, registro.as_ref()),
            )
        },
    )
    .await
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    guardar(estado, headers, None, request).await
}

async fn actualizar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    guardar(estado, headers, Some(id), request).await
}

async fn guardar(
    estado: Estado,
    headers: HeaderMap,
    id: Option<u64>,
    request: Request,
) -> Response {
    let post = request.method() == Method::POST;
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    if id.is_some() && post && datos["_method"].as_str() != Some("PUT") {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso("empresas", "actualizar"),
        true,
        move |db, sesion| {
            db.escritura(|db| persistir(db, sesion.empresa, id, &datos))?;
            Ok(sesion.resultado(
                "/configuraciones/empresas/parametros?estado=guardado",
                "Parámetro fiscal guardado.",
                false,
            ))
        },
    )
    .await
}

fn persistir(db: &mut Conexion, empresa: u64, id: Option<u64>, datos: &Value) -> Result<(), Error> {
    let concepto = requerido(datos, "concepto", 24)?;
    if !CONCEPTOS.iter().any(|(clave, _)| *clave == concepto) {
        return Err(Error::Campo("concepto", "Selecciona un concepto válido."));
    }
    let codigo = requerido(datos, "codigo", 30)?.to_ascii_uppercase();
    if !codigo
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(Error::Campo(
            "codigo",
            "Usa letras, números, guiones o guiones bajos.",
        ));
    }
    let nombre = requerido(datos, "nombre", 100)?;
    let unidad = requerido(datos, "unidad", 24)?;
    if !matches!(unidad, "porcentaje" | "usd-unidad") {
        return Err(Error::Campo(
            "unidad",
            "Selecciona una unidad de cálculo válida.",
        ));
    }
    if matches!(concepto, "renta" | "utilidades" | "iva") && unidad != "porcentaje" {
        return Err(Error::Campo(
            "unidad",
            "Este concepto se parametriza mediante un porcentaje.",
        ));
    }
    if concepto == "iva" && codigo.parse::<u64>() == Ok(8) {
        return Err(Error::Campo("codigo", "Programa el 8 % en IVA temporal."));
    }
    let valor = requerido(datos, "valor", 13)?;
    validar_valor(valor, unidad)?;
    let vigente = requerido(datos, "vigente_desde", 10)?;
    if !aitrol::fiscal::fecha_iso_valida(vigente) {
        return Err(Error::Campo(
            "vigente_desde",
            "Selecciona una fecha de vigencia válida.",
        ));
    }
    let activo = bandera(datos, id.is_some())?.unwrap_or(true);
    if concepto == "iva" && activo {
        validar_iva_habitual(&codigo, valor)?;
    }
    bloquear_empresa(db, empresa)?;
    if let Some(id) = id {
        db.exec_first::<u64, _>(
            "SELECT id FROM erp_parametros_fiscales WHERE id_empresa=? AND id=? AND concepto<>'iva_temporal' FOR UPDATE",
            (empresa, id),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    }
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM erp_parametros_fiscales WHERE id_empresa=? AND concepto=? AND codigo=?
         AND vigente_desde=? AND id<>? LIMIT 1",
            (empresa, concepto, &codigo, vigente, id.unwrap_or(0)),
        )?
        .is_some()
    {
        return Err(Error::Campo(
            "vigente_desde",
            "Ya existe una tarifa con ese código y fecha de vigencia.",
        ));
    }
    let fecha = super::super::persistencia::marca(db);
    if let Some(id) = id {
        db.exec_drop(&format!("UPDATE erp_parametros_fiscales SET concepto=?, codigo=?, nombre=?, unidad=?, valor=?,
            vigente_desde=?, activo=?, updated_at={fecha} WHERE id=? AND id_empresa=?"),
            (concepto, codigo, nombre, unidad, valor, vigente, activo, id, empresa))?;
    } else {
        db.exec_drop(&format!("INSERT INTO erp_parametros_fiscales (id_empresa, concepto, codigo, nombre, unidad,
            valor, vigente_desde, activo, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, {fecha}, {fecha})"),
            (empresa, concepto, codigo, nombre, unidad, valor, vigente, activo))?;
    }
    Ok(())
}

fn validar_iva_habitual(codigo: &str, valor: &str) -> Result<(), Error> {
    use crate::modulos::comercial::venta::{equivalencia_iva_general, tasa_iva_habitual};
    if equivalencia_iva_general(codigo, valor).is_some() {
        return Ok(());
    }
    let nominal = codigo.parse().ok().and_then(tasa_iva_habitual).ok_or(Error::Campo(
        "codigo", "Indica un código SRI de IVA. Para el 15 %, usa 4.",
    ))?;
    if valor.parse::<f64>() != Ok(nominal as f64) {
        return Err(Error::Campo("valor", "El porcentaje debe corresponder al código SRI de IVA indicado."));
    }
    Ok(())
}

async fn guardar_temporal(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso("empresas", "actualizar"),
        true,
        move |db, sesion| {
            db.escritura(|db| persistir_temporal(db, sesion.empresa, &datos))?;
            Ok(sesion.resultado(
                "/configuraciones/empresas/parametros?estado=iva-guardado#iva-temporal",
                "IVA temporal guardado.",
                false,
            ))
        },
    )
    .await
}

fn tarifas_temporales() -> impl Iterator<Item = (u64, u64)> {
    use crate::modulos::comercial::venta::{TARIFAS, iva_general};
    TARIFAS
        .into_iter()
        .filter(|&(codigo, _)| codigo == 8 || iva_general(codigo))
}

fn persistir_temporal(db: &mut Conexion, empresa: u64, datos: &Value) -> Result<(), Error> {
    let codigo = requerido(datos, "codigo", 2)?;
    let (codigo, tasa) = tarifas_temporales()
        .find(|(c, _)| codigo.parse() == Ok(*c))
        .ok_or(Error::Campo(
            "codigo",
            "Selecciona un porcentaje del catálogo del SRI.",
        ))?;
    let codigo = codigo.to_string();
    let desde = requerido(datos, "vigente_desde", 10)?;
    let hasta = requerido(datos, "vigente_hasta", 10)?;
    if !aitrol::fiscal::fecha_iso_valida(desde) {
        return Err(Error::Campo(
            "vigente_desde",
            "Selecciona la fecha de inicio.",
        ));
    }
    if !aitrol::fiscal::fecha_iso_valida(hasta) || hasta < desde {
        return Err(Error::Campo(
            "vigente_hasta",
            "Selecciona el mismo día o uno posterior a la fecha de inicio.",
        ));
    }
    let id = administracion::entero(&datos["id"]).filter(|id| *id > 0);
    if datos.get("id").is_some() && id.is_none() {
        return Err(Error::Campo("id", "Selecciona una vigencia válida."));
    }
    let activo = bandera(datos, id.is_some())?.unwrap_or(true);
    bloquear_empresa(db, empresa)?;
    if let Some(id) = id {
        db.exec_first::<u64, _>(
            "SELECT id FROM erp_parametros_fiscales WHERE id_empresa=? AND id=? AND concepto='iva_temporal' FOR UPDATE",
            (empresa, id),
        )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    }
    if db.exec_first::<u64, _>(
        "SELECT id FROM erp_parametros_fiscales WHERE id_empresa=? AND concepto='iva_temporal'
         AND id<>? AND ((? AND activo AND vigente_desde<=? AND vigente_hasta>=?) OR (codigo=? AND vigente_desde=?)) LIMIT 1",
        (empresa, id.unwrap_or(0), activo, hasta, desde, &codigo, desde),
    )?.is_some() {
        return Err(Error::Campo("vigente_desde", "Ya hay una vigencia que coincide con estas fechas. Edita la existente."));
    }
    let marca = super::super::persistencia::marca(db);
    if let Some(id) = id {
        db.exec_drop(&format!("UPDATE erp_parametros_fiscales SET codigo=?,valor=?,vigente_desde=?,vigente_hasta=?,activo=?,updated_at={marca}
             WHERE id_empresa=? AND id=? AND concepto='iva_temporal'"),
            (codigo, tasa, desde, hasta, activo, empresa, id))?;
    } else {
        db.exec_drop(&format!("INSERT INTO erp_parametros_fiscales (id_empresa,concepto,codigo,nombre,unidad,valor,vigente_desde,vigente_hasta,activo,created_at,updated_at)
             VALUES (?,'iva_temporal',?,'IVA temporal','porcentaje',?,?,?,?,{marca},{marca})"),
            (empresa, codigo, tasa, desde, hasta, activo))?;
    }
    Ok(())
}

fn vista_temporal(
    filas: &[Vigencia],
    seleccion: Option<u64>,
    hoy: &str,
    editar: bool,
    guardada: bool,
) -> String {
    let mut html = String::from(
        r#"<section id="iva-temporal" class="card clientes-directorio mb-3">
        <div class="card-body"><h2 class="h5"><i class="bi bi-calendar-week me-2" aria-hidden="true"></i>IVA temporal</h2>
        <p class="text-body-secondary">Programa una tarifa por fecha de emisión para las líneas del catálogo con IVA general. Después del último día, Aitrol usa la tarifa habitual de la ficha.</p>"#,
    );
    if guardada {
        html.push_str(
            r#"<p class="alert alert-success py-2" role="status">IVA temporal guardado.</p>"#,
        );
    }
    if editar {
        let registro = filas.iter().find(|r| Some(r.0) == seleccion);
        let opciones = tarifas_temporales()
            .map(|(c, tasa)| {
                let seleccionado = if registro.map_or(c == 8, |r| r.1.parse() == Ok(c)) {
                    " selected"
                } else {
                    ""
                };
                let etiqueta = if c == 8 { " · Turismo" } else { "" };
                format!(r#"<option value="{c}"{seleccionado}>{tasa} %{etiqueta}</option>"#)
            })
            .collect::<String>();
        write!(html, r#"<form method="post" action="{RUTA_TEMPORAL}" data-ajax-action data-ajax-urlencoded data-ajax-destino="{RUTA}?estado=iva-guardado#iva-temporal" class="row g-3 align-items-end">
            <div class="col-sm-4 col-xl-2"><label for="iva-temporal-tarifa" class="form-label">Tarifa</label>
            <select id="iva-temporal-tarifa" class="form-select" name="codigo" data-select2-nativo required>{opciones}</select></div>
            <div class="col-sm-4 col-xl-2"><label for="iva-temporal-desde" class="form-label">Desde</label>
            <input id="iva-temporal-desde" name="vigente_desde" class="form-control" type="date" value="{}" required></div>
            <div class="col-sm-4 col-xl-2"><label for="iva-temporal-hasta" class="form-label">Hasta (inclusive)</label>
            <input id="iva-temporal-hasta" name="vigente_hasta" class="form-control" type="date" value="{}" required></div>"#,
            e(registro.map_or(hoy, |r| &r.2)), e(registro.map_or(hoy, |r| &r.3))).unwrap();
        if let Some(r) = registro {
            write!(
                html,
                r#"<input type="hidden" name="id" value="{}"><div class="col-sm-auto">{}</div>"#,
                r.0,
                vista::interruptor(r.4, "Activo")
            )
            .unwrap();
        }
        write!(html, r#"<div class="col-sm-auto"><button type="submit" class="btn btn-primary">Guardar vigencia</button></div>
            <p class="form-text mb-0">El 8 % aplica en los días del decreto a los servicios marcados como elegibles en su ficha. <a href="/inventarios/productos">Ver catálogo</a></p>
            </form>"#).unwrap();
        if registro.is_some() {
            write!(html, r#"<a class="d-inline-block mt-2" href="{RUTA}#iva-temporal">Volver a programar una vigencia</a>"#).unwrap();
        }
    }
    html.push_str("</div>");
    if !filas.is_empty() {
        html.push_str(r#"<div class="table-responsive"><table class="table table-hover align-middle mb-0">
            <thead><tr><th>Tarifa</th><th>Desde</th><th>Hasta</th><th>Estado</th><th><span class="visually-hidden">Acciones</span></th></tr></thead><tbody>"#);
        for (id, codigo, desde, hasta, activo) in filas {
            let Some((_, tasa)) = tarifas_temporales().find(|(c, _)| codigo.parse() == Ok(*c))
            else {
                continue;
            };
            let etiqueta = if !activo {
                "Inactiva"
            } else if hoy < desde.as_str() {
                "Programada"
            } else if hoy > hasta.as_str() {
                "Finalizada"
            } else {
                "Vigente"
            };
            write!(
                html,
                "<tr><td>{tasa} %</td><td>{}</td><td>{}</td><td>{etiqueta}</td><td>",
                e(desde),
                e(hasta)
            )
            .unwrap();
            if editar {
                write!(html, r#"<a href="{RUTA}?iva={id}#iva-temporal" class="btn btn-sm btn-outline-secondary">Editar</a>"#).unwrap();
            }
            html.push_str("</td></tr>");
        }
        html.push_str("</tbody></table></div>");
    }
    html.push_str("</section>");
    html
}

fn validar_valor(valor: &str, unidad: &str) -> Result<(), Error> {
    let digitos =
        |parte: &str| (1..=6).contains(&parte.len()) && parte.bytes().all(|b| b.is_ascii_digit());
    let (entero, fraccion) = valor
        .split_once('.')
        .map_or((valor, None), |(a, b)| (a, Some(b)));
    if !digitos(entero) || fraccion.is_some_and(|parte| !digitos(parte)) {
        return Err(Error::Campo(
            "valor",
            "Ingresa una tarifa con hasta seis enteros y seis decimales.",
        ));
    }
    let entero = entero.parse::<u32>().unwrap_or(0);
    if unidad == "porcentaje"
        && (entero > 100
            || entero == 100 && fraccion.is_some_and(|parte| parte.bytes().any(|b| b != b'0')))
    {
        return Err(Error::Campo(
            "valor",
            "Un porcentaje debe estar entre 0 y 100.",
        ));
    }
    Ok(())
}

fn listado(
    filas: &[Tarifa],
    total: u64,
    pagina: u64,
    ultima: u64,
    editar: bool,
    guardada: bool,
    temporal: &str,
    falta_iva: bool,
) -> String {
    let accion = if editar {
        format!(
            r#"<a href="{RUTA}/crear" data-ajax-open="Nueva tarifa" aria-label="Nueva tarifa" class="btn btn-primary listado-cabecera-alta"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nueva tarifa</span></a>"#
        )
    } else {
        String::new()
    };
    let mut html = vista::encabezado(
        "Parámetros fiscales",
        "Configuración de empresa",
        "bi-percent",
        &accion,
    );
    if guardada {
        html.push_str(
            r#"<div class="alert alert-success" role="status">Parámetro fiscal guardado.</div>"#,
        );
    }
    html.push_str(temporal);
    let guia_iva = if falta_iva { " data-faustito-iva-pendiente" } else { "" };
    write!(html, r#"<section class="card clientes-directorio" data-ajax-list><div class="card-body"{guia_iva}><p class="mb-0">Registra una nueva vigencia para cada cambio de tarifa. Un mismo impuesto puede tener varios códigos con tarifas distintas.</p></div>
    <div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead><tr>
    <th scope="col">Concepto</th><th scope="col">Código y descripción</th><th scope="col">Tarifa</th><th scope="col">Vigente desde</th>
    <th scope="col">Estado</th><th scope="col">Acciones</th></tr></thead><tbody>"#).unwrap();
    if filas.is_empty() {
        html.push_str(r#"<tr><td class="text-center text-body-secondary py-5" colspan="6">Aún no hay tarifas parametrizadas.</td></tr>"#);
    }
    for (id, concepto, codigo, nombre, unidad, valor, fecha, activo) in filas {
        let etiqueta = CONCEPTOS
            .iter()
            .find_map(|(clave, etiqueta)| (*clave == concepto).then_some(*etiqueta))
            .unwrap_or(concepto);
        let unidad = if unidad == "porcentaje" {
            "%"
        } else {
            "USD por unidad"
        };
        let valor = if valor.contains('.') {
            valor.trim_end_matches('0').trim_end_matches('.')
        } else {
            valor
        };
        let equivalencia = if concepto == "iva" && unidad == "%" {
            crate::modulos::comercial::venta::equivalencia_iva_general(codigo, valor)
                .map_or_else(String::new, |(codigo, _)| format!(r#"<span class="d-block small text-body-secondary">Código SRI equivalente {codigo}</span>"#))
        } else {
            String::new()
        };
        let menu = if editar {
            vista::menu_editar(
                &format!("{RUTA}/{id}/editar"),
                &format!("tarifa-{id}"),
                "Editar tarifa",
            )
        } else {
            String::new()
        };
        write!(
            html,
            r#"<tr><th scope="row">{}</th><td>{} · {}{equivalencia}</td><td>{} {unidad}</td>
        <td><time datetime="{}">{}</time></td><td>{}</td><td>{menu}</td></tr>"#,
            e(etiqueta),
            e(codigo),
            e(nombre),
            e(valor),
            e(fecha),
            e(fecha),
            vista::estado(*activo, "Activo", "Inactivo")
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div>");
    let desde = (pagina - 1) * POR_PAGINA + 1;
    let rango = (!filas.is_empty()).then(|| (desde, desde + filas.len() as u64 - 1));
    write!(html, r#"<div class="card-footer"><div class="d-flex flex-wrap justify-content-between align-items-center gap-2" data-tabla-paginacion>{}"#,
        vista::resumen(total, rango)).unwrap();
    if !filas.is_empty() {
        if ultima > 1 {
            html.push_str(
                r#"<nav aria-label="Paginación"><ul class="pagination pagination-sm mb-0">"#,
            );
            if pagina > 1 {
                write!(html, r#"<li class="page-item"><a class="page-link" href="{RUTA}?page={}" aria-label="Anterior">‹</a></li>"#, pagina-1).unwrap();
            }
            write!(
                html,
                r#"<li class="page-item active"><span class="page-link">{pagina}</span></li>"#
            )
            .unwrap();
            if pagina < ultima {
                write!(html, r#"<li class="page-item"><a class="page-link" href="{RUTA}?page={}" aria-label="Siguiente">›</a></li>"#, pagina+1).unwrap();
            }
            html.push_str("</ul></nav>");
        }
    }
    html.push_str("</div></div></section></div></div>");
    html
}

fn vista_formulario(titulo: &str, registro: Option<&Tarifa>) -> String {
    let (ruta, metodo) = registro.map_or((RUTA.to_string(), ""), |r| {
        (
            format!("{RUTA}/{}", r.0),
            r#"<input type="hidden" name="_method" value="PUT">"#,
        )
    });
    let opciones: String = CONCEPTOS
        .iter()
        .map(|(clave, nombre)| {
            let marca = if registro.is_some_and(|r| r.1 == *clave) {
                " selected"
            } else {
                ""
            };
            format!(r#"<option value="{clave}"{marca}>{nombre}</option>"#)
        })
        .collect();
    let usd = if registro.is_some_and(|r| r.4 == "usd-unidad") {
        "selected"
    } else {
        ""
    };
    format!(
        r#"<div class="app-content py-3"><div class="container-fluid"><form class="card" method="post" action="{ruta}" data-ajax-form data-ajax-urlencoded>
    {metodo}<h1 class="card-header fs-5">{titulo}</h1><div class="card-body"><section class="ficha-bloque">{}
    <div class="row g-3"><div class="col-md-6"><label for="fiscal-concepto" class="form-label">Concepto</label>
    <select id="fiscal-concepto" class="form-select" name="concepto" required>{opciones}</select></div>
    <div class="col-md-6"><label for="fiscal-codigo" class="form-label">Código de tarifa</label><input id="fiscal-codigo" class="form-control" name="codigo" maxlength="30" value="{}" aria-describedby="fiscal-codigo-ayuda" required><small id="fiscal-codigo-ayuda" class="text-body-secondary">Para el IVA del 15 %, el código SRI es 4.</small></div>
    <div class="col-12"><label for="fiscal-nombre" class="form-label">Descripción</label><input id="fiscal-nombre" class="form-control" name="nombre" maxlength="100" value="{}" required></div>
    <div class="col-md-4"><label for="fiscal-unidad" class="form-label">Unidad de cálculo</label><select id="fiscal-unidad" class="form-select" name="unidad" required>
    <option value="porcentaje">Porcentaje</option><option value="usd-unidad" {usd}>USD por unidad</option></select></div>
    <div class="col-md-4"><label for="fiscal-valor" class="form-label">Tarifa</label><input id="fiscal-valor" name="valor" class="form-control" type="number" min="0" step="0.000001" value="{}" required></div>
    <div class="col-md-4"><label for="fiscal-vigencia" class="form-label">Vigente desde</label><input id="fiscal-vigencia" name="vigente_desde" class="form-control" type="date" value="{}" required></div></div>
    </section></div><div class="card-footer ficha-acciones d-flex flex-wrap align-items-center gap-2">{}<div class="ms-auto d-flex gap-2">
    <a href="{RUTA}" class="btn btn-outline-secondary" data-ajax-close>Cancelar</a><button class="btn btn-primary" type="submit">Guardar tarifa</button>
    </div></div></form></div></div>"#,
        vista::bloque("Tarifa y vigencia", "bi-percent"),
        e(registro.map_or("", |r| &r.2)),
        e(registro.map_or("", |r| &r.3)),
        e(registro.map_or("", |r| &r.5)),
        e(registro.map_or("", |r| &r.6)),
        vista::interruptor(registro.is_none_or(|r| r.7), "Activo")
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn explica_los_codigos_fiscales_que_no_corresponden_al_porcentaje() {
        assert!(validar_iva_habitual("4", "15.000000").is_ok());
        assert!(validar_iva_habitual("IVA-001", "15").is_ok());
        assert!(matches!(validar_iva_habitual("4", "13"), Err(Error::Campo("valor", _))));
        assert!(matches!(validar_iva_habitual("IVA-001", "8"), Err(Error::Campo("codigo", _))));
        assert!(matches!(validar_iva_habitual("IVA-001", "0"), Err(Error::Campo("codigo", _))));
    }

    #[test]
    fn conserva_los_seis_decimales_y_aplica_el_tope_de_porcentaje() {
        assert!(validar_valor("100.000000", "porcentaje").is_ok());
        assert!(validar_valor("100.000001", "porcentaje").is_err());
        assert!(validar_valor("999999.999999", "usd-unidad").is_ok());
        assert!(validar_valor("0.1234567", "usd-unidad").is_err());
    }

    #[test]
    #[ignore = "requiere PostgreSQL local descartable aitrol_pruebas"]
    fn guarda_vigencias_sin_solapamientos_ni_edicion_entre_empresas() {
        use crate::nativo::{configurar_base, leer_perfil};
        use serde_json::json;
        use std::{env, path::PathBuf};

        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
        let config = leer_perfil(&perfil).unwrap();
        assert_eq!(config["DB_HOST"], "127.0.0.1");
        assert_eq!(config["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(configurar_base(&config).unwrap()).unwrap();
        for tabla in ["erp_empresas", "erp_parametros_fiscales"] {
            db.exec_drop(
                &format!("CREATE TEMP TABLE {tabla} (LIKE public.{tabla} INCLUDING ALL)"),
                (),
            )
            .unwrap();
        }
        db.exec_drop("CREATE TEMP SEQUENCE prueba_iva_id", ())
            .unwrap();
        db.exec_drop("ALTER TABLE pg_temp.erp_parametros_fiscales ALTER COLUMN id SET DEFAULT nextval('pg_temp.prueba_iva_id')", ()).unwrap();
        db.exec_drop("INSERT INTO pg_temp.erp_empresas (id,ruc,razon_social) VALUES (1,'1000000000001','Primera'),(2,'2000000000001','Segunda')", ()).unwrap();
        let guardar = |db: &mut Conexion, empresa, datos: &Value| {
            db.escritura(|db| persistir_temporal(db, empresa, datos))
        };
        let entrada =
            json!({"codigo":"8","vigente_desde":"2026-12-24","vigente_hasta":"2026-12-25"});
        guardar(&mut db, 1, &entrada).unwrap();
        guardar(&mut db, 2, &entrada).unwrap();
        let solapada =
            json!({"codigo":"10","vigente_desde":"2026-12-25","vigente_hasta":"2026-12-25"});
        assert!(matches!(
            guardar(&mut db, 1, &solapada),
            Err(Error::Campo("vigente_desde", _))
        ));
        let invertida =
            json!({"codigo":"8","vigente_desde":"2026-12-28","vigente_hasta":"2026-12-27"});
        assert!(matches!(
            guardar(&mut db, 1, &invertida),
            Err(Error::Campo("vigente_hasta", _))
        ));
        let editar = json!({"id":1,"activo":"0","codigo":"8","vigente_desde":"2026-12-24","vigente_hasta":"2026-12-25"});
        assert!(matches!(
            guardar(&mut db, 2, &editar),
            Err(Error::Estado(StatusCode::NOT_FOUND))
        ));
        guardar(&mut db, 1, &editar).unwrap();
        guardar(&mut db, 1, &solapada).unwrap();
        assert_eq!(db.exec_first::<u64, _>("SELECT COUNT(*) FROM pg_temp.erp_parametros_fiscales WHERE id_empresa=1 AND activo", ()).unwrap(), Some(1));

        let fecha = "2026-12-25";
        assert!(falta_iva_general(&mut db, 1, fecha));
        db.escritura(|db| persistir(db, 1, None, &json!({"concepto":"iva","codigo":"IVA-001","nombre":"IVA habitual",
            "unidad":"porcentaje","valor":"15","vigente_desde":fecha}))).unwrap();
        let falta = falta_iva_general(&mut db, 1, fecha);
        assert!(!falta);
        assert!(falta_iva_general(&mut db, 1, "2026-12-24"));
        assert!(falta_iva_general(&mut db, 2, fecha));
        let render = |falta| listado(&[], 0, 1, 1, true, false, "", falta);
        assert!(render(true).contains("data-faustito-iva-pendiente"));
        let configurada = render(falta);
        assert!(configurada.contains(r#"data-ajax-open="Nueva tarifa""#));
        assert!(!configurada.contains("data-faustito-iva-pendiente"));
    }
}
