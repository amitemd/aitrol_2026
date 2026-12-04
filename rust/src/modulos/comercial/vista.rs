use std::fmt::Write;

use crate::vista_acceso::escapar;

use super::dominio::{Detalle, Filtros, Pagina, Registro};

pub fn listado(registro: Registro, ruta: &str, filtros: &Filtros<'_>, pagina: &Pagina) -> String {
    let titulo = registro.titulo();
    let q = escapar(filtros.q);
    let desde = escapar(filtros.desde.unwrap_or_default());
    let hasta = escapar(filtros.hasta.unwrap_or_default());
    let por_pagina = filtros.por_pagina;
    let total = pagina.total;
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera">
      <div class="container-fluid d-flex gap-3 align-items-center"><span class="clientes-icono" aria-hidden="true"><i class="bi bi-receipt"></i></span>
      <h1 class="mb-0 fs-3 fw-semibold">{titulo}</h1></div></div>
      <div class="app-content"><div class="container-fluid"><div class="card clientes-directorio">
      <div class="card-header bg-body"><form method="get" class="d-flex flex-wrap align-items-end gap-2" role="search">
        <div><label class="form-label" for="q">Buscar</label><input class="form-control" id="q" type="search" name="q" value="{q}" placeholder="Número o tercero"></div>
        <div><label class="form-label" for="desde">Desde</label><input class="form-control" id="desde" type="date" name="desde" value="{desde}"></div>
        <div><label class="form-label" for="hasta">Hasta</label><input class="form-control" id="hasta" type="date" name="hasta" value="{hasta}"></div>
        <input type="hidden" name="per_page" value="{por_pagina}"><button class="btn btn-outline-primary" type="submit">Buscar</button>
      </form></div>
      <div class="table-responsive"><table class="table table-hover align-middle mb-0">
      <thead class="clientes-tabla-cabecera"><tr><th>Número</th><th>Fecha</th><th>Tercero</th><th class="text-end">Subtotal</th><th class="text-end">Impuesto</th><th class="text-end">Total</th><th>Estado</th><th scope="col"><span class="visually-hidden">Acciones</span></th></tr></thead><tbody>"#
    );
    if pagina.documentos.is_empty() {
        html.push_str(r#"<tr><td colspan="8" class="text-center p-4">No hay documentos para los filtros seleccionados.</td></tr>"#);
    }
    for d in &pagina.documentos {
        let (estado, clase) = if d.anulado {
            ("Anulado", "text-bg-danger")
        } else {
            ("Registrado", "text-bg-success")
        };
        write!(
            html,
            r#"<tr><th scope="row"><a href="{ruta}/{}" data-ajax-open="Detalle del documento">{}</a></th><td>{}</td><td>{}</td>
            <td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td>
            <td><span class="badge {clase}">{estado}</span></td>
            <td class="text-end"><a href="{ruta}/{}" class="btn btn-sm btn-outline-secondary accion-fila-icono"
                title="Ver detalle" aria-label="Ver detalle" data-ajax-open="Detalle del documento">
                <i class="bi bi-eye" aria-hidden="true"></i></a></td></tr>"#,
            d.id,
            escapar(&d.numero),
            escapar(&d.fecha),
            escapar(&d.tercero),
            importe(d.subtotal),
            importe(d.impuesto),
            importe(d.total),
            d.id,
        )
        .unwrap();
    }
    write!(html, r#"</tbody></table></div><div class="card-footer d-flex flex-wrap gap-2 align-items-center">
        <span class="me-auto">{total} documentos · Página {}</span>
        <form method="get" class="d-flex gap-2"><input type="hidden" name="q" value="{q}">
        <input type="hidden" name="desde" value="{desde}"><input type="hidden" name="hasta" value="{hasta}">
        <input type="hidden" name="per_page" value="{por_pagina}">"#, filtros.pagina).unwrap();
    if filtros.pagina > 1 {
        paso(&mut html, filtros.pagina - 1, "Anterior");
    }
    if filtros.pagina < total.div_ceil(por_pagina) && filtros.pagina < 1_000_000 {
        paso(&mut html, filtros.pagina + 1, "Siguiente");
    }
    html.push_str("</form></div></div></div></div>");
    html
}

fn paso(html: &mut String, pagina: u64, etiqueta: &str) {
    write!(html, r#"<button type="submit" class="btn btn-sm btn-outline-secondary" name="page" value="{pagina}">{etiqueta}</button>"#).unwrap();
}

fn importe(centavos: u64) -> String {
    format!("{},{:02}", centavos / 100, centavos % 100)
}

pub fn detalle(registro: Registro, ruta: &str, detalle: &Detalle) -> String {
    let d = &detalle.documento;
    let retencion = matches!(
        registro,
        Registro::RetencionCompra | Registro::RetencionVenta
    );
    let tercero = match registro {
        Registro::Compra | Registro::RetencionCompra => "Proveedor",
        _ => "Cliente",
    };
    let (columna_base, columna_tasa) = if retencion {
        ("Base", "Retención (%)")
    } else {
        ("Cantidad", "Precio unitario")
    };
    let numero = escapar(&d.numero);
    let mut html = format!(
        r#"<div class="app-content py-3"><div class="container-fluid">
        <section class="card" data-ajax-form><h1 class="card-header fs-5">Documento {numero}</h1>
        <div class="card-body"><dl class="row">"#
    );
    let estado = if d.anulado { "Anulado" } else { "Vigente" };
    for (nombre, valor) in [
        ("Número", Some(d.numero.as_str())),
        ("Fecha", Some(d.fecha.as_str())),
        (tercero, Some(d.tercero.as_str())),
        ("Documento de origen", detalle.origen.as_deref()),
        ("Estado", Some(estado)),
        ("Motivo de anulación", detalle.motivo.as_deref()),
        ("Fecha de anulación", detalle.anulado_el.as_deref()),
        ("Observación", detalle.observacion.as_deref()),
    ] {
        if let Some(valor) = valor.filter(|valor| !valor.is_empty()) {
            write!(
                html,
                r#"<dt class="col-sm-4">{nombre}</dt><dd class="col-sm-8 text-break">{}</dd>"#,
                escapar(valor)
            )
            .unwrap();
        }
    }
    write!(html, r#"</dl><div class="table-responsive"><table class="table align-middle">
        <caption class="visually-hidden">Detalle del documento</caption>
        <thead><tr><th>Concepto</th><th class="text-end">{columna_base}</th>
        <th class="text-end">{columna_tasa}</th><th class="text-end">Total</th></tr></thead><tbody>"#).unwrap();
    for l in &detalle.lineas {
        write!(html, r#"<tr><th scope="row">{}"#, escapar(&l.descripcion)).unwrap();
        if let Some(bodega) = &l.bodega {
            write!(
                html,
                r#"<small class="d-block text-body-secondary">Bodega: {}</small>"#,
                escapar(bodega)
            )
            .unwrap();
        }
        if let Some(tipo) = &l.tipo_retencion {
            write!(
                html,
                r#"<small class="d-block text-body-secondary">{} · {}</small>"#,
                escapar(&tipo.to_uppercase()),
                escapar(l.codigo_retencion.as_deref().unwrap_or_default())
            )
            .unwrap();
        }
        let (base, tasa) = if retencion {
            (
                l.base_retencion.map(importe).unwrap_or_default(),
                l.porcentaje_retencion.map(importe).unwrap_or_default(),
            )
        } else {
            (decimal(l.cantidad, 1000, 3), decimal(l.precio, 10000, 4))
        };
        write!(html, r#"</th><td class="text-end">{base}</td><td class="text-end">{tasa}</td><td class="text-end">{}</td></tr>"#, importe(l.total)).unwrap();
    }
    html.push_str("</tbody><tfoot>");
    if !retencion {
        pie(&mut html, "Subtotal", d.subtotal);
        pie(&mut html, "Impuesto", d.impuesto);
    }
    pie(
        &mut html,
        if retencion { "Total retenido" } else { "Total" },
        d.total,
    );
    write!(
        html,
        r#"</tfoot></table></div></div><div class="card-footer text-end">
        <a href="{ruta}" class="btn btn-outline-secondary" data-ajax-close>Cerrar</a></div></section></div></div>"#
    )
    .unwrap();
    html
}

fn pie(html: &mut String, titulo: &str, valor: u64) {
    write!(html, r#"<tr><th scope="row" colspan="3" class="text-end">{titulo}</th><td class="text-end">{}</td></tr>"#, importe(valor)).unwrap();
}

fn decimal(valor: u64, escala: u64, precision: usize) -> String {
    format!("{},{:0precision$}", valor / escala, valor % escala)
}
