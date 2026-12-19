use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Map, Value, json};

#[path = "cirugia_catalogos.rs"]
mod cirugia;
#[path = "receta_hospitalaria.rs"]
mod receta_hospitalaria;
#[path = "ordenes_catalogo.rs"]
pub(super) mod ordenes_catalogo;

use super::{
    cifrado::CifradoClinico,
    listado,
    hospital::{
        abierta, cerrar, etiqueta, exigir, id_ruta, id_valido, inicio_ficha, inicio_modulo, opcion, opciones, requerido,
        requerido_mayusculo, texto, texto_mayusculo,
    },
};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            importaciones::{identificador, uuid_valido},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const HOSPITAL: Acceso = Acceso::Lectura("hospitalizacion.index");
const TAREAS: &[(&str, &str)] = &[
    ("pendiente", "Pendiente"),
    ("en_atencion", "En atención"),
    ("completada", "Completada"),
    ("cancelada", "Cancelada"),
];
const PRIORIDADES: &[(&str, &str)] = &[
    ("normal", "Normal"),
    ("prioritaria", "Prioritaria"),
    ("urgente", "Urgente"),
];
const CONTROLES_ENFERMERIA: &[(&str, &str)] = &[
    ("CUIDADO GENERAL", "Cuidado general"),
    ("SIGNOS VITALES", "Control de signos vitales"),
    ("CURACIÓN", "Curación"),
    ("VÍAS Y DISPOSITIVOS", "Control de vías y dispositivos"),
    ("MOVILIZACIÓN E HIGIENE", "Movilización e higiene"),
    ("ENTREGA DE TURNO", "Entrega de turno"),
    ("OTRO CONTROL", "Otro control"),
];

pub(super) fn campos_informe(area: &str) -> &'static [(&'static str, &'static str)] {
    match area {
        "imagenes" => &[
            ("estudio_realizado", "C. Estudio realizado"),
            ("hallazgos", "D. Hallazgos"),
            ("conclusiones", "E. Conclusiones y sugerencias"),
        ],
        "laboratorio" => &[
            ("prueba", "Prueba informada"), ("resultado", "Valor o resultado"),
            ("unidad", "Unidad"), ("intervalo", "Intervalo de referencia"),
        ],
        "cirugia" => &[
            ("procedimiento", "Procedimiento realizado"), ("hallazgos", "Hallazgos"),
            ("incidentes", "Incidentes o complicaciones"),
        ],
        _ => &[],
    }
}

const INFORME_ESTRUCTURADO: &str = "\0informe:";

pub(super) fn abrir_informe(cifrado: &CifradoClinico, carga: &str) -> Option<(Option<String>, Map<String, Value>)> {
    let plano = String::from_utf8(cifrado.descifrar(carga, 100_000).ok()?).ok()?;
    if let Some(datos) = plano.strip_prefix(INFORME_ESTRUCTURADO) {
        let datos: Value = serde_json::from_str(datos).ok()?;
        return Some((datos["nota"].as_str().map(str::to_owned), datos["campos"].as_object()?.clone()));
    }
    Some((Some(plano), Map::new()))
}

fn resumen_informe(cifrado: &CifradoClinico, carga: &str, area: &str) -> Option<String> {
    let (nota, campos) = abrir_informe(cifrado, carga)?;
    let mut salida = nota.unwrap_or_default();
    for (clave, etiqueta) in campos_informe(area) {
        if let Some(valor) = campos.get(*clave).and_then(Value::as_str) {
            if !salida.is_empty() { salida.push('\n'); }
            writeln!(salida, "{etiqueta} · {valor}").unwrap();
        }
    }
    Some(salida)
}

struct Servicio {
    clave: &'static str,
    titulo: &'static str,
    asunto: &'static str,
    resultado: &'static str,
    campos: &'static [(&'static str, &'static str)],
}
const SERVICIOS: &[Servicio] = &[
    Servicio {
        clave: "emergencia",
        titulo: "Emergencia",
        asunto: "Motivo de atención",
        resultado: "Valoración o disposición",
        campos: &[
            ("triaje", "Clasificación de triaje registrada"),
            ("signos", "Signos vitales y hora de toma"),
        ],
    },
    Servicio {
        clave: "cirugia",
        titulo: "Cirugía",
        asunto: "Procedimiento solicitado",
        resultado: "Procedimiento realizado y resultado",
        campos: &[
            ("programacion", "Fecha y hora programadas"),
            ("quirofano", "Quirófano previsto"),
            ("equipo", "Equipo responsable"),
        ],
    },
    Servicio {
        clave: "laboratorio",
        titulo: "Laboratorio",
        asunto: "Examen y muestra requerida",
        resultado: "Resultado del laboratorio",
        campos: &[
            ("muestra", "Tipo de muestra"),
            ("referencia", "Código de muestra o solicitud"),
        ],
    },
    Servicio {
        clave: "farmacia",
        titulo: "Farmacia",
        asunto: "Medicamento solicitado",
        resultado: "Detalle de la dispensación",
        campos: &[
            ("pauta", "Posología (dosis, vía y frecuencia)"),
            ("cantidad", "Cantidad y unidad solicitadas"),
        ],
    },
    Servicio {
        clave: "imagenes",
        titulo: "Imágenes",
        asunto: "Estudio solicitado",
        resultado: "Informe del estudio",
        campos: &[
            ("modalidad", "Modalidad y región anatómica"),
            ("referencia", "Código del estudio"),
            ("embarazo", "Embarazo declarado"),
        ],
    },
    Servicio {
        clave: "procedimientos",
        titulo: "Procedimientos",
        asunto: "Procedimiento solicitado",
        resultado: "Informe del procedimiento",
        campos: &[
            ("cardiologia", "Requiere valoración cardiológica"),
            ("resumen", "Resumen de la historia clínica"),
            ("diagnostico", "Diagnóstico"),
        ],
    },
    Servicio {
        clave: "ucin",
        titulo: "UCIN",
        asunto: "Motivo del seguimiento",
        resultado: "Evolución neonatal",
        campos: &[
            ("peso", "Peso registrado y unidad"),
            ("soporte", "Soporte y monitorización registrados"),
        ],
    },
    Servicio {
        clave: "uci",
        titulo: "UCI",
        asunto: "Motivo del seguimiento",
        resultado: "Evolución en cuidados intensivos",
        campos: &[
            ("signos", "Signos vitales y hora de toma"),
            ("soporte", "Soporte y monitorización registrados"),
        ],
    },
    Servicio {
        clave: "hospitalizacion",
        titulo: "Hospitalización",
        asunto: "Motivo del seguimiento",
        resultado: "Evolución médica",
        campos: &[("diagnostico", "Diagnóstico o problema activo")],
    },
    Servicio {
        clave: "interconsultas",
        titulo: "Interconsultas",
        asunto: "Especialidad solicitada",
        resultado: "Respuesta de la especialidad",
        campos: &[("pregunta", "Pregunta clínica")],
    },
    Servicio {
        clave: "banco-sangre",
        titulo: "Banco de sangre",
        asunto: "Hemocomponente solicitado",
        resultado: "Respuesta del banco de sangre",
        campos: &[
            ("cantidad", "Cantidad solicitada"),
            ("referencia", "Referencia de la solicitud o muestra"),
        ],
    },
    Servicio {
        clave: "oncologia",
        titulo: "Interconsultas oncológicas",
        asunto: "Motivo de interconsulta",
        resultado: "Respuesta de oncología",
        campos: &[
            ("diagnostico", "Diagnóstico o sospecha registrada"),
            ("pregunta", "Pregunta clínica"),
        ],
    },
    Servicio {
        clave: "radioterapia",
        titulo: "Radioterapia",
        asunto: "Solicitud de radioterapia",
        resultado: "Seguimiento o resultado de radioterapia",
        campos: &[
            ("referencia", "Referencia del plan aprobado"),
            ("programacion", "Fecha y hora coordinadas"),
            ("sesion", "Sesión o simulación registrada"),
        ],
    },
    Servicio {
        clave: "quimioterapia",
        titulo: "Quimioterapia",
        asunto: "Solicitud de quimioterapia",
        resultado: "Seguimiento o resultado de quimioterapia",
        campos: &[
            ("referencia", "Referencia del protocolo aprobado"),
            ("programacion", "Fecha y hora coordinadas"),
            ("ciclo", "Ciclo registrado"),
        ],
    },
    Servicio {
        clave: "enfermeria",
        titulo: "Enfermería",
        asunto: "Cuidado o actividad",
        resultado: "Registro del cuidado",
        campos: &[
            ("categoria", "Tipo de registro"),
            ("momento", "Fecha y hora del cuidado"),
            ("turno", "Turno de enfermería"),
            ("pendientes", "Pendientes del siguiente turno"),
        ],
    },
    Servicio {
        clave: "nutricion",
        titulo: "Nutrición y dietas",
        asunto: "Dieta o valoración solicitada",
        resultado: "Respuesta de nutrición",
        campos: &[("restricciones", "Restricciones registradas")],
    },
    Servicio {
        clave: "odontologia",
        titulo: "Odontología",
        asunto: "Motivo o procedimiento odontológico",
        resultado: "Hallazgos, tratamiento realizado y seguimiento",
        campos: &[
            ("pieza", "Pieza o región dental"),
            ("hallazgo", "Hallazgo bucodental"),
        ],
    },
];

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/hospital/servicios/{area}/solicitudes", post(solicitar))
        .route(
            "/hospital/servicios/{area}/solicitudes/{solicitud}",
            get(detalle).post(avanzar),
        )
        .route(
            "/hospital/servicios/emergencia/registros",
            get(registros_emergencia),
        )
        .route(
            "/hospital/servicios/cirugia/registros",
            get(registros_cirugia),
        )
        .route("/hospital/servicios/cirugia/catalogos/{catalogo}", get(cirugia::opciones))
        .route("/hospital/servicios/farmacia/solicitudes/{solicitud}/receta", get(receta_hospitalaria::descargar))
        .layer(DefaultBodyLimit::max(64 * 1024))
}

fn servicio(area: &str) -> Result<&'static Servicio, Error> {
    SERVICIOS
        .iter()
        .find(|servicio| servicio.clave == area)
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn restringido(area: &str) -> bool {
    matches!(area, "emergencia" | "uci" | "ucin" | "hospitalizacion")
}

pub(super) fn permiso(area: &str) -> String {
    let servicio = if matches!(area, "resultados" | "procedimientos") { "ordenes" } else { area };
    format!("hospitalizacion.servicios.{servicio}")
}
fn ruta(area: &str) -> String {
    format!("/hospital/servicios/{area}")
}
fn registros(area: &str) -> String {
    let base = ruta(area);
    if matches!(area, "emergencia" | "cirugia") {
        format!("{base}/registros")
    } else {
        base
    }
}
pub(super) fn ficha(area: &str, id: u64) -> String {
    format!("{}/solicitudes/{id}", ruta(area))
}

fn unidad_visible(unidad: &str) -> &str {
    super::dominio::Unidad::desde(unidad).map_or(unidad, |unidad| unidad.nombre())
}

fn enlaces_proceso(sesion: &Sesion, estancia: u64, bandeja: &str, titulo: &str) -> String {
    let mut html = format!(r#"<a class="amb-btn amb-btn-on-blue" href="{}">{}</a>"#, e(bandeja), e(titulo));
    if sesion.cuenta.permiso("hospitalizacion.ficha", "leer") {
        write!(html, r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{estancia}">Abrir ficha de estancia</a>"#).unwrap();
    }
    html
}

pub(super) struct SeccionEstancia {
    pub clave: &'static str,
    pub titulo: &'static str,
    pub icono: &'static str,
    pub resumen: String,
    pub escritura: bool,
}

pub(super) struct VistaEstancia<'a> {
    pub base: String,
    pub trabajo: Option<&'a str>,
    pub consulta: Option<&'a str>,
    pub pagina: u32,
    tipo_resultado: Option<&'a str>,
    filtros: Option<FiltrosRegistros<'a>>,
}

struct FiltrosRegistros<'a> {
    area: &'a str,
    texto: listado::Filtros<'a>,
    estado: &'a str,
    prioridad: &'a str,
}

impl<'a> VistaEstancia<'a> {
    pub fn nueva(base: String, filtros: &'a HashMap<String, String>) -> Self {
        let seleccion = |clave| filtros.get(clave).map(String::as_str).filter(|v| !v.is_empty());
        Self {
            base,
            trabajo: seleccion("trabajo"),
            consulta: seleccion("consulta"),
            tipo_resultado: seleccion("tipo_resultado").filter(|tipo| matches!(*tipo, "laboratorio" | "imagenes" | "procedimientos")),
            pagina: seleccion("pagina_panel").or_else(|| seleccion("pagina_solicitudes"))
                .and_then(|p| p.parse::<u32>().ok()).unwrap_or(1).clamp(1, 10_000),
            filtros: None,
        }
    }

    pub(super) fn url(&self, trabajo: Option<&str>, consulta: Option<&str>) -> String {
        let separador = if self.base.contains('?') { '&' } else { '?' };
        format!("{}{separador}trabajo={}&consulta={}", self.base, trabajo.unwrap_or_default(), consulta.unwrap_or_default())
    }
}

pub(super) fn espacio_estancia(
    db: &mut Conexion, sesion: &Sesion, id: u64, unidad: &str, activa: bool,
    cifrado: Option<&CifradoClinico>, origen: Option<&str>, vista: &VistaEstancia<'_>,
    resumen: &str, propias: &[SeccionEstancia], editor: &str, lectura: &str, html: &mut String,
) -> Result<(), Error> {
    let ficha = sesion.cuenta.permiso("hospitalizacion.ficha", "leer");
    if ficha && let Some(cifrado)=cifrado {
        let perfil:Option<String>=db.exec_first("SELECT p.contenido
            FROM hosp_estancias h JOIN persona_perfiles_clinicos p ON p.id_empresa=h.id_empresa AND p.id_persona=h.id_persona
            WHERE h.id_empresa=? AND h.id=?",(sesion.empresa,id))?;
        html.push_str("<div data-ed-resumen-alergias>");
        if let Some(perfil)=perfil {
            match cifrado.abrir(&perfil) {
                Ok(datos)=>super::valoracion::alergias_visibles(html,&datos["alergias_hospitalarias"]),
                Err(_)=>html.push_str(r#"<p role="status">El perfil de alergias no está disponible.</p>"#),
            }
        }
        html.push_str("</div>");
    }
    let estados: Vec<(String, String, u64)> = db.exec(
        "SELECT s.area,s.estado,COUNT(*) FROM hosp_solicitudes s JOIN hosp_estancias e ON e.id=s.id_estancia
         WHERE e.id_empresa=? AND e.id=? GROUP BY s.area,s.estado", (sesion.empresa, id),
    )?;
    let desde_emergencia = origen == Some("emergencia");
    let en_hospitalizacion = unidad == "hospitalizacion" && (origen == Some("hospitalizacion") || origen.is_none());
    let mut secciones = Vec::new();
    let puede_ver_servicios = sesion.cuenta.permiso("hospitalizacion.index", "leer");
    for servicio in SERVICIOS.iter().filter(|_| puede_ver_servicios) {
        let area = servicio.clave;
        let autorizada = sesion.cuenta.permiso(&permiso(area), "leer");
        let misma_unidad = !restringido(area) || unidad == area;
        let registros = estados.iter().filter(|(clave, _, _)| clave == area);
        let total: u64 = registros.clone().map(|(_, _, total)| *total).sum();
        if !autorizada || !(origen == Some(area) || desde_emergencia && area == "farmacia" || ficha && (misma_unidad || total > 0)) {
            continue;
        }
        let abiertas: u64 = registros.filter(|(_, estado, _)| matches!(estado.as_str(), "pendiente" | "en_atencion"))
            .map(|(_, _, total)| *total).sum();
        secciones.push(SeccionEstancia {
            clave: area, titulo: match area {
                "farmacia" => "Medicamentos",
                _ => servicio.titulo,
            }, icono: super::vista::ficha_listado(area).2,
            resumen: if total == 0 { "Sin registros".into() } else { format!("{total} registros · {abiertas} en curso") },
            escritura: activa && cifrado.is_some() && misma_unidad && sesion.cuenta.permiso(&permiso(area), "escribir"),
        });
    }
    if puede_ver_servicios && sesion.cuenta.permiso(&permiso("ordenes"), "leer")
        && (ficha || matches!(origen, Some("ordenes" | "resultados"))) {
        for (clave, titulo) in [("ordenes", "Órdenes clínicas"), ("resultados", "Resultados clínicos")] {
            secciones.push(SeccionEstancia {
                clave, titulo, icono: super::vista::ficha_listado(clave).2,
                resumen: if clave == "ordenes" { "Solicitudes de la estancia" } else { "Informes completados" }.into(),
                escritura: false,
            });
        }
    }

    let buscar = |clave: Option<&str>| propias.iter().chain(&secciones).find(|s| Some(s.clave) == clave);
    let trabajo = buscar(vista.trabajo).filter(|s| s.escritura);
    let consulta = buscar(vista.consulta);
    let dividida = trabajo.is_some() && consulta.is_some();
    let principal = trabajo.map(|s| s.clave);
    let paralelo = consulta.map(|s| s.clave);
    let abierta = if dividida { "" } else { " open" };
    let modo = if dividida { "dividida" } else { "habitual" };
    let solo_consulta = trabajo.is_none() && consulta.is_some();
    let clase_consulta = if solo_consulta { " hosp-solo-consulta" } else { "" };
    let clase_emergencia = if desde_emergencia { " hosp-espacio-estancia--emergencia" } else { "" };
    write!(html, r#"<div id="espacio-estancia" class="amb-ficha-grid hosp-espacio-estancia{clase_consulta}{clase_emergencia}" data-ficha-nativa data-ficha-vista="{modo}" data-panel-activo="resumen">
        <div class="amb-stack amb-ficha-contenido">"#).unwrap();
    if en_hospitalizacion {
        accesos_medicos(html, vista, &secciones, principal, paralelo);
    }
    write!(html, r#"<details class="amb-selector-resumen" data-selector-ficha{abierta}>
        {}<div class="amb-contexto-clinico amb-stack" role="region" aria-label="Resumen de la estancia">{resumen}</div></details>
        <div id="panel-clinico">"#, super::ficha::barra("contact", "Resumen de la estancia")).unwrap();
    if let Some(seccion) = trabajo {
        let cerrar = vista.url(None, paralelo);
        abrir_panel(html, seccion.titulo, "Cerrar edición", &cerrar, seccion.icono);
        if propias.iter().any(|s| s.clave == seccion.clave) {
            html.push_str(editor);
        } else {
            if ficha && seccion.clave == "enfermeria" && paralelo != Some("enfermeria") {
                write!(html,r#"<p><a class="amb-btn" href="/hospital/servicios/enfermeria?estancia={id}">Abrir área de Enfermería</a></p>"#).unwrap();
            }
            let receta = seccion.clave == "farmacia" && (desde_emergencia || en_hospitalizacion);
            formulario(html, servicio(seccion.clave)?, id, &vista.base, paralelo, receta, en_hospitalizacion)?;
        }
        html.push_str("</div></section>");
    }
    let barra_secciones = if desde_emergencia {
        format!(r#"<summary class="amb-selector-secciones-titulo">{}<strong class="hosp-emergencia-secciones-escritorio">Secciones hospitalarias</strong><strong class="hosp-emergencia-secciones-movil">Secciones</strong>{}</summary>"#,
            super::vista::icono("grid"), super::vista::icono("chevron-down"))
    } else {
        super::ficha::barra("grid", "Secciones hospitalarias")
    };
    let selector_emergencia = if desde_emergencia { " data-emergencia-selector" } else { "" };
    write!(html, r#"</div></div><aside class="amb-stack amb-indice-clinico">
        <details class="amb-selector-secciones" data-selector-ficha{selector_emergencia}{abierta}>{barra_secciones}"#).unwrap();
    if desde_emergencia {
        write!(html, r#"<div class="hosp-emergencia-menu"><div class="hosp-emergencia-filtro">
            <label for="emergencia-buscar-seccion">Secciones clínicas</label>
            <div>{}<input id="emergencia-buscar-seccion" type="search" placeholder="Buscar sección" autocomplete="off" data-emergencia-buscar></div>
        </div><p class="amb-muted hosp-emergencia-sin-secciones" role="status" data-emergencia-sin-secciones hidden>Sin secciones que coincidan.</p>"#, super::vista::icono("search")).unwrap();
    }
    html.push_str(r#"<nav class="amb-card-grid" aria-label="Secciones hospitalarias">"#);
    let destacada = |s: &&SeccionEstancia| desde_emergencia && s.clave == "farmacia";
    for seccion in secciones.iter().filter(destacada).chain(propias).chain(secciones.iter().filter(|s| !destacada(s))) {
        tarjeta_estancia(html, vista, seccion, principal, paralelo);
    }
    html.push_str("</nav>");
    if desde_emergencia { html.push_str("</div>"); }
    html.push_str("</details>");
    if desde_emergencia {
        write!(html, r##"<nav class="hosp-emergencia-accesos" aria-label="Navegación rápida de Emergencia">
            <a href="#resumen-estancia" class="hosp-emergencia-acceso">{0}<span>Resumen</span></a>
            <a href="#panel-clinico" class="hosp-emergencia-acceso" data-emergencia-ir-registro>{1}<span>Registro</span></a>
            <a href="#panel-consulta" class="hosp-emergencia-acceso" data-emergencia-ir-consulta>{2}<span>Consulta</span></a>
        </nav>"##,super::vista::icono("contact"),super::vista::icono("clipboard2-plus"),super::vista::icono("eye")).unwrap();
    }
    html.push_str(r#"</aside><div id="panel-consulta">"#);
    if let Some(seccion) = consulta {
        let cerrar = vista.url(principal, None);
        abrir_panel(html, seccion.titulo, "Cerrar consulta", &cerrar, "eye");
        if propias.iter().any(|s| s.clave == seccion.clave) {
            html.push_str(lectura);
        } else {
            if ficha && seccion.clave == "enfermeria" {
                write!(html,r#"<p><a class="amb-btn" href="/hospital/servicios/enfermeria?estancia={id}">Abrir área de Enfermería</a></p>"#).unwrap();
                super::cuenta::medicacion_enfermeria(html,db,sesion,id,activa,cifrado,None)?;
                html.push_str("<h3>Cuidados de enfermería</h3>");
            }
            registros_estancia(db, sesion, id, vista, seccion, principal, cifrado, html)?;
        }
        html.push_str("</div></section>");
    }
    html.push_str("</div></div>");
    Ok(())
}

fn espacio_enfermeria(
    html: &mut String, db: &mut Conexion, sesion: &Sesion, estancia: u64, activa: bool,
    cifrado: Option<&CifradoClinico>, vista: &VistaEstancia<'_>, filtros: &HashMap<String, String>,
) -> Result<(), Error> {
    let ficha = sesion.cuenta.permiso("hospitalizacion.ficha", "leer");
    let panel = match filtros.get("panel").map(String::as_str) {
        Some("balance") if ficha => "balance",
        Some("medicacion") if ficha => "medicacion",
        Some("cuidados") => "cuidados",
        _ if filtros.get("trabajo").is_some_and(|trabajo| trabajo == "enfermeria") => "cuidados",
        _ if ficha => "medicacion",
        _ => "cuidados",
    };
    html.push_str(r#"<section id="enfermeria-trabajo" class="amb-panel hosp-accesos-medicos">
        <div class="amb-panel-head"><h2>Atención de enfermería</h2></div>
        <nav class="hosp-service-grid" aria-label="Tareas de enfermería">"#);
    for (clave, titulo, detalle, icono) in [
        ("medicacion", "Administración de medicamentos", "Indicaciones y dosis programadas", "capsule"),
        ("balance", "Hidratación y balance hídrico", "Ingresos y egresos de líquidos", "droplet"),
        ("cuidados", "Cuidados, controles y turno", "Actividades y entrega de turno", "medkit"),
    ] {
        if !ficha && clave != "cuidados" { continue; }
        let actual = if panel == clave { r#" aria-current="page""# } else { "" };
        write!(html,r##"<a class="amb-shortcut hosp-service"{actual} href="{}&amp;panel={clave}#enfermeria-trabajo"><span class="amb-icon-tile">{}</span><span><strong>{titulo}</strong><small>{detalle}</small></span></a>"##,
            e(&vista.base),super::vista::icono(icono)).unwrap();
    }
    html.push_str("</nav></section>");
    match panel {
        "medicacion" => {
            write!(html,r#"<p class="amb-actions"><a class="amb-btn" href="/hospital/estancias/{estancia}/consumos">Historial de administración y consumos</a>
                <a class="amb-btn" href="/hospital/estancias/{estancia}/formularios/022?pdf=1" target="_blank" rel="noopener">Registro de administración 022</a></p>"#).unwrap();
            let dosis = id_valido(&json!(filtros.get("dosis")), "dosis")?;
            super::cuenta::medicacion_enfermeria(html, db, sesion, estancia, activa, cifrado, dosis)?;
        }
        "balance" => {
            html.push_str(r#"<section class="amb-panel"><div class="amb-panel-head"><h2>Hidratación y balance hídrico</h2></div><div class="hosp-panel-contenido amb-stack">"#);
            super::expediente::balance_enfermeria(html, db, sesion, estancia, activa, cifrado, filtros.get("fecha").map(String::as_str))?;
            html.push_str("</div></section>");
        }
        _ => {
            html.push_str(r#"<section class="amb-panel" id="panel-consulta"><div class="amb-panel-head"><h2>Cuidados y entrega de turno</h2></div><div class="hosp-panel-contenido amb-stack">"#);
            if activa && cifrado.is_some() && sesion.cuenta.permiso(&permiso("enfermeria"), "escribir") {
                let clave = identificador().ok_or(Error::Base)?;
                write!(html,r#"<form class="amb-form" action="/hospital/servicios/enfermeria/solicitudes" method="post">
                    <h3>Registrar cuidado o control</h3><input type="hidden" name="estancia" value="{estancia}">
                    <input type="hidden" name="clave" value="{clave}"><input type="hidden" name="base_estancia" value="{}">
                    <input type="hidden" name="prioridad" value="normal"><input type="hidden" name="registro_enfermeria" value="1">
                    <div class="hosp-form-grid"><label>Tipo de registro<select name="hosp_campos[categoria]" required>"#,e(&vista.base)).unwrap();
                opciones(html, CONTROLES_ENFERMERIA);
                html.push_str(r#"</select></label>
                    <label>Fecha y hora del cuidado<input type="datetime-local" name="hosp_campos[momento]" required></label>
                    <label>Turno de enfermería<input name="hosp_campos[turno]" maxlength="240" placeholder="Ej. Noche · 19:00 a 07:00"></label></div>
                    <label>Cuidado o actividad<input name="hosp_titulo" maxlength="180" required></label>
                    <label>Detalle, observaciones o valores medidos<textarea name="hosp_detalle" maxlength="6000" required></textarea></label>
                    <label>Pendientes del siguiente turno<textarea name="hosp_campos[pendientes]" maxlength="240"></textarea></label>
                    <button class="amb-btn hosp-btn-action" type="submit">Guardar registro de enfermería</button></form>"#);
            }
            if ficha {
                write!(html,r#"<p><a class="amb-btn" href="/hospital/estancias/{estancia}/formularios/120">Historial de intervenciones 120</a></p>"#).unwrap();
            }
            html.push_str("<h3>Registros de cuidados y turno</h3>");
            let seccion = SeccionEstancia { clave: "enfermeria", titulo: "Enfermería", icono: "medkit", resumen: String::new(), escritura: false };
            registros_estancia(db, sesion, estancia, vista, &seccion, Some("enfermeria"), cifrado, html)?;
            html.push_str("</div></section>");
        }
    }
    Ok(())
}

fn accesos_medicos(html: &mut String, vista: &VistaEstancia<'_>, secciones: &[SeccionEstancia], trabajo: Option<&str>, consulta: Option<&str>) {
    let mut acciones = String::new();
    for (area,titulo) in [("laboratorio","Solicitar laboratorio"),("imagenes","Solicitar imágenes"),("procedimientos","Solicitar procedimientos"),("farmacia","Medicamentos")] {
        if secciones.iter().any(|s| s.clave == area && s.escritura) {
            let url = vista.url(Some(area), consulta);
            let icono = super::vista::ficha_listado(area).2;
            write!(acciones,r##"<a class="amb-btn hosp-btn-action" href="{}#panel-clinico">{} {titulo}</a>"##,e(&url),super::vista::icono(icono)).unwrap();
        }
    }
    for (area, titulo) in [("ordenes","Ver solicitudes"),("resultados","Ver resultados")] {
        if secciones.iter().any(|s| s.clave == area) {
            let url = vista.url(trabajo,Some(area));
            let marcada = if consulta==Some(area) { r#" aria-current="true""# } else { "" };
            write!(acciones,r##"<a class="amb-btn" data-hosp-consulta href="{}#panel-consulta"{marcada}>{titulo}</a>"##,e(&url)).unwrap();
        }
    }
    if !acciones.is_empty() {
        write!(html,r#"<section class="amb-panel hosp-accesos-medicos"><div class="amb-panel-head"><h2>Solicitudes y resultados</h2></div>
            <nav class="hosp-panel-contenido" aria-label="Órdenes y resultados de la estancia">{acciones}</nav></section>"#).unwrap();
    }
}

fn abrir_panel(html: &mut String, titulo: &str, cerrar: &str, url: &str, icono: &str) {
    write!(html, r#"<section class="amb-panel hosp-panel-estancia"><div class="amb-panel-head">
        <h2>{} {}</h2><a class="amb-btn amb-small amb-btn-on-blue" href="{}#espacio-estancia">{} {cerrar}</a></div>
        <div class="hosp-panel-contenido">"#, super::vista::icono(icono), e(titulo), e(url), super::vista::icono("x-circle")).unwrap();
}

pub(super) fn campo_registro(html: &mut String, titulo: &str, valor: &str, unidad: &str) {
    write!(html, "<div><dt>{}</dt><dd>{}", e(titulo), e(valor)).unwrap();
    if !unidad.is_empty() {
        write!(html, " <span>{}</span>", e(unidad)).unwrap();
    }
    html.push_str("</dd></div>");
}

fn detalle_solicitud(html: &mut String, configuracion: &Servicio, datos: &Value) {
    write!(html, r#"<p class="hosp-registro-nota">{}</p>"#,
        e(datos["detalle"].as_str().unwrap_or("Contenido cifrado no disponible."))).unwrap();
    ordenes_catalogo::mostrar(html, datos, configuracion.clave);
    let mut campos = String::new();
    for (clave, etiqueta) in configuracion.campos {
        if let Some(valor) = datos["campos"][clave].as_str().filter(|valor| !valor.trim().is_empty()) {
            let formato;
            let valor = if matches!(*clave, "programacion" | "momento") && fecha_hora_valida(valor) {
                formato = listado::fecha_visible(valor);
                &formato
            } else { valor };
            campo_registro(&mut campos, etiqueta, valor, "");
        }
    }
    if !campos.is_empty() {
        write!(html, r#"<dl class="amb-measurements hosp-registro-datos">{campos}</dl>"#).unwrap();
    }
}

pub(super) fn campos_solicitud(area: &str) -> &'static [(&'static str, &'static str)] {
    servicio(area).map_or(&[], |config| config.campos)
}

fn tarjeta_estancia(html: &mut String, vista: &VistaEstancia<'_>, s: &SeccionEstancia, principal: Option<&str>, paralelo: Option<&str>) {
    let editando = principal == Some(s.clave);
    let consultando = paralelo == Some(s.clave);
    let seleccion = if editando || consultando { " amb-card-open" } else { "" };
    let controles = if s.escritura { " hosp-card-edita" } else { "" };
    let icono = super::vista::icono(s.icono);
    write!(html, r#"<article class="amb-clinical-card{seleccion}{controles}" data-seccion-hospitalaria="{}"><div class="amb-clinical-head">
        <span class="amb-icon-tile">{icono}</span><strong>{}</strong></div><div class="amb-card-resumen"><small>{}</small></div>"#,
        e(s.clave), e(s.titulo), e(&s.resumen)).unwrap();
    if s.escritura {
        let url = vista.url((!editando).then_some(s.clave), paralelo);
        let (accion, ancla) = if editando { ("Cerrar edición de", "espacio-estancia") } else { ("Registrar en", "panel-clinico") };
        write!(html, r#"<a class="amb-plus amb-card-plus" href="{}#{ancla}" aria-label="{accion} {}" title="{accion} {}" aria-controls="panel-clinico" aria-expanded="{editando}"></a>"#,
            e(&url), e(s.titulo), e(s.titulo)).unwrap();
    }
    let url = vista.url(principal, (!consultando).then_some(s.clave));
    let (accion, ancla) = if consultando { ("Cerrar consulta de", "espacio-estancia") } else { ("Ver", "panel-consulta") };
    write!(html, r#"<a class="amb-card-ver" href="{}#{ancla}" aria-label="{accion} {}" title="{accion} {}" aria-controls="panel-consulta" aria-expanded="{consultando}">{}</a></article>"#,
        e(&url), e(s.titulo), e(s.titulo), super::vista::icono("eye")).unwrap();
}

fn registros_estancia(
    db: &mut Conexion, sesion: &Sesion, id: u64, vista: &VistaEstancia<'_>, seccion: &SeccionEstancia,
    principal: Option<&str>, cifrado: Option<&CifradoClinico>, html: &mut String,
) -> Result<(), Error> {
    let area = seccion.clave;
    let agrupada = matches!(area, "ordenes" | "resultados");
    let mut areas: Vec<_> = SERVICIOS.iter().filter(|s| s.clave == area || agrupada && sesion.cuenta.permiso(&permiso(s.clave), "leer")).map(|s| s.clave).collect();
    let tipo_resultado = vista.tipo_resultado.filter(|tipo| area=="resultados" && areas.contains(tipo));
    if area == "resultados" && areas.iter().any(|tipo| matches!(*tipo,"laboratorio"|"imagenes"|"procedimientos")) {
        html.push_str(r#"<nav class="hosp-filtro-resultados" aria-label="Tipo de resultado">"#);
        for (tipo, titulo) in [(None,"Todos"),(Some("laboratorio"),"Laboratorio"),(Some("imagenes"),"Imágenes"),(Some("procedimientos"),"Procedimientos")] {
            if tipo.is_some_and(|tipo| !areas.contains(&tipo)) { continue; }
            let mut url = vista.url(principal,Some(area));
            if let Some(tipo) = tipo { write!(url,"&tipo_resultado={tipo}").unwrap(); }
            let marcada = if tipo_resultado==tipo { r#" aria-current="true""# } else { "" };
            write!(html,r##"<a class="amb-btn amb-small" data-hosp-consulta href="{}#panel-consulta"{marcada}>{titulo}</a>"##,e(&url)).unwrap();
        }
        html.push_str("</nav>");
    }
    if let Some(tipo) = tipo_resultado { areas.retain(|area| *area==tipo); }
    let filtros = vista.filtros.as_ref().filter(|filtros| filtros.area == area);
    if let Some(filtros) = filtros {
        write!(html, r#"<details class="hosp-filtros-panel"><summary>Filtrar registros</summary>
            <form class="amb-form" action="{}" method="get">
            <input type="hidden" name="estancia" value="{id}"><input type="hidden" name="trabajo" value="{}">
            <input type="hidden" name="consulta" value="{area}"><div class="hosp-form-grid">
            <label>Desde<input type="date" name="desde" value="{}"></label>
            <label>Hasta<input type="date" name="hasta" value="{}"></label>
            <label>Prioridad<select name="prioridad"><option value="">Todas</option>"#,
            e(&registros(area)), e(principal.unwrap_or_default()), e(filtros.texto.desde), e(filtros.texto.hasta)).unwrap();
        for (clave, titulo) in PRIORIDADES {
            let seleccionado = if *clave == filtros.prioridad { " selected" } else { "" };
            write!(html, r#"<option value="{clave}"{seleccionado}>{titulo}</option>"#).unwrap();
        }
        html.push_str("</select></label>");
        if area != "resultados" {
            html.push_str(r#"<label>Estado<select name="estado"><option value="">Todos</option>"#);
            for (clave, titulo) in TAREAS {
                let seleccionado = if *clave == filtros.estado { " selected" } else { "" };
                write!(html, r#"<option value="{clave}"{seleccionado}>{titulo}</option>"#).unwrap();
            }
            html.push_str("</select></label>");
        }
        html.push_str(r#"</div><button class="amb-btn amb-small" type="submit">Buscar</button></form></details>"#);
    }
    let filas: Vec<(u64, String, String, String, String, String, Option<String>, String, bool, bool)> = if areas.is_empty() {
        Vec::new()
    } else {
        let marcas = vec!["?"; areas.len()].join(",");
        let mut params = vec![sesion.empresa.into(), id.into()];
        params.extend(areas.into_iter().map(mysql::Value::from));
        let fecha = if area == "resultados" { "s.updated_at" } else { "s.created_at" };
        let (critico,revisado) = (super::pendientes::CRITICO,super::pendientes::REVISADO);
        let mut sql = format!("SELECT s.id,s.area,s.estado,s.prioridad,s.contenido,CONCAT_WS('',{fecha}),
            (SELECT h.detalle FROM hosp_solicitud_eventos h WHERE h.id_solicitud=s.id AND h.estado=s.estado AND h.detalle IS NOT NULL ORDER BY h.id DESC LIMIT 1),
            COALESCE(u.name,''),
            EXISTS(SELECT 1 FROM hosp_solicitud_eventos x WHERE x.id_solicitud=s.id AND x.estado='{critico}'),
            EXISTS(SELECT 1 FROM hosp_solicitud_eventos x WHERE x.id_solicitud=s.id AND x.estado='{revisado}')
            FROM hosp_solicitudes s JOIN hosp_estancias e ON e.id=s.id_estancia JOIN personas p ON p.id=e.id_persona LEFT JOIN users u ON u.id=s.id_usuario
            WHERE e.id_empresa=? AND e.id=? AND s.area IN ({marcas})");
        if area == "resultados" { sql.push_str(" AND s.estado='completada'"); }
        if let Some(filtros) = filtros {
            sql.push_str(" AND (?='' OR s.estado=?) AND (?='' OR s.prioridad=?)");
            params.extend([filtros.estado.into(), filtros.estado.into(), filtros.prioridad.into(), filtros.prioridad.into()]);
            filtros.texto.aplicar(&mut sql, &mut params, listado::PACIENTE, Some(fecha));
        }
        let orden = if area == "resultados" { "s.updated_at DESC,s.id DESC" }
            else { "CASE s.prioridad WHEN 'urgente' THEN 0 WHEN 'prioritaria' THEN 1 ELSE 2 END,s.id DESC" };
        write!(sql," ORDER BY {orden} LIMIT 16 OFFSET ?").unwrap();
        params.push((15 * (vista.pagina - 1)).into());
        db.exec(sql, mysql::Params::Positional(params))?
    };
    if filas.is_empty() {
        listado::vacio(html, "Sin registros para esta sección.", seccion.icono);
    }
    for (solicitud, area, estado, prioridad, contenido, fecha, resultado, autor, critico, revisado) in filas.iter().take(15) {
        let config = servicio(area)?;
        let datos = leer(cifrado, contenido);
        write!(html, r#"<article class="amb-record hosp-registro-panel"><header class="hosp-registro-head">
            <strong>{}</strong><small>{}</small></header><div class="hosp-registro-etiquetas">
            <span class="amb-badge">{}</span><span class="amb-badge">{}</span>"#,
            e(datos["titulo"].as_str().unwrap_or("Solicitud")), listado::fecha_visible(fecha),
            e(etiqueta(TAREAS, estado)), e(etiqueta(PRIORIDADES, prioridad))).unwrap();
        if agrupada {
            write!(html, "<small>{}</small>", e(config.titulo)).unwrap();
        }
        if area == "enfermeria" && !autor.is_empty() {
            write!(html, "<small>Registrado por {}</small>", e(autor)).unwrap();
        }
        if estado == "completada" && resultado.is_some() && super::pendientes::AREAS.contains(&area.as_str()) {
            if *critico { html.push_str(r#"<span class="amb-badge">Resultado crítico</span>"#); }
            let revision = if *revisado { "Revisión registrada" } else { "Pendiente de revisión clínica" };
            write!(html,r#"<span class="amb-badge">{revision}</span>"#).unwrap();
        }
        html.push_str("</div>");
        detalle_solicitud(html, config, &datos);
        if let Some(resultado) = resultado {
            let texto = cifrado.and_then(|c| resumen_informe(c,resultado,area));
            let titulo = if estado == "cancelada" { "Motivo de cancelación" } else { config.resultado };
            write!(html, r#"<div class="hosp-registro-resultado"><strong>{}</strong><p class="hosp-registro-nota">{}</p></div>"#,
                e(titulo), e(texto.as_deref().unwrap_or("Contenido cifrado no disponible."))).unwrap();
        }
        if area == "farmacia" {
            receta_hospitalaria::enlace(html, *solicitud, estado, &datos);
        }
        super::expediente::enlace_orden(html, sesion, area, id, *solicitud, false);
        write!(html, r#"<a class="amb-inline-action" href="{}">Abrir ficha del registro</a></article>"#, ficha(area, *solicitud)).unwrap();
    }
    let mut base = vista.url(principal, Some(area));
    if let Some(tipo) = tipo_resultado { write!(base,"&tipo_resultado={tipo}").unwrap(); }
    let base = filtros.map_or_else(|| e(&base), |filtros| {
        let parametros = filtros.texto.url("", &[("estado", filtros.estado), ("prioridad", filtros.prioridad)]);
        format!("{}&amp;{}", e(&base), parametros.trim_start_matches('?'))
    });
    for (visible, pagina, titulo) in [(vista.pagina > 1, vista.pagina - 1, "Anterior"), (filas.len() > 15, vista.pagina + 1, "Siguiente")] {
        if visible {
            write!(html, r#"<a class="amb-btn amb-small" data-hosp-consulta href="{base}&amp;pagina_panel={pagina}#panel-consulta">{titulo}</a>"#).unwrap();
        }
    }
    Ok(())
}

async fn registros_emergencia(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    bandeja(estado, headers, "emergencia".into(), filtros).await
}
async fn registros_cirugia(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    bandeja(estado, headers, "cirugia".into(), filtros).await
}

pub(super) async fn bandeja(
    estado: Estado,
    headers: HeaderMap,
    area: String,
    filtros: HashMap<String, String>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,HOSPITAL,false,move |db,sesion| {
        let resultados = area == "resultados";
        let individual = if resultados || area == "ordenes" { None } else { Some(servicio(&area)?) };
        exigir(&sesion,&permiso(&area),"leer")?;
        let visibles = match individual {
            Some(servicio) => vec![servicio.clave],
            None => SERVICIOS.iter().filter(|s| sesion.cuenta.permiso(&permiso(s.clave),"leer")).map(|s| s.clave).collect(),
        };
        let titulo_general = if resultados { "Resultados clínicos" } else { "Órdenes clínicas" };
        let titulo = individual.map_or(titulo_general, |s| s.titulo);
        let base = registros(&area);
        let estancia = id_valido(&json!(filtros.get("estancia")),"estancia")?;
        let filtro = listado::Filtros::leer(&filtros)?;
        let mut html = if estancia.is_some() {
            inicio_ficha(&sesion, &area, titulo)
        } else {
            super::vista::entrada_listado(&sesion.cuenta.nombre, sesion.cuenta.permiso("ambulatorio.index", "leer"), &area, titulo)
        };
        let estados = [("", "Todos")].into_iter().chain(TAREAS.iter().copied()).collect::<Vec<_>>();
        let prioridades = [("", "Todas")].into_iter().chain(PRIORIDADES.iter().copied()).collect::<Vec<_>>();
        let estado_filtro = if resultados { "completada" } else { listado::opcion(&filtros,"estado",&estados)? };
        let prioridad_filtro = listado::opcion(&filtros, "prioridad", &prioridades)?;
        let egresados = match filtros.get("censo").map(String::as_str) {
            None|Some("activos"|"") => false,
            Some("egresados") => true,
            _ => return Err(Error::Campo("censo","Selecciona estancias activas o egresadas.")),
        };
        let pagina = filtros.get("pagina").and_then(|p|p.parse::<u32>().ok()).unwrap_or(1).clamp(1,10000);
        let puede_solicitar = individual.is_some() && cifrado.is_some() && sesion.cuenta.permiso(&permiso(&area),"escribir");
        let unidad = restringido(&area).then_some(area.as_str());
        let se_puede_elegir = sesion.cuenta.permiso("hospitalizacion.ficha","leer") || (puede_solicitar && unidad.is_none());
        let mut selector_estancia = String::new();
        if let Some(estancia) = estancia {
            let paciente: Option<(String,String,bool)> = db.exec_first("SELECT TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),e.unidad,e.egreso_at IS NOT NULL
                FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona WHERE e.id_empresa=? AND e.id=?",
                (sesion.empresa,estancia))?;
            let (paciente,ubicacion,cerrada) = paciente.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let relacionada = visibles.iter().try_fold(false, |encontrada,servicio| -> Result<bool,Error> {
                if encontrada { return Ok(true); }
                Ok(db.exec_first::<u64,_>("SELECT id FROM hosp_solicitudes WHERE id_estancia=? AND area=? LIMIT 1",(estancia,servicio))?.is_some())
            })?;
            if !relacionada && (!se_puede_elegir || unidad.is_some_and(|u| u != ubicacion)) {
                return Err(Error::Estado(StatusCode::NOT_FOUND));
            }
            let mut enlaces = enlaces_proceso(&sesion, estancia, &base, "Ver toda la bandeja");
            if area=="hospitalizacion" && !cerrada && sesion.cuenta.permiso("hospitalizacion.ficha","leer")
                && super::hospital::entrega_pendiente(db,estancia)?.is_some() {
                write!(enlaces,r##"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{estancia}?consulta=traslado#panel-consulta">Entrega clínica pendiente</a>"##).unwrap();
            }
            html.push_str(&super::vista::encabezado_estancia(&paciente, &[
                ("Unidad", unidad_visible(&ubicacion)),
                ("Estado", if cerrada { "Egresada" } else { "Activa" }),
            ], &enlaces, &super::filiacion::aviso_estancia(db,&sesion,estancia,&ubicacion,!cerrada)?));
            let resumen = format!(r#"<section class="amb-panel amb-patient-details"><div class="amb-panel-head"><h2>Datos principales de la estancia</h2></div>
                <div class="amb-patient-strip"><div><small>Paciente</small><strong>{}</strong></div>
                <div><small>Unidad</small><strong>{}</strong></div><div><small>Estado</small><strong>{}</strong></div></div></section>"#,
                e(&paciente), e(unidad_visible(&ubicacion)), if cerrada { "Egresada" } else { "Activa" });
            let mut vista = VistaEstancia::nueva(format!("{base}?estancia={estancia}"), &filtros);
            vista.filtros = Some(FiltrosRegistros { area: &area, texto: filtro, estado: estado_filtro, prioridad: prioridad_filtro });
            if !filtros.contains_key("trabajo") && !filtros.contains_key("consulta") {
                if puede_solicitar && !cerrada && unidad.is_none_or(|u| u == ubicacion) {
                    vista.trabajo = individual.map(|s| s.clave);
                }
                vista.consulta = Some(&area);
            }
            if area == "enfermeria" {
                espacio_enfermeria(&mut html, db, &sesion, estancia, !cerrada, cifrado.as_deref(), &vista, &filtros)?;
            } else {
                espacio_estancia(db, &sesion, estancia, &ubicacion, !cerrada, cifrado.as_deref(), Some(&area), &vista, &resumen, &[], "", "", &mut html)?;
            }
            return Ok(cerrar(titulo, html));
        } else if !resultados && (se_puede_elegir || unidad.is_some()) {
            let filiacion = super::filiacion::faltantes_sql();
            let mut sql = format!("SELECT e.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),e.unidad,{filiacion}
                FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona WHERE e.id_empresa=? AND (e.egreso_at IS NOT NULL)=?
                AND (COALESCE(?, '')='' OR e.unidad=?)");
            let mut parametros = vec![sesion.empresa.into(), egresados.into(), unidad.into(), unidad.into()];
            filtro.aplicar(&mut sql, &mut parametros, listado::PACIENTE, None);
            sql.push_str(" ORDER BY e.id DESC LIMIT 26 OFFSET ?");
            parametros.push((25 * (pagina - 1)).into());
            let filas: Vec<(u64,String,String,u8)> = db.exec(sql,mysql::Params::Positional(parametros))?;
            let activos = filtro.url(&base, &[("censo", "activos"), ("estado", estado_filtro), ("prioridad", prioridad_filtro)]);
            let egresos = filtro.url(&base, &[("censo", "egresados"), ("estado", estado_filtro), ("prioridad", prioridad_filtro)]);
            write!(selector_estancia,r#"<section class="amb-panel" id="seleccionar-estancia"><div class="amb-panel-head"><h2>Seleccionar estancia</h2>
                <div class="amb-actions"><a class="amb-btn amb-small" href="{activos}#seleccionar-estancia">Activas</a>
                <a class="amb-btn amb-small" href="{egresos}#seleccionar-estancia">Egresadas</a></div></div>"#).unwrap();
            if filas.is_empty() {
                listado::vacio(&mut selector_estancia, "Sin estancias para esta selección.", "users");
            } else {
                selector_estancia.push_str(r#"<div class="amb-table-wrap"><table class="amb-table"><thead><tr><th>Paciente</th><th>Unidad</th><th>Acción</th></tr></thead><tbody>"#);
            }
            for (id,paciente,ubicacion,filiacion) in filas.iter().take(25) {
                let accion = if se_puede_elegir || sesion.cuenta.permiso(&permiso(&area),"escribir") {
                    format!(r#"<a class="amb-btn amb-small" href="{base}?estancia={id}">Abrir estancia</a>"#)
                } else {
                    "—".into()
                };
                let aviso = super::filiacion::aviso(Some(*filiacion),true);
                write!(selector_estancia,"<tr><td>{}{aviso}</td><td>{}</td><td>{accion}</td></tr>",e(paciente),e(unidad_visible(ubicacion))).unwrap();
            }
            if !filas.is_empty() { selector_estancia.push_str("</tbody></table></div>"); }
            super::vista::paginacion(&mut selector_estancia, if egresados { &egresos } else { &activos }, pagina, filas.len() > 25);
            selector_estancia.push_str("</section>");
        }
        let pag_solicitudes = filtros.get("pagina_solicitudes").and_then(|p|p.parse::<u32>().ok()).unwrap_or(1).clamp(1,10000);
        if estancia.is_none() {
            let pendientes = format!("{base}?estado=pendiente");
            let terminadas = format!("{base}?estado=completada");
            let mut accesos = vec![("#filtros-hospitalarios", "Buscar paciente", "Filtrar por nombre, identificación o fecha", "search")];
            if resultados {
                accesos.push(("/hospital/servicios/ordenes", "Órdenes clínicas", "Consultar las solicitudes de origen", "clipboard2-plus"));
            } else {
                accesos.push((&pendientes, "Pendientes", "Solicitudes por atender", "clock"));
                accesos.push((&terminadas, "Completadas", "Consultar registros cerrados", "file-earmark-text"));
            }
            if !selector_estancia.is_empty() {
                accesos.push(("#seleccionar-estancia", "Seleccionar estancia", "Abrir la atención de un paciente", "users"));
            }
            if area == "ordenes" {
                accesos.push(("/hospital/servicios/resultados", "Resultados clínicos", "Consultar informes completados", "file-earmark-text"));
            }
            let (nombre, detalle, simbolo) = super::vista::ficha_listado(&area);
            listado::accesos(&mut html, (nombre, detalle, simbolo), &accesos);
        }
        let mut selectores = vec![("prioridad", "Prioridad", prioridades.as_slice(), prioridad_filtro)];
        if !resultados { selectores.push(("estado", "Estado", estados.as_slice(), estado_filtro)); }
        if !selector_estancia.is_empty() {
            const CENSOS: &[(&str, &str)] = &[("activos", "Activas"), ("egresados", "Egresadas")];
            selectores.push(("censo", "Estancias para seleccionar", CENSOS, if egresados { "egresados" } else { "activos" }));
        }
        listado::filtros(&mut html, &base, &filtro, "Paciente o identificación", true, &selectores, estancia);
        let (nombre, _, simbolo) = super::vista::ficha_listado(&area);
        listado::resultados(&mut html, nombre, &filtro.periodo());
        if !visibles.is_empty() {
            let marcas = vec!["?";visibles.len()].join(",");
            let orden = if resultados { "s.updated_at DESC,s.id DESC" }
                else { "CASE s.prioridad WHEN 'urgente' THEN 0 WHEN 'prioritaria' THEN 1 ELSE 2 END,s.id DESC" };
            let fecha = if resultados { "s.updated_at" } else { "s.created_at" };
            let filiacion = super::filiacion::faltantes_sql();
            let mut sql=format!("SELECT s.id,s.area,s.estado,s.prioridad,s.contenido,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),CONCAT_WS('',{fecha}),{filiacion}
                FROM hosp_solicitudes s JOIN hosp_estancias e ON e.id=s.id_estancia JOIN personas p ON p.id=e.id_persona
                WHERE e.id_empresa=? AND s.area IN ({marcas}) AND (COALESCE(?,0)=0 OR e.id=?)
                AND (?='' OR s.estado=?) AND (?='' OR s.prioridad=?)");
            let mut params = vec![mysql::Value::from(sesion.empresa)];
            params.extend(visibles.into_iter().map(mysql::Value::from));
            params.extend([estancia.into(),estancia.into(),estado_filtro.into(),estado_filtro.into(),prioridad_filtro.into(),prioridad_filtro.into()]);
            filtro.aplicar(&mut sql, &mut params, listado::PACIENTE, Some(fecha));
            write!(sql," ORDER BY {orden} LIMIT 26 OFFSET ?").unwrap();
            params.push((25*(pag_solicitudes-1)).into());
            let filas: Vec<(u64,String,String,String,String,String,Option<String>,u8)> = db.exec(sql,mysql::Params::Positional(params))?;
            let (vacio, accion) = if resultados { ("Sin resultados para esta selección.", "Ver resultado") }
                else { ("Sin solicitudes para esta selección.", "Ver solicitud") };
            if filas.is_empty() {
                listado::vacio(&mut html, vacio, simbolo);
            } else {
                let asunto = individual.map_or("Solicitud de origen", |servicio| servicio.asunto);
                let fecha = if resultados { "Fecha del resultado" } else { "Fecha de solicitud" };
                write!(html,r#"<div class="amb-table-wrap"><table class="amb-table"><thead><tr><th>{fecha}</th><th>Paciente</th><th>{asunto}</th><th>Prioridad</th><th>Estado</th><th>Acción</th></tr></thead><tbody>"#).unwrap();
            }
            for (id,area,estado,prioridad,cifrado_fila,paciente,fecha,filiacion) in filas.iter().take(25) {
                let contenido=leer(cifrado.as_deref(),cifrado_fila);
                let asunto=contenido["titulo"].as_str().unwrap_or("Contenido cifrado");
                let origen = if individual.is_none() {
                    format!(r#"<small class="hosp-result-source">{}</small>"#, e(servicio(area)?.titulo))
                } else { String::new() };
                let aviso = super::filiacion::aviso(Some(*filiacion),true);
                write!(html,r#"<tr><td>{}</td><td><strong>{}</strong>{aviso}</td><td>{}{origen}</td><td>{}</td><td><span class="amb-badge">{}</span></td><td><a class="amb-btn amb-small" href="{}">{accion}</a></td></tr>"#,
                    listado::fecha_visible(fecha.as_deref().unwrap_or("—")),e(paciente),e(asunto),e(etiqueta(PRIORIDADES,prioridad)),e(etiqueta(TAREAS,estado)),ficha(area,*id)).unwrap();
            }
            if !filas.is_empty() { html.push_str("</tbody></table></div>"); }
            let id = estancia.map_or_else(String::new, |id| id.to_string());
            let censo = if egresados { "egresados" } else { "" };
            let url = filtro.url(&base, &[("estado", estado_filtro), ("prioridad", prioridad_filtro), ("estancia", &id), ("censo", censo)]);
            paginas(&mut html,&url,pag_solicitudes,filas.len()>25,"pagina_solicitudes");
        } else {
            listado::vacio(&mut html, "Sin servicios disponibles.", simbolo);
        }
        html.push_str("</section>");
        html.push_str(&selector_estancia);
        Ok(cerrar(titulo,html))
    }).await
}

fn paginas(html: &mut String, base: &str, pagina: u32, siguiente: bool, param: &str) {
    if pagina > 1 {
        write!(
            html,
            r#"<a class="amb-btn amb-small" href="{base}{param}={}">Anterior</a>"#,
            pagina - 1
        )
        .unwrap();
    }
    if siguiente {
        write!(
            html,
            r#"<a class="amb-btn amb-small" href="{base}{param}={}">Siguiente</a>"#,
            pagina + 1
        )
        .unwrap();
    }
}

fn formulario(html: &mut String, servicio: &Servicio, estancia: u64, base: &str, consulta: Option<&str>, receta: bool, hospitalizacion: bool) -> Result<(), Error> {
    let clave = identificador().ok_or(Error::Base)?;
    let titulo = match servicio.clave {
        "laboratorio" => "Solicitar laboratorio",
        "imagenes" => "Solicitar imágenes",
        "procedimientos" => "Solicitar procedimientos",
        "enfermeria" => "Registrar cuidado de enfermería",
        "farmacia" if receta => "Prescribir medicamento",
        _ => "Nueva solicitud",
    };
    write!(html,r#"<form id="nueva-solicitud" class="amb-form" action="{}/solicitudes" method="post">
        <h2>{}</h2><input type="hidden" name="estancia" value="{estancia}"><input type="hidden" name="clave" value="{clave}">
        <input type="hidden" name="base_estancia" value="{}"><input type="hidden" name="consulta_estancia" value="{}">
        <label>Prioridad<select name="prioridad" required>"#,ruta(servicio.clave),titulo,e(base),e(consulta.unwrap_or_default())).unwrap();
    opciones(html, PRIORIDADES);
    html.push_str("</select></label>");
    let catalogo = requiere_catalogo(servicio.clave, hospitalizacion);
    if servicio.clave == "cirugia" {
        cirugia::selector_procedimiento(html, servicio.asunto);
    } else if !receta && !catalogo {
        write!(html,r#"<label>{}<input name="hosp_titulo" maxlength="180" required></label>"#,servicio.asunto).unwrap();
    }
    if !receta {
        let etiqueta = if matches!(servicio.clave,"laboratorio"|"imagenes"|"procedimientos") { "Motivo clínico e indicaciones" } else { "Detalle" };
        write!(html,r#"<label>{etiqueta}<textarea name="hosp_detalle" maxlength="6000" required></textarea></label>"#).unwrap();
    }
    html.push_str(r#"<div class="hosp-form-grid">"#);
    if servicio.clave == "farmacia" {
        write!(html,r#"<label>Medicamento del catálogo<select name="id_producto" data-select2-url="/hospital/consumos/productos?inventariable=1&amp;medicacion=1&amp;estancia={estancia}" data-select2-min="0" data-select2-medicamento required><option value="">Buscar por nombre o código</option></select><small data-medicamento-presentacion aria-live="polite" hidden></small></label>"#).unwrap();
    }
    for (clave, titulo) in servicio.campos.iter().filter(|_| !receta) {
        if servicio.clave == "enfermeria" && matches!(*clave, "categoria" | "momento") {
            continue;
        }
        if *clave == "embarazo" && !catalogo {
            continue;
        }
        if matches!(*clave, "embarazo" | "cardiologia") {
            let (placeholder, atributo, opciones_estado) = if *clave == "embarazo" {
                ("Sin registrar", "", &[("SÍ", "Sí"), ("NO", "No"), ("NO APLICA", "No aplica"), ("DESCONOCIDO", "Desconocido")][..])
            } else {
                ("Seleccionar", " required", &[("SÍ", "Sí"), ("NO", "No")][..])
            };
            write!(html,r#"<label>{titulo}<select name="hosp_campos[{clave}]"{atributo}><option value="">{placeholder}</option>"#).unwrap();
            opciones(html, opciones_estado);
            html.push_str("</select></label>");
            continue;
        }
        if matches!(*clave, "resumen" | "diagnostico") && servicio.clave == "procedimientos" {
            write!(html,r#"<label>{titulo}<textarea name="hosp_campos[{clave}]" maxlength="2000"></textarea></label>"#).unwrap();
            continue;
        }
        if servicio.clave == "cirugia" && matches!(*clave, "quirofano" | "equipo") {
            cirugia::selector_recurso(html, clave, titulo);
            continue;
        }
        let tipo = if *clave == "programacion" {
            "datetime-local"
        } else {
            "text"
        };
        let conservar = if *clave == "referencia" { " data-hosp-conservar-texto" } else { "" };
        write!(html,r#"<label>{titulo}<input type="{tipo}" name="hosp_campos[{clave}]" maxlength="240"{conservar}></label>"#).unwrap();
    }
    html.push_str("</div>");
    if catalogo {
        ordenes_catalogo::formulario(html, servicio.clave);
    }
    if receta {
        if origen_emergencia(base, estancia) {
            html.push_str(r#"<label>Destino indicado<select name="destino_medicamento" required>
                <option value="enfermeria">Administración durante la atención</option>
                <option value="paciente">Entrega al paciente después del alta</option>
                </select></label>"#);
        }
        html.push_str(r#"<p class="amb-muted">La cantidad total se calcula con la dosis, la frecuencia y la duración, en la unidad que indiques.</p>"#);
        super::receta::campos_pauta(html,"hosp-form-grid");
        html.push_str(r#"<label>Indicaciones adicionales<textarea name="hosp_detalle" maxlength="6000"></textarea></label>"#);
    }
    write!(html,r#"<button class="amb-btn hosp-btn-action" type="submit">{}</button></form>"#, if receta { "Guardar prescripción" } else { "Registrar solicitud" }).unwrap();
    Ok(())
}

fn requiere_catalogo(area: &str, hospitalizacion: bool) -> bool {
    area == "procedimientos" || hospitalizacion && matches!(area, "laboratorio" | "imagenes")
}

async fn solicitar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(area): Path<String>,
    request: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(request).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado, headers, HOSPITAL, true, move |db, sesion| {
        let config = servicio(&area)?;
        exigir(&sesion, &permiso(&area), "leer")?;
        exigir(&sesion, &permiso(&area), "escribir")?;
        let cifrado = cifrado.as_deref().ok_or(Error::Conflicto(
            "Configura el cifrado clínico para registrar solicitudes.",
        ))?;
        let estancia = id_valido(&datos["estancia"], "estancia")?
            .ok_or(Error::Campo("estancia", "Selecciona una estancia activa."))?;
        let clave = requerido(&datos, "clave", 36)?.to_ascii_lowercase();
        if !uuid_valido(&clave) {
            return Err(Error::Campo(
                "clave",
                "Vuelve a abrir el formulario para registrar la solicitud.",
            ));
        }
        let prioridad = opcion(&datos, "prioridad", PRIORIDADES)?;
        let registro_enfermeria = area == "enfermeria" && datos["registro_enfermeria"] == "1";
        let base = datos["base_estancia"].as_str().unwrap_or_default();
        let desde_hospitalizacion = base == format!("/hospital/servicios/hospitalizacion?estancia={estancia}");
        let desde_ficha = base == format!("/hospital/estancias/{estancia}");
        let unidad_receta = if area != "farmacia" {
            None
        } else if origen_emergencia(base, estancia) {
            Some("emergencia")
        } else if desde_hospitalizacion
            || (desde_ficha
                && super::cuenta::estancia(db, sesion.empresa, estancia)?.1 == "hospitalizacion") {
            Some("hospitalizacion")
        } else {
            None
        };
        let receta = unidad_receta.is_some();
        let catalogo = requiere_catalogo(&area, desde_hospitalizacion)
            || matches!(area.as_str(), "laboratorio" | "imagenes") && desde_ficha
                && super::cuenta::estancia(db, sesion.empresa, estancia)?.1 == "hospitalizacion"
            || !datos["hosp_items"].is_null();
        let (titulo, items) = if catalogo {
            let (titulo, items) = ordenes_catalogo::validar(&area, &datos)?;
            (titulo, Some(items))
        } else if receta {
            (String::new(), None)
        } else {
            (requerido_mayusculo(&datos, "hosp_titulo", 180)?, None)
        };
        let detalle = if receta { texto_mayusculo(&datos, "hosp_detalle", 6000)?.unwrap_or_default() }
            else { requerido_mayusculo(&datos, "hosp_detalle", 6000)? };
        let seleccion = if area == "cirugia" {
            if !cirugia::procedimiento_valido(&titulo) {
                return Err(Error::Campo("hosp_titulo", "Selecciona un procedimiento del catálogo."));
            }
            Some(cirugia::Seleccion::leer(&datos)?)
        } else {
            None
        };
        let mut campos = Map::new();
        if !datos["hosp_campos"].is_null() {
            let entrada = datos["hosp_campos"].as_object().ok_or(Error::Campo(
                "hosp_campos",
                "Revisa los datos del servicio.",
            ))?;
            for (clave, valor) in entrada {
                if seleccion.is_some() && matches!(clave.as_str(), "quirofano" | "equipo") {
                    return Err(Error::Campo("hosp_campos", "Selecciona el quirófano y el equipo en el catálogo."));
                }
                let (canonico, _) = config
                    .campos
                    .iter()
                    .find(|(campo, _)| campo == clave)
                    .ok_or(Error::Campo(
                        "hosp_campos",
                        "Hay un campo que no pertenece a este servicio.",
                    ))?;
                if valor.is_null() {
                    continue;
                }
                let maximo = if area == "procedimientos" && matches!(*canonico, "resumen" | "diagnostico") { 2000 } else { 240 };
                let valor = valor
                    .as_str()
                    .map(str::trim)
                    .filter(|texto| texto.chars().count() <= maximo && !texto.contains('\0'))
                    .ok_or(Error::Campo(
                        "hosp_campos",
                        "Revisa los datos del servicio.",
                    ))?;
                if valor.is_empty() {
                    continue;
                }
                if *canonico == "embarazo" && !matches!(valor, "SÍ" | "NO" | "NO APLICA" | "DESCONOCIDO") {
                    return Err(Error::Campo("hosp_campos[embarazo]", "Selecciona una opción de embarazo."));
                }
                if matches!(*canonico, "programacion" | "momento") && !fecha_hora_valida(valor) {
                    return Err(Error::Campo(
                        "hosp_campos",
                        "Indica una fecha y hora válidas.",
                    ));
                }
                let valor = if matches!(*canonico,"programacion"|"referencia") {
                    valor.to_owned()
                } else {
                    let valor = valor.to_uppercase();
                    if valor.chars().count() > maximo {
                        return Err(Error::Campo("hosp_campos", "El texto en mayúsculas supera la longitud permitida."));
                    }
                    valor
                };
                campos.insert(clave.clone(), json!(valor));
            }
        }
        if registro_enfermeria {
            let categoria = campos.get("categoria").and_then(Value::as_str);
            if !CONTROLES_ENFERMERIA.iter().any(|(clave, _)| Some(*clave) == categoria) {
                return Err(Error::Campo("hosp_campos[categoria]", "Selecciona el tipo de registro de enfermería."));
            }
            if !campos.contains_key("momento") {
                return Err(Error::Campo("hosp_campos[momento]", "Indica la fecha y hora del cuidado."));
            }
            if categoria == Some("ENTREGA DE TURNO") && !campos.contains_key("turno") {
                return Err(Error::Campo("hosp_campos[turno]", "Indica el turno que entrega."));
            }
        }
        if area == "procedimientos" && !matches!(campos.get("cardiologia").and_then(Value::as_str), Some("SÍ" | "NO")) {
            return Err(Error::Campo("hosp_campos[cardiologia]", "Indica si requiere valoración cardiológica."));
        }
        let mut contenido = json!({"titulo":titulo,"detalle":detalle});
        if registro_enfermeria {
            contenido["registro_enfermeria"] = json!(true);
        }
        if let Some(items) = items {
            contenido["items"] = json!(items);
        }
        if let Some(origen) = unidad_receta {
            let clave = if origen == "emergencia" { "prescripcion_emergencia" } else { "prescripcion_hospitalizacion" };
            contenido[clave] = json!(true);
        }
        if unidad_receta == Some("emergencia") && datos["destino_medicamento"] == "paciente" {
            contenido["destino_medicamento"] = json!("paciente");
        }
        let producto = if area == "farmacia" {
            let producto = id_valido(&datos["id_producto"], "id_producto")?
                .ok_or(Error::Campo("id_producto", "Selecciona el medicamento de la prescripción."))?;
            contenido["id_producto"] = json!(producto);
            if receta {
                let mut entrada = datos.clone();
                entrada["amb_medicamento"] = json!(format!("producto:{producto}"));
                let mut pauta = Vec::new();
                super::receta::pauta(&entrada,&mut pauta).map_err(|error| {
                    let (_, campo, mensaje) = error.respuesta();
                    Error::Campo(campo, mensaje)
                })?;
                let pauta = Value::Object(pauta.into_iter().map(|(clave, valor)| (clave.to_owned(), valor)).collect());
                let frecuencia = if pauta["amb_frecuencia_tipo"] == "horas" {
                    format!("CADA {} HORAS",pauta["amb_intervalo_horas"].as_str().unwrap_or_default())
                } else { pauta["amb_frecuencia"].as_str().unwrap_or_default().to_owned() };
                let valor = |clave: &str| pauta[clave].as_str().unwrap_or_default();
                let unidad = valor("amb_unidad_dosis").to_uppercase();
                campos.insert("pauta".into(),json!(format!("{} {unidad} · {} · {frecuencia} · {} DÍAS", valor("amb_dosis"),valor("amb_via"),valor("amb_duracion_dias"))));
                campos.insert("cantidad".into(),json!(format!("{} {unidad}",valor("amb_cantidad"))));
                contenido["posologia"] = pauta;
            }
            Some(producto)
        } else {
            None
        };
        if let Some(seleccion) = &seleccion {
            contenido["seleccion_cirugia"] = seleccion.referencias();
        }
        if !campos.is_empty() {
            contenido["campos"] = Value::Object(campos);
        }
        let actor = sesion.cuenta.usuario.id;
        let empresa = sesion.empresa;
        let id = transaccion_empresa(db, empresa, |db| {
            let (unidad, _) = abierta(db, empresa, estancia)?;
            if unidad_receta.is_some_and(|origen| unidad != origen) || restringido(&area) && unidad != area
                || desde_hospitalizacion && catalogo && unidad != "hospitalizacion" {
                return Err(Error::Campo(
                    "estancia",
                    "Selecciona una estancia de esta unidad.",
                ));
            }
            let previa: Option<(u64, String, String, String)> = db.exec_first(
                "SELECT id,area,prioridad,contenido FROM hosp_solicitudes
                WHERE id_estancia=? AND id_usuario=? AND clave=?",
                (estancia, actor, &clave),
            )?;
            if let Some((id, area_previa, prioridad_previa, anterior)) = previa {
                let mut anterior = cifrado.abrir(&anterior).map_err(|_| Error::Base)?;
                super::hospital::normalizar_campos_guardados(&mut anterior, &["titulo","detalle"]);
                if receta {
                    anterior["titulo"] = json!("");
                }
                if seleccion.is_some()
                    && let Some(anterior) = anterior.as_object_mut()
                    && let Some(previos) = anterior.get_mut("campos").and_then(Value::as_object_mut) {
                    previos.remove("quirofano");
                    previos.remove("equipo");
                    if previos.is_empty() {
                        anterior.remove("campos");
                    }
                }
                if let Some(campos) = anterior.get_mut("campos") {
                    let nombres: Vec<_> = config.campos.iter().map(|(clave,_)|*clave)
                        .filter(|clave|!matches!(*clave,"programacion"|"referencia")).collect();
                    super::hospital::normalizar_campos_guardados(campos,&nombres);
                }
                if area_previa != area
                    || prioridad_previa != prioridad
                    || anterior != contenido
                {
                    return Err(Error::Campo(
                        "clave",
                        "El formulario ya se guardó con otros datos. Vuelve a abrirlo.",
                    ));
                }
                return Ok(id);
            }
            if let Some(producto) = producto {
                let nombre = super::cuenta::nombre_producto(db, empresa, producto, true)?;
                super::cuenta::comprobar_alergia(db,cifrado,empresa,estancia,producto,&nombre)?;
                if receta {
                    contenido["titulo"] = json!(nombre);
                }
            }
            if let Some(seleccion) = &seleccion {
                let mut campos = contenido["campos"].as_object().cloned().unwrap_or_default();
                seleccion.guardar_nombres(db, empresa, &mut campos)?;
                if !campos.is_empty() {
                    contenido["campos"] = Value::Object(campos);
                }
            }
            let texto = cifrado.sellar_valor(&contenido).map_err(|_| Error::Base)?;
            let marca = marca(db);
            let estado = if registro_enfermeria { "completada" } else { "pendiente" };
            let id = insertar_id(
                db,
                &format!(
                    "INSERT INTO hosp_solicitudes
                (id_estancia,id_usuario,clave,area,estado,prioridad,contenido,created_at,updated_at)
                VALUES (?,?,?,?,?,?,?,{marca},{marca})"
                ),
                (estancia, actor, &clave, &area, estado, prioridad, texto),
            )?;
            evento(db, id, actor, estado, None)?;
            Ok(id)
        })?;
        if !sesion.json && registro_enfermeria {
            return Ok(Redirect::to(&format!("/hospital/servicios/enfermeria?estancia={estancia}&panel=cuidados#panel-consulta")).into_response());
        }
        if !sesion.json && let Some(base)=datos["base_estancia"].as_str()
            && destino_estancia(base, estancia) {
            let orden_hospitalaria = catalogo && (desde_hospitalizacion || desde_ficha);
            let paralelo = if receta || orden_hospitalaria { &area } else { seleccion_segura(datos["consulta_estancia"].as_str()).unwrap_or(&area) };
            let vista = VistaEstancia { base: base.into(), trabajo: None, consulta: None, pagina: 1, tipo_resultado: None, filtros: None };
            let url = vista.url(Some(&area), Some(paralelo));
            return Ok(Redirect::to(&format!("{url}#panel-consulta")).into_response());
        }
        Ok(respuesta(&sesion, &area, id))
    })
    .await
}

fn destino_estancia(base: &str, id: u64) -> bool {
    base == format!("/hospital/estancias/{id}") || origen_emergencia(base, id)
        || SERVICIOS.iter().map(|s| s.clave).chain(["ordenes", "resultados"])
            .any(|area| base == format!("{}?estancia={id}", registros(area)))
}

fn origen_emergencia(base: &str, id: u64) -> bool {
    base == format!("/hospital/servicios/emergencia?estancia={id}")
}

pub(super) fn seleccion_segura(seleccion: Option<&str>) -> Option<&str> {
    seleccion.filter(|s| s.len() <= 32 && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'))
}

pub(super) fn fecha_hora_valida(valor: &str) -> bool {
    let Some((fecha, hora)) = valor.split_once('T') else {
        return false;
    };
    let Some((horas, minutos)) = hora.split_once(':') else {
        return false;
    };
    aitrol::fiscal::fecha_iso_valida(fecha)
        && [horas, minutos]
            .iter()
            .all(|v| v.len() == 2 && v.bytes().all(|b| b.is_ascii_digit()))
        && horas.parse::<u8>().is_ok_and(|n| n < 24)
        && minutos.parse::<u8>().is_ok_and(|n| n < 60)
}

pub(super) fn evento(
    db: &mut Conexion,
    id: u64,
    actor: u64,
    estado: &str,
    detalle: Option<&str>,
) -> Result<(), Error> {
    let marca = marca(db);
    db.exec_drop(
        &format!(
            "INSERT INTO hosp_solicitud_eventos
        (id_solicitud,id_usuario,estado,detalle,created_at) VALUES (?,?,?,?,{marca})"
        ),
        (id, actor, estado, detalle),
    )?;
    Ok(())
}

fn transiciones(estado: &str) -> &'static [(&'static str, &'static str)] {
    match estado {
        "pendiente" => &[("en_atencion", "En atención"), ("cancelada", "Cancelada")],
        "en_atencion" => &[("completada", "Completada"), ("cancelada", "Cancelada")],
        _ => &[],
    }
}

async fn avanzar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((area, solicitud)): Path<(String, String)>,
    request: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(request).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,HOSPITAL,true,move |db,sesion| {
        servicio(&area)?;
        exigir(&sesion,&permiso(&area),"leer")?;
        exigir(&sesion,&permiso(&area),"actualizar")?;
        let id=id_ruta(&solicitud)?;
        if area == "cirugia" && let Some(accion) = datos["accion_quirurgica"].as_str() {
            let cifrado = cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
            actualizar_preoperatorio(db, &sesion, id, accion, &datos, cifrado)?;
            return Ok(respuesta(&sesion, &area, id));
        }
        let estado=opcion(&datos,"estado",&TAREAS[1..])?;
        if area == "farmacia" && estado == "completada" {
            return Err(Error::Conflicto("Confirma la entrega desde la bandeja de Farmacia."));
        }
        let critico = administracion::bandera(&datos["informe_critico"]).unwrap_or(false);
        if critico && (estado != "completada" || !super::pendientes::AREAS.contains(&area.as_str())) {
            return Err(Error::Campo("informe_critico","Marca el resultado como crítico al completar un informe de diagnóstico."));
        }
        let detalle=texto_mayusculo(&datos,"hosp_resultado",12000)?;
        let mut campos = Map::new();
        if !datos["hosp_informe"].is_null() {
            let entrada = datos["hosp_informe"].as_object()
                .ok_or(Error::Campo("hosp_informe","Revisa los campos del informe."))?;
            if entrada.keys().any(|clave| !campos_informe(&area).iter().any(|(campo,_)| *campo==clave)) {
                return Err(Error::Campo("hosp_informe","Un campo no pertenece a este servicio."));
            }
            for (clave, _) in campos_informe(&area) {
                let valor=if *clave=="unidad" { texto(&datos["hosp_informe"],clave,2000)?.map(str::to_owned) }
                    else { texto_mayusculo(&datos["hosp_informe"],clave,2000)? };
                if let Some(valor)=valor {
                    campos.insert((*clave).to_owned(),json!(valor));
                }
            }
        }
        if !campos.is_empty() && estado != "completada" {
            return Err(Error::Campo("estado","Selecciona Completada para registrar el informe."));
        }
        if estado!="en_atencion" && detalle.is_none() && campos.is_empty() {return Err(Error::Campo("hosp_resultado","Completa el resultado o el motivo de cancelación."));}
        let plano = if campos.is_empty() { detalle } else {
            Some(format!("{INFORME_ESTRUCTURADO}{}",json!({"nota":detalle,"campos":campos})))
        };
        let detalle=plano.map(|detalle| {
            cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico para registrar resultados."))?
                .cifrar(detalle.into_bytes()).map_err(|_|Error::Base)
        }).transpose()?;
        let empresa=sesion.empresa;
        transaccion_empresa(db,empresa,|db| {
            let (actual, contenido, cerrada, estancia):(String,String,bool,u64)=db.exec_first("SELECT s.estado,s.contenido,e.egreso_at IS NOT NULL,e.id FROM hosp_solicitudes s JOIN hosp_estancias e ON e.id=s.id_estancia
                WHERE e.id_empresa=? AND s.area=? AND s.id=? FOR UPDATE",(empresa,&area,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if !transiciones(&actual).iter().any(|(clave,_)|*clave==estado) {
                return Err(Error::Campo("estado","La solicitud cambió de estado. Revisa su ficha antes de continuar."));
            }
            if area == "cirugia" && estado != "cancelada" {
                if cerrada { return Err(Error::Conflicto("La estancia está cerrada.")); }
                let contenido=leer(cifrado.as_deref(),&contenido);
                if estado=="en_atencion" && !(preparacion_confirmada(&contenido) && contenido["pausa_quirurgica"].is_string()) {
                    return Err(Error::Conflicto("Confirma la preparación y la pausa quirúrgica antes de iniciar."));
                }
                if estado=="completada" && !contenido["cierre_quirofano"].is_string() {
                    return Err(Error::Conflicto("Registra la verificación de salida de quirófano antes de cerrar la intervención."));
                }
                if estado=="en_atencion" {
                    super::hospital::ingresar_quirofano(db,empresa,estancia,sesion.cuenta.usuario.id)?;
                }
            }
            let marca=marca(db);
            db.exec_drop(&format!("UPDATE hosp_solicitudes SET estado=?,updated_at={marca} WHERE id=?"),(estado,id))?;
            evento(db,id,sesion.cuenta.usuario.id,estado,detalle.as_deref())?;
            if critico {
                evento(db,id,sesion.cuenta.usuario.id,super::pendientes::CRITICO,None)?;
            }
            Ok(())
        })?;
        Ok(respuesta(&sesion,&area,id))
    }).await
}

fn programa_completo(contenido: &Value) -> bool {
    let campos = &contenido["campos"];
    campos["programacion"].as_str().is_some_and(fecha_hora_valida)
        && contenido["seleccion_cirugia"]["quirofano"].is_string()
        && contenido["seleccion_cirugia"]["equipo"].as_array().is_some_and(|equipo| !equipo.is_empty())
}

fn preparacion_confirmada(contenido: &Value) -> bool {
    programa_completo(contenido) && contenido["preparacion_preoperatoria"].is_string()
}

fn actualizar_preoperatorio(
    db: &mut Conexion,
    sesion: &Sesion,
    id: u64,
    accion: &str,
    datos: &Value,
    cifrado: &CifradoClinico,
) -> Result<(), Error> {
    let empresa = sesion.empresa;
    transaccion_empresa(db, empresa, |db| {
        let (estado,texto,cerrada,estancia,unidad):(String,String,bool,u64,String)=db.exec_first(
            "SELECT s.estado,s.contenido,e.egreso_at IS NOT NULL,e.id,e.unidad FROM hosp_solicitudes s
             JOIN hosp_estancias e ON e.id=s.id_estancia
             WHERE e.id_empresa=? AND s.area='cirugia' AND s.id=? FOR UPDATE", (empresa,id),
        )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if cerrada {
            return Err(Error::Conflicto("La estancia está cerrada."));
        }
        let etapa_valida=match accion {
            "programar"|"preparar"|"pausa_quirurgica"=>estado=="pendiente",
            "cierre_quirofano"=>estado=="en_atencion",
            "ingreso_recuperacion"|"salida_recuperacion"=>estado=="completada" && unidad=="cirugia",
            _=>return Err(Error::Campo("accion_quirurgica","Selecciona una etapa válida.")),
        };
        if !etapa_valida {
            return Err(Error::Conflicto("La solicitud aún no está en la etapa indicada."));
        }
        let mut contenido: Value = cifrado.abrir(&texto).map_err(|_| Error::Base)?;
        let (evento_clave, nota) = match accion {
            "programar" => {
                let fecha = requerido(datos, "programacion", 16)?;
                if !fecha_hora_valida(fecha) {
                    return Err(Error::Campo("programacion", "Selecciona una fecha y hora válidas."));
                }
                let seleccion = cirugia::Seleccion::leer(datos)?;
                let mut campos = contenido["campos"].as_object().cloned().unwrap_or_default();
                let referencias = seleccion.referencias();
                if programa_completo(&contenido) && contenido["campos"]["programacion"].as_str() == Some(fecha)
                    && contenido["seleccion_cirugia"] == referencias {
                    return Ok(());
                }
                campos.insert("programacion".into(), json!(fecha));
                contenido["seleccion_cirugia"] = referencias;
                seleccion.guardar_nombres(db, empresa, &mut campos)?;
                contenido["campos"] = Value::Object(campos);
                if !programa_completo(&contenido) {
                    return Err(Error::Campo("quirofano_id", "Selecciona el quirófano y al menos un profesional responsable."));
                }
                if let Some(objeto) = contenido.as_object_mut() {
                    objeto.remove("preparacion_preoperatoria");
                    objeto.remove("pausa_quirurgica");
                }
                let campos = &contenido["campos"];
                ("programada", format!("{} · {} · {}", listado::fecha_visible(fecha), campos["quirofano"].as_str().unwrap_or_default(), campos["equipo"].as_str().unwrap_or_default()))
            }
            "preparar" => {
                if !programa_completo(&contenido) {
                    return Err(Error::Conflicto("Asigna fecha, quirófano y equipo antes de confirmar la preparación."));
                }
                let nota = requerido_mayusculo(datos, "preparacion", 6000)?;
                if contenido["preparacion_preoperatoria"].as_str() == Some(&nota) { return Ok(()); }
                contenido["preparacion_preoperatoria"] = json!(nota);
                contenido.as_object_mut().ok_or(Error::Base)?.remove("pausa_quirurgica");
                ("preparada", nota)
            }
            hito => {
                if hito=="pausa_quirurgica" && !preparacion_confirmada(&contenido) {
                    return Err(Error::Conflicto("Confirma primero la preparación preoperatoria."));
                }
                if hito=="ingreso_recuperacion" && super::hospital::entrega_pendiente(db,estancia)?.is_some() {
                    return Err(Error::Conflicto("Confirma primero la recepción clínica en Recuperación."));
                }
                if hito=="salida_recuperacion" && !contenido["ingreso_recuperacion"].is_string() {
                    return Err(Error::Conflicto("Registra primero el ingreso a Recuperación."));
                }
                let nota=requerido_mayusculo(datos,"hito_nota",6000)?;
                if let Some(anterior)=contenido[hito].as_str() {
                    return if anterior==nota { Ok(()) } else { Err(Error::Conflicto("La etapa ya quedó registrada en el historial.")) };
                }
                contenido[hito]=json!(nota);
                let evento=match hito {
                    "ingreso_recuperacion"=>"entra_recupera",
                    "salida_recuperacion"=>"sale_recupera",
                    "pausa_quirurgica"=>"pausa_quirurgica",
                    _=>"cierre_quirofano",
                };
                (evento,nota)
            }
        };
        let texto = cifrado.sellar_valor(&contenido).map_err(|_| Error::Base)?;
        let nota = cifrado.cifrar(nota.into_bytes()).map_err(|_| Error::Base)?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE hosp_solicitudes SET contenido=?,updated_at={marca} WHERE id=?"),(texto,id))?;
        evento(db, id, sesion.cuenta.usuario.id, evento_clave, Some(&nota))
    })
}

pub(super) fn validar_traslado_quirurgico(
    db:&mut Conexion, estancia:u64, solicitud:Option<u64>, origen:&str, destino:&str, cifrado:Option<&CifradoClinico>,
) -> Result<(),Error> {
    if solicitud.is_none() && !matches!(origen,"quirofano"|"cirugia") && destino!="cirugia" { return Ok(()); }
    let caso:Option<(String,String)>=db.exec_first("SELECT estado,contenido FROM hosp_solicitudes
        WHERE id_estancia=? AND area='cirugia' AND estado<>'cancelada' AND id=COALESCE(?,id) ORDER BY id DESC LIMIT 1",
        (estancia,solicitud))?;
    let Some((estado,contenido))=caso else {
        return if solicitud.is_some() { Err(Error::Estado(StatusCode::NOT_FOUND)) } else { Ok(()) };
    };
    if origen==destino && solicitud.is_none() { return Ok(()); }
    if origen=="quirofano" && estado!="completada" {
        return Err(Error::Conflicto("Cierra la intervención antes de registrar el traslado desde Quirófano."));
    }
    if origen=="quirofano" && destino=="hospitalizacion" {
        return Err(Error::Conflicto("Registra el paso por Recuperación antes del traslado a Hospitalización."));
    }
    if destino=="cirugia" && origen!="cirugia" {
        if estado!="completada" {
            return Err(Error::Conflicto("Registra el resultado de la intervención antes de asignar una cama de Recuperación."));
        }
    } else if origen=="cirugia" && destino=="hospitalizacion" {
        if !leer(cifrado,&contenido)["salida_recuperacion"].is_string() {
            return Err(Error::Conflicto("Confirma la salida de Recuperación desde el caso quirúrgico."));
        }
    } else if solicitud.is_some() {
        return Err(Error::Campo("id_cama","El destino no corresponde a esta etapa de Cirugía."));
    }
    Ok(())
}

fn leer(cifrado: Option<&CifradoClinico>, contenido: &str) -> Value {
    cifrado
        .and_then(|c| c.abrir(contenido).ok())
        .unwrap_or_default()
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((area, solicitud)): Path<(String, String)>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,HOSPITAL,false,move |db,sesion| {
        let config=servicio(&area)?;
        exigir(&sesion,&permiso(&area),"leer")?;
        let id=id_ruta(&solicitud)?;
        let (paciente,estado,prioridad,contenido,estancia,activa,unidad):(String,String,String,String,u64,bool,String)=db.exec_first(
            "SELECT TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),s.estado,s.prioridad,s.contenido,e.id,e.egreso_at IS NULL,e.unidad
             FROM hosp_solicitudes s JOIN hosp_estancias e ON e.id=s.id_estancia JOIN personas p ON p.id=e.id_persona
             WHERE e.id_empresa=? AND s.area=? AND s.id=?",(sesion.empresa,&area,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let contenido=leer(cifrado.as_deref(),&contenido);
        let bandeja = format!("{}?estancia={estancia}", registros(&area));
        let mut html=inicio_modulo(&sesion, &area, config.titulo, &bandeja, "Volver a solicitudes");
        let enlaces = enlaces_proceso(&sesion, estancia, &bandeja, "Solicitudes de la estancia");
        let mut enlaces=enlaces;
        super::expediente::enlace_orden(&mut enlaces, &sesion, &area, estancia, id, true);
        if area == "farmacia" {
            write!(enlaces,r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/farmacia/entregas/hospital/{id}">Ver entrega en Farmacia</a>"#).unwrap();
            if activa && contenido["destino_medicamento"] != "paciente" && sesion.cuenta.permiso(&permiso("enfermeria"),"leer")
                && sesion.cuenta.permiso("hospitalizacion.ficha","leer") {
                write!(enlaces,r##"<a class="amb-btn amb-btn-on-blue" href="/hospital/servicios/enfermeria?estancia={estancia}&amp;panel=medicacion#enfermeria-trabajo">Administración en Enfermería</a>"##).unwrap();
            }
        }
        if estado=="completada" && activa && sesion.cuenta.permiso("hospitalizacion.ficha","leer") {
            if area != "farmacia" {
                write!(enlaces,r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{estancia}/consumos?solicitud={id}">Registrar consumo</a>"#).unwrap();
            }
            if area == "cirugia"
                && sesion.cuenta.permiso(super::hospital::RECEPCION,"leer")
                && sesion.cuenta.permiso(super::hospital::RECEPCION,"actualizar") {
                let destino=if matches!(unidad.as_str(),"quirofano"|"emergencia"|"hospitalizacion") && !contenido["ingreso_recuperacion"].is_string() {
                    Some(("cirugia","Trasladar a Recuperación"))
                } else if unidad=="cirugia" && contenido["salida_recuperacion"].is_string() {
                    Some(("hospitalizacion","Trasladar a Hospitalización"))
                } else { None };
                if let Some((destino,etiqueta))=destino {
                    write!(enlaces,r##"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{estancia}?trabajo=traslado&amp;destino={destino}&amp;solicitud_cirugia={id}#panel-clinico">{etiqueta}</a>"##).unwrap();
                }
            }
        }
        if sesion.cuenta.permiso("hospitalizacion.ficha","leer") {
            if area == "cirugia" {
                enlaces.push_str(r##"<a class="amb-btn amb-btn-on-blue" href="#documentos-estancia">Documentos de la estancia</a>"##);
            } else {
                super::expediente::enlaces_servicio(&mut enlaces, estancia, &area);
            }
        }
        html.push_str(&super::vista::encabezado_estancia(&paciente, &[
            ("Unidad", super::hospital::nombre_unidad(&unidad)),
            ("Prioridad", etiqueta(PRIORIDADES, &prioridad)), ("Estado", etiqueta(TAREAS, &estado)),
        ], &enlaces, &super::filiacion::aviso_estancia(db,&sesion,estancia,&unidad,activa)?));
        write!(html,r#"<div class="hosp-module-split"><section class="amb-panel hosp-panel-estancia"><div class="amb-panel-head"><h2>{}</h2></div>
            <div class="hosp-panel-contenido"><article class="amb-record hosp-registro-panel">"#,
            e(contenido["titulo"].as_str().unwrap_or("Solicitud"))).unwrap();
        detalle_solicitud(&mut html, config, &contenido);
        if area == "farmacia" {
            receta_hospitalaria::enlace(&mut html, id, &estado, &contenido);
        }
        html.push_str("</article>");
        if area=="cirugia" && activa && cifrado.is_some() && sesion.cuenta.permiso(&permiso(&area),"actualizar") {
            if estado=="en_atencion" && !contenido["cierre_quirofano"].is_string() {
                etapa_quirurgica_html(&mut html,id,"cierre_quirofano","Verificación de salida de quirófano",
                    "Registra la verificación del equipo y las indicaciones para la recuperación.");
            }
            if estado=="completada" && unidad=="cirugia" {
                if super::hospital::entrega_pendiente(db,estancia)?.is_some() {
                    write!(html,r##"<p><a href="/hospital/estancias/{estancia}?consulta=traslado#panel-consulta">Confirmar recepción clínica en Recuperación</a></p>"##).unwrap();
                } else if !contenido["ingreso_recuperacion"].is_string() {
                    etapa_quirurgica_html(&mut html,id,"ingreso_recuperacion","Registrar ingreso a Recuperación","Registra el estado y las indicaciones recibidas.");
                } else if !contenido["salida_recuperacion"].is_string() {
                    etapa_quirurgica_html(&mut html,id,"salida_recuperacion","Autorizar salida de Recuperación","Registra la evaluación y el plan para el equipo que continúa la atención.");
                }
            }
        }
        let transiciones=transiciones(&estado);
        if !transiciones.is_empty() && cifrado.is_some() && sesion.cuenta.permiso(&permiso(&area),"actualizar") {
            if area == "cirugia" && estado == "pendiente" && activa {
                preoperatorio_html(&mut html, id, &contenido);
            }
            write!(html,r#"<form class="amb-form" action="{}" method="post"><label>Nuevo estado<select name="estado" required>"#,ficha(&area,id)).unwrap();
            if area == "cirugia" && estado == "pendiente" {
                if activa && preparacion_confirmada(&contenido) && contenido["pausa_quirurgica"].is_string() {
                    opciones(&mut html, &[("en_atencion", "Iniciar intervención")]);
                }
                opciones(&mut html, &[("cancelada", "Cancelar solicitud")]);
            } else if area=="cirugia" && estado=="en_atencion" && !contenido["cierre_quirofano"].is_string() {
                opciones(&mut html,&[("cancelada","Cancelar solicitud")]);
            } else if area == "farmacia" && estado == "en_atencion" {
                opciones(&mut html,&[("cancelada","Cancelar prescripción")]);
            } else {
                opciones(&mut html,transiciones);
            }
            let nota = if area == "cirugia" && estado == "pendiente" { "Observaciones de inicio o motivo de cancelación" } else { config.resultado };
            write!(html,r#"</select></label><label>{nota}<textarea name="hosp_resultado" maxlength="12000"></textarea></label>"#).unwrap();
            if estado=="en_atencion" {
                for (clave,etiqueta) in campos_informe(&area) {
                    let conservar = if *clave == "unidad" { " data-hosp-conservar-texto" } else { "" };
                    write!(html,r#"<label>{etiqueta}<textarea name="hosp_informe[{clave}]" maxlength="2000"{conservar}></textarea></label>"#).unwrap();
                }
            }
            if estado == "en_atencion" && super::pendientes::AREAS.contains(&area.as_str()) {
                html.push_str(r#"<label>Prioridad clínica del informe<select name="informe_critico">
                    <option value="0">Sin marca de criticidad</option><option value="1">Resultado crítico</option></select></label>"#);
            }
            let guardar = if area == "cirugia" && estado == "en_atencion" { "Registrar resultado y estado" } else { "Actualizar estado" };
            write!(html,r#"<button class="amb-btn hosp-btn-action" type="submit">{guardar}</button></form>"#).unwrap();
        }
        html.push_str(r#"</div></section><section class="amb-panel hosp-panel-estancia"><div class="amb-panel-head"><h2>Historial</h2></div>
            <div class="hosp-panel-contenido"><ol class="hosp-registros-lista" role="list">"#);
        let eventos:Vec<(u64,String,Option<String>,String,String,u64)>=db.exec("SELECT h.id,h.estado,h.detalle,CONCAT_WS('',h.created_at),u.name,h.id_usuario
            FROM hosp_solicitud_eventos h JOIN users u ON u.id=h.id_usuario WHERE h.id_solicitud=? ORDER BY h.id",(id,))?;
        let informe=eventos.iter().rev().find(|(_,clase,detalle,_,_,_)| clase=="completada" && detalle.is_some())
            .map(|(evento,_,_,_,_,_)|*evento);
        let mut permite_revision = false;
        let mut seguimiento = String::new();
        if let Some(informe)=informe.filter(|_| estado=="completada" && super::pendientes::AREAS.contains(&area.as_str())) {
            use super::pendientes::{CRITICO, REVISADO, comunicacion, seguimiento as asignacion};
            let revision=eventos.iter().rev().find(|(evento,clase,_,_,_,_)|*evento>informe && clase==REVISADO);
            let puede_registrar=cifrado.is_some() && super::pendientes::puede_revisar(&sesion,&area);
            permite_revision = revision.is_none() && puede_registrar;
            let critico=eventos.iter().any(|(evento,clase,_,_,_,_)| *evento>informe && clase==CRITICO);
            if critico {
                if crate::modulos::panel::infraestructura::existe(db,asignacion::TABLA,None)? {
                    permite_revision &= asignacion::panel(&mut seguimiento,db,&sesion,&area,id,informe,permite_revision)?;
                }
                if let Some((revisado,_,_,_,responsable,autor))=revision {
                    let critico_al_revisar = eventos.iter().any(|(evento,clase,_,_,_,_)|
                        *evento>informe && *evento<*revisado && clase==CRITICO);
                    let comunicado = eventos.iter().any(|(evento,clase,_,_,_,_)|
                        *evento>*revisado && clase==comunicacion::COMUNICADO);
                    if critico_al_revisar && !comunicado && sesion.cuenta.permiso("hospitalizacion.ficha","leer") {
                        let plan=comunicacion::plan(db,id,*revisado)?;
                        comunicacion::panel(&mut seguimiento,&ficha(&area,id),informe,responsable,
                            puede_registrar,*autor!=sesion.cuenta.usuario.id,&plan);
                    }
                }
            }
        }
        use super::pendientes::comunicacion;
        for (_,evento,resultado,fecha,actor,_) in eventos {
            if matches!(evento.as_str(),comunicacion::COMUNICADO | comunicacion::ENTREGA | comunicacion::INTENTO)
                && !sesion.cuenta.permiso("hospitalizacion.ficha","leer") {
                continue;
            }
            let nombre = match evento.as_str() {
                super::pendientes::CRITICO => "Resultado marcado como crítico",
                super::pendientes::REVISADO => "Revisión clínica registrada",
                super::pendientes::seguimiento::ASIGNADO => "Seguimiento asignado",
                super::pendientes::seguimiento::RECIBIDO => "Recepción del informe confirmada",
                comunicacion::COMUNICADO => "Comunicación con el paciente o su representante confirmada",
                comunicacion::ENTREGA => "Informe entregado al profesional que continúa la atención",
                comunicacion::INTENTO => "Intento de contacto pendiente de confirmación",
                "programada" => "Programación de quirófano",
                "preparada" => "Preparación preoperatoria confirmada",
                "pausa_quirurgica" => "Pausa quirúrgica registrada",
                "cierre_quirofano" => "Verificación de salida de quirófano",
                "entra_recupera" => "Ingreso a Recuperación",
                "sale_recupera" => "Salida de Recuperación autorizada",
                _ => etiqueta(TAREAS,&evento),
            };
            write!(html,r#"<li class="amb-record hosp-registro-panel"><header class="hosp-registro-head"><strong>{}</strong><small>{} · {}</small></header>"#,
                e(nombre),e(&actor),listado::fecha_visible(&fecha)).unwrap();
            if let Some(resultado)=resultado {
                let resultado=cifrado.as_deref().and_then(|c| if evento==super::pendientes::REVISADO {
                    c.abrir(&resultado).ok()?["seguimiento"].as_str().map(str::to_owned)
                } else if evento==super::pendientes::seguimiento::ASIGNADO {
                    c.abrir(&resultado).ok()?["resumen"].as_str().map(str::to_owned)
                } else if matches!(evento.as_str(),comunicacion::COMUNICADO | comunicacion::ENTREGA | comunicacion::INTENTO) {
                    comunicacion::resumen(&c.abrir(&resultado).ok()?)
                } else { resumen_informe(c,&resultado,&area) });
                write!(html,r#"<p class="hosp-registro-nota">{}</p>"#,e(resultado.as_deref().unwrap_or("Contenido cifrado no disponible."))).unwrap();
            }
            html.push_str("</li>");
        }
        html.push_str("</ol>");
        html.push_str(&seguimiento);
        if permite_revision {
            write!(html,r#"<form class="amb-form" action="{}/revision" method="post">
                <label>Conducta o seguimiento acordado tras revisar el informe<textarea name="seguimiento" maxlength="2000" required></textarea></label>
                <button type="submit" class="amb-btn hosp-btn-action">Registrar revisión clínica</button></form>"#,ficha(&area,id)).unwrap();
        }
        html.push_str("</div></section></div>");
        if area == "cirugia" && sesion.cuenta.permiso("hospitalizacion.ficha","leer") {
            html.push_str(&super::expediente::visor_documentos(&sesion, estancia, true, ""));
        }
        Ok(cerrar(config.titulo,html))
    }).await
}

fn preoperatorio_html(html: &mut String, id: u64, contenido: &Value) {
    let destino = ficha("cirugia", id);
    let fecha = contenido["campos"]["programacion"].as_str().unwrap_or_default();
    let programada = programa_completo(contenido);
    write!(html, r#"<details class="amb-record hosp-registro-panel"{}><summary><strong>{}</strong></summary>
        <form class="amb-form" action="{destino}" method="post">
        <input type="hidden" name="accion_quirurgica" value="programar">
        <label>Fecha y hora de la intervención<input type="datetime-local" name="programacion" value="{}" required></label>"#,
        if programada { "" } else { " open" }, if programada { "Reprogramar intervención" } else { "Programar intervención" }, e(fecha)).unwrap();
    cirugia::selector_recurso(html, "quirofano", "Quirófano");
    cirugia::selector_recurso(html, "equipo", "Equipo responsable");
    html.push_str(r#"<button class="amb-btn hosp-btn-action" type="submit">Guardar programación</button></form></details>"#);
    if programada {
        let preparada = preparacion_confirmada(contenido);
        write!(html, r#"<details class="amb-record hosp-registro-panel"{}><summary><strong>{}</strong></summary>
            <form class="amb-form" action="{destino}" method="post">
            <input type="hidden" name="accion_quirurgica" value="preparar">
            <p>Consulta la valoración preanestésica, el consentimiento y la lista de cirugía segura en Documentos de la estancia.</p>
            <label>Preparación verificada por el equipo y observaciones<textarea name="preparacion" maxlength="6000" required>{}</textarea></label>
            <button class="amb-btn hosp-btn-action" type="submit">Confirmar preparación</button></form></details>"#,
            if preparada { "" } else { " open" }, if preparada { "Preparación confirmada" } else { "Preparar al paciente" },
            e(contenido["preparacion_preoperatoria"].as_str().unwrap_or_default())).unwrap();
        if preparada && !contenido["pausa_quirurgica"].is_string() {
            etapa_quirurgica_html(html,id,"pausa_quirurgica","Registrar pausa antes de la incisión",
                "Documenta la verificación del equipo según el protocolo institucional.");
        }
    }
}

fn etapa_quirurgica_html(html:&mut String,id:u64,accion:&str,titulo:&str,indicacion:&str) {
    let ruta=ficha("cirugia",id);
    write!(html,r#"<details class="amb-record hosp-registro-panel" open><summary><strong>{titulo}</strong></summary>
        <form class="amb-form" action="{ruta}" method="post">
            <input type="hidden" name="accion_quirurgica" value="{accion}">
            <label>{indicacion}<textarea name="hito_nota" maxlength="6000" required></textarea></label>
            <button class="amb-btn hosp-btn-action" type="submit">{titulo}</button>
        </form></details>"#).unwrap();
}

fn respuesta(sesion: &Sesion, area: &str, id: u64) -> Response {
    if sesion.json {
        Json(json!({"data":{"id":id}})).into_response()
    } else {
        Redirect::to(&ficha(area, id)).into_response()
    }
}

#[cfg(test)]
mod pruebas_preoperatorio {
    use super::*;

    #[test]
    fn la_preparacion_exige_programacion_y_recursos_de_catalogo() {
        let mut contenido = json!({"campos":{"programacion":"2026-12-14T10:30","quirofano":"Q1","equipo":"EQUIPO"}});
        let mut html = String::new();
        preoperatorio_html(&mut html, 3, &contenido);
        assert!(html.contains("Guardar programación"));
        assert!(!html.contains("Confirmar preparación"));
        assert!(!programa_completo(&contenido));

        contenido["seleccion_cirugia"] = json!({"quirofano":"hospital:1","equipo":[5]});
        assert!(programa_completo(&contenido));
        assert!(!preparacion_confirmada(&contenido));
        html.clear();
        preoperatorio_html(&mut html, 3, &contenido);
        assert!(html.contains("Confirmar preparación"));

        contenido["preparacion_preoperatoria"] = json!("REGISTRO DEL EQUIPO");
        assert!(preparacion_confirmada(&contenido));
        contenido["campos"]["programacion"] = json!("2026-12-14T25:30");
        assert!(!preparacion_confirmada(&contenido));
    }
}
