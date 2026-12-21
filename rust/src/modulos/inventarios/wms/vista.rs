use crate::{modulos::comercial::codificar_consulta, vista_acceso::escapar as e};
use serde_json::Value;
use std::fmt::Write;

use super::{
    RUTA,
    consultas::{Existencia, Historial, Pendiente},
};

pub(super) fn cantidad(n: u64) -> String {
    super::super::vista::cantidad(n, 1000, 3)
}
fn opcion(id: u64, t: &str) -> String {
    format!("<option value=\"{id}\">{}</option>", e(t))
}
fn enlace(ruta: &str, icono: &str, titulo: &str) -> String {
    format!(
        r#"<a class="btn btn-outline-primary btn-sm" href="{ruta}" title="{titulo}" aria-label="{titulo}"><i class="bi bi-{icono}"></i></a>"#
    )
}
fn insignia(estado: &str) -> String {
    let color = match estado {
        "Disponible" | "Conciliado" | "Activa" => "success",
        "Bloqueado" | "Caducado" | "Diferencia" => "danger",
        _ => "warning",
    };
    format!(
        r#"<span class="badge text-bg-{color}">{}</span>"#,
        e(estado)
    )
}
fn link_operacion(id: Option<u64>) -> String {
    id.map_or_else(
        || "Apertura física".into(),
        |id| format!(r#"<a href="/inventarios/movimientos/{id}">Kárdex #{id}</a>"#),
    )
}
pub(super) fn listado(
    tab: &str,
    q: &str,
    pagina: u64,
    filas: &[Value],
    siguiente: bool,
    escribir: bool,
    actualizar: bool,
) -> String {
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex flex-wrap align-items-center justify-content-between gap-3"><div class="d-flex gap-3 align-items-center"><span class="clientes-icono"><i class="bi bi-boxes"></i></span><div><h1 class="mb-0 fs-3 fw-semibold">Gestión de almacenes</h1><p class="mb-0 text-body-secondary">Inventarios · Sucursal activa</p></div></div><div class="d-flex gap-2 flex-wrap">"#
    );
    if escribir {
        write!(html,r#"<a class="btn btn-outline-primary" href="{RUTA}/ubicaciones/crear"><i class="bi bi-geo-alt"></i> Nueva ubicación</a><a class="btn btn-primary" href="{RUTA}/productos/activar"><i class="bi bi-upc-scan"></i> Activar trazabilidad</a>"#).unwrap();
    }
    html.push_str(r#"</div></div></div><div class="app-content"><div class="container-fluid"><div class="card clientes-directorio mb-3"><div class="p-3 border-bottom d-flex gap-2 flex-wrap align-items-center">"#);
    for (id, titulo, icono) in [
        ("conciliacion", "Conciliación", "clipboard-data"),
        ("pendientes", "Recepción y ubicación", "box-arrow-in-down"),
        ("existencias", "Lotes y series", "upc-scan"),
        ("ubicaciones", "Ubicaciones", "geo-alt"),
    ] {
        let tono = if id == tab {
            "primary"
        } else {
            "outline-primary"
        };
        write!(html,r#"<a class="btn btn-{tono}" href="{RUTA}?vista={id}"><i class="bi bi-{icono} me-1"></i>{titulo}</a>"#).unwrap();
    }
    html.push_str(r#"<a class="btn btn-outline-primary" href="/inventarios/wms/pedidos"><i class="bi bi-truck me-1"></i>Pedidos y despachos</a>"#);
    html.push_str(r#"<a class="btn btn-outline-primary" href="/inventarios/wms/conteos"><i class="bi bi-clipboard-check me-1"></i>Conteos cíclicos</a>"#);
    let placeholder = if tab == "ubicaciones" {
        "Bodega, código o ubicación"
    } else {
        "Producto, código, lote o bodega"
    };
    write!(html,r#"</div><form method="get" action="{RUTA}" class="m-0 p-3 border-bottom"><input type="hidden" name="vista" value="{tab}"><div class="input-group" style="max-width:600px"><span class="input-group-text"><i class="bi bi-search"></i></span><input type="search" class="form-control" name="q" value="{}" placeholder="{placeholder}" aria-label="Buscar en almacenes" maxlength="120"><button class="btn btn-outline-primary">Buscar</button></div></form><div class="px-3 py-2 small text-body-secondary border-bottom">{} registros visibles</div><div class="table-responsive clientes-tabla-scroll"><table class="table table-hover align-middle mb-0"><thead class="table-light"><tr>"#,e(q),filas.len()).unwrap();
    let titulos = match tab {
        "pendientes" => vec![
            "Producto",
            "Bodega",
            "Origen",
            "Lote / serie",
            "Pendiente",
            "Estado",
            "Acciones",
        ],
        "existencias" => vec![
            "Producto",
            "Bodega",
            "Ubicación",
            "Lote / serie",
            "Caducidad",
            "Cantidad",
            "Estado",
            "Acciones",
        ],
        "ubicaciones" => vec!["Bodega", "Código", "Ubicación", "Tipo", "Estado"],
        _ => vec![
            "Producto",
            "Bodega",
            "Kárdex",
            "Ubicado",
            "Por ubicar",
            "Reservado",
            "Disponible",
            "Valor inventario (USD)",
            "Diferencia",
            "Estado",
        ],
    };
    for t in &titulos {
        write!(html, "<th>{t}</th>").unwrap();
    }
    html.push_str("</tr></thead><tbody>");
    if filas.is_empty() {
        write!(html,r#"<tr><td colspan="{}"><div class="text-center py-5"><span class="clientes-icono mx-auto mb-3"><i class="bi bi-boxes"></i></span><strong class="d-block">Todavía no hay registros</strong><span class="text-body-secondary">Configura las ubicaciones y activa la trazabilidad de los productos.</span></div></td></tr>"#,titulos.len()).unwrap();
    }
    for f in filas {
        let t = |k: &str| e(f[k].as_str().unwrap_or("—"));
        let n = |k: &str| f[k].as_u64().unwrap_or(0);
        let id = n("id");
        match tab {
            "pendientes" => {
                let transito = f["en_transito"].as_bool().unwrap_or(false);
                let accion = if actualizar && !transito {
                    enlace(
                        &format!("{RUTA}/pendientes/{id}"),
                        "box-arrow-in-down",
                        "Identificar y ubicar",
                    )
                } else {
                    String::new()
                };
                write!(html,"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"text-end\">{}</td><td>{}</td><td class=\"text-end\">{accion}</td></tr>",t("producto"),t("bodega"),link_operacion(f["id_operacion"].as_u64()),t("codigo"),cantidad(n("saldo")),insignia(if transito{"En tránsito"}else{"Por ubicar"})).unwrap();
            }
            "existencias" => {
                let mut acciones = enlace(
                    &format!("{RUTA}/trazas/{}", n("id_traza")),
                    "clock-history",
                    "Ver trazabilidad",
                );
                if actualizar {
                    acciones.push_str(&enlace(
                        &format!("{RUTA}/existencias/{id}"),
                        "arrow-left-right",
                        "Reubicar",
                    ));
                }
                write!(html,"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"text-end\">{}</td><td>{}</td><td class=\"text-end text-nowrap\">{acciones}</td></tr>",t("producto"),t("bodega"),t("ubicacion"),t("codigo"),t("caducidad"),cantidad(n("cantidad")),insignia(f["estado"].as_str().unwrap_or(""))).unwrap();
            }
            "ubicaciones" => write!(
                html,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                t("bodega"),
                t("codigo"),
                t("nombre"),
                t("tipo"),
                insignia(if f["activa"].as_bool().unwrap_or(false) {
                    "Activa"
                } else {
                    "Inactiva"
                })
            )
            .unwrap(),
            _ => {
                let kardex = n("kardex");
                let ubicada = n("ubicada");
                let pendiente = n("pendiente");
                let diferencia = kardex as i64 - ubicada as i64 - pendiente as i64;
                let diferencia_texto = if diferencia < 0 {
                    format!("−{}", cantidad(diferencia.unsigned_abs()))
                } else {
                    cantidad(diferencia as u64)
                };
                write!(html,"<tr><td>{}</td><td>{}</td><td class=\"text-end\">{}</td><td class=\"text-end\">{}</td><td class=\"text-end\">{}</td><td class=\"text-end\">{}</td><td class=\"text-end\">{}</td><td class=\"text-end\">{}.{:02}</td><td class=\"text-end\">{}</td><td>{}</td></tr>",t("producto"),t("bodega"),cantidad(kardex),cantidad(ubicada),cantidad(pendiente),cantidad(n("reservada")),cantidad(n("disponible")),n("valor")/100,n("valor")%100,diferencia_texto,insignia(if diferencia==0{"Conciliado"}else{"Diferencia"})).unwrap();
            }
        }
    }
    write!(html,r#"</tbody></table></div><div class="card-footer d-flex justify-content-between align-items-center"><small>Página {pagina}</small><div class="d-flex gap-2">"#).unwrap();
    let q = codificar_consulta(q);
    if pagina > 1 {
        write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="{RUTA}?vista={tab}&q={q}&page={}"><i class="bi bi-chevron-left"></i> Anterior</a>"#,pagina-1).unwrap();
    }
    if siguiente {
        write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="{RUTA}?vista={tab}&q={q}&page={}">Siguiente <i class="bi bi-chevron-right"></i></a>"#,pagina+1).unwrap();
    }
    html.push_str("</div></div></div></div></div>");
    html
}
fn inicio(titulo: &str, subtitulo: &str, ruta: &str) -> String {
    format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}"><i class="bi bi-arrow-left"></i> Gestión de almacenes</a><h1>{titulo}</h1><p>{subtitulo}</p></div></header><form method="post" action="{ruta}" class="factura-distribucion" data-ajax-action data-ajax-urlencoded data-ajax-destino="{RUTA}"><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-box-seam"></i> Información de almacén</h2><div class="row g-3">"#
    )
}
fn fin(titulo: &str, texto: &str, accion: &str) -> String {
    format!(
        r#"</div></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-info-circle"></i> {titulo}</h2><p class="text-body-secondary">{texto}</p><button class="btn btn-primary w-100"><i class="bi bi-check2-circle"></i> {accion}</button></section></aside></form></div></main>"#
    )
}
pub(super) fn activar() -> String {
    let mut html = inicio(
        "Activar trazabilidad",
        "Control por ubicación, lote o unidad serializada",
        &format!("{RUTA}/productos"),
    );
    write!(html,r#"<div class="col-md-8"><label class="form-label">Producto</label><select name="id_producto" class="form-select" data-select2-url="{RUTA}/opciones/productos" data-select2-min="0" data-select2-placeholder="Buscar producto" required><option></option></select></div><div class="col-md-4"><label class="form-label">Tipo de control</label><select class="form-select" name="modo" required><option value="lote">Lotes y caducidad</option><option value="serie">Número de serie individual</option><option value="ubicacion">Solo ubicación</option></select></div><div class="col-12"><div class="alert alert-info mb-0">Las existencias de todas las bodegas quedarán pendientes de identificar. Cada ingreso posterior deberá ubicarse antes de quedar disponible para una salida.</div></div>"#).unwrap();
    html.push_str(&fin(
        "Existencias actuales",
        "La activación conserva el inventario y su valoración contable.",
        "Activar",
    ));
    html
}
pub(super) fn ubicacion() -> String {
    let mut html = inicio(
        "Nueva ubicación",
        "Configura pasillos, estanterías y zonas",
        &format!("{RUTA}/ubicaciones"),
    );
    write!(html,r#"<div class="col-md-6"><label class="form-label">Bodega</label><select name="id_bodega" class="form-select" data-select2-url="{RUTA}/opciones/bodegas" data-select2-min="0" data-select2-placeholder="Buscar bodega" required><option></option></select></div><div class="col-md-6"><label class="form-label">Código de ubicación</label><input name="codigo" maxlength="60" placeholder="A-01-02" class="form-control" required></div><div class="col-md-6"><label class="form-label">Nombre</label><input name="nombre" maxlength="120" class="form-control" required></div><div class="col-md-6"><label class="form-label">Tipo</label><select name="tipo" class="form-select" required><option value="almacen">Almacenamiento</option><option value="recepcion">Recepción</option><option value="preparacion">Preparación</option><option value="cuarentena">Cuarentena</option></select></div>"#).unwrap();
    html.push_str(&fin(
        "Ubicación física",
        "Las unidades de recepción y cuarentena se excluyen de las salidas comerciales.",
        "Guardar ubicación",
    ));
    html
}
fn seleccionar_ubicacion(opciones: &[(u64, String)]) -> String {
    let mut html = String::from(
        r#"<label class="form-label">Ubicación de destino</label><select class="form-select" name="id_ubicacion" required><option value="">Seleccionar ubicación</option>"#,
    );
    for (id, nombre) in opciones {
        html.push_str(&opcion(*id, nombre));
    }
    html.push_str("</select>");
    html
}
pub(super) fn asignar(f: &Pendiente, ubicaciones: &[(u64, String)], clave: &str) -> String {
    let mut html = inicio(
        "Identificar ingreso",
        "Asigna un lote o serie y su ubicación",
        &format!("{RUTA}/pendientes/{}", f.0),
    );
    let max = if f.5 == "serie" { 1000 } else { f.8 };
    let bloqueado = if f.6.is_some() { "readonly" } else { "" };
    write!(html,r#"<input type="hidden" name="clave_operacion" value="{}"><div class="col-md-8"><label class="form-label">Producto</label><input class="form-control" value="{}" readonly></div><div class="col-md-4"><label class="form-label">Bodega</label><input class="form-control" value="{}" readonly></div><div class="col-md-8">{}</div><div class="col-md-4"><label class="form-label">Cantidad</label><input type="number" name="cantidad" class="form-control" step="{}" min="{}" max="{}" value="{}" required></div>"#,e(clave),e(&f.3),e(&f.4),seleccionar_ubicacion(ubicaciones),if f.5=="serie"{"1"}else{"0.001"},if f.5=="serie"{"1"}else{"0.001"},cantidad(max),cantidad(max)).unwrap();
    if f.5 != "ubicacion" {
        write!(html,r#"<div class="col-md-6"><label class="form-label">Código de {}</label><input class="form-control" name="codigo" value="{}" maxlength="120" {bloqueado} required></div><div class="col-md-6"><label class="form-label">Caducidad (si aplica)</label><input type="date" class="form-control" name="caducidad" value="{}" {bloqueado}></div>"#,if f.5=="serie"{"serie"}else{"lote"},e(f.6.as_deref().unwrap_or("")),e(f.7.as_deref().unwrap_or(""))).unwrap();
    }
    write!(
        html,
        r#"<div class="col-12">Origen: {} · Pendiente: <strong>{}</strong></div>"#,
        link_operacion(f.9),
        cantidad(f.8)
    )
    .unwrap();
    html.push_str(&fin(
        "Recepción física",
        "Confirma las unidades y su identificación. Se conserva el costo del kárdex.",
        "Ubicar unidades",
    ));
    html
}
pub(super) fn reubicar(f: &Existencia, ubicaciones: &[(u64, String)], clave: &str) -> String {
    let mut html = inicio(
        "Reubicar existencia",
        "Traslado entre posiciones físicas de la misma bodega",
        &format!("{RUTA}/existencias/{}", f.0),
    );
    write!(html,r#"<input type="hidden" name="clave_operacion" value="{}"><div class="col-md-8"><label class="form-label">Producto</label><input class="form-control" value="{}" readonly></div><div class="col-md-4"><label class="form-label">Lote o serie</label><input class="form-control" value="{}" readonly></div><div class="col-md-6"><label class="form-label">Ubicación de origen</label><input class="form-control" value="{}" readonly></div><div class="col-md-6">{}</div><div class="col-md-4"><label class="form-label">Cantidad</label><input type="number" name="cantidad" class="form-control" min="0.001" max="{}" step="0.001" value="{}" required></div><div class="col-md-8"><label class="form-label">Motivo</label><input class="form-control" name="motivo" maxlength="250" required></div>"#,e(clave),e(&f.4),e(&f.7),e(&f.6),seleccionar_ubicacion(ubicaciones),cantidad(f.9),cantidad(f.9)).unwrap();
    html.push_str(&fin(
        "Movimiento interno",
        "La cantidad y valoración total de la bodega se conservan.",
        "Confirmar traslado",
    ));
    html
}
pub(super) fn traza(
    id: u64,
    info: &(String, String, Option<String>, bool),
    historial: &[Historial],
    actualizar: bool,
) -> String {
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex flex-wrap justify-content-between gap-2"><div><a href="{RUTA}?vista=existencias"><i class="bi bi-arrow-left"></i> Lotes y series</a><h1 class="fs-3 mt-2">Trazabilidad de {}</h1><p class="text-body-secondary">{}</p></div>{}</div></div><div class="app-content"><div class="container-fluid"><div class="card mb-3"><div class="card-body"><div class="row"><div class="col-md-6"><small>Caducidad</small><div class="fw-semibold">{}</div></div><div class="col-md-6"><small>Estado de calidad</small><div>{}</div></div></div>"#,
        e(&info.1),
        e(&info.0),
        insignia(if info.3 { "Bloqueado" } else { "Disponible" }),
        e(info.2.as_deref().unwrap_or("Sin caducidad")),
        insignia(if info.3 { "Bloqueado" } else { "Disponible" })
    );
    if actualizar {
        write!(html,r#"<form class="row g-2 mt-3 align-items-end" method="post" action="{RUTA}/trazas/{id}" data-ajax-action data-ajax-urlencoded data-ajax-destino="{RUTA}/trazas/{id}"><input type="hidden" name="estado" value="{}"><div class="col-md-8"><label class="form-label">Motivo del cambio de calidad</label><input class="form-control" name="motivo" maxlength="250" required></div><div class="col-md-4"><button class="btn btn-outline-{}" type="submit"><i class="bi bi-shield-check"></i> {}</button></div></form>"#,if info.3{"disponible"}else{"bloqueada"},if info.3{"success"}else{"danger"},if info.3{"Liberar lote o serie"}else{"Bloquear lote o serie"}).unwrap();
    }
    html.push_str(r#"</div></div><div class="card clientes-directorio"><div class="card-header fw-semibold">Historial físico de la sucursal</div><div class="table-responsive clientes-tabla-scroll"><table class="table table-hover align-middle mb-0"><thead class="table-light"><tr><th>Fecha</th><th>Operación</th><th>Ubicación</th><th>Variación</th><th>Concepto</th><th>Kárdex</th></tr></thead><tbody>"#);
    for (_, fecha, tipo, variacion, motivo, operacion, ubicacion) in historial {
        let variacion = format!(
            "{}{}",
            if *variacion < 0 {
                "−"
            } else if *variacion > 0 {
                "+"
            } else {
                ""
            },
            cantidad(variacion.unsigned_abs())
        );
        write!(
            html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{variacion}</td><td>{}</td><td>{}</td></tr>",
            e(fecha),
            e(tipo),
            e(ubicacion),
            e(motivo),
            operacion.map_or_else(|| "—".into(), |id| link_operacion(Some(id)))
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div></div></div></div>");
    html
}
