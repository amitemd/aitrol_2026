use super::{
    cifrado::CifradoClinico,
    consulta::uuid_valido,
    hospital::{exigir, requerido, texto},
};
use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error, Sesion},
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{collections::HashMap, fmt::Write};

const BASE: &str = "/hospital/servicios/cirugia";
const AGENDA: &str = "/hospital/servicios/cirugia?vista=agenda";
const PERMISO: &str = "hospitalizacion.servicios.cirugia";
const ESTADOS: &[(&str, &str)] = &[
    ("programada", "Programada"),
    ("preparacion", "Preoperatorio"),
    ("anestesia", "Anestesia"),
    ("cirugia", "En cirugía"),
    ("recuperacion", "Recuperación"),
    ("finalizada", "Finalizada"),
    ("cancelada", "Cancelada"),
];
const PRIORIDADES: &[(&str, &str)] = &[
    ("normal", "Normal"),
    ("prioritaria", "Prioritaria"),
    ("urgente", "Urgente"),
];
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/hospital/servicios/cirugia", get(agenda))
        .route("/hospital/servicios/cirugia/casos", post(programar))
        .route("/hospital/servicios/cirugia/casos/{cirugia}", get(ficha))
        .route(
            "/hospital/servicios/cirugia/casos/{cirugia}/reprogramar",
            post(reprogramar),
        )
        .route(
            "/hospital/servicios/cirugia/casos/{cirugia}/avanzar",
            post(avanzar),
        )
        .route(
            "/hospital/servicios/cirugia/disponibilidad",
            post(disponibilidad),
        )
        .route("/hospital/servicios/cirugia/estancias/buscar", post(buscar))
        .route(
            "/hospital/servicios/cirugia/quirofanos",
            post(crear_quirofano),
        )
}

fn id(datos: &Value, campo: &'static str) -> Result<u64, Error> {
    super::hospital::id_valido(&datos[campo], campo)?
        .ok_or(Error::Campo(campo, "Selecciona un registro válido."))
}
fn minutos(datos: &Value, campo: &'static str, minimo: u16, maximo: u16) -> Result<u16, Error> {
    administracion::entero(&datos[campo])
        .and_then(|v| u16::try_from(v).ok())
        .filter(|v| (minimo..=maximo).contains(v))
        .ok_or(Error::Campo(campo, "Revisa la duración en minutos."))
}
fn desplazar(db: &mut Conexion, fecha: &str, minutos: i32) -> Result<String, Error> {
    let sql = db.sql(
        "SELECT CAST(DATE_ADD(CAST(? AS DATETIME),INTERVAL ? MINUTE) AS CHAR)",
        "SELECT CAST(CAST(? AS TIMESTAMP)+CAST(? AS INTEGER)*INTERVAL '1 minute' AS TEXT)",
    );
    db.exec_first(sql, (fecha, minutos))?.ok_or(Error::Base)
}
fn local(db: &mut Conexion, inicio: &str, preparacion: u16) -> Result<String, Error> {
    let fecha = desplazar(db, inicio, i32::from(preparacion) - 300)?;
    Ok(fecha[..16.min(fecha.len())].replace(' ', "T"))
}
fn uuid() -> Result<String, Error> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|_| Error::Base)?;
    b[6] = (b[6] & 15) | 64;
    b[8] = (b[8] & 63) | 128;
    let h = b.iter().map(|v| format!("{v:02x}")).collect::<String>();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}

struct Horario {
    estancia: u64,
    quirofano: u64,
    cirujano: u64,
    anestesia: u64,
    inicio: String,
    fin: String,
    preparacion: u16,
    duracion: u16,
    limpieza: u16,
}

impl Horario {
    fn leer(db: &mut Conexion, empresa: u64, estancia: u64, datos: &Value) -> Result<Self, Error> {
        let quirofano = id(datos, "quirofano")?;
        let cirujano = id(datos, "cirujano")?;
        let anestesia = id(datos, "anestesia")?;
        if cirujano == anestesia {
            return Err(Error::Campo(
                "anestesia",
                "Selecciona dos profesionales distintos.",
            ));
        }
        if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM hosp_estancias WHERE id_empresa=? AND id=? AND egreso_at IS NULL)",(empresa,estancia))?!=Some(true){return Err(Error::Campo("estancia","Selecciona una estancia activa de la empresa."));}
        if db.exec_first::<bool, _>(
            "SELECT EXISTS(SELECT 1 FROM hosp_quirofanos WHERE id_empresa=? AND id=?)",
            (empresa, quirofano),
        )? != Some(true)
        {
            return Err(Error::Campo(
                "quirofano",
                "Selecciona un quirófano de la empresa.",
            ));
        }
        if db.exec_first::<u64, _>(
            "SELECT COUNT(*) FROM users WHERE id_empresa=? AND activo AND id IN (?,?)",
            (empresa, cirujano, anestesia),
        )? != Some(2)
        {
            return Err(Error::Campo(
                "cirujano",
                "Selecciona dos profesionales activos de la empresa.",
            ));
        }
        let dia = requerido(datos, "inicio", 16)?;
        if dia.len() != 16 || !super::servicios::fecha_hora_valida(dia) {
            return Err(Error::Campo("inicio", "Indica una fecha y hora válidas."));
        }
        let preparacion = minutos(datos, "preparacion", 0, 720)?;
        let duracion = minutos(datos, "duracion", 1, 1440)?;
        let limpieza = minutos(datos, "limpieza", 0, 720)?;
        let dia = dia.replace('T', " ");
        let inicio = desplazar(db, &dia, 300 - i32::from(preparacion))?;
        let fin = desplazar(db, &dia, 300 + i32::from(duracion) + i32::from(limpieza))?;
        Ok(Self {
            estancia,
            quirofano,
            cirujano,
            anestesia,
            inicio,
            fin,
            preparacion,
            duracion,
            limpieza,
        })
    }

    fn cruce(&self, db: &mut Conexion, empresa: u64, excluir: u64) -> Result<bool, Error> {
        Ok(db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM hosp_cirugias WHERE id_empresa=? AND id<>? AND estado<>'cancelada' AND inicio<? AND fin>? AND (id_quirofano=? OR id_estancia=? OR id_cirujano IN (?,?) OR id_anestesia IN (?,?)))",
            (empresa,excluir,&self.fin,&self.inicio,self.quirofano,self.estancia,self.cirujano,self.anestesia,self.cirujano,self.anestesia))?==Some(true))
    }
}

fn evento(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    caso: u64,
    actor: u64,
    tipo: &str,
    detalle: &str,
) -> Result<(), Error> {
    let contenido = cifrado
        .cifrar(detalle.as_bytes().to_vec())
        .map_err(|_| Error::Base)?;
    let ahora = db.sql("UTC_TIMESTAMP()", "(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')");
    db.exec_drop(&format!("INSERT INTO hosp_cirugia_eventos(id_cirugia,id_usuario,tipo,detalle,created_at) VALUES (?,?,?,?,{ahora})"),(caso,actor,tipo,contenido))?;
    Ok(())
}

fn respuesta(s: &Sesion, id: u64, nuevo: bool) -> Response {
    let ruta = format!("{BASE}/casos/{id}");
    if s.json {
        (
            if nuevo {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(json!({"data":{"id":id},"destino":ruta})),
        )
            .into_response()
    } else {
        Redirect::to(&ruta).into_response()
    }
}

async fn programar(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    guardar(estado, headers, None, request).await
}
async fn reprogramar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(caso): Path<u64>,
    request: Request,
) -> Response {
    guardar(estado, headers, Some(caso), request).await
}

async fn guardar(
    estado: Estado,
    headers: HeaderMap,
    caso: Option<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),true,move|db,s|{
        exigir(&s,PERMISO,if caso.is_some(){"actualizar"}else{"escribir"})?;
        let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
        let registro=transaccion_empresa(db,s.empresa,|db|{
            let estancia=if let Some(id)=caso{
                let (estancia,estado):(u64,String)=db.exec_first("SELECT id_estancia,estado FROM hosp_cirugias WHERE id_empresa=? AND id=? FOR UPDATE",(s.empresa,id))?.ok_or(NO_ENCONTRADO)?;
                if estado!="programada" {return Err(Error::Conflicto("Solo se puede reprogramar una cirugía pendiente de preparación."));}estancia
            }else{
                let clave=requerido(&datos,"clave",36)?;
                if !uuid_valido(clave){return Err(Error::Campo("clave","La referencia de programación no es válida."));}
                let uuid=db.sql("?","CAST(? AS UUID)");
                if let Some(id)=db.exec_first::<u64,_>(format!("SELECT id FROM hosp_cirugias WHERE id_empresa=? AND clave={uuid}"),(s.empresa,clave))?{return Ok(id);}
                super::hospital::id_valido(&datos["estancia"],"estancia")?.or(super::hospital::id_valido(&datos["estancia_manual"],"estancia_manual")?).ok_or(Error::Campo("estancia","Selecciona la estancia."))?
            };
            let horario=Horario::leer(db,s.empresa,estancia,&datos)?;
            if horario.cruce(db,s.empresa,caso.unwrap_or(0))?{return Err(Error::Campo("inicio","El quirófano, el paciente o un profesional ya tiene una cirugía en ese horario."));}
            let (registro,tipo,nota)=if let Some(id)=caso {
                let detalle=requerido(&datos,"detalle",4000)?;
                db.exec_drop("UPDATE hosp_cirugias SET id_quirofano=?,id_cirujano=?,id_anestesia=?,inicio=?,fin=?,preparacion=?,duracion=?,limpieza=? WHERE id_empresa=? AND id=?",(horario.quirofano,horario.cirujano,horario.anestesia,&horario.inicio,&horario.fin,horario.preparacion,horario.duracion,horario.limpieza,s.empresa,id))?;
                (id,"reprogramada",detalle.to_owned())
            }else{
                let clave=requerido(&datos,"clave",36)?;let prioridad=requerido(&datos,"prioridad",16)?;
                if !PRIORIDADES.iter().any(|(p,_)|*p==prioridad){return Err(Error::Campo("prioridad","Selecciona una prioridad válida."));}
                let contenido=cifrado.sellar_valor(&json!({"procedimiento":requerido(&datos,"procedimiento",180)?,"indicacion":texto(&datos,"indicacion",4000)?,"sitio":texto(&datos,"sitio",100)?})).map_err(|_|Error::Base)?;
                let uuid=db.sql("?","CAST(? AS UUID)");
                let id=insertar_id(db,&format!("INSERT INTO hosp_cirugias(id_empresa,id_estancia,id_quirofano,id_cirujano,id_anestesia,clave,inicio,fin,preparacion,duracion,limpieza,prioridad,estado,contenido) VALUES (?,?,?,?,?,{uuid},?,?,?,?,?,?,'programada',?)"),mysql::Params::Positional(vec![s.empresa.into(),estancia.into(),horario.quirofano.into(),horario.cirujano.into(),horario.anestesia.into(),clave.into(),(&horario.inicio).into(),(&horario.fin).into(),horario.preparacion.into(),horario.duracion.into(),horario.limpieza.into(),prioridad.into(),contenido.into()]))?;
                (id,"programada",String::new())
            };
            evento(db,cifrado,registro,s.cuenta.usuario.id,tipo,&format!("Procedimiento {} · Quirófano #{} · Preparación {} min · Cirugía {} min · Limpieza {} min\n{}",datos["inicio"].as_str().unwrap_or_default(),horario.quirofano,horario.preparacion,horario.duracion,horario.limpieza,nota))?;
            Ok(registro)
        })?;
        Ok(respuesta(&s,registro,caso.is_none()))
    }).await
}

async fn disponibilidad(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura(PERMISO),
        true,
        move |db, s| {
            exigir(&s, PERMISO, "escribir")?;
            let estancia = id(&datos, "estancia")?;
            let original = Horario::leer(db, s.empresa, estancia, &datos)?;
            let mut opciones = Vec::new();
            for paso in 0..8 {
                let horario = Horario {
                    inicio: desplazar(db, &original.inicio, paso * 30)?,
                    fin: desplazar(db, &original.fin, paso * 30)?,
                    ..original
                };
                if !horario.cruce(db, s.empresa, 0)? {
                    let hora = local(db, &horario.inicio, horario.preparacion)?;
                    opciones.push(json!({"hora":hora,"etiqueta":hora.replace('T'," ")}));
                    if opciones.len() == 4 {
                        break;
                    }
                }
            }
            Ok((
                [(header::CACHE_CONTROL, "no-store")],
                Json(json!({"bloques":opciones})),
            )
                .into_response())
        },
    )
    .await
}

async fn buscar(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),true,move|db,s|{
        exigir(&s,PERMISO,"escribir")?;let q=requerido(&datos,"q",80)?;if q.chars().count()<2{return Err(Error::Campo("q","Ingresa al menos dos caracteres."));}
        let mut sql=String::from("SELECT e.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),e.unidad FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona WHERE e.id_empresa=? AND e.egreso_at IS NULL AND (");
        let mut parametros=vec![s.empresa.into()];let mut terminos=Vec::new();
        for palabra in q.split_whitespace().take(8){terminos.push("LOWER(CONCAT_WS(' ',p.nombre,p.apellido)) LIKE ? ESCAPE '!'");parametros.push(format!("%{}%",palabra.to_lowercase().replace('!',"!!").replace('%',"!%").replace('_',"!_")).into());}
        sql.push_str(&format!("({}) OR p.identificacion=? OR CONCAT_WS('',e.id)=?) ORDER BY e.id DESC LIMIT 20",terminos.join(" AND ")));parametros.extend([q.into(),q.into()]);
        let filas:Vec<(u64,String,String)>=db.exec(sql,mysql::Params::Positional(parametros))?;
        Ok(([(header::CACHE_CONTROL,"no-store")],Json(json!({"results":filas.into_iter().map(|(id,nombre,unidad)|json!({"id":id,"text":format!("#{id} · {nombre} · {}",super::hospital::nombre_unidad(&unidad))})).collect::<Vec<_>>()}))).into_response())
    }).await
}

async fn crear_quirofano(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),true,move|db,s|{
        exigir(&s,PERMISO,"actualizar")?;let nombre=super::hospital::requerido_mayusculo(&datos,"nombre",60)?;
        let id=transaccion_empresa(db,s.empresa,|db|{
            if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM hosp_quirofanos WHERE id_empresa=? AND UPPER(nombre)=?)",(s.empresa,&nombre))?==Some(true){return Err(Error::Campo("nombre","Ya existe un quirófano con ese nombre."));}
            Ok(insertar_id(db,"INSERT INTO hosp_quirofanos(id_empresa,nombre) VALUES (?,?)",(s.empresa,&nombre))?)
        })?;
        Ok(if s.json{(StatusCode::CREATED,Json(json!({"data":{"id":id,"nombre":nombre}}))).into_response()}else{Redirect::to(AGENDA).into_response()})
    }).await
}

fn siguiente(estado: &str) -> Option<&'static str> {
    match estado {
        "programada" => Some("preparacion"),
        "preparacion" => Some("anestesia"),
        "anestesia" => Some("cirugia"),
        "cirugia" => Some("recuperacion"),
        "recuperacion" => Some("finalizada"),
        _ => None,
    }
}
fn confirmacion(estado: &str) -> Option<&'static str> {
    match estado {
        "anestesia" => {
            Some("Se realizó la verificación institucional antes de la inducción anestésica.")
        }
        "cirugia" => Some("Se realizó la pausa de seguridad antes de la incisión."),
        "recuperacion" => {
            Some("Se realizó la verificación de salida antes de abandonar el quirófano.")
        }
        _ => None,
    }
}

async fn avanzar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(caso): Path<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),true,move|db,s|{
        exigir(&s,PERMISO,"actualizar")?;let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
        let destino=requerido(&datos,"estado",16)?;let detalle=requerido(&datos,"detalle",6000)?;
        transaccion_empresa(db,s.empresa,|db|{
            let (estado,estancia,quirofano,cirujano,anestesia):(String,u64,u64,u64,u64)=db.exec_first("SELECT estado,id_estancia,id_quirofano,id_cirujano,id_anestesia FROM hosp_cirugias WHERE id_empresa=? AND id=? FOR UPDATE",(s.empresa,caso))?.ok_or(NO_ENCONTRADO)?;
            if siguiente(&estado)!=Some(destino)&&!(destino=="cancelada"&&matches!(estado.as_str(),"programada"|"preparacion")){return Err(Error::Conflicto("El caso ya cambió de etapa. Abre la ficha actualizada."));}
            if matches!(destino,"preparacion"|"anestesia")&&db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM hosp_estancias WHERE id_empresa=? AND id=? AND egreso_at IS NULL)",(s.empresa,estancia))?!=Some(true){return Err(Error::Campo("estado","La estancia está cerrada. Revisa la programación."));}
            let detalle=if let Some(confirmacion)=confirmacion(destino){if !administracion::bandera(&datos["verificado"]).unwrap_or(datos["verificado"].as_str()==Some("on")){return Err(Error::Campo("verificado","Registra la verificación de seguridad de esta etapa."));}format!("{confirmacion}\n{detalle}")}else{detalle.to_owned()};
            if destino=="anestesia"&&db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM hosp_cirugias WHERE id_empresa=? AND id<>? AND estado IN ('anestesia','cirugia') AND (id_quirofano=? OR id_estancia=? OR id_cirujano IN (?,?) OR id_anestesia IN (?,?)))",(s.empresa,caso,quirofano,estancia,cirujano,anestesia,cirujano,anestesia))?==Some(true){return Err(Error::Campo("estado","El quirófano, el paciente o un profesional está ocupado en otro caso."));}
            db.exec_drop("UPDATE hosp_cirugias SET estado=? WHERE id_empresa=? AND id=?",(destino,s.empresa,caso))?;evento(db,cifrado,caso,s.cuenta.usuario.id,destino,&detalle)
        })?;
        Ok(respuesta(&s,caso,false))
    }).await
}

fn select(
    html: &mut String,
    campo: &str,
    titulo: &str,
    opciones: &[(u64, String)],
    seleccion: u64,
) {
    write!(html,r#"<label>{titulo}<select name="{campo}" data-select2-notificar required><option value="">Selecciona</option>"#).unwrap();
    for (id, nombre) in opciones {
        write!(
            html,
            r#"<option value="{id}" {}>{}</option>"#,
            if *id == seleccion { "selected" } else { "" },
            e(nombre)
        )
        .unwrap();
    }
    html.push_str("</select></label>");
}
fn catalogos(
    db: &mut Conexion,
    empresa: u64,
) -> Result<(Vec<(u64, String)>, Vec<(u64, String)>), Error> {
    Ok((
        db.exec(
            "SELECT id,nombre FROM hosp_quirofanos WHERE id_empresa=? ORDER BY nombre,id",
            (empresa,),
        )?,
        db.exec(
            "SELECT id,name FROM users WHERE id_empresa=? AND activo ORDER BY name,id",
            (empresa,),
        )?,
    ))
}
fn campos_horario(
    html: &mut String,
    quirofanos: &[(u64, String)],
    profesionales: &[(u64, String)],
    seleccion: (u64, u64, u64),
    inicio: &str,
    minutos: (u16, u16, u16),
) {
    select(html, "quirofano", "Quirófano", quirofanos, seleccion.0);
    select(html, "cirujano", "Cirujano", profesionales, seleccion.1);
    select(html, "anestesia", "Anestesia", profesionales, seleccion.2);
    write!(html,r#"<label>Inicio del procedimiento<input type="datetime-local" name="inicio" value="{}" required></label>"#,e(inicio)).unwrap();
    for (campo, nombre, min, max, valor) in [
        ("preparacion", "Preparación (min)", 0, 720, minutos.0),
        ("duracion", "Cirugía (min)", 1, 1440, minutos.1),
        ("limpieza", "Limpieza (min)", 0, 720, minutos.2),
    ] {
        write!(html,r#"<label>{nombre}<input type="number" name="{campo}" min="{min}" max="{max}" value="{valor}" required></label>"#).unwrap();
    }
}

async fn agenda(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let vista = q.get("vista").map(String::as_str);
    if vista == Some("censo")
        || (vista != Some("agenda")
            && !["fecha", "page", "quirofano"]
                .iter()
                .any(|campo| q.contains_key(*campo)))
    {
        return super::http::censo_cirugia(estado, headers, q).await;
    }
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),false,move|db,s|{
        exigir(&s,PERMISO,"leer")?;let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
        let hoy=fecha(db)?.0;let dia=q.get("fecha").map_or(hoy.as_str(),String::as_str);if !aitrol::fiscal::fecha_iso_valida(dia){return Err(Error::Campo("fecha","Selecciona una fecha válida."));}
        let desde=desplazar(db,&format!("{dia} 00:00:00"),300)?;let hasta=desplazar(db,&format!("{dia} 00:00:00"),1740)?;
        let pagina=q.get("page").map_or(Some(1),|v|v.parse::<u64>().ok()).filter(|v|(1..=100000).contains(v)).ok_or(Error::Campo("page","Selecciona una página válida."))?;
        let estado=q.get("estado").map_or("",String::as_str);if !estado.is_empty()&&!ESTADOS.iter().any(|(k,_)|*k==estado){return Err(Error::Campo("estado","Selecciona un estado válido."));}
        let sala=q.get("quirofano").filter(|q|!q.is_empty()).map(|q|q.parse::<u64>().ok().filter(|v|*v>0).ok_or(Error::Campo("quirofano","Selecciona un quirófano."))).transpose()?.unwrap_or(0);
        let (quirofanos,profesionales)=catalogos(db,s.empresa)?;
        let filas:Vec<(u64,String,String,u16,String,String,String,String)>=db.exec("SELECT c.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),CONCAT_WS('',c.inicio),c.preparacion,c.estado,q.nombre,s.name,c.contenido FROM hosp_cirugias c JOIN hosp_estancias e ON e.id=c.id_estancia AND e.id_empresa=c.id_empresa JOIN personas p ON p.id=e.id_persona JOIN hosp_quirofanos q ON q.id=c.id_quirofano AND q.id_empresa=c.id_empresa JOIN users s ON s.id=c.id_cirujano AND s.id_empresa=c.id_empresa WHERE c.id_empresa=? AND c.inicio<? AND c.fin>? AND (?='' OR c.estado=?) AND (?=0 OR c.id_quirofano=?) ORDER BY c.inicio,c.id LIMIT 31 OFFSET ?",(s.empresa,&hasta,&desde,estado,estado,sala,sala,(pagina-1)*30))?;
        let mut html=super::hospital::inicio_modulo(&s,"cirugia","Agenda quirúrgica","/hospital","Volver a servicios");
        html.push_str(r#"<div class="amb-actions"><a class="amb-btn" href="/hospital/servicios/cirugia?vista=censo">Censo de pacientes</a><a class="amb-btn" href="/hospital/servicios/cirugia/registros">Solicitudes y registros clínicos</a></div>"#);
        write!(html,r#"<section class="amb-panel"><header class="amb-panel-head"><h2>Consultar programación</h2></header><form class="amb-form" method="get"><input type="hidden" name="vista" value="agenda"><div class="hosp-form-grid"><label>Fecha<input type="date" name="fecha" value="{}" required></label><label>Estado<select name="estado"><option value="">Todos</option>"#,e(dia)).unwrap();
        for (k,label) in ESTADOS{write!(html,r#"<option value="{k}" {}>{label}</option>"#,if *k==estado{"selected"}else{""}).unwrap();}
        html.push_str("</select></label><label>Quirófano<select name=\"quirofano\"><option value=\"\">Todos</option>");for (id,nombre) in &quirofanos{write!(html,r#"<option value="{id}" {}>{}</option>"#,if *id==sala{"selected"}else{""},e(nombre)).unwrap();}html.push_str(r#"</select></label><div><button class="amb-btn">Filtrar</button></div></div></form></section>"#);
        if s.cuenta.permiso(PERMISO,"escribir"){
            let pacientes:Vec<(u64,String)>=db.exec("SELECT e.id,CONCAT_WS(' · ',CONCAT_WS(' ',p.nombre,p.apellido),p.identificacion) FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona WHERE e.id_empresa=? AND e.egreso_at IS NULL ORDER BY p.nombre,p.apellido,e.id",(s.empresa,))?;
            let seleccion=q.get("estancia").and_then(|v|v.parse().ok()).unwrap_or(0);
            write!(html,r#"<section class="amb-panel"><header class="amb-panel-head"><h2>Programar cirugía</h2></header><form method="post" action="{BASE}/casos" class="amb-form" data-cirugia-agenda><input type="hidden" name="clave" value="{}"><div class="hosp-form-grid">"#,uuid()?).unwrap();
            select(&mut html,"estancia","Paciente y estancia",&pacientes,seleccion);
            campos_horario(&mut html,&quirofanos,&profesionales,(0,0,0),&format!("{dia}T08:00"),(30,60,30));
            html.push_str(r#"<label>Procedimiento<input name="procedimiento" maxlength="180" required></label><label>Sitio<input name="sitio" maxlength="100"></label><label>Prioridad<select name="prioridad"><option value="normal">Normal</option><option value="prioritaria">Prioritaria</option><option value="urgente">Urgente</option></select></label><label>Indicación<textarea name="indicacion" maxlength="4000"></textarea></label><div><button class="amb-btn" type="button" data-cirugia-disponibilidad>Consultar disponibilidad</button><button class="amb-btn amb-primary" type="submit">Programar</button></div><div data-cirugia-horas role="status"></div></div></form></section>"#);
        }
        if s.cuenta.permiso(PERMISO,"actualizar"){html.push_str(r#"<section class="amb-panel"><header class="amb-panel-head"><h2>Quirófanos</h2></header><form class="amb-form" action="/hospital/servicios/cirugia/quirofanos" method="post"><div class="hosp-form-grid"><label>Nombre<input name="nombre" maxlength="60" required></label><div><button class="amb-btn">Agregar quirófano</button></div></div></form></section>"#);}
        html.push_str(r#"<section class="amb-panel"><header class="amb-panel-head"><h2>Casos programados</h2></header><div class="amb-table-wrap"><table class="amb-table"><thead><tr><th>Hora</th><th>Paciente</th><th>Procedimiento</th><th>Quirófano</th><th>Cirujano</th><th>Estado</th></tr></thead><tbody>"#);
        for (id,paciente,inicio,prep,estado,sala,cirujano,contenido) in filas.iter().take(30){let contenido=cifrado.abrir(contenido).map_err(|_|Error::Base)?;write!(html,r#"<tr><td>{}</td><td><a href="{BASE}/casos/{id}">{}</a></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,e(&local(db,inicio,*prep)?.replace('T'," ")),e(paciente),e(contenido["procedimiento"].as_str().unwrap_or("")),e(sala),e(cirujano),e(super::hospital::etiqueta(ESTADOS,estado))).unwrap();}
        if filas.is_empty(){html.push_str(r#"<tr><td colspan="6">Sin cirugías para los filtros seleccionados.</td></tr>"#);}html.push_str("</tbody></table></div>");
        let mut filtro=format!("{AGENDA}&amp;fecha={dia}&amp;estado={estado}");if sala!=0{write!(filtro,"&amp;quirofano={sala}").unwrap();}if pagina>1{write!(html,r#"<a class="amb-btn" href="{filtro}&amp;page={}">Anterior</a>"#,pagina-1).unwrap();}if filas.len()>30{write!(html,r#"<a class="amb-btn" href="{filtro}&amp;page={}">Siguiente</a>"#,pagina+1).unwrap();}html.push_str("</section>");
        Ok(([(header::CACHE_CONTROL,"private, no-store")],super::hospital::cerrar("Agenda quirúrgica",html)).into_response())
    }).await
}

async fn ficha(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(caso): Path<u64>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),false,move|db,s|{
        exigir(&s,PERMISO,"leer")?;let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
        type Fila=(u64,String,String,String,u16,u16,u16,String,String,bool,String,String);
        let (estancia,paciente,estado,inicio,prep,duracion,limpieza,prioridad,contenido,activa,nom_sala,nom_cirujano):Fila=db.exec_first("SELECT c.id_estancia,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),c.estado,CONCAT_WS('',c.inicio),c.preparacion,c.duracion,c.limpieza,c.prioridad,c.contenido,e.egreso_at IS NULL,q.nombre,u.name FROM hosp_cirugias c JOIN hosp_estancias e ON e.id=c.id_estancia AND e.id_empresa=c.id_empresa JOIN personas p ON p.id=e.id_persona JOIN hosp_quirofanos q ON q.id=c.id_quirofano AND q.id_empresa=c.id_empresa JOIN users u ON u.id=c.id_cirujano AND u.id_empresa=c.id_empresa JOIN users a ON a.id=c.id_anestesia AND a.id_empresa=c.id_empresa WHERE c.id_empresa=? AND c.id=?",(s.empresa,caso))?.ok_or(NO_ENCONTRADO)?;
        let (sala,cirujano,anestesia,nom_anestesia):(u64,u64,u64,String)=db.exec_first("SELECT c.id_quirofano,c.id_cirujano,c.id_anestesia,a.name FROM hosp_cirugias c JOIN users a ON a.id=c.id_anestesia AND a.id_empresa=c.id_empresa WHERE c.id_empresa=? AND c.id=?",(s.empresa,caso))?.ok_or(NO_ENCONTRADO)?;
        let contenido=cifrado.abrir(&contenido).map_err(|_|Error::Base)?;let local=local(db,&inicio,prep)?;
        let mut html=super::hospital::inicio_modulo(&s,"cirugia","Caso quirúrgico",AGENDA,"Volver a la agenda");
        write!(html,r#"<section class="amb-panel"><header class="amb-panel-head"><h2>{}</h2></header><div class="amb-record"><p>Paciente: {}</p><p>Estado: {} · Prioridad: {}</p><p>Inicio: {} · Quirófano: {}</p><p>Cirujano: {} · Anestesia: {}</p><p>Sitio: {}</p><p>Indicación: {}</p><a class="amb-btn" href="/hospital/estancias/{estancia}">Consultar estancia</a></div></section>"#,e(contenido["procedimiento"].as_str().unwrap_or("")),e(&paciente),e(super::hospital::etiqueta(ESTADOS,&estado)),e(super::hospital::etiqueta(PRIORIDADES,&prioridad)),e(&local.replace('T'," ")),e(&nom_sala),e(&nom_cirujano),e(&nom_anestesia),e(contenido["sitio"].as_str().unwrap_or("")),e(contenido["indicacion"].as_str().unwrap_or(""))).unwrap();
        if s.cuenta.permiso(PERMISO,"actualizar"){
            if estado=="programada"&&activa {let (salas,profesionales)=catalogos(db,s.empresa)?;write!(html,r#"<section class="amb-panel"><header class="amb-panel-head"><h2>Reprogramar</h2></header><form method="post" action="{BASE}/casos/{caso}/reprogramar" class="amb-form"><div class="hosp-form-grid">"#).unwrap();campos_horario(&mut html,&salas,&profesionales,(sala,cirujano,anestesia),&local,(prep,duracion,limpieza));html.push_str(r#"<label>Motivo<textarea name="detalle" maxlength="4000" required></textarea></label><div><button class="amb-btn">Guardar programación</button></div></div></form></section>"#);}
            let destinos=siguiente(&estado).into_iter().chain(matches!(estado.as_str(),"programada"|"preparacion").then_some("cancelada"));
            for destino in destinos {write!(html,r#"<section class="amb-panel"><header class="amb-panel-head"><h2>{}</h2></header><form method="post" action="{BASE}/casos/{caso}/avanzar" class="amb-form"><input type="hidden" name="estado" value="{destino}"><label>Nota de la etapa<textarea name="detalle" maxlength="6000" required></textarea></label>"#,e(super::hospital::etiqueta(ESTADOS,destino))).unwrap();if let Some(verificacion)=confirmacion(destino){write!(html,r#"<label><input type="checkbox" name="verificado" value="1" required> {}</label>"#,e(verificacion)).unwrap();}html.push_str(r#"<button class="amb-btn">Registrar etapa</button></form></section>"#);}
        }
        let eventos:Vec<(String,String,String,String)>=db.exec("SELECT v.tipo,CONCAT_WS('',v.created_at),u.name,v.detalle FROM hosp_cirugia_eventos v JOIN users u ON u.id=v.id_usuario WHERE v.id_cirugia=? ORDER BY v.id DESC LIMIT 200",(caso,))?;
        html.push_str(r#"<section class="amb-panel"><header class="amb-panel-head"><h2>Historial de etapas</h2></header>"#);
        for (tipo,fecha,autor,detalle) in eventos{let detalle=String::from_utf8(cifrado.descifrar(&detalle,128*1024).map_err(|_|Error::Base)?).map_err(|_|Error::Base)?;write!(html,r#"<article class="amb-record"><strong>{}</strong><p>{} · {}</p><p class="text-break">{}</p></article>"#,e(&tipo),e(&fecha),e(&autor),e(&detalle)).unwrap();}html.push_str("</section>");
        Ok(([(header::CACHE_CONTROL,"private, no-store")],super::hospital::cerrar("Caso quirúrgico",html)).into_response())
    }).await
}
