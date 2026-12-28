use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::{
    modulos::configuracion::{
        administracion::{self, Acceso, Error, Sesion},
        empresas::{ambiente_sri, firma},
        persistencia::marca,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{factura_xml, nota_credito, ride, sri, xml};

pub(crate) mod certificacion;
mod consulta_clave;
mod firma_local;
mod vigencia;

pub(super) const RUTA: &str = "/tributario/comprobantes-electronicos";
pub(super) const PERMISO: &str = "tributario.documentos.index";
const GUIAS: &str = " FROM inv_guias_remision g JOIN inv_operaciones o ON o.id_empresa=g.id_empresa AND o.id=g.id_operacion
    JOIN inv_bodegas b ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega WHERE g.id_empresa=? AND b.id_sucursal=? ";
#[derive(Clone, Copy, PartialEq)]
struct Tipo {
    ruta: &'static str,
    titulo: &'static str,
    xml: &'static str,
    codigo: &'static str,
    modulo: &'static str,
    seccion: &'static str,
    permiso: &'static str,
}

const TIPOS: [Tipo; 10] = [
    Tipo {
        ruta: "facturas",
        titulo: "Facturas",
        xml: "factura",
        codigo: "01",
        modulo: "ventas",
        seccion: "documentos",
        permiso: "ventas.documentos.index",
    },
    Tipo {
        ruta: "retenciones",
        titulo: "Retenciones",
        xml: "comprobanteRetencion",
        codigo: "07",
        modulo: "compras",
        seccion: "retenciones",
        permiso: "compras.retenciones.index",
    },
    Tipo {
        ruta: "guias",
        titulo: "Guías de remisión",
        xml: "guiaRemision",
        codigo: "06",
        modulo: "",
        seccion: "",
        permiso: "inventarios.movimientos.index",
    },
    Tipo {
        ruta: "notas-credito",
        titulo: "Notas de crédito",
        xml: "notaCredito",
        codigo: "04",
        modulo: "ventas",
        seccion: "notas-credito",
        permiso: "ventas.notas-credito.index",
    },
    Tipo {
        ruta: "notas-debito",
        titulo: "Notas de débito",
        xml: "notaDebito",
        codigo: "05",
        modulo: "ventas",
        seccion: "notas-debito",
        permiso: "ventas.notas-debito.index",
    },
    Tipo {
        ruta: "liquidaciones",
        titulo: "Liquidaciones",
        xml: "liquidacionCompra",
        codigo: "03",
        modulo: "compras",
        seccion: "liquidaciones",
        permiso: "proveedores.documentos.liquidaciones-de-compra",
    },
    Tipo { ruta: "facturas-recibidas", titulo: "Facturas recibidas", xml: "factura", codigo: "01", modulo: "compras", seccion: "documentos", permiso: "compras.documentos.index" },
    Tipo { ruta: "retenciones-recibidas", titulo: "Retenciones recibidas", xml: "comprobanteRetencion", codigo: "07", modulo: "ventas", seccion: "retenciones", permiso: "ventas.retenciones.index" },
    Tipo { ruta: "notas-credito-recibidas", titulo: "Notas de crédito recibidas", xml: "notaCredito", codigo: "04", modulo: "compras", seccion: "notas-credito", permiso: "compras.notas-credito.index" },
    Tipo { ruta: "notas-debito-recibidas", titulo: "Notas de débito recibidas", xml: "notaDebito", codigo: "05", modulo: "compras", seccion: "notas-debito", permiso: "compras.notas-debito.index" },
];

impl Tipo {
    fn guia(self) -> bool {
        self.codigo == "06"
    }

    fn recibido(self) -> bool {
        matches!((self.modulo, self.codigo), ("compras", "01" | "04" | "05") | ("ventas", "07"))
    }

    fn validar(s: &Sesion, ruta: &str) -> Result<Self, Error> {
        let tipo = TIPOS
            .into_iter()
            .find(|tipo| tipo.ruta == ruta)
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if !s.cuenta.permiso(tipo.permiso, "leer") {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        Ok(tipo)
    }
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .merge(firma_local::rutas())
        .merge(vigencia::rutas())
        .route(RUTA, get(listado))
        .route("/ventas/documentos/{registro}/sri/consultar",post(consultar_factura_compatible))
        .route("/compras/retenciones/{registro}/emitir",post(emitir_retencion_compatible))
        .route("/inventarios/movimientos/{registro}/guia-remision/sri/{accion}",post(accion_guia_compatible))
        .route(
            &format!("{RUTA}/{{tipo}}/{{id}}"),
            get(detalle).post(consultar_clave).layer(DefaultBodyLimit::max(2048)),
        )
        .route(
            &format!("{RUTA}/{{tipo}}/{{id}}/accion/{{accion}}"),
            post(accion),
        )
        .route(
            &format!("{RUTA}/{{tipo}}/{{id}}/xml/{{archivo}}"),
            get(archivo),
        )
        .route(
            &format!("{RUTA}/{{tipo}}/{{id}}/respuesta-sri/{{evento}}"),
            get(respuesta_sri),
        )
}

async fn listado(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move |db,s| {
        let tipo = if let Some(tipo) = filtros.get("tipo") { Tipo::validar(&s,tipo)? } else {
            TIPOS.into_iter().find(|tipo| s.cuenta.permiso(tipo.permiso,"leer")).ok_or(Error::Estado(StatusCode::FORBIDDEN))?
        };
        let periodo = s.periodo(db)?;
        let sucursal = s.sucursal()?;
        let desde = format!("{periodo}-01-01");
        let hasta = format!("{periodo}-12-31");
        let q = filtros.get("q").map_or("", |valor| valor.trim());
        if q.chars().count() > 100 { return Err(Error::Campo("q","La búsqueda admite hasta 100 caracteres.")); }
        let patron = format!("%{}%",q.to_lowercase());
        let pagina: u32 = filtros.get("pagina").and_then(|v| v.parse().ok()).filter(|p| *p <= 100_000).unwrap_or(0);
        let offset = pagina * 30;
        type Fila = (u64, String, String, Option<String>, bool);
        let filas: Vec<Fila> = if tipo.guia() {
            db.exec(format!("SELECT g.id_operacion,g.numero_sri,g.transportista,g.estado_sri,g.xml_firmado IS NOT NULL {GUIAS}
                AND g.numero_sri IS NOT NULL AND g.fecha_inicio BETWEEN ? AND ?
                AND (LOWER(g.numero_sri) LIKE ? OR LOWER(g.transportista) LIKE ?) ORDER BY g.id DESC LIMIT 31 OFFSET ?"),
                (s.empresa,sucursal,&desde,&hasta,&patron,&patron,offset))?
        } else {
            let prioridad = sri::PRIORIDAD_ESTADO;
            let estado_documento = format!("(SELECT c.estado FROM com_sri_consultas c WHERE c.id_empresa=d.id_empresa AND c.id_documento=d.id ORDER BY {prioridad} LIMIT 1)");
            let clave_recibida = db.sql("JSON_UNQUOTE(JSON_EXTRACT(d.datos_factura,'$.clave_acceso'))","d.datos_factura->>'clave_acceso'");
            let filtro_recibidos = if tipo.recibido() { format!("AND (LENGTH(COALESCE({clave_recibida},''))=49 OR LENGTH(d.numero)=49)") } else { String::new() };
            db.exec(format!("SELECT d.id,d.numero,d.tercero,CASE WHEN {estado_documento}='ANULADO' THEN 'ANULADO' WHEN d.anulado_at IS NOT NULL THEN 'ANULADA_INTERNA' ELSE {estado_documento} END,
                EXISTS(SELECT 1 FROM com_firmas_facturas f WHERE f.id_empresa=d.id_empresa AND f.id_documento=d.id)
                FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo=? AND d.tipo=? AND d.fecha BETWEEN ? AND ?
                {filtro_recibidos} AND (LOWER(d.numero) LIKE ? OR LOWER(d.tercero) LIKE ?) ORDER BY d.fecha DESC,d.id DESC LIMIT 31 OFFSET ?"),
                (s.empresa,sucursal,tipo.modulo,tipo.seccion,&desde,&hasta,&patron,&patron,offset))?
        };
        let mut html = format!(r#"<div class="app-content py-3"><div class="container-fluid"><h1 class="h3 mb-3">Comprobantes electrónicos</h1>
            <div class="card"><div class="card-body"><nav class="nav nav-pills gap-1 mb-3" aria-label="Tipo de comprobante">"#);
        for opcion in TIPOS.into_iter().filter(|opcion| s.cuenta.permiso(opcion.permiso,"leer")) {
            let clase = if tipo == opcion { " active" } else { "" };
            write!(html,r#"<a class="nav-link{clase}" href="{RUTA}?tipo={}">{}</a>"#,opcion.ruta,opcion.titulo).unwrap();
        }
        write!(html,r#"</nav><form method="get" action="{RUTA}" class="d-flex gap-2 align-items-end flex-wrap">
            <input type="hidden" name="tipo" value="{}"><label class="form-label mb-0">Comprobante o tercero
            <input type="search" class="form-control" name="q" value="{}" maxlength="100"></label>
            <button class="btn btn-primary">Buscar</button></form></div>
            <div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Número</th><th>Tercero</th><th>Estado SRI</th><th>Acciones</th></tr></thead><tbody>"#,
            tipo.ruta,e(q)).unwrap();
        for (id,numero,tercero,estado,firmado) in filas.iter().take(30) {
            let (texto,clase) = etiqueta(estado.as_deref().or_else(||tipo.recibido().then_some("PENDIENTE")),*firmado);
            write!(html,r#"<tr><th scope="row">{}</th><td>{}</td><td><span class="badge {clase}">{}</span></td>
                <td><a class="btn btn-sm btn-outline-primary" href="{RUTA}/{}/{id}">Revisar</a></td></tr>"#,
                e(numero),e(tercero),e(texto),tipo.ruta).unwrap();
        }
        if filas.is_empty() { html.push_str(r#"<tr><td colspan="4" class="text-center text-body-secondary py-3">Sin comprobantes para esta búsqueda.</td></tr>"#); }
        html.push_str("</tbody></table></div>");
        if pagina > 0 || filas.len() > 30 {
            let q = super::codificar_busqueda(q);
            html.push_str(r#"<div class="card-footer d-flex gap-2">"#);
            for (visible,destino,etiqueta) in [(pagina>0,pagina.saturating_sub(1),"Anterior"),(filas.len()>30,pagina+1,"Siguiente")] {
                if visible { write!(html,r#"<a class="btn btn-outline-secondary btn-sm" href="{RUTA}?tipo={}&amp;q={q}&amp;pagina={destino}">{etiqueta}</a>"#,tipo.ruta).unwrap(); }
            }
            html.push_str("</div>");
        }
        html.push_str("</div></div></div>");
        s.pagina(db,"Comprobantes electrónicos",PERMISO,&html)
    }).await
}

struct Documento {
    numero: String,
    fecha: String,
    clave: String,
    fiscal: Value,
    estado: Option<String>,
    generado: Option<String>,
    firmado: Option<String>,
    autorizado: Option<String>,
    anulado: bool,
    mensajes: Option<String>,
    fecha_mensajes: Option<String>,
    tiene_respuesta_guia: bool,
}

impl Documento {
    fn autorizado(&self) -> bool {
        self.autorizado.is_some() || matches!(self.estado.as_deref(), Some("AUTORIZADO" | "ANULADO" | "PENDIENTE_ANULAR" | "VIGENCIA_NO_AUTORIZADO"))
    }

    fn puede_regenerar(&self, tipo: Tipo) -> bool {
        tipo.codigo == "01"
            && !tipo.recibido()
            && !self.anulado
            && !self.autorizado()
            && matches!(
                self.estado.as_deref(),
                None | Some("PENDIENTE" | "PENDIENTE_FIRMA" | "FIRMADO" | "SIN_RESPUESTA"
                    | "NO_AUTORIZADO" | "RECEPCION_RECHAZADA" | "DEVUELTA")
            )
    }

    fn regenerado_pendiente(&self) -> bool {
        self.fiscal["xml_regenerado"].is_string() && self.firmado.is_none()
    }

    fn factura_local_anterior(&self, tipo: Tipo) -> bool {
        tipo.codigo == "01"
            && self.firmado.as_deref().is_some_and(|xml| {
                roxmltree::Document::parse(xml).is_ok_and(|documento| {
                    documento.root_element().attribute("version") != Some(factura_xml::VERSION)
                })
            })
    }
}

fn cargar(
    db: &mut Conexion,
    s: &Sesion,
    tipo: Tipo,
    id: u64,
    bloquear: bool,
) -> Result<Documento, Error> {
    cargar_en_ambito(db,s.empresa,s.sucursal()?,tipo,id,bloquear)
}

fn cargar_en_ambito(
    db: &mut Conexion,
    empresa: u64,
    sucursal: u64,
    tipo: Tipo,
    id: u64,
    bloquear: bool,
) -> Result<Documento, Error> {
    let lock = if bloquear { " FOR UPDATE" } else { "" };
    let falta = || Error::Estado(StatusCode::NOT_FOUND);
    if tipo.guia() {
        type Guia = (
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            bool,
        );
        let fecha = sri::fecha_evento(db, "COALESCE(g.updated_at,g.created_at)");
        let (numero,clave,estado,generado,firmado,autorizado,mensajes,fecha_mensajes,tiene_respuesta_guia): Guia = db.exec_first(
            format!("SELECT g.numero_sri,g.clave_acceso,g.estado_sri,g.xml_generado,g.xml_firmado,g.xml_autorizado,g.mensajes_sri,{fecha},g.respuestas_sri IS NOT NULL
                {GUIAS} AND g.id_operacion=? AND g.numero_sri IS NOT NULL{lock}"),(empresa,sucursal,id))?.ok_or_else(falta)?;
        let anulado = estado.as_deref() == Some("ANULADA_INTERNA");
        return Ok(Documento {
            numero,
            fecha: String::new(),
            clave,
            fiscal: Value::Null,
            estado,
            generado,
            firmado,
            autorizado,
            anulado,
            mensajes,
            fecha_mensajes,
            tiene_respuesta_guia,
        });
    }
    let fecha = db.sql("CAST(d.fecha AS CHAR)", "CAST(d.fecha AS TEXT)");
    let (numero,fecha,fiscal,anulado): (String,String,Option<String>,bool) = db.exec_first(
        format!("SELECT d.numero,{fecha},d.datos_factura,d.anulado_at IS NOT NULL FROM com_documentos d
            WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=? AND d.modulo=? AND d.tipo=?{lock}"),
        (empresa,sucursal,id,tipo.modulo,tipo.seccion))?.ok_or_else(falta)?;
    let fiscal: Value = fiscal
        .as_deref()
        .and_then(|datos| serde_json::from_str(datos).ok())
        .unwrap_or_default();
    let clave = fiscal["clave_acceso"]
        .as_str()
        .or_else(|| tipo.recibido().then(|| aitrol::fiscal::clave_de_acceso(&numero)).flatten())
        .unwrap_or_default()
        .to_owned();
    let generado = fiscal["xml_recibido"]
        .as_str()
        .or_else(|| fiscal["xml_retencion"].as_str())
        .or_else(|| fiscal["xml_generado"].as_str())
        .map(str::to_owned);
    let firmado = db.exec_first(
        "SELECT xml_firmado FROM com_firmas_facturas WHERE id_empresa=? AND id_documento=?",
        (empresa, id),
    )?;
    let prioridad = sri::PRIORIDAD_ESTADO;
    let evento: Option<(String,String)> = db.exec_first(format!("SELECT c.estado,c.mensajes FROM com_sri_consultas c
        WHERE c.id_empresa=? AND c.id_documento=? ORDER BY {prioridad} LIMIT 1"),(empresa,id))?;
    let (mut estado, mensajes) = evento.map_or((None,None), |(estado,mensajes)| (Some(estado),Some(mensajes)));
    let autorizado: Option<String> = db.exec_first("SELECT xml_autorizado FROM com_sri_consultas
        WHERE id_empresa=? AND id_documento=? AND estado='AUTORIZADO' AND xml_autorizado IS NOT NULL AND xml_autorizado<>'' ORDER BY id DESC LIMIT 1",(empresa,id))?;
    if matches!(estado.as_deref(), Some("SIN_RESPUESTA" | "ERROR")) {
        let recepcion: Option<String> = db.exec_first(
            "SELECT estado FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND estado IN (
               'EN_PROCESO','RECIBIDA','RECEPCION_CONFIRMADA','RECEPCION_INCIERTA','XML_INVALIDO',
               'NO_AUTORIZADO','RECEPCION_RECHAZADA','DEVUELTA','PENDIENTE_FIRMA'
             ) ORDER BY id DESC LIMIT 1",
            (empresa, id),
        )?;
        if recepcion_en_espera(recepcion.as_deref()) {
            estado = recepcion;
        }
    }
    if tipo.recibido() && estado.is_none() {
        estado = Some(if generado.is_some() { "XML_RECIBIDO" } else { "PENDIENTE" }.to_owned());
    }
    Ok(Documento {
        numero,
        fecha,
        clave,
        fiscal,
        estado,
        generado,
        firmado,
        autorizado,
        anulado,
        mensajes,
        fecha_mensajes: None,
        tiene_respuesta_guia: false,
    })
}

fn etiqueta(estado: Option<&str>, firmado: bool) -> (&str, &str) {
    match estado {
        Some("ANULADA_INTERNA") => ("Anulado internamente", "text-bg-secondary"),
        Some("EN_PROCESO" | "RECIBIDA" | "RECEPCION_CONFIRMADA") => {
            ("Pendiente de autorización", "text-bg-warning")
        }
        Some("PENDIENTE_FIRMA" | "FIRMADA" | "FIRMADO") | None if firmado => {
            ("Firmado · pendiente de envío", "text-bg-info")
        }
        Some("PENDIENTE_FIRMA") | None => ("Pendiente de firma", "text-bg-secondary"),
        Some(estado) => sri::etiqueta(estado),
    }
}

fn mensajes_html(html: &mut String, mensajes: &str) {
    let avisos: Value = serde_json::from_str(mensajes).unwrap_or_default();
    for mensaje in avisos.as_array().into_iter().flatten() {
        if let Some(texto) = mensaje.as_str().or_else(|| mensaje["mensaje"].as_str()) {
            write!(html, "<li>{}</li>", e(texto)).unwrap();
        }
    }
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((tipo, id)): Path<(String, u64)>,
) -> Response {
    let configuracion = estado.clone();
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        false,
        move |db, s| ficha(db, &s, Tipo::validar(&s, &tipo)?, id, None, None, &configuracion),
    )
    .await
}

async fn consultar_clave(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((tipo, id)): Path<(String, u64)>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    let configuracion = estado.clone();
    administracion::ejecutar(estado, headers, Acceso::Operativo(PERMISO, "leer"), true, move |db, s| {
        let tipo = Tipo::validar(&s, &tipo)?;
        let clave = datos["clave_acceso"].as_str().unwrap_or_default().trim();
        cargar(db, &s, tipo, id, false)?;
        let mut respuesta = match consulta_clave::verificar(&s, clave, &configuracion) {
            Ok(resultado) => ficha(db, &s, tipo, id, None, Some(&resultado), &configuracion)?,
            Err(Error::Campo(_, mensaje)) if !s.json => {
                let mut respuesta = ficha(db, &s, tipo, id, Some(mensaje), None, &configuracion)?;
                *respuesta.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                respuesta
            }
            Err(error) => return Err(error),
        };
        respuesta.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("private, no-store"));
        Ok(respuesta)
    }).await
}

fn ficha(
    db: &mut Conexion,
    s: &Sesion,
    tipo: Tipo,
    id: u64,
    error: Option<&str>,
    consulta: Option<&consulta_clave::Consulta<'_>>,
    configuracion: &Estado,
) -> Result<Response, Error> {
    let d = cargar(db, s, tipo, id, false)?;
    let estado = if d.anulado && d.estado.as_deref() != Some("ANULADO") {
        Some("ANULADA_INTERNA")
    } else {
        d.estado.as_deref()
    };
    let (texto, clase) = etiqueta(estado, d.firmado.is_some());
    let ruta = format!("{RUTA}/{}/{id}", tipo.ruta);
    let mut html = format!(
        r#"<div class="app-content py-3"><div class="container-fluid"><a href="{RUTA}?tipo={}">Volver a comprobantes</a>
            <section class="card mt-3"><header class="card-header d-flex justify-content-between align-items-center gap-2">
            <h1 class="h5 mb-0">{} · {}</h1><span class="badge {clase}">{}</span></header><div class="card-body">"#,
        tipo.ruta,
        tipo.titulo,
        e(&d.numero),
        e(texto)
    );
    if let Some(error) = error {
        write!(
            html,
            r#"<div class="alert alert-danger" role="alert">{}</div>"#,
            e(error)
        )
        .unwrap();
    }
    write!(html,r#"
            <dl><dt>Clave de acceso</dt><dd class="text-break">{}</dd><dt>Ambiente</dt><dd>{}</dd></dl><div class="d-flex gap-2 flex-wrap">"#,
            e(&d.clave), match d.clave.as_bytes().get(23) {Some(b'1')=>"Pruebas",Some(b'2')=>"Producción",_=>"Por generar"}).unwrap();
    for (visible, nombre, titulo) in [
        (
            !tipo.recibido() && tipo.codigo!="01" && d.generado.is_some(),
            "generado",
            "XML generado",
        ),
        (tipo.recibido() && d.generado.is_some(), "recibido", "XML recibido"),
        (!tipo.recibido() && tipo.codigo!="01" && d.firmado.is_some(), "firmado", "XML firmado"),
        (d.autorizado.is_some(), "autorizado", "XML de autorización"),
        (matches!(tipo.codigo,"01" | "03" | "04" | "05" | "07") && d.autorizado.is_some() && estado == Some("AUTORIZADO"), "pdf", "Descargar PDF"),
    ] {
        if visible {
            write!(
                html,
                r#"<a class="btn btn-outline-secondary" href="{ruta}/xml/{nombre}">{titulo}</a>"#
            )
            .unwrap();
        }
    }
    if tipo.guia() && d.autorizado.is_some() && estado==Some("AUTORIZADO") {
        write!(html,r#"<a class="btn btn-outline-secondary" href="/inventarios/movimientos/{id}/guia-remision/archivo/pdf?descargar=1">Descargar RIDE de la guía</a>"#).unwrap();
    }
    html.push_str("</div>");
    if !d.clave.is_empty() && d.puede_regenerar(tipo) && s.cuenta.permiso(tipo.permiso, "actualizar") {
        html.push_str(r#"<p class="small text-body-secondary mt-2 mb-0">Al regenerar una factura pendiente de envío se usa el ambiente actual de la empresa.</p>"#);
    }
    html.push_str("</div>");
    vigencia::acciones(&mut html, s, tipo, &d, &ruta);
    if tipo.codigo == "04" && !tipo.recibido() && !d.anulado {
        let reposiciones = d.fiscal["nota_credito_reposiciones"].as_array().map_or(0, Vec::len);
        if reposiciones > 0 {
            let (clase, mensaje) = if aplicacion_pendiente(tipo, &d.fiscal) {
                if estado == Some("AUTORIZADO") && d.autorizado.is_some() {
                    ("warning", "La nota está autorizada. Aplica la nota para completar el reingreso de mercadería al inventario y su asiento contable.")
                } else {
                    ("info", "Devolución de mercadería pendiente. Se reingresará a la bodega original cuando el SRI autorice la nota y Aitrol confirme la aplicación.")
                }
            } else {
                ("success", "Devolución de mercadería aplicada. Consulta el kardex del producto para ver la entrada y la existencia actualizada.")
            };
            write!(html,r#"<div class="card-footer"><div class="alert alert-{clase} mb-0" role="status"><i class="bi bi-box-seam me-1"></i>{mensaje}</div></div>"#).unwrap();
        }
    }
    let tiene_acciones = !tipo.recibido() && !d.anulado
        && !d.autorizado()
        && !d.clave.is_empty()
        && (s.cuenta.permiso(tipo.permiso, "actualizar")
            || tipo.guia() && s.cuenta.permiso(tipo.permiso, "escribir"));
    if !d.anulado && estado == Some("AUTORIZADO") && d.autorizado.is_some() && aplicacion_pendiente(tipo,&d.fiscal)
        && s.cuenta.permiso(tipo.permiso,"actualizar") {
        write!(html,r#"<div class="card-footer"><form method="post" action="{ruta}/accion/aplicar" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}"><button class="btn btn-primary">Aplicar nota autorizada</button></form></div>"#).unwrap();
    }
    if tiene_acciones {
        html.push_str(r#"<div id="acciones-sri" class="card-footer d-flex gap-2 flex-wrap">"#);
        let renovar = matches!(estado, Some("NO_AUTORIZADO" | "RECEPCION_RECHAZADA"))
            || d.factura_local_anterior(tipo);
        let tiene_xml = d.generado.is_some() || tipo.codigo == "01";
        let espera = recepcion_en_espera(estado);
        let admite_envio = (tiene_xml || d.firmado.is_some())
            && (!espera || (estado == Some("RECEPCION_INCIERTA") && d.firmado.is_some()));
        let bloqueo = if admite_envio { bloqueo_produccion(db, s.empresa, &d.clave, configuracion)? } else { None };
        if let Some(mensaje) = bloqueo {
            write!(html,r#"<p class="alert alert-warning w-100 mb-0" role="status">{}</p>"#, e(mensaje)).unwrap();
        }
        for (visible, accion, titulo) in [
            (d.puede_regenerar(tipo), "regenerar", "Regenerar XML"),
            (
                !espera && tiene_xml && (d.firmado.is_none() || renovar),
                "firmar",
                if d.regenerado_pendiente() || (renovar && d.firmado.is_some()) {
                    "Volver a firmar"
                } else {
                    "Firmar XML"
                },
            ),
            (true, "consultar", "Consultar autorización"),
            (
                admite_envio && !d.regenerado_pendiente() && bloqueo.is_none(),
                "reprocesar",
                match (estado, d.clave.as_bytes().get(23)) {
                    (Some("RECEPCION_INCIERTA"), _) => "Reintentar envío al SRI",
                    (_, Some(b'1')) => "Enviar al SRI (Pruebas)",
                    _ => "Enviar al SRI (Producción)",
                },
            ),
        ] {
            if visible {
                let estilo = if accion == "reprocesar" { "btn-primary" } else { "btn-outline-primary" };
                write!(html,r#"<form method="post" action="{ruta}/accion/{accion}" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}"><button class="btn {estilo}">{titulo}</button></form>"#).unwrap();
            }
        }
        html.push_str("</div>");
    }
    html.push_str("</section>");
    consulta_clave::formulario(&mut html, &ruta, &d.clave, consulta, tiene_acciones);
    type Evento = (u64, String, String, Option<String>, bool);
    let historial: Vec<Evento> = if tipo.guia() {
        d.mensajes
            .map(|mensajes| vec![(0, estado.unwrap_or("PENDIENTE").to_owned(), mensajes, d.fecha_mensajes, d.tiene_respuesta_guia)])
            .unwrap_or_default()
    } else {
        let fecha = sri::fecha_evento(db, "created_at");
        db.exec(format!("SELECT id,estado,mensajes,{fecha},respuestas_sri IS NOT NULL FROM com_sri_consultas
            WHERE id_empresa=? AND id_documento=? ORDER BY id DESC LIMIT 50"), (s.empresa,id))?
    };
    html.push_str(r#"<section class="card"><header class="card-header d-flex flex-wrap justify-content-between gap-2">
        <h2 class="h6 mb-0">Historial SRI</h2><small class="text-body-secondary">Hora de Guayaquil</small></header><div class="card-body">"#);
    if historial.is_empty() {
        html.push_str("Sin eventos registrados.");
    }
    for (evento, estado, mensajes, fecha, tiene_respuesta) in historial {
        write!(
            html,
            r#"<div class="d-flex flex-wrap align-items-baseline gap-2 mb-1"><h3 class="h6 mb-0">{}</h3>"#,
            e(sri::etiqueta(&estado).0)
        )
        .unwrap();
        if let Some(fecha) = fecha {
            write!(html, r#"<small class="text-body-secondary">{}</small>"#, e(&fecha)).unwrap();
        }
        if tiene_respuesta {
            enlace_respuesta(&mut html, &ruta, evento);
        }
        html.push_str("</div><ul>");
        mensajes_html(&mut html, &mensajes);
        html.push_str("</ul>");
    }
    html.push_str("</div></section></div></div>");
    s.pagina(db, "Comprobante electrónico", PERMISO, &html)
}

pub(super) fn enlace_respuesta(html: &mut String, ruta: &str, evento: u64) {
    write!(html, r#"<a class="small" href="{ruta}/respuesta-sri/{evento}" target="_blank" rel="noopener noreferrer">Ver respuesta original del SRI</a>"#).unwrap();
}

async fn respuesta_sri(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((tipo, id, evento)): Path<(String, u64, u64)>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(PERMISO, "leer"), false, move |db, s| {
        let tipo = Tipo::validar(&s, &tipo)?;
        cargar(db, &s, tipo, id, false)?;
        let respuestas: Option<String> = if tipo.guia() && evento == 0 {
            db.exec_first("SELECT respuestas_sri FROM inv_guias_remision
                WHERE id_empresa=? AND id_operacion=? AND respuestas_sri IS NOT NULL", (s.empresa, id))?
        } else if !tipo.guia() && evento != 0 {
            db.exec_first("SELECT respuestas_sri FROM com_sri_consultas
                WHERE id_empresa=? AND id_documento=? AND id=? AND respuestas_sri IS NOT NULL", (s.empresa, id, evento))?
        } else {
            None
        };
        let respuestas = respuestas.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let registros: Vec<serde_json::Value> = serde_json::from_str(&respuestas).map_err(|_| Error::Base)?;
        let intercambios: Vec<_> = registros.iter().map(sri::Intercambio::desde_json)
            .collect::<Option<_>>().ok_or(Error::Base)?;
        Ok(([
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ], sri::texto_original(&intercambios)).into_response())
    }).await
}

fn clave_valida(db: &mut Conexion, empresa: u64, tipo: Tipo, clave: &str) -> Result<(), Error> {
    let ruc: String = db
        .exec_first("SELECT ruc FROM erp_empresas WHERE id=?", (empresa,))?
        .ok_or(Error::Base)?;
    if aitrol::fiscal::clave_de_acceso(clave).is_none()
        || clave.get(8..10) != Some(tipo.codigo)
        || clave.get(10..23) != Some(ruc.as_str())
        || !matches!(clave.as_bytes().get(23), Some(b'1' | b'2'))
        || aitrol::fiscal::verificador(&clave[..48]) != Some(clave.as_bytes()[48] - b'0')
    {
        return Err(Error::Campo(
            "sri",
            "El comprobante debe tener una clave fiscal válida del RUC de la empresa.",
        ));
    }
    Ok(())
}

fn generado(
    db: &mut Conexion,
    empresa: u64,
    tipo: Tipo,
    id: u64,
    d: &Documento,
) -> Result<String, Error> {
    if tipo.codigo == "01" {
        if let Some(xml) = d.fiscal["xml_regenerado"].as_str() {
            return Ok(xml.to_owned());
        }
        return factura_xml::generar(db, empresa, id, &d.fecha, &d.clave, &d.fiscal);
    }
    d.generado.clone().ok_or(Error::Conflicto(
        "Genera el XML fiscal en el módulo de origen antes de procesar este comprobante.",
    ))
}

fn regenerar(
    db: &mut Conexion,
    s: &Sesion,
    tipo: Tipo,
    id: u64,
    mut d: Documento,
    estado: &Estado,
) -> Result<&'static str, Error> {
    if !d.puede_regenerar(tipo) {
        return Err(Error::Conflicto(
            "La regeneración está disponible para facturas vigentes sin autorización ni recepción pendiente.",
        ));
    }
    clave_valida(db, s.empresa, tipo, &d.clave)?;
    let ambiente = ambiente_sri(db, s.empresa, estado.fiscal.ambiente)?;
    if !matches!(ambiente, 1 | 2) {
        return Err(Error::Campo("sri", "Selecciona un ambiente SRI válido en Empresas."));
    }
    let ambiente_distinto = d.clave.as_bytes()[23] != b'0' + ambiente;
    let cambia_ambiente = ambiente_distinto && !tiene_envio_anterior(db, s.empresa, id)?;
    let mensaje = if cambia_ambiente {
        "XML regenerado con la clave del ambiente actual. Selecciona Volver a firmar."
    } else if ambiente_distinto {
        "XML regenerado con la clave original por el historial de envío. Selecciona Volver a firmar."
    } else {
        "XML regenerado y validado. Selecciona Volver a firmar."
    };
    let mut detalle = "XML regenerado y validado. Pendiente de una nueva firma.".to_owned();
    if cambia_ambiente {
        let anterior = d.clave;
        let base = format!("{}{ambiente}{}", &anterior[..23], &anterior[24..48]);
        let verificador = aitrol::fiscal::verificador(&base).ok_or(Error::Base)?;
        d.clave = format!("{base}{verificador}");
        d.fiscal["clave_acceso"] = json!(d.clave);
        d.fiscal["ambiente"] = json!(ambiente.to_string());
        detalle = format!("{detalle} Ambiente actualizado. Clave anterior {anterior}. Nueva clave {}.", d.clave);
    }
    let xml = factura_xml::generar(db, s.empresa, id, &d.fecha, &d.clave, &d.fiscal)?;
    validar_xml(tipo, &d.clave, &xml)?;
    firma::validar_xml(&estado.raiz_proyecto, tipo.xml, &xml, false)?;
    if !cambia_ambiente && d.regenerado_pendiente() && d.fiscal["xml_regenerado"].as_str() == Some(xml.as_str()) {
        return Ok(mensaje);
    }
    d.fiscal["xml_regenerado"] = json!(xml);
    if let Some(anterior) = d.firmado.take() {
        d.fiscal["xml_firmado_anterior"] = json!(anterior);
        db.exec_drop(
            "DELETE FROM com_firmas_facturas WHERE id_empresa=? AND id_documento=?",
            (s.empresa, id),
        )?;
    }
    db.exec_drop(
        &format!("UPDATE com_documentos SET datos_factura=?,updated_at={} WHERE id_empresa=? AND id=?",
            marca(db)),
        (d.fiscal.to_string(), s.empresa, id),
    )?;
    registrar(db, s, tipo, id, sri::Resultado::nuevo("PENDIENTE_FIRMA", &detalle))?;
    Ok(mensaje)
}

fn tiene_envio_anterior(db: &mut Conexion, empresa: u64, documento: u64) -> Result<bool, Error> {
    Ok(db.exec_first::<u64, _>("SELECT id FROM com_sri_consultas WHERE id_empresa=? AND id_documento=?
        AND (xml_autorizado IS NOT NULL OR estado IN ('RECIBIDA','RECEPCION_CONFIRMADA','RECEPCION_INCIERTA',
            'EN_PROCESO','XML_INVALIDO','RECEPCION_RECHAZADA','DEVUELTA','NO_AUTORIZADO',
            'AUTORIZADO','PENDIENTE_ANULAR','ANULADO')) LIMIT 1", (empresa, documento))?.is_some())
}

fn validar_xml(tipo: Tipo, clave: &str, contenido: &str) -> Result<(), Error> {
    let coincide = xml::leer(contenido).is_ok_and(|nodo| {
        nodo.nombre() == tipo.xml
            && nodo.hijo("infoTributaria").is_some_and(|info| {
                info.valor("claveAcceso") == clave
                    && clave.get(23..24) == Some(info.valor("ambiente"))
                    && clave.get(10..23) == Some(info.valor("ruc"))
                    && info.valor("codDoc") == tipo.codigo
            })
    });
    if !coincide {
        return Err(Error::Campo(
            "xml",
            "El XML no coincide con el tipo, la clave y el emisor del comprobante.",
        ));
    }
    Ok(())
}

fn firmar(
    db: &mut Conexion,
    s: &Sesion,
    tipo: Tipo,
    id: u64,
    d: &mut Documento,
    estado: &Estado,
) -> Result<(), Error> {
    firmar_comprobante(db,s.empresa,s.cuenta.usuario.id,tipo,id,d,estado)
}

fn firmar_comprobante(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    tipo: Tipo,
    id: u64,
    d: &mut Documento,
    estado: &Estado,
) -> Result<(), Error> {
    let certificado: String = db
        .exec_first(
            "SELECT certificado_cifrado FROM erp_identidad_empresas
        WHERE id_empresa=? AND certificado_cifrado IS NOT NULL",
            (empresa,),
        )?
        .ok_or(Error::Campo(
            "firma",
            "Sube el certificado PKCS#12 vigente en Configuración → Empresas.",
        ))?;
    let xml = generado(db, empresa, tipo, id, d)?;
    validar_xml(tipo, &d.clave, &xml)?;
    let firmado = firma::firmar(
        &estado.raiz_proyecto,
        estado.cifrado_clinico.as_deref(),
        &certificado,
        tipo.xml,
        &xml,
    )?;
    validar_xml(tipo, &d.clave, &firmado)?;
    let marca = marca(db);
    if tipo.guia() {
        db.exec_drop(&format!("UPDATE inv_guias_remision SET xml_firmado=?,updated_at={marca} WHERE id_empresa=? AND id_operacion=?"),(&firmado,empresa,id))?;
    } else if d.firmado.is_some() {
        db.exec_drop(&format!("UPDATE com_firmas_facturas SET xml_firmado=?,id_usuario=?,firmado_at={marca} WHERE id_empresa=? AND id_documento=?"),
            (&firmado,usuario,empresa,id))?;
    } else {
        db.exec_drop(&format!("INSERT INTO com_firmas_facturas (id_empresa,id_documento,id_usuario,xml_firmado,firmado_at) VALUES (?,?,?,?,{marca})"),
            (empresa,id,usuario,&firmado))?;
    }
    d.firmado = Some(firmado);
    registrar_en_empresa(
        db,
        empresa,
        usuario,
        tipo,
        id,
        sri::Resultado::nuevo("FIRMADO", "XML firmado con el certificado de la empresa."),
    )
}

fn registrar(
    db: &mut Conexion,
    s: &Sesion,
    tipo: Tipo,
    id: u64,
    resultado: sri::Resultado,
) -> Result<(), Error> {
    registrar_en_empresa(db,s.empresa,s.cuenta.usuario.id,tipo,id,resultado)
}

fn registrar_en_empresa(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    tipo: Tipo,
    id: u64,
    resultado: sri::Resultado,
) -> Result<(), Error> {
    let marca = marca(db);
    let mensajes = json!(resultado.mensajes).to_string();
    let respuestas = (!resultado.intercambios.is_empty()).then(|| {
        let registros = resultado.intercambios.iter().map(sri::Intercambio::json).collect();
        serde_json::Value::Array(registros).to_string()
    });
    if tipo.guia() {
        let respuestas=if let Some(nuevas)=respuestas {
            let existentes:Option<String>=db.exec_first("SELECT respuestas_sri FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=? AND respuestas_sri IS NOT NULL",(empresa,id))?;
            let mut historial=existentes.as_deref().and_then(|v|serde_json::from_str::<Vec<Value>>(v).ok()).unwrap_or_default();
            historial.extend(serde_json::from_str::<Vec<Value>>(&nuevas).map_err(|_|Error::Base)?);
            if historial.len()>20 {historial.drain(..historial.len()-20);}
            Some(json!(historial).to_string())
        } else {None};
        db.exec_drop(&format!("UPDATE inv_guias_remision SET estado_sri=?,mensajes_sri=?,respuestas_sri=COALESCE(?,respuestas_sri),xml_autorizado=COALESCE(?,xml_autorizado),
            updated_at={marca} WHERE id_empresa=? AND id_operacion=?"),(resultado.estado,mensajes,respuestas,resultado.xml,empresa,id))?;
        crate::modulos::inventarios::guia_estado::registrar_en_empresa(db,empresa,usuario,id,sri::etiqueta(resultado.estado).0)?;
    } else {
        db.exec_drop(&format!("INSERT INTO com_sri_consultas (id_empresa,id_documento,id_usuario,estado,mensajes,respuestas_sri,xml_autorizado,created_at)
            VALUES (?,?,?,?,?,?,?,{marca})"),(empresa,id,usuario,resultado.estado,mensajes,respuestas,resultado.xml))?;
    }
    Ok(())
}

fn esperar(estado_anterior: Option<&str>, consulta: &sri::Resultado) -> Option<&'static str> {
    if !matches!(consulta.estado, "ERROR" | "SIN_RESPUESTA") {
        return None;
    }
    match estado_anterior {
        Some("EN_PROCESO") => Some("EN_PROCESO"),
        Some("RECIBIDA" | "RECEPCION_CONFIRMADA") => Some("RECEPCION_CONFIRMADA"),
        Some("RECEPCION_INCIERTA") => Some("RECEPCION_INCIERTA"),
        Some("XML_INVALIDO") => Some("XML_INVALIDO"),
        _ => None,
    }
}

fn recepcion_en_espera(estado: Option<&str>) -> bool {
    matches!(estado, Some("EN_PROCESO" | "RECIBIDA" | "RECEPCION_CONFIRMADA"
        | "RECEPCION_INCIERTA" | "XML_INVALIDO"))
}

fn primer_envio(estado: Option<&str>) -> bool {
    matches!(estado, None | Some("PENDIENTE" | "PENDIENTE_FIRMA" | "FIRMADO" | "SIN_RESPUESTA"))
}

fn reenviar(estado_anterior: Option<&str>, estado_sri: &str, firmado: bool) -> bool {
    match estado_anterior {
        Some("RECEPCION_INCIERTA") => firmado && estado_sri == "SIN_RESPUESTA",
        estado if recepcion_en_espera(estado) => false,
        _ => matches!(estado_sri, "SIN_RESPUESTA" | "NO_AUTORIZADO"),
    }
}

fn bloqueo_produccion(db: &mut Conexion, empresa: u64, clave: &str, configuracion: &Estado) -> Result<Option<&'static str>, Error> {
    if clave.as_bytes().get(23) != Some(&b'2') {
        return Ok(None);
    }
    if ambiente_sri(db, empresa, configuracion.fiscal.ambiente)? != 2 {
        return Ok(Some("El ambiente guardado en la clave es Producción. Selecciona Producción en Empresas para habilitar su envío."));
    }
    Ok((!configuracion.sri_envio_produccion).then_some("El servidor tiene deshabilitado el envío al SRI en producción. Habilita AITROL_SRI_ENVIO_PRODUCCION=1 en la configuración activa de Aitrol Rust."))
}

async fn emitir_retencion_compatible(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>)->Response {
    accion_documento(estado,headers,"retenciones".into(),id,"reprocesar".into(),Some(("compras.retenciones.index","actualizar",format!("/compras/retenciones/{id}")))).await
}

async fn consultar_factura_compatible(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<String>)->Response {
    let Some(id)=super::http::id_documento(&id) else {return StatusCode::NOT_FOUND.into_response();};
    accion_documento(estado,headers,"facturas".into(),id,"consultar".into(),Some(("ventas.documentos.index","actualizar",format!("/ventas/documentos/{id}/sri")))).await
}

async fn accion_guia_compatible(State(estado):State<Estado>,headers:HeaderMap,Path((id,accion_sri)):Path<(u64,String)>)->Response {
    let accion_sri=match accion_sri.as_str(){"firmar"=>"firmar","enviar"=>"reprocesar","consultar"=>"consultar",_=>return StatusCode::NOT_FOUND.into_response()};
    accion_documento(estado,headers,"guias".into(),id,accion_sri.into(),Some(("inventarios.movimientos.index","escribir",format!("/inventarios/movimientos/{id}/guia-remision/estado")))).await
}

async fn accion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((tipo, id, accion)): Path<(String, u64, String)>,
) -> Response {
    accion_documento(estado,headers,tipo,id,accion,None).await
}

async fn accion_documento(estado:Estado,headers:HeaderMap,tipo:String,id:u64,accion:String,compatibilidad:Option<(&'static str,&'static str,String)>)->Response {
    let configuracion = estado.clone();
    let (permiso,permiso_accion)=compatibilidad.as_ref().map_or((PERMISO,"actualizar"),|(permiso,accion,_)|(*permiso,*accion));
    administracion::ejecutar(estado,headers,Acceso::Operativo(permiso,"leer"),true,move |db,s| {
        let tipo = Tipo::validar(&s,&tipo)?;
        if !(s.cuenta.permiso(tipo.permiso,permiso_accion)
            || tipo.guia() && compatibilidad.is_none() && s.cuenta.permiso(tipo.permiso,"escribir")) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        if tipo.recibido() { return Err(Error::Conflicto("Los comprobantes recibidos se consultan desde Actualizar vigencia SRI.")); }
        if !matches!(accion.as_str(),"regenerar" | "firmar" | "consultar" | "reprocesar" | "aplicar") || (accion=="aplicar" && !matches!(tipo.codigo,"04"|"05")) { return Err(Error::Estado(StatusCode::NOT_FOUND)); }
        let mut aplicar_nota = false;
        let mut error_pre_envio = None;
        let resultado = db.escritura(|db| {
            let mut d = cargar(db,&s,tipo,id,true)?;
            if d.anulado { return Err(Error::Conflicto("El comprobante está anulado internamente.")); }
            if accion=="regenerar" {
                return regenerar(db,&s,tipo,id,d,&configuracion);
            }
            if matches!(d.estado.as_deref(),Some("ANULADO" | "PENDIENTE_ANULAR" | "VIGENCIA_NO_AUTORIZADO")) {
                return Err(Error::Conflicto("Revisa la vigencia fiscal del comprobante antes de continuar."));
            }
            if d.autorizado() && !(matches!(accion.as_str(),"consultar" | "reprocesar") && d.autorizado.is_none()) {
                aplicar_nota = d.autorizado.is_some() && aplicacion_pendiente(tipo,&d.fiscal)
                    && matches!(accion.as_str(),"aplicar" | "consultar" | "reprocesar");
                return Ok("El comprobante ya está autorizado.");
            }
            if accion=="aplicar" { return Err(Error::Conflicto("Espera la autorización del SRI antes de aplicar la nota.")); }
            clave_valida(db,s.empresa,tipo,&d.clave)?;
            if accion=="firmar" {
                if recepcion_en_espera(d.estado.as_deref()) {
                    return Err(Error::Conflicto("La recepción o autorización está pendiente. Consulta el estado en el SRI."));
                }
                if d.firmado.is_none() || d.factura_local_anterior(tipo)
                    || matches!(d.estado.as_deref(),Some("RECEPCION_RECHAZADA" | "NO_AUTORIZADO")) {
                    firmar(db,&s,tipo,id,&mut d,&configuracion)?;
                }
                return Ok("XML firmado.");
            }
            let enviar = accion == "reprocesar" && !d.autorizado();
            if enviar {
                if d.regenerado_pendiente() {
                    return Err(Error::Conflicto("Vuelve a firmar el XML regenerado antes de procesar el envío."));
                }
                if let Some(mensaje) = bloqueo_produccion(db,s.empresa,&d.clave,&configuracion)? {
                    return Err(Error::Conflicto(mensaje));
                }
            }
            let previo = d.estado.as_deref();
            let reintento_incierto = previo == Some("RECEPCION_INCIERTA");
            let mut consulta = None;
            if !enviar || !primer_envio(previo) {
                let mut respuesta = sri::consultar(&d.clave,tipo.xml,#[cfg(test)] configuracion.sri_simulado.as_deref());
                if !enviar || !reenviar(previo,respuesta.estado,d.firmado.is_some()) {
                    if let Some(estado) = esperar(previo,&respuesta) { respuesta.estado=estado; }
                    aplicar_nota = respuesta.estado=="AUTORIZADO" && respuesta.xml.is_some() && aplicacion_pendiente(tipo,&d.fiscal);
                    let texto = sri::etiqueta(respuesta.estado).0;
                    registrar(db,&s,tipo,id,respuesta)?;
                    return Ok(texto);
                }
                consulta = Some(respuesta);
            }
            let preparado = (|| -> Result<(), Error> {
                if !reintento_incierto && (d.firmado.is_none() || d.factura_local_anterior(tipo)) {
                    firmar(db,&s,tipo,id,&mut d,&configuracion)?;
                }
                let firmado = d.firmado.as_deref().ok_or(Error::Base)?;
                if firmado.len() > sri::LIMITE_XML_RECEPCION {
                    return Err(Error::Campo("xml", "El XML firmado supera el límite de 320 KB del SRI para envíos individuales."));
                }
                validar_xml(tipo,&d.clave,firmado)?;
                firma::validar_xml(&configuracion.raiz_proyecto,tipo.xml,firmado,true)
            })();
            match preparado {
                Ok(()) => (),
                Err(error @ (Error::Campo(..) | Error::CampoDetallado(..) | Error::Conflicto(..))) if consulta.is_some() => {
                    let mut respuesta = consulta.take().unwrap();
                    if let Some(estado) = esperar(d.estado.as_deref(),&respuesta) { respuesta.estado=estado; }
                    registrar(db,&s,tipo,id,respuesta)?;
                    error_pre_envio = Some(error);
                    return Ok("Consulta al SRI registrada.");
                }
                Err(error) => return Err(error),
            }
            let firmado = d.firmado.as_deref().ok_or(Error::Base)?;
            crate::modulos::saas::prueba::reservar_documento(db, s.empresa, &d.clave)?
                .map_err(Error::Conflicto)?;
            let mut recepcion = sri::transmitir(&d.clave,firmado,#[cfg(test)] configuracion.sri_simulado.as_deref());
            if let Some(mut consulta) = consulta {
                consulta.intercambios.append(&mut recepcion.intercambios);
                recepcion.intercambios = consulta.intercambios;
            }
            let texto = sri::etiqueta(recepcion.estado).0;
            let consultar_nota = tipo.codigo == "04" && recepcion.estado == "RECEPCION_CONFIRMADA" && aplicacion_pendiente(tipo,&d.fiscal);
            registrar(db,&s,tipo,id,recepcion)?;
            if consultar_nota {
                let mut respuesta = sri::consultar(&d.clave,tipo.xml,#[cfg(test)] configuracion.sri_simulado.as_deref());
                if let Some(estado) = esperar(Some("RECEPCION_CONFIRMADA"),&respuesta) { respuesta.estado=estado; }
                aplicar_nota = respuesta.estado == "AUTORIZADO" && respuesta.xml.is_some();
                let texto = sri::etiqueta(respuesta.estado).0;
                registrar(db,&s,tipo,id,respuesta)?;
                return Ok(texto);
            }
            Ok(texto)
        });
        let resultado = resultado.and_then(|mensaje| error_pre_envio.map_or(Ok(mensaje), Err)).and_then(|mensaje| {
            if aplicar_nota {
                return aplicar_nota_autorizada(db,&s,tipo,id);
            }
            Ok(mensaje)
        });
        let mensaje = match resultado {
            Ok(mensaje) => mensaje,
            Err(error) if s.json || compatibilidad.is_some() => return Err(error),
            Err(error) => {
                let (estado,mensaje) = match &error {
                    Error::Campo(_, mensaje) => (StatusCode::UNPROCESSABLE_ENTITY,*mensaje),
                    Error::CampoDetallado(_, mensaje) => (StatusCode::UNPROCESSABLE_ENTITY,mensaje.as_str()),
                    Error::Conflicto(mensaje) => (StatusCode::CONFLICT,*mensaje),
                    Error::Base => (StatusCode::SERVICE_UNAVAILABLE,"El servidor no pudo completar la operación. Vuelve a intentarlo."),
                    _ => return Err(error),
                };
                let mut respuesta = ficha(db,&s,tipo,id,Some(mensaje),None,&configuracion)?;
                *respuesta.status_mut() = estado;
                return Ok(respuesta);
            }
        };
        if let Some((_,_,destino))=compatibilidad {
            return Ok(if s.json {Json(json!({"message":mensaje,"modalUrl":destino,"actualizarListado":true})).into_response()}else{Redirect::to(&destino).into_response()});
        }
        Ok(if s.json { Json(json!({"message":mensaje})).into_response() } else {
            Redirect::to(&format!("{RUTA}/{}/{id}",tipo.ruta)).into_response()
        })
    }).await
}

fn aplicacion_pendiente(tipo:Tipo,fiscal:&Value)->bool {
    if tipo.recibido() { return false; }
    match tipo.codigo {"04"=>fiscal["nota_credito_aplicada"]=="0","05"=>fiscal["nota_debito_aplicada"]=="0",_=>false}
}

fn aplicar_nota_autorizada(db: &mut Conexion, s: &Sesion, tipo: Tipo, id: u64) -> Result<&'static str, Error> {
    if tipo.codigo == "05" {
        super::nota_debito::aplicar(db,s,id)?;
        Ok("Nota autorizada y aplicada al estado de cuenta.")
    } else {
        nota_credito::aplicar(db,s,id)?;
        Ok("Nota autorizada y aplicada al estado de cuenta. Las devoluciones registradas se reflejan en inventario y contabilidad.")
    }
}

async fn archivo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((tipo, id, archivo)): Path<(String, u64, String)>,
) -> Response {
    let proyecto = estado.raiz_proyecto.clone();
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        false,
        move |db, s| {
            let tipo = Tipo::validar(&s, &tipo)?;
            let d = cargar(db, &s, tipo, id, false)?;
            if archivo=="pdf" && matches!(tipo.codigo,"01" | "03" | "04" | "05" | "07") && !d.anulado && d.estado.as_deref()==Some("AUTORIZADO") {
                return d.autorizado.as_deref().and_then(ride::generar).map(super::sri::respuesta_pdf)
                    .ok_or(Error::Estado(StatusCode::NOT_FOUND));
            }
            let xml = match archivo.as_str() {
                "recibido" if tipo.recibido() => d.generado,
                "generado" if !tipo.recibido() => {
                    let xml = generado(db, s.empresa, tipo, id, &d)?;
                    validar_xml(tipo, &d.clave, &xml)?;
                    firma::validar_xml(&proyecto, tipo.xml, &xml, false)?;
                    Some(xml)
                }
                "firmado" => d.firmado,
                "autorizado" => d.autorizado,
                _ => None,
            }
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            Ok((
                [
                    (header::CONTENT_TYPE, "application/xml"),
                    (header::CACHE_CONTROL, "private, no-store"),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=comprobante.xml",
                    ),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                ],
                xml,
            )
                .into_response())
        },
    )
    .await
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn conserva_el_estado_de_procesamiento_si_aun_no_hay_resultado() {
        let respuesta = sri::Resultado::nuevo("SIN_RESPUESTA", "Sin registro");
        assert_eq!(esperar(Some("EN_PROCESO"), &respuesta), Some("EN_PROCESO"));
        assert_eq!(
            esperar(Some("RECEPCION_CONFIRMADA"), &respuesta),
            Some("RECEPCION_CONFIRMADA")
        );
        assert_eq!(esperar(Some("RECEPCION_RECHAZADA"), &respuesta), None);
        assert_eq!(
            esperar(
                Some("EN_PROCESO"),
                &sri::Resultado::nuevo("NO_AUTORIZADO", "Devuelto")
            ),
            None
        );
    }
}
