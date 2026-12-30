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
    cerrar, etiqueta, exigir, id_ruta, id_valido, opcion, requerido, requerido_mayusculo, texto_mayusculo,
};
use super::{examen_fisico, perfil, servicios::{SeccionEstancia, VistaEstancia, campo_registro}, valoracion};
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
    ("ed-valoracion", "valoracion", "stethoscope"),
    ("ed-evolucion", "evolucion", "activity"),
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
const MEDICIONES_TRIAJE: &[(&str, &str, &str)] = &[
    ("fc", "Frecuencia cardíaca", "lpm"),
    ("fr", "Frecuencia respiratoria", "rpm"),
    ("spo2", "Saturación de oxígeno", "%"),
    ("temp", "Temperatura", "°C"),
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
const SALIDA: &str = "SELECT s.id FROM hosp_movimientos s
    WHERE s.id_estancia=m.id_estancia AND s.id>m.id
    AND (s.tipo='egreso' OR (s.tipo='traslado' AND s.unidad<>'emergencia'))
    ORDER BY s.id LIMIT 1";

fn estado_atencion(fase: &str, destino: Option<&str>, egreso: Option<&str>) -> String {
    if let Some(egreso) = egreso {
        super::hospital::etiqueta(super::hospital::EGRESOS, egreso).into()
    } else if let Some(destino) = destino {
        format!("Traslado a {}", super::hospital::nombre_unidad(destino))
    } else {
        etiqueta(FASES, fase).into()
    }
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/hospital/servicios/emergencia", get(pantalla))
        .route("/hospital/servicios/emergencia/catalogos/cie10", get(buscar_diagnosticos))
        .route(
            "/hospital/servicios/emergencia/{estancia}/eventos",
            post(guardar),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
}

async fn buscar_diagnosticos(State(estado): State<Estado>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),false,move |db,s| {
        exigir(&s,PERMISO,"escribir")?;
        let termino=q.get("q").map_or("",|s|s.trim());
        let pagina=q.get("page").map_or(Some(1),|s|s.parse::<u32>().ok())
            .filter(|v|(1..=750).contains(v)).ok_or(Error::Campo("page","Página de catálogo inválida."))?;
        if !(2..=100).contains(&termino.chars().count()) { return Err(Error::Campo("q","Escribe entre 2 y 100 caracteres.")); }
        Ok(Json(super::consulta::buscar(db,termino,pagina)?).into_response())
    }).await
}

fn persona_estancia(db: &mut Conexion, empresa:u64, id:u64) -> Result<u64,Error> {
    db.exec_first("SELECT id_persona FROM hosp_estancias WHERE id_empresa=? AND id=?",(empresa,id))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn campos(accion: &str) -> &'static [(&'static str, &'static str)] {
    match accion {
        "triaje" => TRIAGE,
        "valoracion" => &[
            ("antecedentes", "Antecedentes y alergias relevantes"),
            ("problema", "Enfermedad o problema actual"),
            ("examen_fisico", "Examen físico"),
            ("presuntivo", "Diagnóstico presuntivo / CIE-10"),
            ("definitivo", "Diagnóstico definitivo / CIE-10"),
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
    fecha: String,
}
fn ingreso(db: &mut Conexion, empresa: u64, id: u64, bloquear: bool) -> Result<Ingreso, Error> {
    let bloqueo = if bloquear { " FOR UPDATE" } else { "" };
    let (movimiento,paciente,activo,fecha):(u64,String,bool,String)=db.exec_first(format!(
        "SELECT m.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),e.unidad='emergencia' AND e.egreso_at IS NULL,CONCAT_WS('',m.created_at)
        FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona JOIN hosp_movimientos m ON m.id=({MOVIMIENTO})
        WHERE e.id_empresa=? AND e.id=?{bloqueo}"),(empresa,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    Ok(Ingreso {
        movimiento,
        paciente,
        activo,
        fecha,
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
                + &super::hospital::controles(&sesion, "emergencia")
        };
        let pagina=q.get("pagina").and_then(|p|p.parse::<u64>().ok()).unwrap_or(1).clamp(1,10000);
        if let Some(id)=id {
            let ingreso=ingreso(db,sesion.empresa,id,false)?;
            let (anterior,fase,nivel)=ultimo(db,ingreso.movimiento)?;
            let salida: Option<(String,Option<String>,String)> = if ingreso.activo { None } else {
                db.exec_first(format!("SELECT s.unidad,CASE WHEN s.tipo='egreso' THEN e.egreso END,CONCAT_WS('',s.created_at)
                    FROM hosp_movimientos m JOIN hosp_estancias e ON e.id=m.id_estancia
                    JOIN hosp_movimientos s ON s.id=({SALIDA}) WHERE m.id=?"),(ingreso.movimiento,))?
            };
            let estado = salida.as_ref().map_or_else(|| {
                if ingreso.activo { estado_atencion(&fase,None,None) } else { "Atención cerrada".into() }
            }, |(unidad,egreso,_)| estado_atencion(&fase,Some(unidad),egreso.as_deref()));
            let autorizado=sesion.cuenta.permiso(PERMISO,"escribir");
            let puede_registrar=ingreso.activo && cifrado.is_some() && autorizado;
            let puede_ver_ficha = sesion.cuenta.permiso("hospitalizacion.ficha", "leer");
            let mut enlaces = format!(r#"<a class="amb-btn amb-btn-on-blue" href="{RUTA_EMERGENCIA}">Volver a la cola</a>"#);
            if puede_ver_ficha {
                let ficha=format!("/hospital/estancias/{id}");
                if ingreso.activo && sesion.cuenta.permiso("hospitalizacion.servicios.cirugia","leer") {
                    let caso:Option<u64>=db.exec_first("SELECT id FROM hosp_solicitudes WHERE id_estancia=? AND area='cirugia'
                        AND estado<>'cancelada' ORDER BY id DESC LIMIT 1",(id,))?;
                    if let Some(caso)=caso {
                        write!(enlaces,r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/servicios/cirugia/solicitudes/{caso}">Abrir caso de Cirugía</a>"#).unwrap();
                    } else if sesion.cuenta.permiso("hospitalizacion.servicios.cirugia","escribir") {
                        write!(enlaces,r##"<a class="amb-btn amb-btn-on-blue" href="{RUTA_EMERGENCIA}?estancia={id}&amp;trabajo=cirugia#panel-clinico">Solicitar cirugía</a>"##).unwrap();
                    }
                }
                if ingreso.activo && cifrado.is_some() && sesion.cuenta.permiso(super::hospital::ALTAS,"leer")
                    && sesion.cuenta.permiso(super::hospital::ALTAS,"actualizar") {
                    write!(enlaces, r##"<a class="amb-btn amb-btn-on-blue" href="{ficha}?trabajo=alta#panel-clinico">Registrar egreso</a>"##).unwrap();
                }
                write!(enlaces, r#"<a class="amb-btn amb-btn-on-blue" href="{ficha}">Ficha de estancia</a>"#).unwrap();
            }
            let fecha_salida=salida.as_ref().map(|(_,_,fecha)| super::listado::fecha_visible(fecha));
            let mut estados=vec![("Estado en Emergencia",estado.as_str()),("Prioridad",prioridad(nivel).unwrap_or("Sin nivel"))];
            if let Some(fecha)=fecha_salida.as_deref() { estados.push(("Salida",fecha)); }
            html.push_str(&super::vista::encabezado_estancia(&ingreso.paciente,&estados,&enlaces,
                &super::filiacion::aviso_estancia(db,&sesion,id,"emergencia",ingreso.activo)?));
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
            }).chain([SeccionEstancia { clave: "ed-historial", titulo: "Cronología clínica", icono: "history",
                resumen: format!("{} registros",conteos.iter().map(|(_, total)| *total).sum::<u64>()), escritura: false }]).collect::<Vec<_>>();
            let mut editor = String::new();
            if let Some((_, accion, _)) = SECCIONES.iter().find(|(clave, accion, _)|
                Some(*clave) == vista.trabajo && puede_registrar && acciones(&fase).contains(accion)) {
                let borrador = if matches!(*accion, "triaje" | "valoracion") && !q.contains_key("nuevo_registro") {
                    let clave = db.sql("clave", "CAST(clave AS TEXT)");
                    let guardado: Option<(String, String, Option<u8>)> = db.exec_first(
                        format!("SELECT {clave},contenido,nivel FROM hosp_emergencia_eventos WHERE id=? AND id_usuario=? AND tipo=?"),
                        (anterior,sesion.cuenta.usuario.id,*accion),
                    )?;
                    guardado.and_then(|(clave, contenido, nivel)| {
                        let datos = cifrado.as_deref()?.abrir(&contenido).ok()?;
                        (datos["autoguardado"].as_bool() == Some(true)).then_some((clave, datos, nivel))
                    })
                } else { None };
                editor.push_str(r#"<div data-emergencia-nuevo>"#);
                if borrador.is_some() {
                    write!(editor,r#"<a class="amb-inline-action" href="{}&amp;nuevo_registro=1#panel-clinico">Nuevo registro</a>"#,
                        e(&vista.url(vista.trabajo,vista.consulta.filter(|c| super::servicios::seleccion_segura(Some(c)).is_some())))).unwrap();
                }
                editor.push_str("</div>");
                let perfil = if *accion=="valoracion" {
                    let cifrado=cifrado.as_deref().ok_or(Error::Base)?;
                    let persona=persona_estancia(db,sesion.empresa,id)?;
                    Some(perfil::leer(db,cifrado,sesion.empresa,persona).map_err(|_|Error::Base)?)
                } else { None };
                let datos_previos = if *accion=="valoracion" && borrador.is_none() {
                    let contenido:Option<String>=db.exec_first("SELECT contenido FROM hosp_emergencia_eventos
                        WHERE id_movimiento=? AND tipo='valoracion' ORDER BY id DESC LIMIT 1",(ingreso.movimiento,))?;
                    contenido.and_then(|c|cifrado.as_deref()?.abrir(&c).ok())
                } else { None };
                formulario(&mut editor,id,ingreso.movimiento,anterior,accion,vista.consulta,borrador.as_ref(),perfil.as_ref(),datos_previos.as_ref())?;
            }
            let mut lectura = String::new();
            if let Some(tipo) = vista.consulta.filter(|clave| *clave == "ed-historial" || SECCIONES.iter().any(|(panel, _, _)| panel == clave)) {
                let filtro = SECCIONES.iter().find_map(|(clave, accion, _)| (*clave == tipo).then_some(*accion)).unwrap_or_default();
                let eventos:Vec<(String,String,Option<u8>,String,String)>=db.exec("SELECT h.tipo,h.contenido,h.nivel,u.name,CONCAT_WS('',h.created_at)
                    FROM hosp_emergencia_eventos h JOIN users u ON u.id=h.id_usuario WHERE h.id_movimiento=? AND (?='' OR h.tipo=?)
                    ORDER BY h.id DESC LIMIT 16 OFFSET ?",
                    (ingreso.movimiento,filtro,filtro,(vista.pagina-1)*15))?;
                if eventos.is_empty() {
                    super::listado::vacio(&mut lectura, "Aún no hay registros para esta sección.", "activity");
                } else {
                    lectura.push_str(r#"<ol class="hosp-registros-lista" role="list">"#);
                    for (tipo, contenido, nivel, autor, fecha) in eventos.iter().take(15) {
                        let datos = cifrado.as_deref().and_then(|c| c.abrir(contenido).ok()).unwrap_or_default();
                        registro_evento(&mut lectura, tipo, *nivel, autor, fecha, &datos);
                    }
                    lectura.push_str("</ol>");
                }
                let base = e(&vista.url(vista.trabajo.filter(|clave| super::servicios::seleccion_segura(Some(clave)).is_some()), Some(tipo)));
                for (visible, pagina, titulo) in [(vista.pagina > 1, vista.pagina - 1, "Anterior"), (eventos.len()>15, vista.pagina + 1, "Siguiente")] {
                    if visible { write!(lectura,r#"<a class="amb-btn amb-small" href="{base}&amp;pagina_panel={pagina}#panel-consulta">{titulo}</a>"#).unwrap(); }
                }
            }
            let mut resumen = format!(r#"<section class="amb-panel amb-patient-details"><div class="amb-panel-head"><h2>Datos principales de la estancia</h2></div>
                <div class="amb-patient-strip"><div><small>Ingreso a Emergencia</small><strong>{}</strong></div>
                <div><small>Paciente</small><strong>{}</strong></div><div><small>Fase</small><strong>{}</strong></div>
                <div><small>Prioridad registrada</small>"#,
                super::listado::fecha_visible(&ingreso.fecha),e(&ingreso.paciente),etiqueta(FASES,&fase));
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
            let filiacion = super::filiacion::faltantes_sql();
            let mut sql = format!("SELECT e.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),CONCAT_WS('',m.created_at),COALESCE(h.fase,'sin_triaje'),h.nivel,
                salida.unidad,CASE WHEN salida.tipo='egreso' THEN e.egreso END,{filiacion}
                FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona JOIN hosp_movimientos m ON m.id=({MOVIMIENTO})
                LEFT JOIN hosp_emergencia_eventos h ON h.id=(SELECT r.id FROM hosp_emergencia_eventos r WHERE r.id_movimiento=m.id ORDER BY r.id DESC LIMIT 1)
                LEFT JOIN hosp_movimientos salida ON salida.id=({SALIDA})
                WHERE e.id_empresa=? AND (e.unidad='emergencia' AND e.egreso_at IS NULL)=? AND (COALESCE(?,'')='' OR COALESCE(h.fase,'sin_triaje')=?)");
            let mut valores = vec![sesion.empresa.into(), (fase != "salidas").into(), fase_activa.into(), fase_activa.into()];
            if let Ok(nivel) = nivel.parse::<u8>() {
                sql.push_str(" AND h.nivel=?");
                valores.push(nivel.into());
            }
            filtro.aplicar(&mut sql, &mut valores, listado::PACIENTE, Some("m.created_at"));
            sql.push_str(" ORDER BY COALESCE(h.nivel,6),m.id LIMIT 26 OFFSET ?");
            valores.push(((pagina - 1) * 25).into());
            type Fila = (u64, String, String, String, Option<u8>, Option<String>, Option<String>, u8);
            let filas: Vec<Fila> = db.exec(sql, mysql::Params::Positional(valores))?;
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
                html.push_str(r#"<div class="amb-table-wrap"><table class="amb-table"><thead><tr><th>Ingreso a Emergencia</th><th>Paciente</th><th>Estado en Emergencia</th><th>Prioridad</th><th>Acción</th></tr></thead><tbody>"#);
                for (id, paciente, ingreso, fase_clinica, nivel, destino, egreso, filiacion) in filas.iter().take(25) {
                    let estado = if fase == "salidas" && destino.is_none() { "Atención cerrada".into() } else {
                        estado_atencion(fase_clinica,destino.as_deref(),egreso.as_deref())
                    };
                    let aviso = super::filiacion::aviso(Some(*filiacion),true);
                    write!(html,r#"<tr><td>{}</td><td><strong>{}</strong>{aviso}</td><td><span class="amb-badge">{}</span></td><td>{}</td><td><a class="amb-btn amb-small" href="{RUTA_EMERGENCIA}?estancia={id}">Abrir atención</a></td></tr>"#,
                        listado::fecha_visible(ingreso), e(paciente), e(&estado), prioridad(*nivel).unwrap_or("Sin nivel")).unwrap();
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

fn registro_evento(html: &mut String, tipo: &str, nivel: Option<u8>, autor: &str, fecha: &str, datos: &Value) {
    let valores = &datos["campos"];
    let valor = |clave: &str| valores[clave].as_str().filter(|texto| !texto.trim().is_empty());
    let triaje = tipo == "triaje";
    let mut titulo = Vec::new();
    let mut mediciones = String::new();
    if triaje {
        for (clave, abreviatura, unidad) in [("pa", "PA", "mmHg"), ("fc", "FC", "lpm"), ("spo2", "SpO₂", "%")] {
            if let Some(texto) = valor(clave) {
                titulo.push(format!("{abreviatura} {texto} {unidad}"));
            }
        }
        if let Some(texto) = valor("pa") {
            match texto.split_once('/') {
                Some((sistolica, diastolica)) if !sistolica.trim().is_empty() && !diastolica.trim().is_empty() => {
                    campo_registro(&mut mediciones, "Presión sistólica", sistolica.trim(), "mmHg");
                    campo_registro(&mut mediciones, "Presión diastólica", diastolica.trim(), "mmHg");
                }
                _ => campo_registro(&mut mediciones, "Presión arterial", texto, "mmHg"),
            }
        }
        for (clave, etiqueta, unidad) in MEDICIONES_TRIAJE {
            if let Some(texto) = valor(clave) {
                campo_registro(&mut mediciones, etiqueta, texto, unidad);
            }
        }
        if let Some(toma) = valor("toma") {
            write!(mediciones, "<div><dt>Hora de toma</dt><dd>{}</dd></div>", super::listado::fecha_visible(toma)).unwrap();
        }
        glasgow_registrado(&mut mediciones, &datos["glasgow"]);
    } else {
        let adicionales = super::datos_008::GRUPOS.iter().flat_map(|(_, campos)| campos.iter());
        for (clave, etiqueta) in campos(tipo).iter().chain(adicionales) {
            if *clave == "examen_fisico" { continue; }
            if let Some(texto) = valor(clave) {
                campo_registro(&mut mediciones, etiqueta, texto, "");
            }
        }
    }
    let tipo_visible = etiqueta(EVENTOS, tipo);
    let con_resumen = !titulo.is_empty();
    let titulo = if con_resumen { titulo.join(" · ") } else { tipo_visible.to_owned() };
    write!(html, r#"<li class="amb-record hosp-registro-panel"><header class="hosp-registro-head">
        <strong>{}</strong><small>{} · {}</small></header>"#,
        e(&titulo), e(autor), super::listado::fecha_visible(fecha)).unwrap();
    if con_resumen || nivel.is_some() {
        html.push_str(r#"<div class="hosp-registro-etiquetas">"#);
        if con_resumen {
            write!(html, "<small>{tipo_visible}</small>").unwrap();
        }
        if let Some(nivel) = nivel {
            prioridad_badge(html, nivel);
        }
        html.push_str("</div>");
    }
    if !mediciones.is_empty() {
        let clase = if triaje { " hosp-registro-mediciones" } else { "" };
        write!(html, r#"<dl class="amb-measurements hosp-registro-datos{clase}">{mediciones}</dl>"#).unwrap();
    }
    if let Some(justificacion) = datos["clasificacion"]["justificacion"].as_str() {
        write!(html, r#"<p class="hosp-registro-nota"><strong>Justificación de prioridad</strong> {}</p>"#, e(justificacion)).unwrap();
    }
    if let Some(nota) = datos["nota"].as_str() {
        write!(html, r#"<p class="hosp-registro-nota">{}</p>"#, e(nota)).unwrap();
    }
    if tipo == "valoracion" {
        examen_fisico::resumen(html, datos);
        valoracion::resumen(html,datos);
    }
    html.push_str("</li>");
}

fn glasgow_registrado(html: &mut String, datos: &Value) {
    if !datos.is_object() { return; }
    let componente = |clave: &str| datos[clave].as_u64().map(|n| n.to_string())
        .unwrap_or_else(|| datos[clave].as_str().unwrap_or("—").into());
    let ocular = componente("ocular");
    let verbal = componente("verbal");
    let motora = componente("motora");
    html.push_str(r#"<div><dt>Escala de Glasgow</dt><dd class="hosp-glasgow-registrado">"#);
    if let Some(total) = datos["total"].as_u64()
        && let Some((_, _, color)) = RANGOS_GLASGOW.iter().find(|(desde, hasta, _)| (*desde..=*hasta).contains(&total)) {
        write!(html, r#"<span class="hosp-nivel-badge" data-nivel="{color}">{total}/15</span> "#).unwrap();
    } else {
        html.push_str("Sin total ");
    }
    write!(html, "<span>E {} · V {} · M {}</span></dd></div>", e(&ocular), e(&verbal), e(&motora)).unwrap();
}

fn formulario(
    html: &mut String,
    id: u64,
    movimiento: u64,
    anterior: u64,
    accion: &str,
    consulta: Option<&str>,
    borrador: Option<&(String, Value, Option<u8>)>,
    perfil: Option<&perfil::Perfil>,
    datos_previos: Option<&Value>,
) -> Result<(), Error> {
    let clave = borrador.map(|(clave,_,_)| clave.clone()).or_else(identificador).ok_or(Error::Base)?;
    let guardado = borrador.map_or(&Value::Null, |(_, datos, _)| datos);
    let estado = if borrador.is_some() { "Guardado automáticamente." } else { "Los cambios válidos se guardan automáticamente." };
    let automatico = matches!(accion, "triaje" | "valoracion");
    let marca = if automatico { " data-emergencia-autoguardado" } else { "" };
    write!(html,r#"<form class="amb-form" action="{RUTA_EMERGENCIA}/{id}/eventos" method="post"{marca}>
        <h3>{}</h3><input type="hidden" name="accion" value="{accion}"><input type="hidden" name="movimiento" value="{movimiento}">
        <input type="hidden" name="anterior" value="{anterior}"><input type="hidden" name="clave" value="{clave}">
        <input type="hidden" name="consulta_estancia" value="{}">"#,etiqueta(EVENTOS,accion),e(consulta.unwrap_or_default())).unwrap();
    if accion == "triaje" { html.push_str(r#"<div class="hosp-form-grid">"#); }
    if let Some(perfil)=perfil { valoracion::dibujar(html,datos_previos.unwrap_or(guardado),perfil); }
    for (campo, titulo) in campos(accion) {
        if *campo == "examen_fisico" {
            examen_fisico::editor(html, guardado, estado);
            super::datos_008::editor(html, &guardado["campos"]);
            continue;
        }
        if *campo == "pa" {
            let presion = guardado["campos"]["pa"].as_str().and_then(|valor| valor.split_once('/'));
            let (sistolica, diastolica) = presion.unwrap_or_default();
            for (nombre, etiqueta, valor) in [
                ("pa_sistolica", "Presión sistólica (mmHg)", sistolica),
                ("pa_diastolica", "Presión diastólica (mmHg)", diastolica),
            ] {
                write!(html,r#"<label>{etiqueta}<input name="hosp_campos[{nombre}]" type="text" inputmode="numeric"
                    pattern="[0-9]{{1,3}}" maxlength="3" title="Escribe el valor con hasta tres dígitos." value="{}" data-emergencia-presion></label>"#,
                    e(valor.trim())).unwrap();
            }
            continue;
        }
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
        let formato = match *campo {
            "fc" | "fr" | "temp" | "spo2" => r#" inputmode="decimal""#,
            _ => "",
        };
        let titulo = match *campo {
            "antecedentes" => "Nota complementaria de antecedentes",
            "presuntivo" => "Observación diagnóstica presuntiva",
            "definitivo" => "Observación diagnóstica definitiva",
            _ => titulo,
        };
        write!(html,r#"<label>{titulo}<input name="hosp_campos[{campo}]" type="{tipo}" maxlength="2000" value="{}"{formato}{obligatorio}></label>"#,
            e(guardado["campos"][campo].as_str().unwrap_or_default())).unwrap();
    }
    if accion == "triaje" {
        html.push_str(r#"</div><fieldset class="hosp-triaje-grupo" data-hosp-glasgow><legend>Escala de Glasgow</legend>
            <div class="hosp-glasgow-estado"><output class="hosp-nivel-badge" data-hosp-glasgow-total aria-live="polite">Sin total</output>
            <span data-hosp-glasgow-componentes>E — · V — · M —</span></div><div class="hosp-form-grid">"#);
        for (clave, titulo, lista) in GLASGOW {
            selector(html, &format!("hosp_glasgow[{clave}]"), titulo, lista, &valor_formulario(&guardado["glasgow"][clave]));
        }
        html.push_str(r#"</div><div class="hosp-glasgow-rangos" aria-label="Rangos de puntuación">"#);
        for (desde,hasta,color) in RANGOS_GLASGOW {
            let rango = if desde == hasta { desde.to_string() } else { format!("{desde}–{hasta}") };
            write!(html,r#"<span class="hosp-nivel-badge" data-rango-desde="{desde}" data-rango-hasta="{hasta}" data-nivel="{color}">{rango} puntos</span>"#).unwrap();
        }
        html.push_str(r#"</div></fieldset><fieldset class="hosp-triaje-grupo"><legend>Clasificación registrada</legend><div class="hosp-form-grid">"#);
        let clasificacion = &guardado["clasificacion"];
        selector(html, "hosp_clasificacion[motivo]", "Motivo", MOTIVOS, &valor_formulario(&clasificacion["motivo"]));
        selector(html, "hosp_clasificacion[hallazgo]", "Hallazgo", HALLAZGOS, &valor_formulario(&clasificacion["hallazgo"]));
        selector(
            html,
            "hosp_clasificacion[recursos]",
            "Recursos previstos",
            RECURSOS,
            &valor_formulario(&clasificacion["recursos"]),
        );
        write!(html,r#"<label>Inicio de síntomas<input name="hosp_clasificacion[inicio]" maxlength="120" value="{}"></label>
            <label>Dolor de 0 a 10<input name="hosp_clasificacion[dolor]" type="number" min="0" max="10" value="{}"></label>
            <label>Justificación del cambio de prioridad<input name="hosp_clasificacion[justificacion]" maxlength="500" value="{}"></label></div></fieldset>"#,
            e(&valor_formulario(&clasificacion["inicio"])),e(&valor_formulario(&clasificacion["dolor"])),e(&valor_formulario(&clasificacion["justificacion"]))).unwrap();
        html.push_str(r#"<fieldset class="hosp-triaje-grupo"><legend>Prioridad registrada</legend><div class="hosp-niveles">"#);
        for (nivel,nombre) in NIVELES {
            let marcado = if borrador.and_then(|(_, _, n)| *n) == nivel.parse::<u8>().ok() && borrador.is_some() { " checked" } else { "" };
            write!(html,r#"<label><input type="radio" name="nivel" value="{nivel}" required{marcado}>
                <span class="hosp-nivel-badge" data-nivel="{nivel}">{nombre}</span></label>"#).unwrap();
        }
        html.push_str("</div></fieldset>");
    }
    let obligatorio = if accion == "evolucion" {
        " required"
    } else {
        ""
    };
    write!(html,r#"<label>Nota clínica<textarea name="hosp_detalle" maxlength="6000"{obligatorio}>{}</textarea></label>"#,
        e(guardado["nota"].as_str().unwrap_or_default())).unwrap();
    if automatico {
        write!(html,r#"<small class="amb-muted" role="status" data-emergencia-estado>{estado}</small>"#).unwrap();
    } else {
        html.push_str(r#"<button class="amb-btn hosp-btn-action" type="submit">Registrar evento</button>"#);
    }
    html.push_str("</form>");
    Ok(())
}
fn valor_formulario(dato: &Value) -> String {
    dato.as_u64().map(|n| n.to_string()).unwrap_or_else(|| dato.as_str().unwrap_or_default().into())
}

fn selector(html: &mut String, nombre: &str, titulo: &str, lista: &[(&str, &str)], valor: &str) {
    write!(
        html,
        r#"<label>{titulo}<select name="{nombre}"><option value="">Sin registrar</option>"#
    )
    .unwrap();
    for (clave, etiqueta) in lista {
        let marcado = if *clave == valor { " selected" } else { "" };
        write!(html,r#"<option value="{clave}"{marcado}>{etiqueta}</option>"#).unwrap();
    }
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
        let (mut contenido,nivel)=contenido(&datos,accion)?;
        let alergias = if accion=="valoracion" { valoracion::alergias(&datos)? } else { None };
        let automatico=sesion.json && matches!(accion,"triaje"|"valoracion") &&
            (datos["autoguardado"].as_bool()==Some(true) || entero(&datos["autoguardado"])==Some(1));
        if automatico { contenido["autoguardado"] = json!(true); }
        let actor=sesion.cuenta.usuario.id;
        let (registro,fase,nivel,revision_alergias)=transaccion_empresa(db,sesion.empresa,|db|{
            let ingreso=ingreso(db,sesion.empresa,id,true)?;
            if !ingreso.activo || ingreso.movimiento!=movimiento {return Err(Error::Campo("accion","El paciente ya no está en este ingreso de Emergencia."));}
            let (ultimo,fase,nivel_previo)=ultimo(db,movimiento)?;
            let nivel=if accion=="triaje"{nivel}else{nivel_previo};
            if accion=="valoracion" {
                if let Some(diagnosticos)=valoracion::diagnosticos(db,&datos)? { contenido["diagnosticos"]=diagnosticos; }
            }
            let revision_alergias=if let Some(alergias)=alergias.as_ref(){
                let persona=persona_estancia(db,sesion.empresa,id)?;
                let perfil=perfil::leer(db,cifrado,sesion.empresa,persona).map_err(|_|Error::Base)?;
                contenido["alergias"]=json!(alergias);
                if perfil.datos.get("alergias_hospitalarias").unwrap_or(&Value::Null)==&contenido["alergias"]
                    || (alergias.is_empty() && !perfil.datos.contains_key("alergias_hospitalarias")) {
                    Some(perfil.revision)
                } else {
                    let revision=entero(&datos["revision_alergias"])
                        .filter(|rev|*rev==perfil.revision)
                        .ok_or(Error::Campo("revision_alergias","Las alergias cambiaron. Recarga la ficha para revisar su estado."))?;
                    perfil::guardar_persona(db,cifrado,sesion.empresa,persona,actor,Some(revision),&[("alergias_hospitalarias",contenido["alergias"].clone())])
                        .map_err(|_|Error::Campo("revision_alergias","No se pudieron actualizar las alergias. Recarga la ficha para revisar los cambios."))?;
                    Some(revision+1)
                }
            } else { None };
            let previo:Option<(u64,String,String,Option<u8>,String)>=db.exec_first("SELECT id,tipo,fase,nivel,contenido FROM hosp_emergencia_eventos
                WHERE id_movimiento=? AND id_usuario=? AND clave=?",(movimiento,actor,&clave))?;
            if let Some((id,tipo,fase,previo,guardado))=previo{
                let guardado=cifrado.abrir(&guardado).map_err(|_|Error::Base)?;
                if automatico {
                    if tipo!=accion || id!=ultimo {return Err(Error::Campo("accion","Hay un registro posterior. Revisa la cronología."));}
                    if accion=="valoracion" {
                        for campo in ["antecedentes","diagnosticos","alergias","examen_areas"] {
                            if contenido.get(campo).is_none() && let Some(valor)=guardado.get(campo) {
                                contenido[campo]=valor.clone();
                            }
                        }
                    }
                    if guardado!=contenido || previo!=nivel {
                        if id!=anterior {return Err(Error::Campo("accion","La atención cambió. Recarga la ficha antes de guardar."));}
                        let sellado=cifrado.sellar_valor(&contenido).map_err(|_|Error::Base)?;
                        db.exec_drop("UPDATE hosp_emergencia_eventos SET contenido=?,nivel=? WHERE id=?",(sellado,nivel,id))?;
                    }
                } else if alergias.is_some() && guardado!=contenido {
                    return Err(Error::Campo("clave","Esta solicitud ya se guardó. Abre la valoración para continuar."));
                }
                return Ok((id,fase,if automatico{nivel}else{previo},revision_alergias));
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
            Ok((registro,fase,nivel,revision_alergias))
        })?;
        if sesion.json {
            let prioridad=prioridad(nivel);
            Ok(Json(json!({"registro":registro,"fase":etiqueta(FASES,&fase),"nivel":nivel,"prioridad":prioridad,"acciones":acciones(&fase),"revision_alergias":revision_alergias})).into_response())
        } else {
            let consulta = super::servicios::seleccion_segura(datos["consulta_estancia"].as_str())
                .filter(|clave| !clave.is_empty()).unwrap_or("ed-historial");
            let trabajo = if accion=="iniciar" { "ed-valoracion" } else { "" };
            Ok(Redirect::to(&format!("{RUTA_EMERGENCIA}?estancia={id}&trabajo={trabajo}&consulta={consulta}#panel-consulta")).into_response())
        }
    }).await
}

fn contenido(datos: &Value, accion: &str) -> Result<(Value, Option<u8>), Error> {
    let nota = texto_mayusculo(datos, "hosp_detalle", 6000)?;
    let areas = examen_fisico::seleccion(datos, accion)?;
    let campos_accion = campos(accion);
    let requeridos = |campo: &str| campos_accion.iter().any(|(clave, _)| *clave == campo);
    let mut valores = Map::new();
    if !datos["hosp_campos"].is_null() {
        let entradas = datos["hosp_campos"]
            .as_object()
            .ok_or(Error::Campo("hosp_campos", "Revisa los campos clínicos."))?;
        let presion = if accion == "triaje" {
            presion_separada(entradas)?
        } else {
            None
        };
        for (clave, dato) in entradas {
            if accion == "triaje" && matches!(clave.as_str(), "pa_sistolica" | "pa_diastolica") {
                continue;
            }
            let opcional = accion == "valoracion" && super::datos_008::contiene(clave);
            if !opcional && !requeridos(clave) {
                return Err(Error::Campo(
                    "hosp_campos",
                    "El campo no pertenece a este registro.",
                ));
            }
            if dato.is_null() {
                continue;
            }
            let limite = if clave == "examen_fisico" { examen_fisico::LIMITE } else { 2000 };
            let dato = dato
                .as_str()
                .map(str::trim)
                .filter(|v| v.chars().count() <= limite && !v.contains('\0'))
                .ok_or(Error::Campo("hosp_campos", "Revisa los campos clínicos."))?;
            if dato.is_empty() {
                continue;
            }
            if opcional { super::datos_008::validar(clave,dato)?; }
            valores.insert(
                clave.clone(),
                json!(if accion == "triaje" {
                    signo_vital(clave, dato)?
                } else {
                    dato.to_uppercase()
                }),
            );
        }
        if let Some(presion) = presion {
            if valores.get("pa").is_some_and(|valor| valor.as_str() != Some(presion.as_str())) {
                return Err(Error::Campo("hosp_campos[pa_sistolica]", "Revisa que los valores de presión arterial coincidan."));
            }
            valores.insert("pa".into(),json!(presion));
        }
    }
    let antecedentes=if accion=="valoracion" { valoracion::antecedentes(&datos["hosp_antecedentes"])? } else { Map::new() };
    let estructurado=areas.as_ref().is_some_and(|a| !a.is_empty()) || !antecedentes.is_empty() || ["hosp_lista_alergias","hosp_cie_presuntivo_lista","hosp_cie_definitivo_lista"].iter().any(|c|!datos[*c].is_null());
    if (accion == "evolucion" || (accion == "valoracion" && valores.is_empty() && !estructurado)) && nota.is_none() {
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
    if let Some(areas) = areas {
        contenido["examen_areas"] = json!(areas);
    }
    if accion=="valoracion" && !datos["hosp_antecedentes"].is_null() {
        contenido["antecedentes"]=if antecedentes.is_empty() {Value::Null} else {Value::Object(antecedentes)};
    }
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
        ("inicio", texto_mayusculo(eval, "inicio", 120)?),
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
        let justificacion = requerido_mayusculo(eval, "justificacion", 500)?;
        evaluacion.insert("justificacion".into(), json!(justificacion));
    }
    if !evaluacion.is_empty() || sugerido.is_some() {
        evaluacion.insert("sugerido".into(), json!(sugerido));
        contenido["clasificacion"] = Value::Object(evaluacion);
    }
    Ok((contenido, Some(nivel)))
}

fn signo_vital(campo: &str, dato: &str) -> Result<String, Error> {
    if campo == "pa" {
        if let Some((sistolica, diastolica)) = dato.split_once('/') {
            let partes = [sistolica.trim(), diastolica.trim()];
            if partes.iter().all(|v| valor_presion_valido(v)) {
                return Ok(partes.join("/"));
            }
        }
        return Err(Error::Campo("hosp_campos[pa]", "Escribe la presión arterial con los dos valores separados por una barra, por ejemplo 120/80."));
    }
    let error = match campo {
        "fc" => Some(("hosp_campos[fc]", "Escribe un número en la frecuencia cardíaca.")),
        "fr" => Some(("hosp_campos[fr]", "Escribe un número en la frecuencia respiratoria.")),
        "temp" => Some(("hosp_campos[temp]", "Escribe la temperatura como número, por ejemplo 36,6.")),
        "spo2" => Some(("hosp_campos[spo2]", "Escribe la saturación de oxígeno como número, sin el símbolo de porcentaje.")),
        _ => None,
    };
    if let Some((campo, mensaje)) = error {
        let normalizado = dato.replace(',', ".");
        if !normalizado.parse::<f64>().is_ok_and(f64::is_finite) {
            return Err(Error::Campo(campo, mensaje));
        }
        return Ok(normalizado);
    }
    if campo == "toma" && !super::servicios::fecha_hora_valida(dato) {
        return Err(Error::Campo("hosp_campos[toma]", "Selecciona una fecha y hora de toma válidas."));
    }
    Ok(dato.into())
}

fn valor_presion_valido(valor: &str) -> bool {
    (1..=3).contains(&valor.len()) && valor.bytes().all(|b| b.is_ascii_digit())
}

fn presion_separada(campos: &Map<String, Value>) -> Result<Option<String>, Error> {
    let leer = |clave: &str| match campos.get(clave) {
        None | Some(Value::Null) => Some(""),
        Some(valor) => valor.as_str().map(str::trim),
    };
    let sistolica = leer("pa_sistolica").ok_or(Error::Campo("hosp_campos[pa_sistolica]", "Escribe la presión sistólica con hasta tres dígitos."))?;
    let diastolica = leer("pa_diastolica").ok_or(Error::Campo("hosp_campos[pa_diastolica]", "Escribe la presión diastólica con hasta tres dígitos."))?;
    if sistolica.is_empty() && diastolica.is_empty() {
        return Ok(None);
    }
    if !valor_presion_valido(sistolica) {
        return Err(Error::Campo("hosp_campos[pa_sistolica]", "Completa la presión sistólica con hasta tres dígitos."));
    }
    if !valor_presion_valido(diastolica) {
        return Err(Error::Campo("hosp_campos[pa_diastolica]", "Completa la presión diastólica con hasta tres dígitos."));
    }
    Ok(Some(format!("{sistolica}/{diastolica}")))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn examen_fisico_conserva_seleccion_y_hallazgos_solo_en_su_valoracion() {
        let datos = json!({"hosp_examen": ["2S","9R","1R"], "hosp_campos": {
            "examen_fisico": "Estado piel - faneras: a & b\nEstado axilas - mamas:\nNota libre"
        }});
        let (registro, _) = contenido(&datos, "valoracion").unwrap();
        assert_eq!(registro["examen_areas"], json!(["1R","9R","2S"]));
        let mut html = String::new();
        let borrador = ("clave".to_string(), registro.clone(), None);
        formulario(&mut html, 1, 2, 3, "valoracion", None, Some(&borrador), None, None).unwrap();
        assert_eq!(html.matches(r#"name="hosp_examen[]""#).count(), 25);
        assert_eq!(html.matches(" checked>").count(), 3);
        assert!(html.contains("3 / 25") && html.contains("ESTADO PIEL - FANERAS: A &amp; B"));
        assert_eq!(examen_fisico::hallazgos(&registro), "ESTADO PIEL - FANERAS: A & B\nNOTA LIBRE");
        let mut nuevo = String::new();
        formulario(&mut nuevo, 1, 2, 3, "valoracion", None, None, None, Some(&registro)).unwrap();
        assert!(nuevo.contains("0 / 25") && !nuevo.contains("NOTA LIBRE"));
        for lista in [json!(["1R","1R"]), json!(["16R"]), json!(["11S"]), json!([1]), json!("1R")] {
            assert!(contenido(&json!({"hosp_examen":lista, "hosp_detalle":"nota"}), "valoracion").is_err());
        }
        assert!(contenido(&json!({"hosp_examen":["1R"], "hosp_detalle":"nota"}), "evolucion").is_err());
        let (limpio, _) = contenido(&json!({"hosp_examen_presente":"1", "hosp_detalle":"nota"}), "valoracion").unwrap();
        assert_eq!(limpio["examen_areas"], json!([]));
    }

    #[test]
    fn datos_adicionales_008_solo_de_valoracion_y_sin_inferir_selecciones() {
        let datos = json!({"hosp_campos":{"llegada":"AMBULANCIA","condicion":"ESTABLE",
            "evento_fecha":"2026-12-17T10:25","accidente":"CAÍDA","peso":"75,2","trauma":"Ejemplo","gestas":"0"}});
        let (registro,_) = contenido(&datos,"valoracion").unwrap();
        assert_eq!(registro["campos"]["gestas"],"0");
        assert!(registro["campos"]["sangrado"].is_null());
        assert!(contenido(&datos,"triaje").is_err());
        for (k,v) in [("peso","abc"),("evento_fecha","2026-12-17T45:25"),("condicion","OTRO"),("gestas","-1")] {
            assert!(contenido(&json!({"hosp_campos":{(k):v}}),"valoracion").is_err());
        }
        let mut html=String::new();
        super::super::datos_008::editor(&mut html,&registro["campos"]);
        assert!(html.contains(r#"value="CAÍDA" selected"#) && html.contains(">EJEMPLO</textarea>"));
    }

    #[test]
    fn valoracion_conserva_detalles_y_ofrece_un_campo_por_opcion() {
        let datos = json!({"hosp_antecedentes": {
            "patologicos": "Asma bronquial: desde 2010\nNota libre",
            "familiares": "Diabetes mellitus: madre & padre"
        }});
        let (registro, _) = contenido(&datos, "valoracion").unwrap();
        assert_eq!(registro["antecedentes"]["patologicos"], "ASMA BRONQUIAL: DESDE 2010\nNOTA LIBRE");
        let mut html = String::new();
        valoracion::dibujar(&mut html, &registro, &perfil::Perfil::default());
        assert!(html.contains("DIABETES MELLITUS: MADRE &amp; PADRE"));
        assert!(html.contains("hosp_antecedentes[habitos]"));
        assert_eq!(html.matches("data-ed-catalogo").count(), valoracion::CATEGORIAS.len());
        assert!(html.contains("data-ed-exigido"));
        assert_eq!(html.matches("data-ed-opcion").count(), html.matches("data-ed-detalle").count());
    }

    #[test]
    fn triaje_normaliza_los_signos_del_formulario_web() {
        let datos = json!({"nivel":"3", "hosp_campos":{
            "pa":"115 / 70", "fc":"69", "fr":"20", "temp":"36,6", "spo2":"98", "toma":"2026-12-09T04:31"
        }});
        let (registro, nivel) = contenido(&datos, "triaje").unwrap();
        assert_eq!(nivel, Some(3));
        assert_eq!(registro["campos"]["pa"], "115/70");
        assert_eq!(registro["campos"]["temp"], "36.6");
        assert_eq!(registro["campos"]["toma"], "2026-12-09T04:31");
    }

    #[test]
    fn triaje_identifica_el_campo_en_cada_error_de_formato() {
        for (clave, valor, campo) in [
            ("pa", "115", "hosp_campos[pa]"),
            ("temp", "36,,6", "hosp_campos[temp]"),
            ("spo2", "98%", "hosp_campos[spo2]"),
            ("toma", "2026-12-09T25:31", "hosp_campos[toma]"),
        ] {
            let datos = json!({"nivel":"3", "hosp_campos":{(clave):valor}});
            assert!(matches!(contenido(&datos, "triaje"), Err(Error::Campo(esperado, _)) if esperado == campo));
        }
    }

    #[test]
    fn triaje_guarda_la_presion_en_dos_cuadros_con_el_formato_historico() {
        let datos = json!({"nivel":"3","hosp_campos":{"pa_sistolica":"115","pa_diastolica":"70"}});
        let (registro, _) = contenido(&datos, "triaje").unwrap();
        assert_eq!(registro["campos"],json!({"pa":"115/70"}));

        let mut incompleto = datos;
        incompleto["hosp_campos"]["pa_diastolica"] = json!("");
        assert!(matches!(contenido(&incompleto,"triaje"),Err(Error::Campo("hosp_campos[pa_diastolica]",_))));
    }

    #[test]
    fn consulta_de_triaje_conserva_la_presion_historica_sin_inventar_valores() {
        let mut html = String::new();
        registro_evento(&mut html, "triaje", None, "Profesional", "2026-12-09 10:30:00",
            &json!({"campos":{"pa":"115", "fc":""}, "nota":"Observación <prueba>"}));
        assert!(html.contains("<dt>Presión arterial</dt><dd>115 <span>mmHg</span>"));
        assert!(!html.contains("Presión diastólica"));
        assert!(!html.contains("Frecuencia cardíaca"));
        assert!(html.contains("09/12/2026 10:30"));
        assert!(html.contains("Observación &lt;prueba&gt;"));
    }
}
