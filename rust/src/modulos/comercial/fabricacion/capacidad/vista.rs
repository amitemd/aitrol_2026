use std::fmt::Write;

use crate::{modulos::panel::presentacion::cabecera_listado, vista_acceso::escapar as e};

use super::{CAPACIDAD, CENTROS, Centro, Excepcion, FilaAgenda, RUTA, hora};

fn enlace(ruta: &str, icono: &str, texto: &str, primario: bool) -> String {
    format!(
        r#"<a href="{ruta}" class="btn {}" aria-label="{texto}" title="{texto}"><i class="bi {icono}"></i><span class="d-none d-md-inline"> {texto}</span></a>"#,
        if primario {
            "btn-primary"
        } else {
            "btn-outline-primary"
        }
    )
}

const CONTENEDOR: &str = r#"<div class="app-content py-3"><div class="container-fluid">"#;
const DIAS: [&str; 7] = [
    "Lunes",
    "Martes",
    "Miércoles",
    "Jueves",
    "Viernes",
    "Sábado",
    "Domingo",
];

fn duracion(minutos: u64) -> String {
    format!("{} h {:02} min", minutos / 60, minutos % 60)
}

pub(super) fn centros(filas: &[Centro], q: &str, escribir: bool) -> String {
    let mut acciones = enlace(CAPACIDAD, "bi-calendar-week", "Capacidad", false);
    if escribir {
        acciones.push_str(&enlace(
            &format!("{CENTROS}/crear"),
            "bi-plus-lg",
            "Nuevo centro",
            true,
        ));
    }
    let mut html = cabecera_listado(
        "Centros de trabajo",
        "Fabricación · Recursos productivos",
        "bi-gear",
        &acciones,
    );
    html.push_str(CONTENEDOR);
    write!(html,r#"<section class="card clientes-directorio"><form method="get" class="d-flex align-items-end gap-2 flex-wrap p-3 border-bottom"><input class="form-control" style="max-width:520px" name="q" maxlength="120" value="{}" placeholder="Código o centro" aria-label="Buscar centro"><button class="btn btn-outline-primary">Buscar</button></form><div class="small text-body-secondary px-3 py-2 border-bottom">{} centros</div><div class="table-responsive clientes-tabla-scroll"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Código</th><th>Centro de trabajo</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#,e(q),filas.len()).unwrap();
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="4" class="text-center py-5"><i class="bi bi-gear fs-3 text-primary"></i><p class="fw-semibold mt-2">Todavía no hay centros de trabajo</p></td></tr>"#);
    }
    for (id, codigo, nombre, activo) in filas {
        write!(html,r#"<tr><td>{}</td><td><a href="{CENTROS}/{id}">{}</a></td><td><span class="badge text-bg-{}">{}</span></td><td class="text-end"><a class="btn btn-sm btn-outline-primary" href="{CENTROS}/{id}" title="Ver centro" aria-label="Ver centro"><i class="bi bi-eye"></i></a></td></tr>"#,e(codigo),e(nombre),if *activo{"success"}else{"secondary"},if *activo{"Activo"}else{"Inactivo"}).unwrap();
    }
    html.push_str("</tbody></table></div></section></div></div>");
    html
}

pub(super) fn formulario(
    centro: Option<&Centro>,
    dias: &[(u64, u64, u64)],
    excepciones: &[Excepcion],
    reservas: &[(String, u64, u64, u64)],
    editar: bool,
) -> String {
    let (id, codigo, nombre, activo) = centro.map_or((None, "", "", true), |(id, c, n, a)| {
        (Some(*id), c.as_str(), n.as_str(), *a)
    });
    let titulo = if id.is_some() {
        "Centro de trabajo"
    } else {
        "Nuevo centro de trabajo"
    };
    let acciones = enlace(CENTROS, "bi-arrow-left", "Centros", false)
        + &enlace(CAPACIDAD, "bi-calendar-week", "Capacidad", false);
    let mut html = cabecera_listado(
        titulo,
        "Fabricación · Recurso y horario de trabajo",
        "bi-gear",
        &acciones,
    );
    html.push_str(CONTENEDOR);
    let accion = id.map_or(CENTROS.to_owned(), |id| format!("{CENTROS}/{id}"));
    let destino = if id.is_some() {
        accion.as_str()
    } else {
        CENTROS
    };
    let deshabilitado = if editar { "" } else { "disabled" };
    write!(html,r#"<link rel="stylesheet" href="/factura-venta.css"><div class="row g-3"><div class="col-lg-8"><section class="factura-seccion mb-3"><h2><i class="bi bi-gear"></i> Datos del centro</h2><form method="post" action="{accion}" data-ajax-action data-ajax-urlencoded data-ajax-destino="{destino}"><div class="row g-3"><div class="col-md-4"><label class="form-label" for="centro-codigo">Código</label><input id="centro-codigo" class="form-control" name="codigo" maxlength="40" value="{}" required {deshabilitado}></div><div class="col-md-8"><label class="form-label" for="centro-nombre">Nombre</label><input id="centro-nombre" class="form-control" name="nombre" maxlength="120" value="{}" required {deshabilitado}></div><div class="col-12"><div class="form-check form-switch"><input id="centro-activo" class="form-check-input" type="checkbox" name="activo" value="1" {} {deshabilitado}><label for="centro-activo" class="form-check-label">Activo</label></div></div></div>"#,e(codigo),e(nombre),if activo{"checked"}else{""}).unwrap();
    if editar {
        html.push_str(r#"<button class="btn btn-primary mt-3" type="submit"><i class="bi bi-check2"></i> Guardar centro</button>"#);
    }
    html.push_str("</form></section>");
    if let Some(id) = id {
        write!(html,r#"<section class="factura-seccion mb-3"><h2><i class="bi bi-calendar-week"></i> Calendario de esta sucursal</h2><p class="small text-body-secondary">Deja las horas vacías para cerrar el día. El fin a las 00:00 representa la medianoche siguiente.</p><form method="post" action="{CENTROS}/{id}/calendario" data-ajax-action data-ajax-urlencoded data-ajax-destino="{CENTROS}/{id}"><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Día</th><th>Inicio</th><th>Fin</th><th class="text-end">Capacidad</th></tr></thead><tbody>"#).unwrap();
        for (i, nombre) in DIAS.iter().enumerate() {
            let dia = (i + 1) as u64;
            let jornada = dias.iter().find(|(d, _, _)| *d == dia);
            let (inicio, fin, capacidad) = jornada.map_or(
                (String::new(), String::new(), "Cerrado".to_owned()),
                |(_, a, b)| (hora(*a), hora(*b), duracion(b - a)),
            );
            write!(html,r#"<tr><th>{nombre}</th><td><input class="form-control" type="time" name="inicio_{dia}" value="{inicio}" aria-label="Inicio {nombre}" {deshabilitado}></td><td><input class="form-control" type="time" name="fin_{dia}" value="{fin}" aria-label="Fin {nombre}" {deshabilitado}></td><td class="text-end">{capacidad}</td></tr>"#).unwrap();
        }
        html.push_str("</tbody></table></div>");
        if editar {
            html.push_str(r#"<button class="btn btn-primary" type="submit"><i class="bi bi-check2"></i> Guardar calendario</button>"#);
        }
        html.push_str("</form></section>");
        write!(html,r#"<section class="factura-seccion"><h2><i class="bi bi-calendar-event"></i> Excepciones del calendario</h2>"#).unwrap();
        if editar {
            write!(html,r#"<form method="post" action="{CENTROS}/{id}/excepciones" data-ajax-action data-ajax-urlencoded data-ajax-destino="{CENTROS}/{id}"><div class="row g-3"><div class="col-md-4"><label for="excepcion-fecha" class="form-label">Fecha</label><input id="excepcion-fecha" type="date" name="fecha" class="form-control" required></div><div class="col-md-4"><label for="excepcion-inicio" class="form-label">Inicio</label><input id="excepcion-inicio" type="time" name="inicio" class="form-control"></div><div class="col-md-4"><label for="excepcion-fin" class="form-label">Fin</label><input id="excepcion-fin" type="time" name="fin" class="form-control"></div><div class="col-12"><label for="excepcion-motivo" class="form-label">Motivo</label><input id="excepcion-motivo" name="motivo" class="form-control" maxlength="250" required placeholder="Feriado, mantenimiento o jornada especial"></div></div><p class="form-text">Deja las horas vacías para cerrar esa fecha.</p><button type="submit" class="btn btn-outline-primary"><i class="bi bi-plus-lg"></i> Guardar excepción</button></form>"#).unwrap();
        }
        html.push_str(r#"<div class="table-responsive mt-3"><table class="table align-middle"><thead><tr><th>Fecha</th><th>Horario</th><th>Motivo</th></tr></thead><tbody>"#);
        for (fecha, i, f, motivo) in excepciones {
            let horario = if f > i {
                format!("{} – {}", hora(*i), hora(*f))
            } else {
                "Cerrado".into()
            };
            write!(
                html,
                "<tr><td>{}</td><td>{horario}</td><td>{}</td></tr>",
                e(fecha),
                e(motivo)
            )
            .unwrap();
        }
        if excepciones.is_empty() {
            html.push_str(r#"<tr><td colspan="3" class="text-center text-body-secondary">Sin excepciones registradas</td></tr>"#);
        }
        html.push_str("</tbody></table></div></section>");
    }
    html.push_str(r#"</div><aside class="col-lg-4"><section class="factura-seccion"><h2><i class="bi bi-calendar-check"></i> Próximas reservas</h2>"#);
    if reservas.is_empty() {
        html.push_str(r#"<p class="text-body-secondary mb-0">Sin reservas activas.</p>"#);
    }
    for (fecha, desde, hasta, orden) in reservas {
        write!(html,r#"<div class="d-flex align-items-center justify-content-between border-bottom py-2"><div><strong>{}</strong><div class="small text-body-secondary">{} – {}</div></div><a class="btn btn-sm btn-outline-primary" href="{RUTA}/ordenes/{orden}" aria-label="Ver orden {orden}" title="Ver orden {orden}">#{orden} <i class="bi bi-box-arrow-up-right"></i></a></div>"#,e(fecha),hora(*desde),hora(*hasta)).unwrap();
    }
    html.push_str("</section></aside></div></div></div>");
    html
}

pub(super) fn agenda(filas: &[FilaAgenda], desde: &str, hasta: &str) -> String {
    let mut html = cabecera_listado(
        "Capacidad de fabricación",
        "Fabricación · Calendario y carga reservada",
        "bi-calendar-week",
        &enlace(CENTROS, "bi-gear", "Centros de trabajo", false),
    );
    html.push_str(CONTENEDOR);
    let capacidad = filas.iter().map(|f| f.3).sum::<u64>();
    let reservada = filas.iter().map(|f| f.4).sum::<u64>();
    write!(html,r#"<div class="row g-3 mb-3"><div class="col-sm-4"><div class="card"><div class="card-body"><small>Capacidad del intervalo</small><div class="fs-4 fw-semibold">{}</div></div></div></div><div class="col-sm-4"><div class="card"><div class="card-body"><small>Reservada</small><div class="fs-4 fw-semibold text-primary">{}</div></div></div></div><div class="col-sm-4"><div class="card"><div class="card-body"><small>Disponible</small><div class="fs-4 fw-semibold text-success">{}</div></div></div></div></div><section class="card clientes-directorio"><form method="get" class="d-flex align-items-end gap-2 flex-wrap p-3 border-bottom"><div><label class="form-label" for="cap-desde">Desde</label><input id="cap-desde" class="form-control" name="desde" type="date" value="{}" required></div><div><label class="form-label" for="cap-hasta">Hasta</label><input id="cap-hasta" class="form-control" name="hasta" type="date" value="{}" required></div><button class="btn btn-outline-primary">Consultar</button></form><div class="table-responsive clientes-tabla-scroll"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Fecha</th><th>Centro de trabajo</th><th class="text-end">Capacidad</th><th class="text-end">Reservada</th><th class="text-end">Disponible</th><th>Utilización</th></tr></thead><tbody>"#,duracion(capacidad),duracion(reservada),duracion(capacidad.saturating_sub(reservada)),e(desde),e(hasta)).unwrap();
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="6" class="text-center py-5">Configura los centros de trabajo para consultar su capacidad.</td></tr>"#);
    }
    for (id, nombre, fecha, capacidad, reservada) in filas {
        let porcentaje = if *capacidad == 0 {
            0
        } else {
            (reservada.saturating_mul(100) / capacidad).min(100)
        };
        write!(html,r#"<tr><td>{}</td><td><a href="{CENTROS}/{id}">{}</a></td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td><div class="progress" role="progressbar" aria-valuenow="{porcentaje}" aria-valuemin="0" aria-valuemax="100" aria-label="Utilización"><div class="progress-bar" style="width:{porcentaje}%"></div></div><small>{porcentaje}%</small></td></tr>"#,e(fecha),e(nombre),duracion(*capacidad),duracion(*reservada),duracion(capacidad.saturating_sub(*reservada))).unwrap();
    }
    html.push_str("</tbody></table></div></section></div></div>");
    html
}
