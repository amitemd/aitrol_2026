use std::fmt::Write;

use crate::vista_acceso::escapar;

use super::dominio::{Detalle, Filtros, Pagina, Registro};

pub fn listado(registro: Registro, ruta: &str, filtros: &Filtros<'_>, pagina: &Pagina, puede_crear: bool) -> String {
    let titulo = registro.titulo();
    let q = escapar(filtros.q);
    let desde = escapar(filtros.desde.unwrap_or_default());
    let hasta = escapar(filtros.hasta.unwrap_or_default());
    let por_pagina = filtros.por_pagina;
    let total = pagina.total;
    let crear = match (registro, puede_crear) {
        (Registro::Compra, true) => r#"<a class="btn btn-primary ms-auto" href="/compras/documentos/crear"><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Nueva compra</a>"#,
        (Registro::Venta, true) => r#"<a class="btn btn-primary ms-auto" href="/ventas/documentos/crear"><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Nueva factura</a>"#,
        _ => "",
    };
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera">
      <div class="container-fluid d-flex gap-3 align-items-center"><span class="clientes-icono" aria-hidden="true"><i class="bi bi-receipt"></i></span>
      <h1 class="mb-0 fs-3 fw-semibold">{titulo}</h1>{crear}</div></div>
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

pub fn formulario_compra(hoy: &str, periodo: u16) -> String {
    let fecha = if hoy.get(..4).is_some_and(|anio| anio.parse() == Ok(periodo)) {
        hoy.to_owned()
    } else { format!("{periodo}-01-01") };
    let pagos: String = super::compra::PAGOS.iter().map(|(codigo, texto)|
        format!(r#"<option value="{codigo}">{}</option>"#, escapar(texto))).collect();
    format!(r#"<div class="app-content-header"><div class="container-fluid"><h1 class="fs-3 mb-0">Nueva compra</h1>
        <p class="text-body-secondary mb-0">Período {periodo} · USD</p></div></div>
        <div class="app-content"><div class="container-fluid">
        <form class="card" method="post" action="/compras/documentos" data-compra-nativa>
          <div class="card-body d-grid gap-3">
            <div class="alert alert-danger mb-0" role="alert" data-compra-error hidden></div>
            <div class="row g-3">
              <label class="col-md-8">Proveedor<select name="id_tercero" class="form-select mt-1" required data-select2-url="/compras/documentos/opciones/terceros" data-select2-min="0" data-select2-placeholder="Buscar proveedor"><option value=""></option></select></label>
              <label class="col-md-4">Fecha de emisión<input name="fecha" type="date" class="form-control mt-1" required min="{periodo}-01-01" max="{periodo}-12-31" value="{fecha}"></label>
            </div>
            <section class="ficha-bloque"><h2 class="h6">Datos del comprobante</h2>
              <label class="form-check mb-2"><input class="form-check-input" type="checkbox" data-compra-serie checked> <span class="form-check-label">Usar la serie de la factura del proveedor</span></label>
              <div class="row g-3" data-campos-serie>
                <label class="col-md-4">Establecimiento<input name="establecimiento" class="form-control mt-1" inputmode="numeric" maxlength="3" pattern="(?!000)[0-9]{{3}}" required></label>
                <label class="col-md-4">Punto de emisión<input name="punto_emision" class="form-control mt-1" inputmode="numeric" maxlength="3" pattern="(?!000)[0-9]{{3}}" required></label>
                <label class="col-md-4">Secuencial<input name="secuencial" class="form-control mt-1" inputmode="numeric" maxlength="9" pattern="(?!0+$)[0-9]{{1,9}}" required></label>
                <label class="col-12">Clave de acceso del proveedor<input name="clave_acceso" class="form-control mt-1" inputmode="numeric" maxlength="49" pattern="[0-9]{{49}}"></label>
              </div>
              <label data-campo-numero hidden>Número de comprobante<input name="numero" class="form-control mt-1" maxlength="60" required disabled></label>
            </section>
            <section class="ficha-bloque"><div class="d-flex justify-content-between align-items-center gap-2 mb-2">
              <h2 class="h6 mb-0">Productos y servicios</h2><button class="btn btn-sm btn-outline-primary" type="button" data-compra-agregar>Agregar línea</button></div>
              <p class="small text-body-secondary mb-2">La compra ingresará a la bodega principal cuando incluya productos inventariables. En comprobantes con serie, el IVA se toma del catálogo.</p>
              <div class="d-grid gap-2" data-compra-lineas></div>
              <template data-compra-plantilla><fieldset class="border rounded p-2 row g-2">
                <label class="col-md-6">Producto o servicio<select name="id_producto" class="form-select mt-1" data-select2-url="/compras/documentos/opciones/productos" data-select2-min="0" data-select2-placeholder="Buscar producto"><option value=""></option></select></label>
                <label class="col-md-6">Concepto<input name="descripcion" class="form-control mt-1" maxlength="255"></label>
                <label class="col-sm-3">Cantidad<input name="cantidad" class="form-control mt-1" type="number" step="0.001" min="0.001" max="1000000" value="1" required></label>
                <label class="col-sm-3">Precio unitario<input name="precio" class="form-control mt-1" type="number" step="0.0001" min="0.0001" max="100000" required></label>
                <label class="col-sm-2">Descuento USD<input name="descuento" class="form-control mt-1" type="number" step="0.01" min="0" value="0"></label>
                <label class="col-sm-2" data-compra-tasa>IVA (%)<input name="tasa" class="form-control mt-1" type="number" step="0.01" min="0" max="100" value="0"></label>
                <div class="col-sm-2 d-flex align-items-end"><button class="btn btn-outline-danger" type="button" data-compra-quitar>Quitar línea</button></div>
              </fieldset></template>
            </section>
            <div class="row g-3">
              <label class="col-md-8">Forma de pago<select name="forma_pago" class="form-select mt-1" required><option value="">Seleccionar</option>{pagos}</select></label>
              <label class="col-md-4">Días de crédito<input name="plazo_dias" type="number" class="form-control mt-1" min="0" max="3650" value="0"></label>
              <label class="col-12">Observación<textarea name="observacion" class="form-control mt-1" maxlength="500" rows="2"></textarea></label>
            </div>
          </div>
          <div class="card-footer d-flex justify-content-end gap-2"><a href="/compras/documentos" class="btn btn-outline-secondary">Cancelar</a>
            <button type="submit" class="btn btn-primary">Registrar compra</button></div>
        </form></div></div>"#)
}

pub fn formulario_venta(hoy: &str, periodo: u16, bodegas: &[(u64, String)]) -> String {
    let fecha = if hoy.starts_with(&periodo.to_string()) { hoy.to_owned() } else { format!("{periodo}-12-31") };
    let pagos: String = super::compra::PAGOS.iter().map(|(codigo, texto)|
        format!(r#"<option value="{codigo}">{}</option>"#, escapar(texto))).collect();
    let bodegas: String = bodegas.iter().map(|(id, nombre)|
        format!(r#"<option value="{id}">{}</option>"#, escapar(nombre))).collect();
    let tarifas: String = super::venta::TARIFAS.iter().map(|(codigo, tasa)| {
        let etiqueta = match codigo {
            6 => "No objeto de IVA".into(),
            7 => "Exento de IVA".into(),
            _ => format!("{tasa} %"),
        };
        format!(r#"<option value="{codigo}">{etiqueta}</option>"#)
    }).collect();
    format!(r#"<div class="app-content-header"><div class="container-fluid">
        <a class="text-decoration-none" href="/ventas/documentos"><i class="bi bi-arrow-left" aria-hidden="true"></i> Lista de ventas</a>
        <h1 class="fs-3 mb-0 mt-2">Nueva factura</h1>
        <p class="text-body-secondary mb-0">Período {periodo} · USD</p></div></div>
        <div class="app-content"><div class="container-fluid">
        <form class="card" method="post" action="/ventas/documentos" data-venta-nativa>
          <div class="card-body d-grid gap-3">
            <div class="alert alert-danger mb-0" role="alert" data-compra-error hidden></div>
            <section class="ficha-bloque"><h2 class="h6">Cliente y comprobante</h2><div class="row g-3">
              <label class="col-md-8">Cliente<select name="id_tercero" class="form-select mt-1" required
                data-select2-url="/ventas/documentos/opciones/terceros" data-select2-min="0" data-select2-placeholder="Buscar cliente"><option value=""></option></select></label>
              <label class="col-md-4">Fecha de emisión<input name="fecha" type="date" class="form-control mt-1" required min="{periodo}-01-01" max="{fecha}" value="{fecha}"></label>
            </div></section>
            <section class="ficha-bloque"><div class="d-flex justify-content-between align-items-center gap-2 mb-2">
              <h2 class="h6 mb-0">Productos y servicios</h2><button class="btn btn-sm btn-outline-primary" type="button" data-compra-agregar>Agregar línea</button></div>
              <p class="small text-body-secondary mb-2">Elige la bodega para cada producto inventariable. Indica el IVA para los conceptos manuales.</p>
              <div class="d-grid gap-2" data-compra-lineas></div>
              <template data-compra-plantilla><fieldset class="border rounded p-2 row g-2">
                <label class="col-lg-4">Producto o servicio<select name="id_producto" class="form-select mt-1"
                  data-select2-url="/ventas/documentos/opciones/productos" data-select2-min="0" data-select2-placeholder="Buscar producto"><option value=""></option></select></label>
                <label class="col-lg-4">Concepto<input name="descripcion" class="form-control mt-1" maxlength="255"></label>
                <label class="col-lg-4" data-venta-bodega>Bodega<select name="id_bodega" class="form-select mt-1"><option value="">Seleccionar</option>{bodegas}</select></label>
                <label class="col-sm-3">Cantidad<input name="cantidad" class="form-control mt-1" type="number" step="0.001" min="0.001" max="1000000" value="1" required></label>
                <label class="col-sm-3">Precio unitario<input name="precio" class="form-control mt-1" type="number" step="0.0001" min="0.0001" max="100000" required></label>
                <label class="col-sm-2">Descuento USD<input name="descuento" class="form-control mt-1" type="number" step="0.01" min="0" value="0"></label>
                <label class="col-sm-2" data-venta-iva>IVA<select name="iva_codigo" class="form-select mt-1" required><option value="">Seleccionar</option>{tarifas}</select></label>
                <div class="col-sm-2 d-flex align-items-end"><button class="btn btn-outline-danger" type="button" data-compra-quitar>Quitar línea</button></div>
              </fieldset></template>
            </section>
            <section class="ficha-bloque"><h2 class="h6">Pago e información adicional</h2><div class="row g-3">
              <label class="col-md-8">Forma de pago<select name="forma_pago" class="form-select mt-1" required><option value="">Seleccionar</option>{pagos}</select></label>
              <label class="col-md-4">Días de crédito<input name="plazo_dias" type="number" class="form-control mt-1" min="0" max="3650" value="0"></label>
              <label class="col-12">Observación<textarea name="observacion" class="form-control mt-1" maxlength="500" rows="2"></textarea></label>
              <label class="col-12"><input class="form-check-input" type="checkbox" name="aplicar_propina" value="1"> Aplicar propina (10 %)</label>
            </div></section>
          </div>
          <div class="card-footer d-flex justify-content-end gap-2"><a href="/ventas/documentos" class="btn btn-outline-secondary">Cancelar</a>
            <button type="submit" class="btn btn-primary">Registrar factura</button></div>
        </form></div></div>"#)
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
    let asiento = detalle.numero_asiento.map(|numero| numero.to_string());
    for (nombre, valor) in [
        ("Número", Some(d.numero.as_str())),
        ("Fecha", Some(d.fecha.as_str())),
        (tercero, Some(d.tercero.as_str())),
        ("Documento de origen", detalle.origen.as_deref()),
        ("Estado", Some(estado)),
        ("Clave de acceso", detalle.clave_acceso.as_deref()),
        ("Ambiente SRI", detalle.ambiente),
        ("Estado SRI", detalle.estado_sri.as_deref()),
        ("Asiento contable", asiento.as_deref()),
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
