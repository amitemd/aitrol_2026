use super::super::vista::cantidad;
use super::{
    RUTA,
    consultas::{Evento, Linea},
    datos::Conteo,
};
use crate::{modulos::comercial::codificar_consulta, vista_acceso::escapar as e};
use serde_json::Value;
use std::fmt::Write;

fn estado(e: &str) -> String {
    let (color, nombre) = match e {
        "abierto" => ("primary", "En conteo"),
        "aprobado" => ("success", "Contabilizado"),
        "revertido" => ("warning", "Revertido"),
        "anulado" => ("secondary", "Anulado"),
        _ => ("secondary", e),
    };
    format!(r#"<span class="badge text-bg-{color}">{nombre}</span>"#)
}
fn selector(campo: &str, nombre: &str, url: &str, requerido: bool) -> String {
    format!(
        r#"<label class="form-label">{nombre}</label><select name="{campo}" class="form-select" data-select2-url="{url}" data-select2-min="0" data-select2-placeholder="Buscar o seleccionar" {}><option></option></select>"#,
        if requerido { "required" } else { "" }
    )
}
fn form(ruta: &str, accion: &str) -> String {
    format!(
        r#"<form class="row g-2 align-items-end mt-2" method="post" action="{accion}" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}">"#
    )
}
fn motivo() -> &'static str {
    r#"<div class="col-md-8"><label class="form-label">Motivo</label><input class="form-control" name="motivo" maxlength="250" required></div>"#
}
fn diferencia(n: i64) -> String {
    format!(
        "{}{}",
        if n < 0 {
            "−"
        } else if n > 0 {
            "+"
        } else {
            ""
        },
        cantidad(n.unsigned_abs())
    )
}

pub(super) fn listado(
    filas: &[Value],
    q: &str,
    pagina: u64,
    siguiente: bool,
    crear: bool,
) -> String {
    let alta = if crear {
        format!(
            r#"<a class="btn btn-primary" href="{RUTA}/crear"><i class="bi bi-plus-lg"></i> Nuevo conteo</a>"#
        )
    } else {
        String::new()
    };
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex justify-content-between align-items-center flex-wrap gap-3"><div class="d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-clipboard-check"></i></span><div><h1 class="fs-3 fw-semibold mb-0">Conteos cíclicos</h1><p class="text-body-secondary mb-0">Gestión de almacenes · Sucursal activa</p></div></div><div class="d-flex gap-2"><a class="btn btn-outline-primary" href="/inventarios/wms"><i class="bi bi-boxes"></i> Almacenes</a>{alta}</div></div></div><div class="app-content"><div class="container-fluid"><div class="card clientes-directorio"><form class="p-3 border-bottom" method="get" action="{RUTA}"><div class="input-group" style="max-width:600px"><span class="input-group-text"><i class="bi bi-search"></i></span><input name="q" class="form-control" value="{}" placeholder="Número, bodega o ubicación" aria-label="Buscar conteo"><button class="btn btn-outline-primary">Buscar</button></div></form><div class="px-3 py-2 small text-body-secondary border-bottom">{} registros visibles</div><div class="table-responsive clientes-tabla-scroll"><table class="table table-hover align-middle mb-0"><thead class="table-light"><tr><th>Número</th><th>Fecha</th><th>Bodega</th><th>Ubicación</th><th>Avance</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#,
        e(q),
        filas.len()
    );
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="7"><div class="text-center py-5"><span class="clientes-icono mx-auto mb-3"><i class="bi bi-clipboard-check"></i></span><strong>No hay conteos registrados</strong></div></td></tr>"#);
    }
    for f in filas {
        let t = |k: &str| e(f[k].as_str().unwrap_or("—"));
        let n = |k: &str| f[k].as_u64().unwrap_or(0);
        let id = n("id");
        write!(html,r#"<tr><td><a href="{RUTA}/{id}">{}</a></td><td>{}</td><td>{}</td><td>{}</td><td>{} / {}</td><td>{}</td><td class="text-end"><a class="btn btn-outline-primary btn-sm" title="Ver conteo" aria-label="Ver conteo" href="{RUTA}/{id}"><i class="bi bi-eye"></i></a></td></tr>"#,t("numero"),t("fecha"),t("bodega"),t("ubicacion"),n("contadas"),n("lineas"),estado(f["estado"].as_str().unwrap_or(""))).unwrap();
    }
    write!(html,r#"</tbody></table></div><div class="card-footer d-flex justify-content-between align-items-center"><small>Página {pagina}</small><div class="d-flex gap-2">"#).unwrap();
    let q = codificar_consulta(q);
    if pagina > 1 {
        write!(html,r#"<a class="btn btn-outline-secondary btn-sm" href="{RUTA}?q={q}&page={}">Anterior</a>"#,pagina-1).unwrap();
    }
    if siguiente {
        write!(html,r#"<a class="btn btn-outline-secondary btn-sm" href="{RUTA}?q={q}&page={}">Siguiente</a>"#,pagina+1).unwrap();
    }
    html.push_str("</div></div></div></div></div>");
    html
}

pub(super) fn formulario(clave: &str) -> String {
    format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}"><i class="bi bi-arrow-left"></i> Conteos cíclicos</a><h1>Nuevo conteo físico</h1><p>Verifica las unidades ubicadas en el almacén</p></div></header><form method="post" action="{RUTA}" class="factura-distribucion" data-ajax-action data-ajax-urlencoded data-ajax-destino="{RUTA}"><input type="hidden" name="clave_operacion" value="{}"><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-geo-alt"></i> Alcance del conteo</h2><div class="row g-3"><div class="col-md-6">{}</div><div class="col-md-6">{}</div><div class="col-12"><label class="form-label">Motivo</label><input class="form-control" name="motivo" maxlength="250" placeholder="Conteo semanal, anual o por ubicación" required></div></div></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-clipboard-check"></i> Existencias de referencia</h2><p class="text-body-secondary">Se toman las cantidades actuales de las posiciones seleccionadas. Registra las cantidades encontradas y revisa las diferencias antes de contabilizar.</p><button class="btn btn-primary w-100"><i class="bi bi-check2-circle"></i> Iniciar conteo</button></section></aside></form></div></main>"#,
        e(clave),
        selector(
            "id_bodega",
            "Bodega",
            "/inventarios/wms/opciones/bodegas",
            true
        ),
        selector(
            "id_ubicacion",
            "Ubicación (opcional)",
            &format!("{RUTA}/opciones/ubicaciones"),
            false
        )
    )
}

pub(super) struct Detalle<'a> {
    pub p: &'a Conteo,
    pub bodega: &'a str,
    pub ubicaciones: &'a [(u64, String)],
    pub filas: &'a [Linea],
    pub eventos: &'a [Evento],
    pub actualizar: bool,
    pub aprobar: bool,
    pub revertir: bool,
}

pub(super) fn detalle(d: Detalle<'_>) -> String {
    let p = d.p;
    let ruta = format!("{RUTA}/{}", p.id);
    let contadas = d.filas.iter().filter(|f| f.5.is_some()).count();
    let diferencias = d
        .filas
        .iter()
        .filter(|f| f.5.is_some_and(|n| n != f.4))
        .count();
    let mut html = format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}"><i class="bi bi-arrow-left"></i> Conteos cíclicos</a><h1>Conteo {}</h1><p>{} · {} · {}</p></div>{}</header><div class="row g-2 mb-3">"#,
        e(&p.numero),
        e(d.bodega),
        e(&p.fecha),
        e(&p.motivo),
        estado(&p.estado)
    );
    for (titulo, n) in [
        ("Posiciones", d.filas.len()),
        ("Contadas", contadas),
        ("Diferencias", diferencias),
        ("Pendientes", d.filas.len() - contadas),
    ] {
        write!(html,r#"<div class="col-6 col-lg-3"><div class="card"><div class="card-body p-3"><small class="text-body-secondary">{titulo}</small><div class="fw-semibold fs-5">{n}</div></div></div></div>"#).unwrap();
    }
    html.push_str(r#"</div><section class="factura-seccion mb-3"><h2><i class="bi bi-list-check"></i> Posiciones físicas</h2><div class="table-responsive"><table class="table align-middle mb-0"><thead class="table-light"><tr><th>Producto</th><th>Ubicación</th><th>Lote / serie</th><th>Referencia</th><th>Conteo</th><th>Diferencia</th><th>Movimiento</th></tr></thead><tbody>"#);
    for f in d.filas {
        let (
            id,
            producto,
            ubicacion,
            traza,
            esperada,
            contada,
            costo,
            operacion,
            asiento,
            reversa,
            asiento_rev,
        ) = f;
        let referencia = if contada.is_some() || p.estado != "abierto" {
            cantidad(*esperada)
        } else {
            "—".into()
        };
        let contada_texto = contada.map_or_else(|| "Pendiente".into(), cantidad);
        let delta = contada.map_or_else(|| "—".into(), |n| diferencia(n as i64 - *esperada as i64));
        let enlace = |id: Option<u64>| {
            id.map_or_else(||"—".into(),|id|format!(r#"<a href="/inventarios/movimientos/{id}" title="Movimiento de inventario"><i class="bi bi-box-arrow-in-right"></i> #{id}</a>"#))
        };
        let diario = |id: Option<u64>| {
            id.map_or(String::new(),|id|format!(r#" <a href="/contabilidad/asientos/{id}" title="Asiento contable"><i class="bi bi-journal-text"></i></a>"#))
        };
        write!(html,r#"<tr><td>{}</td><td>{}</td><td>{}</td><td class="text-end">{referencia}</td><td class="text-end">{contada_texto}</td><td class="text-end">{delta}</td><td>{}{}{}{}</td></tr>"#,e(producto),e(ubicacion),e(traza),enlace(*operacion),diario(*asiento),reversa.map_or(String::new(),|r|format!("<br>{}",enlace(Some(r)))),diario(*asiento_rev)).unwrap();
        if d.actualizar && p.estado == "abierto" {
            let costo = costo.map_or(String::new(), |n| format!("{}.{:04}", n / 10000, n % 10000));
            write!(html,r#"<tr><td colspan="7"><details class="border rounded p-2"><summary><i class="bi bi-clipboard-check"></i> Registrar cantidad física</summary>{}<div class="col-md-4"><label class="form-label">Cantidad encontrada</label><input name="cantidad" type="number" class="form-control" min="0" step="0.001" value="{}" required></div><div class="col-md-4"><label class="form-label">Costo unitario (si no existe valoración)</label><input name="costo_unitario" class="form-control" type="number" min="0.0001" step="0.0001" value="{}"></div><div class="col-md-4"><button class="btn btn-outline-primary"><i class="bi bi-check2"></i> Registrar cantidad</button></div></form><details class="mt-2"><summary>Actualizar referencia y recontar</summary>{}{}<div class="col-md-4"><button class="btn btn-outline-secondary">Actualizar referencia</button></div></form></details></details></td></tr>"#,form(&ruta,&format!("{ruta}/lineas/{id}")),contada.map_or(String::new(),cantidad),costo,form(&ruta,&format!("{ruta}/lineas/{id}/refrescar")),motivo()).unwrap();
        }
    }
    if d.filas.is_empty() {
        html.push_str(r#"<tr><td colspan="7" class="text-center text-body-secondary py-4">No hay posiciones con existencias registradas. Añade los productos encontrados durante el conteo.</td></tr>"#);
    }
    html.push_str("</tbody></table></div>");
    if d.actualizar && p.estado == "abierto" {
        write!(html,r#"<details class="border rounded mt-3 p-3"><summary><i class="bi bi-plus-lg"></i> Añadir producto o lote encontrado</summary>{}<div class="col-md-6">{}</div><div class="col-md-6"><label class="form-label">Ubicación física</label><select name="id_ubicacion" class="form-select" required><option></option>"#,form(&ruta,&format!("{ruta}/encontrado")),selector("id_producto","Producto","/inventarios/wms/pedidos/opciones/productos",true)).unwrap();
        for (id, nombre) in d.ubicaciones {
            write!(html, r#"<option value="{id}">{}</option>"#, e(nombre)).unwrap();
        }
        html.push_str(r#"</select></div><div class="col-md-6"><label class="form-label">Lote o serie (si aplica)</label><input name="codigo" class="form-control" maxlength="120"></div><div class="col-md-6"><label class="form-label">Caducidad (si aplica)</label><input type="date" name="caducidad" class="form-control"></div><div class="col-12"><button class="btn btn-outline-primary">Añadir posición</button></div></form></details>"#);
        if d.aprobar && contadas == d.filas.len() && contadas > 0 {
            write!(html,r#"{}{}<div class="col-md-4"><button class="btn btn-primary"><i class="bi bi-check2-circle"></i> Aprobar y contabilizar</button></div></form>"#,form(&ruta,&format!("{ruta}/aprobar")),motivo()).unwrap();
        }
        write!(html,r#"<details class="mt-3"><summary>Anular el conteo</summary>{}{}<div class="col-md-4"><button class="btn btn-outline-danger">Anular</button></div></form></details>"#,form(&ruta,&format!("{ruta}/anular")),motivo()).unwrap();
    }
    if d.actualizar && d.revertir && p.estado == "aprobado" {
        write!(html,r#"<details class="mt-3"><summary>Revertir los ajustes contabilizados</summary>{}{}<div class="col-md-4"><button class="btn btn-outline-danger">Revertir conteo</button></div></form></details>"#,form(&ruta,&format!("{ruta}/revertir")),motivo()).unwrap();
    }
    html.push_str(r#"</section><section class="factura-seccion mb-3"><h2><i class="bi bi-clock-history"></i> Historial del conteo</h2><div class="table-responsive"><table class="table table-sm"><thead class="table-light"><tr><th>Fecha</th><th>Acción</th><th>Detalle</th><th>Antes</th><th>Después</th><th>Responsable</th></tr></thead><tbody>"#);
    for (fecha, tipo, detalle, anterior, nueva, usuario) in d.eventos {
        write!(
            html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            e(fecha),
            e(tipo),
            e(detalle),
            anterior.map_or("—".into(), cantidad),
            nueva.map_or("—".into(), cantidad),
            e(usuario)
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div></section></div></main>");
    html
}
