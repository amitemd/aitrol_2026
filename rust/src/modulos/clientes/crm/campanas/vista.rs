use super::*;

pub(super) fn cabecera(titulo: &str) -> String {
    format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}"><i class="bi bi-arrow-left"></i> CRM y oportunidades</a><h1>{}</h1><p>Seguimiento comercial · Sucursal activa</p></div><a href="{RUTA}/agenda" class="btn btn-outline-primary"><i class="bi bi-calendar-check"></i> Agenda</a></header>"#,
        e(titulo)
    )
}
fn tipo(clave: &str) -> &'static str {
    TIPOS
        .iter()
        .find(|t| t.0 == clave)
        .map_or("Actividad", |t| t.1)
}
fn fase(clave: &str) -> &'static str {
    etapa(clave).map_or("Sin etapa", |t| t.1)
}
fn opciones(html: &mut String, clave: &str, etiqueta: &str, actual: &str) {
    write!(
        html,
        r#"<option value="{}"{}>{}</option>"#,
        e(clave),
        seleccion(clave, actual),
        e(etiqueta)
    )
    .unwrap();
}

pub(super) fn programacion(
    html: &mut String,
    s: &Segmento,
    usuarios: &[(u64, String)],
    destinos: &[Destino],
    hoy: &str,
    clave: &str,
    previa: &str,
) {
    html.push_str(r#"<section class="factura-seccion mb-3"><h2><i class="bi bi-people"></i> Seleccionar oportunidades</h2>
    <p class="text-body-secondary">Solo se incluyen oportunidades abiertas, con responsable activo y sin tareas pendientes. Cada actividad se asigna al responsable de la oportunidad.</p>
    <form method="get" class="row g-2 align-items-end"><div class="col-sm-6 col-xl-2"><label class="form-label" for="fase">Etapa</label><select id="fase" name="etapa" class="form-select"><option value="">Todas las abiertas</option>"#);
    for &(k, n, _) in ETAPAS {
        if !cerrada(k) {
            opciones(html, k, n, s.etapa)
        }
    }
    html.push_str(r#"</select></div><div class="col-sm-6 col-xl-2"><label class="form-label" for="origen">Origen</label><select id="origen" name="origen" class="form-select"><option value="">Todos</option>"#);
    for &(k, n) in ORIGENES {
        opciones(html, k, n, s.origen)
    }
    html.push_str(r#"</select></div><div class="col-sm-6 col-xl-3"><label class="form-label" for="responsable">Responsable</label><select id="responsable" name="id_responsable" class="form-select"><option value="">Todos</option>"#);
    for (id, nombre) in usuarios {
        opciones(html, &id.to_string(), nombre, &s.responsable.to_string());
    }
    write!(html,r#"</select></div><div class="col-sm-6 col-xl-3"><label class="form-label" for="hasta">Cierre previsto hasta</label><input id="hasta" name="hasta" type="date" class="form-control" value="{}"></div><div class="col-xl-2"><button class="btn btn-outline-primary w-100"><i class="bi bi-funnel"></i> Vista previa</button></div></form></section>"#,s.hasta.unwrap_or("")).unwrap();
    if destinos.is_empty() {
        html.push_str(r#"<div class="alert alert-info">No hay oportunidades disponibles con estos filtros.</div>"#);
        return;
    }
    if destinos.len() > MAXIMO {
        html.push_str(r#"<div class="alert alert-warning">La selección supera 100 oportunidades. Filtra por etapa, origen, responsable o fecha.</div>"#);
        return;
    }
    let importe = destinos.iter().map(|d| d.4).sum::<u64>();
    write!(html,r#"<div class="factura-distribucion mb-3"><section class="factura-seccion"><div class="factura-seccion-barra"><h2>Vista previa <span class="badge text-bg-light">{}</span></h2><span>Valor estimado · USD {}</span></div>
        <div class="table-responsive"><table class="table align-middle table-hover"><thead><tr><th>Oportunidad</th><th>Responsable</th><th>Etapa</th><th class="text-end">USD</th></tr></thead><tbody>"#,destinos.len(),dinero(importe)).unwrap();
    for (id, titulo, r, f, valor, _) in destinos {
        write!(html,r#"<tr><td><a href="{RUTA}/{id}">{}</a></td><td>{}</td><td>{}</td><td class="text-end">{}</td></tr>"#,e(titulo),e(r),fase(f),dinero(*valor)).unwrap()
    }
    write!(html,r#"</tbody></table></div></section><aside class="factura-resumen"><section class="factura-seccion">
        <h2><i class="bi bi-megaphone"></i> Programar campaña</h2><form method="post" action="{URL}" class="d-grid gap-2">
        <input type="hidden" name="clave_operacion" value="{clave}"><input type="hidden" name="vista_previa" value="{previa}">
        <input type="hidden" name="etapa" value="{}"><input type="hidden" name="origen" value="{}"><input type="hidden" name="hasta" value="{}"><input type="hidden" name="id_responsable" value="{}">
        <label class="form-label">Nombre<input class="form-control" name="nombre" maxlength="100" required></label>
        <label class="form-label">Actividad<select name="tipo" class="form-select">"#,e(s.etapa),e(s.origen),s.hasta.unwrap_or(""),if s.responsable==0{String::new()}else{s.responsable.to_string()}).unwrap();
    for &(k, n) in TIPOS {
        opciones(html, k, n, "llamada")
    }
    write!(html,r#"</select></label><label class="form-label">Fecha<input class="form-control" name="fecha" type="date" value="{hoy}" min="{hoy}" required></label>
        <label class="form-label">Instrucciones<textarea class="form-control" name="descripcion" rows="3" maxlength="250" required></textarea></label>
        <small class="text-body-secondary">Se crearán tareas internas para la lista de la vista previa. No se enviarán mensajes a los clientes.</small>
        <button class="btn btn-primary"><i class="bi bi-calendar-plus"></i> Programar seguimiento ({})</button></form></section></aside></div>"#,destinos.len()).unwrap()
}

pub(super) fn historial(html: &mut String, filas: &[ResumenCampana], pagina: u64, siguiente: bool) {
    html.push_str(r#"<section class="factura-seccion"><h2>Campañas de la sucursal</h2><div class="table-responsive"><table class="table align-middle table-hover"><thead><tr><th>Campaña</th><th>Actividad</th><th>Fecha</th><th>Completadas</th><th>Ganadas</th><th>Perdidas</th></tr></thead><tbody>"#);
    for (id, n, fecha, t, total, hechas, ganadas, perdidas) in filas {
        write!(html,r#"<tr><td><a href="{URL}/{}">{}</a></td><td>{}</td><td>{}</td><td>{hechas} / {total}</td><td>{ganadas}</td><td>{perdidas}</td></tr>"#,e(id),e(n),tipo(t),e(fecha)).unwrap()
    }
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="6" class="text-center text-body-secondary py-4">Todavía no hay campañas en esta sucursal.</td></tr>"#)
    }
    html.push_str("</tbody></table></div>");
    if pagina > 1 {
        write!(
            html,
            r#"<a class="btn btn-sm btn-outline-secondary" href="{URL}?page={}">Anterior</a>"#,
            pagina - 1
        )
        .unwrap()
    }
    if siguiente {
        write!(
            html,
            r#"<a class="btn btn-sm btn-outline-secondary" href="{URL}?page={}">Siguiente</a>"#,
            pagina + 1
        )
        .unwrap()
    }
    html.push_str("</section></div></main>");
}

pub(super) fn detalle(nombre: &str, autor: &str, filas: &[Miembro]) -> String {
    let mut html = cabecera(nombre);
    let total = filas.len();
    let realizadas = filas.iter().filter(|m| m.7).count();
    let ganadas = filas.iter().filter(|m| m.3 == "ganada").count();
    write!(html,r#"<section class="factura-seccion"><a href="{URL}">Todas las campañas</a><h2 class="mt-3">Seguimiento de la campaña</h2>
        <p>Creada por {} · {realizadas} de {total} actividades completadas · {ganadas} oportunidades ganadas</p>"#,e(autor)).unwrap();
    if let Some(f) = filas.first() {
        write!(
            html,
            r#"<div class="alert alert-light border"><strong>{} · {}</strong><div>{}</div></div>"#,
            tipo(&f.8),
            e(&f.5),
            e(&f.4)
        )
        .unwrap()
    }
    html.push_str(r#"<div class="table-responsive"><table class="table align-middle"><thead><tr><th>Oportunidad</th><th>Responsable</th><th>Etapa actual</th><th>Actividad</th><th>Resultado</th></tr></thead><tbody>"#);
    for (id, t, r, f, _, _, resultado, hecha, _) in filas {
        let estado = if *hecha {
            "Completada"
        } else if cerrada(f) {
            "Oportunidad cerrada"
        } else {
            "Pendiente"
        };
        write!(html,r#"<tr><td><a href="{RUTA}/{id}">{}</a></td><td>{}</td><td>{}</td><td>{estado}</td><td>{}</td></tr>"#,e(t),e(r),fase(f),e(resultado.as_deref().unwrap_or("—"))).unwrap();
    }
    html.push_str("</tbody></table></div></section></div></main>");
    html
}
