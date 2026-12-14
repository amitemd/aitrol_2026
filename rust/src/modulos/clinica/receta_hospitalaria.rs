use std::{collections::HashMap, fmt::Write};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use serde_json::Value;

use crate::{
    modulos::{
        configuracion::{administracion::{self, Error}, empresas::url_logo},
        inventarios::guia_pdf,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::super::{
    hospital::{exigir, id_ruta},
    cifrado::CifradoClinico, cuenta, listado,
    receta::{administracion as pauta_administracion, campo_receta, cantidad_con_unidad},
};
use super::{HOSPITAL, permiso};

fn disponible(estado: &str, datos: &Value) -> bool {
    estado != "cancelada" && (datos["prescripcion_emergencia"] == true || datos["prescripcion_hospitalizacion"] == true)
}

fn servicio_receta(datos: &Value) -> (&'static str, &'static str) {
    if datos["prescripcion_hospitalizacion"] == true {
        ("Hospitalización", "inline; filename=receta-hospitalizacion.pdf")
    } else {
        ("Emergencia", "inline; filename=receta-emergencia.pdf")
    }
}

pub(super) fn enlace(html: &mut String, id: u64, estado: &str, datos: &Value) {
    if disponible(estado, datos) {
        write!(html,r#"<p><a class="amb-inline-action" href="/hospital/servicios/farmacia/solicitudes/{id}/receta?formato=impresion" target="_blank" rel="noopener">Imprimir receta</a></p>"#).unwrap();
    }
}

pub(super) async fn descargar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(solicitud): Path<String>,
    Query(opciones): Query<HashMap<String, String>>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado, headers, HOSPITAL, false, move |db, sesion| {
        exigir(&sesion, &permiso("farmacia"), "leer")?;
        let id = id_ruta(&solicitud)?;
        let local = db.sql("CONCAT_WS('',o.created_at - INTERVAL 5 HOUR)", "CAST(o.created_at - INTERVAL '5 hours' AS TEXT)");
        type Fila = (String,String,String,String,String,String,String,u64);
        let (estado, contenido, empresa, paciente, identificacion, autor, fecha, estancia): Fila = db.exec_first(format!(
            "SELECT o.estado,o.contenido,COALESCE(NULLIF(e.nombre_comercial,''),e.razon_social),
                    TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),COALESCE(p.identificacion,''),u.name,{local},h.id
             FROM hosp_solicitudes o JOIN hosp_estancias h ON h.id=o.id_estancia
             JOIN erp_empresas e ON e.id=h.id_empresa JOIN personas p ON p.id=h.id_persona
             JOIN users u ON u.id=o.id_usuario WHERE h.id_empresa=? AND o.id=? AND o.area='farmacia'"),
            (sesion.empresa,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let cifrado = cifrado.as_deref().ok_or(Error::Conflicto("La prescripción cifrada no está disponible."))?;
        let datos: Value = cifrado.abrir(&contenido).map_err(|_|Error::Base)?;
        if !disponible(&estado, &datos) {
            return Err(Error::Estado(StatusCode::NOT_FOUND));
        }
        if opciones.get("formato").is_some_and(|formato| formato == "impresion") {
            let receta = Receta { id, estancia, empresa, paciente, identificacion, autor, fecha, datos };
            return imprimir(db, cifrado, sesion.empresa, receta);
        }
        let texto = |valor: &Value| valor.as_str().unwrap_or_default().to_owned();
        let mut lineas = vec![
            (empresa,true),
            (format!("Paciente: {paciente}"),false),
            (format!("Identificación: {identificacion}"),false),
            (format!("Prescripción N.º {id} · {}", listado::fecha_visible(&fecha)),false),
            (format!("Profesional: {autor}"),false),
            ("Rp. Medicamento".into(),true),
            (texto(&datos["titulo"]),false),
            ("Dosis, vía y frecuencia".into(),true),
            (texto(&datos["campos"]["pauta"]),false),
            ("Cantidad a dispensar".into(),true),
            (texto(&datos["campos"]["cantidad"]),false),
        ];
        if let Some(indicaciones) = datos["detalle"].as_str().filter(|texto| !texto.trim().is_empty()) {
            lineas.extend([("Indicaciones adicionales".into(),true), (indicaciones.into(),false)]);
        }
        lineas.extend([(String::new(),false), ("Firma y sello del prescriptor ____________________________".into(),false)]);
        let (servicio, disposicion) = servicio_receta(&datos);
        let pdf = guia_pdf::documento_clinico(&format!("Prescripción hospitalaria · {servicio}"), &lineas);
        Ok(([(header::CONTENT_TYPE,"application/pdf"),(header::CONTENT_DISPOSITION,disposicion),
             (header::CACHE_CONTROL,"private, no-store"),(header::X_CONTENT_TYPE_OPTIONS,"nosniff")],pdf).into_response())
    }).await
}

struct Receta {
    id: u64,
    estancia: u64,
    empresa: String,
    paciente: String,
    identificacion: String,
    autor: String,
    fecha: String,
    datos: Value,
}

fn imprimir(db: &mut Conexion, cifrado: &CifradoClinico, empresa: u64, receta: Receta) -> Result<Response,Error> {
    let fecha_local = db.sql("DATE(o.created_at - INTERVAL 5 HOUR)","CAST(o.created_at - INTERVAL '5 hours' AS DATE)");
    let edad = db.sql(
        "CAST(TIMESTAMPDIFF(YEAR, p.fecha_nacimiento, fecha_local) AS CHAR)",
        "CAST(EXTRACT(YEAR FROM AGE(fecha_local, p.fecha_nacimiento)) AS TEXT)",
    );
    type Identidad = (Option<String>,Option<String>,Option<String>,Option<String>,Option<String>,Option<String>);
    let (edad,direccion,telefono,correo,mime,logo): Identidad = db.exec_first(format!(
        "SELECT CASE WHEN p.fecha_nacimiento <= f.fecha_local THEN {edad} END,
            em.direccion,em.telefono,em.email,i.logo_mime,i.logo
         FROM (SELECT id_estancia,{fecha_local} AS fecha_local FROM hosp_solicitudes o WHERE o.id=?) f
         JOIN hosp_estancias h ON h.id=f.id_estancia JOIN personas p ON p.id=h.id_persona
         JOIN erp_empresas em ON em.id=h.id_empresa LEFT JOIN erp_identidad_empresas i ON i.id_empresa=em.id
         WHERE h.id_empresa=?"),(receta.id,empresa))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let alergias = cuenta::alergias_registradas(db,cifrado,empresa,receta.estancia)?;
    let alergias = if alergias.is_empty() { "Sin información registrada".to_owned() } else { alergias.join(" · ") };
    let logo = url_logo(mime.as_deref(),logo.as_deref());
    let contacto = [direccion,telefono,correo].into_iter().flatten().filter(|v| !v.trim().is_empty()).collect::<Vec<_>>().join(" · ");
    let presentacion = if let Some(producto) = receta.datos["id_producto"].as_u64() && cuenta::tiene_vademecum(db)? {
        db.exec_first::<String,_>("SELECT CONCAT_WS(' · ', NULLIF(v.concentracion,''),NULLIF(v.forma,''),NULLIF(v.presentacion,''))
            FROM inv_productos p JOIN amb_vademecum v ON v.id=p.id_vademecum WHERE p.id_empresa=? AND p.id=?",(empresa,producto))?.unwrap_or_default()
    } else { String::new() };
    let html = hoja(&receta,edad.as_deref(),&alergias,logo.as_deref(),&contacto,&presentacion);
    Ok(([(header::CACHE_CONTROL,"private, no-store"),(header::X_CONTENT_TYPE_OPTIONS,"nosniff"),(header::HeaderName::from_static("x-robots-tag"),"noindex, nofollow")],Html(html)).into_response())
}

fn hoja(receta: &Receta, edad: Option<&str>, alergias: &str, logo: Option<&str>, contacto: &str, presentacion: &str) -> String {
    let id = receta.id;
    let (servicio, _) = servicio_receta(&receta.datos);
    let mut html = format!(r#"<!doctype html><html lang="es"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
        <title>Receta de {servicio} · {id}</title><link rel="stylesheet" href="/receta-impresion.css?v=3">
        <script defer src="/ambulatorio-nativo.js"></script></head><body><nav class="receta-toolbar" aria-label="Acciones de impresión">
        <a href="/hospital/servicios/farmacia/solicitudes/{id}">Volver a la prescripción</a>
        <button type="button" data-imprimir-receta>Imprimir / Guardar como PDF</button></nav>
        <main class="receta-hoja receta-hoja--hospital" aria-label="Receta de {servicio}">"#);
    let empresa = e(&receta.empresa);
    let mut cabecera = String::from(r#"<header class="receta-encabezado">"#);
    if let Some(logo) = logo {
        write!(cabecera,r#"<img class="receta-logo" src="{}" alt="{empresa}">"#,e(logo)).unwrap();
    } else {
        write!(cabecera,r#"<p class="receta-empresa">{empresa}</p>"#).unwrap();
    }
    cabecera.push_str(r#"</header><dl class="receta-datos" aria-label="Datos del paciente">"#);
    campo_receta(&mut cabecera,"Fecha",&listado::fecha_visible(&receta.fecha));
    campo_receta(&mut cabecera,"Nombre",&receta.paciente);
    campo_receta(&mut cabecera,"Identificación",&receta.identificacion);
    campo_receta(&mut cabecera,"Edad",&edad.map_or_else(|| "Sin registrar".to_owned(), |edad| format!("{edad} años")));
    campo_receta(&mut cabecera,"Alergias",alergias);
    cabecera.push_str("</dl>");
    let texto = |dato: &Value| e(dato.as_str().unwrap_or_default());
    let pauta = &receta.datos["posologia"];
    for (titulo, dispensacion) in [("Rp:",true),("Prescripción:",false)] {
        html.push_str(r#"<article class="receta-mitad">"#);
        if let Some(logo) = logo {
            write!(html,r#"<img class="receta-marca-agua" src="{}" alt="" aria-hidden="true">"#,e(logo)).unwrap();
        }
        write!(html,r#"{cabecera}<h1>{titulo}</h1><section class="receta-prescripcion"><h2>{}</h2>"#,texto(&receta.datos["titulo"])).unwrap();
        if !presentacion.is_empty() {
            write!(html,r#"<p class="receta-presentacion">{}</p>"#,e(presentacion)).unwrap();
        }
        if dispensacion {
            let cantidad = cantidad_con_unidad(pauta,"amb_cantidad","amb_unidad_cantidad");
            let cantidad = if cantidad.is_empty() { texto(&receta.datos["campos"]["cantidad"]) } else { e(&cantidad) };
            write!(html,r#"<p class="receta-cantidad"><strong>Cantidad a dispensar:</strong> {cantidad}</p>"#).unwrap();
        } else {
            if pauta.is_object() {
                html.push_str(r#"<dl class="receta-pauta">"#);
                for (etiqueta, valor) in pauta_administracion(pauta) { campo_receta(&mut html,etiqueta,&valor); }
                html.push_str("</dl>");
            } else {
                write!(html,r#"<p class="receta-indicaciones">{}</p>"#,texto(&receta.datos["campos"]["pauta"])).unwrap();
            }
            if let Some(nota) = receta.datos["detalle"].as_str().filter(|v| !v.trim().is_empty()) {
                write!(html,r#"<p class="receta-indicaciones"><strong>Indicaciones adicionales</strong><br>{}</p>"#,e(nota)).unwrap();
            }
        }
        write!(html,r#"</section><div class="receta-firma"><span>{}<br>Firma y sello del prescriptor</span><span>Registro profesional ACESS</span></div>
            <footer class="receta-contacto"><strong>{empresa}</strong> {}</footer></article>"#,e(&receta.autor),e(contacto)).unwrap();
    }
    html.push_str("</main></body></html>");
    html
}
