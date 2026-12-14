use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::{
    modulos::{
        comercial::{compra, dominio::Ambito, venta},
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

use super::cifrado::CifradoClinico;
use super::hospital::{
    abierta, cerrar, exigir, id_valido, inicio_ficha, opciones, requerido, requerido_mayusculo, texto, texto_mayusculo,
};

#[path = "dosis.rs"]
mod dosis;
pub(super) use dosis::{conciliar_al_egreso,tiene_prescripcion_vigente};

pub(crate) const RUTA_ADMIN: &str = "/administracion/cuentas-hospitalarias";
const FICHA: &str = "hospitalizacion.ficha";
const VENTAS: &str = "ventas.documentos.index";
const TIPOS: &[(&str, &str)] = &[
    ("medicamento", "Medicamento administrado"),
    ("dieta", "Dieta entregada"),
    ("insumo", "Insumo utilizado"),
    ("servicio", "Servicio realizado"),
];
const TRAMITES: &[(&str, &str)] = &[
    ("solicitado", "Autorización solicitada"),
    ("autorizado", "Autorizado"),
    ("presentado", "Presentado al seguro"),
    ("observado", "Observado"),
    ("aceptado", "Aceptado por el seguro"),
    ("rechazado", "Rechazado"),
];

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/hospital/estancias/{id}/consumos",
            get(consumos).post(registrar),
        )
        .route("/hospital/consumos/productos", get(productos))
        .route("/hospital/estancias/{id}/consumos/dosis", post(dosis::programar))
        .route("/hospital/estancias/{id}/consumos/dosis/{dosis}/resultado", post(dosis::no_administrar))
        .route(RUTA_ADMIN, get(cuentas))
        .route(
            "/administracion/cuentas-hospitalarias/pagadores",
            get(buscar_pagadores),
        )
        .route("/administracion/cuentas-hospitalarias/{id}", get(cuenta))
        .route(
            "/administracion/cuentas-hospitalarias/{id}/revision/{cargo}",
            post(revisar),
        )
        .route(
            "/administracion/cuentas-hospitalarias/{id}/tramites",
            post(tramite),
        )
        .route(
            "/administracion/cuentas-hospitalarias/{id}/facturar",
            post(facturar),
        )
        .layer(DefaultBodyLimit::max(32 * 1024))
}

fn disponible(db: &mut Conexion, tabla: &str) -> Result<(), Error> {
    if !crate::modulos::panel::infraestructura::existe(db, tabla, None)? {
        return Err(Error::Conflicto(
            "Aplica la migración de cuenta y expediente hospitalario antes de usar este módulo.",
        ));
    }
    Ok(())
}

pub(super) fn estancia(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
) -> Result<(String, String, bool), Error> {
    db.exec_first(
        "SELECT CONCAT_WS(' ',p.nombre,p.apellido), e.unidad, e.egreso_at IS NULL
         FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona
         WHERE e.id_empresa=? AND e.id=?",
        (empresa, id),
    )?
    .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn area_captura<'a>(tipo: &str, origen: Option<&'a str>) -> Result<&'a str, Error> {
    match (tipo, origen) {
        ("medicamento", Some("farmacia")) => Ok("enfermeria"),
        ("dieta", Some("nutricion")) => Ok("nutricion"),
        (
            "insumo" | "servicio",
            Some(
                a @ ("laboratorio" | "imagenes" | "cirugia" | "emergencia" | "uci" | "ucin"
                | "odontologia" | "radioterapia" | "quimioterapia" | "banco-sangre"
                | "oncologia" | "interconsultas" | "hospitalizacion" | "enfermeria"
                | "ordenes"),
            ),
        ) => Ok(a),
        ("insumo" | "servicio", None) => Ok("enfermeria"),
        _ => Err(Error::Campo(
            "id_solicitud",
            "Selecciona una orden del servicio que corresponda al consumo.",
        )),
    }
}

const AREAS_CAPTURA: &[&str] = &[
    "enfermeria",
    "nutricion",
    "laboratorio",
    "imagenes",
    "cirugia",
    "emergencia",
    "uci",
    "ucin",
    "odontologia",
    "radioterapia",
    "quimioterapia",
    "banco-sangre",
    "oncologia",
    "interconsultas",
    "hospitalizacion",
    "ordenes",
];

fn puede_capturar(s: &Sesion, area: &str) -> bool {
    s.cuenta
        .permiso(&super::servicios::permiso(area), "actualizar")
}

pub(super) fn validar_producto(
    db: &mut Conexion,
    empresa: u64,
    producto: u64,
    inventariable: bool,
) -> Result<(), Error> {
    nombre_producto(db, empresa, producto, inventariable).map(|_| ())
}

pub(super) fn nombre_producto(db: &mut Conexion, empresa: u64, producto: u64, inventariable: bool) -> Result<String, Error> {
    let nombre = db.exec_first(
        "SELECT nombre FROM inv_productos WHERE id_empresa=? AND id=? AND activo AND (NOT ? OR tipo_producto='producto')",
        (empresa, producto, inventariable),
    )?;
    nombre.ok_or(Error::Campo(
        "id_producto",
        "El artículo debe estar activo y pertenecer al catálogo correspondiente.",
    ))
}

async fn productos(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado, headers, Acceso::Lectura("hospitalizacion.index"), false, move |db, s| {
        let farmacia = super::servicios::permiso("farmacia");
        let puede_prescribir = s.cuenta.permiso(&farmacia, "leer") && s.cuenta.permiso(&farmacia, "escribir");
        let puede_capturar = s.cuenta.permiso(FICHA, "leer")
            && AREAS_CAPTURA.iter().any(|area| puede_capturar(&s, area));
        if !puede_prescribir && !puede_capturar {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        let Some((patron,salto,inicial)) = crate::modulos::selectores::consulta(&q) else {
            return Ok(Json(json!({"results":[],"pagination":{"more":false}})).into_response());
        };
        let inventariable = q.get("inventariable").is_some_and(|v| v == "1");
        if inventariable && q.get("medicacion").is_some_and(|v| v == "1") {
            let alergias = if let Some(id) = q.get("estancia") {
                if !puede_prescribir { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
                let id = super::hospital::id_ruta(id)?;
                let cifrado = cifrado.as_deref().ok_or(Error::Conflicto("El perfil de alergias no está disponible."))?;
                alergias_estancia(db,cifrado,s.empresa,id)?
            } else { Vec::new() };
            let con_vademecum = tiene_vademecum(db)?;
            let (ficha, enlace) = if con_vademecum {
                ("v.presentacion,v.forma,v.concentracion,v.generico,v.comercial,v.composicion", "LEFT JOIN amb_vademecum v ON v.id=p.id_vademecum")
            } else {
                ("NULL,NULL,NULL,NULL,NULL,NULL", "")
            };
            type Medicamento = (u64,String,String,Option<String>,Option<String>,Option<String>,Option<String>,Option<String>,Option<String>);
            let sql = format!(
                "SELECT p.id,p.nombre,p.codigo,{ficha} FROM inv_productos p {enlace}
                 WHERE p.id_empresa=? AND p.activo AND p.tipo_producto='producto'
                 AND (? OR LOWER(p.codigo) LIKE ? ESCAPE '!' OR LOWER(p.nombre) LIKE ? ESCAPE '!')
                 ORDER BY p.nombre,p.id LIMIT ? OFFSET ?");
            let (mut desde, lote, mut omitir) = if alergias.is_empty() {(salto,21,0)} else {(0,100,salto)};
            let mut resultados = Vec::new();
            while resultados.len() < 21 {
                let filas: Vec<Medicamento> = db.exec(&sql,(s.empresa,inicial,&patron,&patron,lote,desde))?;
                let encontradas = filas.len() as u64;
                for (id,nombre,codigo,presentacion,forma,concentracion,generico,comercial,composicion) in filas {
                    if coincide_alergia(&alergias, [&nombre,generico.as_deref().unwrap_or(""),comercial.as_deref().unwrap_or(""),composicion.as_deref().unwrap_or("")]) { continue; }
                    if omitir > 0 { omitir -= 1; continue; }
                    resultados.push(json!({"id":id.to_string(),"text":nombre,"codigo":codigo,
                        "presentacion":presentacion,"forma":forma,"concentracion":concentracion}));
                    if resultados.len()==21 { break; }
                }
                if encontradas < lote { break; }
                desde += lote;
            }
            let mas = resultados.len() > 20;
            resultados.truncate(20);
            return Ok(Json(json!({"results":resultados,"pagination":{"more":mas}})).into_response());
        }
        let filas: Vec<(u64,String)> = db.exec(
            "SELECT id, CONCAT_WS(' · ',codigo,nombre) FROM inv_productos WHERE id_empresa=? AND activo
             AND (NOT ? OR tipo_producto='producto')
             AND (? OR LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!')
             ORDER BY nombre,id LIMIT 21 OFFSET ?", (s.empresa,inventariable,inicial,&patron,&patron,salto))?;
        let resultados: Vec<_> = filas.iter().take(20).map(|(id,nombre)| json!({"id":id.to_string(),"text":nombre})).collect();
        Ok(Json(json!({"results":resultados,"pagination":{"more":filas.len()>20}})).into_response())
    }).await
}

pub(super) fn tiene_vademecum(db: &mut Conexion) -> Result<bool, Error> {
    use crate::modulos::panel::infraestructura::existe;
    Ok(existe(db,"amb_vademecum",None)? && existe(db,"inv_productos",Some("id_vademecum"))?)
}

fn normalizar_alergeno(valor: &str) -> String {
    let normalizado: String = valor.chars().flat_map(char::to_lowercase).map(|c| match c {
        'á' | 'à' | 'ä' => 'a', 'é' | 'è' | 'ë' => 'e', 'í' | 'ì' | 'ï' => 'i',
        'ó' | 'ò' | 'ö' => 'o', 'ú' | 'ù' | 'ü' => 'u',
        c if c.is_alphanumeric() => c, _ => ' ',
    }).collect();
    normalizado.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn coincide_alergia<'a>(alergias: &[String], nombres: impl IntoIterator<Item=&'a str>) -> bool {
    !alergias.is_empty() && nombres.into_iter().filter(|nombre| !nombre.is_empty()).any(|nombre| {
        let nombre = format!(" {} ",normalizar_alergeno(nombre));
        alergias.iter().any(|alergia| nombre.contains(&format!(" {alergia} ")))
    })
}

#[cfg(test)]
mod pruebas_alergias {
    use super::*;

    #[test]
    fn reconoce_ingredientes_en_combinaciones_sin_confundir_fragmentos() {
        let alergias = vec![normalizar_alergeno("Ácido acetilsalicílico")];
        assert!(coincide_alergia(&alergias,["MARCA FICTICIA","ÁCIDO ACETILSALICÍLICO 100 MG + VITAMINA C"]));
        assert!(!coincide_alergia(&alergias,["ÁCIDO ASCÓRBICO"]));
        assert!(!coincide_alergia(&["cafe".into()],["CAFEÍNA"]));
    }
}

fn alergias_estancia(db: &mut Conexion,cifrado:&CifradoClinico,empresa:u64,estancia:u64) -> Result<Vec<String>, Error> {
    Ok(alergias_registradas(db,cifrado,empresa,estancia)?.iter()
        .map(|alergia| normalizar_alergeno(alergia)).filter(|a| !a.is_empty()).collect())
}

pub(super) fn alergias_registradas(db: &mut Conexion,cifrado:&CifradoClinico,empresa:u64,estancia:u64) -> Result<Vec<String>, Error> {
    let (_, contenido):(u64,Option<String>)=db.exec_first("SELECT h.id,p.contenido FROM hosp_estancias h
        LEFT JOIN persona_perfiles_clinicos p ON p.id_empresa=h.id_empresa AND p.id_persona=h.id_persona
        WHERE h.id_empresa=? AND h.id=?",(empresa,estancia))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let Some(contenido) = contenido else { return Ok(Vec::new()); };
    let perfil: Value = cifrado.abrir(&contenido).map_err(|_| Error::Conflicto("No se pudo comprobar el perfil de alergias."))?;
    Ok(perfil["alergias_hospitalarias"].as_array().into_iter().flatten()
        .filter_map(Value::as_str).map(str::trim).filter(|a| !a.is_empty()).map(str::to_owned).collect())
}

pub(super) fn comprobar_alergia(db:&mut Conexion,cifrado:&CifradoClinico,empresa:u64,estancia:u64,producto:u64,nombre:&str) -> Result<(),Error> {
    let alergias = alergias_estancia(db,cifrado,empresa,estancia)?;
    let ficha: Option<(String,Option<String>,String)> = if !alergias.is_empty() && tiene_vademecum(db)? {
        db.exec_first("SELECT v.generico,v.comercial,v.composicion FROM inv_productos p JOIN amb_vademecum v ON v.id=p.id_vademecum
            WHERE p.id_empresa=? AND p.id=?",(empresa,producto))?
    } else { None };
    let (generico,comercial,composicion) = ficha.unwrap_or_default();
    if coincide_alergia(&alergias,[nombre,generico.as_str(),comercial.as_deref().unwrap_or(""),composicion.as_str()]) {
        return Err(Error::Campo("id_producto","El medicamento coincide con una alergia registrada del paciente."));
    }
    Ok(())
}

async fn consumos(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),false,move |db,s| {
        exigir(&s,FICHA,"leer")?;
        disponible(db,"hosp_consumos")?;
        let (paciente,unidad,activa)=estancia(db,s.empresa,id)?;
        let ruta=format!("/hospital/estancias/{id}/consumos");
        let mut html=inicio_ficha(&s,&unidad,"Consumos de la estancia");
        let enlaces=format!(r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{id}">Ficha de estancia</a>"#);
        html.push_str(&super::vista::encabezado_estancia(&paciente,&[("Estancia",&id.to_string())],&enlaces,
            &super::filiacion::aviso_estancia(db,&s,id,&unidad,activa)?));
        let seleccion=q.get("solicitud").and_then(|v|v.parse::<u64>().ok());
        let dosis=q.get("dosis").and_then(|v|v.parse::<u64>().ok());
        let dosis_elegida=dosis::panel(&mut html,db,&s,id,activa,cifrado.as_deref(),seleccion,dosis,false)?;
        if activa && cifrado.is_some() && AREAS_CAPTURA.iter().any(|area| puede_capturar(&s,area)) {
            let clave=identificador().ok_or(Error::Base)?;
            write!(html,r#"<section class="amb-panel" id="registrar-consumo"><div class="amb-panel-head"><h2>Registrar ejecución</h2></div>
                <form class="amb-form p-3" method="post" action="{ruta}">
                <input type="hidden" name="clave" value="{clave}">
                <label>Tipo<select name="tipo" required>"#).unwrap();
            opciones(&mut html,TIPOS);
            html.push_str(r#"</select></label><label>Orden de la estancia<select name="id_solicitud"><option value="">Sin orden para insumo o servicio</option>"#);
            let seleccion=dosis_elegida.map(|(_,orden)|orden).or(seleccion);
            let ordenes: Vec<(u64,String,String)> = db.exec(
                "SELECT id,area,contenido FROM hosp_solicitudes WHERE id_estancia=? AND estado='completada'
                 ORDER BY CASE WHEN id=COALESCE(?,id) THEN 0 ELSE 1 END,id DESC LIMIT 200",(id,seleccion))?;
            let mut medicamento=None;
            for (orden,area,contenido) in ordenes {
                let habilitado=TIPOS.iter().filter_map(|(tipo,_)|area_captura(tipo,Some(&area)).ok()).any(|a|puede_capturar(&s,a));
                if habilitado {
                    let datos=cifrado.as_deref().and_then(|c|c.abrir(&contenido).ok()).unwrap_or_default();
                    let titulo=datos["titulo"].as_str().unwrap_or(&area);
                    let elegido=if seleccion==Some(orden) {" selected"} else {""};
                    if seleccion == Some(orden) && area == "farmacia"
                        && let Some(producto)=datos["id_producto"].as_u64() {
                        medicamento=Some((producto,titulo.to_owned()));
                    }
                    write!(html,r#"<option value="{orden}"{elegido}>#{orden} · {} · {}</option>"#,e(&area),e(titulo)).unwrap();
                }
            }
            html.push_str("</select></label>");
            if let Some((dosis,_))=dosis_elegida {
                write!(html,r#"<input type="hidden" name="id_dosis" value="{dosis}">"#).unwrap();
            } else {
                html.push_str("<p>Para administrar un medicamento, abre la dosis programada desde la lista.</p>");
            }
            html.push_str(r#"<label>Producto o servicio del catálogo
                <select name="id_producto" data-select2-url="/hospital/consumos/productos" data-select2-min="0" required><option value="">Buscar por nombre o código</option>"#);
            if let Some((producto,nombre))=medicamento.as_ref() {
                write!(html,r#"<option value="{producto}" selected>{}</option>"#,e(nombre)).unwrap();
            }
            html.push_str(r#"</select></label>
                <label>Cantidad en la unidad del catálogo<input name="cantidad" type="number" min="0.001" max="1000000" step="0.001" required></label>"#);
            write!(html,r#"<details{}><summary>Datos de administración de medicamentos</summary>
                    <label>Dosis administrada y unidad<input name="dosis" maxlength="100" data-hosp-conservar-texto></label>
                    <label>Vía de administración<input name="via" maxlength="80"></label>
                    <label>Fecha y hora de administración<input type="datetime-local" name="administrado_en"></label>
                </details>
                <label>Constancia clínica<textarea name="detalle" maxlength="2000"></textarea></label>
                <button class="amb-btn hosp-btn-action" type="submit">{}</button></form></section>"#,
                if medicamento.is_some() {" open"} else {""},
                if medicamento.is_some() {"Registrar administración"} else {"Registrar consumo"}).unwrap();
        }
        type Registro=(String,String,String,u64,String,Option<String>,Option<String>,Option<u64>);
        let filas: Vec<Registro>=db.exec(
            "SELECT c.tipo,c.area,p.nombre,c.cantidad_milesimas,CONCAT_WS('',c.created_at),c.detalle,u.name,c.id_solicitud
             FROM hosp_consumos c JOIN inv_productos p ON p.id=c.id_producto AND p.id_empresa=?
             LEFT JOIN users u ON u.id=c.id_usuario
             WHERE c.id_estancia=? ORDER BY c.id DESC LIMIT 100",(s.empresa,id))?;
        html.push_str(r#"<section class="amb-panel"><div class="amb-panel-head"><h2>Últimos consumos registrados</h2></div><div class="hosp-panel-contenido">"#);
        for (tipo,area,nombre,cantidad,fecha,detalle,registrado_por,orden) in filas {
            if !s.cuenta.permiso(&super::servicios::permiso(&area), "leer") {
                continue;
            }
            let datos=detalle.and_then(|d|cifrado.as_deref()?.abrir(&d).ok()).unwrap_or_default();
            let nota=datos.as_str().or_else(||datos["nota"].as_str()).unwrap_or_default();
            write!(html,r#"<article class="amb-record"><strong>{}</strong><p>{} · {}</p>"#,
                e(&nombre),super::hospital::etiqueta(TIPOS,&tipo),decimal(cantidad,3)).unwrap();
            if let Some(momento)=datos["administrado_en"].as_str() {
                write!(html,"<p>Administrado el {} · {} · {}</p>",e(&super::listado::fecha_visible(momento)),
                    e(datos["dosis"].as_str().unwrap_or_default()),e(datos["via"].as_str().unwrap_or_default())).unwrap();
            }
            write!(html,"<p>Registro: {} · {}</p>",e(&super::listado::fecha_visible(&fecha)),
                e(registrado_por.as_deref().unwrap_or("Usuario sin identificar"))).unwrap();
            if let Some(orden)=orden { write!(html,"<p>Orden #{orden}</p>").unwrap(); }
            if !nota.is_empty() { write!(html,"<p>{}</p>",e(nota)).unwrap(); }
            html.push_str("</article>");
        }
        html.push_str("</div></section>");
        Ok(cerrar("Consumos de la estancia",html))
    }).await
}

async fn registrar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    solicitud: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(solicitud).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),true,move |db,s| {
        exigir(&s,FICHA,"leer")?;
        disponible(db,"hosp_consumos")?;
        let clave=requerido(&datos,"clave",36)?;
        if !uuid_valido(clave){ return Err(Error::Campo("clave","Vuelve a abrir el formulario.")); }
        let tipo=super::hospital::opcion(&datos,"tipo",TIPOS)?;
        let producto=id_valido(&datos["id_producto"],"id_producto")?.ok_or(Error::Campo("id_producto","Selecciona un producto."))?;
        let orden=id_valido(&datos["id_solicitud"],"id_solicitud")?;
        let dosis=id_valido(&datos["id_dosis"],"id_dosis")?;
        if dosis.is_some() && tipo!="medicamento" {
            return Err(Error::Campo("tipo","Una dosis programada corresponde a un medicamento."));
        }
        let cantidad=importe(&datos,"cantidad",3,1_000_000_000)?;
        let mut nota=datos_consumo(&datos,tipo)?;
        let pauta = if tipo=="medicamento" && !datos["cantidad_pauta"].is_null() {
            let pauta = importe(&datos,"cantidad_pauta",3,1_000_000_000)?;
            if let Some(nota) = &mut nota { nota["cantidad_pauta_milesimas"] = json!(pauta); }
            Some(pauta)
        } else { None };
        let cifrado = cifrado.as_deref().ok_or(Error::Conflicto("Falta configurar el cifrado clínico."))?;
        transaccion_empresa(db,s.empresa,|db| {
            estancia(db,s.empresa,id)?;
            let origen: Option<(String,String,String)> = match orden {
                Some(orden)=>Some(db.exec_first("SELECT area,contenido,estado FROM hosp_solicitudes WHERE id=? AND id_estancia=? AND (estado='completada' OR (area='farmacia' AND estado='en_atencion' AND ?)) FOR UPDATE",(orden,id,tipo=="medicamento"))?
                    .ok_or(Error::Campo("id_solicitud","La orden debe pertenecer a la estancia y estar completada."))?),
                None=>None,
            };
            let area=area_captura(tipo,origen.as_ref().map(|(area,_,_)|area.as_str()))?;
            exigir(&s,&super::servicios::permiso(area),"actualizar")?;
            type Registro = (u64,String,u64,Option<u64>,u64,Option<String>,Option<u64>);
            let anterior: Option<Registro>=db.exec_first(
                "SELECT c.id_usuario,c.tipo,c.cantidad_milesimas,c.id_solicitud,c.id_producto,c.detalle,d.id
                 FROM hosp_consumos c LEFT JOIN hosp_dosis_programadas d ON d.id_consumo=c.id
                 WHERE c.id_estancia=? AND c.clave=?",(id,clave))?;
            if let Some((actor,registrado,unidades,referencia,articulo,detalle,dosis_guardada))=anterior {
                let detalle = detalle.map(|dato| cifrado.abrir(&dato).map_err(|_|Error::Base)).transpose()?.map(|mut dato| {
                    if let Some(texto)=dato.as_str() { return json!(texto.to_uppercase()); }
                    super::hospital::normalizar_campos_guardados(&mut dato,&["nota","via"]);
                    dato
                });
                if actor==s.cuenta.usuario.id && registrado==tipo && unidades==cantidad && referencia==orden
                    && articulo==producto && detalle==nota && dosis_guardada==dosis {
                    return Ok(());
                }
                return Err(Error::Conflicto("La clave de registro ya corresponde a otro consumo."));
            }
            abierta(db,s.empresa,id)?;
            validar_producto(db,s.empresa,producto,matches!(tipo,"medicamento"|"insumo"))?;
            if tipo == "medicamento" && let Some((_,contenido,estado)) = &origen {
                dosis::validar_para_administracion(db,dosis,orden)?;
                let prescripcion = cifrado.abrir(contenido).map_err(|_|Error::Base)?;
                if prescripcion["destino_medicamento"] == "paciente" {
                    return Err(Error::Conflicto("Esta prescripción está indicada para entrega al alta."));
                }
                if let Some(orden) = orden {
                    super::dispensacion::validar_entrega_enfermeria(db,orden)?;
                    if let Some(saldo) = super::dispensacion::saldo_recibido(db,orden)? {
                        let aplicada = pauta.ok_or(Error::Campo("cantidad_pauta","Indica la cantidad aplicada en la unidad de la prescripción desde Enfermería."))?;
                        if aplicada > saldo {
                            return Err(Error::Conflicto("La cantidad aplicada supera el saldo recibido disponible."));
                        }
                    } else if estado != "completada" || pauta.is_some() {
                        return Err(Error::Conflicto("La orden debe estar dispensada para administrar la dosis."));
                    }
                }
                match prescripcion["id_producto"].as_u64() {
                    Some(prescrito) if prescrito == producto => (),
                    Some(_) => return Err(Error::Campo("id_producto","Selecciona el medicamento indicado en la prescripción.")),
                    None => return Err(Error::Campo("id_solicitud","La orden anterior no identifica el medicamento del catálogo. Registra una prescripción vinculada.")),
                }
            }
            let nota=nota.as_ref().map(|nota| cifrado.sellar_valor(nota).map_err(|_|Error::Base)).transpose()?;
            let marca=marca(db);
            let consumo=crate::modulos::empresas::insertar_id(db,&format!("INSERT INTO hosp_consumos (id_estancia,id_solicitud,id_usuario,id_producto,clave,tipo,area,cantidad_milesimas,detalle,created_at,updated_at)
                VALUES (?,?,?,?,?,?,?,?,?,{marca},{marca})"),(id,orden,s.cuenta.usuario.id,producto,clave,tipo,area,cantidad,nota.as_deref()))?;
            if let Some(pauta) = pauta {
                db.exec_drop("UPDATE hosp_consumos SET cantidad_pauta_milesimas=? WHERE id=?",(pauta,consumo))?;
            }
            if let Some(dosis)=dosis {
                db.exec_drop(&format!("UPDATE hosp_dosis_programadas SET estado='administrada',id_consumo=?,id_responsable=?,resuelta_at={marca} WHERE id=?"),
                    (consumo,s.cuenta.usuario.id,dosis))?;
            }
            Ok(())
        })?;
        let destino=if tipo=="medicamento" && datos["regreso"]=="enfermeria" {
            dosis::regreso_enfermeria(id)
        } else { format!("/hospital/estancias/{id}/consumos") };
        Ok(Redirect::to(&destino).into_response())
    }).await
}

pub(super) fn medicacion_enfermeria(html:&mut String,db:&mut Conexion,s:&Sesion,id:u64,activa:bool,cifrado:Option<&CifradoClinico>,elegida:Option<u64>) -> Result<(),Error> {
    if crate::modulos::panel::infraestructura::existe(db,"hosp_dosis_programadas",None)? {
        dosis::panel(html,db,s,id,activa,cifrado,None,elegida,true)?;
    } else {
        html.push_str("<p>La programación de medicamentos aún no está habilitada para esta instalación.</p>");
    }
    Ok(())
}

fn datos_consumo(datos:&Value,tipo:&str)->Result<Option<Value>,Error> {
    let nota=texto_mayusculo(datos,"detalle",2000)?;
    let dosis=texto(datos,"dosis",100)?;
    let via=texto_mayusculo(datos,"via",80)?;
    let momento=texto(datos,"administrado_en",16)?;
    if tipo=="medicamento" {
        let dosis=dosis.ok_or(Error::Campo("dosis","Indica la dosis y su unidad."))?;
        let via=via.ok_or(Error::Campo("via","Indica la vía de administración."))?;
        let momento=momento.filter(|v|super::servicios::fecha_hora_valida(v))
            .ok_or(Error::Campo("administrado_en","Indica la fecha y hora de administración."))?;
        return Ok(Some(json!({"nota":nota,"dosis":dosis,"via":via,"administrado_en":momento})));
    }
    if dosis.is_some() || via.is_some() || momento.is_some() {
        return Err(Error::Campo("dosis","Los datos de administración corresponden a medicamentos."));
    }
    Ok(nota.map(|nota|json!(nota)))
}

fn importe(datos: &Value, campo: &'static str, escala: u32, maximo: u64) -> Result<u64, Error> {
    compra::numero(datos.get(campo), escala)
        .filter(|n| (1..=maximo).contains(n))
        .ok_or(Error::Campo(
            campo,
            "Ingresa un importe dentro del límite indicado.",
        ))
}

fn decimal(n: u64, escala: u32) -> String {
    let base = 10u64.pow(escala);
    format!("{}.{:0ancho$}", n / base, n % base, ancho = escala as usize)
}

async fn cuentas(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Lectura(VENTAS),false,move |db,s| {
        disponible(db,"hosp_consumos")?;
        let buscar=q.get("q").map_or("",String::as_str).trim();
        if buscar.chars().count()>120 {return Err(Error::Campo("q","Busca por un texto de hasta 120 caracteres."));}
        let pagina=q.get("pagina").and_then(|v|v.parse::<u32>().ok()).unwrap_or(1).clamp(1,10000);
        let patron=crate::modulos::selectores::patron(buscar);
        let filas:Vec<(u64,String,String,bool,u64)>=db.exec("SELECT h.id, CONCAT_WS(' ',p.nombre,p.apellido),
            COALESCE(p.identificacion,''), h.egreso_at IS NULL,
            (SELECT COUNT(*) FROM hosp_consumos c WHERE c.id_estancia=h.id AND c.estado IN ('pendiente','revisado','facturado'))
            FROM hosp_estancias h JOIN personas p ON p.id=h.id_persona
            WHERE h.id_empresa=? AND (LOWER(CONCAT_WS(' ',p.nombre,p.apellido)) LIKE ? ESCAPE '!' OR LOWER(p.identificacion) LIKE ? ESCAPE '!')
            ORDER BY h.id DESC LIMIT 31 OFFSET ?",(s.empresa,&patron,&patron,(pagina-1)*30))?;
        let mut html=crate::modulos::panel::presentacion::cabecera_listado("Cuentas hospitalarias","Administración · Consumos por estancia","bi-receipt","");
        write!(html,r#"<section class="card"><form class="card-header d-flex gap-2" method="get"><input class="form-control" name="q" type="search" aria-label="Buscar paciente" placeholder="Nombre o identificación" value="{}"><button class="btn btn-primary">Buscar</button></form>
            <div class="table-responsive"><table class="table table-hover mb-0"><thead><tr><th>Paciente</th><th>Identificación</th><th>Estancia</th><th>Consumos</th><th>Acción</th></tr></thead><tbody>"#,e(buscar)).unwrap();
        for (id,nombre,documento,activa,consumos) in filas.iter().take(30) {
            write!(html,r#"<tr><td>{}</td><td>{}</td><td>#{id} · {}</td><td>{consumos}</td><td><a href="{RUTA_ADMIN}/{id}">Ver cuenta</a></td></tr>"#,
                e(nombre),e(documento),if *activa {"Activa"} else {"Egresada"}).unwrap();
        }
        if filas.is_empty(){html.push_str(r#"<tr><td colspan="5">No hay estancias para la búsqueda.</td></tr>"#);}
        write!(html,r#"</tbody></table></div><form class="card-footer d-flex gap-2" method="get"><input type="hidden" name="q" value="{}">"#,e(buscar)).unwrap();
        if pagina>1 {write!(html,r#"<button class="btn btn-outline-secondary" name="pagina" value="{}">Anterior</button>"#,pagina-1).unwrap();}
        if filas.len()>30 {write!(html,r#"<button class="btn btn-outline-secondary" name="pagina" value="{}">Siguiente</button>"#,pagina+1).unwrap();}
        html.push_str("</form></section>");
        s.pagina(db,"Cuentas hospitalarias","hospitalizacion.cuentas",&html)
    }).await
}

type Pagador = (u64, String, String);

async fn buscar_pagadores(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Permiso(VENTAS,"actualizar"), false, move |db, s| {
        let Some((patron,salto,inicial)) = crate::modulos::selectores::consulta(&q) else {
            return Ok(Json(json!({"results":[],"pagination":{"more":false}})).into_response());
        };
        let filas: Vec<(u64,String)> = db.exec(
            "SELECT c.id, CONCAT_WS(' · ',p.identificacion,CONCAT_WS(' ',p.nombre,p.apellido))
             FROM erp_clientes c JOIN personas p ON p.id=c.id_persona
             WHERE c.id_empresa=? AND c.activo AND c.deleted_at IS NULL
             AND (? OR LOWER(p.identificacion) LIKE ? ESCAPE '!' OR LOWER(CONCAT_WS(' ',p.nombre,p.apellido)) LIKE ? ESCAPE '!')
             ORDER BY p.nombre,p.apellido,c.id LIMIT 21 OFFSET ?", (s.empresa,inicial,&patron,&patron,salto))?;
        let resultados: Vec<_> = filas.iter().take(20).map(|(id,nombre)| json!({"id":id.to_string(),"text":nombre})).collect();
        Ok(Json(json!({"results":resultados,"pagination":{"more":filas.len()>20}})).into_response())
    }).await
}

fn pagadores(db: &mut Conexion, empresa: u64, id: u64) -> Result<Vec<Pagador>, Error> {
    Ok(db.exec("SELECT cl.id, CONCAT_WS(' ',p.nombre,p.apellido),
        CASE WHEN p.id=h.id_persona THEN 'paciente' ELSE t.estado END
        FROM hosp_estancias h JOIN erp_clientes cl ON cl.id_empresa=h.id_empresa
        JOIN personas p ON p.id=cl.id_persona LEFT JOIN hosp_tramites t ON t.id=(
            SELECT MAX(x.id) FROM hosp_tramites x WHERE x.id_estancia=h.id AND x.id_pagador=cl.id AND x.id_factura IS NULL)
        WHERE h.id_empresa=? AND h.id=? AND cl.activo AND cl.deleted_at IS NULL
        AND (p.id=h.id_persona OR t.estado='autorizado') ORDER BY cl.id",(empresa,id))?)
}

fn opciones_pagador(html: &mut String, pagadores: &[Pagador], actual: Option<u64>) {
    html.push_str(r#"<option value="">Seleccionar pagador</option>"#);
    for (id, nombre, tipo) in pagadores {
        let seleccionado = if actual == Some(*id) { " selected" } else { "" };
        write!(
            html,
            r#"<option value="{id}"{seleccionado}>{} · {}</option>"#,
            e(nombre),
            if tipo == "paciente" {
                "Paciente"
            } else {
                "Seguro autorizado"
            }
        )
        .unwrap();
    }
}

async fn cuenta(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Lectura(VENTAS),false,move |db,s| {
        disponible(db,"hosp_consumos")?;
        let (paciente,_,_)=estancia(db,s.empresa,id)?;
        let ruta=format!("{RUTA_ADMIN}/{id}");
        let mut html=crate::modulos::panel::presentacion::cabecera_listado(&paciente,&format!("Cuenta de la estancia #{id}"),"bi-receipt",
            &format!(r#"<a class="btn btn-outline-secondary" href="{RUTA_ADMIN}">Volver a cuentas</a>"#));
        let editar=s.cuenta.permiso(VENTAS,"actualizar");
        let puede_emitir=s.cuenta.permiso(VENTAS,"escribir");
        let sucursal=s.sucursal_disponible(db)?.unwrap_or(0);
        if (editar || puede_emitir) && sucursal == 0 {
            html.push_str(r#"<p class="alert alert-info">Selecciona la <a href="/configuraciones/contexto-operativo">sucursal de trabajo</a> para revisar y facturar cargos.</p>"#);
        }
        let emitir=puede_emitir && sucursal>0;
        let pagadores=pagadores(db,s.empresa,id)?;
        let (pendientes,revisados,omitidos): (u64,u64,u64) = db.exec_first(
            "SELECT COUNT(CASE WHEN estado='pendiente' THEN 1 END),COUNT(CASE WHEN estado='revisado' THEN 1 END),
             COUNT(CASE WHEN estado='omitido' THEN 1 END) FROM hosp_consumos WHERE id_estancia=?", (id,))?.unwrap_or_default();
        let (facturas,anuladas,total): (u64,u64,String) = db.exec_first(
            "SELECT COUNT(CASE WHEN d.anulado_at IS NULL THEN 1 END),COUNT(CASE WHEN d.anulado_at IS NOT NULL THEN 1 END),
             CONCAT_WS('',COALESCE(SUM(CASE WHEN d.anulado_at IS NULL THEN d.total ELSE 0 END),0))
             FROM com_documentos d JOIN (SELECT DISTINCT id_factura FROM hosp_consumos WHERE id_estancia=? AND id_factura IS NOT NULL) f ON f.id_factura=d.id
             WHERE d.id_empresa=?", (id,s.empresa))?.ok_or(Error::Base)?;
        let total = total.parse().map_err(|_| Error::Base)?;
        write!(html,r#"<div class="card card-body mb-3"><div class="d-flex flex-wrap gap-3">
            <span>Pendientes <strong>{pendientes}</strong></span><span>Aprobados <strong>{revisados}</strong></span>
            <span>Omitidos <strong>{omitidos}</strong></span><span>Facturas vigentes <strong>{facturas}</strong></span>
            <span>Anuladas <strong>{anuladas}</strong></span><span>Total facturado vigente <strong>USD {}</strong></span></div></div>"#,decimal(total,2)).unwrap();
        let bodegas:Vec<(u64,String)>=db.exec("SELECT id,nombre FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND activo ORDER BY nombre",(s.empresa,sucursal))?;
        let pagina=q.get("pagina").and_then(|v|v.parse::<u32>().ok()).unwrap_or(1).clamp(1,10000);
        type Fila=(u64,String,String,u64,String,Option<u64>,Option<u64>,Option<u64>,Option<u64>,Option<u64>,Option<String>);
        let filas:Vec<Fila>=db.exec("SELECT c.id,c.tipo,p.nombre,c.cantidad_milesimas,c.estado,c.precio_diezmilesimas,c.id_pagador,c.id_bodega,c.id_factura,
            (SELECT x.cantidad FROM inv_existencias x WHERE x.id_empresa=p.id_empresa AND x.id_producto=p.id AND x.id_bodega=c.id_bodega),c.motivo_revision
            FROM hosp_consumos c JOIN inv_productos p ON p.id=c.id_producto AND p.id_empresa=?
            WHERE c.id_estancia=? ORDER BY c.id DESC LIMIT 51 OFFSET ?",(s.empresa,id,(pagina-1)*50))?;
        html.push_str(r#"<section class="card mb-3"><h2 class="card-header h5">Consumos y revisión</h2><div class="table-responsive">
            <table class="table table-hover align-middle mb-0"><thead><tr><th>Producto o servicio</th><th>Cantidad</th><th>Estado</th><th>Revisión o factura</th></tr></thead><tbody>"#);
        for (cargo,tipo,nombre,cant,estado,precio,pagador,bodega,factura,stock,motivo) in filas.iter().take(50){
            write!(html,r#"<tr><td><strong>{}</strong><div class="small text-body-secondary">{}</div></td><td>{}</td><td>{}</td><td>"#,
                e(nombre),super::hospital::etiqueta(TIPOS,tipo),decimal(*cant,3),e(estado)).unwrap();
            if let Some(factura)=factura {
                write!(html,r#"<a href="/ventas/documentos/{factura}">Abrir factura y trazabilidad</a>"#).unwrap();
            } else {
                if let Some(stock)=stock {write!(html,"<p>Disponible en bodega: {}</p>",decimal(*stock,3)).unwrap();}
                if let Some(motivo)=motivo {write!(html,"<p>{}</p>", e(motivo)).unwrap();}
                if editar && sucursal>0 && estado!="omitido" {
                    write!(html,r#"<details><summary>Revisar cargo</summary><form class="d-flex flex-wrap gap-2 align-items-end" method="post" action="{ruta}/revision/{cargo}">
                        <label>Precio unitario USD<input class="form-control" type="number" name="precio" min="0.0001" step="0.0001" value="{}"></label>
                        <label>Pagador<select class="form-select" name="id_pagador">"#,precio.map(|p|decimal(p,4)).unwrap_or_default()).unwrap();
                    opciones_pagador(&mut html,&pagadores,*pagador);
                    html.push_str(r#"</select></label><label>Bodega<select class="form-select" name="id_bodega"><option value="">Sin bodega</option>"#);
                    for (id,nombre) in &bodegas {
                        let select=if Some(*id)==*bodega {" selected"} else {""};
                        write!(html,r#"<option value="{id}"{select}>{}</option>"#,e(nombre)).unwrap();
                    }
                    html.push_str(r#"</select></label><label>Motivo para omitir<input class="form-control" name="motivo" maxlength="255"></label>
                        <button class="btn btn-primary" name="accion" value="aprobar">Aprobar</button>
                        <button class="btn btn-outline-secondary" name="accion" value="omitir">Omitir con motivo</button></form></details>"#);
                }
            }
            html.push_str("</td></tr>");
        }
        if filas.is_empty(){html.push_str(r#"<tr><td colspan="4">Todavía no hay consumos.</td></tr>"#);}
        html.push_str("</tbody></table></div><div class=\"card-footer d-flex gap-2\">");
        if pagina>1 {write!(html,r#"<a class="btn btn-outline-secondary" href="{ruta}?pagina={}">Anterior</a>"#,pagina-1).unwrap();}
        if filas.len()>50 {write!(html,r#"<a class="btn btn-outline-secondary" href="{ruta}?pagina={}">Siguiente</a>"#,pagina+1).unwrap();}
        html.push_str("</div></section>");
        if emitir && !pagadores.is_empty() {
            let clave=identificador().ok_or(Error::Base)?;
            write!(html,r#"<section class="card mb-3"><h2 class="card-header h5">Facturar cargos aprobados por pagador</h2>
                <form class="card-body d-flex flex-wrap align-items-end gap-3" method="post" action="{ruta}/facturar">
                <input type="hidden" name="clave" value="{clave}"><label>Pagador<select name="id_pagador" class="form-select" required>"#).unwrap();
            opciones_pagador(&mut html,&pagadores,None);
            html.push_str(r#"</select></label><label>Forma de pago<select name="forma_pago" class="form-select" required>"#);
            opciones(&mut html,&compra::PAGOS);
            html.push_str(r#"</select></label><label>Plazo en días<input class="form-control" type="number" name="plazo_dias" min="0" max="3650" value="0"></label><button class="btn btn-primary">Registrar factura agrupada</button></form></section>"#);
        }
        dibujar_tramites(db,&s,id,&ruta,&mut html,editar)?;
        s.pagina(db,"Cuenta hospitalaria","hospitalizacion.cuentas",&html)
    }).await
}

async fn revisar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, cargo)): Path<(u64, u64)>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTAS,"actualizar"),true,move |db,s|{
        let sucursal=s.sucursal()?;
        disponible(db,"hosp_consumos")?;
        transaccion_empresa(db,s.empresa,|db|{
            estancia(db,s.empresa,id)?;
            let tipo:String=db.exec_first("SELECT p.tipo_producto FROM hosp_consumos c JOIN inv_productos p ON p.id=c.id_producto AND p.id_empresa=?
                WHERE c.id_estancia=? AND c.id=? AND c.id_factura IS NULL AND c.estado IN ('pendiente','revisado') FOR UPDATE",(s.empresa,id,cargo))?
                .ok_or(Error::Conflicto("El cargo ya fue facturado, omitido o no está disponible."))?;
            let marca=marca(db);
            match datos["accion"].as_str(){
                Some("omitir")=>{
                    let motivo=requerido_mayusculo(&datos,"motivo",255)?;
                    db.exec_drop(&format!("UPDATE hosp_consumos SET estado='omitido',motivo_revision=?,id_revisor=?,updated_at={marca} WHERE id=?"),
                        (motivo,s.cuenta.usuario.id,cargo))?;
                }
                Some("aprobar")=>{
                    let precio=importe(&datos,"precio",4,1_000_000_000_000)?;
                    let pagador=id_valido(&datos["id_pagador"],"id_pagador")?
                        .ok_or(Error::Campo("id_pagador","Selecciona un pagador."))?;
                    if !pagadores(db,s.empresa,id)?.iter().any(|(p,_,_)|*p==pagador){
                        return Err(Error::Campo("id_pagador","El pagador debe ser el paciente registrado o un seguro autorizado."));
                    }
                    let bodega=id_valido(&datos["id_bodega"],"id_bodega")?;
                    if (tipo=="producto")!=bodega.is_some() {return Err(Error::Campo("id_bodega","Selecciona bodega solo para productos inventariables."));}
                    if let Some(bodega)=bodega {
                        if db.exec_first::<u64,_>("SELECT id FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND id=? AND activo",
                            (s.empresa,sucursal,bodega))?.is_none(){
                            return Err(Error::Campo("id_bodega","Selecciona una bodega activa de la sucursal."));
                        }
                    }
                    db.exec_drop(&format!("UPDATE hosp_consumos SET estado='revisado',precio_diezmilesimas=?,id_pagador=?,id_bodega=?,id_revisor=?,updated_at={marca} WHERE id=?"),
                        (precio,pagador,bodega,s.cuenta.usuario.id,cargo))?;
                }
                _=>return Err(Error::Campo("accion","Selecciona una acción de revisión.")),
            }
            Ok(())
        })?;
        Ok(Redirect::to(&format!("{RUTA_ADMIN}/{id}")).into_response())
    }).await
}

async fn facturar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let fiscal = estado.fiscal;
    let proyecto = estado.raiz_proyecto.clone();
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(VENTAS,"escribir"),true,move |db,s|{
        disponible(db,"hosp_consumos")?;
        let (hoy,_)=fecha(db)?;
        let ambito=Ambito {empresa:s.empresa,sucursal:s.sucursal()?,periodo:s.periodo(db)?};
        let clave=requerido(&datos,"clave",36)?;
        if !uuid_valido(clave){return Err(Error::Campo("clave","Vuelve a abrir la cuenta."));}
        let pagador=id_valido(&datos["id_pagador"],"id_pagador")?.ok_or(Error::Campo("id_pagador","Selecciona un pagador."))?;
        let pago=requerido(&datos,"forma_pago",2)?;
        let factura=transaccion_empresa(db,s.empresa,|db|{
            estancia(db,s.empresa,id)?;
            let anterior:Option<(u64,u64)>=db.exec_first("SELECT id_factura,id_pagador FROM hosp_consumos WHERE id_estancia=? AND clave_factura=? AND id_factura IS NOT NULL LIMIT 1",(id,clave))?;
            if let Some((factura,otro))=anterior {
                if otro!=pagador{return Err(Error::Conflicto("Esta solicitud ya se usó con otro pagador."));}
                return Ok(factura);
            }
            if !pagadores(db,s.empresa,id)?.iter().any(|(p,_,_)|*p==pagador) {
                return Err(Error::Campo("id_pagador","El pagador seleccionado no tiene cobertura habilitada."));
            }
            let filas:Vec<(u64,u64,Option<u64>,u64,u64)>=db.exec("SELECT id,id_producto,id_bodega,cantidad_milesimas,precio_diezmilesimas
                FROM hosp_consumos WHERE id_estancia=? AND id_pagador=? AND estado='revisado' AND id_factura IS NULL ORDER BY id LIMIT 100 FOR UPDATE",(id,pagador))?;
            if filas.is_empty(){return Err(Error::Conflicto("No hay cargos aprobados pendientes para este pagador."));}
            let lineas:Vec<_>=filas.iter().map(|(_,producto,bodega,cantidad,precio)|{
                let mut linea=json!({"id_producto":producto,"cantidad":decimal(*cantidad,3),"precio":decimal(*precio,4)});
                if let Some(bodega)=bodega {linea["id_bodega"]=json!(bodega);}
                linea
            }).collect();
            let documento=json!({"id_tercero":pagador,"fecha":hoy,"forma_pago":pago,"plazo_dias":datos["plazo_dias"],
                "lineas":lineas,"observacion":format!("Cuenta hospitalaria · Estancia #{id}")});
            let guardada=venta::guardar_en_transaccion(db,&ambito,s.cuenta.usuario.id,&hoy,fiscal,&documento,&proyecto).map_err(|error|match error {
                compra::Error::Campo(campo,mensaje)=>Error::CampoDetallado(campo,mensaje),
                compra::Error::Conflicto(mensaje)=>Error::Conflicto(mensaje),
                compra::Error::SinPermiso=>Error::Estado(StatusCode::FORBIDDEN),
                compra::Error::Base(_)=>Error::Base,
            })?;
            let marca=marca(db);
            for (cargo,_,_,_,_) in filas{
                db.exec_drop(&format!("UPDATE hosp_consumos SET estado='facturado',id_factura=?,clave_factura=?,updated_at={marca} WHERE id=?"),
                    (guardada.id,clave,cargo))?;
            }
            Ok(guardada.id)
        })?;
        if s.json {Ok(Json(json!({"data":{"id":factura}})).into_response())}
        else {Ok(Redirect::to(&format!("/ventas/documentos/{factura}")).into_response())}
    }).await
}

fn dibujar_tramites(
    db: &mut Conexion,
    s: &Sesion,
    id: u64,
    ruta: &str,
    html: &mut String,
    editar: bool,
) -> Result<(), Error> {
    html.push_str(r#"<section class="card"><h2 class="card-header h5">Coberturas y trámites de seguros</h2><div class="card-body">"#);
    if editar {
        write!(html,r#"<form class="d-flex flex-wrap gap-3 align-items-end mb-3" method="post" action="{ruta}/tramites">
            <label>Aseguradora en Clientes<select class="form-select" name="id_pagador" data-select2-url="{RUTA_ADMIN}/pagadores" data-select2-min="0" required><option value="">Seleccionar cliente</option></select></label>
            <label>Factura para el trámite<select name="id_factura" class="form-select"><option value="">Autorización de cobertura</option>"#).unwrap();
        let facturas:Vec<(u64,String)>=db.exec("SELECT DISTINCT d.id,d.numero FROM hosp_consumos c JOIN com_documentos d ON d.id=c.id_factura
            WHERE c.id_estancia=? AND d.id_empresa=? AND d.anulado_at IS NULL ORDER BY d.id DESC LIMIT 100",(id,s.empresa))?;
        for (factura, numero) in facturas {
            write!(html, r#"<option value="{factura}">{}</option>"#, e(&numero)).unwrap();
        }
        html.push_str(
            r#"</select></label><label>Estado<select class="form-select" name="estado" required>"#,
        );
        opciones(html, TRAMITES);
        html.push_str(r#"</select></label><label>Referencia de póliza, autorización o trámite<input class="form-control" name="referencia" maxlength="120" required></label>
            <button class="btn btn-outline-primary">Registrar estado</button></form>"#);
    }
    let registros:Vec<(String,String,String,String,Option<u64>,String)>=db.exec(
        "SELECT CONCAT_WS(' ',p.nombre,p.apellido),t.estado,t.referencia,CONCAT_WS('',t.created_at),t.id_factura,u.name
         FROM hosp_tramites t JOIN erp_clientes c ON c.id=t.id_pagador AND c.id_empresa=?
         JOIN personas p ON p.id=c.id_persona JOIN users u ON u.id=t.id_usuario
         WHERE t.id_estancia=? ORDER BY t.id DESC LIMIT 100",(s.empresa,id))?;
    if registros.is_empty() {
        html.push_str("<p>Sin trámites registrados.</p>");
    }
    for (nombre, estado, referencia, fecha, factura, autor) in registros {
        write!(
            html,
            r#"<p><strong>{}</strong> · {} · {} <span class="text-body-secondary">{} · {}</span>"#,
            e(&nombre),
            super::hospital::etiqueta(TRAMITES, &estado),
            e(&referencia),
            super::listado::fecha_visible(&fecha),
            e(&autor)
        )
        .unwrap();
        if let Some(factura) = factura {
            write!(
                html,
                r#" · <a href="/ventas/documentos/{factura}">Factura #{factura}</a>"#
            )
            .unwrap();
        }
        html.push_str("</p>");
    }
    html.push_str("</div></section>");
    Ok(())
}

fn transicion_tramite(factura: bool, anterior: Option<&str>, estado: &str) -> bool {
    match (factura, anterior, estado) {
        (false, None | Some("rechazado"), "solicitado")
        | (false, Some("solicitado"), "autorizado" | "rechazado")
        | (false, Some("autorizado"), "rechazado")
        | (true, None | Some("observado"), "presentado")
        | (true, Some("presentado"), "observado" | "aceptado" | "rechazado") => true,
        _ => false,
    }
}

async fn tramite(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Permiso(VENTAS,"actualizar"),true,move |db,s|{
        disponible(db,"hosp_tramites")?;
        let pagador=id_valido(&datos["id_pagador"],"id_pagador")?.ok_or(Error::Campo("id_pagador","Selecciona una aseguradora."))?;
        let factura=id_valido(&datos["id_factura"],"id_factura")?;
        let estado=super::hospital::opcion(&datos,"estado",TRAMITES)?;
        let referencia=requerido(&datos,"referencia",120)?;
        transaccion_empresa(db,s.empresa,|db|{
            estancia(db,s.empresa,id)?;
            if db.exec_first::<u64,_>("SELECT c.id FROM erp_clientes c JOIN hosp_estancias h ON h.id_empresa=c.id_empresa
                WHERE h.id=? AND c.id_empresa=? AND c.id=? AND c.id_persona<>h.id_persona AND c.activo AND c.deleted_at IS NULL",
                (id,s.empresa,pagador))?.is_none(){return Err(Error::Campo("id_pagador","Selecciona una aseguradora activa distinta del paciente."));}
            if let Some(factura)=factura{
                if db.exec_first::<u64,_>("SELECT d.id FROM com_documentos d WHERE d.id_empresa=? AND d.id=? AND d.id_cliente=? AND d.anulado_at IS NULL
                    AND EXISTS (SELECT 1 FROM hosp_consumos c WHERE c.id_factura=d.id AND c.id_estancia=? AND c.id_pagador=?)",
                    (s.empresa,factura,pagador,id,pagador))?.is_none(){
                    return Err(Error::Campo("id_factura","La factura debe estar vigente y corresponder a la estancia y aseguradora."));
                }
            }
            let anterior:Option<(String,String)>=match factura {
                Some(factura)=>db.exec_first("SELECT estado,referencia FROM hosp_tramites WHERE id_estancia=? AND id_pagador=? AND id_factura=? ORDER BY id DESC LIMIT 1",(id,pagador,factura))?,
                None=>db.exec_first("SELECT estado,referencia FROM hosp_tramites WHERE id_estancia=? AND id_pagador=? AND id_factura IS NULL ORDER BY id DESC LIMIT 1",(id,pagador))?,
            };
            if anterior.as_ref().is_some_and(|(estado_anterior,referencia_anterior)|estado_anterior==estado && referencia_anterior==referencia){return Ok(());}
            if !transicion_tramite(factura.is_some(),anterior.as_ref().map(|(estado,_)|estado.as_str()),estado){
                return Err(Error::Campo("estado","El estado no corresponde al paso actual del trámite."));
            }
            let marca=marca(db);
            db.exec_drop(&format!("INSERT INTO hosp_tramites (id_estancia,id_pagador,id_usuario,id_factura,estado,referencia,created_at)
                VALUES (?,?,?,?,?,?,{marca})"),(id,pagador,s.cuenta.usuario.id,factura,estado,referencia))?;
            Ok(())
        })?;
        Ok(Redirect::to(&format!("{RUTA_ADMIN}/{id}")).into_response())
    }).await
}
