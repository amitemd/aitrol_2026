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
const CONCEPTOS: &[(&str, &str)] = &[
    ("renta", "Impuesto a la renta"),
    ("utilidades", "Participación de trabajadores en utilidades"),
    ("iva", "IVA"),
    ("ice", "ICE"),
    ("irbp", "IRBP · Botellas plásticas"),
];

type Tarifa = (u64, String, String, String, String, String, String, bool);

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(indice).post(crear))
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
                    "SELECT COUNT(*) FROM erp_parametros_fiscales WHERE id_empresa=?",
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
                    "SELECT {} FROM erp_parametros_fiscales WHERE id_empresa=?
            ORDER BY concepto, codigo, vigente_desde DESC, id DESC LIMIT ? OFFSET ?",
                    proyeccion(db)
                ),
                (sesion.empresa, POR_PAGINA, (pagina - 1) * POR_PAGINA),
            )?;
            sesion.pagina(
                db,
                "Parámetros fiscales",
                MENU,
                &listado(
                    &filas,
                    total,
                    pagina,
                    ultima,
                    sesion.cuenta.permiso("empresas", "actualizar"),
                    filtros
                        .get("estado")
                        .is_some_and(|estado| estado == "guardado"),
                ),
            )
        },
    )
    .await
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
                            "SELECT {} FROM erp_parametros_fiscales WHERE id=? AND id_empresa=?",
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
    bloquear_empresa(db, empresa)?;
    if let Some(id) = id {
        db.exec_first::<u64, _>(
            "SELECT id FROM erp_parametros_fiscales WHERE id_empresa=? AND id=? FOR UPDATE",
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
    html.push_str(r#"<section class="card clientes-directorio" data-ajax-list><div class="card-body"><p class="mb-0">Registra una nueva vigencia para cada cambio de tarifa. Un mismo impuesto puede tener varios códigos con tarifas distintas.</p></div>
    <div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead><tr>
    <th scope="col">Concepto</th><th scope="col">Código y descripción</th><th scope="col">Tarifa</th><th scope="col">Vigente desde</th>
    <th scope="col">Estado</th><th scope="col">Acciones</th></tr></thead><tbody>"#);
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
            r#"<tr><th scope="row">{}</th><td>{} · {}</td><td>{} {unidad}</td>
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
    <div class="col-md-6"><label for="fiscal-codigo" class="form-label">Código de tarifa</label><input id="fiscal-codigo" class="form-control" name="codigo" maxlength="30" value="{}" required></div>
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
    use super::validar_valor;

    #[test]
    fn conserva_los_seis_decimales_y_aplica_el_tope_de_porcentaje() {
        assert!(validar_valor("100.000000", "porcentaje").is_ok());
        assert!(validar_valor("100.000001", "porcentaje").is_err());
        assert!(validar_valor("999999.999999", "usd-unidad").is_ok());
        assert!(validar_valor("0.1234567", "usd-unidad").is_err());
    }
}
