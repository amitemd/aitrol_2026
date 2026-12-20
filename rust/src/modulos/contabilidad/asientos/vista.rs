use std::{collections::HashMap, fmt::Write};

use serde_json::Value;

use super::{
    super::balance::decimal, Asiento, FLUJOS, FilaPartida, PATRIMONIO, RUTA_ASIENTOS, entero,
};
use crate::{modulos::panel::presentacion::cabecera_listado, vista_acceso::escapar as e};

pub(super) fn listado(
    filas: &[Asiento],
    q: &str,
    pagina: u64,
    limite: u64,
    periodo: u16,
    crear: bool,
    apertura: bool,
) -> String {
    let mut alta = if crear {
        format!(r#"<a href="{RUTA_ASIENTOS}/crear" class="btn btn-primary"><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Nuevo asiento</a>"#)
    } else {
        String::new()
    };
    if apertura {
        alta=format!(r#"<div class="d-flex flex-wrap gap-2"><a class="btn btn-outline-primary" href="/contabilidad/saldos-iniciales"><i class="bi bi-journal-plus me-1"></i>Saldos iniciales</a>{alta}</div>"#);
    }
    let mut html = cabecera_listado("Asientos contables", &format!("Período {periodo} · USD"), "bi-journal-text", &alta);
    write!(html,r#"<section class="card clientes-directorio">
        <div class="card-header bg-body p-3 d-flex flex-wrap gap-3 align-items-center justify-content-between">
        <form action="{RUTA_ASIENTOS}" method="get" class="input-group clientes-busqueda" role="search">
        <span class="input-group-text bg-body-tertiary"><i class="bi bi-search" aria-hidden="true"></i></span>
        <input name="q" maxlength="120" type="search" class="form-control" aria-label="Buscar asientos" placeholder="Buscar por concepto o referencia" value="{}">
        <button class="btn btn-outline-primary">Buscar</button></form>
        <nav class="d-flex flex-wrap gap-2" aria-label="Reportes contables">
        <a class="btn btn-sm btn-outline-secondary" href="/contabilidad/reportes/estado-resultados">Estado de resultados</a>
        <a class="btn btn-sm btn-outline-secondary" href="/contabilidad/reportes/balance-comprobacion">Balance de comprobación</a>
        <a class="btn btn-sm btn-outline-secondary" href="/contabilidad/reportes/balance-financiero">Estado de situación financiera</a></nav></div>
        <div class="table-responsive" tabindex="0" role="region" aria-label="Asientos contables">
        <table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr>
        <th scope="col" class="ps-3">Fecha</th><th scope="col">Asiento</th><th scope="col">Concepto</th><th scope="col">Referencia</th>
        <th scope="col" class="text-end text-nowrap">Importe (USD)</th><th scope="col" class="text-end pe-3">Acciones</th></tr></thead><tbody>"#,e(q)).unwrap();
    for asiento in filas.iter().take(limite as usize) {
        let estado = if asiento.reversa_de.is_some() {
            "Reversión"
        } else if asiento.reversion.is_some() {
            "Revertido"
        } else {
            ""
        };
        write!(html,r#"<tr><td class="ps-3 text-nowrap">{}</td><th scope="row">{}</th><td>{} <small class="text-body-secondary">{estado}</small></td>
            <td>{}</td><td class="text-end text-nowrap clientes-identificacion">{}</td><td class="text-end pe-3"><a class="btn btn-sm btn-outline-secondary" href="{RUTA_ASIENTOS}/{}">Ver</a></td></tr>"#,
            e(&asiento.fecha),asiento.numero,e(&asiento.concepto),e(asiento.referencia.as_deref().unwrap_or("—")),
            decimal(i128::from(asiento.total)),asiento.id).unwrap();
    }
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="6" class="clientes-vacio text-center text-body-secondary">No hay asientos para este período.</td></tr>"#);
    }
    html.push_str("</tbody></table></div>");
    if pagina > 1 || filas.len() > limite as usize {
        write!(html,r#"<form action="{RUTA_ASIENTOS}" method="get" class="card-footer d-flex flex-wrap gap-2 align-items-center">
            <input type="hidden" name="q" value="{}"><input type="hidden" name="per_page" value="{limite}">"#,e(q)).unwrap();
        if pagina > 1 {
            write!(html,r#"<button name="page" value="{}" class="btn btn-outline-secondary">Anterior</button>"#,pagina-1).unwrap();
        }
        write!(html, "<span>Página {pagina}</span>").unwrap();
        if filas.len() > limite as usize && pagina < 100_000 {
            write!(html,r#"<button name="page" value="{}" class="btn btn-outline-secondary">Siguiente</button>"#,pagina+1).unwrap();
        }
        html.push_str("</form>");
    }
    html.push_str("</section>");
    html
}

fn etiqueta<'a>(opciones: &'static [(&str, &str)], codigo: &'a str) -> &'a str {
    opciones
        .iter()
        .find(|(valor, _)| *valor == codigo)
        .map_or(codigo, |(_, nombre)| *nombre)
}

pub(super) fn detalle(asiento: &Asiento, partidas: &[FilaPartida], revertir: bool) -> String {
    let mut html = format!(
        r#"<section class="card" data-ajax-form><h1 class="card-header h5">Asiento {}</h1><div class="card-body"><dl class="row">"#,
        asiento.numero
    );
    for (etiqueta, valor) in [
        ("Fecha", asiento.fecha.as_str()),
        ("Concepto", &asiento.concepto),
        ("Referencia", asiento.referencia.as_deref().unwrap_or("—")),
        ("Período", &asiento.periodo),
        (
            "Actividad de efectivo",
            etiqueta(FLUJOS, asiento.flujo.as_deref().unwrap_or("—")),
        ),
        ("Origen", asiento.origen.as_deref().unwrap_or("Manual")),
    ] {
        write!(
            html,
            r#"<dt class="col-sm-4">{etiqueta}</dt><dd class="col-sm-8 text-break">{}</dd>"#,
            e(valor)
        )
        .unwrap();
    }
    if let Some(id) = asiento.origen_id {
        write!(
            html,
            r#"<dt class="col-sm-4">Operación de origen</dt><dd class="col-sm-8">{id}</dd>"#
        )
        .unwrap();
    }
    for (label, id) in [
        ("Asiento original", asiento.reversa_de),
        ("Asiento de reversión", asiento.reversion),
    ] {
        if let Some(id) = id {
            write!(html,r#"<dt class="col-sm-4">{label}</dt><dd class="col-sm-8"><a href="{RUTA_ASIENTOS}/{id}">Ver asiento</a></dd>"#).unwrap();
        }
    }
    html.push_str(r#"</dl><div class="table-responsive"><table class="table table-sm align-middle"><caption class="visually-hidden">Partidas contables</caption>
        <thead><tr><th>Cuenta</th><th>Centro de costos</th><th>Detalle</th><th>Movimiento de patrimonio</th>
        <th class="text-end">Debe</th><th class="text-end">Haber</th></tr></thead><tbody>"#);
    for (_, debe, haber, detalle, patrimonio, _, codigo, cuenta, centro) in partidas {
        write!(html,r#"<tr><th scope="row">{} · {}</th><td>{}</td><td class="text-break">{}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,
            e(codigo),e(cuenta),e(centro.as_deref().unwrap_or("—")),e(detalle.as_deref().unwrap_or("—")),
            e(etiqueta(PATRIMONIO,patrimonio.as_deref().unwrap_or("—"))),decimal(i128::from(*debe)),decimal(i128::from(*haber))).unwrap();
    }
    let total = decimal(i128::from(asiento.total));
    write!(html,r#"</tbody><tfoot><tr><th scope="row" class="text-end" colspan="4">Total USD</th>
        <td class="text-end">{total}</td><td class="text-end">{total}</td></tr></tfoot></table></div></div>
        <div class="card-footer d-flex flex-wrap justify-content-end gap-2"><a href="{RUTA_ASIENTOS}" class="btn btn-outline-secondary">Volver</a>"#).unwrap();
    if revertir {
        write!(html,r#"<a href="{RUTA_ASIENTOS}/{}/revertir" class="btn btn-outline-danger">Revertir asiento</a>"#,asiento.id).unwrap();
    }
    html.push_str("</div></section>");
    html
}

fn valor(datos: &Value, campo: &str) -> String {
    match &datos[campo] {
        Value::String(valor) => e(valor),
        Value::Number(valor) => valor.to_string(),
        _ => String::new(),
    }
}

fn aviso(html: &mut String, error: Option<&str>) {
    if let Some(error) = error {
        write!(
            html,
            r#"<p class="alert alert-danger" role="alert">{}</p>"#,
            e(error)
        )
        .unwrap();
    }
}

fn selector(html: &mut String, opciones: &[(&str, &str)], seleccionado: &str) {
    for (valor, nombre) in opciones {
        let activo = if *valor == seleccionado {
            " selected"
        } else {
            ""
        };
        write!(html, r#"<option value="{valor}"{activo}>{nombre}</option>"#).unwrap();
    }
}

pub(super) fn nuevo(
    datos: &Value,
    centros: &[(u64, String)],
    cuentas: &HashMap<u64, String>,
    error: Option<&str>,
) -> String {
    let mut html = format!(
        r#"<form method="post" action="{RUTA_ASIENTOS}" class="card" data-comercial-documento data-min-lineas="2">
        <h1 class="card-header h5">Nuevo asiento</h1><div class="card-body">"#
    );
    aviso(&mut html, error);
    write!(html,r#"<input type="hidden" name="clave_operacion" value="{}"><div class="row g-3">
        <label class="col-sm-6">Fecha<input type="date" name="fecha" class="form-control" value="{}" required></label>
        <label class="col-sm-6">Actividad de efectivo<select class="form-select" name="flujo">
        <option value="">Sin movimiento de efectivo</option>"#,valor(datos,"clave_operacion"),valor(datos,"fecha")).unwrap();
    selector(&mut html, FLUJOS, &valor(datos, "flujo"));
    write!(html,r#"</select></label><label class="col-sm-7">Concepto<input name="concepto" class="form-control" value="{}" maxlength="250" required autofocus></label>
        <label class="col-sm-5">Referencia<input name="referencia" class="form-control" value="{}" maxlength="120"></label></div>
        <section class="mt-3"><div class="d-flex flex-wrap align-items-center justify-content-between gap-2 mb-2"><h2 class="h6 mb-0">Partidas en USD</h2>
        <button class="btn btn-sm btn-outline-primary" type="button" data-comercial-agregar><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Agregar partida</button></div>
        <div class="d-grid gap-2" data-comercial-lineas>"#,valor(datos,"concepto"),valor(datos,"referencia")).unwrap();
    let filas = datos["lineas"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    for (indice, dato) in filas.iter().take(100).enumerate() {
        linea(&mut html, &indice.to_string(), dato, centros, cuentas);
    }
    for indice in filas.len()..2 {
        linea(
            &mut html,
            &indice.to_string(),
            &Value::Null,
            centros,
            cuentas,
        );
    }
    html.push_str("</div><template data-comercial-plantilla>");
    linea(&mut html, "__INDICE__", &Value::Null, centros, cuentas);
    write!(html,r#"</template></section></div><div class="card-footer d-flex gap-2 justify-content-end">
        <a href="{RUTA_ASIENTOS}" class="btn btn-outline-secondary">Cancelar</a><button class="btn btn-primary">Guardar</button></div></form>"#).unwrap();
    html
}

fn linea(
    html: &mut String,
    indice: &str,
    fila: &Value,
    centros: &[(u64, String)],
    cuentas: &HashMap<u64, String>,
) {
    write!(html,r#"<fieldset class="rounded border p-3" data-comercial-linea>
        <legend class="visually-hidden">Partida contable</legend><div class="row g-2">
        <label class="col-sm-6">Cuenta auxiliar<select name="lineas[{indice}][id_cuenta]" class="form-select"
        data-select2-min="0" data-select2-placeholder="Buscar por código o nombre" data-select2-url="{RUTA_ASIENTOS}/opciones/cuentas" required>
        <option value="">Seleccionar</option>"#).unwrap();
    if let Some(id) = entero(&fila["id_cuenta"]) {
        if let Some(texto) = cuentas.get(&id) {
            write!(
                html,
                r#"<option value="{id}" selected>{}</option>"#,
                e(texto)
            )
            .unwrap();
        }
    }
    html.push_str("</select></label>");
    for (campo, nombre) in [("debe", "Debe"), ("haber", "Haber")] {
        write!(html,r#"<label class="col-6 col-sm-3">{nombre}<input type="number" step="0.01" min="0" max="1000000000" class="form-control"
            name="lineas[{indice}][{campo}]" value="{}"></label>"#,valor(fila,campo)).unwrap();
    }
    write!(html,r#"<label class="col-sm">Detalle<input class="form-control" maxlength="250" name="lineas[{indice}][detalle]" value="{}"></label>
        <label class="col-sm">Centro de costos<select class="form-select" name="lineas[{indice}][id_centro_costo]"><option value="">Sin centro asignado</option>"#,valor(fila,"detalle")).unwrap();
    for (id, texto) in centros {
        let seleccionado = if entero(&fila["id_centro_costo"]) == Some(*id) {
            " selected"
        } else {
            ""
        };
        write!(
            html,
            r#"<option value="{id}"{seleccionado}>{}</option>"#,
            e(texto)
        )
        .unwrap();
    }
    write!(html,r#"</select></label><label class="col-sm">Movimiento de patrimonio
        <select class="form-select" name="lineas[{indice}][movimiento_patrimonio]"><option value="">Sin clasificar</option>"#).unwrap();
    selector(html, PATRIMONIO, &valor(fila, "movimiento_patrimonio"));
    html.push_str(r#"</select></label><div class="col-auto align-self-end"><button type="button" class="btn btn-outline-danger" data-comercial-quitar aria-label="Quitar partida"><i class="bi bi-trash3" aria-hidden="true"></i></button></div></div></fieldset>"#);
}

pub(super) fn reversion(
    asiento: &Asiento,
    hoy: &str,
    datos: &Value,
    error: Option<&str>,
) -> String {
    let id = asiento.id;
    let mut html = format!(
        r#"<form method="post" action="{RUTA_ASIENTOS}/{id}/revertir" class="card">
        <h1 class="card-header h5">Revertir asiento</h1><div class="card-body">"#
    );
    aviso(&mut html, error);
    write!(html,r#"<p>Asiento {} · {}</p><div class="row g-3">
        <label class="col-md-4">Fecha de reversión<input class="form-control" type="date" name="fecha" value="{}" min="{}" max="{}" required></label>
        <label class="col-12">Motivo<textarea class="form-control" name="motivo" maxlength="250" rows="3" required>{}</textarea></label>
        </div></div><div class="card-footer d-flex justify-content-end gap-2">
        <a class="btn btn-outline-secondary" href="{RUTA_ASIENTOS}/{id}">Cancelar</a><button class="btn btn-danger">Confirmar reversión</button></div></form>"#,
        asiento.numero,e(&asiento.concepto),e(datos["fecha"].as_str().unwrap_or(hoy)),e(&asiento.fecha),e(hoy),valor(datos,"motivo")).unwrap();
    html
}
