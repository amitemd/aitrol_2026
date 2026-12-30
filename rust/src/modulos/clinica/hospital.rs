use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post, put},
};
use serde_json::{Value, json};

use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion, entero},
            importaciones::identificador,
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    camas as mapa_camas, listado,
    perfil,
    vista::{cabecera_hospital, documento},
};

pub(super) const RECEPCION: &str = "hospitalizacion.recepcion";
pub(super) const FICHA: &str = "hospitalizacion.ficha";
const CAMAS: &str = "hospitalizacion.camas";
pub(super) const ALTAS: &str = "hospitalizacion.servicios.alta";
const GRAVEDAD_ENTREGA: &[(&str, &str)] = &[
    ("estable", "Estable"),
    ("vigilancia", "Requiere vigilancia"),
    ("inestable", "Inestable"),
];
pub(super) const CAMPOS_ENTREGA: &[(&str,&str)] = &[
    ("gravedad", "Estado clínico declarado"),
    ("resumen", "Resumen y alertas"),
    ("pendientes", "Acciones, responsables y plazos"),
    ("contingencia", "Plan ante cambios"),
    ("medicacion", "Revisión de medicación"),
];
const SEXOS: &[(&str, &str)] = &[
    ("F", "femenino"),
    ("M", "masculino"),
    ("I", "indeterminado"),
    ("O", "otro"),
];
pub(super) const UNIDADES: &[(&str, &str)] = &[
    ("emergencia", "Emergencia"),
    ("hospitalizacion", "Hospitalización"),
    ("uci", "UCI"),
    ("ucin", "UCIN"),
    ("cirugia", "Recuperación quirúrgica"),
];
const PROCEDENCIAS: &[(&str, &str)] = &[
    ("emergencia", "Emergencia"),
    ("programado", "Programado"),
    ("referencia", "Referencia"),
    ("ambulatorio", "Ambulatorio"),
];
pub(super) const EGRESOS: &[(&str, &str)] = &[
    ("alta", "Alta médica"),
    ("traslado", "Traslado externo"),
    ("voluntaria", "Alta voluntaria"),
    ("defuncion", "Defunción"),
];

pub(super) const CAMPOS_EPICRISIS: &[(&str, &str)] = &[
    ("evolucion", "C. Evolución y complicaciones"),
    ("hallazgos", "D. Hallazgos relevantes de exámenes"),
    ("tratamiento", "E. Tratamiento y procedimientos terapéuticos"),
    ("indicaciones", "F. Indicaciones de alta"),
    ("diagnosticos", "G. Diagnósticos de egreso"),
    ("conciliacion", "Conciliación de medicamentos y plan al egreso"),
];

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/hospital/inicio", get(|State(estado):State<Estado>,headers:HeaderMap|async move{
            administracion::ejecutar(estado,headers,Acceso::Lectura("hospitalizacion.index"),false,|_,_|Ok(Redirect::permanent("/hospital").into_response())).await
        }))
        .route("/hospital/servicios/alta", get(altas))
        .route("/hospital/servicios/orden-personal", put(guardar_orden_servicios))
        .route("/hospital/estancias/nueva", get(nueva))
        .route("/hospital/recepcion/identificar", post(identificar))
        .route("/hospital/recepcion/buscar",post(buscar_paciente))
        .route("/hospital/configuracion/camas", get(configurar_camas))
        .route("/hospital/configuracion/pisos", post(crear_piso))
        .route("/hospital/configuracion/pisos/{piso}", post(editar_piso))
        .route("/hospital/configuracion/habitaciones/{habitacion}", post(ubicar_habitacion))
        .route("/hospital/configuracion/habitaciones/{habitacion}/color", post(colorear_habitacion))
        .route(
            "/hospital/configuracion/habitaciones",
            post(crear_habitacion),
        )
        .route("/hospital/recepcion/camas", post(crear_cama))
        .route("/hospital/estancias", post(admitir))
        .route("/hospital/estancias/{estancia}", get(ficha))
        .route("/hospital/estancias/{estancia}/datos-personales", post(super::filiacion::guardar_estancia)
            .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)))
        .route("/hospital/estancias/{estancia}/traslado", post(trasladar))
        .route("/hospital/estancias/{estancia}/traslados/{movimiento}/recibir", post(recibir_traslado))
        .route("/hospital/estancias/{estancia}/egreso", post(egresar))
        .route("/hospital/recepcion/camas/{cama}", post(estado_cama))
        .route("/hospital/recepcion/camas/{cama}/detalle", get(detalle_cama))
        .route("/hospital/recepcion/camas/{cama}/mover", post(mover_cama))
        .layer(DefaultBodyLimit::max(64 * 1024))
}

pub(super) fn areas_visibles(cuenta: &crate::modulos::panel::infraestructura::Cuenta) -> Vec<&'static str> {
    super::vista::AREAS.iter().map(|(area, ..)| *area)
        .filter(|area| if *area == "formularios" { cuenta.permiso("hospitalizacion.ficha", "leer") }
            else { cuenta.permiso(&super::servicios::permiso(area), "leer") }).collect()
}

pub(super) fn orden_servicios(db: &mut Conexion, empresa: u64, usuario: u64) -> mysql::Result<Vec<String>> {
    let orden: Option<String> = db.exec_first("SELECT orden FROM hosp_servicios_preferencias WHERE id_empresa=? AND id_usuario=?", (empresa,usuario))?;
    Ok(orden.and_then(|orden| serde_json::from_str(&orden).ok()).unwrap_or_default())
}

async fn guardar_orden_servicios(State(estado): State<Estado>, headers: HeaderMap, solicitud: Request) -> Response {
    let datos=match administracion::datos(solicitud).await {Ok(d)=>d,Err(r)=>return r};
    administracion::ejecutar(estado,headers,Acceso::Lectura("hospitalizacion.index"),true,move|db,s|{
        let visibles=areas_visibles(&s.cuenta);
        if visibles.len()<2 {return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let orden=datos["orden"].as_array().ok_or(Error::Campo("orden","Selecciona el orden de los servicios."))?;
        let mut claves=Vec::with_capacity(visibles.len());
        for area in orden {
            let clave=area.as_str().filter(|a|visibles.contains(a)&&!claves.contains(a))
                .ok_or(Error::Campo("orden","El orden contiene un servicio no disponible o repetido."))?;
            claves.push(clave);
        }
        let legacy=visibles.iter().filter(|a|!matches!(**a,"procedimientos"|"resultados"|"radioterapia"|"quimioterapia"|"formularios")).copied().collect::<Vec<_>>();
        if claves.len()!=visibles.len() && !(claves.len()==legacy.len() && claves.iter().all(|a|legacy.contains(a))) {
            return Err(Error::Campo("orden","Incluye todos los servicios disponibles."));
        }
        for area in visibles {if !claves.contains(&area){claves.push(area);}}
        db.exec_drop(db.sql("INSERT INTO hosp_servicios_preferencias(id_empresa,id_usuario,orden) VALUES (?,?,?) ON DUPLICATE KEY UPDATE orden=VALUES(orden)",
            "INSERT INTO hosp_servicios_preferencias(id_empresa,id_usuario,orden) VALUES (?,?,?) ON CONFLICT(id_empresa,id_usuario) DO UPDATE SET orden=EXCLUDED.orden"),
            (s.empresa,s.cuenta.usuario.id,json!(claves).to_string()))?;
        Ok(StatusCode::NO_CONTENT.into_response())
    }).await
}

fn instante()->u64 {std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()}

async fn buscar_paciente(State(estado):State<Estado>,headers:HeaderMap,request:Request)->Response {
    let datos=match administracion::datos(request).await{Ok(d)=>d,Err(r)=>return r};
    let cifrado=estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(RECEPCION),true,move|_,s|{
        exigir(&s,RECEPCION,"leer")?;
        let censo=datos["censo"].as_str().unwrap_or("activos");
        if !matches!(censo,"activos"|"egresados"){return Err(Error::Campo("censo","Selecciona estancias activas o egresadas."));}
        let buscar=texto(&datos,"hosp_buscar",100)?.unwrap_or_default();
        let mut ruta=format!("/hospital/recepcion?censo={censo}");
        if !buscar.is_empty(){
            if buscar.chars().count()<2{return Err(Error::Campo("hosp_buscar","Ingresa al menos dos caracteres."));}
            let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico antes de buscar pacientes."))?;
            let token=cifrado.sellar_valor(&json!({"empresa":s.empresa,"usuario":s.cuenta.usuario.id,"vence":instante()+1800,"buscar":buscar})).map_err(|_|Error::Base)?;
            ruta.push_str("&busqueda=");ruta.push_str(&crate::modulos::comercial::codificar_consulta(&token));
        }
        ruta.push_str("#censo");
        Ok(if s.json{Json(json!({"destino":ruta})).into_response()}else{Redirect::to(&ruta).into_response()})
    }).await
}

pub(super) async fn censo_recepcion(estado:Estado,headers:HeaderMap,q:HashMap<String,String>)->Response{
    let cifrado=estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(RECEPCION),false,move|db,s|{
        exigir(&s,RECEPCION,"leer")?;
        let censo=q.get("censo").map_or("activos",String::as_str);
        if !matches!(censo,"activos"|"egresados"){return Err(Error::Campo("censo","Selecciona estancias activas o egresadas."));}
        let token=q.get("busqueda").map_or("",String::as_str);
        let buscar=if token.is_empty(){String::new()}else{
            let datos=cifrado.as_deref().and_then(|c|c.abrir(token).ok()).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if datos["empresa"].as_u64()!=Some(s.empresa)||datos["usuario"].as_u64()!=Some(s.cuenta.usuario.id)||datos["vence"].as_u64().is_none_or(|v|v<instante()){return Err(Error::Estado(StatusCode::NOT_FOUND));}
            datos["buscar"].as_str().filter(|v|(2..=100).contains(&v.chars().count())).ok_or(Error::Estado(StatusCode::NOT_FOUND))?.to_owned()
        };
        let pagina=q.get("pagina").map_or(Some(1),|p|p.parse::<u32>().ok()).filter(|p|(1..=10_000).contains(p)).ok_or(Error::Campo("pagina","Selecciona una página válida."))?;
        let patron=format!("%{}%",buscar.to_lowercase().replace('!',"!!").replace('%',"!%").replace('_',"!_"));
        let filas:Vec<(u64,String,String,String,String)>=db.exec("SELECT e.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),COALESCE(p.identificacion,''),e.unidad,CONCAT_WS('',e.ingreso_at) FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona WHERE e.id_empresa=? AND (e.egreso_at IS NOT NULL)=? AND LOWER(CONCAT_WS(' ',p.nombre,p.apellido,p.identificacion)) LIKE ? ESCAPE '!' ORDER BY e.ingreso_at DESC,e.id DESC LIMIT 31 OFFSET ?",(s.empresa,censo=="egresados",patron,u64::from(pagina-1)*30))?;
        let mut html=inicio(&s,"Censo de pacientes","/hospital/recepcion","Volver a recepción");
        html.push_str(&formulario_busqueda());
        html.push_str(r#"<section class="amb-panel" id="censo"><header class="amb-panel-head"><h2>Estancias encontradas</h2></header><div class="amb-table-wrap"><table class="amb-table"><thead><tr><th>Paciente</th><th>Identificación</th><th>Unidad</th><th>Ingreso</th></tr></thead><tbody>"#);
        for (id,nombre,documento,unidad,ingreso) in filas.iter().take(30){
            let paciente=if s.cuenta.permiso(FICHA,"leer"){format!(r#"<a href="/hospital/estancias/{id}">{}</a>"#,e(nombre))}else{e(nombre)};
            write!(html,"<tr><td>{paciente}</td><td>{}</td><td>{}</td><td>{}</td></tr>",e(documento),e(nombre_unidad(unidad)),e(ingreso)).unwrap();
        }
        if filas.is_empty(){html.push_str(r#"<tr><td colspan="4">Sin pacientes para estos filtros.</td></tr>"#);}
        html.push_str("</tbody></table></div>");
        let ruta=format!("/hospital/recepcion?censo={censo}&busqueda={}",crate::modulos::comercial::codificar_consulta(token));
        super::vista::paginacion(&mut html,&ruta,pagina,filas.len()>30);
        html.push_str("</section>");
        Ok(([(header::CACHE_CONTROL,"private, no-store"),(header::REFERRER_POLICY,"no-referrer")],cerrar("Censo de pacientes",html)).into_response())
    }).await
}

pub(super) fn formulario_busqueda()->String {
    r#"<section class="amb-panel"><header class="amb-panel-head"><h2>Buscar paciente</h2></header><form method="post" action="/hospital/recepcion/buscar" class="amb-form"><div class="hosp-form-grid"><label>Nombre o identificación<input name="hosp_buscar" maxlength="100" autocomplete="off"></label><label>Estancias<select name="censo"><option value="activos">Activas</option><option value="egresados">Egresadas</option></select></label><div><button class="amb-btn" type="submit">Buscar</button></div></div></form></section>"#.to_owned()
}

async fn altas(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura(ALTAS), false, move |db, sesion| {
        exigir(&sesion, ALTAS, "leer")?;
        let egresados = match filtros.get("censo").map(String::as_str) {
            None | Some("egresados") => true,
            Some("activos") => false,
            _ => return Err(Error::Campo("censo", "Selecciona estancias activas o egresadas.")),
        };
        let pagina = filtros.get("pagina").and_then(|p| p.parse::<u32>().ok()).unwrap_or(1).clamp(1, 10_000);
        let filtro = listado::Filtros::leer(&filtros)?;
        let tipo = listado::opcion(&filtros, "tipo", EGRESOS)?;
        let censos = [("egresados", "Egresadas"), ("activos", "Activas")];
        let tipos = [("", "Todos")].into_iter().chain(EGRESOS.iter().copied()).collect::<Vec<_>>();
        let censo = if egresados { "egresados" } else { "activos" };
        type Fila = (u64, String, String, String, Option<String>, Option<String>, u8);
        let filiacion = super::filiacion::faltantes_sql();
        let mut sql = format!("SELECT e.id, TRIM(CONCAT_WS(' ',p.nombre,p.apellido)), e.unidad, CONCAT_WS('',e.ingreso_at),
             CASE WHEN e.egreso_at IS NOT NULL THEN CONCAT_WS('',e.egreso_at) END, e.egreso, {filiacion}
             FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona WHERE e.id_empresa=?
             AND (e.egreso_at IS NOT NULL)=? AND (?='' OR e.egreso=?)");
        let mut valores = vec![sesion.empresa.into(), egresados.into(), tipo.into(), tipo.into()];
        filtro.aplicar(&mut sql, &mut valores, listado::PACIENTE, Some("COALESCE(e.egreso_at,e.ingreso_at)"));
        sql.push_str(" ORDER BY COALESCE(e.egreso_at,e.ingreso_at) DESC,e.id DESC LIMIT 26 OFFSET ?");
        valores.push((25 * (pagina - 1)).into());
        let filas: Vec<Fila> = db.exec(sql, mysql::Params::Positional(valores))?;
        let ruta = "/hospital/servicios/alta";
        let mut html = super::vista::entrada_listado(&sesion.cuenta.nombre, sesion.cuenta.permiso("ambulatorio.index", "leer"), "alta", "Altas");
        let detalle = format!("{} estancias en esta página", filas.len().min(25));
        listado::accesos(&mut html, (etiqueta(&censos, censo), &detalle, "file-earmark-text"), &[
            ("/hospital/servicios/alta?censo=egresados", "Estancias egresadas", "Consultar el alta o traslado externo", "file-earmark-text"),
            ("/hospital/servicios/alta?censo=activos", "Estancias activas", "Abrir una ficha para gestionar el egreso", "bed"),
            ("#filtros-hospitalarios", "Buscar paciente", "Por nombre o identificación", "search"),
        ]);
        listado::filtros(&mut html, ruta, &filtro, "Paciente o identificación", true,
            &[("censo", "Estancia", &censos, censo), ("tipo", "Tipo de egreso", &tipos, tipo)], None);
        listado::resultados(&mut html, "Estancias hospitalarias", &filtro.periodo());
        let puede_ver_ficha = sesion.cuenta.permiso(FICHA, "leer");
        if filas.is_empty() {
            listado::vacio(&mut html, "Sin estancias para esta selección.", "file-earmark-text");
        } else {
            html.push_str(r#"<div class="amb-table-wrap"><table class="amb-table"><thead><tr><th>Paciente</th><th>Unidad</th><th>Ingreso</th><th>Egreso</th><th>Tipo de egreso</th></tr></thead><tbody>"#);
        }
        for (id, paciente, unidad, ingreso, egreso, tipo, filiacion) in filas.iter().take(25) {
            let nombre = e(paciente);
            let paciente = if puede_ver_ficha {
                let panel = if egresados { "consulta=alta" } else { "trabajo=alta" };
                format!(r#"<a href="/hospital/estancias/{id}?{panel}">{nombre}</a>"#)
            } else {
                nombre
            };
            let aviso = super::filiacion::aviso(Some(*filiacion),true);
            write!(html, "<tr><td>{paciente}{aviso}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                e(etiqueta(UNIDADES, unidad)), listado::fecha_visible(ingreso), listado::fecha_visible(egreso.as_deref().unwrap_or("—")),
                e(tipo.as_deref().map_or("—", |tipo| etiqueta(EGRESOS, tipo)))).unwrap();
        }
        if !filas.is_empty() { html.push_str("</tbody></table></div>"); }
        super::vista::paginacion(&mut html, &filtro.url(ruta, &[("censo", censo), ("tipo", tipo)]), pagina, filas.len() > 25);
        html.push_str("</section>");
        Ok(cerrar("Altas", html))
    }).await
}

pub(super) fn exigir(sesion: &Sesion, opcion: &str, accion: &str) -> Result<(), Error> {
    if sesion.cuenta.permiso("hospitalizacion.index", "leer")
        && sesion.cuenta.permiso(opcion, accion)
    {
        Ok(())
    } else {
        Err(Error::Estado(StatusCode::FORBIDDEN))
    }
}

pub(super) fn texto<'a>(
    datos: &'a Value,
    campo: &'static str,
    limite: usize,
) -> Result<Option<&'a str>, Error> {
    match &datos[campo] {
        Value::Null => Ok(None),
        Value::String(texto) if !texto.contains('\0') && texto.trim().chars().count() <= limite => {
            let texto = texto.trim();
            Ok((!texto.is_empty()).then_some(texto))
        }
        _ => Err(Error::Campo(campo, "Revisa el texto de este campo.")),
    }
}

pub(super) fn requerido<'a>(datos: &'a Value, campo: &'static str, limite: usize) -> Result<&'a str, Error> {
    texto(datos, campo, limite)?.ok_or(Error::Campo(campo, "Completa este campo."))
}

pub(super) fn texto_mayusculo(datos: &Value, campo: &'static str, limite: usize) -> Result<Option<String>, Error> {
    let valor = texto(datos, campo, limite)?.map(str::to_uppercase);
    if valor.as_ref().is_some_and(|texto| texto.chars().count() > limite) {
        return Err(Error::Campo(campo, "El texto en mayúsculas supera la longitud permitida."));
    }
    Ok(valor)
}

pub(super) fn requerido_mayusculo(datos: &Value, campo: &'static str, limite: usize) -> Result<String, Error> {
    texto_mayusculo(datos, campo, limite)?.ok_or(Error::Campo(campo, "Completa este campo."))
}

pub(super) fn normalizar_campos_guardados(datos: &mut Value, campos: &[&str]) {
    for campo in campos {
        if let Some(valor) = datos.get_mut(*campo)
            && let Some(texto) = valor.as_str() {
            *valor = json!(texto.to_uppercase());
        }
    }
}

pub(super) fn id_valido(valor: &Value, campo: &'static str) -> Result<Option<u64>, Error> {
    if valor.is_null() || valor.as_str() == Some("") {
        return Ok(None);
    }
    entero(valor)
        .filter(|id| (1..=i64::MAX as u64).contains(id))
        .map(Some)
        .ok_or(Error::Campo(campo, "Selecciona un registro válido."))
}

pub(super) fn id_ruta(valor: &str) -> Result<u64, Error> {
    valor
        .parse()
        .ok()
        .filter(|id| (1..=i64::MAX as u64).contains(id))
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

pub(super) fn opcion<'a>(
    datos: &'a Value,
    campo: &'static str,
    opciones: &[(&str, &str)],
) -> Result<&'a str, Error> {
    requerido(datos, campo, 24).and_then(|valor| {
        opciones
            .iter()
            .any(|(clave, _)| *clave == valor)
            .then_some(valor)
            .ok_or(Error::Campo(campo, "Selecciona una opción válida."))
    })
}

fn identificacion(datos: &Value) -> Result<(u8, String), Error> {
    let tipo = entero(&datos["tipo_documento"]);
    let numero = requerido(datos, "hosp_documento", 30)?.to_ascii_uppercase();
    match tipo {
        Some(1) if numero.len() == 10 && numero.bytes().all(|b| b.is_ascii_digit()) => {
            Ok((1, numero))
        }
        Some(3)
            if numero.len() >= 3
                && numero
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
        {
            Ok((3, numero))
        }
        _ => Err(Error::Campo(
            "hosp_documento",
            "Ingresa una cédula de 10 dígitos o un pasaporte válido.",
        )),
    }
}

async fn identificar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(RECEPCION),true,move |db,sesion| {
        exigir(&sesion,RECEPCION,"escribir")?;
        let documento=identificacion(&datos)?;
        let faltantes = super::filiacion::faltantes_sql();
        let estancia: Option<(String,Option<String>,Option<String>,u8,u64,bool)> = db.exec_first(
            format!("SELECT p.nombre,p.apellido,p.fecha_nacimiento,{faltantes},e.id,e.id_persona_activa IS NOT NULL FROM hosp_estancias e
                JOIN personas p ON p.id=e.id_persona WHERE e.id_empresa=? AND p.id_tipo_identificacion=? AND p.identificacion=?
                ORDER BY CASE WHEN e.id_persona_activa IS NOT NULL THEN 0 ELSE 1 END,e.id DESC LIMIT 1"),(sesion.empresa,documento.0,&documento.1))?;
        let persona = if let Some((nombre,apellido,nacimiento,mascara,id,activa))=estancia {
            Some(json!({"nombre":nombre,"apellido":apellido,"nacimiento":nacimiento,"mascara":mascara,"origen":"pacientes","estancia_activa":activa.then_some(id)}))
        } else {
            let persona: Option<(String,Option<String>,Option<String>,u8)> = db.exec_first(
                format!("SELECT nombre,apellido,fecha_nacimiento,{faltantes} FROM personas p
                    WHERE id_tipo_identificacion=? AND identificacion=?"),documento)?;
            persona.map(|(nombre,apellido,nacimiento,mascara)|json!({"nombre":nombre,"apellido":apellido,"nacimiento":nacimiento,"mascara":mascara,"origen":"personas"}))
        };
        Ok(([(header::CACHE_CONTROL,"private, no-store")],Json(json!({
            "persona":persona
        }))).into_response())
    }).await
}

async fn nueva(State(estado): State<Estado>, headers: HeaderMap, Query(filtros): Query<HashMap<String, String>>) -> Response {
    let disponible = estado.cifrado_clinico.is_some();
    administracion::ejecutar(estado,headers,Acceso::Lectura(RECEPCION),false,move |db,sesion| {
        exigir(&sesion,RECEPCION,"escribir")?;
        let mut html=inicio(&sesion,"Nuevo ingreso","/hospital","Volver a Hospitalización");
        if !disponible {
            html.push_str(r#"<p role="alert">Configura el cifrado clínico para registrar ingresos.</p>"#);
            return Ok(cerrar("Nuevo ingreso",html));
        }
        html.push_str(r#"<form method="post" action="/hospital/estancias" class="amb-form" data-hosp-ingreso>
            <fieldset class="amb-filiacion-admision"><legend>Datos personales del paciente</legend>
            <div class="hosp-form-grid"><label>Tipo de identificación<select name="tipo_documento" data-select2-notificar required><option value="1">Cédula</option>
                <option value="3">Pasaporte</option></select></label>
            <label>Identificación<input name="hosp_documento" maxlength="30" autocomplete="off" required></label>
            <div class="hosp-buscar"><button class="amb-btn hosp-btn-action" type="button" data-hosp-identificar>Buscar paciente</button></div>
            <p class="hosp-aviso" role="status" data-hosp-resultado></p>"#);
        html.push_str(&super::filiacion::entradas(db,u8::MAX)?);
        html.push_str(r#"</div></fieldset><fieldset class="amb-filiacion-admision"><legend>Datos del ingreso</legend>
            <div class="hosp-form-grid"><label>Unidad de ingreso<select name="unidad" data-select2-notificar required><option value="">Selecciona</option>"#);
        let unidad = listado::opcion(&filtros, "unidad", UNIDADES)?;
        for (clave, nombre) in UNIDADES {
            let seleccionado = if unidad == *clave { " selected" } else { "" };
            write!(html, r#"<option value="{clave}"{seleccionado}>{nombre}</option>"#).unwrap();
        }
        html.push_str(r#"</select></label><label>Procedencia<select name="procedencia" required><option value="">Selecciona</option>"#);
        opciones(&mut html,PROCEDENCIAS);
        html.push_str(r#"</select></label><label>Cama<select name="id_cama"><option value="">Sin asignar en Emergencia</option>"#);
        camas(&mut html,db,sesion.empresa,None)?;
        html.push_str(r#"</select></label><label>Responsable<select name="id_responsable"><option value="">Sin asignar</option>"#);
        for (id,nombre) in db.exec::<(u64,String),_>("SELECT id,name FROM users WHERE id_empresa=? AND activo ORDER BY name,id",(sesion.empresa,))? {
            write!(html,r#"<option value="{id}">{}</option>"#,e(&nombre)).unwrap();
        }
        html.push_str(r#"</select></label><label>Sexo registrado<select name="hosp_sexo"><option value="">Sin registrar</option>
            <option value="F">Femenino</option><option value="M">Masculino</option><option value="I">Indeterminado</option><option value="O">Otro registro</option>
            </select></label><label>Grupo sanguíneo<select name="hosp_sangre"><option value="">Sin registrar</option>"#);
        for grupo in perfil::GRUPOS { write!(html,r#"<option>{grupo}</option>"#).unwrap(); }
        html.push_str(r#"</select></label><label>Fuente del grupo sanguíneo<input name="hosp_sangre_fuente" maxlength="200"></label>
            </div><label>Motivo de ingreso<textarea name="hosp_motivo" maxlength="4000" required></textarea></label></fieldset>
            <button class="amb-btn hosp-btn-action" type="submit">Registrar ingreso</button></form>"#);
        Ok(cerrar("Nuevo ingreso",html))
    }).await
}

async fn admitir(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(RECEPCION),true,move |db,sesion| {
        exigir(&sesion,RECEPCION,"escribir")?;
        let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico antes de registrar un ingreso."))?;
        let (tipo,numero)=identificacion(&datos)?;
        let unidad=opcion(&datos,"unidad",UNIDADES)?;
        let procedencia=opcion(&datos,"procedencia",PROCEDENCIAS)?;
        let cama=id_valido(&datos["id_cama"],"id_cama")?;
        if cama.is_none() && unidad!="emergencia" {
            return Err(Error::Campo("id_cama","Selecciona una cama para esta unidad."));
        }
        let responsable=id_valido(&datos["id_responsable"],"id_responsable")?;
        let sexo = texto(&datos,"hosp_sexo",1)?;
        let sangre = texto(&datos,"hosp_sangre",3)?;
        let fuente = texto_mayusculo(&datos,"hosp_sangre_fuente",200)?;
        let mut perfil_nuevo = Vec::new();
        if let Some(sexo) = sexo {
            let registrado = SEXOS.iter().find(|(clave,_)| *clave == sexo)
                .ok_or(Error::Campo("hosp_sexo","Selecciona un sexo registrado válido."))?;
            perfil_nuevo.push(("sexo",json!(registrado.1)));
        }
        let grupo = if let Some(sangre) = sangre {
            if !perfil::GRUPOS.contains(&sangre) {
                return Err(Error::Campo("hosp_sangre","Selecciona un grupo sanguíneo válido."));
            }
            let fuente = fuente.ok_or(Error::Campo("hosp_sangre_fuente","Indica la fuente del grupo sanguíneo."))?;
            perfil_nuevo.extend([("sangre",json!(sangre)),("fuente",json!(fuente))]);
            Some(cifrado.sellar_valor(&json!([sangre,fuente])).map_err(|_| Error::Base)?)
        } else { None };
        let motivo=cifrado.cifrar(requerido_mayusculo(&datos,"hosp_motivo",4000)?.into_bytes()).map_err(|_| Error::Base)?;
        let nombre=texto_mayusculo(&datos,"hosp_nombre",100)?;
        let empresa=sesion.empresa;
        let actor=sesion.cuenta.usuario.id;
        let estancia=transaccion_empresa(db,empresa,|db| {
            if let Some(cama)=cama {
                if cama_disponible(db,empresa,cama)?!=unidad {
                    return Err(Error::Campo("id_cama","Selecciona una cama de la unidad de ingreso."));
                }
            }
            if let Some(responsable)=responsable {
                if db.exec_first::<u64,_>("SELECT id FROM users WHERE id_empresa=? AND id=? AND activo",(empresa,responsable))?.is_none() {
                    return Err(Error::Campo("id_responsable","Selecciona un responsable activo de la empresa."));
                }
            }
            let consulta="SELECT id FROM personas WHERE id_tipo_identificacion=? AND identificacion=?";
            let persona=if let Some(id)=db.exec_first::<u64,_>(consulta,(tipo,&numero))? { id } else {
                let nombre=nombre.ok_or(Error::Campo("hosp_nombre","Ingresa los nombres para registrar al paciente nuevo."))?;
                let marca=marca(db);
                let conflicto=db.sql("ON DUPLICATE KEY UPDATE id=id",
                    "ON CONFLICT (id_tipo_identificacion,identificacion) DO NOTHING");
                db.exec_drop(&format!("INSERT INTO personas (id_tipo_identificacion,identificacion,nombre,
                    id_usuario_creacion,created_at,updated_at)
                    VALUES (?,?,?,?,{marca},{marca}) {conflicto}"),(tipo,&numero,nombre,actor))?;
                db.exec_first(consulta,(tipo,&numero))?.ok_or(Error::Base)?
            };
            if db.exec_first::<u64,_>("SELECT id FROM hosp_estancias WHERE id_empresa=? AND id_persona_activa=?",
                (empresa,persona))?.is_some() {
                return Err(Error::Campo("hosp_documento","El paciente ya tiene una estancia abierta. Abre su ficha para trasladarlo."));
            }
            super::filiacion::completar(db,persona,actor,&datos)?;
            if !perfil_nuevo.is_empty() {
                perfil::guardar_persona(db,cifrado,empresa,persona,actor,None,&perfil_nuevo)
                    .map_err(|_| Error::Conflicto("No se pudo actualizar el perfil clínico del paciente."))?;
            }
            let marca=marca(db);
            let estancia=insertar_id(db,&format!("INSERT INTO hosp_estancias (id_empresa,id_persona,id_persona_activa,id_cama,
                id_ingreso,id_responsable,unidad,procedencia,motivo,sexo_registrado,grupo_sanguineo,ingreso_at,created_at,updated_at)
                VALUES (?,?,?,?,?,?,?,?,?,?,?,{marca},{marca},{marca})"),(empresa,persona,persona,cama,actor,responsable,unidad,procedencia,&motivo,sexo,grupo.as_deref()))?;
            movimiento(db,estancia,actor,"ingreso",unidad,None,cama)?;
            Ok(estancia)
        })?;
        let ficha=sesion.cuenta.permiso(FICHA,"leer");
        Ok(resultado(&sesion,estancia,"Ingreso registrado.",ficha))
    }).await
}

async fn configurar_camas(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura(RECEPCION), false, |_, sesion| {
        exigir(&sesion, CAMAS, "escribir")?;
        Ok(Redirect::to("/hospital/recepcion#nueva-habitacion").into_response())
    }).await
}

async fn crear_piso(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    guardar_piso(estado, headers, request, None).await
}

async fn editar_piso(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    let Ok(piso) = id_ruta(&registro) else { return StatusCode::NOT_FOUND.into_response() };
    guardar_piso(estado, headers, request, Some(piso)).await
}

async fn guardar_piso(estado: Estado, headers: HeaderMap, request: Request, piso: Option<u64>) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, Acceso::Lectura(RECEPCION), true, move |db, sesion| {
        exigir(&sesion, CAMAS, if piso.is_some() { "actualizar" } else { "escribir" })?;
        let nombre = requerido_mayusculo(&datos, "nombre_piso", 40)?;
        let orden = entero(&datos["orden"]).filter(|orden| *orden <= 9999)
            .ok_or(Error::Campo("orden", "Escribe un número entre 0 y 9999."))?;
        let empresa = sesion.empresa;
        let id = transaccion_empresa(db, empresa, |db| {
            if let Some(id) = piso {
                db.exec_first::<u64,_>("SELECT id FROM hosp_pisos WHERE id_empresa=? AND id=?", (empresa,id))?
                    .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            }
            if db.exec_first::<u64,_>("SELECT id FROM hosp_pisos WHERE id_empresa=? AND LOWER(nombre)=LOWER(?) AND id<>?",
                (empresa,&nombre,piso.unwrap_or(0)))?.is_some() {
                return Err(Error::Campo("nombre_piso", "Ya existe un piso con ese nombre."));
            }
            let marca = marca(db);
            if let Some(id) = piso {
                db.exec_drop(&format!("UPDATE hosp_pisos SET nombre=?,orden=?,updated_at={marca} WHERE id_empresa=? AND id=?"),
                    (nombre,orden,empresa,id))?;
                Ok(id)
            } else {
                let id = insertar_id(db, &format!("INSERT INTO hosp_pisos (id_empresa,nombre,orden,created_at,updated_at)
                    VALUES (?,?,?,{marca},{marca})"), (empresa,nombre,orden))?;
                Ok(id)
            }
        })?;
        Ok(resultado_camas(&sesion,"Piso guardado.", &format!("piso-{id}")))
    }).await
}

fn validar_piso(db: &mut Conexion, empresa: u64, piso: u64) -> Result<(), Error> {
    db.exec_first::<u64,_>("SELECT id FROM hosp_pisos WHERE id_empresa=? AND id=?", (empresa,piso))?
        .ok_or(Error::Campo("id_piso", "Selecciona un piso de esta empresa."))?;
    Ok(())
}

async fn ubicar_habitacion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, Acceso::Lectura(RECEPCION), true, move |db, sesion| {
        exigir(&sesion, CAMAS, "actualizar")?;
        let habitacion = id_ruta(&registro)?;
        let piso = id_valido(&datos["id_piso"], "id_piso")?
            .ok_or(Error::Campo("id_piso", "Selecciona el piso."))?;
        let empresa = sesion.empresa;
        transaccion_empresa(db, empresa, |db| {
            db.exec_first::<u64,_>("SELECT id FROM hosp_habitaciones WHERE id_empresa=? AND id=?",
                (empresa,habitacion))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            validar_piso(db, empresa, piso)?;
            let marca = marca(db);
            db.exec_drop(&format!("UPDATE hosp_habitaciones SET id_piso=?,updated_at={marca} WHERE id_empresa=? AND id=?"),
                (piso,empresa,habitacion))?;
            Ok(())
        })?;
        Ok(resultado_camas(&sesion,"Ubicación actualizada.", &format!("piso-{piso}")))
    }).await
}

fn color_habitacion(datos: &Value) -> Result<Option<&str>, Error> {
    let color = opcion(datos, "color", mapa_camas::COLORES_HABITACION)?;
    Ok((color != "automatico").then_some(color))
}

async fn colorear_habitacion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, Acceso::Lectura(RECEPCION), true, move |db, sesion| {
        exigir(&sesion, CAMAS, "actualizar")?;
        let habitacion = id_ruta(&registro)?;
        let color = color_habitacion(&datos)?;
        let empresa = sesion.empresa;
        transaccion_empresa(db, empresa, |db| {
            db.exec_first::<u64,_>("SELECT id FROM hosp_habitaciones WHERE id_empresa=? AND id=?",
                (empresa,habitacion))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let marca = marca(db);
            db.exec_drop(&format!("UPDATE hosp_habitaciones SET color=?,updated_at={marca} WHERE id_empresa=? AND id=?"),
                (color,empresa,habitacion))?;
            Ok(())
        })?;
        Ok(resultado_camas(&sesion,"Color actualizado.", &format!("habitacion-{habitacion}")))
    }).await
}

async fn crear_habitacion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(RECEPCION),true,move |db,sesion| {
        exigir(&sesion,CAMAS,"escribir")?;
        let empresa = sesion.empresa;
        let unidad = opcion(&datos,"unidad_habitacion",UNIDADES)?;
        let tipo = opcion(&datos,"tipo_habitacion",mapa_camas::TIPOS)?;
        let nombre = requerido_mayusculo(&datos,"nombre_habitacion",40)?;
        let piso = id_valido(&datos["id_piso"], "id_piso")?;
        let color = if datos["color"].is_null() { None } else { color_habitacion(&datos)? };
        transaccion_empresa(db,empresa,|db| {
            if let Some(piso) = piso { validar_piso(db, empresa, piso)?; }
            if db.exec_first::<u64,_>("SELECT id FROM hosp_habitaciones WHERE id_empresa=? AND unidad=? AND LOWER(nombre)=LOWER(?)",
                (empresa,unidad,&nombre))?.is_some() {
                return Err(Error::Campo("nombre_habitacion","Ya hay una sala o habitación con ese nombre en la unidad."));
            }
            let marca = marca(db);
            db.exec_drop(&format!("INSERT INTO hosp_habitaciones (id_empresa,unidad,nombre,tipo,id_piso,color,created_at,updated_at)
                VALUES (?,?,?,?,?,?,{marca},{marca})"),(empresa,unidad,nombre,tipo,piso,color))?;
            Ok(())
        })?;
        let destino = piso.map_or_else(|| "sin-piso".into(), |id| format!("piso-{id}"));
        Ok(resultado_camas(&sesion,"Sala o habitación registrada. Ya puedes agregarle camas.", &destino))
    }).await
}

async fn crear_cama(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(RECEPCION),true,move |db,sesion| {
        exigir(&sesion,CAMAS,"escribir")?;
        let empresa = sesion.empresa;
        let habitacion = id_valido(&datos["id_habitacion"],"id_habitacion")?;
        let codigo = requerido_mayusculo(&datos,"codigo",30)?;
        let inicial = if datos["estado_inicial"].is_null() {
            "disponible"
        } else {
            opcion(&datos,"estado_inicial",mapa_camas::ESTADOS_OPERATIVOS)?
        };
        let cama = transaccion_empresa(db,empresa,|db| {
            let (unidad,nombre): (String,String) = match habitacion {
                Some(id) => {
                    let (unidad,nombre): (String,String) = db.exec_first(
                        "SELECT unidad,nombre FROM hosp_habitaciones WHERE id_empresa=? AND id=?",(empresa,id))?
                        .ok_or(Error::Campo("id_habitacion","Selecciona una sala o habitación de esta empresa."))?;
                    if let Some(esperada) = texto(&datos,"unidad",24)? {
                        if esperada != unidad {
                            return Err(Error::Campo("id_habitacion","Selecciona una sala o habitación de la unidad indicada."));
                        }
                    }
                    (unidad,nombre)
                }
                None => {
                    let unidad = opcion(&datos,"unidad",UNIDADES)?;
                    let nombre = requerido_mayusculo(&datos,"habitacion",40)?;
                    let registrado: Option<String> = db.exec_first(
                        "SELECT nombre FROM hosp_habitaciones WHERE id_empresa=? AND unidad=? AND LOWER(nombre)=LOWER(?) ORDER BY id LIMIT 1",
                        (empresa,unidad,&nombre))?;
                    (unidad.into(), registrado.unwrap_or(nombre))
                }
            };
            if db.exec_first::<u64,_>("SELECT id FROM hosp_camas WHERE id_empresa=? AND unidad=? AND LOWER(habitacion)=LOWER(?) AND LOWER(codigo)=LOWER(?)",
                (empresa,&unidad,&nombre,&codigo))?.is_some() {
                return Err(Error::Campo("codigo","Ya existe una cama con ese código en la habitación indicada."));
            }
            let marca = marca(db);
            let id = insertar_id(db, &format!("INSERT INTO hosp_camas (id_empresa,unidad,habitacion,codigo,estado,created_at,updated_at)
                VALUES (?,?,?,?,?,{marca},{marca})"),(empresa,unidad,nombre,codigo,inicial))?;
            Ok(id)
        })?;
        Ok(resultado_camas(&sesion,"Cama registrada.", &format!("cama-{cama}")))
    }).await
}

fn resultado_camas(sesion: &Sesion, mensaje: &str, ancla: &str) -> Response {
    if sesion.json {
        Json(json!({"message":mensaje})).into_response()
    } else {
        Redirect::to(&format!("{}#{ancla}", mapa_camas::RUTA)).into_response()
    }
}

fn cama_disponible(db: &mut Conexion, empresa: u64, cama: u64) -> Result<String, Error> {
    let (unidad,estado,ocupada): (String,String,bool)=db.exec_first("SELECT c.unidad,c.estado,EXISTS (
        SELECT 1 FROM hosp_estancias e WHERE e.id_empresa=c.id_empresa AND e.id_cama=c.id AND e.egreso_at IS NULL)
        FROM hosp_camas c WHERE c.id_empresa=? AND c.id=? FOR UPDATE",(empresa,cama))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    if estado != "disponible" || ocupada {
        return Err(Error::Campo(
            "id_cama",
            "La cama ya no está disponible. Selecciona otra.",
        ));
    }
    Ok(unidad)
}

pub(super) fn abierta(db: &mut Conexion, empresa: u64, id: u64) -> Result<(String, Option<u64>), Error> {
    let (unidad, cama, cerrada): (String, Option<u64>, bool) = db
        .exec_first(
            "SELECT unidad,id_cama,egreso_at IS NOT NULL
        FROM hosp_estancias WHERE id_empresa=? AND id=? FOR UPDATE",
            (empresa, id),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    if cerrada {
        return Err(Error::Conflicto("La estancia ya está cerrada."));
    }
    Ok((unidad, cama))
}

fn movimiento(
    db: &mut Conexion,
    id: u64,
    actor: u64,
    tipo: &str,
    unidad: &str,
    anterior: Option<u64>,
    destino: Option<u64>,
) -> Result<u64, Error> {
    let marca = marca(db);
    Ok(insertar_id(db,&format!("INSERT INTO hosp_movimientos (id_estancia,id_usuario,tipo,unidad,cama_anterior,cama_destino,created_at)
        VALUES (?,?,?,?,?,?,{marca})"),(id,actor,tipo,unidad,anterior,destino))?)
}

fn cambiar_cama(db: &mut Conexion, empresa: u64, cama: u64, estado: &str) -> Result<(), Error> {
    let marca = marca(db);
    db.exec_drop(
        &format!("UPDATE hosp_camas SET estado=?,updated_at={marca} WHERE id_empresa=? AND id=?"),
        (estado, empresa, cama),
    )?;
    Ok(())
}

pub(super) fn ingresar_quirofano(db:&mut Conexion,empresa:u64,id:u64,actor:u64) -> Result<(),Error> {
    let (unidad,cama)=abierta(db,empresa,id)?;
    exigir_recepcion_pendiente_resuelta(db,id)?;
    if unidad=="quirofano" {
        return Err(Error::Conflicto("La estancia ya está en quirófano."));
    }
    let marca=marca(db);
    db.exec_drop(&format!("UPDATE hosp_estancias SET unidad='quirofano',id_cama=NULL,updated_at={marca}
        WHERE id_empresa=? AND id=?"),(empresa,id))?;
    if let Some(cama)=cama { cambiar_cama(db,empresa,cama,"limpieza")?; }
    movimiento(db,id,actor,"traslado","quirofano",cama,None)?;
    Ok(())
}

async fn trasladar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    let cifrado=estado.cifrado_clinico.clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),true,move |db,sesion| {
        exigir(&sesion,RECEPCION,"actualizar")?;
        let id=id_ruta(&registro)?;
        let destino=id_valido(&datos["id_cama"],"id_cama")?.ok_or(Error::Campo("id_cama","Selecciona la cama de destino."))?;
        let unidad_destino = texto(&datos, "unidad_destino", 24)?;
        let empresa=sesion.empresa;
        transaccion_empresa(db,empresa,|db| {
            let (origen,anterior)=abierta(db,empresa,id)?;
            let unidad=cama_disponible(db,empresa,destino)?;
            if unidad_destino.is_some_and(|destino| destino != unidad) {
                return Err(Error::Campo("id_cama", "Selecciona una cama de la unidad de destino."));
            }
            exigir_recepcion_pendiente_resuelta(db,id)?;
            let entrega = if origen != unidad {
                let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico para registrar la entrega."))?;
                let resumen=requerido_mayusculo(&datos,"entrega_resumen",4000)?;
                let pendientes=requerido_mayusculo(&datos,"entrega_pendientes",2000)?;
                let gravedad=texto(&datos,"entrega_gravedad",24)?;
                let contingencia=texto_mayusculo(&datos,"entrega_contingencia",2000)?;
                let estructurada = administracion::bandera(&datos["entrega_estructurada"]).unwrap_or(false)
                    || gravedad.is_some() || contingencia.is_some();
                let gravedad = if estructurada {
                    let gravedad = gravedad.and_then(|valor| GRAVEDAD_ENTREGA.iter().find(|(clave,_)| *clave==valor))
                        .map(|(_,etiqueta)| *etiqueta)
                        .ok_or(Error::Campo("entrega_gravedad","Indica el estado clínico del paciente para la entrega."))?;
                    if contingencia.is_none() {
                        return Err(Error::Campo("entrega_contingencia","Documenta el plan ante cambios antes de trasladar al paciente."));
                    }
                    Some(gravedad)
                } else { None };
                let medicacion=texto_mayusculo(&datos,"entrega_medicacion",2000)?;
                if medicacion.is_none() && super::cuenta::tiene_prescripcion_vigente(db,id)? {
                    return Err(Error::Campo("entrega_medicacion","Documenta la revisión del tratamiento antes del traslado."));
                }
                Some(cifrado.sellar_valor(&json!({"gravedad":gravedad,"resumen":resumen,"pendientes":pendientes,
                    "contingencia":contingencia,"medicacion":medicacion})).map_err(|_|Error::Base)?)
            } else { None };
            let solicitud=id_valido(&datos["solicitud_cirugia"],"solicitud_cirugia")?;
            super::servicios::validar_traslado_quirurgico(db,id,solicitud,&origen,&unidad,cifrado.as_deref())?;
            let marca=marca(db);
            db.exec_drop(&format!("UPDATE hosp_estancias SET id_cama=?,unidad=?,updated_at={marca} WHERE id_empresa=? AND id=?"),
                (destino,&unidad,empresa,id))?;
            if let Some(cama)=anterior { cambiar_cama(db,empresa,cama,"limpieza")?; }
            let movimiento=movimiento(db,id,sesion.cuenta.usuario.id,"traslado",&unidad,anterior,Some(destino))?;
            if let Some(entrega)=entrega {
                db.exec_drop("INSERT INTO hosp_entregas_traslado (id_movimiento,unidad_origen,contenido) VALUES (?,?,?)",
                    (movimiento,origen,entrega))?;
            }
            Ok(())
        })?;
        Ok(resultado(&sesion,id,"Traslado registrado.",true))
    }).await
}

pub(super) fn entrega_pendiente(db:&mut Conexion,id:u64) -> Result<Option<u64>,Error> {
    Ok(db.exec_first("SELECT m.id FROM hosp_entregas_traslado t JOIN hosp_movimientos m ON m.id=t.id_movimiento
        WHERE m.id_estancia=? AND t.id_receptor IS NULL ORDER BY m.id DESC LIMIT 1",(id,))?)
}

fn exigir_recepcion_pendiente_resuelta(db:&mut Conexion,id:u64) -> Result<(),Error> {
    if entrega_pendiente(db,id)?.is_some() {
        return Err(Error::Conflicto("Confirma la recepción clínica pendiente desde Movimientos y traslados."));
    }
    Ok(())
}

async fn recibir_traslado(
    State(estado):State<Estado>, headers:HeaderMap, Path((id,movimiento)):Path<(u64,u64)>, request:Request,
) -> Response {
    let cifrado=estado.cifrado_clinico.clone();
    let datos=match administracion::datos(request).await { Ok(datos)=>datos, Err(respuesta)=>return respuesta };
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),true,move |db,sesion| {
        exigir(&sesion,FICHA,"leer")?;
        let nota=requerido_mayusculo(&datos,"confirmacion",2000)?;
        let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico para confirmar la recepción."))?;
        transaccion_empresa(db,sesion.empresa,|db| {
            let (unidad,_)=abierta(db,sesion.empresa,id)?;
            exigir(&sesion,&super::servicios::permiso(&unidad),"actualizar")?;
            let (destino,receptor):(String,Option<u64>)=db.exec_first("SELECT m.unidad,t.id_receptor FROM hosp_entregas_traslado t
                JOIN hosp_movimientos m ON m.id=t.id_movimiento WHERE m.id_estancia=? AND m.id=?",(id,movimiento))?
                .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if receptor.is_some() || destino!=unidad {
                return Err(Error::Conflicto("La recepción ya está registrada o la unidad cambió."));
            }
            let nota=cifrado.sellar_valor(&json!(nota)).map_err(|_|Error::Base)?;
            let marca=marca(db);
            db.exec_drop(&format!("UPDATE hosp_entregas_traslado SET id_receptor=?,confirmacion=?,recibido_at={marca}
                WHERE id_movimiento=?"),(sesion.cuenta.usuario.id,nota,movimiento))?;
            Ok(())
        })?;
        Ok(Redirect::to(&format!("/hospital/estancias/{id}?consulta=traslado#panel-consulta")).into_response())
    }).await
}

async fn egresar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),true,move |db,sesion| {
        exigir(&sesion,ALTAS,"leer")?;
        exigir(&sesion,ALTAS,"actualizar")?;
        let id=id_ruta(&registro)?;
        let tipo=opcion(&datos,"egreso",EGRESOS)?;
        let cifrado=cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico antes de registrar un egreso."))?;
        let resumen=cifrado.cifrar(requerido_mayusculo(&datos,"hosp_resumen",12000)?.into_bytes()).map_err(|_| Error::Base)?;
        let campos: serde_json::Map<String,Value> = CAMPOS_EPICRISIS.iter().map(|(clave,_)| {
            texto_mayusculo(&datos["hosp_epicrisis"],clave,2000).map(|valor|((*clave).into(),json!(valor)))
        }).collect::<Result<_, _>>()?;
        let empresa=sesion.empresa;
        let actor=sesion.cuenta.usuario.id;
        transaccion_empresa(db,empresa,|db| {
            let (unidad,anterior)=abierta(db,empresa,id)?;
            exigir_recepcion_pendiente_resuelta(db,id)?;
            if db.exec_first::<u64,_>("SELECT id FROM hosp_solicitudes WHERE id_estancia=? AND area='cirugia' AND estado='en_atencion' LIMIT 1",(id,))?.is_some() {
                return Err(Error::Conflicto("Registra el cierre de la intervención quirúrgica en curso antes del egreso."));
            }
            super::cuenta::conciliar_al_egreso(db,id,actor,campos["conciliacion"].as_str(),cifrado)?;
            let marca=marca(db);
            db.exec_drop(&format!("UPDATE hosp_estancias SET id_cama=NULL,id_persona_activa=NULL,id_egreso=?,egreso=?,
                resumen_alta=?,egreso_at={marca},updated_at={marca} WHERE id_empresa=? AND id=?"),
                (actor,tipo,&resumen,empresa,id))?;
            if campos.values().any(|v| !v.is_null()) {
                let datos=cifrado.sellar_valor(&Value::Object(campos)).map_err(|_|Error::Base)?;
                let clave=identificador().ok_or(Error::Base)?;
                let (hoy,_)=crate::modulos::panel::infraestructura::fecha(db)?;
                db.exec_drop(&format!("INSERT INTO hosp_registros_clinicos (id_estancia,id_usuario,clave,formulario,fecha,contenido,created_at)
                    VALUES (?,?,?,'006',CAST(? AS DATE),?,{marca})"),(id,actor,clave,hoy,datos))?;
            }
            if let Some(cama)=anterior { cambiar_cama(db,empresa,cama,"limpieza")?; }
            movimiento(db,id,actor,"egreso",&unidad,anterior,None)?;
            Ok(())
        })?;
        Ok(resultado(&sesion,id,"Egreso registrado.",true))
    }).await
}

async fn detalle_cama(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura(RECEPCION), false, move |db, sesion| {
        exigir(&sesion, "hospitalizacion.index", "leer")?;
        let cama = id_ruta(&registro)?;
        let leer_ficha = sesion.cuenta.permiso(FICHA, "leer");
        let actualizado = db.sql("DATE_FORMAT(c.updated_at, '%d/%m/%Y %H:%i')", "TO_CHAR(c.updated_at, 'DD/MM/YYYY HH24:MI')");
        let ingreso = db.sql("DATE_FORMAT(e.ingreso_at, '%d/%m/%Y %H:%i')", "TO_CHAR(e.ingreso_at, 'DD/MM/YYYY HH24:MI')");
        let filiacion = super::filiacion::faltantes_sql();
        type Detalle = (String, String, String, Option<String>, String, Option<String>, Option<u64>, Option<String>, Option<String>, Option<String>, Option<u8>);
        let (codigo, unidad, habitacion, piso, estado, actualizado, estancia, paciente, ingreso, procedencia, faltantes): Detalle = db.exec_first(
            format!("SELECT c.codigo,c.unidad,c.habitacion,piso.nombre,
                CASE WHEN e.id IS NOT NULL THEN 'ocupada' ELSE c.estado END,{actualizado},
                e.id,NULLIF(TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),''),{ingreso},e.procedencia,
                CASE WHEN p.id IS NOT NULL THEN {filiacion} END
                FROM hosp_camas c
                LEFT JOIN hosp_habitaciones h ON h.id_empresa=c.id_empresa AND h.unidad=c.unidad AND h.nombre=c.habitacion
                LEFT JOIN hosp_pisos piso ON piso.id=h.id_piso AND piso.id_empresa=h.id_empresa
                LEFT JOIN hosp_estancias e ON e.id_empresa=c.id_empresa AND e.id_cama=c.id AND e.egreso_at IS NULL
                LEFT JOIN personas p ON p.id=e.id_persona AND ?
                WHERE c.id_empresa=? AND c.id=?"),
            (leer_ficha,sesion.empresa,cama),
        )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let estancia = estancia.filter(|_| leer_ficha).map(|id| json!({
            "paciente": paciente,
            "ingreso": ingreso,
            "procedencia": procedencia.as_deref().map(|valor| etiqueta(PROCEDENCIAS, valor)),
            "datos_faltantes": faltantes.map(super::filiacion::campos_faltantes),
            "url": format!("/hospital/estancias/{id}"),
        }));
        Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(json!({
            "codigo": codigo,
            "unidad": etiqueta(UNIDADES, &unidad),
            "habitacion": habitacion,
            "piso": piso,
            "estado": estado,
            "estado_texto": etiqueta(listado::CAMAS_ESTADOS, &estado),
            "actualizado": actualizado,
            "estancia": estancia,
        }))).into_response())
    }).await
}

async fn mover_cama(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, Acceso::Lectura(RECEPCION), true, move |db, sesion| {
        exigir(&sesion, CAMAS, "actualizar")?;
        let cama = id_ruta(&registro)?;
        let destino = id_valido(&datos["id_habitacion"], "id_habitacion")?
            .ok_or(Error::Campo("id_habitacion", "Selecciona la sala o habitación de destino."))?;
        let unidad_origen = requerido(&datos, "unidad_origen", 24)?;
        let habitacion_origen = requerido(&datos, "habitacion_origen", 40)?;
        let empresa = sesion.empresa;
        transaccion_empresa(db, empresa, |db| {
            let (unidad, habitacion, codigo, ocupada): (String, String, String, bool) = db.exec_first(
                "SELECT c.unidad,c.habitacion,c.codigo,c.estado='ocupada' OR EXISTS (
                    SELECT 1 FROM hosp_estancias e WHERE e.id_empresa=c.id_empresa
                    AND e.id_cama=c.id AND e.egreso_at IS NULL)
                 FROM hosp_camas c WHERE c.id_empresa=? AND c.id=? FOR UPDATE",
                (empresa,cama),
            )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if ocupada {
                return Err(Error::Conflicto("La cama está ocupada. Gestiona el traslado desde la ficha de estancia."));
            }
            let (unidad_destino, habitacion_destino): (String, String) = db.exec_first(
                "SELECT unidad,nombre FROM hosp_habitaciones WHERE id_empresa=? AND id=?",
                (empresa,destino),
            )?.ok_or(Error::Campo("id_habitacion", "Selecciona una sala o habitación de esta empresa."))?;
            if unidad == unidad_destino && habitacion == habitacion_destino {
                return Ok(());
            }
            if unidad != unidad_origen || habitacion != habitacion_origen {
                return Err(Error::Conflicto("La ubicación de la cama cambió. Actualiza el mapa antes de moverla."));
            }
            if db.exec_first::<u64,_>(
                "SELECT id FROM hosp_camas WHERE id_empresa=? AND unidad=? AND habitacion=? AND codigo=?",
                (empresa,&unidad_destino,&habitacion_destino,&codigo),
            )?.is_some() {
                return Err(Error::Campo("id_habitacion", "Ya hay una cama con ese código en el destino."));
            }
            let marca = marca(db);
            db.exec_drop(&format!("UPDATE hosp_camas SET unidad=?,habitacion=?,updated_at={marca}
                WHERE id_empresa=? AND id=?"), (unidad_destino,habitacion_destino,empresa,cama))?;
            Ok(())
        })?;
        Ok(resultado_camas(&sesion, "Cama movida.", &format!("cama-{cama}")))
    }).await
}

async fn estado_cama(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(RECEPCION),true,move |db,sesion| {
        exigir(&sesion,CAMAS,"actualizar")?;
        let cama=id_ruta(&registro)?;
        let estado=opcion(&datos,"estado",mapa_camas::ESTADOS_OPERATIVOS)?;
        let anterior=texto(&datos,"estado_anterior",16)?;
        let empresa=sesion.empresa;
        transaccion_empresa(db,empresa,|db| {
            let actual = db.exec_first::<String,_>("SELECT estado FROM hosp_camas WHERE id_empresa=? AND id=? FOR UPDATE",(empresa,cama))?
                .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if db.exec_first::<u64,_>("SELECT id FROM hosp_estancias WHERE id_empresa=? AND id_cama=? AND egreso_at IS NULL",
                (empresa,cama))?.is_some() {
                return Err(Error::Campo("estado","Primero traslada o egresa al paciente que ocupa la cama."));
            }
            if anterior.is_some_and(|anterior| anterior != actual) {
                return Err(Error::Campo("estado","El estado de la cama cambió. Vuelve al mapa y actualiza la página."));
            }
            cambiar_cama(db,empresa,cama,estado)
        })?;
        Ok(resultado_camas(&sesion, "Estado de cama actualizado.", &format!("cama-{cama}")))
    }).await
}

async fn ficha(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),false,move |db,sesion| {
        exigir(&sesion,FICHA,"leer")?;
        let id=id_ruta(&registro)?;
        type Fila=(String,String,Option<String>,String,String,String,Option<String>,Option<String>,Option<String>,String,u64);
        let (paciente,identificacion,cama,unidad,ingreso,motivo,egreso,resumen_alta,tipo,procedencia,persona): Fila=db.exec_first(
            "SELECT TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),p.identificacion,CONCAT_WS(' · ',c.habitacion,c.codigo),
            e.unidad,CONCAT_WS('',e.ingreso_at),e.motivo,CASE WHEN e.egreso_at IS NOT NULL THEN CONCAT_WS('',e.egreso_at) END,
            e.resumen_alta,e.egreso,e.procedencia,e.id_persona FROM hosp_estancias e
            JOIN personas p ON p.id=e.id_persona LEFT JOIN hosp_camas c ON c.id_empresa=e.id_empresa AND c.id=e.id_cama
            WHERE e.id_empresa=? AND e.id=?",(sesion.empresa,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let mut html=inicio_ficha(&sesion,&unidad,"Ficha de estancia");
        let abrir=|texto:&str| cifrado.as_deref().and_then(|c| c.descifrar(texto,100_000).ok())
            .and_then(|bytes|String::from_utf8(bytes).ok()).unwrap_or_else(|| "Contenido cifrado no disponible.".into());
        let perfil = cifrado.as_deref().and_then(|cifrado| perfil::leer(db,cifrado,sesion.empresa,persona).ok())
            .map(|perfil| Value::Object(perfil.datos)).unwrap_or_default();
        let sexo = perfil["sexo"].as_str().map_or("Sin registrar",|sexo| etiqueta(perfil::SEXOS,sexo));
        let sangre = perfil["sangre"].as_str().unwrap_or("Sin registrar");
        let mut acciones = String::new();
        write!(acciones,r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{id}/formularios">Formularios clínicos</a>
            <a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{id}/consumos">Consumos y administración</a>"#).unwrap();
        if sesion.cuenta.permiso("ventas.documentos.index","leer") {
            write!(acciones,r#"<a class="amb-btn amb-btn-on-blue" href="{}/{id}">Cuenta administrativa</a>"#,super::cuenta::RUTA_ADMIN).unwrap();
        }
        if sesion.cuenta.permiso(RECEPCION,"leer") {
            acciones.push_str(r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/recepcion">Volver a Recepción</a>"#);
        }
        if unidad == "emergencia" && sesion.cuenta.permiso("hospitalizacion.servicios.emergencia","leer") {
            write!(acciones,r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/servicios/emergencia?estancia={id}">Abrir Emergencia</a>"#).unwrap();
        }
        let entrega_por_recibir=if egreso.is_none() { entrega_pendiente(db,id)? } else { None };
        if entrega_por_recibir.is_some() {
            write!(acciones,r##"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{id}?consulta=traslado#panel-consulta">Entrega clínica pendiente</a>"##).unwrap();
        }
        html.push_str(&super::vista::encabezado_estancia(&paciente, &[
            ("Unidad", nombre_unidad(&unidad)), ("Estado", if egreso.is_some() { "Egresada" } else { "Activa" }),
        ], &acciones, &super::filiacion::aviso_estancia(db,&sesion,id,&unidad,egreso.is_none())?));
        let mut resumen = String::from(r#"<section class="amb-panel amb-patient-details"><div class="amb-panel-head">
            <h2>Datos principales de la estancia</h2></div><div class="amb-patient-strip">"#);
        for (nombre,valor) in [
            ("Ingreso", listado::fecha_visible(&ingreso)),
            ("Unidad", e(nombre_unidad(&unidad))),
            ("Cama", e(cama.as_deref().filter(|v|!v.is_empty()).unwrap_or("Sin asignar"))),
            ("Procedencia", e(etiqueta(PROCEDENCIAS,&procedencia))),
            ("Identificación", e(&identificacion)),
            ("Sexo registrado", e(sexo)),
            ("Grupo sanguíneo", e(sangre)),
            ("Fuente de los datos", perfil["fuente"].as_str().map_or(String::new(),|fuente| e(etiqueta(perfil::FUENTES,fuente)))),
        ] {
            if !valor.is_empty() { write!(resumen,"<div><small>{nombre}</small><strong>{valor}</strong></div>").unwrap(); }
        }
        resumen.push_str(r#"</div></section><section class="amb-panel amb-visita"><div class="amb-panel-head"><h2>Resumen de la atención</h2></div>
            <dl class="amb-visita-datos hosp-estancia-resumen">"#);
        for (nombre, valor) in [
            ("Motivo del ingreso", e(&abrir(&motivo))),
            ("Egreso", egreso.as_deref().map_or_else(||"Estancia activa".into(),listado::fecha_visible)),
            ("Tipo de egreso", tipo.as_ref().map_or(String::new(),|t|e(etiqueta(EGRESOS,t)))),
            ("Resumen de alta", resumen_alta.as_ref().map_or(String::new(),|t|e(&abrir(t)))),
        ] {
            if !valor.is_empty() {
                write!(resumen,"<div><dt>{nombre}</dt><dd>{valor}</dd></div>").unwrap();
            }
        }
        resumen.push_str("</dl></section>");
        let vista = super::servicios::VistaEstancia::nueva(format!("/hospital/estancias/{id}"), &filtros);
        let traslado = egreso.is_none() && entrega_por_recibir.is_none() && sesion.cuenta.permiso(RECEPCION,"leer") && sesion.cuenta.permiso(RECEPCION,"actualizar");
        let alta = egreso.is_none() && entrega_por_recibir.is_none() && cifrado.is_some() && sesion.cuenta.permiso(ALTAS,"leer") && sesion.cuenta.permiso(ALTAS,"actualizar");
        let mut propias = vec![super::servicios::SeccionEstancia {
            clave: "traslado", titulo: "Movimientos y traslados", icono: "hospital",
            resumen: "Ingresos, camas y traslados de la estancia".into(), escritura: traslado,
        }];
        if sesion.cuenta.permiso(ALTAS,"leer") {
            propias.push(super::servicios::SeccionEstancia { clave: "alta", titulo: "Altas", icono: "file-earmark-text",
                resumen: if egreso.is_some() { "Egreso registrado" } else { "Estancia activa" }.into(), escritura: alta });
        }
        let mut editor = String::new();
        if traslado && vista.trabajo == Some("traslado") {
            let destino=filtros.get("destino").map(String::as_str)
                .filter(|destino| UNIDADES.iter().any(|(clave, _)| clave == destino));
            let mut opciones_cama=String::new();
            camas(&mut opciones_cama,db,sesion.empresa,destino)?;
            if opciones_cama.is_empty() {
                let mensaje=destino.map_or_else(|| "No hay camas disponibles.".to_owned(), |destino|
                    format!("No hay camas disponibles en {}.", etiqueta(UNIDADES,destino)));
                write!(editor,"<p>{}</p>",e(&mensaje)).unwrap();
            } else {
                write!(editor,r#"<form class="amb-form" method="post" action="/hospital/estancias/{id}/traslado">"#).unwrap();
                if let Some(destino)=destino {
                    write!(editor,r#"<input type="hidden" name="unidad_destino" value="{}">"#,e(destino)).unwrap();
                }
                if let Some(solicitud)=filtros.get("solicitud_cirugia").and_then(|v|v.parse::<u64>().ok()) {
                    write!(editor,r#"<input type="hidden" name="solicitud_cirugia" value="{solicitud}">"#).unwrap();
                }
                let cama=destino.map_or_else(|| "Cama de destino".to_owned(), |d|format!("Cama en {}",etiqueta(UNIDADES,d)));
                write!(editor,r#"<label>{}<select name="id_cama" required><option value="">Selecciona una cama disponible</option>
                    {opciones_cama}</select></label>"#,e(&cama)).unwrap();
                let requerido=if destino.is_some_and(|d|d!=unidad) {" required"} else {""};
                write!(editor,r#"<fieldset class="hosp-triaje-grupo"><legend>Entrega clínica al cambiar de unidad</legend>
                    <input type="hidden" name="entrega_estructurada" value="1">
                    <label>Estado clínico<select name="entrega_gravedad"{requerido}><option value="">Selecciona</option>"#).unwrap();
                opciones(&mut editor,GRAVEDAD_ENTREGA);
                write!(editor,r#"</select></label>
                    <label>Estado actual, resumen y alertas relevantes<textarea name="entrega_resumen" maxlength="4000"{requerido}></textarea></label>
                    <label>Acciones pendientes, responsables y plazos<textarea name="entrega_pendientes" maxlength="2000"{requerido}></textarea></label>
                    <label>Plan ante cambios o contingencias<textarea name="entrega_contingencia" maxlength="2000"{requerido}></textarea></label>
                    <label>Revisión de la medicación y cambios al traslado<textarea name="entrega_medicacion" maxlength="2000"></textarea></label>
                    </fieldset><button class="amb-btn hosp-btn-action" type="submit">Registrar traslado</button></form>"#).unwrap();
            }
        }
        if alta && vista.trabajo == Some("alta") {
            write!(editor,r#"<form class="amb-form" method="post" action="/hospital/estancias/{id}/egreso"><label>Tipo de egreso
                <select name="egreso" required><option value="">Selecciona</option>"#).unwrap();
            opciones(&mut editor,EGRESOS);
            editor.push_str(r#"</select></label><label>B. Resumen del cuadro clínico<textarea name="hosp_resumen" maxlength="12000" required></textarea></label>"#);
            for (clave, etiqueta) in CAMPOS_EPICRISIS {
                write!(editor,r#"<label>{etiqueta}<textarea name="hosp_epicrisis[{clave}]" maxlength="2000"></textarea></label>"#).unwrap();
            }
            editor.push_str(r#"<button class="amb-btn hosp-btn-action" type="submit">Registrar egreso</button></form>"#);
        }
        let mut lectura = String::new();
        if vista.consulta == Some("traslado") {
        let entregas:Vec<(u64,String,String,String,Option<String>,Option<String>,Option<String>)>=db.exec(
            "SELECT m.id,t.unidad_origen,m.unidad,t.contenido,u.name,t.confirmacion,
                    CASE WHEN t.recibido_at IS NOT NULL THEN CONCAT_WS('',t.recibido_at) END
             FROM hosp_movimientos m JOIN hosp_entregas_traslado t ON t.id_movimiento=m.id
             LEFT JOIN users u ON u.id=t.id_receptor WHERE m.id_estancia=? ORDER BY m.id DESC",(id,))?;
        for (movimiento,origen,destino,contenido,receptor,confirmacion,recibido) in entregas {
            let datos=cifrado.as_deref().and_then(|c|c.abrir(&contenido).ok()).unwrap_or_default();
            write!(lectura,r#"<article class="amb-record"><h3>Entrega clínica de {} a {}</h3>"#,
                e(nombre_unidad(&origen)),e(nombre_unidad(&destino))).unwrap();
            for (campo,titulo) in CAMPOS_ENTREGA {
                if let Some(valor)=datos[campo].as_str() { write!(lectura,"<p><strong>{titulo}</strong> {}</p>",e(valor)).unwrap(); }
            }
            if let Some(recibido)=recibido {
                let nota=confirmacion.and_then(|texto|cifrado.as_deref()?.abrir(&texto).ok());
                write!(lectura,"<p>Recepción confirmada · {} · {}</p>",e(receptor.as_deref().unwrap_or("Usuario sin identificar")),listado::fecha_visible(&recibido)).unwrap();
                if let Some(nota)=nota.as_ref().and_then(Value::as_str) { write!(lectura,"<p>{}</p>",e(nota)).unwrap(); }
            } else if entrega_por_recibir==Some(movimiento) && cifrado.is_some() &&
                sesion.cuenta.permiso(&super::servicios::permiso(&unidad),"actualizar") {
                write!(lectura,r#"<form class="amb-form" method="post" action="/hospital/estancias/{id}/traslados/{movimiento}/recibir">
                    <label>Síntesis del equipo receptor, acciones confirmadas y observaciones<textarea name="confirmacion" maxlength="2000" required></textarea></label>
                    <button type="submit" class="amb-btn hosp-btn-action">Confirmar recepción clínica</button></form>"#).unwrap();
            } else { lectura.push_str("<p>Recepción clínica pendiente</p>"); }
            lectura.push_str("</article>");
        }
        lectura.push_str(r#"<div class="amb-table-wrap"><table class="amb-table">
            <thead><tr><th>Fecha</th><th>Movimiento</th><th>Unidad</th><th>Desde</th><th>Hacia</th><th>Usuario</th></tr></thead><tbody>"#);
        type Movimiento=(String,String,String,Option<String>,Option<String>,String);
        let movimientos:Vec<Movimiento>=db.exec("SELECT CONCAT_WS('',m.created_at),m.tipo,m.unidad,a.codigo,d.codigo,u.name
            FROM hosp_movimientos m JOIN hosp_estancias e ON e.id=m.id_estancia JOIN users u ON u.id=m.id_usuario
            LEFT JOIN hosp_camas a ON a.id_empresa=e.id_empresa AND a.id=m.cama_anterior
            LEFT JOIN hosp_camas d ON d.id_empresa=e.id_empresa AND d.id=m.cama_destino
            WHERE e.id_empresa=? AND m.id_estancia=? ORDER BY m.id DESC",(sesion.empresa,id))?;
        for (fecha,evento,unidad,anterior,destino,actor) in movimientos {
            write!(lectura,"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                e(&fecha),e(&evento),e(nombre_unidad(&unidad)),e(anterior.as_deref().unwrap_or("—")),
                e(destino.as_deref().unwrap_or("—")),e(&actor)).unwrap();
        }
        lectura.push_str("</tbody></table></div>");
        } else if vista.consulta == Some("alta") && sesion.cuenta.permiso(ALTAS,"leer") {
            let estado = egreso.as_deref().map_or_else(|| "Estancia activa".into(), listado::fecha_visible);
            let clase = tipo.as_deref().map_or("Pendiente", |t| etiqueta(EGRESOS,t));
            write!(lectura, r#"<article class="amb-record hosp-registro-panel"><dl class="amb-measurements hosp-registro-datos">
                <div><dt>Egreso</dt><dd>{estado}</dd></div>"#).unwrap();
            super::servicios::campo_registro(&mut lectura, "Tipo de egreso", clase, "");
            lectura.push_str("</dl>");
            if let Some(nota)=resumen_alta.as_ref() {
                write!(lectura, r#"<div class="hosp-registro-resultado"><strong>Resumen de alta</strong>
                    <p class="hosp-registro-nota">{}</p></div>"#, e(&abrir(nota))).unwrap();
            }
            lectura.push_str("</article>");
        }
        super::servicios::espacio_estancia(db, &sesion, id, &unidad, egreso.is_none(), cifrado.as_deref(),
            None, &vista, &resumen, &propias, &editor, &lectura, &mut html)?;
        Ok(cerrar("Ficha de estancia",html))
    }).await
}

fn resultado(sesion: &Sesion, id: u64, mensaje: &str, ficha: bool) -> Response {
    if sesion.json {
        Json(json!({"message":mensaje,"data":{"id":id}})).into_response()
    } else {
        let url = if ficha {
            format!("/hospital/estancias/{id}")
        } else {
            "/hospital/recepcion".into()
        };
        Redirect::to(&url).into_response()
    }
}

pub(super) fn etiqueta<'a>(opciones: &[(&str, &'a str)], valor: &'a str) -> &'a str {
    opciones
        .iter()
        .find(|(clave, _)| *clave == valor)
        .map_or(valor, |(_, texto)| *texto)
}

pub(super) fn nombre_unidad(unidad:&str) -> &str {
    if unidad=="quirofano" { "Quirófano" } else { etiqueta(UNIDADES,unidad) }
}

pub(super) fn opciones(html: &mut String, opciones: &[(&str, &str)]) {
    for (clave, texto) in opciones {
        write!(html, r#"<option value="{clave}">{texto}</option>"#).unwrap();
    }
}

fn camas(html: &mut String, db: &mut Conexion, empresa: u64, unidad: Option<&str>) -> Result<(), Error> {
    let camas:Vec<(u64,String,String,String)>=db.exec("SELECT c.id,c.unidad,c.habitacion,c.codigo FROM hosp_camas c
        WHERE c.id_empresa=? AND COALESCE(?,'') IN ('',c.unidad) AND c.estado='disponible' AND NOT EXISTS
        (SELECT 1 FROM hosp_estancias e WHERE e.id_empresa=c.id_empresa AND e.id_cama=c.id AND e.egreso_at IS NULL)
        ORDER BY c.unidad,c.habitacion,c.codigo,c.id",(empresa,unidad))?;
    for (id, unidad, habitacion, codigo) in camas {
        write!(
            html,
            r#"<option value="{id}" data-unidad="{}">{} · {} · {}</option>"#,
            e(&unidad),
            e(etiqueta(UNIDADES, &unidad)),
            e(&habitacion),
            e(&codigo)
        )
        .unwrap();
    }
    Ok(())
}

pub(super) fn inicio(sesion: &Sesion, titulo: &str, volver: &str, etiqueta: &str) -> String {
    inicio_modulo(sesion, "", titulo, volver, etiqueta)
}

pub(super) fn controles(sesion: &Sesion, area: &str) -> String {
    let modulo = if area == "emergencia" { "emergencia" } else { "hospitalizacion" };
    let mut html = String::new();
    if sesion.usar_inertia(modulo) {
        crate::modulos::configuracion::vista::montar_administracion(&mut html, "Consulta", modulo);
    }
    html
}

pub(super) fn inicio_modulo(sesion: &Sesion, area: &str, titulo: &str, volver: &str, etiqueta: &str) -> String {
    let cabecera = cabecera_hospital(
        &sesion.cuenta.nombre,
        sesion.cuenta.permiso("ambulatorio.index", "leer"),
    );
    let portada = super::vista::portada_modulo(area, titulo, volver, etiqueta);
    let herramientas = controles(sesion, area);
    format!(r#"{cabecera}<main class="amb-main hosp-main">{portada}{herramientas}<section class="amb-panel hosp-module-panel">"#)
}

pub(super) fn inicio_ficha(sesion: &Sesion, area: &str, titulo: &str) -> String {
    let mut html = super::vista::entrada_listado(
        &sesion.cuenta.nombre,
        sesion.cuenta.permiso("ambulatorio.index", "leer"),
        area,
        titulo,
    ).replace("hosp-main--listado", "hosp-main--listado hosp-main--estancia");
    html.push_str(&controles(sesion, area));
    html
}

pub(super) fn cerrar(titulo: &str, mut html: String) -> Response {
    html.push_str("</section></main>");
    (
        [(header::CACHE_CONTROL, "private, no-store")],
        documento(titulo, html),
    )
        .into_response()
}
