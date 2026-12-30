use axum::response::Html;
use std::fmt::Write;

use crate::vista_acceso::escapar;

use super::catalogos;
use super::dominio::{
    Agenda, ControlTurno, DIAS_SEMANA, ESTADOS, Estancia, RECURSOS, RecursoClinico, TIPOS, Turno, Unidad,
    pasos_recepcion,
};

pub(super) fn dia(fecha: &str) -> String {
    let partes: Vec<_> = fecha.split('-').collect();
    match partes.as_slice() {
        [anio, mes, dia] => format!("{dia}/{mes}/{anio}"),
        _ => escapar(fecha),
    }
}

fn total(conteos: &[(String, u64)], estado: &str) -> u64 {
    conteos
        .iter()
        .find(|(clave, _)| clave == estado)
        .map_or(0, |(_, total)| *total)
}

fn enlace(ruta: &str, etiqueta: &str) -> String {
    format!(r#"<a class="amb-btn amb-small" href="{ruta}">{etiqueta}</a>"#)
}

pub(super) fn cabecera_hospital(usuario: &str, ambulatorio: bool) -> String {
    let ambulatorio = if ambulatorio {
        enlace("/ambulatorio", "Ambulatorio")
    } else {
        String::new()
    };
    let administracion = enlace("/", "Administración");
    format!(
        r#"<header class="hosp-top">
        <a class="hosp-brand" href="/hospital"><img src="/aitrol-icon.png" width="30" height="30" alt=""><strong>Hospitalización</strong></a>
        <nav class="hosp-actions">{ambulatorio}{administracion}</nav><div class="hosp-account"><strong>{}</strong></div>
        </header>"#,
        escapar(usuario)
    )
}

pub(super) fn documento(titulo: &str, cuerpo: String) -> Html<String> {
    Html(format!(
        r#"<!doctype html><html lang="es"><head><meta charset="utf-8">
        <meta name="viewport" content="width=device-width,initial-scale=1">
        <title>{titulo} · Aitrol</title>
        <link rel="stylesheet" href="/adminlte/css/select2-4.0.13.min.css">
    <link rel="stylesheet" href="/adminlte/css/adminlte-select2.min.css">
    <link rel="stylesheet" href="/aitrol-select2.css?v=20261218">
        <link rel="stylesheet" href="/ambulatorio.css?v=20261219-navegacion">
        <link rel="stylesheet" href="/hospitalizacion.css?v=20261219-navegacion">
        <link rel="stylesheet" href="/tablas.css?v=20261229-consulta">
        <link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/sweetalert2@11.26.25/dist/sweetalert2.min.css" crossorigin="anonymous">
        <script src="/adminlte/js/jquery-3.7.1.min.js" defer></script>
    <script src="/adminlte/js/select2-4.0.13.full.min.js" defer></script>
    <script src="/selectores.js?v=20261218-select2" defer></script>
        <script src="https://cdn.jsdelivr.net/npm/sweetalert2@11.26.25/dist/sweetalert2.min.js" defer></script>
        <script src="/alertas.js" defer></script>
        <script src="/tablas.js?v=20261230-consultas" defer></script>
    <script defer src="/ambulatorio-nativo.js?v=20261220-rutas-finales"></script></head><body>{cuerpo}</body></html>"#
    ))
}

pub(super) fn paginacion(html: &mut String, ruta: &str, pagina: u32, hay_mas: bool) {
    if pagina > 1 || hay_mas {
        html.push_str(r#"<nav class="amb-panel-head" aria-label="Páginas de resultados">"#);
        if pagina > 1 {
            html.push_str(&enlace(&format!("{ruta}pagina={}", pagina - 1), "Anterior"));
        }
        if hay_mas && pagina < 100_000 {
            html.push_str(&enlace(
                &format!("{ruta}pagina={}", pagina + 1),
                "Siguiente",
            ));
        }
        html.push_str("</nav>");
    }
}

pub(super) fn icono(clave: &str) -> String {
    let trazo = match clave {
        "calendar" => {
            r#"<rect x="3" y="5" width="18" height="16" rx="2"/><path d="M7 3v4m10-4v4M3 10h18m-13 5h3m3 0h2"/>"#
        }
        "grid" => {
            r#"<rect x="4" y="4" width="16" height="16" rx="2"/><path d="M4 9h16M9 9v11m6-11v11"/>"#
        }
        "grip" => r#"<path d="M12 3v18M3 12h18M9 6l3-3 3 3m-6 12 3 3 3-3M6 9l-3 3 3 3m12-6 3 3-3 3"/>"#,
        "droplet" => {
            r#"<path d="M10 3h4m-3 0v7L5 18a2 2 0 0 0 2 3h10a2 2 0 0 0 2-3l-6-8V3M8 15h8"/>"#
        }
        "users" => {
            r#"<circle cx="10" cy="8" r="3"/><path d="M3 20v-2a4 4 0 0 1 4-4h6a4 4 0 0 1 4 4v2M17 5a3 3 0 0 1 0 6m2 3a3 3 0 0 1 3 3v3"/>"#
        }
        "clock" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"#,
        "clipboard2-plus" => {
            r#"<rect x="5" y="5" width="14" height="16" rx="2"/><path d="M9 5V3h6v2m-3 4v8m-4-4h8"/>"#
        }
        "capsule" => {
            r#"<path d="M19 5a5 5 0 0 1 0 7l-7 7a5 5 0 0 1-7-7l7-7a5 5 0 0 1 7 0ZM9 9l6 6"/>"#
        }
        "file-earmark-text" => {
            r#"<path d="M7 3h7l5 5v11a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Zm7 0v6h5M9 13h6m-6 4h6"/>"#
        }
        "search" => r#"<circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 5 5"/>"#,
        "x-circle" => r#"<circle cx="12" cy="12" r="9"/><path d="m9 9 6 6m0-6-6 6"/>"#,
        "check-circle" => r#"<circle cx="12" cy="12" r="9"/><path d="m8 12 3 3 5-6"/>"#,
        "exclamation-circle" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v6m0 3h.01"/>"#,
        "arrow-left" => r#"<path d="M20 12H4m7-7-7 7 7 7"/>"#,
        "arrow-right" => r#"<path d="M4 12h16m-7-7 7 7-7 7"/>"#,
        "ambulance" => r#"<path d="M5 18H3V6h12v12H9m6-9h3l3 4v5h-2M15 18h-1M7 9h4m-2-2v4"/><circle cx="7" cy="18" r="2"/><circle cx="17" cy="18" r="2"/>"#,
        "bed" => r#"<path d="M3 19V6m18 13v-7a3 3 0 0 0-3-3h-7v7m-8 0h18M3 12h8"/><circle cx="7" cy="9" r="2"/>"#,
        "medkit" => r#"<rect x="3" y="7" width="18" height="13" rx="2"/><path d="M8 7V5a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2m-4 3v7m-3.5-3.5h7"/>"#,
        "scalpel" => r#"<path d="m5 19 8-8 3 3-8 8a2 2 0 0 1-3-3Zm8-8 7-8v6l-4 5"/>"#,
        "monitor" => r#"<rect x="3" y="4" width="18" height="13" rx="2"/><path d="M9 21h6m-3-4v4M5 10h3l2-3 3 6 2-3h3"/>"#,
        "incubator" => r#"<path d="M3 16v-2a6 6 0 0 1 6-6h5a6 6 0 0 1 6 6v2M3 16h18m-16 0v4m14-4v4m-9-8h4"/>"#,
        "infusion" => r#"<path d="M9 5V3h6v2m-7 0h8v10H8zM8 11h8m-4 4v3a2 2 0 0 0 4 0v-2"/>"#,
        "nutrition" => r#"<path d="M6 3v6a2 2 0 0 0 4 0V3M8 3v18m8 0V3c-3 2-3 7-3 9h3"/>"#,
        "stethoscope" => r#"<path d="M5 4v5a4 4 0 0 0 8 0V4M3 4h3m6 0h3M9 13v2a4 4 0 0 0 8 0v-2"/><circle cx="17" cy="11" r="2"/>"#,
        "history" => r#"<path d="M3 10a9 9 0 1 1 2 8M3 5v5h5m4-3v5l4 2"/>"#,
        "hospital" => r#"<path d="M3 21h18M5 21V4h14v17M10 21v-5h4v5M9 7v5m6-5v5m-6-2.5h6"/>"#,
        "blood-drop" => r#"<path d="M12 3c2 4 6 7 6 12a6 6 0 0 1-12 0c0-5 4-8 6-12Zm-3 12a3 3 0 0 0 3 3"/>"#,
        "target" => r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="5"/><circle cx="12" cy="12" r="1"/>"#,
        "tooth" => r#"<path d="M12 5C8 2 4 4 4 9c0 3 2 5 3 9 .6 3 3 3 3.7 0l.5-3a.8.8 0 0 1 1.6 0l.5 3c.7 3 3.1 3 3.7 0 1-4 3-6 3-9 0-5-4-7-8-4Zm0 0 2 1"/>"#,
        "person-medical" => r#"<circle cx="10" cy="7" r="3"/><path d="M3 20v-2a5 5 0 0 1 5-5h4a5 5 0 0 1 5 5v2m2-9v6m-3-3h6"/>"#,
        "chevron-down" => r#"<path d="m6 9 6 6 6-6"/>"#,
        "eye" => r#"<path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6-10-6-10-6Z"/><circle cx="12" cy="12" r="2.5"/>"#,
        "contact" => r#"<rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="8" cy="10" r="2"/><path d="M5 16c0-3 6-3 6 0m3-6h4m-4 4h4"/>"#,
        "image" => r#"<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="9" cy="9" r="1.5"/><path d="m4 17 4-4 3 3 4-5 5 6"/>"#,
        "shield-plus" => r#"<path d="M12 22c4-2 7-5 7-9V5l-7-3-7 3v8c0 4 3 7 7 9Z"/><path d="M12 8v7m-3.5-3.5h7"/>"#,
        _ => r#"<path d="M3 12h4l3-7 4 14 3-7h4"/>"#,
    };
    format!(
        r#"<svg class="amb-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{trazo}</svg>"#
    )
}

pub(super) fn cabecera_agenda(usuario: &str, hospital: bool) -> String {
    let hospital = if hospital {
        format!(
            r#"<a class="amb-exit amb-inline-action" href="/hospital">{} Hospitalización</a>"#,
            icono("activity")
        )
    } else {
        String::new()
    };
    format!(
        r#"<div class="amb-shell"><header class="amb-top">
        <div class="amb-area"><span>Gestión ambulatoria</span><strong>{actividad} Área médica</strong></div>
        <a class="amb-brand" href="/ambulatorio"><img src="/aitrol-icon.png" width="32" height="32" alt=""><strong>Aitrol</strong></a>
        <div class="amb-account">{hospital}<a class="amb-exit amb-inline-action" href="/">{atras} Administración</a>
        <span class="amb-user">{usuario}</span></div></header><main id="contenido" class="amb-main">"#,
        actividad = icono("activity"),
        atras = icono("arrow-left"),
        usuario = escapar(usuario)
    )
}

pub(super) fn tarjeta(ruta: &str, titulo: &str, detalle: &str, clave: &str) -> String {
    format!(
        r#"<a class="amb-shortcut" href="{ruta}"><span class="amb-icon-tile">{}</span>
        <span><strong>{titulo}</strong>{}</span></a>"#,
        icono(clave),
        if detalle.is_empty() {
            String::new()
        } else {
            format!("<small>{detalle}</small>")
        }
    )
}

fn selector_fijo<'a>(
    html: &mut String, campo: &str, titulo: &str, vacio: Option<&str>,
    opciones: impl Iterator<Item = (&'a str, &'a str)>, seleccionado: Option<&str>,
) {
    let notificar = if campo == "tipo_documento" { " data-select2-notificar" } else { "" };
    write!(html, r#"<label>{titulo}<select name="{campo}"{notificar}>"#).unwrap();
    if let Some(vacio) = vacio { opcion(html, "", vacio, false); }
    for (id, nombre) in opciones { opcion(html, id, nombre, Some(id) == seleccionado); }
    html.push_str("</select></label>");
}

fn opcion(html: &mut String, valor: &str, nombre: &str, seleccionado: bool) {
    let seleccionado = if seleccionado { " selected" } else { "" };
    write!(html, r#"<option value="{}"{seleccionado}>{}</option>"#, escapar(valor), escapar(nombre)).unwrap();
}

fn selector_agenda(
    html: &mut String,
    contexto: &str,
    campo: &str,
    titulo: &str,
    vacio: &str,
    actual: Option<(&str, &str)>,
    requerido: bool,
    opciones: &catalogos::Opciones,
    enlaces: bool,
) {
    let requerido = if requerido { " required" } else { "" };
    let id = format!("agenda-{contexto}-{campo}");
    let catalogo = if campo == "id_profesional" { "profesionales" } else { campo };
    let asignacion = if contexto == "nuevo" && campo == "id_profesional" { " data-especialidad-profesional" } else { "" };
    write!(html, r#"<div class="amb-catalog-field"><label for="{id}">{titulo}</label>
        <select id="{id}" name="{campo}"{requerido}{asignacion} data-opcion-agenda="{catalogo}">"#).unwrap();
    opcion(html, "", vacio, false);
    let mut presente = false;
    if campo == "id_profesional" {
        for (id, nombre) in &opciones.profesionales {
            let seleccionada = actual.is_some_and(|(valor, _)| valor == id.to_string());
            presente |= seleccionada;
            let seleccion = if seleccionada { " selected" } else { "" };
            let especialidad = opciones.especialidades_profesionales.get(id).map_or("", String::as_str);
            write!(html, r#"<option value="{id}" data-especialidad="{}"{seleccion}>{}</option>"#,
                escapar(especialidad), escapar(nombre)).unwrap();
        }
    } else {
        let opciones_campo = opciones.catalogos.iter().filter(|(tipo, _, _)| tipo == campo);
        let grupos: &[(&str, bool)] = if campo == "consultorio" { &[("Consultorios", false), ("Quirófanos", true)] } else { &[("", false)] };
        for &(etiqueta, es_quirofano) in grupos {
            let grupo = opciones_campo.clone().filter(|(_, _, quirófano)| *quirófano == es_quirofano);
            if grupo.clone().next().is_none() { continue; }
            if !etiqueta.is_empty() { write!(html, r#"<optgroup label="{etiqueta}">"#).unwrap(); }
            for (_, nombre, _) in grupo {
                let seleccionada = actual.is_some_and(|(valor, _)| valor == nombre);
                presente |= seleccionada;
                opcion(html, nombre, nombre, seleccionada);
            }
            if !etiqueta.is_empty() { html.push_str("</optgroup>"); }
        }
    }
    if let Some((id, nombre)) = actual.filter(|_| !presente) {
        opcion(html, id, nombre, true);
    }
    html.push_str("</select>");
    if enlaces {
        enlaces_catalogo(html, campo, opciones);
    }
    html.push_str("</div>");
}

fn enlaces_catalogo(html: &mut String, campo: &str, opciones: &catalogos::Opciones) {
    let enlaces: &[(&str, &str, &str)] = match campo {
        "id_profesional" if opciones.crear_profesionales => &[("profesional", "profesional", "Crear profesional")],
        "consultorio" if opciones.crear_catalogos => &[
            ("consultorio", "consultorio", "Crear consultorio"),
            ("quirofano", "consultorio&amp;quirofano=1", "Crear quirófano"),
        ],
        "especialidad" if opciones.crear_catalogos => &[("especialidad", "especialidad", "Crear especialidad")],
        "seguro" if opciones.crear_catalogos => &[("seguro", "seguro", "Crear seguro")],
        _ => return,
    };
    html.push_str(r#"<div class="amb-catalog-links">"#);
    for &(tipo, parametro, titulo) in enlaces {
        let existe = match tipo {
            "profesional" => false,
            "consultorio" | "quirofano" => opciones.catalogos.iter().any(|(campo, _, quirofano)| campo == "consultorio" && *quirofano == (tipo == "quirofano")),
            _ => opciones.catalogos.iter().any(|(campo, _, _)| campo == tipo),
        };
        let oculto = if existe { " hidden" } else { "" };
        write!(html, r#"<a class="amb-inline-action" data-alta-agenda="{tipo}" href="/configuraciones/catalogos-ambulatorio?campo={parametro}#nuevo-catalogo" target="_blank" rel="noopener"{oculto}>{} {titulo}</a>"#, icono("plus")).unwrap();
    }
    html.push_str("</div>");
}

fn filtros_agenda(html: &mut String, datos: &Agenda, opciones: &catalogos::Opciones) {
    let filtros = &datos.filtros;
    write!(
        html,
        r#"<section class="amb-panel amb-filter-panel" id="busqueda-paciente">
        <div class="amb-panel-head"><h2>Historia clínica por paciente</h2>
        <a class="amb-inline-action" href="/ambulatorio">{} Limpiar filtros</a></div>
        <form method="post" action="/ambulatorio/buscar" class="amb-form amb-filters">
        <label>Desde<input name="desde" type="date" value="{}" required></label>
        <label>Hasta<input name="hasta" type="date" value="{}" required></label>"#,
        icono("x-circle"),
        escapar(&filtros.desde),
        escapar(&filtros.hasta)
    )
    .unwrap();
    selector_fijo(
        html,
        "tipo",
        "Tipo",
        Some("Todos"),
        TIPOS.iter().copied(),
        filtros.tipo.as_deref(),
    );
    selector_fijo(
        html,
        "estado",
        "Estado",
        Some("Todos"),
        ESTADOS.iter().copied(),
        filtros.estado.as_deref(),
    );
    let profesional = filtros.profesional.map(|id| id.to_string());
    selector_agenda(
        html, "filtros",
        "id_profesional",
        "Profesional",
        "Todos",
        profesional
            .as_deref()
            .zip(datos.profesional_elegido.as_deref()),
        false, opciones, false,
    );
    selector_agenda(
        html, "filtros",
        "especialidad",
        "Especialidad",
        "Todas",
        filtros.especialidad.as_deref().map(|v| (v, v)),
        false, opciones, false,
    );
    selector_agenda(
        html, "filtros",
        "seguro",
        "Seguro o convenio",
        "Todos",
        filtros.seguro.as_deref().map(|v| (v, v)),
        false, opciones, false,
    );
    for (campo, titulo, limite, valor) in [
        (
            "amb_documento",
            "Identificación",
            30,
            &filtros.identificacion,
        ),
        ("amb_paciente", "Nombres y apellidos", 160, &filtros.paciente),
    ] {
        write!(html, r#"<label>{titulo}<input name="{campo}" maxlength="{limite}" autocomplete="off" value="{}"></label>"#,
            escapar(valor.as_deref().unwrap_or(""))).unwrap();
    }
    write!(
        html,
        r#"<button class="amb-btn amb-primary" type="submit">{} Buscar</button></form></section>"#,
        icono("search")
    )
    .unwrap();
}

pub(super) fn etiqueta<'a>(opciones: &'a [(&str, &str)], clave: &'a str) -> &'a str {
    opciones
        .iter()
        .find(|(id, _)| *id == clave)
        .map_or(clave, |(_, nombre)| *nombre)
}

pub fn agenda(
    usuario: &str,
    hospital: bool,
    hoy: &str,
    datos: Agenda,
    ruta: &str,
    laboratorio: bool,
    ficha: bool,
    escritura_triaje: bool,
    escribir: bool,
    actualizar: bool,
    pagina: u32,
    opciones: &catalogos::Opciones,
    agendado: bool,
    control: Option<&ControlTurno>,
    filiaciones: &std::collections::HashMap<u64, u8>,
) -> Html<String> {
    let mut html = cabecera_agenda(usuario, hospital);
    let agendados = total(&datos.conteos, "agendado") + total(&datos.conteos, "confirmado");
    let espera = total(&datos.conteos, "espera");
    let en_atencion = total(&datos.conteos, "atencion");
    let atendidos = total(&datos.conteos, "atendido");
    let calendario = fecha_calendario(hoy, datos.dia_semana);
    write!(html, r#"<section class="amb-agenda-cards" aria-label="Agenda ambulatoria">
        <a class="amb-calendar" href="/ambulatorio"><div class="amb-calendar-head">{}<h1>Agenda del día</h1></div>
        {calendario}<span>{agendados} agendados · {espera} en espera</span></a>
        <div class="amb-agenda-shortcuts">"#, icono("calendar")).unwrap();
    html.push_str(&tarjeta(
        "/ambulatorio?vista=semana",
        "Agenda semanal",
        "Turnos de los próximos 7 días",
        "grid",
    ));
    html.push_str(&tarjeta(
        "/ambulatorio#turnos",
        "Pacientes del día",
        &format!("{en_atencion} en atención · {atendidos} atendidos"),
        "users",
    ));
    if let Some(pendientes) = datos.pendientes {
        html.push_str(&tarjeta(
            "/ambulatorio?vista=laboratorio",
            "Laboratorio",
            &format!("{pendientes} órdenes pendientes"),
            "droplet",
        ));
    }
    html.push_str(&tarjeta(
        "/ambulatorio#busqueda-paciente",
        "Buscar paciente",
        "Acceder a la historia clínica desde un turno",
        "activity",
    ));
    if ficha {
        html.push_str(&tarjeta(super::seguimiento::RUTA, "Resultados por revisar", "Laboratorio, imágenes y biopsias", "droplet"));
        html.push_str(&tarjeta("/ambulatorio/seguimientos?tipo=interconsultas", "Interconsultas", "Envíos, respuestas y cierre", "clipboard2-plus"));
        for &(tipo, titulo, clave, _) in RECURSOS {
            html.push_str(&tarjeta(
                &format!("/ambulatorio/recursos/{tipo}"),
                titulo,
                "",
                clave,
            ));
        }
    }
    if escribir && !laboratorio {
        html.push_str(&tarjeta(
            "#nuevo-turno",
            "Nuevo turno",
            "Agendar consulta o procedimiento",
            "calendar",
        ));
    }
    html.push_str(r#"</div></section><div class="amb-stack">"#);
    if escribir && !laboratorio {
        formulario_turno(&mut html, hoy, opciones, control);
    }
    if !laboratorio {
        filtros_agenda(&mut html, &datos, opciones);
    }
    let (titulo, periodo, mensaje) = if laboratorio {
        (
            "Órdenes de laboratorio pendientes",
            format!("{} órdenes", datos.pendientes.unwrap_or(0)),
            "Sin órdenes pendientes",
        )
    } else {
        (
            "Resultados de la búsqueda",
            format!(
                "{} – {}",
                dia(&datos.filtros.desde),
                dia(&datos.filtros.hasta)
            ),
            "Sin turnos para estos filtros",
        )
    };
    write!(html, r#"<section id="turnos" class="amb-panel"><div class="amb-panel-head"><h2>{titulo}</h2><span>{periodo}</span></div>"#).unwrap();
    if agendado {
        html.push_str(r#"<p class="amb-clinical-status" role="status">Turno guardado.</p>"#);
    }
    if datos.turnos.is_empty() {
        write!(html, r#"<div class="amb-empty"><span class="amb-icon-tile">{}</span><h3>{mensaje}</h3></div>"#,
            icono(if laboratorio { "droplet" } else { "calendar" })).unwrap();
    } else {
        html.push_str(r#"<div class="amb-table-wrap"><table class="amb-table"><thead><tr>
            <th>Fecha y hora</th><th>Paciente</th><th>Atención</th><th>Seguro o convenio</th><th>Profesional</th><th>Estado</th>"#);
        if ficha || actualizar {
            html.push_str("<th>Acciones</th>");
        }
        html.push_str("</tr></thead><tbody>");
        for turno in datos.turnos.iter().take(20) {
            let aviso = super::filiacion::aviso(filiaciones.get(&turno.id).copied(), true);
            write!(html, r#"<tr><td><strong>{} – {}</strong></td><td>{}{aviso}</td><td>{}<small>{}</small></td><td>{}</td><td>{}</td>
                <td><span class="amb-badge amb-{}">{}</span></td>"#,
                fecha_turno(&turno.inicio), escapar(&turno.fin), escapar(&turno.paciente),
                escapar(etiqueta(TIPOS, &turno.tipo)), escapar(&turno.especialidad), escapar(&turno.seguro),
                escapar(&turno.profesional), escapar(&turno.estado), escapar(etiqueta(ESTADOS, &turno.estado))).unwrap();
            if ficha || actualizar {
                let id = turno.id;
                html.push_str(r#"<td><div class="amb-actions">"#);
                if ficha {
                    html.push_str(&enlace(&format!("/ambulatorio/turnos/{id}"), "Abrir ficha"));
                    html.push_str(&enlace(
                        &format!("/ambulatorio/turnos/{id}?panel=bitacora"),
                        "Bitácora",
                    ));
                    if escritura_triaje && !laboratorio && matches!(turno.estado.as_str(), "espera" | "atencion") {
                        html.push_str(&enlace(&format!("/ambulatorio/turnos/{id}?panel=triaje"), "Registrar triaje"));
                    }
                }
                let pasos = pasos_recepcion(&turno.estado);
                if actualizar && !laboratorio && !pasos.is_empty() {
                    html.push_str(r#"<details class="amb-row-actions"><summary>Gestionar<span class="amb-plus" aria-hidden="true"></span></summary>"#);
                    if matches!(turno.estado.as_str(), "agendado" | "confirmado") {
                        formulario_reprogramar(&mut html, turno, opciones);
                    }
                    for (estado, accion) in pasos {
                        let confirmar = if *estado == "espera" {
                            ""
                        } else {
                            " data-confirmar-turno"
                        };
                        write!(html, r#"<form method="post" action="/ambulatorio/turnos/{id}/recepcion">
                            <button class="amb-btn amb-small" type="submit" name="estado" value="{estado}"{confirmar}>{accion}</button></form>"#).unwrap();
                    }
                    html.push_str("</details>");
                }
                html.push_str("</div></td>");
            }
            html.push_str("</tr>");
        }
        html.push_str("</tbody></table></div>");
    }
    paginacion(&mut html, ruta, pagina, datos.turnos.len() > 20);
    html.push_str("</section></div></main></div>");
    documento("Agenda ambulatoria", html)
}

pub(super) fn fecha_turno(inicio: &str) -> String {
    inicio.split_once('T').map_or_else(
        || escapar(inicio),
        |(fecha, hora)| format!("{} {}", dia(fecha), escapar(hora)),
    )
}

fn formulario_reprogramar(html: &mut String, turno: &Turno, opciones: &catalogos::Opciones) {
    let id = turno.id;
    let (inicio, fin) = (
        turno.inicio.rsplit('T').next().unwrap_or(""),
        turno.fin.as_str(),
    );
    let a_minutos = |hora: &str| {
        let (horas, minutos) = hora.split_once(':')?;
        let horas: u8 = horas.parse().ok()?;
        let minutos: u8 = minutos.parse().ok()?;
        (horas < 24 && minutos < 60).then(|| u16::from(horas) * 60 + u16::from(minutos))
    };
    let duracion = a_minutos(inicio)
        .zip(a_minutos(fin))
        .map_or(30, |(inicio, fin)| (fin + 1440 - inicio) % 1440)
        .clamp(5, 480);
    write!(html, r#"<details class="amb-reschedule"><summary><span>{} Reprogramar</span><span class="amb-plus" aria-hidden="true"></span></summary>
        <form method="post" action="/ambulatorio/turnos/{id}/reprogramar" class="amb-form">
        <input type="hidden" name="revision" value="{}">"#, icono("calendar"), turno.revision).unwrap();
    let profesional = turno.id_profesional.to_string();
    let contexto = id.to_string();
    selector_agenda(
        html, &contexto,
        "id_profesional",
        "Profesional",
        "Seleccionar",
        Some((&profesional, &turno.profesional)),
        true, opciones, false,
    );
    write!(html, r#"        <label>Fecha y hora<input name="inicio" type="datetime-local" value="{}" required></label>
        <label>Duración (min)<input name="duracion" type="number" min="5" max="480" value="{duracion}" required></label>"#,
        escapar(&turno.inicio)).unwrap();
    selector_agenda(
        html, &contexto,
        "consultorio",
        "Consultorio o quirófano",
        "Seleccionar",
        turno.consultorio.as_deref().map(|v| (v, v)),
        false, opciones, false,
    );
    html.push_str(r#"<button class="amb-btn amb-small" type="submit">Confirmar cambio</button></form></details>"#);
}

fn fecha_calendario(hoy: &str, indice: usize) -> String {
    const DIAS: [&str; 7] = [
        "Lunes",
        "Martes",
        "Miércoles",
        "Jueves",
        "Viernes",
        "Sábado",
        "Domingo",
    ];
    const MESES: [&str; 13] = [
        "",
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ];
    let partes: Vec<_> = hoy.split('-').collect();
    if let [anio, mes, dia] = partes.as_slice()
        && let Some(nombre) = mes.parse::<usize>().ok().and_then(|mes| MESES.get(mes))
        && let Some(dia_semana) = DIAS.get(indice)
    {
        return format!(
            r#"<span class="amb-date-line"><strong>{}</strong><span>{dia_semana}<small>{nombre} de {}</small></span></span>"#,
            escapar(dia),
            escapar(anio)
        );
    }
    format!(
        r#"<span class="amb-date-line"><strong>{}</strong></span>"#,
        dia(hoy)
    )
}

fn formulario_turno(html: &mut String, hoy: &str, opciones: &catalogos::Opciones, control: Option<&ControlTurno>) {
    let (abierto, titulo) = if control.is_some() { (" open", "Agendar control") } else { ("", "Nuevo turno") };
    write!(html, r#"<details id="nuevo-turno" class="amb-panel amb-new"{abierto}>
        <summary class="amb-panel-head"><h2>{titulo}</h2><span class="amb-plus" aria-hidden="true"></span></summary>
        <form method="post" action="/ambulatorio/turnos" class="amb-form amb-turno-form" data-nuevo-turno
              data-identificar="/ambulatorio/pacientes/identificar" data-opciones="/ambulatorio/catalogos/opciones">
        <input type="hidden" name="clave_reserva">
        <fieldset class="amb-turno-bloque"><legend>Paciente</legend>"#).unwrap();
    let tipo = if control.is_some_and(|c| c.tipo_documento == 3) { "3" } else { "1" };
    selector_fijo(html, "tipo_documento", "Tipo de identificación", None, [("1", "Cédula"), ("3", "Pasaporte")].into_iter(), Some(tipo));
    write!(html, r#"<div class="amb-turno-identificacion">
        <label>Identificación<input name="amb_documento" maxlength="30" autocomplete="off" required{identificacion}></label>
        <button type="button" class="amb-btn amb-small" data-buscar-persona aria-label="Buscar en Personas">{} Buscar</button></div>
        <label>Nombres<input name="amb_nombre" maxlength="255" autocomplete="off" data-persona="nombre"{nombres}></label>
        <label>Apellidos<input name="amb_apellido" maxlength="100" autocomplete="off" data-persona="apellido"{apellidos}></label>
        <label>Fecha de nacimiento<input name="amb_nacimiento" type="date" max="{}" autocomplete="off" data-persona="fecha_nacimiento"></label>
        <label>Correo electrónico<input name="amb_email" type="email" maxlength="500" autocomplete="off" data-persona="email"></label>
        <label>Teléfono<input name="amb_telefono" type="tel" maxlength="100" autocomplete="off" data-persona="telefono"></label>
        <label>Celular<input name="amb_celular" type="tel" maxlength="100" autocomplete="off" data-persona="celular"></label>
        <label class="amb-turno-direccion">Dirección<input name="amb_direccion" maxlength="255" autocomplete="off" data-persona="direccion"></label>
        <p class="amb-turno-estado amb-inline-status" role="status" data-estado-busqueda></p>
        <div class="amb-turno-opciones">
          <label class="amb-editar-persona" data-editar-persona-control hidden>
            <input type="checkbox" name="editar_persona" value="1" disabled aria-describedby="amb-editar-persona-ayuda">
            <span>Permitir editar</span>
          </label>
          <span id="amb-editar-persona-ayuda" class="amb-editar-persona-ayuda" hidden>Los cambios se guardan en Personas junto con el turno.</span>
          <details class="amb-turno-filiacion"><summary><span>{} Más datos del domicilio</span><span class="amb-plus" aria-hidden="true"></span></summary>
            <div class="amb-turno-filiacion-grid">
              <label data-persona-ciudad hidden>Ciudad<input readonly data-persona="ciudad"></label>"#,
        icono("search"), escapar(hoy), icono("contact"),
        identificacion = control.map_or_else(String::new, |c| format!(r#" value="{}""#, escapar(&c.documento))),
        nombres = control.map_or_else(String::new, |c| format!(r#" value="{}""#, escapar(&c.nombres))),
        apellidos = control.map_or_else(String::new, |c| format!(r#" value="{}""#, escapar(&c.apellidos)))).unwrap();
    for (campo, etiqueta, maximo) in [
        ("urbanizacion", "Urbanización", 100), ("etapa", "Etapa", 100), ("manzana", "Manzana", 100),
        ("villa", "Villa", 100), ("referencia", "Referencia", 1000),
    ] {
        write!(html, r#"<label>{etiqueta}<input name="amb_{campo}" maxlength="{maximo}" autocomplete="off" data-persona="{campo}"></label>"#).unwrap();
    }
    html.push_str(r#"</div></details></div></fieldset>
        <fieldset class="amb-turno-bloque"><legend>Atención</legend>"#);
    let profesional = control.and_then(|c| opciones.profesionales.iter().find(|(id, _)| *id == c.profesional))
        .map(|(id, nombre)| (id.to_string(), nombre.as_str()));
    selector_agenda(html, "nuevo", "id_profesional", "Profesional", "Selecciona un profesional",
        profesional.as_ref().map(|(id, nombre)| (id.as_str(), *nombre)), true, opciones, true);
    html.push_str(r#"<label>Fecha y hora<input name="inicio" type="datetime-local" required></label>
        <label>Duración (min)<input name="duracion" type="number" min="5" max="480" value="30" required></label>"#);
    selector_fijo(html, "tipo", "Tipo de atención", None, TIPOS.iter().copied(), Some("consulta"));
    for (campo, etiqueta, vacio) in [
        ("consultorio", "Consultorio o quirófano", "Selecciona un espacio"),
        ("especialidad", "Especialidad", "Selecciona una especialidad"),
        ("seguro", "Seguro o convenio", "Selecciona un seguro o convenio"),
    ] {
        selector_agenda(html, "nuevo", campo, etiqueta, vacio, None, false, opciones, true);
    }
    html.push_str(r#"<div class="amb-turno-acciones">
        <label class="amb-checkbox"><input name="cortesia" type="checkbox" value="1"> Cortesía</label>
        <button class="amb-btn amb-primary" type="submit">Guardar turno</button>
        </div></fieldset>
        <p class="amb-turno-estado amb-inline-status" role="status" data-form-estado></p></form></details>"#);
}

pub fn recursos(
    usuario: &str,
    hospital: bool,
    tipo: &str,
    titulo: &str,
    recursos: Vec<RecursoClinico>,
    pagina: u32,
    escribir: bool,
    actualizar: bool,
) -> Html<String> {
    let mut html = cabecera_agenda(usuario, hospital);
    write!(
        html,
        r#"<div class="amb-hero"><h1>{titulo}</h1>{}</div>"#,
        enlace("/ambulatorio", "Volver a la agenda")
    )
    .unwrap();
    if escribir {
        html.push_str(r#"<details class="amb-panel amb-new"><summary class="amb-panel-head"><h2>Agregar registro</h2><span class="amb-plus" aria-hidden="true"></span></summary>"#);
        formulario_recurso(&mut html, tipo, None);
        html.push_str("</details>");
    }
    html.push_str(r#"<section class="amb-panel"><div class="amb-record-list">"#);
    if recursos.is_empty() {
        html.push_str(r#"<p class="amb-muted">Sin registros.</p>"#);
    }
    for recurso in recursos.iter().take(20) {
        write!(
            html,
            r#"<details class="amb-record"><summary><strong>{}</strong><span class="amb-plus" aria-hidden="true"></span></summary><p class="amb-catalog-detail">{}</p>"#,
            escapar(&recurso.nombre),
            escapar(&recurso.detalle)
        )
        .unwrap();
        if actualizar {
            formulario_recurso(&mut html, tipo, Some(recurso));
        }
        html.push_str("</details>");
    }
    html.push_str("</div>");
    paginacion(
        &mut html,
        &format!("/ambulatorio/recursos/{tipo}?"),
        pagina,
        recursos.len() > 20,
    );
    html.push_str("</section></main></div>");
    documento(titulo, html)
}

fn formulario_recurso(html: &mut String, tipo: &str, recurso: Option<&RecursoClinico>) {
    let destino = recurso.map_or_else(
        || format!("/ambulatorio/recursos/{tipo}"),
        |r| format!("/ambulatorio/recursos/{tipo}/{}", r.id),
    );
    let nombre = recurso.map(|r| r.nombre.as_str());
    let detalle = recurso.map_or("", |r| r.detalle.as_str());
    write!(
        html,
        r#"<form class="amb-form" method="post" action="{destino}">"#
    )
    .unwrap();
    if let Some(recurso) = recurso {
        write!(
            html,
            r#"<input type="hidden" name="revision" value="{}">"#,
            recurso.revision
        )
        .unwrap();
    }
    if tipo == "horarios" {
        selector_fijo(
            html,
            "nombre",
            "Día",
            Some("Seleccionar"),
            DIAS_SEMANA.iter().map(|dia| (*dia, *dia)),
            nombre,
        );
        let (desde, hasta) = detalle.split_once('-').unwrap_or(("", ""));
        write!(
            html,
            r#"<label>Desde<input type="time" name="desde" value="{}" required></label>
            <label>Hasta<input type="time" name="hasta" value="{}" required></label>"#,
            escapar(desde),
            escapar(hasta)
        )
        .unwrap();
    } else {
        write!(html, r#"<label>Nombre<input name="nombre" maxlength="160" value="{}" required></label>
            <label>Detalle<textarea name="detalle" maxlength="5000" required>{}</textarea></label>"#,
            escapar(nombre.unwrap_or("")), escapar(detalle)).unwrap();
    }
    html.push_str(r#"<button class="amb-btn amb-primary" type="submit">Guardar</button></form>"#);
}
pub(super) const AREAS: &[(&str, &str, &str, &str, &str)] = &[
    ("emergencia", "Emergencia", "Triaje y observación", "ambulance", "rojo"),
    (
        "cirugia",
        "Cirugía",
        "Programación y seguimiento quirúrgico",
        "scalpel",
        "azul",
    ),
    (
        "laboratorio",
        "Laboratorio",
        "Solicitudes, muestras y resultados",
        "droplet",
        "morado",
    ),
    ("farmacia", "Farmacia", "Entrega de medicamentos", "capsule", "verde"),
    ("imagenes", "Imágenes", "Solicitudes e informes", "image", "cian"),
    ("procedimientos", "Procedimientos", "Solicitudes e informes", "clipboard2-plus", "azul"),
    ("ucin", "UCIN", "Cuidados intensivos neonatales", "incubator", "rosa"),
    ("uci", "UCI", "Cuidados intensivos", "monitor", "naranja"),
    (
        "hospitalizacion",
        "Hospitalización",
        "Censo y evolución de pacientes",
        "hospital",
        "verde",
    ),
    ("enfermeria", "Enfermería", "Cuidados y entregas de turno", "medkit", "verde"),
    (
        "ordenes",
        "Órdenes clínicas",
        "Seguimiento de solicitudes clínicas",
        "clipboard2-plus",
        "azul",
    ),
    ("resultados", "Resultados clínicos", "Informes y respuestas de los servicios", "file-earmark-text", "cian"),
    (
        "interconsultas",
        "Interconsultas",
        "Solicitudes y respuestas de especialistas",
        "person-medical",
        "morado",
    ),
    (
        "banco-sangre",
        "Banco de sangre",
        "Solicitudes transfusionales",
        "blood-drop",
        "rojo",
    ),
    (
        "oncologia",
        "Interconsultas oncológicas",
        "Evaluación y respuesta de oncología",
        "stethoscope",
        "verde",
    ),
    ("radioterapia", "Radioterapia", "Solicitudes, simulación y seguimiento de sesiones", "target", "morado"),
    ("quimioterapia", "Quimioterapia", "Solicitudes y seguimiento de ciclos", "infusion", "verde"),
    (
        "nutricion",
        "Nutrición y dietas",
        "Valoración y seguimiento nutricional",
        "nutrition",
        "naranja",
    ),
    ("alta", "Altas", "Epicrisis y egreso hospitalario", "file-earmark-text", "azul"),
    ("formularios", "Formularios clínicos", "Expedientes por estancia y formularios MSP", "file-earmark-text", "cian"),
    (
        "odontologia",
        "Odontología",
        "Valoración bucodental y procedimientos",
        "tooth",
        "cian",
    ),
];

pub(super) fn ficha_listado(area: &str) -> (&'static str, &'static str, &'static str) {
    let nombre = match area {
        "emergencia" => "Solicitudes de Emergencia",
        "cirugia" => "Solicitudes quirúrgicas",
        "laboratorio" => "Pedidos de laboratorio",
        "farmacia" => "Solicitudes de dispensación",
        "imagenes" => "Estudios de imágenes",
        "ucin" => "Seguimiento neonatal",
        "uci" => "Seguimiento en cuidados intensivos",
        "hospitalizacion" => "Evolución de pacientes hospitalizados",
        "ordenes" => "Órdenes clínicas",
        "resultados" => "Resultados clínicos",
        "interconsultas" => "Solicitudes a especialistas",
        "banco-sangre" => "Solicitudes transfusionales",
        "oncologia" => "Interconsultas de oncología",
        "radioterapia" => "Solicitudes y seguimiento radioterápico",
        "quimioterapia" => "Solicitudes y seguimiento de ciclos",
        "enfermeria" => "Cuidados y entregas de turno",
        "nutricion" => "Dietas y valoraciones nutricionales",
        "odontologia" => "Valoraciones y procedimientos dentales",
        _ => "Solicitudes del servicio",
    };
    let (descripcion, simbolo) = AREAS.iter().find(|(clave, ..)| *clave == area)
        .map_or(("", "clipboard2-plus"), |(_, _, detalle, icono, _)| (*detalle, *icono));
    (nombre, descripcion, simbolo)
}

pub(super) fn portada_modulo(area: &str, titulo: &str, volver: &str, etiqueta: &str) -> String {
    let (descripcion, simbolo, tono) = AREAS.iter()
        .find(|(clave, ..)| *clave == area)
        .map(|(_, _, descripcion, simbolo, tono)| (*descripcion, *simbolo, *tono))
        .unwrap_or(if area == "recepcion" { ("Pisos, salas, habitaciones y disponibilidad", "bed", "azul") }
            else { ("", "hospital", "verde") });
    format!(r#"<section class="amb-hero hosp-module-hero hosp-{tono}">
        <div class="hosp-module-heading"><span class="hosp-module-icon">{}</span>
        <div><small>Área médica y hospitalización</small><h1>{}</h1><p>{descripcion}</p></div></div>
        <nav class="hosp-module-actions" aria-label="Navegación del módulo"><a class="amb-btn amb-btn-on-blue" href="{}">{}</a></nav>
        </section>"#, icono(simbolo), escapar(titulo), escapar(volver), escapar(etiqueta))
}

pub(super) fn encabezado_estancia(paciente: &str, datos: &[(&str, &str)], enlaces: &str, filiacion: &str) -> String {
    let mut html = format!(r#"<section id="resumen-estancia" class="hosp-episode"><div><small>Estancia hospitalaria</small><h2>{}</h2><ul>"#, escapar(paciente));
    for &(etiqueta, valor) in datos {
        write!(html, "<li>{} <strong>{}</strong></li>", escapar(etiqueta), escapar(valor)).unwrap();
    }
    write!(html, r#"</ul></div><div class="hosp-module-actions">{enlaces}</div></section>"#).unwrap();
    html.push_str(filiacion);
    html
}

pub(super) fn entrada_listado(usuario: &str, ambulatorio: bool, area: &str, titulo: &str) -> String {
    let cabecera = cabecera_hospital(usuario, ambulatorio);
    let portada = portada_modulo(area, titulo, "/hospital", "Volver a Hospitalización");
    format!(r#"{cabecera}<main class="amb-main hosp-main hosp-main--listado">{portada}<section class="hosp-listado">"#)
}

pub fn hospital(
    usuario: &str,
    ambulatorio: bool,
    hoy: &str,
    camas: Option<&[(String, u64)]>,
    admitir: bool,
    orden: &[String],
    permitido: impl Fn(&str) -> bool,
) -> Html<String> {
    let mut html = cabecera_hospital(usuario, ambulatorio);
    write!(html, r#"<main class="amb-main hosp-main hosp-main--home">
        <section class="amb-hero hosp-home-hero"><div class="hosp-home-title"><h1>Área médica y hospitalización</h1>
        <p>Consulta la ocupación de camas y los servicios de tu perfil.</p></div>
        <div class="hosp-jornada">{}<div><small>Jornada hospitalaria</small><strong>{}</strong></div></div></section>
        <div class="hosp-home-grid {}">"#, icono("calendar"), dia(hoy), if camas.is_none() { "hosp-without-reception" } else { "" }).unwrap();
    if let Some(camas) = camas {
        write!(html, r#"<a class="hosp-reception-card" href="/hospital/recepcion">
            <span class="hosp-reception-icon">{}</span>
            <div class="hosp-reception-intro"><h2>Recepción y gestión de camas</h2><p>Consulta la ocupación por unidad.</p></div>
            <div class="hosp-home-stats">
            <div><strong>{}</strong><small class="hosp-stat-available">Disponibles</small></div>
            <div><strong>{}</strong><small class="hosp-stat-occupied">Ocupadas</small></div>
            <div><strong>{}</strong><small class="hosp-stat-cleaning">En limpieza</small></div>
            </div><span class="hosp-reception-link">Ver camas →</span></a>"#,
            icono("bed"), total(camas, "disponible"), total(camas, "ocupada"), total(camas, "limpieza")).unwrap();
    }
    let mut areas: Vec<_> = AREAS.iter().filter(|(area, ..)| permitido(area)).collect();
    areas.sort_by_key(|(area,..)| orden.iter().position(|clave|clave==area).unwrap_or(usize::MAX));
    html.push_str(r#"<section class="hosp-home-services" data-hosp-orden><div class="hosp-home-services-head"><h2>Servicios hospitalarios</h2>"#);
    if areas.len()>1 {
        html.push_str(r#"<button type="button" class="amb-btn amb-small" data-hosp-orden-editar>Ordenar servicios</button>"#);
    }
    html.push_str(r#"</div><p data-hosp-orden-estado role="status"></p><ul class="hosp-home-service-grid" data-hosp-orden-lista>"#);
    if permitido("pendientes") {
        write!(html,r#"<li><a class="hosp-home-service hosp-azul" href="{}"><span class="hosp-service-icon">{}</span>
            <span class="hosp-service-copy"><strong>Pendientes clínicos</strong><small>Resultados, dosis y recepciones de traslado</small></span>
            <span class="hosp-chevron">{}</span></a></li>"#,super::pendientes::RUTA,icono("clipboard2-plus"),icono("arrow-right")).unwrap();
    }
    if admitir {
        write!(html, r#"<li><a class="hosp-home-service hosp-azul" href="/hospital/estancias/nueva"><span class="hosp-service-icon">{}</span><span class="hosp-service-copy"><strong>Admisión hospitalaria</strong><small>Registrar un ingreso</small></span><span class="hosp-chevron">{}</span></a></li>"#, icono("clipboard2-plus"), icono("arrow-right")).unwrap();
    }
    for &(area, nombre, descripcion, simbolo, tono) in areas {
        write!(html, r#"<li data-hosp-area="{area}"><a class="hosp-home-service hosp-{tono}" href="/hospital/servicios/{area}">
            <span class="hosp-service-icon">{}</span>
            <span class="hosp-service-copy"><strong>{nombre}</strong><small>{descripcion}</small></span>
            <span class="hosp-chevron">{}</span></a><div data-hosp-orden-controles hidden><button type="button" class="amb-btn amb-small" data-hosp-orden-mover="-1" aria-label="Subir {nombre}">↑</button> <button type="button" class="amb-btn amb-small" data-hosp-orden-mover="1" aria-label="Bajar {nombre}">↓</button></div></li>"#, icono(simbolo), icono("arrow-right")).unwrap();
    }
    html.push_str("</ul></section></div></main>");
    documento("Área médica y hospitalización", html)
}

pub(super) fn censo(
    usuario: &str,
    ambulatorio: bool,
    unidad: Unidad,
    estancias: Vec<Estancia>,
    pagina: u32,
    filtro: &super::listado::Filtros<'_>,
    egresadas: bool,
    ficha: bool,
) -> Html<String> {
    use super::listado;
    let nombre = unidad.nombre();
    let ruta = format!("/hospital/servicios/{}", unidad.clave());
    let mut html = entrada_listado(usuario, ambulatorio, unidad.clave(), nombre);
    let registros = format!("{ruta}/registros");
    let activos = format!("{ruta}?censo=activas");
    let egresos = format!("{ruta}?censo=egresadas");
    let censo = if egresadas { "egresadas" } else { "activas" };
    let simbolo = ficha_listado(unidad.clave()).2;
    let mut accesos = vec![
        (registros.as_str(), "Solicitudes y resultados", "Consultar registros del servicio", "clipboard2-plus"),
        (activos.as_str(), "Estancias activas", "Pacientes que permanecen en la unidad", "bed"),
        (egresos.as_str(), "Estancias egresadas", "Consultar atenciones finalizadas", "file-earmark-text"),
    ];
    if unidad.clave() == "cirugia" {
        accesos.insert(0, ("/hospital/servicios/cirugia?vista=agenda", "Agenda quirúrgica", "Programación, quirófanos y seguimiento", "calendar-week"));
    }
    listado::accesos(&mut html, ("Censo de pacientes", "Estancias de esta unidad", simbolo), &accesos);
    listado::filtros(&mut html, &ruta, filtro, "Paciente o identificación", true, &[("censo", "Estancia", listado::ESTANCIAS, censo)], None);
    listado::resultados(&mut html, "Censo de pacientes", &filtro.periodo());
    if estancias.is_empty() {
        listado::vacio(&mut html, "Sin estancias para estos filtros", simbolo);
    } else {
        html.push_str(
            r#"<div class="amb-table-wrap"><table class="amb-table"><thead><tr>
            <th>Paciente</th><th>Ingreso</th><th>Cama</th></tr></thead><tbody>"#,
        );
        for estancia in estancias.iter().take(20) {
            let paciente=escapar(&estancia.paciente);
            let celda=if ficha { format!(r#"<a href="/hospital/estancias/{}">{paciente}</a>"#,estancia.id) }
                else { paciente };
            let aviso = super::filiacion::aviso(Some(estancia.filiacion),true);
            write!(
                html,
                "<tr><td>{celda}{aviso}</td><td>{}</td><td>{}</td></tr>",
                escapar(&estancia.ingreso),
                escapar(estancia.cama.as_deref().unwrap_or("Sin asignar"))
            )
            .unwrap();
        }
        html.push_str("</tbody></table></div>");
    }
    paginacion(
        &mut html,
        &filtro.url(&ruta, &[("censo", censo)]),
        pagina,
        estancias.len() > 20,
    );
    html.push_str("</section></section></main>");
    documento(nombre, html)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::modulos::clinica::dominio::{FiltrosAgenda, VistaAgenda};

    #[test]
    fn mantiene_la_navegacion_local_y_escapa_los_datos_de_la_agenda() {
        let datos = Agenda {
            filtros: FiltrosAgenda {
                desde: "2026-12-03".into(),
                hasta: "2026-12-09".into(),
                ..Default::default()
            },
            turnos: vec![Turno {
                id: 1,
                inicio: "2026-12-03T09:00".into(),
                fin: "09:30".into(),
                paciente: "<Paciente>".into(),
                profesional: "Profesional".into(),
                tipo: "consulta".into(),
                estado: "agendado".into(),
                especialidad: String::new(),
                seguro: String::new(),
                revision: 1,
                id_profesional: 7,
                consultorio: None,
            }],
            conteos: vec![("confirmado".into(), 1)],
            pendientes: Some(0),
            profesional_elegido: None,
            dia_semana: 3,
        };
        let html = agenda(
            "Usuario",
            true,
            "2026-12-03",
            datos,
            VistaAgenda::Semana.consulta_paginacion(),
            false,
            true,
            true,
            true,
            true,
            2,
            &catalogos::Opciones::default(),
            false,
            None,
            &std::collections::HashMap::new(),
        )
        .0;
        assert!(html.contains(r#"href="/hospital""#));
        assert!(html.contains(r#"href="/ambulatorio?vista=semana&amp;pagina=1""#));
        assert!(html.contains("&lt;Paciente&gt;"));
        assert!(!html.contains("<Paciente>"));
        assert!(html.contains("1 agendados"));
        assert!(html.contains(r#"method="post" action="/ambulatorio/buscar""#));
        assert!(html.contains(r#"Nombres y apellidos<input name="amb_paciente" maxlength="160""#));
        assert!(html.contains(r#"href="/ambulatorio/recursos/horarios""#));
        assert!(html.contains(r#"action="/ambulatorio/turnos/1/reprogramar""#));
        assert!(html.contains(r#"name="revision" value="1""#));
        assert!(html.contains(r#"name="inicio" type="datetime-local" value="2026-12-03T09:00""#));
    }

    #[test]
    fn limita_los_servicios_y_la_recepcion_segun_el_permiso() {
        let html = hospital("Usuario", false, "2026-12-03", None, false, &[], |area| area == "uci").0;
        assert!(html.contains("<strong>UCI</strong>"));
        assert!(html.contains(r#"href="/hospital/servicios/uci""#));
        assert!(!html.contains("<strong>Emergencia</strong>"));
        assert!(!html.contains(r#"href="/hospital/recepcion""#));
        assert!(!html.contains(r#"href="/ambulatorio""#));
    }

    #[test]
    fn muestra_iconos_y_accesos_del_catalogo_hospitalario() {
        let html = hospital("Usuario", true, "2026-12-09", Some(&[]), true, &[], |_| true).0;
        for (area, _, _, icono, tono) in AREAS {
            let tarjeta = format!(r#"class="hosp-home-service hosp-{tono}" href="/hospital/servicios/{area}">"#);
            let contenido = html.split_once(&tarjeta).unwrap().1.split_once("</li>").unwrap().0;
            assert!(contenido.contains(&super::icono(icono)));
        }
        assert!(html.contains(&format!(r#"<span class="hosp-reception-icon">{}"#, icono("bed"))));
        assert!(!html.contains("aria-disabled"));
        let portada = portada_modulo("cirugia", "Cirugía", "/hospital", "Volver");
        assert!(portada.contains("Programación y seguimiento quirúrgico"));
    }
}
