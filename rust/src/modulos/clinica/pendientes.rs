use std::fmt::Write;

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use mysql::{Params, Value};
use serde_json::json;

use super::{
    hospital::{self, cerrar, exigir, id_ruta, inicio, requerido},
    listado, servicios,
};
use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error, Sesion},
        contabilidad::transaccion_empresa,
        panel::infraestructura::existe,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

pub(super) const RUTA: &str = "/hospital/pendientes";
pub(super) const AREAS: &[&str] = &["laboratorio", "imagenes", "procedimientos"];
pub(super) const CRITICO: &str = "informe_critico";
pub(super) const REVISADO: &str = "informe_revisado";
const HOSPITAL: &str = "hospitalizacion.index";
const FICHA: &str = "hospitalizacion.ficha";
const POR_PAGINA: usize = 25;

pub(super) fn rutas() -> Router<Estado> {
    Router::new().route(RUTA, get(bandeja)).route(
        "/hospital/servicios/{area}/solicitudes/{orden}/revision",
        post(revisar),
    )
}

pub(super) fn puede_revisar(s: &Sesion, area: &str) -> bool {
    AREAS.contains(&area)
        && s.cuenta.permiso(FICHA, "leer")
        && s.cuenta.permiso(&servicios::permiso(area), "leer")
        && s.cuenta
            .permiso(&servicios::permiso("ordenes"), "actualizar")
}

async fn revisar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((area, orden)): Path<(String, String)>,
    request: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(HOSPITAL),true,move |db,s| {
        if !AREAS.contains(&area.as_str()) { return Err(Error::Estado(StatusCode::NOT_FOUND)); }
        if !puede_revisar(&s,&area) { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        let id = id_ruta(&orden)?;
        let seguimiento = requerido(&datos,"seguimiento",2000)?;
        let cifrado = cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico para registrar la revisión."))?;
        transaccion_empresa(db,s.empresa,|db| {
            let estado: String = db.exec_first("SELECT s.estado FROM hosp_solicitudes s JOIN hosp_estancias h ON h.id=s.id_estancia
                WHERE h.id_empresa=? AND s.area=? AND s.id=? FOR UPDATE",(s.empresa,&area,id))?
                .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let informe: Option<(u64,String)> = db.exec_first("SELECT id,detalle FROM hosp_solicitud_eventos
                WHERE id_solicitud=? AND estado='completada' AND detalle IS NOT NULL ORDER BY id DESC LIMIT 1",(id,))?;
            let Some((id_informe, informe)) = informe.filter(|_| estado=="completada") else {
                return Err(Error::Conflicto("La orden todavía no tiene un informe publicado."));
            };
            if servicios::abrir_informe(cifrado,&informe).is_none() {
                return Err(Error::Conflicto("El informe no se pudo consultar. Revisa el documento antes de confirmar."));
            }
            let previa: Option<(u64,String)> = db.exec_first("SELECT id_usuario,detalle FROM hosp_solicitud_eventos
                WHERE id_solicitud=? AND estado=? ORDER BY id DESC LIMIT 1",(id,REVISADO))?;
            let revision = json!({"id_informe":id_informe,"seguimiento":seguimiento});
            let actor = s.cuenta.usuario.id;
            if let Some((autor,carga)) = previa {
                if autor==actor && cifrado.abrir(&carga).ok().as_ref()==Some(&revision) { return Ok(()); }
                return Err(Error::Conflicto("El informe ya tiene una revisión registrada en el historial."));
            }
            let sellado = cifrado.sellar_valor(&revision).map_err(|_|Error::Base)?;
            servicios::evento(db,id,actor,REVISADO,Some(&sellado))
        })?;
        if s.json {
            return Ok(Json(json!({"message":"Revisión clínica registrada.","data":{"id":id}})).into_response());
        }
        Ok(Redirect::to(&servicios::ficha(&area,id)).into_response())
    }).await
}

#[derive(Clone, Copy, PartialEq)]
enum Tarea {
    Informes,
    Medicacion,
    Traslados,
}

impl Tarea {
    fn datos(self) -> (&'static str, &'static str) {
        match self {
            Self::Informes => ("informes", "Resultados por revisar"),
            Self::Medicacion => ("medicacion", "Dosis pendientes"),
            Self::Traslados => ("traslados", "Recepciones de traslado"),
        }
    }
}

struct Fila {
    paciente: String,
    unidad: String,
    actividad: String,
    marca: String,
    fecha: String,
    url: String,
    accion: &'static str,
}

async fn bandeja(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(HOSPITAL),false,move |db,s| {
        exigir(&s,FICHA,"leer")?;
        let areas: Vec<&str> = AREAS.iter().copied().filter(|area| s.cuenta.permiso(&servicios::permiso(area),"leer")).collect();
        let medicacion = s.cuenta.permiso(&servicios::permiso("enfermeria"),"leer");
        let recepcion = s.cuenta.permiso(hospital::RECEPCION,"leer");
        let unidades: Vec<&str> = hospital::UNIDADES.iter().map(|(unidad,_)| *unidad)
            .filter(|unidad| recepcion || s.cuenta.permiso(&servicios::permiso(unidad),"actualizar")).collect();
        let tareas: Vec<Tarea> = [(Tarea::Informes,!areas.is_empty()), (Tarea::Medicacion,medicacion), (Tarea::Traslados,!unidades.is_empty())]
            .into_iter().filter_map(|(tarea,visible)| visible.then_some(tarea)).collect();
        let seleccion = filtros.get("tarea").map(String::as_str);
        let tarea = tareas.iter().copied().find(|t| Some(t.datos().0)==seleccion).or_else(|| tareas.first().copied());
        let mut html = inicio(&s,"Pendientes clínicos","/hospital","Volver a Hospitalización");
        let Some(tarea) = tarea else {
            listado::vacio(&mut html,"No hay bandejas de trabajo habilitadas para tu perfil.","clipboard2-plus");
            return Ok(cerrar("Pendientes clínicos",html));
        };
        let pagina = filtros.get("pagina").and_then(|valor| valor.parse::<usize>().ok()).unwrap_or(1).clamp(1,10000);
        let salto = ((pagina-1)*POR_PAGINA) as u64;
        let filas = match tarea {
            Tarea::Informes => informes(db,s.empresa,&areas,salto,cifrado.as_deref())?,
            Tarea::Medicacion => dosis(db,s.empresa,salto,cifrado.as_deref())?,
            Tarea::Traslados => traslados(db,s.empresa,&unidades,salto)?,
        };
        html.push_str(r#"<section class="amb-panel"><div class="amb-panel-head"><h2>Pendientes de la empresa</h2></div><div class="hosp-panel-contenido">
            <nav class="hosp-filtro-resultados" aria-label="Tipo de pendiente">"#);
        for opcion in tareas {
            let (clave,titulo) = opcion.datos();
            let actual = if opcion==tarea { r#" aria-current="page""# } else { "" };
            write!(html,r#"<a class="amb-btn" href="{RUTA}?tarea={clave}"{actual}>{titulo}</a>"#).unwrap();
        }
        html.push_str("</nav>");
        if tarea==Tarea::Medicacion {
            html.push_str("<p>Dosis vencidas y programadas para las próximas cuatro horas. Incluye las que esperan dispensación.</p>");
        }
        if filas.is_empty() {
            listado::vacio(&mut html,"Sin pendientes en esta bandeja.","clipboard2-plus");
        } else {
            html.push_str(r#"<div class="amb-table-wrap"><table class="amb-table">
                <thead><tr><th>Paciente</th><th>Unidad o destino</th><th>Actividad</th><th>Estado</th><th>Fecha y hora</th><th>Acción</th></tr></thead><tbody>"#);
            for f in filas.iter().take(POR_PAGINA) {
                write!(html,r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td><a class="amb-btn amb-small" href="{}">{}</a></td></tr>"#,
                    e(&f.paciente),e(&f.unidad),e(&f.actividad),e(&f.marca),listado::fecha_visible(&f.fecha),e(&f.url),f.accion).unwrap();
            }
            html.push_str("</tbody></table></div>");
        }
        let (clave,_) = tarea.datos();
        for (visible,pagina,texto) in [(pagina>1,pagina-1,"Anterior"),(filas.len()>POR_PAGINA,pagina+1,"Siguiente")] {
            if visible { write!(html,r#"<a class="amb-btn amb-small" href="{RUTA}?tarea={clave}&amp;pagina={pagina}">{texto}</a>"#).unwrap(); }
        }
        html.push_str("</div></section>");
        Ok(cerrar("Pendientes clínicos",html))
    }).await
}

fn informes(
    db: &mut Conexion,
    empresa: u64,
    areas: &[&str],
    salto: u64,
    cifrado: Option<&super::cifrado::CifradoClinico>,
) -> Result<Vec<Fila>, Error> {
    let marcas = vec!["?"; areas.len()].join(",");
    let fecha = db.sql("DATE_FORMAT(DATE_SUB(e.created_at, INTERVAL 5 HOUR), '%Y-%m-%d %H:%i')",
        "to_char(e.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD HH24:MI')");
    let mut parametros: Vec<Value> = vec![empresa.into()];
    parametros.extend(areas.iter().map(|area| Value::from(*area)));
    parametros.push(salto.into());
    let filas: Vec<(u64,String,String,String,String,String,bool)> = db.exec(format!(
        "SELECT s.id,s.area,s.contenido,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),h.unidad,{fecha},
            EXISTS(SELECT 1 FROM hosp_solicitud_eventos c WHERE c.id_solicitud=s.id AND c.estado='{CRITICO}') AS critico
         FROM hosp_solicitudes s JOIN hosp_estancias h ON h.id=s.id_estancia JOIN personas p ON p.id=h.id_persona
         JOIN hosp_solicitud_eventos e ON e.id=(SELECT MAX(v.id) FROM hosp_solicitud_eventos v
                WHERE v.id_solicitud=s.id AND v.estado='completada' AND v.detalle IS NOT NULL)
         WHERE h.id_empresa=? AND s.estado='completada' AND s.area IN ({marcas})
           AND NOT EXISTS(SELECT 1 FROM hosp_solicitud_eventos r WHERE r.id_solicitud=s.id AND r.estado='{REVISADO}' AND r.id>e.id)
         ORDER BY critico DESC,e.created_at,s.id LIMIT 26 OFFSET ?"),Params::Positional(parametros))?;
    Ok(filas
        .into_iter()
        .map(|(id, area, carga, paciente, unidad, fecha, critico)| {
            let titulo = cifrado
                .and_then(|c| c.abrir(&carga).ok())
                .unwrap_or_default();
            Fila {
                paciente,
                unidad: hospital::nombre_unidad(&unidad).into(),
                fecha,
                actividad: format!(
                    "{} · {}",
                    super::vista::ficha_listado(&area).0,
                    titulo["titulo"].as_str().unwrap_or("Informe publicado")
                ),
                marca: if critico {
                    "Crítico · por revisar"
                } else {
                    "Por revisar"
                }
                .into(),
                url: servicios::ficha(&area, id),
                accion: "Ver informe",
            }
        })
        .collect())
}

fn dosis(
    db: &mut Conexion,
    empresa: u64,
    salto: u64,
    cifrado: Option<&super::cifrado::CifradoClinico>,
) -> Result<Vec<Fila>, Error> {
    if !existe(db, "hosp_dosis_programadas", None)? {
        return Ok(Vec::new());
    }
    let ahora = db.sql(
        "UTC_TIMESTAMP() - INTERVAL 5 HOUR",
        "CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil'",
    );
    let horizonte = db.sql(
        "UTC_TIMESTAMP() - INTERVAL 1 HOUR",
        "(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil') + INTERVAL '4 hours'",
    );
    let filas: Vec<(u64,u64,String,String,String,String,String,bool)> = db.exec(format!(
        "SELECT d.id,h.id,s.contenido,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),h.unidad,s.estado,
            CONCAT_WS('',d.programada_para),d.programada_para < ({ahora})
         FROM hosp_dosis_programadas d JOIN hosp_solicitudes s ON s.id=d.id_solicitud
         JOIN hosp_estancias h ON h.id=s.id_estancia JOIN personas p ON p.id=h.id_persona
         WHERE h.id_empresa=? AND h.egreso_at IS NULL AND s.area='farmacia' AND s.estado<>'cancelada'
           AND d.estado='programada' AND d.programada_para<=({horizonte})
         ORDER BY d.programada_para,d.id LIMIT 26 OFFSET ?"),(empresa,salto))?;
    Ok(filas.into_iter().map(|(id,estancia,carga,paciente,unidad,estado,fecha,vencida)| {
        let titulo = cifrado.and_then(|c|c.abrir(&carga).ok()).unwrap_or_default();
        let estado_dosis = if vencida { "Hora programada superada" } else { "Programada" };
        let marca = if estado=="completada" { estado_dosis.into() } else { format!("{estado_dosis} · espera dispensación") };
        Fila { paciente, unidad:hospital::nombre_unidad(&unidad).into(), fecha, marca,
            actividad:titulo["titulo"].as_str().unwrap_or("Dosis programada").to_owned(),
            url:format!("/hospital/servicios/enfermeria?estancia={estancia}&consulta=enfermeria&dosis={id}#dosis-{id}"),
            accion:"Abrir medicación" }
    }).collect())
}

fn traslados(
    db: &mut Conexion,
    empresa: u64,
    unidades: &[&str],
    salto: u64,
) -> Result<Vec<Fila>, Error> {
    if !existe(db, "hosp_entregas_traslado", None)? {
        return Ok(Vec::new());
    }
    let marcas = vec!["?"; unidades.len()].join(",");
    let fecha = db.sql("DATE_FORMAT(DATE_SUB(m.created_at, INTERVAL 5 HOUR), '%Y-%m-%d %H:%i')",
        "to_char(m.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD HH24:MI')");
    let mut parametros: Vec<Value> = vec![empresa.into()];
    parametros.extend(unidades.iter().map(|unidad| Value::from(*unidad)));
    parametros.push(salto.into());
    let filas: Vec<(u64,String,String,String,String)> = db.exec(format!(
        "SELECT h.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),m.unidad,t.unidad_origen,{fecha}
         FROM hosp_entregas_traslado t JOIN hosp_movimientos m ON m.id=t.id_movimiento
         JOIN hosp_estancias h ON h.id=m.id_estancia JOIN personas p ON p.id=h.id_persona
         WHERE h.id_empresa=? AND h.egreso_at IS NULL AND h.unidad=m.unidad AND m.unidad IN ({marcas}) AND t.id_receptor IS NULL
         ORDER BY m.created_at,m.id LIMIT 26 OFFSET ?"),Params::Positional(parametros))?;
    Ok(filas
        .into_iter()
        .map(|(id, paciente, unidad, origen, fecha)| Fila {
            paciente,
            unidad: hospital::nombre_unidad(&unidad).into(),
            fecha,
            marca: "Recepción pendiente".into(),
            actividad: format!("Traslado desde {}", hospital::nombre_unidad(&origen)),
            url: format!("/hospital/estancias/{id}?consulta=traslado#panel-consulta"),
            accion: "Ver entrega",
        })
        .collect())
}
