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
        panel::infraestructura::{Cuenta, existe},
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

#[path = "seguimiento_informes.rs"]
pub(super) mod seguimiento;
#[path = "comunicacion_informes.rs"]
pub(super) mod comunicacion;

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
        .route("/hospital/pendientes/responsables/{area}", get(seguimiento::responsables))
        .route("/hospital/servicios/{area}/solicitudes/{orden}/asignacion", post(seguimiento::asignar))
        .route("/hospital/servicios/{area}/solicitudes/{orden}/recepcion", post(seguimiento::recibir))
        .route("/hospital/servicios/{area}/solicitudes/{orden}/comunicacion",
            post(comunicacion::guardar).layer(axum::extract::DefaultBodyLimit::max(32 * 1024)))
}

pub(super) fn puede_revisar(s: &Sesion, area: &str) -> bool {
    puede_revisar_cuenta(&s.cuenta,area)
}

fn puede_revisar_cuenta(cuenta: &Cuenta, area: &str) -> bool {
    AREAS.contains(&area)
        && cuenta.permiso(FICHA, "leer")
        && cuenta.permiso(&servicios::permiso(area), "leer")
        && cuenta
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
                WHERE id_solicitud=? AND estado=? AND id>? ORDER BY id DESC LIMIT 1",(id,REVISADO,id_informe))?;
            let revision = json!({"id_informe":id_informe,"seguimiento":seguimiento});
            let actor = s.cuenta.usuario.id;
            if let Some((autor,carga)) = previa {
                if autor==actor && cifrado.abrir(&carga).ok().as_ref()==Some(&revision) { return Ok(()); }
                return Err(Error::Conflicto("El informe ya tiene una revisión registrada en el historial."));
            }
            seguimiento::validar_recepcion(db,id_informe,actor)?;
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
    Comunicacion,
    Medicacion,
    Traslados,
}

impl Tarea {
    fn datos(self) -> (&'static str, &'static str) {
        match self {
            Self::Informes => ("informes", "Resultados por revisar"),
            Self::Comunicacion => ("comunicacion", "Resultados por comunicar"),
            Self::Medicacion => ("medicacion", "Dosis pendientes"),
            Self::Traslados => ("traslados", "Recepciones de traslado"),
        }
    }
}

struct Fila {
    paciente: String,
    filiacion: u8,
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
        let tareas: Vec<Tarea> = [(Tarea::Informes,!areas.is_empty()), (Tarea::Comunicacion,!areas.is_empty()),
            (Tarea::Medicacion,medicacion), (Tarea::Traslados,!unidades.is_empty())]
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
        let con_asignaciones = tarea==Tarea::Informes && existe(db,seguimiento::TABLA,None)?;
        let plazos_contacto = tarea==Tarea::Comunicacion && comunicacion::admite_plazos(db)?;
        let solo_mios = (con_asignaciones || tarea==Tarea::Comunicacion) && filtros.get("mis").is_some_and(|v|v=="1");
        let solo_vencidos = plazos_contacto && filtros.get("vencidas").is_some_and(|v|v=="1");
        let responsable = solo_mios.then_some(s.cuenta.usuario.id);
        let filas = match tarea {
            Tarea::Informes => informes(db,s.empresa,&areas,salto,cifrado.as_deref(),con_asignaciones,responsable)?,
            Tarea::Comunicacion => comunicacion::pendientes(db,s.empresa,&areas,salto,cifrado.as_deref(),
                comunicacion::Filtros { responsable, vencidos:solo_vencidos, plazos:plazos_contacto })?,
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
        if con_asignaciones {
            html.push_str(r#"<nav class="hosp-filtro-resultados" aria-label="Asignaciones de resultados">"#);
            for (mios,url,titulo) in [(false,"?tarea=informes","Todos los informes"),(true,"?tarea=informes&amp;mis=1","Mis revisiones")] {
                let actual=if solo_mios==mios {r#" aria-current="page""#} else {""};
                write!(html,r#"<a class="amb-btn amb-small" href="{RUTA}{url}"{actual}>{titulo}</a>"#).unwrap();
            }
            html.push_str("</nav>");
        }
        if tarea==Tarea::Comunicacion {
            html.push_str(r#"<nav class="hosp-filtro-resultados" aria-label="Filtrar comunicaciones">"#);
            for (mias,vencidas,titulo) in [(false,false,"Todas"),(true,false,"Mis comunicaciones"),
                (false,true,"Vencidas"),(true,true,"Mis vencidas")] {
                if vencidas && !plazos_contacto { continue; }
                let actual = if mias==solo_mios && vencidas==solo_vencidos {r#" aria-current="page""#} else {""};
                let propias = if mias {"&amp;mis=1"} else {""};
                let fuera_plazo = if vencidas {"&amp;vencidas=1"} else {""};
                write!(html,r#"<a class="amb-btn amb-small" href="{RUTA}?tarea=comunicacion{propias}{fuera_plazo}"{actual}>{titulo}</a>"#).unwrap();
            }
            html.push_str("</nav>");
        }
        if tarea==Tarea::Medicacion {
            html.push_str("<p>Dosis vencidas y programadas para las próximas cuatro horas. Incluye las que esperan dispensación.</p>");
        }
        if filas.is_empty() {
            listado::vacio(&mut html,"Sin pendientes en esta bandeja.","clipboard2-plus");
        } else {
            let fecha = if con_asignaciones {"Publicación o plazo (Guayaquil)"}
                else if plazos_contacto {"Próximo contacto o revisión (Guayaquil)"}
                else if tarea==Tarea::Comunicacion {"Revisión (Guayaquil)"} else {"Fecha y hora"};
            write!(html,r#"<div class="amb-table-wrap"><table class="amb-table">
                <thead><tr><th>Paciente</th><th>Unidad o destino</th><th>Actividad</th><th>Estado</th><th>{fecha}</th><th>Acción</th></tr></thead><tbody>"#).unwrap();
            for f in filas.iter().take(POR_PAGINA) {
                let aviso = super::filiacion::aviso(Some(f.filiacion),true);
                write!(html,r#"<tr><td>{}{aviso}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td><a class="amb-btn amb-small" href="{}">{}</a></td></tr>"#,
                    e(&f.paciente),e(&f.unidad),e(&f.actividad),e(&f.marca),listado::fecha_visible(&f.fecha),e(&f.url),f.accion).unwrap();
            }
            html.push_str("</tbody></table></div>");
        }
        let (clave,_) = tarea.datos();
        let filtro = if solo_mios {"&amp;mis=1"} else {""};
        let vencidas = if solo_vencidos {"&amp;vencidas=1"} else {""};
        for (visible,pagina,texto) in [(pagina>1,pagina-1,"Anterior"),(filas.len()>POR_PAGINA,pagina+1,"Siguiente")] {
            if visible { write!(html,r#"<a class="amb-btn amb-small" href="{RUTA}?tarea={clave}{filtro}{vencidas}&amp;pagina={pagina}">{texto}</a>"#).unwrap(); }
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
    con_asignaciones: bool,
    responsable: Option<u64>,
) -> Result<Vec<Fila>, Error> {
    let marcas = vec!["?"; areas.len()].join(",");
    let fecha = db.sql("DATE_FORMAT(DATE_SUB(e.created_at, INTERVAL 5 HOUR), '%Y-%m-%d %H:%i')",
        "to_char(e.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD HH24:MI')");
    let mut parametros: Vec<Value> = vec![empresa.into()];
    parametros.extend(areas.iter().map(|area| Value::from(*area)));
    let ahora=crate::modulos::configuracion::persistencia::marca(db);
    let extra=if con_asignaciones {
        let plazo=seguimiento::plazo_local(db);
        format!("titular.name,respaldo.name,{plazo},CASE WHEN f.vence_at<={ahora} THEN 2
            WHEN f.id_receptor IS NOT NULL THEN 1 ELSE 0 END AS estado_seguimiento")
    } else {"NULL,NULL,NULL,0".into()};
    let asignaciones=if con_asignaciones {"LEFT JOIN hosp_seguimiento_informes f ON f.id_informe=e.id
        LEFT JOIN users titular ON titular.id=f.id_responsable LEFT JOIN users respaldo ON respaldo.id=f.id_respaldo"} else {""};
    let propias=if let Some(usuario)=responsable {
        parametros.extend([usuario.into(),usuario.into()]);
        format!("AND (f.id_responsable=? OR (f.id_respaldo=? AND f.vence_at<={ahora}))")
    } else {String::new()};
    let orden=if con_asignaciones {format!("critico DESC, CASE WHEN f.vence_at<={ahora} THEN 0 ELSE 1 END,
        CASE WHEN f.id_informe IS NULL THEN 0 ELSE 1 END, f.vence_at, e.created_at,s.id")}
        else {"critico DESC,e.created_at,s.id".into()};
    parametros.push(salto.into());
    let filiacion = super::filiacion::faltantes_sql();
    type FilaInforme=(u64,String,String,String,String,String,bool,Option<String>,Option<String>,Option<String>,u8,u8);
    let filas: Vec<FilaInforme> = db.exec(format!(
        "SELECT s.id,s.area,s.contenido,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),h.unidad,{fecha},
            EXISTS(SELECT 1 FROM hosp_solicitud_eventos c WHERE c.id_solicitud=s.id AND c.estado='{CRITICO}' AND c.id>e.id) AS critico,{extra},{filiacion}
         FROM hosp_solicitudes s JOIN hosp_estancias h ON h.id=s.id_estancia JOIN personas p ON p.id=h.id_persona
         JOIN hosp_solicitud_eventos e ON e.id=(SELECT MAX(v.id) FROM hosp_solicitud_eventos v
                WHERE v.id_solicitud=s.id AND v.estado='completada' AND v.detalle IS NOT NULL)
         {asignaciones}
         WHERE h.id_empresa=? AND s.estado='completada' AND s.area IN ({marcas})
           AND NOT EXISTS(SELECT 1 FROM hosp_solicitud_eventos r WHERE r.id_solicitud=s.id AND r.estado='{REVISADO}' AND r.id>e.id)
           {propias}
         ORDER BY {orden} LIMIT 26 OFFSET ?"),Params::Positional(parametros))?;
    Ok(filas
        .into_iter()
        .map(|(id, area, carga, paciente, unidad, fecha, critico, titular, respaldo, plazo, estado_seguimiento, filiacion)| {
            let titulo = cifrado
                .and_then(|c| c.abrir(&carga).ok())
                .unwrap_or_default();
            Fila {
                paciente,
                filiacion,
                unidad: hospital::nombre_unidad(&unidad).into(),
                fecha: plazo.unwrap_or(fecha),
                actividad: format!(
                    "{} · {}",
                    super::vista::ficha_listado(&area).0,
                    titulo["titulo"].as_str().unwrap_or("Informe publicado")
                ),
                marca: match (critico,titular,respaldo) {
                    (true,Some(titular),Some(respaldo)) if estado_seguimiento==2=>format!("Crítico · plazo vencido · respaldo: {respaldo} · responsable: {titular}"),
                    (true,Some(titular),_)=>format!("Crítico · {} · responsable: {titular}",if estado_seguimiento==1 {"recibido"} else {"por recibir"}),
                    (true,None,_) if con_asignaciones=>"Crítico · sin asignar".into(),
                    (true,_,_)=>"Crítico · por revisar".into(),
                    _=>"Por revisar".into(),
                },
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
    let filiacion = super::filiacion::faltantes_sql();
    let filas: Vec<(u64,u64,String,String,String,String,String,bool,u8)> = db.exec(format!(
        "SELECT d.id,h.id,s.contenido,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),h.unidad,s.estado,
            CONCAT_WS('',d.programada_para),d.programada_para < ({ahora}),{filiacion}
         FROM hosp_dosis_programadas d JOIN hosp_solicitudes s ON s.id=d.id_solicitud
         JOIN hosp_estancias h ON h.id=s.id_estancia JOIN personas p ON p.id=h.id_persona
         WHERE h.id_empresa=? AND h.egreso_at IS NULL AND s.area='farmacia' AND s.estado<>'cancelada'
           AND d.estado='programada' AND d.programada_para<=({horizonte})
         ORDER BY d.programada_para,d.id LIMIT 26 OFFSET ?"),(empresa,salto))?;
    Ok(filas.into_iter().map(|(id,estancia,carga,paciente,unidad,estado,fecha,vencida,filiacion)| {
        let titulo = cifrado.and_then(|c|c.abrir(&carga).ok()).unwrap_or_default();
        let estado_dosis = if vencida { "Hora programada superada" } else { "Programada" };
        let marca = if estado=="completada" { estado_dosis.into() } else { format!("{estado_dosis} · espera dispensación") };
        Fila { paciente, filiacion, unidad:hospital::nombre_unidad(&unidad).into(), fecha, marca,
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
    let filiacion = super::filiacion::faltantes_sql();
    let filas: Vec<(u64,String,String,String,String,u8)> = db.exec(format!(
        "SELECT h.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),m.unidad,t.unidad_origen,{fecha},{filiacion}
         FROM hosp_entregas_traslado t JOIN hosp_movimientos m ON m.id=t.id_movimiento
         JOIN hosp_estancias h ON h.id=m.id_estancia JOIN personas p ON p.id=h.id_persona
         WHERE h.id_empresa=? AND h.egreso_at IS NULL AND h.unidad=m.unidad AND m.unidad IN ({marcas}) AND t.id_receptor IS NULL
         ORDER BY m.created_at,m.id LIMIT 26 OFFSET ?"),Params::Positional(parametros))?;
    Ok(filas
        .into_iter()
        .map(|(id, paciente, unidad, origen, fecha, filiacion)| Fila {
            paciente,
            filiacion,
            unidad: hospital::nombre_unidad(&unidad).into(),
            fecha,
            marca: "Recepción pendiente".into(),
            actividad: format!("Traslado desde {}", hospital::nombre_unidad(&origen)),
            url: format!("/hospital/estancias/{id}?consulta=traslado#panel-consulta"),
            accion: "Ver entrega",
        })
        .collect())
}
