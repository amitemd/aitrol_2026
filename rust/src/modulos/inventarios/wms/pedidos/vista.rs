use serde_json::Value;
use std::fmt::Write;

use super::super::{clave, vista::cantidad};
use super::{
    RUTA,
    consultas::{Evento, Paquete, Partida, Reserva},
    datos::Pedido,
};
use crate::{
    modulos::{
        comercial::{codificar_consulta, compra::PAGOS},
        configuracion::administracion::Error,
    },
    vista_acceso::escapar as e,
};

fn badge(estado: &str) -> String {
    let (color, titulo) = match estado {
        "borrador" => ("secondary", "Borrador"),
        "confirmado" => ("primary", "Confirmado"),
        "entregado" => ("success", "Entregado"),
        "parcial" => ("warning", "Entrega parcial"),
        "empacado" => ("primary", "Empacado"),
        "despachado" => ("success", "Despachado"),
        "anulado" | "cancelado" => ("secondary", "Cancelado"),
        "factura_anulada" => ("warning", "Factura anulada"),
        _ => ("secondary", estado),
    };
    format!(
        r#"<span class="badge text-bg-{color}">{}</span>"#,
        e(titulo)
    )
}
fn selector(campo: &str, titulo: &str, url: &str, requerido: bool) -> String {
    format!(
        r#"<label class="form-label">{titulo}</label><select name="{campo}" class="form-select" data-select2-url="{url}" data-select2-min="0" data-select2-placeholder="Buscar o seleccionar" {}><option></option></select>"#,
        if requerido { "required" } else { "" }
    )
}
fn form(destino: &str, accion: &str, con_clave: bool) -> Result<String, Error> {
    let token = if con_clave {
        format!(
            r#"<input type="hidden" name="clave_operacion" value="{}">"#,
            e(&clave()?)
        )
    } else {
        String::new()
    };
    Ok(format!(
        r#"<form class="row g-2 mt-2 align-items-end" method="post" action="{accion}" data-ajax-action data-ajax-urlencoded data-ajax-destino="{destino}">{token}"#
    ))
}
fn motivo() -> &'static str {
    r#"<div class="col-md-8"><label class="form-label">Motivo</label><input name="motivo" class="form-control" maxlength="250" required></div>"#
}
fn cantidad_input(max: u64) -> String {
    format!(
        r#"<input name="cantidad" class="form-control" type="number" min="0.001" step="0.001" max="{}" value="{}" required>"#,
        cantidad(max),
        cantidad(max)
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
            r#"<a class="btn btn-primary" href="{RUTA}/crear"><i class="bi bi-plus-lg"></i> Nuevo pedido</a>"#
        )
    } else {
        String::new()
    };
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex flex-wrap justify-content-between align-items-center gap-3"><div class="d-flex align-items-center gap-3"><span class="clientes-icono"><i class="bi bi-truck"></i></span><div><h1 class="fs-3 fw-semibold mb-0">Pedidos y despachos</h1><p class="mb-0 text-body-secondary">Gestión de almacenes · Sucursal activa</p></div></div><div class="d-flex gap-2"><a class="btn btn-outline-primary" href="/inventarios/wms"><i class="bi bi-boxes"></i> Almacenes</a>{alta}</div></div></div><div class="app-content"><div class="container-fluid"><div class="card clientes-directorio"><form class="p-3 border-bottom" method="get" action="{RUTA}"><div class="input-group" style="max-width:600px"><span class="input-group-text"><i class="bi bi-search"></i></span><input name="q" type="search" class="form-control" value="{}" placeholder="Número, cliente o bodega" aria-label="Buscar pedido"><button class="btn btn-outline-primary">Buscar</button></div></form><div class="px-3 py-2 small text-body-secondary border-bottom">{} registros visibles</div><div class="table-responsive clientes-tabla-scroll"><table class="table table-hover align-middle mb-0"><thead class="table-light"><tr><th>Número</th><th>Fecha</th><th>Cliente</th><th>Bodega</th><th>Unidades</th><th>Reservadas</th><th>Entregadas</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#,
        e(q),
        filas.len()
    );
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="9"><div class="text-center py-5"><span class="clientes-icono mx-auto mb-3"><i class="bi bi-truck"></i></span><strong>No hay pedidos registrados</strong></div></td></tr>"#);
    }
    for f in filas {
        let t = |k: &str| e(f[k].as_str().unwrap_or("—"));
        let n = |k: &str| f[k].as_u64().unwrap_or(0);
        let id = n("id");
        write!(html,r#"<tr><td><a href="{RUTA}/{id}">{}</a></td><td>{}</td><td>{}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td>{}</td><td class="text-end"><a class="btn btn-outline-primary btn-sm" title="Ver pedido" aria-label="Ver pedido" href="{RUTA}/{id}"><i class="bi bi-eye"></i></a></td></tr>"#,t("numero"),t("fecha"),t("cliente"),t("bodega"),cantidad(n("cantidad")),cantidad(n("reservada")),cantidad(n("entregada")),badge(f["estado"].as_str().unwrap_or(""))).unwrap();
    }
    write!(html,r#"</tbody></table></div><div class="card-footer d-flex justify-content-between align-items-center"><small>Página {pagina}</small><div class="d-flex gap-2">"#).unwrap();
    let q = codificar_consulta(q);
    if pagina > 1 {
        write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="{RUTA}?q={q}&page={}">Anterior</a>"#,pagina-1).unwrap();
    }
    if siguiente {
        write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="{RUTA}?q={q}&page={}">Siguiente</a>"#,pagina+1).unwrap();
    }
    html.push_str("</div></div></div></div></div>");
    html
}

pub(super) fn formulario(hoy: &str, clave: &str, puede_cotizar: bool, origen: Option<&super::cotizacion::Origen>) -> String {
    let mut productos = String::new();
    let (cliente, propuesta, ayuda) = if let Some(o) = origen {
        productos.push_str(r#"<section class="factura-seccion"><h2>Productos de la cotización</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Concepto</th><th class="text-end">Cantidad</th><th class="text-end">Precio unitario</th></tr></thead><tbody>"#);
        for (nombre, unidades, precio) in &o.lineas {
            write!(productos,r#"<tr><td>{}</td><td class="text-end">{}</td><td class="text-end">USD {}.{:04}</td></tr>"#,e(nombre),cantidad(*unidades),precio/10000,precio%10000).unwrap();
        }
        write!(productos,r#"</tbody></table></div><strong>Total cotizado con impuestos · USD {}.{:02}</strong></section>"#,o.total/100,o.total%100).unwrap();
        (
            format!(r#"<label class="form-label" for="cliente-origen">Cliente</label><input id="cliente-origen" class="form-control" value="{}" readonly>"#,e(&o.cliente)),
            format!(r#"<input type="hidden" name="id_cotizacion" value="{}"><span class="form-label d-block">Cotización de origen</span><a href="/ventas/cotizaciones/{}">{}</a>"#,o.id,o.id,e(&o.numero)),
            "Se copiarán las cantidades y los precios de esta revisión. El pedido quedará en borrador hasta que lo confirmes.",
        )
    } else {
        let campo = if puede_cotizar { selector("id_cotizacion", "Cotización (opcional)", &format!("{RUTA}/opciones/cotizaciones"), false) } else { String::new() };
        let mensaje = if puede_cotizar { "Puedes vincular una cotización vigente o agregar los productos después de crear el pedido." } else { "Agrega los productos después de crear el pedido." };
        (r#"<label class="form-label">Cliente</label><select name="id_cliente" class="form-select" data-select2-url="/comercial/terceros/ventas" data-tercero-vincular="cliente" data-select2-min="0" data-select2-placeholder="Buscar por nombre o identificación"><option></option></select>"#.to_owned(),campo,mensaje)
    };
    format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}"><i class="bi bi-arrow-left"></i> Pedidos y despachos</a><h1>Nuevo pedido de venta</h1><p>Reserva y prepara los productos para el cliente</p></div></header><form method="post" action="{RUTA}" class="factura-distribucion" data-ajax-action data-ajax-urlencoded data-ajax-destino="{RUTA}"><input name="clave_operacion" type="hidden" value="{}"><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-person"></i> Cliente y entrega</h2><div class="row g-3"><div class="col-md-7">{cliente}</div><div class="col-md-5">{}</div><div class="col-md-7">{propuesta}</div><div class="col-md-5"><label class="form-label">Fecha</label><input type="date" name="fecha" value="{}" class="form-control" required></div><div class="col-md-6"><label class="form-label">Número de pedido (opcional)</label><input name="numero" class="form-control" maxlength="60" placeholder="Generado automáticamente"></div><div class="col-12"><label class="form-label">Observación</label><textarea class="form-control" name="observacion" rows="2" maxlength="250"></textarea></div></div></section>{productos}</div><aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-clipboard-check"></i> Pedido de venta</h2><p class="text-body-secondary">{ayuda}</p><button class="btn btn-primary w-100"><i class="bi bi-check2-circle"></i> Crear pedido</button></section></aside></form></div></main>"#,
        e(clave),
        selector("id_bodega", "Bodega de salida", "/inventarios/wms/opciones/bodegas", true),
        e(hoy)
    )
}

pub(super) struct Detalle<'a> {
    pub p: &'a Pedido,
    pub cliente: &'a str,
    pub bodega: &'a str,
    pub partidas: &'a [Partida],
    pub reservas: &'a [Reserva],
    pub paquetes: &'a [Paquete],
    pub eventos: &'a [Evento],
    pub actualizar: bool,
    pub vender: bool,
}

pub(super) fn detalle(d: Detalle<'_>, ver_cotizacion: bool) -> Result<String, Error> {
    let p = d.p;
    let ruta = format!("{RUTA}/{}", p.id);
    let (total, reservada, entregada) = d.partidas.iter().fold((0, 0, 0), |(a, b, c), x| {
        (a + x.cantidad, b + x.reservada, c + x.entregada)
    });
    let pendiente = total.saturating_sub(reservada + entregada);
    let estado = if p.estado == "confirmado" && total > 0 && entregada == total {
        "entregado"
    } else if p.estado == "confirmado" && entregada > 0 {
        "parcial"
    } else {
        &p.estado
    };
    let mut html = format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}"><i class="bi bi-arrow-left"></i> Pedidos y despachos</a><h1>Pedido {}</h1><p>{} · {} · {}</p></div>{}</header><div class="row g-2 mb-3">"#,
        e(&p.numero),
        e(d.cliente),
        e(d.bodega),
        e(&p.fecha),
        badge(estado)
    );
    for (titulo, n) in [
        ("Unidades del pedido", total),
        ("Reservadas", reservada),
        ("Entregadas", entregada),
        ("Pendientes de reservar", pendiente),
    ] {
        write!(html,r#"<div class="col-6 col-lg-3"><div class="card h-100"><div class="card-body p-3"><small class="text-body-secondary">{titulo}</small><div class="fs-5 fw-semibold">{}</div></div></div></div>"#,cantidad(n)).unwrap();
    }
    html.push_str(r##"</div><div class="d-flex gap-2 flex-wrap mb-3"><a class="btn btn-outline-primary" href="#partidas"><i class="bi bi-list-check"></i> Productos</a><a class="btn btn-outline-primary" href="#reservas"><i class="bi bi-upc-scan"></i> Preparación</a><a class="btn btn-outline-primary" href="#paquetes"><i class="bi bi-box-seam"></i> Paquetes</a><a class="btn btn-outline-primary" href="#historial"><i class="bi bi-clock-history"></i> Historial</a></div>"##);
    if ver_cotizacion && let Some(id) = p.cotizacion {
        write!(html,r#"<a class="btn btn-sm btn-outline-primary mb-3" href="/ventas/cotizaciones/{id}"><i class="bi bi-file-earmark-text"></i> Ver cotización de origen</a>"#).unwrap();
    }
    html.push_str(r#"<section id="partidas" class="factura-seccion mb-3"><h2><i class="bi bi-list-check"></i> Productos del pedido</h2><div class="table-responsive"><table class="table table-sm align-middle"><thead class="table-light"><tr><th>Producto</th><th>Cantidad</th><th>Precio unitario</th><th>Reservada</th><th>Entregada</th><th>Pendiente</th></tr></thead><tbody>"#);
    for linea in d.partidas {
        write!(
            html,
            "<tr><td>{}</td><td>{}</td><td>USD {}.{:04}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            e(&linea.producto),
            cantidad(linea.cantidad),
            linea.precio / 10000,
            linea.precio % 10000,
            cantidad(linea.reservada),
            cantidad(linea.entregada),
            cantidad(
                linea
                    .cantidad
                    .saturating_sub(linea.reservada + linea.entregada)
            )
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div>");
    if d.actualizar && d.vender && p.estado == "borrador" {
        if p.cotizacion.is_none() {
            write!(html,r#"{}<div class="col-md-6">{}</div><div class="col-md-2"><label class="form-label">Cantidad</label>{}</div><div class="col-md-2"><label class="form-label">Precio USD</label><input name="precio" type="number" class="form-control" min="0.0001" step="0.0001" required></div><div class="col-md-2"><button class="btn btn-outline-primary w-100"><i class="bi bi-plus-lg"></i> Agregar</button></div></form>"#,form(&ruta,&format!("{ruta}/partidas"),true)?,selector("id_producto","Producto",&format!("{RUTA}/opciones/productos"),true),r#"<input name="cantidad" class="form-control" type="number" min="0.001" step="0.001" max="1000000" value="1" required>"#).unwrap();
        }
        if total > 0 {
            write!(html,r#"{}{}<div class="col-md-4"><button class="btn btn-primary"><i class="bi bi-check2-circle"></i> Confirmar pedido</button></div></form>"#,form(&ruta,&format!("{ruta}/confirmar"),false)?,motivo()).unwrap();
        }
    }
    html.push_str("</section>");
    reservas(&mut html, &ruta, &d, pendiente)?;
    paquetes(&mut html, &ruta, &d)?;
    html.push_str(r#"<section id="historial" class="factura-seccion mb-3"><h2><i class="bi bi-clock-history"></i> Historial del pedido</h2><div class="table-responsive"><table class="table table-sm align-middle"><thead class="table-light"><tr><th>Fecha</th><th>Actividad</th><th>Detalle</th><th>Responsable</th></tr></thead><tbody>"#);
    for (fecha, tipo, motivo, nombre) in d.eventos {
        write!(
            html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            e(fecha),
            e(tipo),
            e(motivo),
            e(nombre)
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div>");
    if d.actualizar && d.vender && p.estado != "cancelado" {
        write!(html,r#"<details><summary>Cancelar el saldo pendiente</summary>{}{}<div class="col-md-4"><button class="btn btn-outline-danger">Cancelar pedido</button></div></form></details>"#,form(&ruta,&format!("{ruta}/cancelar"),false)?,motivo()).unwrap();
    }
    html.push_str("</section></div></main>");
    Ok(html)
}

fn reservas(html: &mut String, ruta: &str, d: &Detalle<'_>, pendiente: u64) -> Result<(), Error> {
    html.push_str(r#"<section id="reservas" class="factura-seccion mb-3"><h2><i class="bi bi-upc-scan"></i> Reserva y preparación</h2>"#);
    if d.actualizar && d.p.estado == "confirmado" && pendiente > 0 {
        write!(html,r#"{}<div class="col-12"><button class="btn btn-primary"><i class="bi bi-clipboard-plus"></i> Reservar existencias disponibles</button></div></form>"#,form(ruta,&format!("{ruta}/reservar"),true)?).unwrap();
    }
    for r in d.reservas {
        let sin_recoger = r.cantidad.saturating_sub(r.recogida + r.liberada);
        let sin_empacar = r.recogida.saturating_sub(r.empacada);
        write!(html,r#"<div class="border rounded p-3 mt-2"><div class="d-flex justify-content-between gap-2 flex-wrap"><div><strong>{}</strong><div class="small text-body-secondary">Ubicación {} · Identificación {}</div></div><span class="badge text-bg-{} align-self-start">{}</span></div><div class="row g-2 my-2"><div class="col-6 col-lg-3">Reservadas <strong>{}</strong></div><div class="col-6 col-lg-3">Recogidas <strong>{}</strong></div><div class="col-6 col-lg-3">Empacadas <strong>{}</strong></div><div class="col-6 col-lg-3">Despachadas <strong>{}</strong></div></div>"#,e(&r.producto),e(&r.ubicacion),e(&r.traza),if r.disponible{"success"}else{"danger"},if r.disponible{"Disponible"}else{"Bloqueado o caducado"},cantidad(r.cantidad-r.liberada),cantidad(r.recogida),cantidad(r.empacada),cantidad(r.despachada)).unwrap();
        if d.actualizar && d.p.estado == "confirmado" {
            if sin_recoger > 0 && r.disponible {
                write!(html,r#"{}<div class="col-md-3"><label class="form-label">Escanear ubicación</label><input class="form-control" name="ubicacion" required maxlength="60"></div><div class="col-md-4"><label class="form-label">Escanear producto, lote o serie</label><input class="form-control" name="escaneo" required maxlength="120"></div><div class="col-md-2"><label class="form-label">Cantidad</label>{}</div><div class="col-md-3"><button class="btn btn-outline-primary w-100"><i class="bi bi-check2"></i> Confirmar recogida</button></div></form>"#,form(ruta,&format!("{ruta}/reservas/{}/recoger",r.id),true)?,cantidad_input(sin_recoger)).unwrap();
            }
            for (accion, titulo, max) in [
                ("liberar", "Liberar reserva", sin_recoger),
                ("deshacer", "Deshacer recogida", sin_empacar),
            ] {
                if max > 0 {
                    write!(html,r#"<details class="mt-2"><summary>{titulo}</summary>{}<input type="hidden" name="accion" value="{accion}"><div class="col-md-3"><label class="form-label">Cantidad</label>{}</div><div class="col-md-6"><label class="form-label">Motivo</label><input name="motivo" class="form-control" maxlength="250" required></div><div class="col-md-3"><button class="btn btn-outline-secondary">Confirmar</button></div></form></details>"#,form(ruta,&format!("{ruta}/reservas/{}/ajustar",r.id),true)?,cantidad_input(max)).unwrap();
                }
            }
        }
        html.push_str("</div>");
    }
    if d.reservas.is_empty() {
        html.push_str("<p class=\"text-body-secondary mb-0\">Todavía no hay reservas.</p>");
    }
    html.push_str("</section>");
    Ok(())
}

fn paquetes(html: &mut String, ruta: &str, d: &Detalle<'_>) -> Result<(), Error> {
    html.push_str(r#"<section id="paquetes" class="factura-seccion mb-3"><h2><i class="bi bi-box-seam"></i> Empaque y despacho</h2>"#);
    let recogidas = d
        .reservas
        .iter()
        .filter(|r| r.disponible && r.recogida > r.empacada)
        .collect::<Vec<_>>();
    if d.actualizar && d.p.estado == "confirmado" && !recogidas.is_empty() {
        write!(html,r#"<details class="border rounded p-3 mb-3"><summary>Crear paquete con unidades recogidas</summary>{}<div class="col-md-6"><label class="form-label">Código del paquete</label><input name="codigo" maxlength="60" class="form-control" required></div><div class="col-12"><div class="table-responsive"><table class="table table-sm"><thead><tr><th>Producto</th><th>Lote / serie</th><th>Pendiente</th><th>Cantidad a empacar</th></tr></thead><tbody>"#,form(ruta,&format!("{ruta}/paquetes"),true)?).unwrap();
        for (i, r) in recogidas.into_iter().enumerate() {
            let max = r.recogida - r.empacada;
            write!(html,r#"<tr><td>{}</td><td>{}</td><td>{}</td><td><input type="hidden" name="lineas[{i}][id_reserva]" value="{}"><input class="form-control" type="number" name="lineas[{i}][cantidad]" min="0" step="0.001" max="{}" value="{}" required></td></tr>"#,e(&r.producto),e(&r.traza),cantidad(max),r.id,cantidad(max),cantidad(max)).unwrap();
        }
        html.push_str(r#"</tbody></table></div></div><div class="col-12"><button class="btn btn-primary"><i class="bi bi-box-seam"></i> Empacar</button></div></form></details>"#);
    }
    for (id, codigo, estado, documento, numero, n) in d.paquetes {
        write!(html,r#"<div class="border rounded p-3 mb-2"><div class="d-flex justify-content-between gap-2"><strong>{} · {} unidades</strong>{}</div>"#,e(codigo),cantidad(*n),badge(estado)).unwrap();
        if let Some(doc) = documento {
            write!(html,r#"<a href="/ventas/documentos/{doc}"><i class="bi bi-receipt"></i> Factura {}</a>"#,e(numero.as_deref().unwrap_or(""))).unwrap();
        }
        if estado == "empacado" && d.actualizar && d.p.estado == "confirmado" {
            if d.vender {
                write!(html,r#"{}<div class="col-md-6"><label class="form-label">Forma de pago</label><select name="forma_pago" class="form-select" required>"#,form(ruta,&format!("{ruta}/paquetes/{id}/despachar"),true)?).unwrap();
                for (codigo, nombre) in PAGOS {
                    write!(
                        html,
                        r#"<option value="{codigo}">{codigo} · {}</option>"#,
                        e(nombre)
                    )
                    .unwrap();
                }
                html.push_str(r#"</select></div><div class="col-md-2"><label class="form-label">Días de crédito</label><input name="plazo_dias" class="form-control" type="number" min="0" value="0"></div><div class="col-md-4"><button class="btn btn-primary w-100"><i class="bi bi-truck"></i> Despachar y facturar</button></div></form>"#);
            }
            write!(html,r#"<details class="mt-2"><summary>Desarmar paquete</summary>{}{}<div class="col-md-4"><button class="btn btn-outline-danger">Anular paquete</button></div></form></details>"#,form(ruta,&format!("{ruta}/paquetes/{id}/anular"),false)?,motivo()).unwrap();
        }
        html.push_str("</div>");
    }
    if d.paquetes.is_empty() {
        html.push_str("<p class=\"text-body-secondary mb-0\">Todavía no hay paquetes.</p>");
    }
    html.push_str("</section>");
    Ok(())
}
