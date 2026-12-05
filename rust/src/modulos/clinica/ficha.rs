use std::fmt::Write;

use axum::response::Html;
use serde_json::Value;

use crate::vista_acceso::escapar;

use super::{
    cifrado::CifradoClinico,
    consulta::{Nota, TIPOS_DIAGNOSTICO, Tipo, lista_codigos},
    dominio::{
        ContenidoFicha, ESTADOS, IdentidadClinica, PanelClinico, PanelFicha, RegistroClinico,
        SECCIONES_CLINICAS, TIPOS, Turno,
    },
    vista::{cabecera_agenda, dia, documento, etiqueta, fecha_turno, icono, tarjeta},
};

#[derive(Default)]
pub(super) struct NotasFicha {
    pub resumen: Option<Value>,
    pub perfil: Option<Value>,
    pub antecedentes: Vec<(String, Value)>,
    pub consulta: Option<Nota>,
    pub evolucion: Option<Nota>,
    pub editar_consulta: bool,
    pub editar_evolucion: bool,
    pub error_consulta: bool,
    pub error_evolucion: bool,
    pub codigos: Vec<(String, String)>,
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
    write!(html, r#"</nav><a class="amb-back amb-inline-action" href="/ambulatorio">{} Volver a la agenda</a>"#, icono("arrow-left")).unwrap();
    let perfil_anterior = conteos.iter().find(|(registro, _, _)| registro.tipo == "datos_clinicos")
        .and_then(|(registro, _, _)| abrir_registro(registro, cifrado));
    encabezado(&mut html, turno, identidad, puede_atender, notas.perfil.as_ref(), perfil_anterior.as_ref());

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
    resumen_paciente(&mut html, turno, identidad, proximo, notas.resumen.as_ref(), cifrado, conteos);
    antecedentes_paciente(&mut html, turno.id, &notas.antecedentes);
    if let Some((triaje, _, _)) = conteos.iter().find(|(registro, _, _)| registro.tipo == "triaje")
        && let Some(datos) = abrir_registro(triaje, cifrado)
    {
        write!(html, r#"<section class="amb-panel"><div class="amb-panel-head"><h2>Último triaje</h2>
            <a class="amb-inline-action" href="/ambulatorio/turnos/{}?panel=triaje#panel-clinico">Ver triaje e historial</a></div>
            <div class="amb-triaje-preview"><small>{} · {}</small>"#, turno.id, escapar(&triaje.autor), escapar(&triaje.fecha)).unwrap();
        mediciones_triaje(&mut html, &datos);
        html.push_str("</div></section>");
    }
    write!(html, r#"</div></details><div id="panel-clinico">{}</div></div>
        <aside class="amb-stack amb-indice-clinico"><details class="amb-selector-secciones" data-selector-ficha{abierta}>
        {}<nav class="amb-card-grid" aria-label="Secciones de la historia clínica">"#,
        panel_html(turno.id, trabajo, principal, paralelo, false, cifrado, notas), barra("grid", "Secciones clínicas")).unwrap();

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
    html.push_str("</nav></details></aside>");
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
    perfil: Option<&Value>, anterior: Option<&Value>,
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
    let (sexo, sangre) = perfil.map_or_else(
        || anterior.map_or((None, None), |datos| (datos["amb_sexo_registrado"].as_str(), datos["amb_grupo_sanguineo"].as_str())),
        |datos| (datos["sexo"].as_str(), datos["sangre"].as_str()),
    );
    let sexo = match sexo {
        Some("femenino") => "Femenino",
        Some("masculino") => "Masculino",
        Some("indeterminado") => "Indeterminado",
        Some("otro") => "Otro registro",
        _ => "Sin registrar",
    };
    let sangre = mostrar(sangre.unwrap_or_default());
    write!(html, r#"<section class="amb-hero amb-patient"><div class="amb-identidad">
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

fn antecedentes_paciente(html: &mut String, turno: u64, antecedentes: &[(String, Value)]) {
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
        write!(html, r#"<article class="amb-antecedente"><strong>{titulo}</strong><p>{}</p></article>"#,
            escapar(detalle.unwrap_or("Sin registro en esta categoría"))).unwrap();
    }
    html.push_str("</div></section>");
}

fn resumen_paciente(
    html: &mut String,
    turno: &Turno,
    datos: &IdentidadClinica,
    proximo: Option<&Turno>,
    nota: Option<&Value>,
    cifrado: Option<&CifradoClinico>,
    conteos: &[(RegistroClinico, u64, u64)],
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
    let alergias = conteos.iter().find(|(registro, _, _)| registro.tipo == "alergias")
        .and_then(|(registro, _, _)| abrir_registro(registro, cifrado));
    let texto = alergias.as_ref().map(|datos| ["amb_titulo", "amb_detalle"].into_iter()
        .filter_map(|clave| datos[clave].as_str().filter(|dato| !dato.is_empty()))
        .collect::<Vec<_>>().join(" · "));
    write!(html, r#"</div><div class="amb-allergy">{}<div><strong>Alergias</strong><p>{}</p></div>
        <a class="amb-inline-action" href="/ambulatorio/turnos/{}?panel=antecedentes#panel-clinico">Ver alergias e historial</a></div>
        <details class="amb-filiacion"><summary><span>{} Contacto y domicilio</span><span class="amb-plus" aria-hidden="true"></span></summary><dl class="amb-filiacion-grid">"#,
        icono("shield-plus"), escapar(texto.as_deref().filter(|texto| !texto.is_empty()).unwrap_or("Sin información disponible.")),
        turno.id, icono("contact")).unwrap();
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
    if let Some(nota) = nota {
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
    if seleccion.panel.clave() == "consulta" && !derecha {
        html.push_str(r#"<div class="amb-create-list">"#);
        if notas.editar_consulta && !notas.error_consulta {
            formulario_nota(&mut html, id, Tipo::Consulta, notas.consulta.as_ref(), &notas.codigos);
        }
        if notas.editar_evolucion && !notas.error_evolucion {
            formulario_nota(&mut html, id, Tipo::Evolucion, notas.evolucion.as_ref(), &[]);
        }
        if notas.error_consulta || notas.error_evolucion {
            html.push_str(r#"<p class="amb-muted">No se pudo abrir una de las notas para edición.</p>"#);
        } else if cifrado.is_none() {
            html.push_str(r#"<p class="amb-muted">La lectura y edición de las notas requiere configurar el cifrado clínico.</p>"#);
        }
        html.push_str("</div>");
    }
    let hay_mas = match &seleccion.contenido {
        ContenidoFicha::Registros(registros) => {
            html.push_str(r#"<div class="amb-record-list">"#);
            if registros.is_empty() {
                html.push_str(r#"<p class="amb-muted">No hay registros en esta sección.</p>"#);
            } else {
                for registro in registros.iter().take(15) {
                    let datos = abrir_registro(registro, cifrado);
                    let tipo = match registro.tipo.as_str() {
                        "consulta" => Some(Tipo::Consulta),
                        "evolucion" => Some(Tipo::Evolucion),
                        _ => None,
                    };
                    let titulo = datos.as_ref().and_then(|datos| titulo_registro(&registro.tipo, datos))
                        .unwrap_or_else(|| registro_nombre(&registro.tipo).into());
                    write!(html, r#"<article class="amb-record amb-visita-historial"><strong>{}</strong><p>{} · {}</p>"#,
                        escapar(&titulo), escapar(&registro.autor), escapar(&registro.fecha)).unwrap();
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
                        if let Some(texto) = datos["amb_detalle"].as_str().filter(|texto| !texto.is_empty()) {
                            write!(html, r#"<p class="amb-triaje-nota">{}</p>"#, escapar(texto)).unwrap();
                        }
                    }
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

fn abrir_registro(registro: &RegistroClinico, cifrado: Option<&CifradoClinico>) -> Option<Value> {
    cifrado?.abrir(registro.contenido.as_deref()?).ok()
}

fn titulo_registro(tipo: &str, datos: &Value) -> Option<String> {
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
    for (campo, etiqueta, unidad) in [
        ("amb_presion_sistolica", "Presión sistólica", "mmHg"),
        ("amb_presion_diastolica", "Presión diastólica", "mmHg"),
        ("amb_frecuencia_cardiaca", "Frecuencia cardíaca", "lpm"),
        ("amb_frecuencia_respiratoria", "Frecuencia respiratoria", "rpm"),
        ("amb_saturacion", "Saturación de oxígeno", "%"),
        ("amb_temperatura", "Temperatura", "°C"), ("amb_peso", "Peso", "kg"), ("amb_talla", "Talla", "cm"),
    ] {
        if let Some(valor) = datos[campo].as_str().filter(|valor| !valor.is_empty()) {
            write!(html, "<div><dt>{etiqueta}</dt><dd>{} <span>{unidad}</span></dd></div>", escapar(valor)).unwrap();
        }
    }
    html.push_str("</dl>");
}

fn detalle_nota(html: &mut String, datos: &Value, tipo: Tipo, clase: &str) {
    write!(html, r#"<dl class="{clase}">"#).unwrap();
    for &(campo, etiqueta, _, _) in tipo.campos() {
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

fn formulario_nota(html: &mut String, turno: u64, tipo: Tipo, nota: Option<&Nota>, codigos: &[(String, String)]) {
    let es_consulta = tipo == Tipo::Consulta;
    let titulo = if es_consulta { "Nota de consulta" } else { "Evolución clínica" };
    let abierta = if es_consulta || nota.is_some() { " open" } else { "" };
    let datos = nota.map_or(&Value::Null, |nota| &nota.datos);
    let revision = nota.map_or(0, |nota| nota.revision);
    let clave = nota.map_or("", |nota| nota.clave.as_str());
    write!(html, r#"<details class="amb-create"{abierta}><summary><span>{} {titulo}</span><span class="amb-plus" aria-hidden="true"></span></summary>
        <form action="/ambulatorio/turnos/{turno}/notas" method="post" class="amb-form amb-nota-form" data-nota-nativa>
        <input type="hidden" name="tipo_registro" value="{}">
        <input type="hidden" name="clave" value="{}">
        <input type="hidden" name="revision" value="{revision}">"#, icono("activity"), tipo.clave(), escapar(clave)).unwrap();
    for &(campo, etiqueta, maximo, filas) in tipo.campos() {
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
