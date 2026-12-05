use std::fmt::Write;

use axum::response::Html;

use crate::vista_acceso::escapar;

use super::{
    dominio::{
        ContenidoFicha, ESTADOS, IdentidadClinica, PanelClinico, PanelFicha, RegistroClinico,
        SECCIONES_CLINICAS, TIPOS, Turno,
    },
    vista::{cabecera_agenda, dia, documento, etiqueta, fecha_turno, icono, tarjeta},
};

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
    write!(html, r#"</nav><a class="amb-back amb-inline-action" href="/ambulatorio">{} Volver a la agenda</a>"#, icono("arrow-left")).unwrap();
    encabezado(&mut html, turno, identidad, puede_atender);

    let principal = trabajo.panel;
    let paralelo = consulta.map(|panel| panel.panel);
    let abierta = if paralelo.is_some() { "" } else { " open" };
    let vista = if paralelo.is_some() {
        "dividida"
    } else {
        "habitual"
    };
    write!(html, r#"<div class="amb-ficha-grid" data-ficha-nativa data-ficha-vista="{vista}" data-panel-activo="{}">
        <div class="amb-stack amb-ficha-contenido"><details class="amb-selector-resumen" data-selector-ficha{abierta}>
        {}<div id="resumen-paciente" class="amb-contexto-clinico amb-stack" role="region" aria-label="Resumen del paciente">"#,
        principal.clave(), barra("contact", "Resumen del paciente")).unwrap();
    resumen_paciente(&mut html, turno, identidad, proximo);
    write!(html, r#"</div></details><div id="panel-clinico">{}</div></div>
        <aside class="amb-stack amb-indice-clinico"><details class="amb-selector-secciones" data-selector-ficha{abierta}>
        {}<nav class="amb-card-grid" aria-label="Secciones de la historia clínica">"#,
        panel_html(turno.id, trabajo, principal, paralelo, false), barra("grid", "Secciones clínicas")).unwrap();

    for seccion in SECCIONES_CLINICAS {
        let registros = conteos
            .iter()
            .filter(|(registro, _, _)| seccion.tipos.contains(&registro.tipo.as_str()));
        let total = registros.clone().map(|(_, total, _)| total).sum::<u64>();
        let anterior = registros
            .max_by_key(|(_, _, id)| id)
            .map(|(registro, _, _)| {
                detalle_tarjeta(
                    registro_nombre(&registro.tipo),
                    &registro.fecha,
                    &registro.autor,
                )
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
    html.push_str("</nav></details></aside>");
    if let (Some(consulta), Some(paralelo)) = (consulta, paralelo) {
        write!(
            html,
            r#"<div id="panel-consulta">{}</div>"#,
            panel_html(turno.id, consulta, principal, Some(paralelo), true)
        )
        .unwrap();
    } else {
        html.push_str(r#"<div id="panel-consulta" hidden></div>"#);
    }
    html.push_str("</div></main></div>");
    documento("Ficha clínica", html)
}

fn barra(simbolo: &str, nombre: &str) -> String {
    format!(
        r#"<summary class="amb-selector-secciones-titulo">{}<strong>{nombre}</strong>{}</summary>"#,
        icono(simbolo),
        icono("chevron-down")
    )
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
    let enlace_consulta = url(id, principal, Some(panel), 1);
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
    write!(html, r#"<div class="amb-clinical-card{estado}">
        <a class="amb-card-principal" href="{enlace_trabajo}#panel-clinico" aria-controls="panel-clinico"{activa}>
            <span class="amb-clinical-head"><span class="amb-icon-tile">{}</span><strong>{nombre}</strong></span>
            <div class="amb-card-resumen">{}<small>{cantidad}</small></div><span class="amb-plus amb-card-plus" aria-hidden="true"></span></a>
        <a class="amb-card-ver" href="{enlace_consulta}#panel-consulta"{observada} aria-controls="panel-consulta" aria-label="Consultar {nombre} en el panel derecho" title="Consultar en paralelo">{}</a></div>"#,
        icono(simbolo), detalle.unwrap_or_default(), icono("eye")).unwrap();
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

fn encabezado(html: &mut String, turno: &Turno, datos: &IdentidadClinica, puede_atender: bool) {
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
    write!(html, r#"<section class="amb-hero amb-patient"><div class="amb-identidad">
        <span class="amb-hero-label">Historia clínica</span><h1>{}</h1><p>{}{nacimiento}</p>
        <dl class="amb-identidad-datos"><div title="Edad al momento de la visita"><dt>Edad</dt><dd>{edad}</dd></div></dl></div>
        <div class="amb-patient-actions"><a class="amb-btn amb-small amb-btn-on-blue" href="{}#panel-clinico">{} Historia clínica</a>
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

fn resumen_paciente(
    html: &mut String,
    turno: &Turno,
    datos: &IdentidadClinica,
    proximo: Option<&Turno>,
) {
    let atencion = format!(
        "{} · {}",
        etiqueta(TIPOS, &turno.tipo),
        fecha_turno(&turno.inicio)
    );
    html.push_str(r#"<section class="amb-panel amb-patient-details"><div class="amb-panel-head"><h2>Datos principales del paciente</h2></div><div class="amb-patient-strip">"#);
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
    write!(html, r#"</div><details class="amb-filiacion"><summary><span>{} Contacto y domicilio</span><span class="amb-plus" aria-hidden="true"></span></summary><dl class="amb-filiacion-grid">"#, icono("contact")).unwrap();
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
    html.push_str(r#"</dl></details></section><section class="amb-panel amb-visita"><div class="amb-panel-head"><h2>Visita y plan de esta atención</h2></div>"#);
    if let Some(cita) = proximo {
        write!(html, r#"<p class="amb-visita-aviso"><strong>Próximo turno programado</strong> · {} · {}</p>"#,
            escapar(&fecha_turno(&cita.inicio)), escapar(&cita.profesional)).unwrap();
    }
    html.push_str(r#"<div class="amb-visita-enlaces">"#);
    for clave in ["consulta", "ordenes", "recetas", "antecedentes", "proximos"] {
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
    let hay_mas = match &seleccion.contenido {
        ContenidoFicha::Registros(registros) => {
            html.push_str(r#"<div class="amb-record-list">"#);
            if registros.is_empty() {
                html.push_str(r#"<p class="amb-muted">No hay registros en esta sección.</p>"#);
            } else {
                html.push_str(r#"<p class="amb-muted">Índice de registros clínicos. El contenido detallado está disponible en Aitrol Laravel.</p>"#);
                for registro in registros.iter().take(15) {
                    write!(html, r#"<article class="amb-record amb-visita-historial"><strong>{}</strong><p>{} · {}</p>"#,
                        registro_nombre(&registro.tipo), escapar(&registro.autor), escapar(&registro.fecha)).unwrap();
                    if registro.turno != id {
                        write!(
                            html,
                            r#"<a class="amb-inline-action" href="{}">Ir al turno de origen</a>"#,
                            url(registro.turno, seleccion.panel, None, 1)
                        )
                        .unwrap();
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
