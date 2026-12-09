use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Map, Value, json};

use super::hospital::{
    cerrar, etiqueta, exigir, id_ruta, id_valido, opcion, opciones, requerido, texto,
};
use super::servicios::{SeccionEstancia, VistaEstancia};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, entero},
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

const RUTA_EMERGENCIA: &str = "/hospital/servicios/emergencia";
const PERMISO: &str = "hospitalizacion.servicios.emergencia";
const FASES: &[(&str, &str)] = &[
    ("sin_triaje", "Sin triaje"),
    ("espera", "En espera"),
    ("atencion", "En atención"),
    ("observacion", "En observación"),
];
const EVENTOS: &[(&str, &str)] = &[
    ("triaje", "Triaje"),
    ("iniciar", "Inicio de atención"),
    ("valoracion", "Valoración médica"),
    ("evolucion", "Evolución o reevaluación"),
    ("observacion", "Pase a observación"),
];
const SECCIONES: &[(&str, &str, &str)] = &[
    ("ed-triaje", "triaje", "activity"),
    ("ed-iniciar", "iniciar", "clock"),
    ("ed-valoracion", "valoracion", "clipboard2-plus"),
    ("ed-evolucion", "evolucion", "file-earmark-text"),
    ("ed-observacion", "observacion", "bed"),
];
const NIVELES: &[(&str, &str)] = &[
    ("1", "Rojo"),
    ("2", "Naranja"),
    ("3", "Amarillo"),
    ("4", "Verde"),
    ("5", "Azul"),
];
const RANGOS_GLASGOW: &[(u64, u64, u8)] = &[(3, 8, 1), (9, 12, 2), (13, 14, 3), (15, 15, 4)];
const MOTIVOS: &[(&str, &str)] = &[
    ("respiratorio", "Dificultad respiratoria"),
    ("toracico", "Dolor torácico"),
    ("neurologico", "Síntomas neurológicos"),
    ("trauma", "Trauma o lesión"),
    ("sangrado", "Sangrado"),
    ("abdominal", "Dolor abdominal o síntomas digestivos"),
    ("fiebre", "Fiebre o sospecha de infección"),
    ("otro", "Otro motivo"),
];
const HALLAZGOS: &[(&str, &str)] = &[
    ("1", "Riesgo vital o intervención inmediata"),
    ("2", "Alto riesgo, atención muy urgente"),
    ("3", "Atención urgente sin riesgo vital inmediato"),
    (
        "0",
        "Evaluado, sin criterios de urgencia ni signos de alarma",
    ),
];
const RECURSOS: &[(&str, &str)] = &[
    ("4", "Un recurso, cuadro estable"),
    ("5", "Ningún recurso, puede esperar consulta externa"),
];
const TRIAGE: &[(&str, &str)] = &[
    ("pa", "Presión arterial (mmHg)"),
    ("fc", "Frecuencia cardíaca (lpm)"),
    ("fr", "Frecuencia respiratoria (rpm)"),
    ("temp", "Temperatura (°C)"),
    ("spo2", "Saturación de oxígeno (%)"),
    ("toma", "Hora de toma"),
];
const GLASGOW: &[(&str, &str, &[(&str, &str)])] = &[
    (
        "ocular",
        "Apertura ocular",
        &[
            ("4", "Espontánea"),
            ("3", "Al sonido"),
            ("2", "A la presión"),
            ("1", "Ninguna"),
            ("NV", "No valorable"),
        ],
    ),
    (
        "verbal",
        "Respuesta verbal",
        &[
            ("5", "Orientada"),
            ("4", "Confusa"),
            ("3", "Palabras"),
            ("2", "Sonidos"),
            ("1", "Ninguna"),
            ("NV", "No valorable"),
        ],
    ),
    (
        "motora",
        "Respuesta motora",
        &[
            ("6", "Obedece órdenes"),
            ("5", "Localiza"),
            ("4", "Flexión normal"),
            ("3", "Flexión anormal"),
            ("2", "Extensión"),
            ("1", "Ninguna"),
            ("NV", "No valorable"),
        ],
    ),
];

const MOVIMIENTO: &str =
    "SELECT m.id FROM hosp_movimientos m WHERE m.id_estancia=e.id AND m.unidad='emergencia'
    AND (m.tipo='ingreso' OR (m.tipo='traslado' AND (SELECT a.unidad FROM hosp_movimientos a
        WHERE a.id_estancia=m.id_estancia AND a.id<m.id ORDER BY a.id DESC LIMIT 1)<>'emergencia'))
    ORDER BY m.id DESC LIMIT 1";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/hospital/servicios/emergencia", get(pantalla))
        .route(
            "/hospital/servicios/emergencia/{estancia}/eventos",
            post(guardar),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
}

fn campos(accion: &str) -> &'static [(&'static str, &'static str)] {
    match accion {
        "triaje" => TRIAGE,
        "valoracion" => &[
            ("antecedentes", "Antecedentes y alergias relevantes"),
            ("diagnostico", "Impresión diagnóstica / CIE-10"),
            ("plan", "Plan e indicaciones"),
        ],
        "observacion" => &[("plan", "Plan de observación y reevaluación")],
        _ => &[],
    }
}
fn acciones(fase: &str) -> &'static [&'static str] {
    match fase {
        "sin_triaje" | "espera" => &["triaje", "iniciar", "valoracion"],
        "atencion" => &["triaje", "valoracion", "evolucion", "observacion"],
        "observacion" => &["triaje", "valoracion", "evolucion"],
        _ => &[],
    }
}
fn siguiente<'a>(fase: &'a str, accion: &str) -> &'a str {
    match accion {
        "triaje" if fase == "sin_triaje" => "espera",
        "iniciar" | "valoracion" if fase != "observacion" => "atencion",
        "observacion" => "observacion",
        _ => fase,
    }
}

struct Ingreso {
    movimiento: u64,
    paciente: String,
    activo: bool,
}
fn ingreso(db: &mut Conexion, empresa: u64, id: u64, bloquear: bool) -> Result<Ingreso, Error> {
    let bloqueo = if bloquear { " FOR UPDATE" } else { "" };
    let (movimiento,paciente,activo):(u64,String,bool)=db.exec_first(format!(
        "SELECT m.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),e.unidad='emergencia' AND e.egreso_at IS NULL
        FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona JOIN hosp_movimientos m ON m.id=({MOVIMIENTO})
        WHERE e.id_empresa=? AND e.id=?{bloqueo}"),(empresa,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    Ok(Ingreso {
        movimiento,
        paciente,
        activo,
    })
}
fn ultimo(db: &mut Conexion, movimiento: u64) -> Result<(u64, String, Option<u8>), Error> {
    Ok(db.exec_first("SELECT id,fase,nivel FROM hosp_emergencia_eventos WHERE id_movimiento=? ORDER BY id DESC LIMIT 1",(movimiento,))?
        .unwrap_or((0,"sin_triaje".into(),None)))
}

async fn pantalla(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),false,move |db,sesion|{
        exigir(&sesion,PERMISO,"leer")?;
        let id=id_valido(&json!(q.get("estancia")),"estancia")?;
        let mut html = if id.is_some() {
            super::hospital::inicio_ficha(&sesion, "emergencia", "Emergencia")
        } else {
            super::vista::entrada_listado(&sesion.cuenta.nombre, sesion.cuenta.permiso("ambulatorio.index", "leer"), "emergencia", "Emergencia")
        };
        let pagina=q.get("pagina").and_then(|p|p.parse::<u64>().ok()).unwrap_or(1).clamp(1,10000);
        if let Some(id)=id {
            let ingreso=ingreso(db,sesion.empresa,id,false)?;
            let (anterior,fase,nivel)=ultimo(db,ingreso.movimiento)?;
            let autorizado=sesion.cuenta.permiso(PERMISO,"escribir");
            let puede_registrar=ingreso.activo && cifrado.is_some() && autorizado;
            let puede_ver_ficha = sesion.cuenta.permiso("hospitalizacion.ficha", "leer");
            let mut enlaces = format!(r#"<a class="amb-btn amb-btn-on-blue" href="{RUTA_EMERGENCIA}">Volver a la cola</a>"#);
            if puede_ver_ficha {
                write!(enlaces, r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{id}">Ficha, traslado y egreso</a>"#).unwrap();
            }
            html.push_str(&super::vista::encabezado_estancia(&ingreso.paciente, &[
                ("Fase", etiqueta(FASES, &fase)), ("Prioridad", prioridad(nivel).unwrap_or("Sin nivel")),
            ], &enlaces));
            let base = format!("{RUTA_EMERGENCIA}?estancia={id}");
            let mut vista = VistaEstancia::nueva(base, &q);
            if !q.contains_key("trabajo") && !q.contains_key("consulta") {
                let panel = q.get("panel").map(String::as_str);
                vista.trabajo = SECCIONES.iter().find_map(|(clave, accion, _)| (Some(*accion) == panel).then_some(*clave));
                if panel == Some("historial") || pagina > 1 { vista.consulta = Some("ed-historial"); }
                vista.pagina = vista.pagina.max(pagina as u32);
            }
            let conteos: Vec<(String,u64)> = db.exec("SELECT tipo,COUNT(*) FROM hosp_emergencia_eventos
                WHERE id_movimiento=? GROUP BY tipo",(ingreso.movimiento,))?;
            let propias = SECCIONES.iter().map(|&(clave, accion, icono)| {
                let cantidad = conteos.iter().find(|(tipo,_)| tipo == accion).map_or(0, |(_, n)| *n);
                SeccionEstancia { clave, titulo: etiqueta(EVENTOS,accion), icono,
                    resumen: if cantidad == 0 { "Sin registros".into() } else { format!("{cantidad} registros") },
                    escritura: puede_registrar && acciones(&fase).contains(&accion) }
            }).chain([SeccionEstancia { clave: "ed-historial", titulo: "Cronología clínica", icono: "clock",
                resumen: format!("{} registros",conteos.iter().map(|(_, total)| *total).sum::<u64>()), escritura: false }]).collect::<Vec<_>>();
            let mut editor = String::new();
            if let Some((_, accion, _)) = SECCIONES.iter().find(|(clave, accion, _)|
                Some(*clave) == vista.trabajo && puede_registrar && acciones(&fase).contains(accion)) {
                formulario(&mut editor,id,ingreso.movimiento,anterior,accion,vista.consulta)?;
            }
            let mut lectura = String::new();
            if let Some(tipo) = vista.consulta.filter(|clave| *clave == "ed-historial" || SECCIONES.iter().any(|(panel, _, _)| panel == clave)) {
                let filtro = SECCIONES.iter().find_map(|(clave, accion, _)| (*clave == tipo).then_some(*accion)).unwrap_or_default();
                lectura.push_str(r#"<ol class="hosp-timeline">"#);
            let eventos:Vec<(String,String,Option<u8>,String,String)>=db.exec("SELECT h.tipo,h.contenido,h.nivel,u.name,CONCAT_WS('',h.created_at)
                FROM hosp_emergencia_eventos h JOIN users u ON u.id=h.id_usuario WHERE h.id_movimiento=? AND (?='' OR h.tipo=?)
                ORDER BY h.id DESC LIMIT 16 OFFSET ?",
                (ingreso.movimiento,filtro,filtro,(vista.pagina-1)*15))?;
            for (tipo,contenido,nivel,autor,fecha) in eventos.iter().take(15) {
                let datos=cifrado.as_deref().and_then(|c|c.abrir(contenido).ok()).unwrap_or_default();
                write!(lectura,r#"<li class="hosp-registro-panel"><strong>{}</strong><small>{} · {}</small>"#,etiqueta(EVENTOS,tipo),e(autor),super::listado::fecha_visible(fecha)).unwrap();
                if let Some(nivel)=nivel { prioridad_badge(&mut lectura,*nivel); }
                if let Some(nota)=datos["nota"].as_str(){write!(lectura,"<p>{}</p>",e(nota)).unwrap();}
                lectura.push_str("<dl>");
                for (campo,etiqueta) in campos(tipo) {
                    if let Some(valor)=datos["campos"][campo].as_str(){write!(lectura,"<dt>{etiqueta}</dt><dd>{}</dd>",e(valor)).unwrap();}
                }
                glasgow_registrado(&mut lectura,&datos["glasgow"]);
                if let Some(justificacion)=datos["clasificacion"]["justificacion"].as_str(){write!(lectura,"<dt>Justificación de prioridad</dt><dd>{}</dd>",e(justificacion)).unwrap();}
                lectura.push_str("</dl></li>");
            }
                if eventos.is_empty(){lectura.push_str("<li>Aún no hay registros para esta sección.</li>");}
                lectura.push_str("</ol>");
                let base = e(&vista.url(vista.trabajo.filter(|clave| super::servicios::seleccion_segura(Some(clave)).is_some()), Some(tipo)));
                for (visible, pagina, titulo) in [(vista.pagina > 1, vista.pagina - 1, "Anterior"), (eventos.len()>15, vista.pagina + 1, "Siguiente")] {
                    if visible { write!(lectura,r#"<a class="amb-btn amb-small" href="{base}&amp;pagina_panel={pagina}#panel-consulta">{titulo}</a>"#).unwrap(); }
                }
            }
            let mut resumen = format!(r#"<section class="amb-panel"><div class="amb-panel-head"><h2>Datos principales del paciente</h2></div>
                <div class="amb-patient-strip"><div><small>Paciente</small><strong>{}</strong></div>
                <div><small>Fase</small><strong>{}</strong></div><div><small>Prioridad registrada</small>"#,
                e(&ingreso.paciente),etiqueta(FASES,&fase));
            if let Some(nivel)=nivel { prioridad_badge(&mut resumen,nivel); }
            else { resumen.push_str("<strong>Sin nivel</strong>"); }
            resumen.push_str("</div></div></section>");
            super::servicios::espacio_estancia(db, &sesion, id, "emergencia", ingreso.activo, cifrado.as_deref(),
                Some("emergencia"), &vista, &resumen, &propias, &editor, &lectura, &mut html)?;
        } else {
            use super::listado;
            let filtro = listado::Filtros::leer(&q)?;
            let fases = [("", "Todos los activos")].into_iter().chain(FASES.iter().copied())
                .chain([("salidas", "Salidas")]).collect::<Vec<_>>();
            let niveles = [("", "Todas")].into_iter().chain(NIVELES.iter().copied()).collect::<Vec<_>>();
            let fase = listado::opcion(&q, "fase", &fases)?;
            let nivel = listado::opcion(&q, "prioridad", &niveles)?;
            let fase_activa = if fase == "salidas" { "" } else { fase };
            let mut sql = format!("SELECT e.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),CONCAT_WS('',m.created_at),COALESCE(h.fase,'sin_triaje'),h.nivel
                FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona JOIN hosp_movimientos m ON m.id=({MOVIMIENTO})
                LEFT JOIN hosp_emergencia_eventos h ON h.id=(SELECT r.id FROM hosp_emergencia_eventos r WHERE r.id_movimiento=m.id ORDER BY r.id DESC LIMIT 1)
                WHERE e.id_empresa=? AND (e.unidad='emergencia' AND e.egreso_at IS NULL)=? AND (COALESCE(?,'')='' OR COALESCE(h.fase,'sin_triaje')=?)");
            let mut valores = vec![sesion.empresa.into(), (fase != "salidas").into(), fase_activa.into(), fase_activa.into()];
            if let Ok(nivel) = nivel.parse::<u8>() {
                sql.push_str(" AND h.nivel=?");
                valores.push(nivel.into());
            }
            filtro.aplicar(&mut sql, &mut valores, listado::PACIENTE, Some("m.created_at"));
            sql.push_str(" ORDER BY COALESCE(h.nivel,6),m.id LIMIT 26 OFFSET ?");
            valores.push(((pagina - 1) * 25).into());
            let filas: Vec<(u64, String, String, String, Option<u8>)> = db.exec(sql, mysql::Params::Positional(valores))?;
            let mut accesos = vec![
                ("/hospital/servicios/emergencia?fase=sin_triaje", "Sin triaje", "Pacientes por clasificar", "clipboard2-plus"),
                ("/hospital/servicios/emergencia?fase=atencion", "En atención", "Valoraciones en curso", "activity"),
                ("/hospital/servicios/emergencia?fase=observacion", "Observación", "Pacientes en seguimiento", "clock"),
                ("/hospital/servicios/emergencia?fase=salidas", "Salidas", "Consultar atenciones finalizadas o trasladadas", "file-earmark-text"),
                ("#filtros-hospitalarios", "Buscar paciente", "Por nombre o identificación", "search"),
            ];
            if sesion.cuenta.permiso("hospitalizacion.recepcion", "leer") && sesion.cuenta.permiso("hospitalizacion.recepcion", "escribir") {
                accesos.push(("/hospital/estancias/nueva?unidad=emergencia", "Nuevo ingreso", "Registrar atención en Emergencia", "ambulance"));
            }
            let detalle = format!("{} pacientes en esta página", filas.len().min(25));
            listado::accesos(&mut html, (etiqueta(&fases, fase), &detalle, "ambulance"), &accesos);
            listado::filtros(&mut html, RUTA_EMERGENCIA, &filtro, "Paciente o identificación", true,
                &[("fase", "Fase", &fases, fase), ("prioridad", "Prioridad", &niveles, nivel)], None);
            listado::resultados(&mut html, "Pacientes de Emergencia", &filtro.periodo());
            if filas.is_empty() {
                listado::vacio(&mut html, "Sin pacientes en esta selección.", "ambulance");
            } else {
                html.push_str(r#"<div class="amb-table-wrap"><table class="amb-table"><thead><tr><th>Ingreso a Emergencia</th><th>Paciente</th><th>Fase</th><th>Prioridad</th><th>Acción</th></tr></thead><tbody>"#);
                for (id, paciente, ingreso, fase, nivel) in filas.iter().take(25) {
                    write!(html,r#"<tr><td>{}</td><td><strong>{}</strong></td><td><span class="amb-badge">{}</span></td><td>{}</td><td><a class="amb-btn amb-small" href="{RUTA_EMERGENCIA}?estancia={id}">Abrir atención</a></td></tr>"#,
                        listado::fecha_visible(ingreso), e(paciente), etiqueta(FASES,fase), prioridad(*nivel).unwrap_or("Sin nivel")).unwrap();
                }
                html.push_str("</tbody></table></div>");
            }
            super::vista::paginacion(&mut html, &filtro.url(RUTA_EMERGENCIA, &[("fase", fase), ("prioridad", nivel)]), pagina as u32, filas.len() > 25);
            html.push_str("</section>");
        }
        Ok(cerrar("Emergencia",html))
    }).await
}

fn prioridad(nivel: Option<u8>) -> Option<&'static str> {
    let indice = usize::from(nivel?).checked_sub(1)?;
    NIVELES.get(indice).map(|(_, etiqueta)| *etiqueta)
}

fn prioridad_badge(html: &mut String, nivel: u8) {
    if let Some(nombre) = prioridad(Some(nivel)) {
        write!(html, r#"<span class="hosp-nivel-badge" data-nivel="{nivel}">{nombre}</span>"#).unwrap();
    }
}

fn glasgow_registrado(html: &mut String, datos: &Value) {
    if !datos.is_object() { return; }
    let componente = |clave: &str| datos[clave].as_u64().map(|n| n.to_string())
        .unwrap_or_else(|| datos[clave].as_str().unwrap_or("—").into());
    let ocular = componente("ocular");
    let verbal = componente("verbal");
    let motora = componente("motora");
    html.push_str("<dt>Escala de Glasgow</dt><dd>");
    if let Some(total) = datos["total"].as_u64()
        && let Some((_, _, color)) = RANGOS_GLASGOW.iter().find(|(desde, hasta, _)| (*desde..=*hasta).contains(&total)) {
        write!(html, r#"<span class="hosp-nivel-badge" data-nivel="{color}">{total}/15</span> "#).unwrap();
    } else {
        html.push_str("Sin total · ");
    }
    write!(html, "E {} · V {} · M {}</dd>", e(&ocular), e(&verbal), e(&motora)).unwrap();
}

fn formulario(
    html: &mut String,
    id: u64,
    movimiento: u64,
    anterior: u64,
    accion: &str,
    consulta: Option<&str>,
) -> Result<(), Error> {
    let clave = identificador().ok_or(Error::Base)?;
    write!(html,r#"<form class="amb-form" action="{RUTA_EMERGENCIA}/{id}/eventos" method="post">
        <h3>{}</h3><input type="hidden" name="accion" value="{accion}"><input type="hidden" name="movimiento" value="{movimiento}">
        <input type="hidden" name="anterior" value="{anterior}"><input type="hidden" name="clave" value="{clave}">
        <input type="hidden" name="consulta_estancia" value="{}">"#,etiqueta(EVENTOS,accion),e(consulta.unwrap_or_default())).unwrap();
    if accion == "triaje" { html.push_str(r#"<div class="hosp-form-grid">"#); }
    for (campo, titulo) in campos(accion) {
        let tipo = if *campo == "toma" {
            "datetime-local"
        } else {
            "text"
        };
        let obligatorio = if accion == "observacion" {
            " required"
        } else {
            ""
        };
        write!(html,r#"<label>{titulo}<input name="hosp_campos[{campo}]" type="{tipo}" maxlength="2000"{obligatorio}></label>"#).unwrap();
    }
    if accion == "triaje" {
        html.push_str(r#"</div><fieldset class="hosp-triaje-grupo" data-hosp-glasgow><legend>Escala de Glasgow</legend>
            <div class="hosp-glasgow-estado"><output class="hosp-nivel-badge" data-hosp-glasgow-total aria-live="polite">Sin total</output>
            <span data-hosp-glasgow-componentes>E — · V — · M —</span></div><div class="hosp-form-grid">"#);
        for (clave, titulo, lista) in GLASGOW {
            selector(html, &format!("hosp_glasgow[{clave}]"), titulo, lista);
        }
        html.push_str(r#"</div><div class="hosp-glasgow-rangos" aria-label="Rangos de puntuación">"#);
        for (desde,hasta,color) in RANGOS_GLASGOW {
            let rango = if desde == hasta { desde.to_string() } else { format!("{desde}–{hasta}") };
            write!(html,r#"<span class="hosp-nivel-badge" data-rango-desde="{desde}" data-rango-hasta="{hasta}" data-nivel="{color}">{rango} puntos</span>"#).unwrap();
        }
        html.push_str(r#"</div></fieldset><fieldset class="hosp-triaje-grupo"><legend>Clasificación registrada</legend><div class="hosp-form-grid">"#);
        selector(html, "hosp_clasificacion[motivo]", "Motivo", MOTIVOS);
        selector(html, "hosp_clasificacion[hallazgo]", "Hallazgo", HALLAZGOS);
        selector(
            html,
            "hosp_clasificacion[recursos]",
            "Recursos previstos",
            RECURSOS,
        );
        html.push_str(r#"<label>Inicio de síntomas<input name="hosp_clasificacion[inicio]" maxlength="120"></label>
            <label>Dolor de 0 a 10<input name="hosp_clasificacion[dolor]" type="number" min="0" max="10"></label>
            <label>Justificación del cambio de prioridad<input name="hosp_clasificacion[justificacion]" maxlength="500"></label></div></fieldset>"#);
        html.push_str(r#"<fieldset class="hosp-triaje-grupo"><legend>Prioridad registrada</legend><div class="hosp-niveles">"#);
        for (nivel,nombre) in NIVELES {
            write!(html,r#"<label><input type="radio" name="nivel" value="{nivel}" required>
                <span class="hosp-nivel-badge" data-nivel="{nivel}">{nombre}</span></label>"#).unwrap();
        }
        html.push_str("</div></fieldset>");
    }
    let obligatorio = if accion == "evolucion" {
        " required"
    } else {
        ""
    };
    write!(html,r#"<label>Nota clínica<textarea name="hosp_detalle" maxlength="6000"{obligatorio}></textarea></label>
        <button class="amb-btn hosp-btn-action" type="submit">Guardar registro</button></form>"#).unwrap();
    Ok(())
}
fn selector(html: &mut String, nombre: &str, titulo: &str, lista: &[(&str, &str)]) {
    write!(
        html,
        r#"<label>{titulo}<select name="{nombre}"><option value="">Sin registrar</option>"#
    )
    .unwrap();
    opciones(html, lista);
    html.push_str("</select></label>");
}

async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(request).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),true,move |db,sesion|{
        exigir(&sesion,PERMISO,"escribir")?;
        let id=id_ruta(&id)?;
        let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico para registrar la atención."))?;
        let accion=opcion(&datos,"accion",EVENTOS)?;
        let movimiento=id_valido(&datos["movimiento"],"movimiento")?.ok_or(Error::Campo("movimiento","Abre el ingreso vigente."))?;
        let anterior=entero(&datos["anterior"]).filter(|n|*n<=i64::MAX as u64).ok_or(Error::Campo("anterior","Actualizar la ficha para obtener el registro vigente."))?;
        let clave=requerido(&datos,"clave",36)?.to_ascii_lowercase();
        if !uuid_valido(&clave){return Err(Error::Campo("clave","Vuelve a abrir el formulario de Emergencia."));}
        let (contenido,nivel)=contenido(&datos,accion)?;
        let automatico=sesion.json && matches!(accion,"triaje"|"valoracion") &&
            (datos["autoguardado"].as_bool()==Some(true) || entero(&datos["autoguardado"])==Some(1));
        let actor=sesion.cuenta.usuario.id;
        let (registro,fase,nivel)=transaccion_empresa(db,sesion.empresa,|db|{
            let ingreso=ingreso(db,sesion.empresa,id,true)?;
            if !ingreso.activo || ingreso.movimiento!=movimiento {return Err(Error::Campo("accion","El paciente ya no está en este ingreso de Emergencia."));}
            let (ultimo,fase,nivel_previo)=ultimo(db,movimiento)?;
            let nivel=if accion=="triaje"{nivel}else{nivel_previo};
            let previo:Option<(u64,String,String,Option<u8>,String)>=db.exec_first("SELECT id,tipo,fase,nivel,contenido FROM hosp_emergencia_eventos
                WHERE id_movimiento=? AND id_usuario=? AND clave=?",(movimiento,actor,&clave))?;
            if let Some((id,tipo,fase,previo,guardado))=previo{
                if automatico {
                    if tipo!=accion || id!=ultimo {return Err(Error::Campo("accion","Hay un registro posterior. Revisa la cronología."));}
                    if cifrado.abrir(&guardado).map_err(|_|Error::Base)?!=contenido || previo!=nivel {
                        if id!=anterior {return Err(Error::Campo("accion","La atención cambió. Recarga la ficha antes de guardar."));}
                        let sellado=cifrado.sellar_valor(&contenido).map_err(|_|Error::Base)?;
                        db.exec_drop("UPDATE hosp_emergencia_eventos SET contenido=?,nivel=? WHERE id=?",(sellado,nivel,id))?;
                    }
                }
                return Ok((id,fase,if automatico{nivel}else{previo}));
            }
            if ultimo!=anterior || !acciones(&fase).contains(&accion){
                return Err(Error::Campo("accion","La atención cambió. Revisa la ficha actualizada antes de guardar."));
            }
            let fase=siguiente(&fase,accion).to_owned();
            let sellado=cifrado.sellar_valor(&contenido).map_err(|_|Error::Base)?;
            let marca=marca(db);
            let registro=insertar_id(db,&format!("INSERT INTO hosp_emergencia_eventos
                (id_movimiento,id_usuario,clave,tipo,fase,nivel,contenido,created_at) VALUES (?,?,?,?,?,?,?,{marca})"),
                (movimiento,actor,&clave,accion,&fase,nivel,sellado))?;
            Ok((registro,fase,nivel))
        })?;
        if sesion.json {
            let prioridad=prioridad(nivel);
            Ok(Json(json!({"registro":registro,"fase":etiqueta(FASES,&fase),"nivel":nivel,"prioridad":prioridad,"acciones":acciones(&fase)})).into_response())
        } else {
            let consulta = super::servicios::seleccion_segura(datos["consulta_estancia"].as_str())
                .filter(|clave| !clave.is_empty()).unwrap_or("ed-historial");
            let trabajo = if accion=="iniciar" { "ed-valoracion" } else { "" };
            Ok(Redirect::to(&format!("{RUTA_EMERGENCIA}?estancia={id}&trabajo={trabajo}&consulta={consulta}#panel-consulta")).into_response())
        }
    }).await
}

fn contenido(datos: &Value, accion: &str) -> Result<(Value, Option<u8>), Error> {
    let nota = texto(datos, "hosp_detalle", 6000)?.map(str::to_uppercase);
    let campos_accion = campos(accion);
    let requeridos = |campo: &str| campos_accion.iter().any(|(clave, _)| *clave == campo);
    let mut valores = Map::new();
    if !datos["hosp_campos"].is_null() {
        let entradas = datos["hosp_campos"]
            .as_object()
            .ok_or(Error::Campo("hosp_campos", "Revisa los campos clínicos."))?;
        for (clave, dato) in entradas {
            if !requeridos(clave) {
                return Err(Error::Campo(
                    "hosp_campos",
                    "El campo no pertenece a este registro.",
                ));
            }
            if dato.is_null() {
                continue;
            }
            let dato = dato
                .as_str()
                .map(str::trim)
                .filter(|v| v.chars().count() <= 2000 && !v.contains('\0'))
                .ok_or(Error::Campo("hosp_campos", "Revisa los campos clínicos."))?;
            if dato.is_empty() {
                continue;
            }
            let valido = match clave.as_str() {
                "pa" => dato.split_once('/').is_some_and(|(a, b)| {
                    [a.trim(), b.trim()].iter().all(|v| {
                        (1..=3).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_digit())
                    })
                }),
                "fc" | "fr" | "temp" | "spo2" => dato.parse::<f64>().is_ok_and(f64::is_finite),
                "toma" => super::servicios::fecha_hora_valida(dato),
                _ => true,
            };
            if !valido {
                return Err(Error::Campo(
                    "hosp_campos",
                    "Revisa el formato de los signos vitales y la hora de toma.",
                ));
            }
            valores.insert(
                clave.clone(),
                json!(if accion == "triaje" {
                    dato.into()
                } else {
                    dato.to_uppercase()
                }),
            );
        }
    }
    if (accion == "evolucion" || (accion == "valoracion" && valores.is_empty())) && nota.is_none() {
        return Err(Error::Campo(
            "hosp_detalle",
            "Registra la nota clínica de la atención.",
        ));
    }
    if accion == "observacion" && !valores.contains_key("plan") {
        return Err(Error::Campo(
            "hosp_campos",
            "Registra el plan de observación.",
        ));
    }
    let signos_completos = TRIAGE
        .iter()
        .filter(|(campo, _)| *campo != "toma")
        .all(|(campo, _)| valores.contains_key(*campo));
    let mut contenido =
        json!({"nota":nota,"campos":if valores.is_empty(){json!([])}else{Value::Object(valores)}});
    if accion != "triaje" {
        if ["nivel", "hosp_glasgow", "hosp_clasificacion"]
            .iter()
            .any(|campo| !datos[campo].is_null())
        {
            return Err(Error::Campo(
                "accion",
                "Los campos de clasificación corresponden al triaje.",
            ));
        }
        return Ok((contenido, None));
    }
    let nivel = entero(&datos["nivel"])
        .filter(|n| (1..=5).contains(n))
        .ok_or(Error::Campo("nivel", "Selecciona la prioridad registrada."))? as u8;
    let mut glasgow = Map::new();
    if !datos["hosp_glasgow"].is_null() {
        let entradas = datos["hosp_glasgow"]
            .as_object()
            .ok_or(Error::Campo("hosp_glasgow", "Revisa la escala de Glasgow."))?;
        for (clave, valor) in entradas {
            let (_, _, lista) = GLASGOW
                .iter()
                .find(|(k, _, _)| k == clave)
                .ok_or(Error::Campo("hosp_glasgow", "Revisa la escala de Glasgow."))?;
            if valor.is_null() || valor.as_str() == Some("") {
                continue;
            }
            let num = entero(valor);
            let texto = valor
                .as_str()
                .map(str::to_owned)
                .or_else(|| num.map(|n| n.to_string()))
                .unwrap_or_default();
            if !lista.iter().any(|(k, _)| *k == texto) {
                return Err(Error::Campo("hosp_glasgow", "Revisa la escala de Glasgow."));
            }
            glasgow.insert(clave.clone(), num.map_or(json!("NV"), |n| json!(n)));
        }
    }
    let total = (glasgow.len() == 3)
        .then(|| glasgow.values().map(Value::as_u64).sum::<Option<u64>>())
        .flatten();
    if !glasgow.is_empty() {
        glasgow.insert("total".into(), json!(total));
        contenido["glasgow"] = Value::Object(glasgow);
    }
    let eval = &datos["hosp_clasificacion"];
    if !eval.is_null()
        && eval.as_object().is_none_or(|e| {
            e.keys().any(|k| {
                ![
                    "motivo",
                    "inicio",
                    "dolor",
                    "hallazgo",
                    "recursos",
                    "justificacion",
                ]
                .contains(&k.as_str())
            })
        })
    {
        return Err(Error::Campo(
            "hosp_clasificacion",
            "Revisa la clasificación registrada.",
        ));
    }
    let clasificacion =
        |campo: &'static str, lista: &[(&str, &str)]| -> Result<Option<String>, Error> {
            if eval[campo].is_null() || eval[campo].as_str() == Some("") {
                return Ok(None);
            }
            let dato = eval[campo]
                .as_str()
                .map(str::to_owned)
                .or_else(|| entero(&eval[campo]).map(|n| n.to_string()))
                .unwrap_or_default();
            if !lista.iter().any(|(x, _)| *x == dato) {
                return Err(Error::Campo(campo, "Selecciona una opción válida."));
            }
            Ok(Some(dato))
        };
    let motivo = clasificacion("motivo", MOTIVOS)?;
    let hallazgo = clasificacion("hallazgo", HALLAZGOS)?;
    let recursos =
        clasificacion("recursos", RECURSOS)?.filter(|_| hallazgo.as_deref() == Some("0"));
    let sugerido = if total.is_some_and(|n| n < 8) {
        Some(1)
    } else {
        match hallazgo.as_deref() {
            Some("1" | "2" | "3") => hallazgo.as_ref().and_then(|n| n.parse::<u8>().ok()),
            Some("0") if motivo.is_some() && total == Some(15) && signos_completos => {
                recursos.as_ref().and_then(|r| r.parse().ok())
            }
            _ => None,
        }
    };
    let mut evaluacion = Map::new();
    for (clave, valor) in [
        ("motivo", motivo),
        ("hallazgo", hallazgo),
        ("recursos", recursos),
        ("inicio", texto(eval, "inicio", 120)?.map(str::to_uppercase)),
    ] {
        if let Some(valor) = valor {
            evaluacion.insert(clave.into(), json!(valor));
        }
    }
    if !eval["dolor"].is_null() && eval["dolor"].as_str() != Some("") {
        let dolor = entero(&eval["dolor"])
            .filter(|n| *n <= 10)
            .ok_or(Error::Campo("dolor", "Registra un valor de 0 a 10."))?;
        evaluacion.insert("dolor".into(), json!(dolor));
    }
    if sugerido.is_some_and(|s| s != nivel) {
        let justificacion = requerido(eval, "justificacion", 500)?.to_uppercase();
        evaluacion.insert("justificacion".into(), json!(justificacion));
    }
    if !evaluacion.is_empty() || sugerido.is_some() {
        evaluacion.insert("sugerido".into(), json!(sugerido));
        contenido["clasificacion"] = Value::Object(evaluacion);
    }
    Ok((contenido, Some(nivel)))
}
