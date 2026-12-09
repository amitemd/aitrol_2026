use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Map, Value, json};

use super::{
    cifrado::CifradoClinico,
    listado,
    hospital::{
        abierta, cerrar, etiqueta, exigir, id_ruta, id_valido, inicio_modulo, opcion, opciones, requerido,
        texto,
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
            ("pauta", "Dosis, vía y frecuencia indicadas"),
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
    let servicio = if area == "resultados" { "ordenes" } else { area };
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
fn ficha(area: &str, id: u64) -> String {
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

pub(super) fn enlaces_estancia(db: &mut Conexion, sesion: &Sesion, id: u64, unidad: &str, activa: bool, html: &mut String) -> Result<(), Error> {
    let visibles = SERVICIOS
        .iter()
        .filter(|servicio| {
            (!restringido(servicio.clave) || servicio.clave == unidad)
                && sesion.cuenta.permiso(&permiso(servicio.clave), "leer")
        })
        .collect::<Vec<_>>();
    if visibles.is_empty() {
        return Ok(());
    }
    let estados: Vec<(String, String, u64)> = db.exec(
        "SELECT s.area,s.estado,COUNT(*) FROM hosp_solicitudes s JOIN hosp_estancias e ON e.id=s.id_estancia
         WHERE e.id_empresa=? AND e.id=? GROUP BY s.area,s.estado", (sesion.empresa, id),
    )?;
    html.push_str(r#"<section class="hosp-module-card hosp-linked"><h2>Servicios de la estancia</h2><ul class="hosp-linked-grid">"#);
    for servicio in visibles {
        let n = |estado: &str| estados.iter().find(|(area, clave, _)| area == servicio.clave && clave == estado)
            .map_or(0, |(_, _, total)| *total);
        let pendientes = n("pendiente") + n("en_atencion");
        let completadas = n("completada");
        let url = format!("{}?estancia={id}", registros(servicio.clave));
        write!(html, r#"<li><div class="hosp-linked-title"><strong>{}</strong><div class="hosp-linked-actions">"#,
            servicio.titulo).unwrap();
        if activa && sesion.cuenta.permiso(&permiso(servicio.clave), "escribir") {
            write!(html, r#"<a class="amb-btn amb-small" href="{url}#nueva-solicitud" aria-label="Nueva solicitud de {}">+</a>"#, servicio.titulo).unwrap();
        }
        write!(html, r#"<a class="amb-btn amb-small" href="{url}" aria-label="Ver {}">{}</a>
            </div></div><small>{pendientes} abiertas · {completadas} completadas</small></li>"#,
            servicio.titulo, super::vista::icono("eye")).unwrap();
    }
    html.push_str("</ul></section>");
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
            inicio_modulo(&sesion, &area, titulo, "/hospital", "Volver a Hospitalización")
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
        let mut con_editor = false;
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
            let enlaces = enlaces_proceso(&sesion, estancia, &base, "Ver toda la bandeja");
            html.push_str(&super::vista::encabezado_estancia(&paciente, &[
                ("Unidad", unidad_visible(&ubicacion)),
                ("Estado", if cerrada { "Egresada" } else { "Activa" }),
            ], &enlaces));
            if let Some(servicio) = individual && puede_solicitar && !cerrada && unidad.is_none_or(|u|u == ubicacion) {
                con_editor = true;
                html.push_str(r#"<div class="hosp-module-split"><section class="hosp-module-card">"#);
                formulario(&mut html,servicio,estancia)?;
                html.push_str(r#"</section><section class="hosp-module-card" aria-label="Solicitudes registradas">"#);
            }
        } else if !resultados && (se_puede_elegir || unidad.is_some()) {
            let mut sql = String::from("SELECT e.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),e.unidad
                FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona WHERE e.id_empresa=? AND (e.egreso_at IS NOT NULL)=?
                AND (COALESCE(?, '')='' OR e.unidad=?)");
            let mut parametros = vec![sesion.empresa.into(), egresados.into(), unidad.into(), unidad.into()];
            filtro.aplicar(&mut sql, &mut parametros, listado::PACIENTE, None);
            sql.push_str(" ORDER BY e.id DESC LIMIT 26 OFFSET ?");
            parametros.push((25 * (pagina - 1)).into());
            let filas: Vec<(u64,String,String)> = db.exec(sql,mysql::Params::Positional(parametros))?;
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
            for (id,paciente,ubicacion) in filas.iter().take(25) {
                let accion = if se_puede_elegir || sesion.cuenta.permiso(&permiso(&area),"escribir") {
                    format!(r#"<a class="amb-btn amb-small" href="{base}?estancia={id}">Abrir estancia</a>"#)
                } else {
                    "—".into()
                };
                write!(selector_estancia,"<tr><td>{}</td><td>{}</td><td>{accion}</td></tr>",e(paciente),e(unidad_visible(ubicacion))).unwrap();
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
            let mut sql=format!("SELECT s.id,s.area,s.estado,s.prioridad,s.contenido,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),{fecha}
                FROM hosp_solicitudes s JOIN hosp_estancias e ON e.id=s.id_estancia JOIN personas p ON p.id=e.id_persona
                WHERE e.id_empresa=? AND s.area IN ({marcas}) AND (COALESCE(?,0)=0 OR e.id=?)
                AND (?='' OR s.estado=?) AND (?='' OR s.prioridad=?)");
            let mut params = vec![mysql::Value::from(sesion.empresa)];
            params.extend(visibles.into_iter().map(mysql::Value::from));
            params.extend([estancia.into(),estancia.into(),estado_filtro.into(),estado_filtro.into(),prioridad_filtro.into(),prioridad_filtro.into()]);
            filtro.aplicar(&mut sql, &mut params, listado::PACIENTE, Some(fecha));
            write!(sql," ORDER BY {orden} LIMIT 26 OFFSET ?").unwrap();
            params.push((25*(pag_solicitudes-1)).into());
            let filas: Vec<(u64,String,String,String,String,String,Option<String>)> = db.exec(sql,mysql::Params::Positional(params))?;
            let (vacio, accion) = if resultados { ("Sin resultados para esta selección.", "Ver resultado") }
                else { ("Sin solicitudes para esta selección.", "Ver solicitud") };
            if filas.is_empty() {
                listado::vacio(&mut html, vacio, simbolo);
            } else {
                let asunto = individual.map_or("Solicitud de origen", |servicio| servicio.asunto);
                let fecha = if resultados { "Fecha del resultado" } else { "Fecha de solicitud" };
                write!(html,r#"<div class="amb-table-wrap"><table class="amb-table"><thead><tr><th>{fecha}</th><th>Paciente</th><th>{asunto}</th><th>Prioridad</th><th>Estado</th><th>Acción</th></tr></thead><tbody>"#).unwrap();
            }
            for (id,area,estado,prioridad,cifrado_fila,paciente,fecha) in filas.iter().take(25) {
                let contenido=leer(cifrado.as_deref(),cifrado_fila);
                let asunto=contenido["titulo"].as_str().unwrap_or("Contenido cifrado");
                let origen = if individual.is_none() {
                    format!(r#"<small class="hosp-result-source">{}</small>"#, e(servicio(area)?.titulo))
                } else { String::new() };
                write!(html,r#"<tr><td>{}</td><td><strong>{}</strong></td><td>{}{origen}</td><td>{}</td><td><span class="amb-badge">{}</span></td><td><a class="amb-btn amb-small" href="{}">{accion}</a></td></tr>"#,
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
        if con_editor { html.push_str("</section></div>"); }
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

fn formulario(html: &mut String, servicio: &Servicio, estancia: u64) -> Result<(), Error> {
    let clave = identificador().ok_or(Error::Base)?;
    write!(html,r#"<form id="nueva-solicitud" class="amb-form" action="{}/solicitudes" method="post">
        <h2>Nueva solicitud</h2><input type="hidden" name="estancia" value="{estancia}"><input type="hidden" name="clave" value="{clave}">
        <label>Prioridad<select name="prioridad" required>"#,ruta(servicio.clave)).unwrap();
    opciones(html, PRIORIDADES);
    write!(html,r#"</select></label><label>{}<input name="hosp_titulo" maxlength="180" required></label>
        <label>Detalle<textarea name="hosp_detalle" maxlength="6000" required></textarea></label><div class="hosp-form-grid">"#,servicio.asunto).unwrap();
    for (clave, titulo) in servicio.campos {
        let tipo = if *clave == "programacion" {
            "datetime-local"
        } else {
            "text"
        };
        write!(html,r#"<label>{titulo}<input type="{tipo}" name="hosp_campos[{clave}]" maxlength="240"></label>"#).unwrap();
    }
    html.push_str(r#"</div><button class="amb-btn hosp-btn-action" type="submit">Registrar solicitud</button></form>"#);
    Ok(())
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
        let titulo = requerido(&datos, "hosp_titulo", 180)?;
        let detalle = requerido(&datos, "hosp_detalle", 6000)?;
        let mut campos = Map::new();
        if !datos["hosp_campos"].is_null() {
            let entrada = datos["hosp_campos"].as_object().ok_or(Error::Campo(
                "hosp_campos",
                "Revisa los datos del servicio.",
            ))?;
            for (clave, valor) in entrada {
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
                let valor = valor
                    .as_str()
                    .map(str::trim)
                    .filter(|texto| texto.chars().count() <= 240 && !texto.contains('\0'))
                    .ok_or(Error::Campo(
                        "hosp_campos",
                        "Revisa los datos del servicio.",
                    ))?;
                if valor.is_empty() {
                    continue;
                }
                if *canonico == "programacion" && !fecha_hora_valida(valor) {
                    return Err(Error::Campo(
                        "hosp_campos",
                        "Indica una fecha y hora válidas.",
                    ));
                }
                campos.insert(clave.clone(), json!(valor));
            }
        }
        let mut contenido = json!({"titulo":titulo,"detalle":detalle});
        if !campos.is_empty() {
            contenido["campos"] = Value::Object(campos);
        }
        let actor = sesion.cuenta.usuario.id;
        let empresa = sesion.empresa;
        let id = transaccion_empresa(db, empresa, |db| {
            let (unidad, _) = abierta(db, empresa, estancia)?;
            if restringido(&area) && unidad != area {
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
                if area_previa != area
                    || prioridad_previa != prioridad
                    || cifrado.abrir(&anterior).map_err(|_| Error::Base)? != contenido
                {
                    return Err(Error::Campo(
                        "clave",
                        "El formulario ya se guardó con otros datos. Vuelve a abrirlo.",
                    ));
                }
                return Ok(id);
            }
            let texto = cifrado.sellar_valor(&contenido).map_err(|_| Error::Base)?;
            let marca = marca(db);
            let id = insertar_id(
                db,
                &format!(
                    "INSERT INTO hosp_solicitudes
                (id_estancia,id_usuario,clave,area,estado,prioridad,contenido,created_at,updated_at)
                VALUES (?,?,?,?,'pendiente',?,?,{marca},{marca})"
                ),
                (estancia, actor, &clave, &area, prioridad, texto),
            )?;
            evento(db, id, actor, "pendiente", None)?;
            Ok(id)
        })?;
        Ok(respuesta(&sesion, &area, id))
    })
    .await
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

fn evento(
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
        let estado=opcion(&datos,"estado",&TAREAS[1..])?;
        let detalle=texto(&datos,"hosp_resultado",12000)?;
        if estado!="en_atencion" && detalle.is_none() {return Err(Error::Campo("hosp_resultado","Completa el resultado o el motivo de cancelación."));}
        let detalle=detalle.map(|detalle| {
            cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico para registrar resultados."))?
                .cifrar(detalle.as_bytes().to_vec()).map_err(|_|Error::Base)
        }).transpose()?;
        let empresa=sesion.empresa;
        transaccion_empresa(db,empresa,|db| {
            let actual:String=db.exec_first("SELECT s.estado FROM hosp_solicitudes s JOIN hosp_estancias e ON e.id=s.id_estancia
                WHERE e.id_empresa=? AND s.area=? AND s.id=? FOR UPDATE",(empresa,&area,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if !transiciones(&actual).iter().any(|(clave,_)|*clave==estado) {
                return Err(Error::Campo("estado","La solicitud cambió de estado. Revisa su ficha antes de continuar."));
            }
            let marca=marca(db);
            db.exec_drop(&format!("UPDATE hosp_solicitudes SET estado=?,updated_at={marca} WHERE id=?"),(estado,id))?;
            evento(db,id,sesion.cuenta.usuario.id,estado,detalle.as_deref())
        })?;
        Ok(respuesta(&sesion,&area,id))
    }).await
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
        let (paciente,estado,prioridad,contenido,estancia):(String,String,String,String,u64)=db.exec_first(
            "SELECT TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),s.estado,s.prioridad,s.contenido,e.id
             FROM hosp_solicitudes s JOIN hosp_estancias e ON e.id=s.id_estancia JOIN personas p ON p.id=e.id_persona
             WHERE e.id_empresa=? AND s.area=? AND s.id=?",(sesion.empresa,&area,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let contenido=leer(cifrado.as_deref(),&contenido);
        let bandeja = format!("{}?estancia={estancia}", registros(&area));
        let mut html=inicio_modulo(&sesion, &area, config.titulo, &bandeja, "Volver a solicitudes");
        let enlaces = enlaces_proceso(&sesion, estancia, &bandeja, "Solicitudes de la estancia");
        html.push_str(&super::vista::encabezado_estancia(&paciente, &[
            ("Prioridad", etiqueta(PRIORIDADES, &prioridad)), ("Estado", etiqueta(TAREAS, &estado)),
        ], &enlaces));
        write!(html,r#"<div class="hosp-module-split"><div class="hosp-ficha-estancia hosp-module-card"><h2>{}</h2><dl><dt>Detalle</dt><dd>{}</dd>"#,
            e(contenido["titulo"].as_str().unwrap_or("Solicitud")),e(contenido["detalle"].as_str().unwrap_or("Contenido cifrado no disponible."))).unwrap();
        for (clave,etiqueta) in config.campos {
            if let Some(valor)=contenido["campos"][clave].as_str() { write!(html,"<dt>{etiqueta}</dt><dd>{}</dd>",e(valor)).unwrap(); }
        }
        html.push_str("</dl>");
        let transiciones=transiciones(&estado);
        if !transiciones.is_empty() && cifrado.is_some() && sesion.cuenta.permiso(&permiso(&area),"actualizar") {
            write!(html,r#"<form class="amb-form" action="{}" method="post"><label>Nuevo estado<select name="estado" required>"#,ficha(&area,id)).unwrap();
            opciones(&mut html,transiciones);
            write!(html,r#"</select></label><label>{} o motivo de cancelación<textarea name="hosp_resultado" maxlength="12000"></textarea></label>
                <button class="amb-btn hosp-btn-action" type="submit">Actualizar estado</button></form>"#,config.resultado).unwrap();
        }
        html.push_str(r#"</div><section class="hosp-ficha-estancia hosp-module-card"><h2>Historial</h2><ol class="hosp-timeline">"#);
        let eventos:Vec<(String,Option<String>,String,String)>=db.exec("SELECT h.estado,h.detalle,h.created_at,u.name
            FROM hosp_solicitud_eventos h JOIN users u ON u.id=h.id_usuario WHERE h.id_solicitud=? ORDER BY h.id",(id,))?;
        for (evento,resultado,fecha,actor) in eventos {
            write!(html,"<li><strong>{}</strong> · {} · {}",e(etiqueta(TAREAS,&evento)),e(&fecha),e(&actor)).unwrap();
            if let Some(resultado)=resultado {
                let resultado=cifrado.as_deref().and_then(|c|c.descifrar(&resultado,100_000).ok())
                    .and_then(|bytes|String::from_utf8(bytes).ok());
                write!(html,r#"<p style="white-space:pre-wrap">{}</p>"#,e(resultado.as_deref().unwrap_or("Contenido cifrado no disponible."))).unwrap();
            }
            html.push_str("</li>");
        }
        html.push_str("</ol></section></div>");
        Ok(cerrar(config.titulo,html))
    }).await
}

fn respuesta(sesion: &Sesion, area: &str, id: u64) -> Response {
    if sesion.json {
        Json(json!({"data":{"id":id}})).into_response()
    } else {
        Redirect::to(&ficha(area, id)).into_response()
    }
}
