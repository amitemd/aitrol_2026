use std::{collections::HashMap, fmt::Write};

use axum::{
    Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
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
    hospital::{abierta, cerrar, exigir, inicio_ficha, inicio_modulo, requerido, requerido_mayusculo, texto_mayusculo},
};

mod msp;
mod pdf;
mod orden_pdf;
mod episodio;

const INDICE: &str = "/hospital/servicios/formularios";
const CATALOGO_MSP: &str = "/hospital/servicios/formularios/msp";
const MODELOS_MSP: &str = "/hospital/servicios/formularios/msp/modelos";
const FICHA: &str = "hospitalizacion.ficha";
const SERVICIOS_DE_SEGUIMIENTO: &[(&str, &str)] = &[
    ("nutricion", "Nutrición y dietas"),
    ("radioterapia", "Radioterapia"),
    ("quimioterapia", "Quimioterapia"),
];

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
    Constantes,
    Evolucion,
    Ordenes(&'static [&'static str], Parte),
    Administracion,
    Captura(&'static str),
    Complemento(u8),
}

#[derive(Clone, Copy)]
enum Parte {
    Completa,
    Solicitud,
    Informe,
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
        fuente: Fuente::Evolucion,
    },
    Formulario {
        codigo: "006",
        titulo: "Epicrisis",
        fuente: Fuente::Alta,
    },
    Formulario {
        codigo: "007",
        titulo: "Interconsulta · Solicitud e informe",
        fuente: Fuente::Ordenes(&["interconsultas", "oncologia"], Parte::Completa),
    },
    Formulario {
        codigo: "007b",
        titulo: "Interconsulta · Informe",
        fuente: Fuente::Ordenes(&["interconsultas", "oncologia"], Parte::Informe),
    },
    Formulario {
        codigo: "008",
        titulo: "Emergencia",
        fuente: Fuente::Emergencia,
    },
    Formulario {
        codigo: "010",
        titulo: "Laboratorio clínico · Solicitud e informe",
        fuente: Fuente::Ordenes(&["laboratorio"], Parte::Completa),
    },
    Formulario {
        codigo: "012",
        titulo: "Imagenología · Solicitud e informe",
        fuente: Fuente::Ordenes(&["imagenes"], Parte::Completa),
    },
    Formulario {
        codigo: "010a",
        titulo: "Laboratorio clínico · Solicitud",
        fuente: Fuente::Ordenes(&["laboratorio"], Parte::Solicitud),
    },
    Formulario {
        codigo: "010b",
        titulo: "Laboratorio clínico · Informe",
        fuente: Fuente::Ordenes(&["laboratorio"], Parte::Informe),
    },
    Formulario {
        codigo: "012a",
        titulo: "Imagenología · Solicitud",
        fuente: Fuente::Ordenes(&["imagenes"], Parte::Solicitud),
    },
    Formulario {
        codigo: "012b",
        titulo: "Imagenología · Informe",
        fuente: Fuente::Ordenes(&["imagenes"], Parte::Informe),
    },
    Formulario {
        codigo: "018",
        titulo: "Valoración preanestésica",
        fuente: Fuente::Captura("cirugia"),
    },
    Formulario {
        codigo: "033",
        titulo: "Odontología",
        fuente: Fuente::Ordenes(&["odontologia"], Parte::Completa),
    },
    Formulario {
        codigo: "118",
        titulo: "Solicitud de sangre",
        fuente: Fuente::Ordenes(&["banco-sangre"], Parte::Solicitud),
    },
    Formulario {
        codigo: "120",
        titulo: "Intervenciones de enfermería",
        fuente: Fuente::Ordenes(&["enfermeria"], Parte::Completa),
    },
    Formulario {
        codigo: "003",
        titulo: "Anamnesis hospitalaria",
        fuente: Fuente::Ordenes(&["hospitalizacion"], Parte::Solicitud),
    },
    Formulario {
        codigo: "017-protocolo",
        titulo: "Protocolo quirúrgico · 017/2021",
        fuente: Fuente::Ordenes(&["cirugia"], Parte::Informe),
    },
    Formulario {
        codigo: "114",
        titulo: "Cuidados intensivos neonatales",
        fuente: Fuente::Ordenes(&["ucin"], Parte::Completa),
    },
    Formulario {
        codigo: "uci-adulto",
        titulo: "Cuidados intensivos de adultos",
        fuente: Fuente::Ordenes(&["uci"], Parte::Completa),
    },
    Formulario {
        codigo: "nutricion",
        titulo: "Nutrición y dietas",
        fuente: Fuente::Ordenes(&["nutricion"], Parte::Completa),
    },
    Formulario {
        codigo: "quimioterapia",
        titulo: "Quimioterapia",
        fuente: Fuente::Ordenes(&["quimioterapia"], Parte::Completa),
    },
    Formulario {
        codigo: "radioterapia",
        titulo: "Radioterapia",
        fuente: Fuente::Ordenes(&["radioterapia"], Parte::Completa),
    },
    Formulario {
        codigo: "022",
        titulo: "Administración de medicamentos",
        fuente: Fuente::Administracion,
    },
    Formulario {
        codigo: "020",
        titulo: "Constantes vitales",
        fuente: Fuente::Constantes,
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
        .route(CATALOGO_MSP, get(catalogo_msp))
        .route(
            "/hospital/servicios/formularios/msp/{renglon}",
            get(ficha_msp),
        )
        .route(
            "/hospital/servicios/formularios/msp/{renglon}/modelo.pdf",
            get(modelo_msp_anterior),
        )
        .route("/hospital/servicios/formularios/msp/modelos/{codigo}", get(modelo_msp))
        .route("/hospital/estancias/{id}/formularios", get(catalogo))
        .route("/hospital/estancias/{id}/ordenes/{orden}", get(orden_pdf::ver))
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
        Fuente::Constantes => permiso(s, "emergencia", "leer") || permiso(s, "enfermeria", "leer"),
        Fuente::Evolucion => ["hospitalizacion", "uci", "ucin", "farmacia", "emergencia"]
            .iter()
            .copied()
            .chain(SERVICIOS_DE_SEGUIMIENTO.iter().map(|(area, _)| *area))
            .any(|area| permiso(s, area, "leer")),
        Fuente::Ordenes(areas, _) => areas.iter().any(|area| permiso(s, area, "leer")),
        Fuente::Administracion => permiso(s, "enfermeria", "leer"),
        Fuente::Captura(area) => permiso(s, area, "leer"),
        Fuente::Complemento(_) => true,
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
        let filiacion = super::filiacion::faltantes_sql();
        let filas:Vec<(u64,String,String,bool,u8)>=db.exec(format!("SELECT h.id,CONCAT_WS(' ',p.nombre,p.apellido),
            COALESCE(p.identificacion,''),h.egreso_at IS NULL,{filiacion} FROM hosp_estancias h JOIN personas p ON p.id=h.id_persona
            WHERE h.id_empresa=? AND (LOWER(CONCAT_WS(' ',p.nombre,p.apellido)) LIKE ? ESCAPE '!' OR LOWER(p.identificacion) LIKE ? ESCAPE '!')
            ORDER BY h.id DESC LIMIT 26 OFFSET ?"),(s.empresa,&patron,&patron,(pagina-1)*25))?;
        let mut html=inicio_modulo(&s,"formularios","Formularios clínicos","/hospital","Servicios hospitalarios");
        write!(html,r#"<section class="amb-panel"><div class="amb-panel-head"><h2>Expedientes por estancia</h2>
            <a class="amb-btn" href="{CATALOGO_MSP}">Catálogo del MSP</a></div>
            <div class="hosp-panel-contenido"><form class="amb-form" method="get" action="{INDICE}">
            <label>Paciente o identificación<input name="q" type="search" value="{}"></label><button class="amb-btn hosp-btn-action">Buscar</button></form>
            <div class="amb-table-wrap"><table class="amb-table"><thead><tr><th>Paciente</th><th>Identificación</th><th>Estado</th></tr></thead><tbody>"#,e(buscar)).unwrap();
        for (id,nombre,documento,activa,filiacion) in filas.iter().take(25){
            let aviso = super::filiacion::aviso(Some(*filiacion),true);
            write!(html,r#"<tr><td><a href="/hospital/estancias/{id}/formularios">{}</a>{aviso}</td><td>{}</td><td>{}</td></tr>"#,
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
        let enlaces=format!(r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{id}">Ficha de estancia</a>
            <a class="amb-btn amb-btn-on-blue" href="{INDICE}">Buscar otra estancia</a>
            <a class="amb-btn amb-btn-on-blue" href="{CATALOGO_MSP}">Catálogo de modelos MSP</a>"#);
        html.push_str(&super::vista::encabezado_estancia(&paciente,&[("Estancia",&id.to_string())],&enlaces,
            &super::filiacion::aviso(super::filiacion::de_estancia(db,s.empresa,id)?,false)));
        let ordenes = orden_pdf::listado(db, &s, id)?;
        html.push_str(&visor_documentos(&s,id,false,&ordenes));
        Ok(cerrar("Formularios clínicos",html))
    }).await
}

pub(super) fn visor_documentos(s: &Sesion, estancia: u64, cirugia: bool, ordenes: &str) -> String {
    let mut html = String::from(r#"<section id="documentos-estancia" class="hosp-documentos" data-hosp-documentos aria-label="Documentos de la estancia">
        <div class="amb-panel hosp-doc-listado"><div class="amb-panel-head"><h2>Documentos de la estancia</h2></div>
        <div class="hosp-doc-busqueda"><label>Buscar por código, nombre o área
        <input type="search" data-hosp-doc-buscar maxlength="120" placeholder="Ej. 018, consentimiento, cirugía"></label>
        <small data-hosp-doc-resultados role="status"></small></div><div class="hosp-doc-grupos">"#);
    html.push_str(ordenes);
    let mut grupos = Vec::new();
    if cirugia { grupos.extend(["Cirugía y anestesia", "Certificados y consentimiento"]); }
    for ficha in msp::catalogo() {
        if !grupos.contains(&ficha.grupo) { grupos.push(ficha.grupo); }
    }
    for grupo in grupos {
        write!(html,r#"<section data-hosp-doc-grupo><h3>{}</h3><ul>"#,e(grupo)).unwrap();
        for f in msp::catalogo().filter(|f| f.grupo == grupo) {
            let codigo = f.edicion.map_or(f.codigo, |(codigo,_,_)| codigo);
            let buscar = normalizar_busqueda(&format!("{codigo} {} {} {} {} {grupo}",f.codigo, f.alias, f.nombre(), f.titulo));
            write!(html,r#"<li data-hosp-doc-fila="{}"><div><span class="hosp-doc-codigo">{}</span> <strong>{}</strong></div><div class="hosp-doc-acciones">"#,
                e(&buscar),e(codigo),e(f.nombre())).unwrap();
            if let Some(registro) = f.registros && formulario(registro).is_ok_and(|f| visible(s, f)) {
                let url = format!("/hospital/estancias/{estancia}/formularios/{registro}");
                if matches!(registro, "010a" | "012a") {
                    write!(html,r#"<a class="amb-btn" href="{url}">Ver órdenes registradas</a>"#).unwrap();
                }
                write!(html,r#"<a class="amb-btn" href="{url}?pdf=1" data-hosp-doc-ver="{url}?pdf=1" data-hosp-doc-titulo="{} · PDF de la estancia">PDF de la estancia</a>
                    <a class="amb-btn" href="{url}?vista=pdf" target="_blank" rel="noopener">Abrir aparte</a>"#,e(f.nombre())).unwrap();
                if !matches!(registro, "010a" | "012a") {
                    write!(html,r#"<a class="amb-btn" href="{url}">Abrir registro</a>"#).unwrap();
                }
            } else if f.registros.is_none() {
                let url = format!("/hospital/estancias/{estancia}/formularios/msp-{}", f.renglon);
                write!(html,r#"<a class="amb-btn" href="{url}?pdf=1" data-hosp-doc-ver="{url}?pdf=1" data-hosp-doc-titulo="{} · Datos del episodio">Ver PDF del episodio</a>
                    <a class="amb-btn" href="{url}?vista=pdf" target="_blank" rel="noopener">Abrir aparte</a>"#,e(f.nombre())).unwrap();
            } else {
                html.push_str("<small>El registro requiere acceso al servicio.</small>");
            }
            if f.renglon == 19 && formulario("balance").is_ok_and(|registro| visible(s, registro)) {
                let url = format!("/hospital/estancias/{estancia}/formularios/balance?pdf=1");
                write!(html,r#"<a class="amb-btn" href="{url}" data-hosp-doc-ver="{url}" data-hosp-doc-titulo="Balance hídrico · PDF de la estancia">PDF de balance hídrico</a>"#).unwrap();
            }
            html.push_str("</div></li>");
        }
        html.push_str("</ul></section>");
    }
    html.push_str("</div></div>");
    html.push_str(panel_visor_pdf());
    html.push_str("</section>");
    html
}

fn panel_visor_pdf() -> &'static str {
    r#"<section class="amb-panel hosp-doc-visor" data-hosp-visor-pdf aria-labelledby="titulo-visor-hospital">
        <div class="amb-panel-head">
            <h2 id="titulo-visor-hospital" data-hosp-doc-titulo-visor tabindex="-1">Vista previa</h2>
            <div class="hosp-doc-acciones" data-hosp-doc-controles hidden>
                <a class="amb-btn" data-hosp-doc-descargar download>Descargar PDF</a>
                <button class="amb-btn" type="button" data-hosp-doc-cerrar>Cerrar</button>
            </div>
        </div>
        <p class="hosp-doc-mensaje" data-hosp-doc-mensaje role="status">Selecciona un PDF para abrirlo aquí.</p>
        <div class="hosp-doc-barra" data-hosp-doc-barra hidden>
            <div class="hosp-doc-acciones" role="group" aria-label="Páginas del PDF">
                <button class="amb-btn" type="button" data-hosp-doc-anterior aria-label="Página anterior">‹</button>
                <span class="hosp-doc-numero" data-hosp-doc-numero aria-live="polite"></span>
                <button class="amb-btn" type="button" data-hosp-doc-siguiente aria-label="Página siguiente">›</button>
            </div>
            <div class="hosp-doc-acciones" role="group" aria-label="Zoom del PDF">
                <button class="amb-btn" type="button" data-hosp-doc-reducir aria-label="Reducir zoom">−</button>
                <button class="amb-btn" type="button" data-hosp-doc-ajustar title="Ajustar al ancho">Ajustar</button>
                <button class="amb-btn" type="button" data-hosp-doc-ampliar aria-label="Ampliar zoom">+</button>
            </div>
        </div>
        <div class="hosp-doc-pantalla" data-hosp-doc-pantalla tabindex="0" role="region" aria-label="Página del PDF" hidden>
            <canvas data-hosp-doc-canvas role="img"></canvas>
        </div>
        </section><script type="module" src="/visor-pdf-clinico.js?v=1"></script>"#
}

fn vista_pdf(titulo: &str, url: &str, regreso: &str) -> Response {
    super::vista::documento(
        &e(titulo),
        format!(
            r#"<main class="amb-main hosp-doc-lectura hosp-doc-lectura-pdf">
                <nav class="hosp-doc-acciones">
                    <a class="amb-btn" href="{}">Volver</a>
                    <a class="amb-btn" href="{}" data-hosp-doc-inicial data-hosp-doc-titulo="{}" download>Descargar PDF</a>
                    <a class="amb-btn" href="{}" target="_blank" rel="noopener">Abrir PDF para imprimir</a>
                </nav>
                {}</main>"#,
            e(regreso), e(url), e(titulo), e(url), panel_visor_pdf()
        ),
    )
    .into_response()
}

fn formulario(codigo: &str) -> Result<&'static Formulario, Error> {
    // La ruta histórica se publicó como 017 según el anexo de 2020.
    let codigo = if codigo.eq_ignore_ascii_case("017") {
        "018"
    } else {
        codigo
    };
    FORMULARIOS
        .iter()
        .find(|f| f.codigo.eq_ignore_ascii_case(codigo))
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

async fn catalogo_msp(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura(FICHA),
        false,
        move |_, s| {
            let mut html = inicio_modulo(
                &s,
                "formularios",
                "Catálogo del MSP",
                INDICE,
                "Expedientes por estancia",
            );
            html.push_str(&tabla_msp(&q)?);
            Ok(cerrar("Catálogo del MSP", html))
        },
    )
    .await
}

fn enlace_modelo(f: &msp::Ficha) -> Option<(String, &'static str)> {
    let modelo = msp::modelo_pdf(f.renglon)?;
    Some((format!("{MODELOS_MSP}/{}", modelo.codigo), "PDF en blanco"))
}

async fn modelo_msp_anterior(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(renglon): Path<u8>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura(FICHA), false, move |_, s| {
        exigir(&s, FICHA, "leer")?;
        let modelo = msp::modelo_pdf(renglon)
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let consulta = if q.get("vista").is_some_and(|valor| valor == "pdf") { "?vista=pdf" } else { "" };
        Ok(Redirect::permanent(&format!("{MODELOS_MSP}/{}{consulta}", modelo.codigo)).into_response())
    }).await
}

async fn modelo_msp(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(codigo): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura(FICHA), false, move |_, s| {
        exigir(&s, FICHA, "leer")?;
        let (ficha, modelo) = msp::catalogo().find_map(|ficha| {
            let modelo = msp::modelo_pdf(ficha.renglon)?;
            (modelo.codigo == codigo).then_some((ficha, modelo))
        }).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if q.get("vista").is_some_and(|valor| valor == "pdf") {
            return Ok(vista_pdf(ficha.nombre(), &format!("{MODELOS_MSP}/{}", modelo.codigo), CATALOGO_MSP));
        }
        let archivo = format!("inline; filename=formulario-{}-en-blanco.pdf", modelo.codigo);
        Ok((
            [
                (header::CONTENT_TYPE, "application/pdf".to_owned()),
                (header::CONTENT_DISPOSITION, archivo),
                (header::CACHE_CONTROL, "private, no-store".to_owned()),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
            ],
            axum::body::Bytes::from_static(modelo.contenido),
        ).into_response())
    }).await
}

async fn ficha_msp(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(renglon): Path<u8>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura(FICHA), false, move |_, s| {
        let f = msp::catalogo().find(|f| f.renglon == renglon)
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let mut html = inicio_modulo(&s, "formularios", f.nombre(), CATALOGO_MSP, "Volver al catálogo");
        write!(html, r#"<section class="amb-panel"><div class="amb-panel-head"><h2>{}</h2></div>
            <div class="hosp-panel-contenido"><dl class="amb-visita-datos"><div><dt>Área</dt><dd>{}</dd></div>
            <div><dt>Entrada del catálogo</dt><dd>{renglon}</dd></div><div><dt>Código de referencia</dt><dd>{}</dd></div>
            <div><dt>Nombre de referencia</dt><dd>{}</dd></div>"#,
            e(f.nombre()), e(f.grupo), e(codigo_anexo(f)), e(f.titulo)).unwrap();
        if let Some((codigo, _, _)) = f.edicion {
            write!(html, "<div><dt>Edición posterior documentada</dt><dd>{codigo}/2021</dd></div>").unwrap();
        }
        html.push_str("</dl>");
        if f.renglon == 42 || f.renglon == 49 {
            html.push_str("<p>El anexo publicó el código 116 para dos documentos distintos. Esta ficha conserva el nombre y número de entrada originales.</p>");
        }
        if f.renglon == 41 || f.renglon == 51 {
            write!(html,r#"<p>Cirugía segura figura en dos entradas del anexo. Está disponible el <a href="{CATALOGO_MSP}/63">modelo DNCSS-MSP-003 de 2016</a>.</p>"#).unwrap();
        }
        if f.renglon == 66 {
            write!(html,r#"<p>Formato histórico del catálogo Borja. Consulta el <a href="{CATALOGO_MSP}/67">formulario 123/2025 de evaluación médica ocupacional</a> y sus anexos.</p>"#).unwrap();
        }
        if f.renglon <= 51 {
            write!(html, r#"<p><a href="{}#page={}" target="_blank" rel="noopener noreferrer">Consultar entrada en el anexo del MSP</a></p>"#, msp::ANEXO, f.pagina()).unwrap();
        }
        if let Some((_, _, fuente)) = f.edicion {
            write!(html, r#"<p><a href="{}" target="_blank" rel="noopener noreferrer">Consultar evidencia de la edición 2021</a></p>"#, e(fuente)).unwrap();
        }
        if let Some((edicion,fuente))=f.modelo_disponible() {
            write!(html,r#"<p><a href="{}" target="_blank" rel="noopener noreferrer">Ver fuente ({})</a></p>"#,e(&fuente),e(edicion)).unwrap();
        }
        if let Some((url, etiqueta)) = enlace_modelo(f) {
            if msp::modelo_pdf(f.renglon).is_some_and(|modelo| modelo.borja) {
                html.push_str("<p>Formato en blanco del catálogo de Aitrol Borja.</p>");
            }
            write!(html,r#"<p class="hosp-doc-acciones"><a class="amb-btn" href="{url}?vista=pdf">{etiqueta}</a>
                <a class="amb-btn" href="{url}" download>Descargar PDF</a></p>"#).unwrap();
        } else if f.modelo_disponible().is_none() {
            html.push_str("<p>Pendiente de verificar una plantilla en blanco para esta ficha.</p>");
        }
        if f.registros.is_some() {
            write!(html, r#"<p><a href="{INDICE}">Buscar estancia para ver registros en Aitrol</a></p>"#).unwrap();
        }
        html.push_str("</div></section>");
        Ok(cerrar(f.nombre(), html))
    }).await
}

fn codigo_anexo(f: &msp::Ficha) -> &str {
    if f.codigo.is_empty() {
        "Sin número publicado"
    } else {
        f.codigo
    }
}

fn normalizar_busqueda(valor: &str) -> String {
    valor
        .trim()
        .to_lowercase()
        .replace('á', "a")
        .replace('é', "e")
        .replace('í', "i")
        .replace('ó', "o")
        .replace(['ú', 'ü'], "u")
}

fn tabla_msp(q: &HashMap<String, String>) -> Result<String, Error> {
    let buscar = q.get("q").map_or("", String::as_str);
    if buscar.chars().count() > 120 {
        return Err(Error::Campo("q", "Ingresa hasta 120 caracteres."));
    }
    let filtro = normalizar_busqueda(buscar);
    let anexo = msp::ANEXO;
    let mut html = format!(
        r#"<section class="amb-panel"><div class="amb-panel-head"><h2>Historia clínica única</h2>
        <div class="hosp-doc-acciones"><a href="{anexo}#page=17" target="_blank" rel="noopener noreferrer">Anexo del MSP</a>
        <a href="{}" target="_blank" rel="noopener noreferrer">Fe de erratas y anexos</a>
        <a href="{}" target="_blank" rel="noopener noreferrer">Biblioteca de modelos del IESS</a></div></div>
        <div class="hosp-panel-contenido"><form class="amb-form" action="{CATALOGO_MSP}" method="get">
        <label>Código, formulario o área<input name="q" type="search" value="{}" maxlength="120"></label>
        <button class="amb-btn hosp-btn-action" type="submit">Buscar</button></form>
        <div class="amb-table-wrap"><table class="amb-table"><thead><tr>
        <th>Formulario</th><th>Área</th><th>Código de referencia</th><th>Edición documentada</th><th>Acciones</th>
        </tr></thead><tbody>"#,
        msp::FE_DE_ERRATAS, msp::REPOSITORIO_MODELOS, e(buscar)
    );
    let mut resultados = 0;
    for f in msp::catalogo() {
        let modelo = f.modelo_disponible();
        let version = f.edicion.map(|(codigo, _, _)| format!("{codigo}/2021"))
            .or_else(|| modelo.as_ref().map(|(edicion, _)| (*edicion).to_owned()));
        let texto = normalizar_busqueda(&format!(
            "{} {} {} {} {} {}",
            f.codigo,
            f.alias,
            f.titulo,
            f.nombre(),
            f.grupo,
            version.as_deref().unwrap_or_default()
        ));
        if !filtro.split_whitespace().all(|t| texto.contains(t)) {
            continue;
        }
        resultados += 1;
        write!(html, r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td><a href="{CATALOGO_MSP}/{}">Ver ficha</a>"#,
            e(f.nombre()), e(f.grupo), e(codigo_anexo(f)), e(version.as_deref().unwrap_or("—")), f.renglon).unwrap();
        if let Some((url, etiqueta)) = enlace_modelo(f) {
            write!(html,r#" · <a href="{url}?vista=pdf">{etiqueta}</a>"#).unwrap();
        } else if let Some((version, url)) = modelo {
            write!(html,r#" · <a href="{}" target="_blank" rel="noopener noreferrer" title="{}">Modelo publicado</a>"#,e(&url),e(version)).unwrap();
        }
        html.push_str("</td></tr>");
    }
    if resultados == 0 {
        html.push_str(r#"<tr><td colspan="5">Sin formularios para esta búsqueda.</td></tr>"#);
    }
    write!(html, "</tbody></table></div><p>{resultados} entradas</p></div></section>").unwrap();
    Ok(html)
}

fn dato(cifrado: Option<&CifradoClinico>, contenido: &str) -> String {
    cifrado
        .and_then(|c| c.descifrar(contenido, 100_000).ok())
        .and_then(|v| String::from_utf8(v).ok())
        .unwrap_or_else(|| "Contenido cifrado no disponible.".into())
}

struct Documento {
    html: String,
    pdf: Option<pdf::Contenido>,
}

pub(super) fn balance_enfermeria(
    salida: &mut String, db: &mut Conexion, s: &Sesion, id: u64, activa: bool,
    cifrado: Option<&CifradoClinico>, jornada: Option<&str>,
) -> Result<(), Error> {
    exigir(s,FICHA,"leer")?;
    exigir(s,&super::servicios::permiso("enfermeria"),"leer")?;
    let mut documento = Documento { html: String::new(), pdf: None };
    balance(&mut documento, db, s, id, activa, cifrado, jornada, true)?;
    salida.push_str(&documento.html);
    Ok(())
}

fn balance(
    html: &mut Documento, db: &mut Conexion, s: &Sesion, id: u64, editable: bool,
    cifrado: Option<&CifradoClinico>, jornada: Option<&str>, en_enfermeria: bool,
) -> Result<(), Error> {
    if !crate::modulos::panel::infraestructura::existe(db,"hosp_registros_clinicos",None)? {
        html.mensaje("El balance hídrico aún no está habilitado en esta instalación.");
        return Ok(());
    }
    let (hoy,_) = fecha(db)?;
    let dia = jornada.unwrap_or(&hoy);
    if !aitrol::fiscal::fecha_iso_valida(dia) {
        return Err(Error::Campo("fecha","Selecciona una fecha válida."));
    }
    let ruta = format!("/hospital/estancias/{id}/formularios/balance");
    if html.pdf.is_none() {
        let (consulta, contexto) = if en_enfermeria {
            ("/hospital/servicios/enfermeria#enfermeria-trabajo".into(), format!(r#"<input type="hidden" name="estancia" value="{id}"><input type="hidden" name="panel" value="balance">"#))
        } else { (ruta.clone(), String::new()) };
        write!(html,r#"<form class="amb-form hosp-form-grid" method="get" action="{consulta}">{contexto}
            <label>Jornada<input type="date" name="fecha" max="{hoy}" value="{dia}" required></label>
            <div class="hosp-field-action"><button class="amb-btn" type="submit">Consultar</button>
            <a class="amb-btn" href="{ruta}?fecha={dia}&amp;pdf=1" target="_blank" rel="noopener">Abrir PDF</a></div></form>"#).unwrap();
    }
    let filas: Vec<(String,String,String)> = db.exec("SELECT r.contenido,u.name,CONCAT_WS('',r.created_at)
        FROM hosp_registros_clinicos r JOIN hosp_estancias h ON h.id=r.id_estancia JOIN users u ON u.id=r.id_usuario
        WHERE h.id_empresa=? AND r.id_estancia=? AND r.formulario='balance' AND r.fecha=CAST(? AS DATE) ORDER BY r.id DESC",
        (s.empresa,id,dia))?;
    let (mut entradas, mut salidas) = (0_i64,0_i64);
    let mut movimientos = Vec::new();
    let total = filas.len();
    for (contenido,autor,momento) in filas {
        if let Some(datos) = cifrado.and_then(|c| c.abrir(&contenido).ok()) {
            entradas += datos["ingreso_ml"].as_i64().unwrap_or(0);
            salidas += datos["egreso_ml"].as_i64().unwrap_or(0);
            movimientos.push((datos,autor,momento));
        }
    }
    if movimientos.len() == total {
        let neto = entradas - salidas;
        html.linea(format!("Ingresos: {entradas} mL · Egresos: {salidas} mL · Balance: {neto} mL"),false);
        write!(html,r#"<dl class="amb-measurements hosp-registro-datos"><div><dt>Ingresos</dt><dd>{entradas} mL</dd></div>
            <div><dt>Egresos</dt><dd>{salidas} mL</dd></div><div><dt>Balance</dt><dd>{neto} mL</dd></div></dl>"#).unwrap();
    } else {
        html.mensaje("Hay movimientos cifrados que no se pudieron consultar. El total de la jornada no está disponible.");
    }
    if html.pdf.is_none() && editable && permiso(s,"enfermeria","actualizar") && cifrado.is_some() {
        let clave = identificador().ok_or(Error::Base)?;
        let regreso = if en_enfermeria { r#"<input type="hidden" name="regreso" value="enfermeria">"# } else { "" };
        write!(html,r#"<form class="amb-form" action="{ruta}" method="post">
            <h3>Registrar movimiento</h3><input type="hidden" name="clave" value="{clave}">{regreso}
            <div class="hosp-form-grid"><label>Fecha del registro<input type="date" name="fecha" max="{hoy}" value="{dia}" required></label>
            <label>Ingresos (mL)<input name="ingreso" type="number" min="0" max="100000" value="0" required></label>
            <label>Egresos (mL)<input name="egreso" type="number" min="0" max="100000" value="0" required></label></div>
            <label>Origen o concepto<input name="detalle" maxlength="255" required placeholder="Ej. Líquidos por vía oral o diuresis"></label>
            <button class="amb-btn hosp-btn-action" type="submit">Registrar movimiento</button></form>"#).unwrap();
    }
    if total == 0 {
        html.mensaje("Sin movimientos de líquidos para esta jornada.");
    }
    for (datos,autor,momento) in movimientos {
        entrada(html,"Movimiento de líquidos",datos["detalle"].as_str().unwrap_or_default(),&autor,&momento);
        literal(html,"Volumen registrado",&datos,&[("ingreso_ml","Ingresos (mL)"),("egreso_ml","Egresos (mL)")]);
    }
    Ok(())
}

impl Documento {
    fn linea(&mut self, texto: impl Into<String>, seccion: bool) {
        if let Some(pdf) = &mut self.pdf {
            if seccion {
                pdf.seccion(texto);
            } else {
                pdf.fila("", texto);
            }
        }
    }

    fn mensaje(&mut self, texto: &str) {
        self.linea(texto, false);
        write!(self.html, "<p>{}</p>", e(texto)).unwrap();
    }
}

impl std::ops::Deref for Documento {
    type Target = String;

    fn deref(&self) -> &String {
        &self.html
    }
}

impl std::ops::DerefMut for Documento {
    fn deref_mut(&mut self) -> &mut String {
        &mut self.html
    }
}

fn entrada(html: &mut Documento, nombre: &str, contenido: &str, autor: &str, fecha: &str) {
    if let Some(pdf) = &mut html.pdf {
        pdf.registro(nombre, fecha);
        if !autor.is_empty() || !fecha.is_empty() {
            pdf.fila("Profesional y fecha", format!("{autor} · {fecha}"));
        }
        if !contenido.is_empty() {
            pdf.fila("", contenido);
        }
    }
    write!(html,r#"<article class="amb-record"><header class="hosp-registro-head">
        <strong>{}</strong><small>{} · {}</small></header><p class="hosp-registro-nota">{}</p></article>"#,
        e(nombre),e(autor),super::listado::fecha_visible(fecha),e(contenido)).unwrap();
}

fn objeto(html: &mut Documento, datos: &Value) {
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
            let etiqueta = clave.replace('_', " ");
            if let Some(pdf) = &mut html.pdf {
                pdf.fila(&etiqueta, &valor);
            }
            write!(
                html,
                r#"<div><dt>{}</dt><dd>{}</dd></div>"#,
                e(&etiqueta),
                e(&valor)
            )
            .unwrap();
        }
        html.push_str("</dl>");
    }
}

fn literal(html: &mut Documento, titulo: &str, datos: &Value, campos: &[(&str, &str)]) {
    let valores: Vec<_> = campos
        .iter()
        .filter_map(|(clave, etiqueta)| {
            let valor = &datos[*clave];
            (!valor.is_null()).then(|| {
                (
                    *etiqueta,
                    valor
                        .as_str()
                        .map_or_else(|| valor.to_string(), str::to_owned),
                )
            })
        })
        .collect();
    if valores.is_empty() {
        return;
    }
    html.linea(titulo, true);
    write!(
        html,
        r#"<section class="amb-record"><h3>{}</h3><dl class="amb-visita-datos">"#,
        e(titulo)
    )
    .unwrap();
    for (etiqueta, valor) in valores {
        if let Some(pdf) = &mut html.pdf {
            pdf.fila(etiqueta, &valor);
        }
        write!(
            html,
            r#"<div><dt>{}</dt><dd class="hosp-registro-nota">{}</dd></div>"#,
            e(etiqueta),
            e(&valor)
        )
        .unwrap();
    }
    html.push_str("</dl></section>");
}

pub(super) fn enlaces_servicio(html: &mut String, id: u64, area: &str) {
    let enlaces: &[(&str, &str)] = match area {
        "laboratorio" => &[("010a", "Solicitud 010A"), ("010b", "Informe 010B")],
        "imagenes" => &[("012a", "Solicitud 012A"), ("012b", "Informe 012B")],
        "cirugia" => &[
            ("017-protocolo", "Protocolo 017"),
            ("018", "Preanestésico 018"),
        ],
        "emergencia" => &[("008", "Emergencia 008"), ("020", "Constantes vitales 020")],
        "farmacia" => &[("005", "Prescripciones 005"), ("022", "Administración 022")],
        "hospitalizacion" => &[("003", "Anamnesis 003"), ("005", "Evolución 005")],
        "enfermeria" => &[
            ("120", "Intervenciones 120"),
            ("balance", "Balance hídrico"),
        ],
        "interconsultas" | "oncologia" => &[("007", "Interconsulta 007")],
        "uci" => &[("uci-adulto", "Registros de cuidados intensivos")],
        "ucin" => &[("114", "Registros neonatales 114")],
        "banco-sangre" => &[("118", "Solicitud de sangre 118")],
        "odontologia" => &[("033", "Odontología 033")],
        "nutricion" | "quimioterapia" | "radioterapia" => &[("005", "Evolución y prescripciones 005")],
        _ => &[],
    };
    for (codigo, titulo) in enlaces {
        write!(html,r#"<a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{id}/formularios/{codigo}">{titulo}</a>"#).unwrap();
    }
}

fn constantes(html: &mut Documento, db: &mut Conexion, id: u64, cifrado: Option<&CifradoClinico>) -> Result<(), Error> {
    let filas: Vec<(String, String, String)> = db.exec(
        "SELECT h.contenido,u.name,CONCAT_WS('',h.created_at) FROM hosp_emergencia_eventos h
         JOIN hosp_movimientos m ON m.id=h.id_movimiento JOIN users u ON u.id=h.id_usuario
         WHERE m.id_estancia=? AND h.tipo='triaje' ORDER BY h.id LIMIT 100", (id,)
    )?;
    if filas.is_empty() {
        html.mensaje("Sin constantes vitales registradas en Emergencia.");
    }
    for (contenido, autor, fecha) in filas {
        entrada(html, "Registro de constantes vitales", "", &autor, &fecha);
        if let Some(datos) = cifrado.and_then(|c| c.abrir(&contenido).ok()) {
            literal(html, "Mediciones de triaje", &datos["campos"], MEDICIONES_TRIAGE);
            literal(html, "Escala de Glasgow", &datos["glasgow"],
                &[("ocular","Apertura ocular"), ("verbal","Respuesta verbal"), ("motora","Respuesta motora"), ("total","Total")]);
        } else {
            html.mensaje("Contenido cifrado no disponible.");
        }
    }
    Ok(())
}

const MEDICIONES_TRIAGE: &[(&str, &str)] = &[
    ("pa", "Presión arterial (mmHg)"), ("fc", "Frecuencia cardíaca (lpm)"),
    ("fr", "Frecuencia respiratoria (rpm)"), ("temp", "Temperatura (°C)"),
    ("spo2", "Saturación de oxígeno (%)"), ("toma", "Hora de toma"),
];

fn antecedentes_emergencia(html: &mut Documento, datos: &Value) {
    if datos["alergias"].is_null() && datos["antecedentes"].is_null() {
        return;
    }
    if html.pdf.is_some() {
        if let Some(alergias) = datos["alergias"].as_array() {
            let alergias = alergias.iter().filter_map(Value::as_str).collect::<Vec<_>>();
            if !alergias.is_empty() {
                html.linea("Alergias registradas", true);
                html.linea(alergias.join("; "), false);
            }
        }
        literal(html, "E. Antecedentes por categoría", &datos["antecedentes"], super::valoracion::CATEGORIAS);
    } else {
        html.push_str("<h3>E. Antecedentes y alergias</h3>");
        super::valoracion::antecedentes_visibles(html, datos);
    }
}

fn examen_emergencia(html: &mut Documento, datos: &Value, autor: &str, fecha: &str) {
    use super::examen_fisico;
    let seleccion = examen_fisico::marcadas(datos);
    let texto = examen_fisico::hallazgos(datos);
    if seleccion.is_empty() && texto.is_empty() {
        return;
    }
    if let Some(pdf) = &mut html.pdf {
        pdf.examen_fisico(seleccion, &texto, autor, fecha);
        return;
    }
    html.push_str(r#"<section class="amb-record hosp-examen"><h3>H. Examen físico</h3>"#);
    if !seleccion.is_empty() {
        examen_fisico::cuadricula(html, &seleccion, false);
    }
    if !texto.is_empty() {
        write!(html, r#"<p class="hosp-registro-nota">{}</p>"#, e(&texto)).unwrap();
    }
    html.push_str("</section>");
}

fn eventos_emergencia(
    html: &mut Documento,
    db: &mut Conexion,
    id: u64,
    cifrado: Option<&CifradoClinico>,
    evolucion: bool,
) -> Result<(), Error> {
    let filas: Vec<(String, String, String, String)> = db.exec(
        "SELECT h.tipo,h.contenido,u.name,CONCAT_WS('',h.created_at)
        FROM hosp_emergencia_eventos h JOIN hosp_movimientos m ON m.id=h.id_movimiento
        JOIN users u ON u.id=h.id_usuario WHERE m.id_estancia=? AND (NOT ? OR h.tipo='evolucion')
        ORDER BY h.id DESC LIMIT 100",
        (id, evolucion),
    )?;
    if filas.is_empty() && !evolucion {
        html.mensaje("Sin registros de emergencia.");
    }
    for (tipo, contenido, autor, fecha) in filas {
        let seccion = match tipo.as_str() {
            "triaje" => "Triaje",
            "iniciar" => "C. Inicio de atención",
            "valoracion" => "Valoración médica",
            "evolucion" => "Evolución de emergencia",
            "observacion" => "Pase a observación",
            _ => "Registro de emergencia",
        };
        entrada(html, seccion, "", &autor, &fecha);
        let Some(datos) = cifrado.and_then(|c| c.abrir(&contenido).ok()) else {
            html.mensaje("Contenido cifrado no disponible.");
            continue;
        };
        let campos = &datos["campos"];
        literal(
            html,
            "E. Antecedentes",
            campos,
            &[("antecedentes", "Antecedentes y alergias")],
        );
        literal(html, seccion, &datos, &[("nota", "Nota clínica")]);
        literal(
            html,
            "F. Enfermedad o problema actual",
            campos,
            &[("problema", "Problema actual")],
        );
        literal(
            html,
            "G. Constantes vitales y antropometría",
            campos,
            MEDICIONES_TRIAGE,
        );
        literal(
            html,
            "G. Escala de Glasgow",
            &datos["glasgow"],
            &[
                ("ocular", "Apertura ocular"),
                ("verbal", "Respuesta verbal"),
                ("motora", "Respuesta motora"),
                ("total", "Total"),
            ],
        );
        literal(
            html,
            "Impresión diagnóstica",
            campos,
            &[("diagnostico", "Diagnóstico registrado / CIE-10")],
        );
        examen_emergencia(html, &datos, &autor, &fecha);
        literal(
            html,
            "L. Diagnósticos presuntivos",
            campos,
            &[("presuntivo", "Diagnóstico / CIE-10")],
        );
        literal(
            html,
            "M. Diagnósticos definitivos",
            campos,
            &[("definitivo", "Diagnóstico / CIE-10")],
        );
        if tipo=="valoracion" {
            antecedentes_emergencia(html, &datos);
            if html.pdf.is_some() {
                for (tipo, titulo) in [("presuntivo", "L. Diagnósticos presuntivos CIE-10"), ("definitivo", "M. Diagnósticos definitivos CIE-10")] {
                    let filas: Vec<_> = datos["diagnosticos"].as_array().into_iter().flatten()
                        .filter(|dx| dx["tipo"] == tipo)
                        .filter_map(|dx| Some(format!("{} · {}", dx["codigo"].as_str()?, dx["descripcion"].as_str()?)))
                        .collect();
                    if !filas.is_empty() {
                        html.linea(titulo, true);
                        for fila in filas { html.linea(fila, false); }
                    }
                }
            }
            super::valoracion::diagnosticos_visibles(html,&datos,"presuntivo","L. Diagnósticos presuntivos CIE-10");
            super::valoracion::diagnosticos_visibles(html,&datos,"definitivo","M. Diagnósticos definitivos CIE-10");
        }
        literal(
            html,
            "N. Plan de tratamiento",
            campos,
            &[("plan", "Plan e indicaciones")],
        );
    }
    if !evolucion {
        write!(
            html,
            r#"<p><a href="/hospital/servicios/emergencia?estancia={id}">Abrir Emergencia</a></p>"#
        )
        .unwrap();
    }
    Ok(())
}

fn ordenes(
    html: &mut Documento,
    db: &mut Conexion,
    s: &Sesion,
    id: u64,
    areas: &[&str],
    parte: Parte,
    cifrado: Option<&CifradoClinico>,
) -> Result<(), Error> {
    let areas: Vec<_> = areas.iter().copied().filter(|area| permiso(s,area,"leer")).collect();
    if areas.is_empty() {
        html.mensaje("Sin registros de los servicios autorizados.");
        return Ok(());
    }
    let marcas = vec!["?";areas.len()].join(",");
    let mut parametros = vec![s.empresa.into(),id.into()];
    parametros.extend(areas.iter().map(|area| mysql::Value::from(*area)));
    let filas:Vec<(u64,String,String,String,String,String,Option<String>,Option<String>,Option<String>)>=db.exec(
        format!("SELECT o.id,o.area,o.estado,o.contenido,u.name,CONCAT_WS('',o.created_at),x.detalle,
                CASE WHEN x.id IS NOT NULL THEN CONCAT_WS('',x.created_at) END, autor.name
         FROM hosp_solicitudes o JOIN hosp_estancias e ON e.id=o.id_estancia JOIN users u ON u.id=o.id_usuario LEFT JOIN hosp_solicitud_eventos x ON x.id=(
          SELECT MAX(v.id) FROM hosp_solicitud_eventos v WHERE v.id_solicitud=o.id AND v.estado='completada')
         LEFT JOIN users autor ON autor.id=x.id_usuario WHERE e.id_empresa=? AND o.id_estancia=? AND o.area IN ({marcas})
         ORDER BY o.id DESC"),mysql::Params::Positional(parametros))?;
    let mut cantidad = 0;
    for (orden, area, estado, contenido, autor, fecha, resultado, hora, responsable) in filas {
        if matches!(parte, Parte::Informe) && resultado.is_none() {
            continue;
        }
        cantidad += 1;
        let datos = cifrado
            .and_then(|c| c.abrir(&contenido).ok())
            .unwrap_or_default();
        let servicio = SERVICIOS_DE_SEGUIMIENTO.iter()
            .find_map(|(clave, titulo)| (*clave == area).then_some(*titulo));
        let asunto = datos["titulo"].as_str().unwrap_or("Solicitud");
        let titulo_orden = servicio.map_or_else(|| asunto.to_owned(), |servicio| format!("{servicio} · {asunto}"));
        if !matches!(parte, Parte::Informe) {
            if servicio.is_some() && let Some(pdf) = &mut html.pdf {
                pdf.prescripciones();
            }
            entrada(
                html,
                &titulo_orden,
                &estado,
                &autor,
                &fecha,
            );
            let seccion = match area.as_str() {
                "farmacia" => "Prescripciones",
                "laboratorio" => "Solicitud de laboratorio",
                "imagenes" => "Solicitud de imagenología",
                "procedimientos" => "Solicitud de procedimientos",
                "interconsultas" | "oncologia" => "Solicitud de interconsulta",
                "hospitalizacion" => "Evolución o valoración registrada",
                _ => "Registro del servicio",
            };
            if servicio.is_some() {
                literal(html, "Indicación registrada", &datos, &[("detalle","Detalle")]);
            } else {
                literal(html,seccion,&datos,&[("titulo","Asunto"),("detalle","Información clínica registrada")]);
            }
            literal(
                html,
                "Datos de la solicitud",
                &datos["campos"],
                super::servicios::campos_solicitud(&area),
            );
            super::servicios::ordenes_catalogo::mostrar(html, &datos, &area);
            if let Some(pdf)=&mut html.pdf && let Some(items)=datos["items"].as_array() {
                for item in items {
                    if let Some(nombre)=item["nombre"].as_str() {
                        pdf.fila(item["grupo"].as_str().unwrap_or("Ítem solicitado"),nombre);
                    }
                }
            }
            if servicio.is_some() && let Some(pdf) = &mut html.pdf {
                pdf.notas_de_evolucion();
            }
        }
        if let Some(respuesta) = resultado.filter(|_| !matches!(parte, Parte::Solicitud)) {
            let (nota, campos) = cifrado
                .and_then(|c| super::servicios::abrir_informe(c, &respuesta))
                .unwrap_or_else(|| {
                    (
                        Some("Contenido cifrado no disponible.".into()),
                        serde_json::Map::new(),
                    )
                });
            let titulo = match servicio {
                Some(servicio) => format!("{servicio} · Informe registrado"),
                None if area == "farmacia" => "Dispensación registrada".into(),
                None => "Informe del servicio".into(),
            };
            entrada(
                html,
                &titulo,
                nota.as_deref().unwrap_or(""),
                responsable.as_deref().unwrap_or(""),
                hora.as_deref().unwrap_or(""),
            );
            if matches!(parte, Parte::Informe) {
                if servicio.is_some() {
                    literal(html, "Indicación de origen", &datos, &[("titulo", "Asunto"),("detalle","Indicación registrada")]);
                    literal(html, "Datos de la indicación", &datos["campos"], super::servicios::campos_solicitud(&area));
                } else {
                    literal(html, "Orden de origen", &datos, &[("titulo", "Estudio o procedimiento solicitado")]);
                }
            }
            literal(
                html,
                "Campos del informe",
                &Value::Object(campos),
                super::servicios::campos_informe(&area),
            );
        }
        write!(html,r#"<p><a href="/hospital/servicios/{area}/solicitudes/{orden}">Abrir solicitud original</a></p>"#).unwrap();
        enlace_orden(html, s, &area, id, orden, false);
    }
    if cantidad == 0 {
        html.mensaje("Sin registros de los servicios autorizados.");
    }
    Ok(())
}

fn seguimiento_en_formulario(
    html: &mut Documento, db: &mut Conexion, s: &Sesion, id: u64, parte: Parte,
    cifrado: Option<&CifradoClinico>,
) -> Result<(), Error> {
    let areas: Vec<_> = SERVICIOS_DE_SEGUIMIENTO.iter().map(|(area, _)| *area)
        .filter(|area| permiso(s, area, "leer")).collect();
    if areas.is_empty() { return Ok(()); }
    let marcas = vec!["?"; areas.len()].join(",");
    let mut parametros = vec![s.empresa.into(), id.into()];
    parametros.extend(areas.iter().map(|area| mysql::Value::from(*area)));
    let informe = if matches!(parte, Parte::Informe) {
        "AND EXISTS (SELECT 1 FROM hosp_solicitud_eventos e
            WHERE e.id_solicitud=o.id AND e.estado='completada' AND e.detalle IS NOT NULL)"
    } else { "" };
    let existe = db.exec_first::<u64,_>(format!(
        "SELECT o.id FROM hosp_solicitudes o JOIN hosp_estancias h ON h.id=o.id_estancia
         WHERE h.id_empresa=? AND h.id=? AND o.area IN ({marcas}) {informe} LIMIT 1"),
        mysql::Params::Positional(parametros))?.is_some();
    if existe {
        html.push_str("<h3>Seguimiento de nutrición y terapias</h3>");
        ordenes(html,db,s,id,&areas,parte,cifrado)?;
    }
    Ok(())
}

pub(super) fn enlace_orden(html: &mut String, s: &Sesion, area: &str, estancia: u64, orden: u64, cabecera: bool) {
    if s.cuenta.permiso(FICHA, "leer") && let Some(formato) = orden_pdf::Formato::area(area) {
        let clase = if cabecera { " amb-btn-on-blue" } else { "" };
        write!(html,r#"<a class="amb-btn{clase}" href="/hospital/estancias/{estancia}/ordenes/{orden}">Ver orden {}</a>"#,formato.codigo()).unwrap();
    }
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
        let complemento = episodio::formulario(&codigo);
        let f = match &complemento { Some(f) => f, None => formulario(&codigo)? };
        if !visible(&s,f){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let (paciente,unidad,activa)=super::cuenta::estancia(db,s.empresa,id)?;
        let ruta=format!("/hospital/estancias/{id}/formularios/{}",if complemento.is_some(){&codigo}else{f.codigo});
        let fecha_pdf = q.get("fecha")
            .filter(|valor| aitrol::fiscal::fecha_iso_valida(valor))
            .map_or(String::new(), |valor| format!("&fecha={valor}"));
        if q.get("vista").is_some_and(|valor| valor == "pdf") {
            return Ok(vista_pdf(f.titulo, &format!("{ruta}?pdf=1{fecha_pdf}"),
                &format!("/hospital/estancias/{id}/formularios")));
        }
        let pdf = q.get("pdf").is_some_and(|valor| valor == "1");
        let visor = pdf || q.get("visor").is_some_and(|valor| valor == "1");
        let contenido_html = if visor {
            String::from(r#"<main class="amb-main hosp-doc-lectura"><section>"#)
        } else {
            let mut html = inicio_ficha(&s,&unidad,f.titulo);
            html.push_str(&super::vista::encabezado_estancia(&paciente,&[("Estancia",&id.to_string())],
                &format!(r#"<a class="amb-btn amb-btn-on-blue" href="{ruta}?vista=pdf{fecha_pdf}">Ver PDF de la estancia</a>
                    <a class="amb-btn amb-btn-on-blue" href="/hospital/estancias/{id}/formularios">Volver al expediente</a>"#),
                &super::filiacion::aviso(super::filiacion::de_estancia(db,s.empresa,id)?,false)));
            html
        };
        let mut html = Documento { html: contenido_html, pdf: pdf.then(pdf::Contenido::default) };
        write!(html,r#"<section class="amb-panel"><div class="amb-panel-head"><h2>{}</h2></div><div class="hosp-panel-contenido">"#,f.titulo).unwrap();
        let cifrado=cifrado.as_deref();
        let datos: (String,String,Option<String>) = db.exec_first("SELECT
            COALESCE(NULLIF(e.nombre_comercial,''),e.razon_social),COALESCE(p.identificacion,''),
            h.sexo_registrado FROM hosp_estancias h JOIN erp_empresas e ON e.id=h.id_empresa
            JOIN personas p ON p.id=h.id_persona WHERE h.id_empresa=? AND h.id=?",(s.empresa,id))?
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if !pdf {
            literal(&mut html,"A. Datos del establecimiento y del paciente",
                &json!({"establecimiento":datos.0,"paciente":paciente,"identificacion":datos.1,"sexo":datos.2}),
                &[("establecimiento","Establecimiento"),("paciente","Paciente"),("identificacion","Documento de identificación"),("sexo","Sexo registrado")]);
        }
        match f.fuente{
            Fuente::Estancia|Fuente::Alta=>{
                let (motivo,ingreso,egreso,tipo,alta,autor,autor_alta):(String,String,Option<String>,Option<String>,Option<String>,String,Option<String>)=db.exec_first(
                    "SELECT h.motivo,CONCAT_WS('',h.ingreso_at),CASE WHEN h.egreso_at IS NOT NULL THEN CONCAT_WS('',h.egreso_at) END,
                        h.egreso,h.resumen_alta,u.name,v.name FROM hosp_estancias h JOIN users u ON u.id=h.id_ingreso
                        LEFT JOIN users v ON v.id=h.id_egreso WHERE h.id_empresa=? AND h.id=?",(s.empresa,id))?
                    .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
                if matches!(f.fuente,Fuente::Estancia){entrada(&mut html,"B. Registro de admisión",&dato(cifrado,&motivo),&autor,&ingreso);}
                if let Some(fecha)=egreso {
                    let seccion=if matches!(f.fuente,Fuente::Alta) {"H. Condición de alta o egreso"} else {"Egreso"};
                    entrada(&mut html,seccion,tipo.as_deref().unwrap_or_default(),autor_alta.as_deref().unwrap_or_default(),&fecha);
                    if let Some(alta)=alta.filter(|_|permiso(&s,"alta","leer")){
                        let seccion=if matches!(f.fuente,Fuente::Alta) {"B. Resumen del cuadro clínico"} else {"Resumen de alta"};
                        entrada(&mut html,seccion,&dato(cifrado,&alta),autor_alta.as_deref().unwrap_or_default(),&fecha);
                    }
                    if matches!(f.fuente,Fuente::Alta) && crate::modulos::panel::infraestructura::existe(db,"hosp_registros_clinicos",None)? {
                        let contenido:Option<String>=db.exec_first("SELECT contenido FROM hosp_registros_clinicos
                            WHERE id_estancia=? AND formulario='006' ORDER BY id DESC LIMIT 1",(id,))?;
                        if let Some(datos)=contenido.and_then(|d|cifrado?.abrir(&d).ok()) {
                            for (clave,etiqueta) in super::hospital::CAMPOS_EPICRISIS {
                                literal(&mut html,etiqueta,&datos,&[(clave,"Registro clínico")]);
                            }
                        }
                    }
                }else{html.mensaje("La estancia sigue abierta.");}
                if matches!(f.fuente,Fuente::Alta) && !activa {
                    seguimiento_en_formulario(&mut html,db,&s,id,Parte::Informe,cifrado)?;
                }
                episodio::mostrar_movimientos(&mut html, &episodio::movimientos(db, &s, id, cifrado)?, false);
            }
            Fuente::Emergencia=>{
                if let Some(pdf) = &mut html.pdf {
                    let (ingreso, motivo, autor, egreso, tipo): (String,String,String,Option<String>,Option<String>) = db.exec_first(
                        "SELECT CONCAT_WS('',h.ingreso_at),h.motivo,u.name,
                                CASE WHEN h.egreso_at IS NOT NULL THEN CONCAT_WS('',h.egreso_at) END,h.egreso
                         FROM hosp_estancias h JOIN users u ON u.id=h.id_ingreso WHERE h.id_empresa=? AND h.id=?",
                        (s.empresa,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
                    pdf.seccion("B. Registro de admisión");
                    pdf.fila("Fecha de admisión", ingreso);
                    pdf.fila("Personal de admisión", autor);
                    pdf.fila("Motivo de ingreso", dato(cifrado, &motivo));
                    if let Some(egreso) = egreso.filter(|_| permiso(&s, "alta", "leer")) {
                        pdf.seccion("O. Condición al egreso");
                        pdf.fila("Fecha de egreso", egreso);
                        if let Some(tipo) = tipo {
                            pdf.fila("Tipo de egreso", tipo);
                        }
                    }
                }
                eventos_emergencia(&mut html,db,id,cifrado,false)?;
                if html.pdf.is_some() && permiso(&s,"farmacia","leer") {
                    html.pdf.as_mut().unwrap().prescripciones();
                    ordenes(&mut html,db,&s,id,&["farmacia"],Parte::Solicitud,cifrado)?;
                }
            }
            Fuente::Constantes=>{
                if permiso(&s,"emergencia","leer") { constantes(&mut html,db,id,cifrado)?; }
                if permiso(&s,"enfermeria","leer") { episodio::constantes_enfermeria(&mut html,db,&s,id,cifrado)?; }
            }
            Fuente::Evolucion=>{
                if permiso(&s,"emergencia","leer") { eventos_emergencia(&mut html,db,id,cifrado,true)?; }
                ordenes(&mut html,db,&s,id,&["hospitalizacion","uci","ucin"],Parte::Completa,cifrado)?;
                seguimiento_en_formulario(&mut html,db,&s,id,Parte::Completa,cifrado)?;
                if let Some(pdf) = &mut html.pdf { pdf.prescripciones(); }
                ordenes(&mut html,db,&s,id,&["farmacia"],Parte::Solicitud,cifrado)?;
            }
            Fuente::Ordenes(areas,parte)=>ordenes(&mut html,db,&s,id,areas,parte,cifrado)?,
            Fuente::Complemento(35) if pdf => {}
            Fuente::Complemento(renglon) => episodio::contenido(&mut html,db,&s,id,renglon,cifrado)?,
            Fuente::Administracion=>{
                let filas:Vec<(String,u64,Option<String>,String,String)>=db.exec("SELECT p.nombre,c.cantidad_milesimas,c.detalle,u.name,CONCAT_WS('',c.created_at)
                    FROM hosp_consumos c JOIN inv_productos p ON p.id=c.id_producto JOIN users u ON u.id=c.id_usuario
                    WHERE c.id_estancia=? AND c.tipo='medicamento' ORDER BY c.id DESC LIMIT 100",(id,))?;
                if filas.is_empty(){html.mensaje("Sin administraciones registradas.");}
                for (nombre,cantidad,detalle,autor,fecha) in filas{
                    let datos=detalle.and_then(|v|cifrado?.abrir(&v).ok()).unwrap_or_default();
                    let nota=datos.as_str().or_else(||datos["nota"].as_str()).unwrap_or_default();
                    entrada(&mut html,&nombre,&format!("Cantidad de catálogo: {:.3} · {nota}",cantidad as f64/1000.0),&autor,&fecha);
                    literal(&mut html,"Administración registrada",&datos,&[("dosis","Dosis y unidad"),("via","Vía"),("administrado_en","Fecha y hora de administración")]);
                }
            }
            Fuente::Captura(_) if f.codigo == "balance" => {
                balance(&mut html, db, &s, id, activa && !visor, cifrado, q.get("fecha").map(String::as_str), false)?;
            }
            Fuente::Captura(area)=>{
                if !crate::modulos::panel::infraestructura::existe(db,"hosp_registros_clinicos",None)? {
                    return Err(Error::Conflicto("Aplica la migración del expediente hospitalario."));
                }
                if !visor && activa && permiso(&s,area,"actualizar") && cifrado.is_some(){
                    let clave=identificador().ok_or(Error::Base)?;
                    write!(html,r#"<form class="amb-form" action="{ruta}" method="post"><input type="hidden" name="clave" value="{clave}">"#).unwrap();
                    html.push_str(r#"<label>Antecedentes y valoración<textarea name="valoracion" maxlength="6000" required></textarea></label>
                        <label>Plan y observaciones del profesional<textarea name="plan" maxlength="6000" required></textarea></label>"#);
                    html.push_str(r#"<button class="amb-btn hosp-btn-action" type="submit">Registrar</button></form>"#);
                }
                let filas:Vec<(String,String,String)>=db.exec("SELECT r.contenido,u.name,CONCAT_WS('',r.created_at) FROM hosp_registros_clinicos r JOIN users u ON u.id=r.id_usuario
                    WHERE r.id_estancia=? AND (r.formulario=? OR (? AND r.formulario='017')) ORDER BY r.id DESC",
                    (id,f.codigo,f.codigo=="018"))?;
                let mut pendientes=0;
                if filas.is_empty(){html.mensaje("Sin registros para esta selección.");}
                for (contenido,autor,fecha) in filas {
                    let datos=cifrado.and_then(|c|c.abrir(&contenido).ok());
                    if let Some(datos)=datos{
                        entrada(&mut html,f.titulo,"",&autor,&fecha);
                        objeto(&mut html,&datos);
                    }else {pendientes+=1;}
                }
                if pendientes>0 {html.mensaje("Hay registros cifrados que no se pudieron consultar.");}
            }
        }
        if let Some(lineas) = html.pdf {
            let codigo = if f.codigo == "017-protocolo" { "017" } else { f.codigo };
            let (nombres, apellidos, nacimiento): (String, String, String) = db.exec_first(
                "SELECT COALESCE(p.nombre,''),COALESCE(p.apellido,''),CONCAT_WS('',p.fecha_nacimiento)
                 FROM hosp_estancias h JOIN personas p ON p.id=h.id_persona WHERE h.id_empresa=? AND h.id=?",
                (s.empresa,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let paciente = pdf::Paciente {
                empresa: datos.0, identificacion: datos.1, sexo: datos.2.unwrap_or_default(),
                nombres, apellidos, nacimiento, estancia: Some(id),
            };
            let pdf = if matches!(f.fuente, Fuente::Complemento(35)) {
                orden_pdf::referencias(&paciente, &episodio::movimientos(db, &s, id, cifrado)?).ok_or(Error::Base)?
            } else { pdf::generar(codigo, f.titulo, &paciente, &lineas) };
            let archivo = if complemento.is_some() { "episodio" } else { codigo };
            return Ok(([(header::CONTENT_TYPE,"application/pdf".to_owned()),
                (header::CONTENT_DISPOSITION, format!("inline; filename=aitrol-{archivo}.pdf")),
                (header::CACHE_CONTROL,"private, no-store".to_owned()),
                (header::X_CONTENT_TYPE_OPTIONS,"nosniff".to_owned())], pdf).into_response());
        }
        html.push_str("</div></section>");
        Ok(cerrar(f.titulo,html.html))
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
        let (dia,contenido)=if f.codigo=="balance"{
            let dia=requerido(&datos,"fecha",10)?;
            if !aitrol::fiscal::fecha_iso_valida(dia) || dia>hoy.as_str(){
                return Err(Error::Campo("fecha","Selecciona la fecha del registro hasta el día actual."));
            }
            let ml=|clave|administracion::entero(&datos[clave]).filter(|n|*n<=100_000)
                .ok_or(Error::Campo(clave,"Ingresa un volumen entero en mililitros."));
            let ingreso=ml("ingreso")?;
            let egreso=ml("egreso")?;
            if ingreso==0 && egreso==0{return Err(Error::Campo("ingreso","Registra al menos un volumen mayor a cero."));}
            (dia,json!({"ingreso_ml":ingreso,"egreso_ml":egreso,"detalle":requerido_mayusculo(&datos,"detalle",255)?}))
        }else{
            (hoy.as_str(),json!({"valoracion":requerido_mayusculo(&datos,"valoracion",6000)?,"plan":texto_mayusculo(&datos,"plan",6000)?}))
        };
        transaccion_empresa(db,s.empresa,|db|{
            abierta(db,s.empresa,id)?;
            let previo:Option<(u64,String,String,String)>=db.exec_first(
                "SELECT id_usuario,formulario,CONCAT_WS('',fecha),contenido FROM hosp_registros_clinicos WHERE id_estancia=? AND clave=?",(id,clave))?;
            if let Some((autor,formulario,fecha,carga))=previo{
                let mismo_formulario=formulario==f.codigo || (f.codigo=="018" && formulario=="017");
                let mut anterior=cifrado.abrir(&carga).map_err(|_|Error::Base)?;
                super::hospital::normalizar_campos_guardados(&mut anterior,&["detalle","valoracion","plan"]);
                if autor==s.cuenta.usuario.id && mismo_formulario && dia==fecha && anterior==contenido{return Ok(());}
                return Err(Error::Conflicto("La clave ya corresponde a otro registro clínico."));
            }
            let marcado=marca(db);
            let sellado=cifrado.sellar_valor(&contenido).map_err(|_|Error::Base)?;
            db.exec_drop(&format!("INSERT INTO hosp_registros_clinicos (id_estancia,id_usuario,clave,formulario,fecha,contenido,created_at)
                VALUES (?,?,?,?,CAST(? AS DATE),?,{marcado})"),(id,s.cuenta.usuario.id,clave,f.codigo,dia,sellado))?;
            Ok(())
        })?;
        let destino = if f.codigo == "balance" && datos["regreso"] == "enfermeria" {
            format!("/hospital/servicios/enfermeria?estancia={id}&panel=balance&fecha={dia}#enfermeria-trabajo")
        } else {
            format!("/hospital/estancias/{id}/formularios/{}?fecha={dia}", f.codigo)
        };
        Ok(Redirect::to(&destino).into_response())
    }).await
}

#[cfg(test)]
mod pruebas_pdf {
    use super::*;

    #[test]
    fn examen_008_marca_por_valoracion_y_conserva_texto_anterior_sin_inferir_areas() {
        let datos = json!({"examen_areas": ["1R","9R","2S"], "campos":{
            "examen_fisico":"ESTADO PIEL - FANERAS: PRUEBA\nSEGUNDA LINEA\nESTADO RESPIRATORIO:"
        }});
        let previo = json!({"campos":{"examen_fisico":"TEXTO PREVIO <123>"}});
        let mut documento = Documento { html: String::new(), pdf: None };
        examen_emergencia(&mut documento, &datos, "Equipo", "2026-12-17 12:00");
        examen_emergencia(&mut documento, &previo, "Anterior", "2026-12-17 10:00");
        assert_eq!(documento.html.matches(" checked>").count(), 3);
        assert!(documento.html.contains("TEXTO PREVIO &lt;123&gt;"));
        documento.pdf = Some(pdf::Contenido::default());
        for (registro, autor) in [(&datos, "Equipo"), (&previo, "Anterior")] {
            examen_emergencia(&mut documento, registro, autor, "2026-12-17 12:00");
        }
        let bytes = pdf::generar("008", "Emergencia", &pdf::Paciente::default(), &documento.pdf.unwrap());
        let pdf = String::from_utf8_lossy(&bytes);
        let h = pdf.split_once("H. EXAMEN").unwrap().1.split_once("I. EXAMEN").unwrap().0;
        assert_eq!(h.matches("[X]").count(), 3);
        for texto in ["[X] 1R Piel", "[X] 9R Axilas", "[X] 2S Respiratorio", "[ ] 2R Cabeza",
            "ESTADO PIEL - FANERAS: PRUEBA", "SEGUNDA LINEA", "TEXTO PREVIO", "Equipo", "Anterior"] {
            assert!(h.contains(texto), "{texto}");
        }
        assert!(!h.contains("ESTADO RESPIRATORIO:"));
    }

    #[test]
    fn antecedentes_con_detalle_aparecen_en_la_seccion_e_del_008() {
        let datos = json!({"antecedentes": {
            "patologicos": "ASMA BRONQUIAL: DESDE 2010",
            "familiares": "DIABETES MELLITUS: MADRE"
        }});
        let mut documento = Documento { html: String::new(), pdf: None };
        antecedentes_emergencia(&mut documento, &datos);
        assert!(documento.html.contains("ASMA BRONQUIAL: DESDE 2010"));
        assert!(documento.html.contains("DIABETES MELLITUS: MADRE"));
        documento.pdf = Some(pdf::Contenido::default());
        antecedentes_emergencia(&mut documento, &datos);
        let bytes = pdf::generar("008", "Emergencia", &pdf::Paciente::default(), &documento.pdf.unwrap());
        let pdf = String::from_utf8_lossy(&bytes);
        let seccion = pdf.split_once("ANTECEDENTES PERSONALES Y FAMILIARES").unwrap().1
            .split_once("ENFERMEDAD O PROBLEMA ACTUAL").unwrap().0;
        assert!(seccion.contains("ASMA BRONQUIAL: DESDE 2010"));
        assert!(seccion.contains("DIABETES MELLITUS: MADRE"));
    }

    #[test]
    fn el_pdf_clinico_conserva_el_texto_y_paginas_de_la_ficha() {
        let mut documento = Documento { html: String::new(), pdf: Some(pdf::Contenido::default()) };
        literal(&mut documento, "Datos del paciente", &json!({"paciente": "Persona & Cía."}), &[("paciente", "Nombre")]);
        entrada(&mut documento, "Observaciones", &"Nota de prueba (A)\n".repeat(60), "Profesional", "2026-12-13 09:30:00");
        assert!(documento.html.contains("Persona &amp; Cía."));
        let pdf = pdf::generar("008","Emergencia", &pdf::Paciente::default(), &documento.pdf.unwrap());
        assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
        assert!(pdf.windows(b"Persona & C\xeda.".len()).any(|w| w == b"Persona & C\xeda."));
        let pdf = String::from_utf8_lossy(&pdf);
        assert!(pdf.matches("/Type /Page ").count() >= 2 && pdf.contains(r"Nota de prueba \(A\)"));
    }
}
