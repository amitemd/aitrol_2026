use std::{collections::HashMap, fmt::Write};

use axum::{
    Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use serde_json::{Value, json};

use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            importaciones::{identificador, uuid_valido},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    cifrado::CifradoClinico,
    hospital::{abierta, cerrar, exigir, inicio_ficha, inicio_modulo, requerido, texto},
};

const INDICE: &str = "/hospital/servicios/formularios";
const FICHA: &str = "hospitalizacion.ficha";
const REFERENCIA_MSP: &str =
    "https://enlace.17d07.mspz9.gob.ec/biblioteca/estad/AC-00115-2021%20ENE%2010.pdf#page=17";

struct Formulario {
    codigo: &'static str,
    titulo: &'static str,
    fuente: Fuente,
}

#[derive(Clone, Copy)]
enum Fuente {
    Estancia,
    Alta,
    Emergencia,
    Ordenes(&'static [&'static str]),
    Administracion,
    Captura(&'static str),
}

const FORMULARIOS: &[Formulario] = &[
    Formulario {
        codigo: "001",
        titulo: "Admisión, alta y egreso",
        fuente: Fuente::Estancia,
    },
    Formulario {
        codigo: "005",
        titulo: "Evolución y prescripciones",
        fuente: Fuente::Ordenes(&["hospitalizacion", "uci", "ucin", "farmacia"]),
    },
    Formulario {
        codigo: "006",
        titulo: "Epicrisis",
        fuente: Fuente::Alta,
    },
    Formulario {
        codigo: "007",
        titulo: "Interconsulta · Solicitud e informe",
        fuente: Fuente::Ordenes(&["interconsultas", "oncologia"]),
    },
    Formulario {
        codigo: "008",
        titulo: "Emergencia",
        fuente: Fuente::Emergencia,
    },
    Formulario {
        codigo: "010",
        titulo: "Laboratorio clínico · Solicitud e informe",
        fuente: Fuente::Ordenes(&["laboratorio"]),
    },
    Formulario {
        codigo: "012",
        titulo: "Imagenología · Solicitud e informe",
        fuente: Fuente::Ordenes(&["imagenes"]),
    },
    Formulario {
        codigo: "017",
        titulo: "Valoración preanestésica",
        fuente: Fuente::Captura("cirugia"),
    },
    Formulario {
        codigo: "022",
        titulo: "Administración de medicamentos",
        fuente: Fuente::Administracion,
    },
    Formulario {
        codigo: "balance",
        titulo: "Balance hídrico",
        fuente: Fuente::Captura("enfermeria"),
    },
];

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(INDICE, get(indice))
        .route("/hospital/estancias/{id}/formularios", get(catalogo))
        .route(
            "/hospital/estancias/{id}/formularios/{codigo}",
            get(ver).post(guardar),
        )
        .layer(DefaultBodyLimit::max(24 * 1024))
}

fn permiso(s: &Sesion, area: &str, accion: &str) -> bool {
    s.cuenta.permiso(&super::servicios::permiso(area), accion)
}

fn visible(s: &Sesion, f: &Formulario) -> bool {
    match f.fuente {
        Fuente::Estancia => true,
        Fuente::Alta => permiso(s, "alta", "leer"),
        Fuente::Emergencia => permiso(s, "emergencia", "leer"),
        Fuente::Ordenes(areas) => areas.iter().any(|area| permiso(s, area, "leer")),
        Fuente::Administracion => permiso(s, "enfermeria", "leer"),
        Fuente::Captura(area) => permiso(s, area, "leer"),
    }
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),false,move |db,s|{
        exigir(&s,FICHA,"leer")?;
        let buscar=q.get("q").map_or("",String::as_str).trim();
        if buscar.chars().count()>120{return Err(Error::Campo("q","Ingresa hasta 120 caracteres."));}
        let patron=crate::modulos::selectores::patron(buscar);
        let pagina=q.get("pagina").and_then(|v|v.parse::<u32>().ok()).unwrap_or(1).clamp(1,10_000);
        let filas:Vec<(u64,String,String,bool)>=db.exec("SELECT h.id,CONCAT_WS(' ',p.nombre,p.apellido),
            COALESCE(p.identificacion,''),h.egreso_at IS NULL FROM hosp_estancias h JOIN personas p ON p.id=h.id_persona
            WHERE h.id_empresa=? AND (LOWER(CONCAT_WS(' ',p.nombre,p.apellido)) LIKE ? ESCAPE '!' OR LOWER(p.identificacion) LIKE ? ESCAPE '!')
            ORDER BY h.id DESC LIMIT 26 OFFSET ?",(s.empresa,&patron,&patron,(pagina-1)*25))?;
        let mut html=inicio_modulo(&s,"formularios","Formularios clínicos","/hospital","Servicios hospitalarios");
        write!(html,r#"<section class="amb-panel"><div class="amb-panel-head"><h2>Expedientes por estancia</h2></div>
            <div class="hosp-panel-contenido"><form class="amb-form" method="get" action="{INDICE}">
            <label>Paciente o identificación<input name="q" type="search" value="{}"></label><button class="amb-btn hosp-btn-action">Buscar</button></form>
            <div class="amb-table-wrap"><table class="amb-table"><thead><tr><th>Paciente</th><th>Identificación</th><th>Estado</th></tr></thead><tbody>"#,e(buscar)).unwrap();
        for (id,nombre,documento,activa) in filas.iter().take(25){
            write!(html,r#"<tr><td><a href="/hospital/estancias/{id}/formularios">{}</a></td><td>{}</td><td>{}</td></tr>"#,
                e(nombre),e(documento),if *activa{"Activa"}else{"Egresada"}).unwrap();
        }
        if filas.is_empty(){html.push_str(r#"<tr><td colspan="3">Sin estancias para esta búsqueda.</td></tr>"#);}
        write!(html,r#"</tbody></table></div><form class="amb-form" method="get"><input type="hidden" name="q" value="{}">"#,e(buscar)).unwrap();
        if pagina>1 {write!(html,r#"<button class="amb-btn" name="pagina" value="{}">Anterior</button>"#,pagina-1).unwrap();}
        if filas.len()>25 {write!(html,r#"<button class="amb-btn" name="pagina" value="{}">Siguiente</button>"#,pagina+1).unwrap();}
        html.push_str("</form></div></section>");
        Ok(cerrar("Formularios clínicos",html))
    }).await
}

async fn catalogo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),false,move |db,s|{
        exigir(&s,FICHA,"leer")?;
        let (paciente,unidad,_)=super::cuenta::estancia(db,s.empresa,id)?;
        let mut html=inicio_ficha(&s,&unidad,"Formularios clínicos");
        let enlaces=format!(r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{id}">Ficha de estancia</a><a class="amb-btn amb-btn-on-blue" href="{INDICE}">Buscar otra estancia</a>"#);
        html.push_str(&super::vista::encabezado_estancia(&paciente,&[("Estancia",&id.to_string())],&enlaces));
        write!(html,r#"<section class="amb-panel"><div class="amb-panel-head"><h2>Historia clínica única</h2><a href="{REFERENCIA_MSP}" target="_blank" rel="noopener noreferrer">Anexo de formularios MSP</a></div><div class="hosp-panel-contenido amb-agenda-shortcuts">"#).unwrap();
        for f in FORMULARIOS.iter().filter(|f|visible(&s,f)){
            let titulo=if f.codigo=="balance"{f.titulo.to_owned()} else {format!("{} · {}",f.codigo,f.titulo)};
            html.push_str(&super::vista::tarjeta(&format!("/hospital/estancias/{id}/formularios/{}",f.codigo),&titulo,"Ver registros de esta estancia","file-earmark-text"));
        }
        html.push_str("</div></section>");
        Ok(cerrar("Formularios clínicos",html))
    }).await
}

fn formulario(codigo: &str) -> Result<&'static Formulario, Error> {
    FORMULARIOS
        .iter()
        .find(|f| f.codigo == codigo)
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn dato(cifrado: Option<&CifradoClinico>, contenido: &str) -> String {
    cifrado
        .and_then(|c| c.descifrar(contenido, 100_000).ok())
        .and_then(|v| String::from_utf8(v).ok())
        .unwrap_or_else(|| "Contenido cifrado no disponible.".into())
}

fn entrada(html: &mut String, nombre: &str, contenido: &str, autor: &str, fecha: &str) {
    write!(html,r#"<article class="amb-record"><header class="hosp-registro-head">
        <strong>{}</strong><small>{} · {}</small></header><p class="hosp-registro-nota">{}</p></article>"#,
        e(nombre),e(autor),super::listado::fecha_visible(fecha),e(contenido)).unwrap();
}

fn objeto(html: &mut String, datos: &Value) {
    if let Some(campos) = datos.as_object() {
        write!(html, r#"<dl class="amb-visita-datos">"#).unwrap();
        for (clave, valor) in campos {
            if valor.is_null() {
                continue;
            }
            let valor = valor
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| valor.to_string());
            write!(
                html,
                r#"<div><dt>{}</dt><dd>{}</dd></div>"#,
                e(&clave.replace('_', " ")),
                e(&valor)
            )
            .unwrap();
        }
        html.push_str("</dl>");
    }
}

fn ordenes(
    html: &mut String,
    db: &mut Conexion,
    s: &Sesion,
    id: u64,
    areas: &[&str],
    cifrado: Option<&CifradoClinico>,
) -> Result<(), Error> {
    let filas:Vec<(u64,String,String,String,String,String,Option<String>,Option<String>,Option<String>)>=db.exec(
        "SELECT o.id,o.area,o.estado,o.contenido,u.name,CONCAT_WS('',o.created_at),x.detalle,
                CASE WHEN x.id IS NOT NULL THEN CONCAT_WS('',x.created_at) END, autor.name
         FROM hosp_solicitudes o JOIN users u ON u.id=o.id_usuario LEFT JOIN hosp_solicitud_eventos x ON x.id=(
          SELECT MAX(v.id) FROM hosp_solicitud_eventos v WHERE v.id_solicitud=o.id AND v.estado='completada')
         LEFT JOIN users autor ON autor.id=x.id_usuario WHERE o.id_estancia=?
         ORDER BY o.id DESC LIMIT 300",(id,))?;
    let mut cantidad = 0;
    for (orden, area, estado, contenido, autor, fecha, resultado, hora, responsable) in filas {
        if !areas.contains(&area.as_str()) || !permiso(s, &area, "leer") {
            continue;
        }
        cantidad += 1;
        let datos = cifrado
            .and_then(|c| c.abrir(&contenido).ok())
            .unwrap_or_default();
        entrada(
            html,
            datos["titulo"].as_str().unwrap_or("Solicitud"),
            &estado,
            &autor,
            &fecha,
        );
        objeto(html, &datos);
        if let Some(respuesta) = resultado {
            entrada(
                html,
                "Informe",
                &dato(cifrado, &respuesta),
                responsable.as_deref().unwrap_or(""),
                hora.as_deref().unwrap_or(""),
            );
        }
        write!(html,r#"<p><a href="/hospital/servicios/{area}/solicitudes/{orden}">Abrir solicitud original</a></p>"#).unwrap();
    }
    if cantidad == 0 {
        html.push_str("<p>Sin registros de los servicios autorizados.</p>");
    }
    Ok(())
}

async fn ver(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, codigo)): Path<(u64, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),false,move |db,s|{
        exigir(&s,FICHA,"leer")?;
        let f=formulario(&codigo)?;
        if !visible(&s,f){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let (paciente,unidad,activa)=super::cuenta::estancia(db,s.empresa,id)?;
        let ruta=format!("/hospital/estancias/{id}/formularios/{}",f.codigo);
        let mut html=inicio_ficha(&s,&unidad,f.titulo);
        html.push_str(&super::vista::encabezado_estancia(&paciente,&[("Estancia",&id.to_string())],
            &format!(r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{id}/formularios">Volver al expediente</a>"#)));
        write!(html,r#"<section class="amb-panel"><div class="amb-panel-head"><h2>{}</h2></div><div class="hosp-panel-contenido">"#,f.titulo).unwrap();
        let cifrado=cifrado.as_deref();
        match f.fuente{
            Fuente::Estancia|Fuente::Alta=>{
                let (motivo,ingreso,egreso,tipo,alta,autor,autor_alta):(String,String,Option<String>,Option<String>,Option<String>,String,Option<String>)=db.exec_first(
                    "SELECT h.motivo,CONCAT_WS('',h.ingreso_at),CASE WHEN h.egreso_at IS NOT NULL THEN CONCAT_WS('',h.egreso_at) END,
                        h.egreso,h.resumen_alta,u.name,v.name FROM hosp_estancias h JOIN users u ON u.id=h.id_ingreso
                        LEFT JOIN users v ON v.id=h.id_egreso WHERE h.id_empresa=? AND h.id=?",(s.empresa,id))?
                    .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
                if matches!(f.fuente,Fuente::Estancia){entrada(&mut html,"Ingreso",&dato(cifrado,&motivo),&autor,&ingreso);}
                if let Some(fecha)=egreso {
                    entrada(&mut html,"Egreso",tipo.as_deref().unwrap_or_default(),autor_alta.as_deref().unwrap_or_default(),&fecha);
                    if let Some(alta)=alta.filter(|_|permiso(&s,"alta","leer")){
                        entrada(&mut html,"Epicrisis",&dato(cifrado,&alta),autor_alta.as_deref().unwrap_or_default(),&fecha);
                    }
                }else{html.push_str("<p>La estancia sigue abierta.</p>");}
            }
            Fuente::Emergencia=>{
                let filas:Vec<(String,String,String,String)>=db.exec("SELECT h.tipo,h.contenido,u.name,CONCAT_WS('',h.created_at)
                    FROM hosp_emergencia_eventos h JOIN hosp_movimientos m ON m.id=h.id_movimiento
                    JOIN users u ON u.id=h.id_usuario WHERE m.id_estancia=? ORDER BY h.id DESC LIMIT 100",(id,))?;
                if filas.is_empty(){html.push_str("<p>Sin registros de emergencia.</p>");}
                for (tipo,contenido,autor,fecha) in filas{
                    entrada(&mut html,&tipo,"",&autor,&fecha);
                    if let Some(datos)=cifrado.and_then(|c|c.abrir(&contenido).ok()){objeto(&mut html,&datos);}
                }
                write!(html,r#"<p><a href="/hospital/servicios/emergencia?estancia={id}">Abrir Emergencia</a></p>"#).unwrap();
            }
            Fuente::Ordenes(areas)=>ordenes(&mut html,db,&s,id,areas,cifrado)?,
            Fuente::Administracion=>{
                let filas:Vec<(String,u64,Option<String>,String,String)>=db.exec("SELECT p.nombre,c.cantidad_milesimas,c.detalle,u.name,CONCAT_WS('',c.created_at)
                    FROM hosp_consumos c JOIN inv_productos p ON p.id=c.id_producto JOIN users u ON u.id=c.id_usuario
                    WHERE c.id_estancia=? AND c.tipo='medicamento' ORDER BY c.id DESC LIMIT 100",(id,))?;
                if filas.is_empty(){html.push_str("<p>Sin administraciones registradas.</p>");}
                for (nombre,cantidad,detalle,autor,fecha) in filas{
                    let datos=detalle.and_then(|v|cifrado?.abrir(&v).ok()).and_then(|v|v.as_str().map(str::to_owned)).unwrap_or_default();
                    entrada(&mut html,&nombre,&format!("{:.3} unidades del catálogo · {datos}",cantidad as f64/1000.0),&autor,&fecha);
                }
            }
            Fuente::Captura(area)=>{
                if !crate::modulos::panel::infraestructura::existe(db,"hosp_registros_clinicos",None)? {
                    return Err(Error::Conflicto("Aplica la migración del expediente hospitalario."));
                }
                let (hoy,_)=fecha(db)?;
                let balance=f.codigo=="balance";
                let dia=q.get("fecha").map_or(hoy.as_str(),String::as_str);
                if !aitrol::fiscal::fecha_iso_valida(dia){return Err(Error::Campo("fecha","Selecciona una fecha válida."));}
                if balance {
                    write!(html,r#"<form class="amb-form" method="get" action="{ruta}"><label>Jornada<input type="date" name="fecha" value="{dia}" required></label>
                        <button class="amb-btn" type="submit">Consultar</button></form>"#).unwrap();
                }
                if activa && permiso(&s,area,"actualizar") && cifrado.is_some(){
                    let clave=identificador().ok_or(Error::Base)?;
                    write!(html,r#"<form class="amb-form" action="{ruta}" method="post"><input type="hidden" name="clave" value="{clave}">"#).unwrap();
                    if balance {
                        write!(html,r#"<label>Fecha del registro<input type="date" name="fecha" max="{hoy}" value="{dia}" required></label>
                            <label>Ingresos (mL)<input name="ingreso" type="number" min="0" max="100000" required></label>
                            <label>Egresos (mL)<input name="egreso" type="number" min="0" max="100000" required></label>
                            <label>Origen o concepto<input name="detalle" maxlength="255" required></label>"#).unwrap();
                    } else {
                        html.push_str(r#"<label>Antecedentes y valoración<textarea name="valoracion" maxlength="6000" required></textarea></label>
                            <label>Plan y observaciones del profesional<textarea name="plan" maxlength="6000" required></textarea></label>"#);
                    }
                    html.push_str(r#"<button class="amb-btn hosp-btn-action" type="submit">Registrar</button></form>"#);
                }
                let filas:Vec<(String,String,String)>=db.exec("SELECT r.contenido,u.name,CONCAT_WS('',r.created_at) FROM hosp_registros_clinicos r JOIN users u ON u.id=r.id_usuario
                    WHERE r.id_estancia=? AND r.formulario=? AND (? OR r.fecha=CAST(? AS DATE)) ORDER BY r.id DESC",
                    (id,&codigo,!balance,dia))?;
                let mut ingresos=0_i64;
                let mut egresos=0_i64;
                let mut pendientes=0;
                if filas.is_empty(){html.push_str("<p>Sin registros para esta selección.</p>");}
                for (contenido,autor,fecha) in filas {
                    let datos=cifrado.and_then(|c|c.abrir(&contenido).ok());
                    if let Some(datos)=datos{
                        if balance {
                            ingresos+=datos["ingreso_ml"].as_i64().unwrap_or(0);
                            egresos+=datos["egreso_ml"].as_i64().unwrap_or(0);
                        }
                        entrada(&mut html,f.titulo,"",&autor,&fecha);
                        objeto(&mut html,&datos);
                    }else {pendientes+=1;}
                }
                if balance && pendientes==0{
                    write!(html,"<p><strong>Ingresos:</strong> {ingresos} mL · <strong>Egresos:</strong> {egresos} mL · <strong>Balance:</strong> {} mL</p>",ingresos-egresos).unwrap();
                }
                if pendientes>0 {html.push_str("<p>Hay registros cifrados que no se pudieron consultar.</p>");}
            }
        }
        html.push_str("</div></section>");
        Ok(cerrar(f.titulo,html))
    }).await
}

async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, codigo)): Path<(u64, String)>,
    request: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),true,move |db,s|{
        exigir(&s,FICHA,"leer")?;
        let f=formulario(&codigo)?;
        let Fuente::Captura(area)=f.fuente else {return Err(Error::Estado(StatusCode::METHOD_NOT_ALLOWED));};
        exigir(&s,&super::servicios::permiso(area),"actualizar")?;
        if !crate::modulos::panel::infraestructura::existe(db,"hosp_registros_clinicos",None)? {
            return Err(Error::Conflicto("Aplica la migración del expediente hospitalario."));
        }
        let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Falta configurar el cifrado clínico."))?;
        let clave=requerido(&datos,"clave",36)?;
        if !uuid_valido(clave){return Err(Error::Campo("clave","Vuelve a abrir el formulario."));}
        let (hoy,_)=fecha(db)?;
        let (dia,contenido)=if codigo=="balance"{
            let dia=requerido(&datos,"fecha",10)?;
            if !aitrol::fiscal::fecha_iso_valida(dia) || dia>hoy.as_str(){
                return Err(Error::Campo("fecha","Selecciona la fecha del registro hasta el día actual."));
            }
            let ml=|clave|administracion::entero(&datos[clave]).filter(|n|*n<=100_000)
                .ok_or(Error::Campo(clave,"Ingresa un volumen entero en mililitros."));
            let ingreso=ml("ingreso")?;
            let egreso=ml("egreso")?;
            if ingreso==0 && egreso==0{return Err(Error::Campo("ingreso","Registra al menos un volumen mayor a cero."));}
            (dia,json!({"ingreso_ml":ingreso,"egreso_ml":egreso,"detalle":requerido(&datos,"detalle",255)?}))
        }else{
            (hoy.as_str(),json!({"valoracion":requerido(&datos,"valoracion",6000)?,"plan":texto(&datos,"plan",6000)?}))
        };
        transaccion_empresa(db,s.empresa,|db|{
            abierta(db,s.empresa,id)?;
            let previo:Option<(u64,String,String,String)>=db.exec_first(
                "SELECT id_usuario,formulario,CONCAT_WS('',fecha),contenido FROM hosp_registros_clinicos WHERE id_estancia=? AND clave=?",(id,clave))?;
            if let Some((autor,formulario,fecha,carga))=previo{
                if autor==s.cuenta.usuario.id && formulario==codigo && dia==fecha && cifrado.abrir(&carga).ok().as_ref()==Some(&contenido){return Ok(());}
                return Err(Error::Conflicto("La clave ya corresponde a otro registro clínico."));
            }
            let marcado=marca(db);
            let sellado=cifrado.sellar_valor(&contenido).map_err(|_|Error::Base)?;
            db.exec_drop(&format!("INSERT INTO hosp_registros_clinicos (id_estancia,id_usuario,clave,formulario,fecha,contenido,created_at)
                VALUES (?,?,?,?,CAST(? AS DATE),?,{marcado})"),(id,s.cuenta.usuario.id,clave,&codigo,dia,sellado))?;
            Ok(())
        })?;
        Ok(Redirect::to(&format!("/hospital/estancias/{id}/formularios/{codigo}?fecha={dia}")).into_response())
    }).await
}
