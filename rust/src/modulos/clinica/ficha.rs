use std::fmt::Write;

use axum::response::Html;
use serde_json::Value;

use crate::vista_acceso::escapar;

use super::{
    cifrado::CifradoClinico,
    consulta::{Nota, TIPOS_DIAGNOSTICO, Tipo, lista_codigos},
    perfil, receta, registro,
    dominio::{
        ContenidoFicha, ESTADOS, IdentidadClinica, PanelClinico, PanelFicha, RegistroClinico,
        SECCIONES_CLINICAS, TIPOS, Turno,
    },
    vista::{cabecera_agenda, dia, documento, etiqueta, fecha_turno, icono, tarjeta},
};

#[derive(Default)]
pub(super) struct NotasFicha {
    pub aviso_filiacion: String,
    pub resumen: Option<Value>,
    pub perfil: Option<perfil::Perfil>,
    pub antecedentes: Vec<(String, Value)>,
    pub alergias: Option<Vec<String>>,
    pub medicacion_activa: Option<Vec<String>>,
    pub consulta: Option<Nota>,
    pub evolucion: Option<Nota>,
    pub editar_consulta: bool,
    pub editar_evolucion: bool,
    pub error_consulta: bool,
    pub error_evolucion: bool,
    pub codigos: Vec<(String, String)>,
    pub codigos_evolucion: Vec<(String, String)>,
    pub escritura: bool,
    pub escritura_triaje: bool,
    pub actor: u64,
    pub administrador: bool,
    pub estado: String,
    pub tipos_registro: Vec<&'static str>,
    pub opciones: registro::Opciones,
    pub examenes_favoritos: Vec<super::dominio::RecursoClinico>,
}

pub(super) fn pagina(
    usuario: &str,
    hospital: bool,
    turno: &Turno,
    identidad: &IdentidadClinica,
    trabajo: &PanelClinico,
    consulta: Option<&PanelClinico>,
    conteos: &[(RegistroClinico, u64, u64)],
    proximo: Option<&Turno>,
    puede_atender: bool,
    cifrado: Option<&CifradoClinico>,
    notas: &NotasFicha,
) -> Html<String> {
    let mut html = cabecera_agenda(usuario, hospital);
    html.push_str(r#"<nav class="amb-ficha-shortcuts" aria-label="Accesos de consultorios">"#);
    for (ruta, titulo, icono) in [
        ("/ambulatorio", "Agenda del día", "calendar"),
        ("/ambulatorio#turnos", "Pacientes del día", "users"),
        ("/ambulatorio?vista=laboratorio", "Laboratorio", "droplet"),
    ] {
        html.push_str(&tarjeta(ruta, titulo, "", icono));
    }
    html.push_str(&tarjeta(&format!("{}?turno={}", super::seguimiento::RUTA, turno.id),
        "Seguimiento del paciente", "Resultados e interconsultas", "clipboard2-plus"));
    html.push_str(&tarjeta(&super::medicacion::ruta(turno.id), "Medicación activa", "Tratamientos e historial", "capsule"));
    write!(html, r#"</nav><a class="amb-back amb-inline-action" href="/ambulatorio">{} Volver a la agenda</a>"#, icono("arrow-left")).unwrap();
    encabezado(&mut html, turno, identidad, puede_atender, notas.perfil.as_ref());
    html.push_str(&notas.aviso_filiacion);

    let principal = trabajo.panel;
    let paralelo = consulta.map(|panel| panel.panel);
    let abierta = if paralelo.is_some() { "" } else { " open" };
    let vista = if paralelo.is_some() {
        "dividida"
    } else {
        "habitual"
    };
    write!(html, r#"<div class="amb-ficha-grid amb-ficha-movil" data-ficha-nativa data-ficha-vista="{vista}" data-panel-activo="{}">
        <div class="amb-stack amb-ficha-contenido"><details class="amb-selector-resumen" data-selector-ficha{abierta}>
        {}<div id="resumen-paciente" class="amb-contexto-clinico amb-stack" role="region" aria-label="Resumen del paciente">"#,
        principal.clave(), barra("contact", "Resumen del paciente")).unwrap();
    resumen_paciente(&mut html, turno, identidad, proximo, notas, paralelo);
    antecedentes_paciente(&mut html, turno.id, &notas.antecedentes, notas.escritura && (turno.id_profesional == notas.actor || notas.administrador) && registro::permitido("antecedentes", &turno.estado));
    if let Some((triaje, _, _)) = conteos.iter().find(|(registro, _, _)| registro.tipo == "triaje")
        && let Some(datos) = abrir_registro(triaje, cifrado)
    {
        write!(html, r#"<section class="amb-panel"><div class="amb-panel-head"><h2>Último triaje</h2>
            <a class="amb-inline-action" href="/ambulatorio/turnos/{}?panel=triaje#panel-clinico">Ver triaje e historial</a></div>
            <div class="amb-triaje-preview"><small>{} · {}</small>"#, turno.id, escapar(&triaje.autor), escapar(&triaje.fecha)).unwrap();
        mediciones_triaje(&mut html, &datos);
        html.push_str("</div></section>");
    }
    write!(html, r#"</div></details><div id="panel-clinico">{}</div></div>"#,
        panel_html(turno.id, trabajo, principal, paralelo, false, cifrado, notas)).unwrap();
    inicio_indice_movil(&mut html, abierta, "Secciones clínicas");

    for seccion in SECCIONES_CLINICAS {
        let registros = conteos
            .iter()
            .filter(|(registro, _, _)| seccion.tipos.contains(&registro.tipo.as_str()));
        let total = registros.clone().map(|(_, total, _)| total).sum::<u64>();
        let anterior = registros
            .max_by_key(|(_, _, id)| id)
            .map(|(registro, _, _)| {
                let contenido = abrir_registro(registro, cifrado);
                let detalle = contenido.as_ref().and_then(|datos| titulo_registro(&registro.tipo, datos))
                    .unwrap_or_else(|| registro_nombre(&registro.tipo).into());
                let breve = detalle.chars().take(160).collect::<String>();
                let titulo = if detalle.chars().nth(160).is_some() { format!("{breve}…") } else { breve };
                detalle_tarjeta(&titulo, &registro.fecha, &registro.autor)
            });
        let cantidad = match total {
            0 => "Sin registros".into(),
            1 => "1 registro".into(),
            total => format!("{total} registros"),
        };
        tarjeta_clinica(
            &mut html,
            turno.id,
            PanelFicha::Seccion(seccion),
            principal,
            paralelo,
            seccion.icono,
            anterior,
            &cantidad,
        );
    }
    let proxima = proximo.map(|cita| {
        detalle_tarjeta(
            etiqueta(TIPOS, &cita.tipo),
            &fecha_turno(&cita.inicio),
            &cita.profesional,
        )
    });
    tarjeta_clinica(
        &mut html,
        turno.id,
        PanelFicha::Proximos,
        principal,
        paralelo,
        "calendar",
        proxima,
        if proximo.is_some() {
            "Próximo turno"
        } else {
            "Sin turnos próximos"
        },
    );
    cerrar_indice_movil(&mut html, "resumen-paciente-encabezado", "Navegación rápida de la historia clínica");
    if let (Some(consulta), Some(paralelo)) = (consulta, paralelo) {
        write!(
            html,
            r#"<div id="panel-consulta">{}</div>"#,
            panel_html(turno.id, consulta, principal, Some(paralelo), true, cifrado, notas)
        )
        .unwrap();
    } else {
        html.push_str(r#"<div id="panel-consulta" hidden></div>"#);
    }
    html.push_str("</div></main></div>");
    documento("Ficha clínica", html)
}

pub(super) fn barra(simbolo: &str, nombre: &str) -> String {
    format!(
        r#"<summary class="amb-selector-secciones-titulo">{}<strong>{nombre}</strong>{}</summary>"#,
        icono(simbolo),
        icono("chevron-down")
    )
}

pub(super) fn inicio_indice_movil(html: &mut String, abierta: &str, titulo: &str) {
    write!(html,r#"<aside class="amb-stack amb-indice-clinico"><details class="amb-selector-secciones" data-selector-ficha data-clinica-selector{abierta}>
        <summary class="amb-selector-secciones-titulo">{}<strong class="amb-movil-secciones-escritorio">{}</strong><strong class="amb-movil-secciones-movil">Secciones</strong>{}</summary>
        <div class="amb-movil-menu"><div class="amb-movil-filtro"><label for="clinica-buscar-seccion">Secciones clínicas</label>
        <div>{}<input id="clinica-buscar-seccion" type="search" placeholder="Buscar sección" autocomplete="off" data-clinica-buscar></div></div>
        <p class="amb-muted amb-movil-sin-secciones" role="status" data-clinica-sin-secciones hidden>Sin secciones que coincidan.</p>
        <nav class="amb-card-grid" aria-label="{}">"#, icono("grid"), escapar(titulo), icono("chevron-down"), icono("search"), escapar(titulo)).unwrap();
}

pub(super) fn cerrar_indice_movil(html: &mut String, resumen: &str, etiqueta: &str) {
    write!(html,r##"</nav></div></details><nav class="amb-movil-accesos" aria-label="{}">
        <a href="#{}" class="amb-movil-acceso">{}<span>Resumen</span></a>
        <a href="#panel-clinico" class="amb-movil-acceso" data-clinica-ir-registro>{}<span>Registro</span></a>
        <a href="#panel-consulta" class="amb-movil-acceso" data-clinica-ir-consulta>{}<span>Consulta</span></a>
        </nav></aside>"##, escapar(etiqueta), escapar(resumen), icono("contact"), icono("clipboard2-plus"), icono("eye")).unwrap();
}
fn detalle_tarjeta(titulo: &str, fecha: &str, autor: &str) -> String {
    format!(
        r#"<div class="amb-card-ultimo"><strong>{}</strong><span>{} · {}</span></div>"#,
        escapar(titulo),
        escapar(fecha),
        escapar(autor)
    )
}

fn tarjeta_clinica(
    html: &mut String,
    id: u64,
    panel: PanelFicha,
    principal: PanelFicha,
    consulta: Option<PanelFicha>,
    simbolo: &str,
    detalle: Option<String>,
    cantidad: &str,
) {
    let activa = panel.clave() == principal.clave();
    let observada = consulta.is_some_and(|consulta| consulta.clave() == panel.clave());
    let destino = if activa { PanelFicha::Resumen } else { panel };
    let enlace_trabajo = url(id, destino, consulta, 1);
    let trabajo = if matches!(principal, PanelFicha::Resumen) { panel } else { principal };
    let enlace_consulta = url(id, trabajo, Some(panel), 1);
    let nombre = panel.nombre();
    let estado = if activa || observada {
        " amb-card-open"
    } else {
        ""
    };
    let activa = if activa {
        format!(r#" aria-current="page" aria-label="Cerrar {nombre}""#)
    } else {
        String::new()
    };
    let observada = if observada {
        r#" aria-current="page""#
    } else {
        ""
    };
    write!(html, r#"<div class="amb-clinical-card{estado}" data-tarjeta-clinica="{}">
        <a class="amb-card-principal" href="{enlace_trabajo}#panel-clinico" aria-controls="panel-clinico"{activa}>
            <span class="amb-clinical-head"><span class="amb-icon-tile">{}</span><strong>{nombre}</strong></span>
            <div class="amb-card-resumen">{}<small>{cantidad}</small></div><span class="amb-plus amb-card-plus" aria-hidden="true"></span></a>
        <a class="amb-card-ver" href="{enlace_consulta}#panel-consulta"{observada} aria-controls="panel-consulta" aria-label="Consultar {nombre} en el panel derecho" title="Consultar en paralelo">{}</a></div>"#,
        panel.clave(), icono(simbolo), detalle.unwrap_or_default(), icono("eye")).unwrap();
}

fn url(id: u64, principal: PanelFicha, consulta: Option<PanelFicha>, pagina: u32) -> String {
    let mut ruta = format!(
        "/ambulatorio/turnos/{id}?panel={}",
        consulta.unwrap_or(principal).clave()
    );
    if consulta.is_some() {
        write!(
            ruta,
            "&amp;vista=dividida&amp;principal={}",
            principal.clave()
        )
        .unwrap();
    }
    if pagina > 1 {
        write!(ruta, "&amp;page={pagina}").unwrap();
    }
    ruta
}

fn encabezado(
    html: &mut String, turno: &Turno, datos: &IdentidadClinica, puede_atender: bool,
    perfil: Option<&perfil::Perfil>,
) {
    let edad = match (datos.meses_edad, datos.dias_edad) {
        (Some(meses), _) if meses >= 12 => {
            let (anios, restantes) = (meses / 12, meses % 12);
            let mut edad = format!("{anios} {}", if anios == 1 { "año" } else { "años" });
            if anios < 5 && restantes > 0 {
                write!(
                    edad,
                    ", {restantes} {}",
                    if restantes == 1 { "mes" } else { "meses" }
                )
                .unwrap();
            }
            edad
        }
        (Some(meses), _) if meses > 0 => {
            format!("{meses} {}", if meses == 1 { "mes" } else { "meses" })
        }
        (_, Some(dias)) => format!("{dias} {}", if dias == 1 { "día" } else { "días" }),
        _ => "Sin registrar".into(),
    };
    let nacimiento = datos
        .nacimiento
        .as_deref()
        .filter(|_| datos.dias_edad.is_some())
        .map_or_else(String::new, |fecha| format!(" · Nació el {}", dia(fecha)));
    let id = turno.id;
    let valor = |campo| perfil.and_then(|perfil| perfil.datos.get(campo)).and_then(Value::as_str);
    let sexo = perfil::SEXOS.iter().find(|(clave, _)| valor("sexo") == Some(*clave))
        .map_or("Sin registrar", |(_, etiqueta)| *etiqueta);
    let sangre = valor("sangre");
    let sangre = mostrar(sangre.unwrap_or_default());
    write!(html, r#"<section id="resumen-paciente-encabezado" class="amb-hero amb-patient"><div class="amb-identidad">
        <span class="amb-hero-label">Historia clínica</span><h1>{}</h1><p>{}{nacimiento}</p>
        <dl class="amb-identidad-datos"><div title="Edad al momento de la visita"><dt>Edad</dt><dd>{edad}</dd></div>
        <div><dt>Sexo registrado</dt><dd>{sexo}</dd></div><div><dt>Grupo sanguíneo</dt><dd>{sangre}</dd></div></dl></div>
        <div class="amb-patient-actions"><a class="amb-btn amb-small amb-btn-on-blue" href="{}#panel-clinico">{} Historia completa</a>
        <a class="amb-btn amb-small amb-btn-on-blue" href="{}#panel-clinico">{} Bitácora</a>
        <span class="amb-badge amb-patient-state amb-{}">{}</span>"#,
        escapar(&turno.paciente), escapar(datos.identificacion.as_deref().unwrap_or_default()),
        url(id, PanelFicha::Historia, None, 1), icono("file-earmark-text"),
        url(id, PanelFicha::Bitacora, None, 1), icono("clock"), escapar(&turno.estado),
        escapar(etiqueta(ESTADOS, &turno.estado))).unwrap();
    if puede_atender {
        let accion = match turno.estado.as_str() {
            "espera" => Some(("atencion", "Iniciar atención")),
            "atencion" => Some(("atendido", "Cerrar atención")),
            _ => None,
        };
        if let Some((estado, texto)) = accion {
            write!(html, r#"<form method="post" action="/ambulatorio/turnos/{id}/atencion">
                <button class="amb-btn amb-primary" name="estado" value="{estado}" type="submit" data-confirmar-turno>{texto}</button></form>"#).unwrap();
        }
    }
    html.push_str("</div></section>");
}

pub(super) fn antecedentes_paciente(html: &mut String, turno: u64, antecedentes: &[(String, Value)], editar: bool) {
    write!(html, r#"<section class="amb-panel amb-antecedentes"><header class="amb-panel-head">
        <h2>Antecedentes del paciente</h2><a class="amb-inline-action" href="/ambulatorio/turnos/{turno}?panel=antecedentes#panel-clinico">Ver historial</a>
        </header><div class="amb-antecedentes-grid">"#).unwrap();
    for (clave, titulo) in [
        ("patologicos", "Patológicos"), ("familiares", "Familiares"), ("quirurgicos", "Quirúrgicos"),
        ("ginecologicos", "Ginecológicos"), ("pediatricos", "Pediátricos"), ("farmacologicos", "Farmacológicos"),
        ("clinicos", "Clínicos"), ("traumatologicos", "Traumatológicos"), ("otros", "Otros antecedentes"),
        ("habitos", "Hábitos"), ("observaciones_generales", "Observaciones generales"),
        ("observaciones_administrativas", "Observaciones administrativas"),
    ] {
        let detalle = antecedentes.iter().find(|(categoria, _)| categoria == clave)
            .and_then(|(_, datos)| datos["amb_detalle"].as_str()).filter(|texto| !texto.is_empty());
        write!(html, r#"<article class="amb-antecedente"><strong>{titulo}</strong><p>{}</p>"#,
            escapar(detalle.unwrap_or("Sin registro en esta categoría"))).unwrap();
        if editar {
            write!(html,r#"<a class="amb-inline-action" href="/ambulatorio/turnos/{turno}/antecedentes/{clave}">{} Editar</a>"#,icono("edit")).unwrap();
        }
        html.push_str("</article>");
    }
    html.push_str("</div></section>");
}

fn resumen_paciente(
    html: &mut String,
    turno: &Turno,
    datos: &IdentidadClinica,
    proximo: Option<&Turno>,
    notas: &NotasFicha,
    paralelo: Option<PanelFicha>,
) {
    let atencion = format!(
        "{} · {}",
        etiqueta(TIPOS, &turno.tipo),
        fecha_turno(&turno.inicio)
    );
    html.push_str(r#"<section class="amb-panel amb-patient-details"><div class="amb-panel-head"><h2>Datos principales del paciente</h2>"#);
    if notas.escritura && notas.perfil.is_some() && registro::permitido("datos_clinicos", &turno.estado) {
        let panel = PanelFicha::desde("antecedentes").unwrap();
        write!(html, r#"<a class="amb-inline-action" href="{}#panel-clinico">{} Editar datos clínicos</a>"#,
            url(turno.id, panel, paralelo, 1), icono("contact")).unwrap();
    }
    html.push_str(r#"</div><div class="amb-patient-strip">"#);
    for (etiqueta, valor) in [
        ("Atención", atencion.as_str()),
        ("Profesional", turno.profesional.as_str()),
        (
            "Consultorio",
            turno.consultorio.as_deref().unwrap_or_default(),
        ),
        ("Seguro o convenio", turno.seguro.as_str()),
    ] {
        write!(
            html,
            "<span><small>{etiqueta}</small><strong>{}</strong></span>",
            mostrar(valor)
        )
        .unwrap();
    }
    if datos.cortesia {
        html.push_str("<span>Cortesía</span>");
    }
    let alergias = notas.alergias.as_deref().unwrap_or_default();
    let destacado = if alergias.is_empty() { "" } else { " amb-allergy-note" };
    write!(html, r#"</div><div class="amb-allergy{destacado}">{}<div><strong>Alergias</strong>"#,
        icono("shield-plus")).unwrap();
    if !alergias.is_empty() {
        html.push_str(r#"<ul class="amb-allergy-list">"#);
        for alergia in alergias {
            write!(html, "<li>{}</li>", escapar(alergia)).unwrap();
        }
        html.push_str("</ul>");
    } else if notas.alergias.is_some() {
        html.push_str("<p>Sin información disponible.</p>");
    } else {
        html.push_str("<p>El registro de alergias no está disponible.</p>");
    }
    let panel = PanelFicha::desde("antecedentes").unwrap();
    let ruta = url(turno.id, panel, paralelo, 1);
    html.push_str(r#"</div><div class="amb-allergy-actions">"#);
    if notas.escritura && registro::permitido("alergias", &turno.estado) {
        write!(html, r#"<a class="amb-inline-action" href="{ruta}#agregar-alergia">Agregar alergia</a>"#).unwrap();
    }
    write!(html, r#"<a class="amb-inline-action" href="{ruta}#panel-clinico">Ver alergias e historial</a></div></div>
        <details class="amb-filiacion"><summary><span>{} Contacto y domicilio</span><span class="amb-plus" aria-hidden="true"></span></summary><dl class="amb-filiacion-grid">"#,
        icono("contact")).unwrap();
    for (etiqueta, valor) in [
        ("Teléfono", &datos.telefono),
        ("Celular", &datos.celular),
        ("Correo electrónico", &datos.correo),
        ("Dirección", &datos.direccion),
        ("Ciudad", &datos.ciudad),
        ("Urbanización", &datos.urbanizacion),
        ("Etapa", &datos.etapa),
        ("Manzana", &datos.manzana),
        ("Villa", &datos.villa),
        ("Referencia", &datos.referencia),
    ] {
        if valor.is_some()
            || matches!(
                etiqueta,
                "Teléfono" | "Celular" | "Correo electrónico" | "Dirección"
            )
        {
            write!(
                html,
                "<div><dt>{etiqueta}</dt><dd>{}</dd></div>",
                mostrar(valor.as_deref().unwrap_or_default())
            )
            .unwrap();
        }
    }
    write!(html, r#"</dl></details></section><section class="amb-panel amb-visita" data-nota-resumen><div class="amb-panel-head"><h2>Visita y plan de esta atención</h2>
        <a class="amb-inline-action" href="/ambulatorio/turnos/{}?panel=consulta#panel-clinico">{} Consulta y evoluciones</a></div>"#,
        turno.id, icono("activity")).unwrap();
    if let Some(nota) = notas.resumen.as_ref() {
        detalle_nota(html, nota, Tipo::Consulta, "amb-visita-datos");
    } else {
        html.push_str(r#"<p class="amb-visita-aviso amb-muted">Aún no hay una nota de consulta completa disponible para esta visita.</p>"#);
    }
    if let Some(cita) = proximo {
        write!(html, r#"<p class="amb-visita-aviso"><strong>Próximo turno programado</strong> · {} · {}</p>"#,
            escapar(&fecha_turno(&cita.inicio)), escapar(&cita.profesional)).unwrap();
    }
    html.push_str(r#"<div class="amb-visita-enlaces">"#);
    for clave in ["ordenes", "recetas", "antecedentes", "proximos"] {
        let panel = PanelFicha::desde(clave).unwrap();
        write!(
            html,
            r#"<a class="amb-inline-action" href="{}#panel-clinico">{}</a>"#,
            url(turno.id, panel, None, 1),
            panel.nombre()
        )
        .unwrap();
    }
    html.push_str("</div></section>");
}

fn mostrar(texto: &str) -> String {
    let texto = texto.trim();
    if texto.is_empty() || texto == "." {
        "Sin registrar".into()
    } else {
        escapar(texto)
    }
}

fn panel_html(
    id: u64,
    seleccion: &PanelClinico,
    principal: PanelFicha,
    consulta: Option<PanelFicha>,
    derecha: bool,
    cifrado: Option<&CifradoClinico>,
    notas: &NotasFicha,
) -> String {
    let mut html = format!(
        r#"<section class="amb-panel amb-records"><div class="amb-panel-head"><h2>{}</h2>"#,
        seleccion.panel.nombre()
    );
    if derecha || !matches!(principal, PanelFicha::Resumen) {
        let (ruta, accion, icono_accion) = if derecha {
            (url(id, principal, None, 1), "Cerrar consulta", "x-circle")
        } else {
            (url(id, PanelFicha::Resumen, consulta, 1), "Resumen", "grid")
        };
        write!(html, r#"<a class="amb-btn amb-small amb-btn-on-blue" href="{ruta}#panel-clinico">{} {accion}</a>"#, icono(icono_accion)).unwrap();
    }
    html.push_str("</div>");
    if !derecha && matches!(seleccion.panel, PanelFicha::Seccion(_)) {
        html.push_str(r#"<div class="amb-create-list">"#);
        if notas.editar_consulta && !notas.error_consulta {
            formulario_nota(&mut html, id, Tipo::Consulta, notas.consulta.as_ref(), &notas.codigos, true);
        }
        if notas.editar_evolucion && !notas.error_evolucion {
            formulario_nota(&mut html, id, Tipo::Evolucion, notas.evolucion.as_ref(), &notas.codigos_evolucion, !notas.editar_consulta);
        }
        for tipo in &notas.tipos_registro {
            formulario_registro(&mut html, id, seleccion.panel.clave(), tipo, notas);
        }
        if notas.error_consulta || notas.error_evolucion {
            html.push_str(r#"<p class="amb-muted">No se pudo abrir una de las notas para edición.</p>"#);
        } else if cifrado.is_none() {
            html.push_str(r#"<p class="amb-muted">La lectura y edición de las notas requiere configurar el cifrado clínico.</p>"#);
        } else if notas.tipos_registro.is_empty() && !notas.editar_consulta && !notas.editar_evolucion {
            let escritura = notas.escritura || (seleccion.panel.clave() == "triaje" && notas.escritura_triaje);
            let mensaje = match (escritura, notas.estado.as_str()) {
                (false, _) => "Tu acceso a esta atención es de lectura.",
                (_, "agendado" | "confirmado") if seleccion.panel.clave() == "triaje" => "Registra la llegada para tomar el triaje.",
                (_, "agendado" | "confirmado") => "Registra la llegada e inicia la atención para agregar registros.",
                (_, "espera") => "Inicia la atención para agregar registros en esta sección.",
                (_, "atendido") => "La atención está cerrada. Esta sección queda disponible para consulta.",
                _ => "El estado del turno permite consultar los registros de esta sección.",
            };
            write!(html, r#"<p class="amb-clinical-status">{mensaje}</p>"#).unwrap();
        }
        html.push_str("</div>");
    }
    let hay_mas = match &seleccion.contenido {
        ContenidoFicha::Registros(registros) => {
            write!(html, r#"<div class="amb-record-list" data-historial-clinico="{}">"#, seleccion.panel.clave()).unwrap();
            if seleccion.panel.clave() == "banco-imagenes" {
                write!(html, r#"<a class="amb-inline-action" href="/ambulatorio/turnos/{id}?panel=imagenes#panel-clinico">Imágenes y estudios diagnósticos</a>"#).unwrap();
            }
            if registros.is_empty() {
                html.push_str(r#"<p class="amb-muted">No hay registros en esta sección.</p>"#);
            } else {
                let mut recetas_con_impresion = std::collections::HashSet::new();
                for registro in registros.iter().take(15) {
                    if seleccion.panel.clave() == "recetas" && cifrado.is_some()
                        && recetas_con_impresion.insert(registro.turno)
                    {
                        let etiqueta = if registro.turno == id { "Imprimir receta de esta atención" } else { "Imprimir receta anterior" };
                        write!(html, r#"<a class="amb-btn amb-small" href="/ambulatorio/turnos/{}/receta/imprimir" target="_blank" rel="noopener">{etiqueta}</a>"#, registro.turno).unwrap();
                    }
                    let datos = abrir_registro(registro, cifrado);
                    let tipo = match registro.tipo.as_str() {
                        "consulta" => Some(Tipo::Consulta),
                        "evolucion" => Some(Tipo::Evolucion),
                        _ => None,
                    };
                    let titulo = datos.as_ref().and_then(|datos| titulo_registro(&registro.tipo, datos))
                        .unwrap_or_else(|| registro_nombre(&registro.tipo).into());
                    write!(html, r#"<article class="amb-record amb-visita-historial" data-registro-id="{}"><strong>{}</strong><p>{} · {}</p>"#,
                        registro.id, escapar(&titulo), escapar(&registro.autor), escapar(&registro.fecha)).unwrap();
                    if let (Some(datos), Some(tipo)) = (&datos, tipo) {
                        html.push_str(r#"<details><summary>Ver nota</summary>"#);
                        detalle_nota(&mut html, datos, tipo, "amb-record-body");
                        html.push_str("</details>");
                    } else if tipo.is_some() {
                        html.push_str(r#"<small class="amb-muted">Contenido de la nota no disponible.</small>"#);
                    } else if let Some(datos) = &datos {
                        if registro.tipo == "triaje" {
                            mediciones_triaje(&mut html, datos);
                        }
                        if registro.tipo == "receta" {
                            receta::detalle_pauta(&mut html, datos);
                        }
                        if registro.tipo == "alergias" {
                            for clasificacion in registro::clasificacion_alergia(datos) {
                                write!(html, r#"<span class="amb-badge">{}</span> "#, escapar(&clasificacion)).unwrap();
                            }
                        }
                        if let Some(texto) = datos["amb_detalle"].as_str().filter(|texto| !texto.is_empty()) {
                            write!(html, r#"<p class="amb-triaje-nota">{}</p>"#, escapar(texto)).unwrap();
                        }
                        if registro.tipo == "cobertura" {
                            html.push_str(r#"<dl class="amb-record-body">"#);
                            for &(campo, etiqueta) in registro::COBERTURA {
                                if let Some(valor) = datos[campo].as_str().filter(|texto| !texto.is_empty()) {
                                    write!(html, "<div><dt>{etiqueta}</dt><dd>{}</dd></div>", escapar(valor)).unwrap();
                                }
                            }
                            html.push_str("</dl>");
                        }
                        if let Some((_, etiqueta)) = registro::SUBTIPOS.iter().find(|(clave, _)| datos["subtipo_procedimiento"].as_str() == Some(clave)) {
                            write!(html, "<p>{etiqueta}</p>").unwrap();
                        }
                    }
                    if matches!(registro.tipo.as_str(), "orden_lab" | "orden_imagen" | "orden_proc" | "orden_biopsia") {
                        let (clase, estado) = if registro.resultado.is_some() { ("atendido", "Con resultado") } else { ("espera", "Pendiente") };
                        write!(html, r#"<span class="amb-badge amb-{clase}">{estado}</span>"#).unwrap();
                    }
                    if registro.tipo == "orden_lab"
                        && let (Some(cifrado), Some(resultado), Some(contenido)) =
                            (cifrado, registro.resultado, registro.contenido_resultado.as_deref())
                        && let Ok(datos) = cifrado.abrir(contenido)
                    {
                        let titulo = datos["amb_titulo"].as_str().unwrap_or("Resultado de laboratorio");
                        let detalle = datos["amb_detalle"].as_str().unwrap_or_default();
                        write!(html, r#"<details class="amb-record"><summary>Ver resultado de laboratorio</summary><p><strong>{}</strong></p><p class="amb-triaje-nota">{}</p>"#,
                            escapar(titulo), escapar(detalle)).unwrap();
                        if registro.adjunto_resultado {
                            write!(html, r#"<a class="amb-inline-action" href="/ambulatorio/turnos/{}/adjuntos/{resultado}">Descargar resultado</a>"#, registro.turno).unwrap();
                        }
                        html.push_str("</details>");
                    }
                    if registro.adjunto {
                        let ruta = format!("/ambulatorio/turnos/{}/adjuntos/{}", registro.turno, registro.id);
                        if registro.tipo == "imagen_clinica" {
                            if seleccion.panel.clave() == "banco-imagenes" {
                                write!(html, "<p>Atención #{} · Imagen de procedimiento</p>", registro.turno).unwrap();
                                if let (Some(cifrado), Some(procedimiento)) = (cifrado, registro.procedimiento.as_deref())
                                    && let Ok(datos) = cifrado.abrir(procedimiento)
                                    && let Some(titulo) = datos["amb_titulo"].as_str()
                                {
                                    write!(html, "<p><strong>Procedimiento:</strong> {}</p>", escapar(titulo)).unwrap();
                                }
                            }
                            write!(html, r#"<a href="{ruta}?vista=1" target="_blank" rel="noopener" aria-label="Abrir imagen clínica"><img class="amb-estudio-img" src="{ruta}?vista=1" alt="Imagen clínica" loading="lazy"></a>"#).unwrap();
                        }
                        write!(html, r#"<a class="amb-inline-action" href="{ruta}">Descargar adjunto clínico</a>"#).unwrap();
                    }
                    let seguimiento = if super::seguimiento::etiqueta(&registro.tipo).is_some() {
                        Some(registro.id)
                    } else if matches!(registro.tipo.as_str(), "orden_lab" | "orden_imagen" | "orden_biopsia") {
                        registro.resultado
                    } else {
                        None
                    };
                    if let Some(seguimiento) = seguimiento {
                        write!(html, r#"<a class="amb-btn amb-small" href="{}/{seguimiento}">Seguimiento clínico</a>"#,
                            super::seguimiento::RUTA).unwrap();
                    }
                    if registro.turno != id {
                        write!(
                            html,
                            r#"<a class="amb-inline-action" href="{}">Ir al turno de origen</a>"#,
                            url(registro.turno, seleccion.panel, None, 1)
                        )
                        .unwrap();
                    }
                    if registro.tipo=="receta" && registro.turno == id && seleccion.panel.clave()=="recetas" && !derecha && notas.escritura
                        && notas.estado=="atencion" && (notas.administrador || notas.actor==registro.autor_id)
                    {
                        write!(html,r#"<button type="button" class="amb-btn amb-small" data-retirar-receta="/ambulatorio/turnos/{id}/recetas/{}">
                            Retirar medicamento</button><small role="status" data-estado-retiro></small>"#,registro.id).unwrap();
                    }
                    html.push_str("</article>");
                }
            }
            html.push_str("</div>");
            registros.len() > 15
        }
        ContenidoFicha::Bitacora(eventos) => {
            html.push_str(r#"<ol class="amb-timeline">"#);
            for (fecha, profesional, estado) in eventos {
                let paso = if estado == "reprogramado" {
                    "Reprogramado"
                } else {
                    etiqueta(ESTADOS, estado)
                };
                write!(
                    html,
                    "<li><strong>{}</strong><small>{} · {}</small></li>",
                    escapar(paso),
                    escapar(profesional),
                    escapar(fecha)
                )
                .unwrap();
            }
            html.push_str("</ol>");
            false
        }
        ContenidoFicha::Proximos(proximos) => {
            html.push_str(r#"<div class="amb-record-list">"#);
            if proximos.is_empty() {
                html.push_str(r#"<p class="amb-muted">No hay otros turnos programados.</p>"#);
            }
            for turno in proximos.iter().take(15) {
                write!(html, r#"<article class="amb-record amb-visita-historial"><strong>{} · {}</strong><p>{} · {}</p><a class="amb-inline-action" href="/ambulatorio/turnos/{}">Abrir ficha del turno</a></article>"#,
                    escapar(etiqueta(TIPOS, &turno.tipo)), escapar(&fecha_turno(&turno.inicio)), escapar(&turno.profesional),
                    escapar(etiqueta(ESTADOS, &turno.estado)), turno.id).unwrap();
            }
            html.push_str("</div>");
            proximos.len() > 15
        }
    };
    if seleccion.pagina > 1 || hay_mas {
        let (primario, secundario, ancla) = if derecha {
            (principal, consulta, "panel-consulta")
        } else {
            (seleccion.panel, None, "panel-clinico")
        };
        html.push_str(r#"<nav class="amb-panel-head" aria-label="Páginas de resultados">"#);
        if seleccion.pagina > 1 {
            write!(
                html,
                r#"<a class="amb-btn amb-small" href="{}#{ancla}">Anterior</a>"#,
                url(id, primario, secundario, seleccion.pagina - 1)
            )
            .unwrap();
        }
        if hay_mas && seleccion.pagina < 100_000 {
            write!(
                html,
                r#"<a class="amb-btn amb-small" href="{}#{ancla}">Siguiente</a>"#,
                url(id, primario, secundario, seleccion.pagina + 1)
            )
            .unwrap();
        }
        html.push_str("</nav>");
    }
    html.push_str("</section>");
    html
}

fn abrir_registro(registro: &RegistroClinico, cifrado: Option<&CifradoClinico>) -> Option<Value> {
    cifrado?.abrir(registro.contenido.as_deref()?).ok()
}

fn titulo_registro(tipo: &str, datos: &Value) -> Option<String> {
    if tipo == "alergias" {
        return registro::titulo_alergia(datos);
    }
    if tipo == "triaje" {
        let presion = datos["amb_presion_sistolica"].as_str().zip(datos["amb_presion_diastolica"].as_str())?;
        let mut titulo = format!("PA {}/{} mmHg", presion.0, presion.1);
        for (campo, etiqueta, unidad) in [
            ("amb_frecuencia_cardiaca", "FC", "lpm"), ("amb_saturacion", "SpO₂", "%"),
        ] {
            if let Some(valor) = datos[campo].as_str().filter(|valor| !valor.is_empty()) {
                write!(titulo, " · {etiqueta} {valor} {unidad}").unwrap();
            }
        }
        return Some(titulo);
    }
    if tipo == "consulta" && let Some(diagnostico) = datos["amb_diagnostico"].as_str().filter(|texto| !texto.is_empty()) {
        return Some(TIPOS_DIAGNOSTICO.iter().find(|(clave, _)| datos["amb_tipo_diagnostico"].as_str() == Some(clave))
            .map_or_else(|| diagnostico.to_owned(), |(_, etiqueta)| format!("{etiqueta} · {diagnostico}")));
    }
    let campos: &[&str] = match tipo {
        "consulta" => &["amb_motivo"], "cobertura" => &["amb_entidad_derivadora"], _ => &["amb_titulo"],
    };
    campos.iter().find_map(|campo| datos[*campo].as_str().filter(|texto| !texto.trim().is_empty())).map(str::to_owned)
}

fn mediciones_triaje(html: &mut String, datos: &Value) {
    html.push_str(r#"<dl class="amb-measurements">"#);
    for &(campo, etiqueta, unidad) in registro::MEDICIONES {
        if let Some(valor) = datos[campo].as_str().filter(|valor| !valor.is_empty()) {
            write!(html, "<div><dt>{etiqueta}</dt><dd>{} <span>{unidad}</span></dd></div>", escapar(valor)).unwrap();
        }
    }
    html.push_str("</dl>");
}

fn formulario_registro(html: &mut String, turno: u64, panel: &str, tipo: &str, notas: &NotasFicha) {
    let opciones = &notas.opciones;
    let perfil = notas.perfil.as_ref();
    let titulo = match tipo {
        "triaje" => "Registrar triaje".into(),
        "alergias" => "Agregar alergia".into(),
        "receta" => "Nueva receta".into(),
        "cobertura" => "Registrar o actualizar cobertura".into(),
        "datos_clinicos" => "Actualizar sexo y grupo sanguíneo".into(),
        "respaldo_cobertura" => "Adjuntar documento de respaldo".into(),
        _ => format!("Agregar {}", registro_nombre(tipo).to_lowercase()),
    };
    let abierta = if matches!(tipo, "triaje" | "alergias") { " open" } else { "" };
    write!(html, r#"<details class="amb-create"{abierta}><summary><span>{} {titulo}</span><span class="amb-plus" aria-hidden="true"></span></summary>"#, icono("clipboard2-plus")).unwrap();
    let orden = registro::orden_de(tipo);
    if orden.is_some_and(|orden| tipo != "procedimiento" && opciones.del_tipo(orden).next().is_none()) {
        html.push_str(r#"<p class="amb-clinical-status">Esta atención no tiene órdenes pendientes de este tipo.</p></details>"#);
        return;
    }
    if registro::requiere_procedimiento(tipo) && opciones.del_tipo("procedimiento").next().is_none() {
        html.push_str(r#"<p class="amb-clinical-status">Registra primero el informe del procedimiento.</p></details>"#);
        return;
    }
    if tipo == "datos_clinicos" && perfil.is_none() {
        html.push_str(r#"<p class="amb-clinical-status">No se pudo abrir el perfil para edición.</p></details>"#);
        return;
    }
    let ancla = if tipo == "alergias" { r#" id="agregar-alergia""# } else { "" };
    write!(html, r#"<form{ancla} method="post" action="/ambulatorio/turnos/{turno}/registros" class="amb-form" data-registro-clinico>
        <input type="hidden" name="tipo_registro" value="{tipo}">
        <input type="hidden" name="panel_registro" value="{panel}">
        <input type="hidden" name="clave" value="">"#).unwrap();
    if let Some(orden) = orden {
        selector_registro(html, "Orden relacionada", "id_orden", tipo != "procedimiento", opciones.del_tipo(orden));
    }
    if registro::requiere_procedimiento(tipo) {
        selector_registro(html, "Procedimiento", "id_procedimiento", true, opciones.del_tipo("procedimiento"));
    }
    match tipo {
        "datos_clinicos" => {
            if let Some(perfil) = perfil {
                let valor = |campo| perfil.datos.get(campo).and_then(Value::as_str).unwrap_or_default();
                write!(html, r#"<input type="hidden" name="amb_revision_datos_clinicos" value="{}"><div class="amb-triaje-form">"#, perfil.revision).unwrap();
                selector_perfil(html, "Sexo registrado", "amb_sexo_registrado", valor("sexo"), perfil::SEXOS.iter().copied());
                selector_perfil(html, "Grupo sanguíneo", "amb_grupo_sanguineo", valor("sangre"), perfil::GRUPOS.iter().map(|&grupo| (grupo, grupo)));
                selector_perfil(html, "Fuente del grupo sanguíneo", "amb_fuente_sangre", valor("fuente"), perfil::FUENTES.iter().copied());
                html.push_str("</div>");
            }
        }
        "triaje" => {
            html.push_str(r#"<div class="amb-triaje-form">"#);
            for &(campo, etiqueta, unidad) in registro::MEDICIONES {
                let maximo = if campo == "amb_saturacion" { r#" max="100""# } else { "" };
                write!(html, r#"<label>{etiqueta} ({unidad})<input type="number" name="{campo}" inputmode="decimal" min="0.01" step="any"{maximo}></label>"#).unwrap();
            }
            html.push_str(r#"</div><label>Observaciones<textarea name="amb_detalle" rows="3" maxlength="16000"></textarea></label>"#);
        }
        "cobertura" => {
            let (revision, datos) = opciones.cobertura.as_ref().map_or((0, &Value::Null), |(id, datos)| (*id, datos));
            write!(html, r#"<input type="hidden" name="amb_revision_cobertura" value="{revision}"><div class="amb-triaje-form">"#).unwrap();
            for &(campo, etiqueta) in registro::COBERTURA {
                write!(html, r#"<label>{etiqueta}<input name="{campo}" maxlength="120" value="{}"></label>"#,
                    escapar(datos[campo].as_str().unwrap_or_default())).unwrap();
            }
            write!(html, r#"</div><label>Observaciones de cobertura<textarea name="amb_detalle" rows="3" maxlength="16000">{}</textarea></label>"#,
                escapar(datos["amb_detalle"].as_str().unwrap_or_default())).unwrap();
        }
        "respaldo_cobertura" => {
            selector_registro(html, "Tipo de documento", "amb_tipo_respaldo", true, registro::RESPALDOS.iter().copied());
            html.push_str(r#"<label>Observaciones<textarea name="amb_detalle" rows="3" maxlength="16000"></textarea></label>"#);
        }
        "alergias" => {
            selector_registro(html, "Tipo de alergia", "amb_tipo_alergia", true, registro::TIPOS_ALERGIA.iter().copied());
            selector_registro(html, "Gravedad de la reacción", "amb_gravedad_alergia", false, registro::GRAVEDADES_ALERGIA.iter().copied());
            selector_registro(html, "Verificación", "amb_verificacion_alergia", false, registro::VERIFICACIONES_ALERGIA.iter().copied());
            html.push_str(r#"<label>Alérgeno<input name="amb_titulo" maxlength="180" required></label>
                <label>Reacción u observaciones<textarea name="amb_detalle" rows="3" maxlength="2000"></textarea></label>"#);
        }
        "antecedentes" => {
            html.push_str(r#"<input type="hidden" name="revision" value="0">
                <label>Categoría<select name="categoria" data-select2-notificar required><option value="">Selecciona una categoría</option>"#);
            for &(clave, etiqueta) in registro::CATEGORIAS {
                let (revision, detalle) = opciones.antecedentes.iter().find(|(_, categoria, _)| categoria == clave)
                    .map_or((0, ""), |(id, _, datos)| (*id, datos["amb_observacion"].as_str().or_else(|| datos["amb_detalle"].as_str()).unwrap_or_default()));
                write!(html, r#"<option value="{clave}" data-revision="{revision}" data-detalle="{}">{etiqueta}</option>"#, escapar(detalle)).unwrap();
            }
            html.push_str(r#"</select></label><label>Observación<textarea name="amb_detalle" rows="5" maxlength="16000"></textarea></label>"#);
        }
        "receta" => {
            if let Some(alergias) = notas.alergias.as_ref().filter(|alergias| !alergias.is_empty()) {
                html.push_str(r#"<div class="amb-record"><strong>Alergias registradas</strong><ul>"#);
                for alergia in alergias {
                    write!(html, "<li>{}</li>", escapar(alergia)).unwrap();
                }
                html.push_str("</ul></div>");
            } else {
                html.push_str(r#"<p class="amb-clinical-status">Sin información de alergias en esta ficha.</p>"#);
            }
            html.push_str(r#"<div class="amb-record"><strong>Medicación activa registrada</strong>"#);
            match notas.medicacion_activa.as_deref() {
                Some([]) => html.push_str("<p>Sin registros de medicación activa.</p>"),
                Some(medicamentos) => {
                    html.push_str("<ul>");
                    for medicamento in medicamentos.iter().take(5) {
                        write!(html, "<li>{}</li>", escapar(medicamento)).unwrap();
                    }
                    html.push_str("</ul>");
                }
                None => html.push_str("<p>La medicación activa no está disponible en este momento.</p>"),
            }
            write!(html, r#"<a class="amb-btn amb-small" href="{}" target="_blank" rel="noopener">Abrir medicación del paciente</a></div>"#,
                super::medicacion::ruta(turno)).unwrap();
            html.push_str(r#"<label>Medicamento<select name="amb_medicamento" data-select2-url="/ambulatorio/catalogos/medicamentos"
                data-select2-min="2" data-select2-placeholder="Buscar medicamento" required><option></option></select></label>"#);
            receta::campos_pauta(html, "amb-triaje-form");
            html.push_str(r#"<label>Indicaciones adicionales<textarea name="amb_detalle" maxlength="16000" rows="3"></textarea></label>"#);
        }
        "orden_lab" => {
            if !notas.examenes_favoritos.is_empty() {
                html.push_str(r#"<label>Exámenes favoritos<select data-examen-favorito data-select2-notificar><option value="">Selecciona para agregar</option>"#);
                for favorito in &notas.examenes_favoritos {
                    write!(html, r#"<option value="{}" data-examen="{}">{}</option>"#,
                        favorito.id, escapar(&favorito.detalle), escapar(&favorito.nombre)).unwrap();
                }
                html.push_str("</select></label>");
            }
            html.push_str(r#"<label>Nombre de la orden<input name="amb_titulo" maxlength="180" required></label>
                <label>Exámenes e indicaciones<textarea name="amb_detalle" rows="5" maxlength="16000" required></textarea></label>"#);
        }
        _ => {
            if tipo == "procedimiento" {
                selector_registro(html, "Tipo de procedimiento", "subtipo_procedimiento", false, registro::SUBTIPOS.iter().copied());
            }
            html.push_str(r#"<label>Título<input name="amb_titulo" maxlength="180" required></label>
                <label>Detalle<textarea name="amb_detalle" rows="5" maxlength="16000" required></textarea></label>"#);
        }
    }
    if registro::admite_archivo(tipo) {
        let (label, formatos) = if tipo == "imagen_clinica" { ("Imagen (JPG o PNG, hasta 1,5 MB)", "image/jpeg,image/png") }
            else { ("Adjunto clínico (PDF, JPG o PNG, hasta 1,5 MB)", "application/pdf,image/jpeg,image/png") };
        let requerido = if registro::requiere_archivo(tipo) { " required" } else { "" };
        write!(html, r#"<label>{label}<input type="file" name="archivo_clinico" accept="{formatos}"{requerido}></label>"#).unwrap();
    }
    let texto = match tipo { "triaje" => "Guardar triaje", "receta" => "Guardar receta", _ => "Guardar registro" };
    write!(html, r#"<p class="amb-inline-status" role="status" data-registro-estado></p>
        <button class="amb-btn amb-primary" type="submit">{texto}</button></form></details>"#).unwrap();
}

fn selector_perfil<'a>(
    html: &mut String, etiqueta: &str, nombre: &str, valor: &str,
    opciones: impl Iterator<Item = (&'a str, &'a str)>,
) {
    write!(html, r#"<label>{etiqueta}<select name="{nombre}"><option value="">Sin registrar</option>"#).unwrap();
    let mut encontrado = valor.is_empty();
    for (clave, etiqueta) in opciones {
        let seleccionado = if clave == valor { encontrado = true; " selected" } else { "" };
        write!(html, r#"<option value="{}"{seleccionado}>{}</option>"#, escapar(clave), escapar(etiqueta)).unwrap();
    }
    if !encontrado {
        write!(html, r#"<option value="{}" selected>{}</option>"#, escapar(valor), escapar(valor)).unwrap();
    }
    html.push_str("</select></label>");
}

fn selector_registro(
    html: &mut String, etiqueta: &str, nombre: &str, requerido: bool,
    opciones: impl Iterator<Item = (impl std::fmt::Display, impl AsRef<str>)>,
) {
    let requerido = if requerido { " required" } else { "" };
    write!(html, r#"<label>{etiqueta}<select name="{nombre}"{requerido}><option value="">Selecciona una opción</option>"#).unwrap();
    for (clave, etiqueta) in opciones {
        write!(html, r#"<option value="{}">{}</option>"#, escapar(&clave.to_string()), escapar(etiqueta.as_ref())).unwrap();
    }
    html.push_str("</select></label>");
}

fn detalle_nota(html: &mut String, datos: &Value, tipo: Tipo, clase: &str) {
    write!(html, r#"<dl class="{clase}">"#).unwrap();
    for (campo, etiqueta, _, _) in tipo.campos() {
        let etiqueta = match (clase, campo) {
            ("amb-visita-datos", "amb_motivo") => "Motivo de consulta",
            ("amb-visita-datos", "amb_revision_sistemas") => "Revisión de sistemas",
            ("amb-visita-datos", "amb_plan") => "Plan de atención",
            _ => etiqueta,
        };
        if let Some(texto) = datos[campo].as_str().filter(|texto| !texto.is_empty()) {
            write!(html, "<div><dt>{etiqueta}</dt><dd>{}</dd></div>", escapar(texto)).unwrap();
        }
        if campo == "amb_diagnostico" {
            if let Some((_, etiqueta)) = TIPOS_DIAGNOSTICO.iter()
                .find(|(clave, _)| datos["amb_tipo_diagnostico"].as_str() == Some(clave))
            {
                write!(html, "<div><dt>Tipo de diagnóstico</dt><dd>{etiqueta}</dd></div>").unwrap();
            }
            let codigos = lista_codigos(&datos["amb_cie10"]);
            if !codigos.is_empty() {
                write!(html, "<div><dt>CIE-10</dt><dd>{}</dd></div>", escapar(&codigos.join(", "))).unwrap();
            }
        }
    }
    html.push_str("</dl>");
}

fn formulario_nota(html: &mut String, turno: u64, tipo: Tipo, nota: Option<&Nota>, codigos: &[(String, String)], abrir: bool) {
    let es_consulta = tipo == Tipo::Consulta;
    let titulo = if es_consulta { "Nota de consulta" } else { "Evolución clínica" };
    let abierta = if abrir || nota.is_some() { " open" } else { "" };
    let datos = nota.map_or(&Value::Null, |nota| &nota.datos);
    let revision = nota.map_or(0, |nota| nota.revision);
    let clave = nota.map_or("", |nota| nota.clave.as_str());
    write!(html, r#"<details class="amb-create"{abierta}><summary><span>{} {titulo}</span><span class="amb-plus" aria-hidden="true"></span></summary>
        <form action="/ambulatorio/turnos/{turno}/notas" method="post" class="amb-form amb-nota-form" data-nota-nativa>
        <input type="hidden" name="tipo_registro" value="{}">
        <input type="hidden" name="clave" value="{}">
        <input type="hidden" name="revision" value="{revision}">"#, icono("activity"), tipo.clave(), escapar(clave)).unwrap();
    for (campo, etiqueta, maximo, filas) in tipo.campos() {
        let valor = escapar(datos[campo].as_str().unwrap_or_default());
        if filas == 1 {
            write!(html, r#"<label>{etiqueta}<input name="{campo}" maxlength="{maximo}" value="{valor}" data-nota-texto></label>"#).unwrap();
        } else {
            write!(html, r#"<label>{etiqueta}<textarea name="{campo}" rows="{filas}" maxlength="{maximo}" data-nota-texto>{valor}</textarea></label>"#).unwrap();
        }
        if campo == "amb_diagnostico" {
            html.push_str(r#"<label>Tipo de diagnóstico<select name="amb_tipo_diagnostico"><option value="">Sin especificar</option>"#);
            for (valor, etiqueta) in TIPOS_DIAGNOSTICO {
                let seleccionado = if datos["amb_tipo_diagnostico"].as_str() == Some(valor) { " selected" } else { "" };
                write!(html, r#"<option value="{valor}"{seleccionado}>{etiqueta}</option>"#).unwrap();
            }
            html.push_str(r#"</select></label><label class="amb-cie10">Diagnósticos CIE-10
                <select name="amb_cie10" multiple data-select2-url="/ambulatorio/catalogos/cie10" data-select2-min="2" data-select2-placeholder="Busca por código o descripción">"#);
            for codigo in lista_codigos(&datos["amb_cie10"]) {
                let descripcion = codigos.iter().find(|(clave, _)| clave == codigo)
                    .map_or_else(|| codigo.to_owned(), |(_, descripcion)| format!("{codigo} · {descripcion}"));
                write!(html, r#"<option value="{}" selected>{}</option>"#, escapar(codigo), escapar(&descripcion)).unwrap();
            }
            html.push_str("</select></label>");
        }
    }
    let mensaje = nota.map_or("Los cambios se guardan automáticamente.", |nota| {
        if nota.incompleta { "Borrador guardado." } else { "Guardado." }
    });
    write!(html, r#"<div class="amb-nota-pie"><span role="status" data-nota-estado>{mensaje}</span>
        <button type="button" class="amb-btn amb-small" data-nota-reintentar hidden>Reintentar</button>"#).unwrap();
    if !es_consulta {
        html.push_str(r#"<button type="button" class="amb-btn amb-small" data-evolucion-nueva>+ Nueva evolución</button>"#);
    }
    html.push_str("</div><noscript>Activa JavaScript para guardar la nota mientras escribes.</noscript></form></details>");
}

fn registro_nombre(tipo: &str) -> &'static str {
    match tipo {
        "triaje" => "Toma de triaje",
        "consulta" => "Nota de consulta",
        "evolucion" => "Evolución",
        "receta" => "Receta",
        "orden_lab" => "Orden de laboratorio",
        "orden_imagen" => "Orden de imágenes",
        "orden_proc" => "Orden de procedimiento",
        "interconsulta" => "Solicitud de interconsulta",
        "resultado_lab" => "Resultado de laboratorio",
        "resultado_imagen" => "Resultado de imágenes",
        "procedimiento" => "Informe de procedimiento",
        "evolucion_proc" => "Evolución del procedimiento",
        "orden_biopsia" => "Orden de biopsia por frasco",
        "biopsia" => "Resultado de biopsia",
        "imagen_clinica" => "Imagen clínica",
        "estudio" => "Estudio clínico",
        "resultado_externo" => "Resultado externo",
        "epicrisis" => "Epicrisis",
        "protocolo" => "Protocolo quirúrgico",
        "antecedentes" => "Antecedentes",
        "alergias" => "Alergias",
        "datos_clinicos" => "Datos clínicos del paciente",
        "cobertura" => "Datos de cobertura",
        "respaldo_cobertura" => "Documento de respaldo",
        _ => "Registro clínico",
    }
}
