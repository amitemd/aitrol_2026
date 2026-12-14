use std::{collections::HashMap, fmt::Write};

use axum::{
    Router,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use super::{
    cifrado::CifradoClinico,
    hospital::{cerrar, exigir, id_ruta, id_valido, inicio_modulo, requerido},
    listado, servicios,
};
use crate::{
    modulos::{
        comercial::compra::importe,
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            importaciones::{identificador, uuid_valido},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        panel::infraestructura::existe,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const HOSPITAL: Acceso = Acceso::Lectura("hospitalizacion.index");
const RUTA: &str = "/hospital/servicios/farmacia";
pub(super) const TABLA: &str = "hosp_dispensaciones";
const DESPACHOS: &str = "hosp_dispensacion_despachos";
#[path = "devoluciones_farmacia.rs"]
mod devoluciones;

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/hospital/farmacia/entregas/{origen}/{id}",
            get(detalle).post(entregar),
        )
        .route(
            "/hospital/estancias/{estancia}/despachos/{id}/recepcion",
            post(recibir),
        )
        .merge(devoluciones::rutas())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origen {
    Ambulatorio,
    Hospital,
}

impl Origen {
    fn leer(clave: &str) -> Result<Self, Error> {
        match clave {
            "ambulatorio" => Ok(Self::Ambulatorio),
            "hospital" => Ok(Self::Hospital),
            _ => Err(Error::Estado(StatusCode::NOT_FOUND)),
        }
    }

    fn clave(self) -> &'static str {
        match self {
            Self::Ambulatorio => "ambulatorio",
            Self::Hospital => "hospital",
        }
    }

    fn ruta(self, id: u64) -> String {
        format!("/hospital/farmacia/entregas/{}/{id}", self.clave())
    }

    fn consulta(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Ambulatorio => (
                "amb_registros r JOIN amb_turnos a ON a.id=r.id_turno JOIN amb_pacientes pa ON pa.id=a.id_paciente JOIN personas p ON p.id=pa.id_persona",
                "a.id_empresa=? AND r.tipo='receta' AND NOT r.incompleto",
                "d.id_registro",
            ),
            Self::Hospital => (
                "hosp_solicitudes r JOIN hosp_estancias a ON a.id=r.id_estancia JOIN personas p ON p.id=a.id_persona",
                "a.id_empresa=? AND r.area='farmacia'",
                "d.id_solicitud",
            ),
        }
    }

    fn columnas(self) -> &'static str {
        match self {
            Self::Ambulatorio => "'Ambulatorio','pendiente',TRUE",
            Self::Hospital => "a.unidad,r.estado,a.egreso_at IS NULL",
        }
    }
}

fn permisos(sesion: &Sesion, escribir: bool) -> Result<(), Error> {
    exigir(sesion, &servicios::permiso("farmacia"), "leer")?;
    if escribir {
        exigir(sesion, &servicios::permiso("farmacia"), "actualizar")?;
    }
    Ok(())
}

fn destino(origen: Origen, unidad: &str, activa: bool, para_alta: bool) -> Option<&'static str> {
    match (origen, unidad, activa, para_alta) {
        (Origen::Ambulatorio, _, _, _) | (Origen::Hospital, "emergencia", false, true) => {
            Some("paciente")
        }
        (Origen::Hospital, _, true, false) => Some("enfermeria"),
        _ => None,
    }
}

fn receptor(destino: &str) -> &'static str {
    if destino == "enfermeria" {
        "Enfermería de la unidad"
    } else {
        "Paciente o persona autorizada"
    }
}

fn unidad_visible(unidad: &str) -> &str {
    match unidad {
        "emergencia" => "Emergencia",
        "hospitalizacion" => "Hospitalización",
        "quirofano" => "Quirófano",
        "cirugia" => "Cirugía",
        _ => unidad,
    }
}

fn nombre(origen: Origen, contenido: &Value) -> &str {
    let campo = if origen == Origen::Ambulatorio {
        "amb_titulo"
    } else {
        "titulo"
    };
    contenido[campo].as_str().unwrap_or("Prescripción")
}

fn cantidad(origen: Origen, contenido: &Value) -> Result<(u64, &str), Error> {
    let pauta = if origen == Origen::Ambulatorio {
        contenido
    } else {
        &contenido["posologia"]
    };
    let (total, unidad) = if let (Some(total), Some(unidad)) = (
        pauta["amb_cantidad"].as_str(),
        pauta["amb_unidad_cantidad"].as_str(),
    ) {
        (total, unidad.trim())
    } else {
        contenido["campos"]["cantidad"]
            .as_str()
            .and_then(|valor| valor.trim().split_once(char::is_whitespace))
            .map(|(total, unidad)| (total, unidad.trim()))
            .unwrap_or_default()
    };
    let entrada = json!({"cantidad":total});
    let total = importe(
        entrada.as_object().ok_or(Error::Base)?,
        "cantidad",
        3,
        1,
        999_999_999_999,
        false,
    )
    .ok()
    .flatten()
    .filter(|_| !unidad.is_empty())
    .ok_or(Error::Conflicto(
        "La prescripción necesita una cantidad y unidad de dispensación válidas.",
    ))?;
    Ok((total, unidad))
}

fn cantidad_visible(total: u64, unidad: &str) -> String {
    let valor = format!("{}.{:03}", total / 1000, total % 1000);
    format!(
        "{} {unidad}",
        valor
            .trim_end_matches('0')
            .trim_end_matches('.')
            .replace('.', ",")
    )
}

pub(super) async fn bandeja(
    estado: Estado,
    headers: HeaderMap,
    filtros: HashMap<String, String>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado, headers, HOSPITAL, false, move |db, sesion| {
        permisos(&sesion, false)?;
        let titulo = "Entrega de medicamentos";
        let mut html = inicio_modulo(&sesion, "farmacia", titulo, "/hospital", "Volver a Hospitalización");
        if sesion.cuenta.permiso("inventarios.transferencias.index", "leer") {
            html.push_str(r#"<p class="amb-actions"><a class="amb-btn" href="/inventarios/transferencias">Transferencias entre bodegas</a></p>"#);
        }
        if !existe(db, TABLA, None)? {
            html.push_str(r#"<p class="amb-panel hosp-panel-contenido">La bandeja se habilita al aplicar la migración de dispensaciones.</p>"#);
            return Ok(cerrar(titulo, html));
        }
        let cifra = cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico para consultar prescripciones."))?;
        let estancia = id_valido(&json!(filtros.get("estancia")), "estancia")?;
        let origen = Origen::leer(filtros.get("origen").map(String::as_str)
            .unwrap_or(if estancia.is_some() { "hospital" } else { "ambulatorio" }))?;
        let historial = filtros.get("estado").is_some_and(|estado| estado == "entregadas");
        let busqueda = listado::Filtros::leer(&filtros)?;
        let pagina = filtros.get("pagina").and_then(|valor| valor.parse::<u32>().ok()).unwrap_or(1).clamp(1, 10000);
        let (tablas, filtro, relacion) = origen.consulta();
        let columnas = origen.columnas();
        let estancia = if origen == Origen::Hospital { estancia } else { None };
        let alcance = estancia.map_or_else(String::new, |id| format!(" AND a.id={id}"));
        let parciales = existe(db, DESPACHOS, None)?;
        let estado = match (origen, historial, parciales) {
            (_, true, true) => " AND d.id IS NOT NULL",
            (Origen::Hospital, false, true) => " AND (d.id IS NULL OR d.cantidad_milesimas<d.cantidad_prescrita_milesimas) AND r.estado IN ('pendiente','en_atencion') AND (a.egreso_at IS NULL OR (a.unidad='emergencia' AND a.egreso='alta'))",
            (Origen::Ambulatorio, false, true) => " AND (d.id IS NULL OR d.cantidad_milesimas<d.cantidad_prescrita_milesimas)",
            (_, true, false) => " AND d.id IS NOT NULL",
            (Origen::Hospital, false, false) => " AND d.id IS NULL AND r.estado IN ('pendiente','en_atencion') AND (a.egreso_at IS NULL OR (a.unidad='emergencia' AND a.egreso='alta'))",
            (Origen::Ambulatorio, false, false) => " AND d.id IS NULL",
        };
        type Fila = (u64, String, String, String, String, bool, String);
        let mut sql = format!("SELECT r.id,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),
            r.contenido,{columnas},CONCAT_WS('',r.created_at) FROM {tablas}
            LEFT JOIN {TABLA} d ON {relacion}=r.id WHERE {filtro}{alcance}{estado}");
        let mut parametros = vec![sesion.empresa.into()];
        busqueda.aplicar(&mut sql,&mut parametros,listado::PACIENTE,Some("r.created_at"));
        sql.push_str(" ORDER BY r.id DESC LIMIT 31 OFFSET ?");
        parametros.push(((pagina - 1) * 30).into());
        let filas: Vec<Fila> = db.exec(sql,mysql::Params::Positional(parametros))?;
        let estancia_param = estancia.map_or_else(String::new, |id| id.to_string());
        let base = busqueda.url(RUTA,&[("origen",origen.clave()),("estancia",&estancia_param)]);
        let actual = if historial { r#" aria-current="page""# } else { "" };
        let puede_despachar = sesion.cuenta.permiso(&servicios::permiso("farmacia"),"actualizar");
        let clase = if puede_despachar { " hosp-card-edita" } else { "" };
        write!(html,r#"<nav class="amb-card-grid" aria-label="Acciones de Farmacia"><article class="amb-clinical-card hosp-ed-order-card{clase}">
            <div class="amb-clinical-head"><span class="amb-icon-tile">{}</span><strong>Dispensación de medicamentos</strong></div>
            <div class="amb-card-resumen"><small>Despachar recetas y consultar entregas y devoluciones</small></div>"#,
            super::vista::icono("capsule")).unwrap();
        if puede_despachar {
            write!(html,r#"<a class="amb-plus amb-card-plus" href="{base}estado=pendientes#prescripciones-farmacia" aria-label="Abrir prescripciones para despachar" title="Abrir prescripciones para despachar"></a>"#).unwrap();
        }
        write!(html,r#"<a class="amb-card-ver"{actual} href="{base}estado=entregadas#prescripciones-farmacia" aria-label="Ver despachos registrados" title="Ver despachos registrados">{}</a></article></nav>"#,
            super::vista::icono("eye")).unwrap();
        html.push_str(r#"<section class="amb-panel" id="prescripciones-farmacia"><div class="amb-panel-head"><h2>Prescripciones para dispensar</h2></div><div class="hosp-panel-contenido amb-stack"><nav class="amb-actions" aria-label="Origen de las prescripciones">"#);
        for (clave, etiqueta) in [("ambulatorio", "Ambulatorio"), ("hospital", "Emergencia y Hospitalización")] {
            let actual = if clave == origen.clave() { r#" aria-current="page""# } else { "" };
            write!(html, r#"<a class="amb-btn"{actual} href="{RUTA}?origen={clave}">{etiqueta}</a>"#).unwrap();
        }
        html.push_str(r#"</nav><nav class="amb-actions" aria-label="Estado de la entrega">"#);
        for (clave, etiqueta, actual) in [("pendientes", "Pendientes", !historial), ("entregadas", "Despachos registrados", historial)] {
            let seleccionado = if actual { r#" aria-current="page""# } else { "" };
            write!(html, r#"<a class="amb-btn"{seleccionado} href="{base}estado={clave}">{etiqueta}</a>"#).unwrap();
        }
        html.push_str("</nav>");
        let filtro = if historial { "entregadas" } else { "pendientes" };
        write!(html,r#"<form class="amb-form" method="get" action="{RUTA}">
            <input type="hidden" name="origen" value="{}"><input type="hidden" name="estado" value="{filtro}">"#,origen.clave()).unwrap();
        if let Some(id) = estancia {
            write!(html,r#"<input type="hidden" name="estancia" value="{id}">"#).unwrap();
        }
        write!(html,r#"<label>Paciente o identificación<input type="search" name="q" maxlength="120" value="{}"></label><button class="amb-btn" type="submit">Buscar</button></form>"#,e(busqueda.q)).unwrap();
        if let Some(id) = estancia {
            write!(html, r#"<p>Estancia {id} · <a href="{RUTA}?origen=hospital">Ver todas las estancias</a></p>"#).unwrap();
        }
        if filas.is_empty() {
            html.push_str("<p>No hay prescripciones para este filtro.</p>");
        } else {
            html.push_str(r#"<div class="table-responsive"><table class="table"><thead><tr><th>Fecha de prescripción</th><th>Paciente</th><th>Medicamento</th><th>Área</th><th>Acción</th></tr></thead><tbody>"#);
            for (id, paciente, contenido, unidad, _, _, fecha) in filas.iter().take(30) {
                let contenido = cifra.abrir(contenido).unwrap_or_default();
                write!(html, r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td><a class="amb-btn" href="{}">{}</a></td></tr>"#,
                    listado::fecha_visible(fecha),e(paciente),e(nombre(origen,&contenido)),e(unidad_visible(unidad)),origen.ruta(*id),
                    if historial {"Ver entrega"} else {"Abrir prescripción"}).unwrap();
            }
            html.push_str("</tbody></table></div>");
        }
        if pagina > 1 {
            write!(html,r#"<a class="amb-btn" href="{base}estado={filtro}&amp;pagina={}">Anterior</a>"#,pagina-1).unwrap();
        }
        if filas.len() > 30 {
            write!(html,r#"<a class="amb-btn" href="{base}estado={filtro}&amp;pagina={}">Siguiente</a>"#,pagina+1).unwrap();
        }
        html.push_str("</div></section>");
        Ok(cerrar(titulo, html))
    }).await
}

type Prescripcion = (String, String, String, String, bool, String);

fn cargar(
    db: &mut Conexion,
    origen: Origen,
    empresa: u64,
    id: u64,
    bloqueo: bool,
) -> Result<Prescripcion, Error> {
    let (tablas, filtro, _) = origen.consulta();
    let columnas = origen.columnas();
    let bloqueo = if bloqueo { " FOR UPDATE" } else { "" };
    db.exec_first(
        format!(
            "SELECT TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),r.contenido,{columnas},u.name
        FROM {tablas} JOIN users u ON u.id=r.id_usuario WHERE {filtro} AND r.id=?{bloqueo}"
        ),
        (empresa, id),
    )?
    .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((fuente, id)): Path<(String, String)>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado, headers, HOSPITAL, false, move |db, sesion| {
        permisos(&sesion, false)?;
        let origen = Origen::leer(&fuente)?;
        let id = id_ruta(&id)?;
        let cifra = cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
        let (paciente, contenido, unidad, estado, activa, prescriptor) = cargar(db, origen, sesion.empresa, id, false)?;
        let contenido = cifra.abrir(&contenido).map_err(|_| Error::Base)?;
        let titulo = "Entrega de medicamentos";
        let ruta = origen.ruta(id);
        let mut html = inicio_modulo(&sesion,"farmacia",titulo,&format!("{RUTA}?origen={}",origen.clave()),"Volver a Farmacia");
        write!(html,r#"<section class="amb-panel"><div class="amb-panel-head"><h2>{}</h2></div>
            <div class="hosp-panel-contenido amb-stack"><p><strong>Paciente</strong> {} · {}</p><p><strong>Prescribió</strong> {}</p>"#,
            e(nombre(origen,&contenido)),e(&paciente),e(unidad_visible(&unidad)),e(&prescriptor)).unwrap();
        let pauta = if origen == Origen::Ambulatorio { &contenido } else { &contenido["posologia"] };
        super::receta::detalle_pauta(&mut html,pauta);
        let indicaciones = if origen == Origen::Ambulatorio { &contenido["amb_detalle"] } else { &contenido["detalle"] };
        if let Some(nota) = indicaciones.as_str().filter(|nota| !nota.trim().is_empty()) {
            write!(html,"<p><strong>Indicaciones</strong> {}</p>",e(nota)).unwrap();
        }
        if !existe(db, TABLA, None)? {
            html.push_str("<p>La entrega se habilita al aplicar la migración de dispensaciones.</p>");
        } else {
            let (_, _, relacion) = origen.consulta();
            let parciales = existe(db, DESPACHOS, None)?;
            let objetivo = if parciales { "d.cantidad_prescrita_milesimas" } else { "NULL" };
            let entrega: Option<(String,String,u64,String,String,String,u64,Option<u64>)> = db.exec_first(format!("SELECT d.destino,d.recepcion,d.cantidad_milesimas,b.nombre,u.name,CONCAT_WS('',d.created_at),d.id,{objetivo}
                FROM {TABLA} d JOIN inv_bodegas b ON b.id=d.id_bodega JOIN users u ON u.id=d.id_usuario WHERE {relacion}=?"),(id,))?;
            if let Some((destino, recepcion, total, bodega, usuario, fecha, _, None)) = &entrega {
                let recepcion = cifra.abrir(&recepcion).map_err(|_|Error::Base)?;
                write!(html,r#"<p><strong>Entregado a</strong> {} · {}</p><p><strong>Cantidad entregada</strong> {}</p>
                    <p><strong>Bodega de origen</strong> {}</p><p><strong>Entregó</strong> {} · {}</p>"#,
                    receptor(&destino),e(recepcion["nombre"].as_str().unwrap_or_default()),
                    e(&cantidad_visible(*total,recepcion["unidad"].as_str().unwrap_or_default())),e(&bodega),e(&usuario),listado::fecha_visible(&fecha)).unwrap();
                if let Some(area) = recepcion["area"].as_str() {
                    write!(html,"<p><strong>Área al entregar</strong> {}</p>",e(unidad_visible(area))).unwrap();
                }
            } else {
            let mut entregado = 0;
            if let Some((destino,recepcion,total,_,_,_,id_dispensacion,Some(objetivo))) = &entrega {
                entregado = *total;
                let datos = cifra.abrir(recepcion).map_err(|_| Error::Base)?;
                let unidad = datos["unidad"].as_str().unwrap_or_default();
                write!(html,"<p><strong>Destino</strong> {} · <strong>Despachado</strong> {} · <strong>Pendiente</strong> {}</p>",
                    receptor(destino),e(&cantidad_visible(*total,unidad)),e(&cantidad_visible(objetivo.saturating_sub(*total),unidad))).unwrap();
                historial(&mut html, db, cifra, *id_dispensacion, unidad)?;
                devoluciones::historial(&mut html,db,&sesion,cifra,*id_dispensacion,unidad)?;
            }
            if estado == "completada" && entrega.is_none() {
                html.push_str("<p>Prescripción cerrada antes del registro de entregas.</p>");
            } else if matches!(estado.as_str(),"pendiente"|"en_atencion")
                && let Some(destino) = destino(origen,&unidad,activa,contenido["destino_medicamento"] == "paciente")
                && emergencia_retirada(db, origen, id, &unidad, activa)? {
                if let Ok((total, unidad)) = cantidad(origen,&contenido) && total > entregado {
                    write!(html,"<p><strong>Cantidad prescrita</strong> {}</p>",e(&cantidad_visible(total,unidad))).unwrap();
                    if entrega.is_none() { write!(html,"<p><strong>Destino</strong> {}</p>",receptor(destino)).unwrap(); }
                    if sesion.cuenta.permiso(&servicios::permiso("farmacia"),"actualizar") {
                        let sucursal = sesion.sucursal_disponible(db)?;
                        let bodegas: Vec<(u64,String)> = db.exec("SELECT id,nombre FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND activo ORDER BY nombre",
                            (sesion.empresa,sucursal))?;
                        if sucursal.is_none() {
                            html.push_str(r#"<p><a class="amb-btn" href="/configuraciones/contexto-operativo">Seleccionar sucursal</a></p>"#);
                        } else if bodegas.is_empty() {
                            html.push_str("<p>La sucursal activa requiere una bodega habilitada para registrar la entrega.</p>");
                        } else {
                            write!(html,r#"<form class="amb-form" method="post" action="{ruta}">
                                <input type="hidden" name="destino" value="{destino}">
                                <label>Bodega de origen<select name="id_bodega" required><option value="">Selecciona una bodega</option>"#).unwrap();
                            for (bodega,nombre) in bodegas {
                                write!(html,r#"<option value="{bodega}">{}</option>"#,e(&nombre)).unwrap();
                            }
                            html.push_str("</select></label>");
                            if parciales {
                                let clave = identificador().ok_or(Error::Base)?;
                                let pendiente = total - entregado;
                                let max = format!("{}.{:03}",pendiente/1000,pendiente%1000);
                                write!(html,r#"<input type="hidden" name="clave" value="{clave}">
                                    <label>Cantidad a despachar ({})<input type="number" min="0.001" max="{max}" step="0.001" name="cantidad" required></label>
                                    <label>Lote de la presentación<input name="lote" maxlength="80" required></label>
                                    <label>Vencimiento del lote<input type="date" name="vencimiento" required></label>"#, e(unidad)).unwrap();
                            }
                            write!(html,r#"<label>Nombre de quien recibe<input name="receptor" required maxlength="180"></label>
                                <button class="amb-btn hosp-btn-action" type="submit">Confirmar entrega</button></form>"#).unwrap();
                        }
                    }
                } else {
                    html.push_str("<p>La prescripción necesita una cantidad y unidad de dispensación válidas.</p>");
                }
            } else if activa && unidad == "emergencia" && contenido["destino_medicamento"] == "paciente"
                && matches!(estado.as_str(),"pendiente"|"en_atencion") {
                html.push_str("<p>Entrega al paciente habilitada al registrar el alta médica de Emergencia.</p>");
            } else if entrega.is_none() {
                html.push_str("<p>La prescripción está cerrada para entregas.</p>");
            }
            }
        }
        html.push_str("</div></section>");
        Ok(cerrar(titulo,html))
    }).await
}

fn emergencia_retirada(
    db: &mut Conexion,
    origen: Origen,
    id: u64,
    unidad: &str,
    activa: bool,
) -> Result<bool, Error> {
    if origen != Origen::Hospital || unidad != "emergencia" || activa {
        return Ok(true);
    }
    let egreso: Option<String> = db.exec_first("SELECT COALESCE(e.egreso,'') FROM hosp_solicitudes r JOIN hosp_estancias e ON e.id=r.id_estancia WHERE r.id=?", (id,))?;
    Ok(egreso.as_deref() == Some("alta"))
}

async fn entregar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((fuente, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, HOSPITAL, true, move |db, sesion| {
        permisos(&sesion,true)?;
        if !existe(db,TABLA,None)? {
            return Err(Error::Conflicto("Aplica la migración de dispensaciones."));
        }
        let origen = Origen::leer(&fuente)?;
        let id = id_ruta(&id)?;
        let cifra = cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
        let bodega = id_valido(&datos["id_bodega"],"id_bodega")?.ok_or(Error::Campo("id_bodega","Selecciona la bodega de origen."))?;
        let nombre_receptor = requerido(&datos,"receptor",180)?;
        let actor = sesion.cuenta.usuario.id;
        transaccion_empresa(db,sesion.empresa,|db| {
            let (_, contenido, unidad, estado, activa, _) = cargar(db,origen,sesion.empresa,id,true)?;
            let sucursal = sesion.sucursal_disponible(db)?.ok_or(Error::Conflicto("Selecciona una sucursal para continuar."))?;
            let contenido = cifra.abrir(&contenido).map_err(|_| Error::Base)?;
            let (_, _, relacion) = origen.consulta();
            let parciales = existe(db, DESPACHOS, None)?;
            let objetivo = if parciales { "d.cantidad_prescrita_milesimas" } else { "NULL" };
            let entregada: Option<(u64,u64,Option<u64>)> = db.exec_first(format!("SELECT d.id,d.cantidad_milesimas,{objetivo} FROM {TABLA} d WHERE {relacion}=?"),(id,))?;
            if entregada.is_some_and(|(_,_,objetivo)| objetivo.is_none()) {
                return Err(Error::Conflicto("Esta prescripción ya tiene una entrega registrada."));
            }
            if !matches!(estado.as_str(),"pendiente"|"en_atencion") || !emergencia_retirada(db,origen,id,&unidad,activa)? {
                return Err(Error::Conflicto("La prescripción está cerrada para entregas."));
            }
            let area = unidad;
            let destino = destino(origen,&area,activa,contenido["destino_medicamento"] == "paciente")
                .ok_or(Error::Conflicto("La prescripción no está habilitada para entrega en este momento."))?;
            if datos["destino"].as_str() != Some(destino) {
                return Err(Error::Conflicto("El destino de la entrega cambió. Vuelve a abrir la prescripción."));
            }
            let activa: Option<u64> = db.exec_first("SELECT id FROM inv_bodegas WHERE id=? AND id_empresa=? AND id_sucursal=? AND activo FOR UPDATE",
                (bodega,sesion.empresa,sucursal))?;
            if activa.is_none() {
                return Err(Error::Campo("id_bodega","Selecciona una bodega activa de tu sucursal."));
            }
            let producto = if origen == Origen::Ambulatorio { &contenido["medicamento"]["producto"] } else { &contenido["id_producto"] };
            let producto = producto.as_u64().ok_or(Error::Conflicto("La prescripción debe identificar un medicamento del catálogo."))?;
            let medicamento = super::cuenta::nombre_producto(db,sesion.empresa,producto,true)?;
            if origen == Origen::Hospital {
                let estancia: u64 = db.exec_first("SELECT id_estancia FROM hosp_solicitudes WHERE id=?", (id,))?.ok_or(Error::Base)?;
                super::cuenta::comprobar_alergia(db,cifra,sesion.empresa,estancia,producto,&medicamento)?;
            }
            let (total, unidad) = cantidad(origen,&contenido)?;
            let recepcion = cifra.sellar_valor(&json!({"nombre":nombre_receptor,"unidad":unidad,"area":area})).map_err(|_| Error::Base)?;
            let hospital = origen == Origen::Hospital;
            let ahora = marca(db);
            let completo = if parciales {
                let ya_entregado = entregada.map_or(0,|(_,entregado,_)| entregado);
                if entregada.is_some_and(|(_,_,objetivo)| objetivo != Some(total)) {
                    return Err(Error::Conflicto("La cantidad de la prescripción cambió desde el primer despacho."));
                }
                let pendiente = total.saturating_sub(ya_entregado);
                let clave = requerido(&datos,"clave",36)?;
                if !uuid_valido(clave) { return Err(Error::Campo("clave","Vuelve a abrir la prescripción.")); }
                if let Some((id_dispensacion,_,_)) = entregada
                    && db.exec_first::<u64,_>("SELECT id FROM hosp_dispensacion_despachos WHERE id_dispensacion=? AND clave=?",(id_dispensacion,clave))?.is_some() {
                    return Err(Error::Conflicto("Este despacho ya está registrado."));
                }
                let despacho = importe(datos.as_object().ok_or(Error::Base)?,"cantidad",3,1,pendiente,false)
                    .ok().flatten().ok_or(Error::Campo("cantidad","Ingresa una cantidad positiva que no supere el pendiente de la receta."))?;
                let lote = requerido(&datos,"lote",80)?;
                let vencimiento = requerido(&datos,"vencimiento",10)?;
                let (hoy, _) = crate::modulos::panel::infraestructura::fecha(db)?;
                if !aitrol::fiscal::fecha_iso_valida(vencimiento) || vencimiento <= hoy.as_str() {
                    return Err(Error::Campo("vencimiento","Selecciona un lote con vencimiento posterior a hoy."));
                }
                let id_dispensacion = if let Some((id_dispensacion,_,_)) = entregada {
                    db.exec_drop("UPDATE hosp_dispensaciones SET cantidad_milesimas=? WHERE id=?",(ya_entregado+despacho,id_dispensacion))?;
                    id_dispensacion
                } else {
                    crate::modulos::empresas::insertar_id(db,&format!("INSERT INTO {TABLA} (id_solicitud,id_registro,id_bodega,id_producto,id_usuario,cantidad_milesimas,destino,recepcion,cantidad_prescrita_milesimas,created_at)
                        VALUES (?,?,?,?,?,?,?,?,?,{ahora})"),(hospital.then_some(id),(!hospital).then_some(id),bodega,producto,actor,despacho,destino,&recepcion,total))?
                };
                db.exec_drop(&format!("INSERT INTO {DESPACHOS} (id_dispensacion,id_bodega,id_usuario,clave,cantidad_milesimas,lote,vencimiento,recepcion,created_at)
                    VALUES (?,?,?,?,?,?,CAST(? AS DATE),?,{ahora})"),(id_dispensacion,bodega,actor,clave,despacho,lote,vencimiento,&recepcion))?;
                despacho == pendiente
            } else {
                db.exec_drop(&format!("INSERT INTO {TABLA} (id_solicitud,id_registro,id_bodega,id_producto,id_usuario,cantidad_milesimas,destino,recepcion,created_at)
                    VALUES (?,?,?,?,?,?,?,?,{ahora})"), (hospital.then_some(id),(!hospital).then_some(id),bodega,producto,actor,total,destino,recepcion))?;
                true
            };
            if hospital && completo {
                db.exec_drop(&format!("UPDATE hosp_solicitudes SET estado='completada',updated_at={ahora} WHERE id=?"),(id,))?;
                servicios::evento(db,id,actor,"completada",None)?;
            } else if hospital && estado == "pendiente" {
                db.exec_drop(&format!("UPDATE hosp_solicitudes SET estado='en_atencion',updated_at={ahora} WHERE id=?"),(id,))?;
                servicios::evento(db,id,actor,"en_atencion",None)?;
            }
            Ok(())
        })?;
        Ok(Redirect::to(&origen.ruta(id)).into_response())
    }).await
}

fn historial(
    html: &mut String,
    db: &mut Conexion,
    cifra: &CifradoClinico,
    id: u64,
    unidad: &str,
) -> Result<(), Error> {
    type Fila = (
        u64,
        String,
        String,
        String,
        String,
        String,
        bool,
        Option<String>,
    );
    let filas: Vec<Fila> = db.exec(
        "SELECT d.cantidad_milesimas,d.lote,CONCAT_WS('',d.vencimiento),b.nombre,u.name,d.recepcion,
            d.recibido_at IS NOT NULL,d.observacion_recepcion
         FROM hosp_dispensacion_despachos d JOIN users u ON u.id=d.id_usuario
         JOIN inv_bodegas b ON b.id=d.id_bodega WHERE d.id_dispensacion=? ORDER BY d.id DESC",
        (id,),
    )?;
    html.push_str("<h3>Historial de despachos</h3>");
    for (cantidad, lote, vencimiento, bodega, usuario, recepcion, recibido, observacion) in filas {
        let datos = cifra.abrir(&recepcion).map_err(|_| Error::Base)?;
        write!(html,"<article class=\"amb-record\"><strong>{}</strong><p>Lote {} · Vence {} · {}</p><p>Despachó {} · Receptor indicado {}</p>",
            e(&cantidad_visible(cantidad,unidad)),e(&lote),e(&vencimiento),e(&bodega),e(&usuario),e(datos["nombre"].as_str().unwrap_or_default())).unwrap();
        if datos["area"] != "Ambulatorio"
            && let Some(area) = datos["area"].as_str()
        {
            write!(html, "<p>Área al despachar {}</p>", e(unidad_visible(area))).unwrap();
        }
        if recibido {
            html.push_str("<p>Recepción confirmada por Enfermería</p>");
        }
        if let Some(observacion) = observacion {
            let observacion = cifra.abrir(&observacion).map_err(|_| Error::Base)?;
            write!(
                html,
                "<p>Observación de Enfermería · {}</p>",
                e(observacion.as_str().unwrap_or_default())
            )
            .unwrap();
        }
        html.push_str("</article>");
    }
    Ok(())
}

pub(super) fn recepciones(
    html: &mut String,
    db: &mut Conexion,
    sesion: &Sesion,
    estancia: u64,
    editable: bool,
    cifra: Option<&CifradoClinico>,
) -> Result<(), Error> {
    let Some(cifra) = cifra else {
        return Ok(());
    };
    if !existe(db, DESPACHOS, None)? {
        return Ok(());
    }
    type Fila = (u64, u64, String, String, String, bool, bool);
    let filas: Vec<Fila> = db.exec(
        "SELECT f.id,f.cantidad_milesimas,f.lote,d.recepcion,s.contenido,f.recibido_at IS NOT NULL,f.observacion_recepcion IS NOT NULL
         FROM hosp_dispensacion_despachos f JOIN hosp_dispensaciones d ON d.id=f.id_dispensacion
         JOIN hosp_solicitudes s ON s.id=d.id_solicitud WHERE s.id_estancia=? AND d.destino='enfermeria'
         ORDER BY CASE WHEN f.recibido_at IS NULL THEN 0 ELSE 1 END,f.id DESC LIMIT 100",
        (estancia,),
    )?;
    html.push_str(r#"<section class="amb-panel" id="recepcion-medicamentos"><div class="amb-panel-head"><h2>Recepción de Farmacia</h2></div><div class="hosp-panel-contenido">"#);
    if filas.is_empty() {
        html.push_str("<p>Sin despachos de Farmacia para esta estancia.</p>");
    }
    let editable = editable
        && sesion
            .cuenta
            .permiso(&servicios::permiso("enfermeria"), "actualizar");
    for (id, total, lote, datos, prescripcion, recibido, observado) in filas {
        let datos = cifra.abrir(&datos).map_err(|_| Error::Base)?;
        let prescripcion = cifra.abrir(&prescripcion).map_err(|_| Error::Base)?;
        write!(
            html,
            r#"<article class="amb-record"><strong>{}</strong><p>{} · Lote {} · {}</p>"#,
            e(nombre(Origen::Hospital, &prescripcion)),
            e(&cantidad_visible(
                total,
                datos["unidad"].as_str().unwrap_or_default()
            )),
            e(&lote),
            if recibido {
                "Recibido"
            } else if observado {
                "Con diferencia pendiente de verificar"
            } else {
                "Pendiente de recepción"
            }
        )
        .unwrap();
        if editable && !recibido {
            let ruta = format!("/hospital/estancias/{estancia}/despachos/{id}/recepcion");
            let confirmar = if observado {
                "Confirmar después de verificar la diferencia"
            } else {
                "Confirmar recepción completa"
            };
            write!(html,r#"<form method="post" action="{ruta}"><button class="amb-btn hosp-btn-action" name="accion" value="confirmar">{confirmar}</button></form>"#).unwrap();
            if !observado {
                write!(html,r#"<details><summary>Reportar diferencia</summary><form class="amb-form" method="post" action="{ruta}">
                    <label>Describe lo que llegó<textarea name="observacion" maxlength="1000" required></textarea></label>
                    <button class="amb-btn" name="accion" value="observar">Guardar observación</button>
                    </form></details>"#).unwrap();
            }
        }
        if recibido
            && sesion
                .cuenta
                .permiso(&servicios::permiso("enfermeria"), "actualizar")
        {
            devoluciones::formulario(
                html,
                db,
                estancia,
                id,
                datos["unidad"].as_str().unwrap_or_default(),
            )?;
        }
        html.push_str("</article>");
    }
    html.push_str("</div></section>");
    Ok(())
}

async fn recibir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((estancia, id)): Path<(u64, u64)>,
    request: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,HOSPITAL,true,move |db,sesion| {
        exigir(&sesion,"hospitalizacion.ficha","leer")?;
        let permiso = servicios::permiso("enfermeria");
        exigir(&sesion,&permiso,"leer")?;
        exigir(&sesion,&permiso,"actualizar")?;
        if !existe(db,DESPACHOS,None)? { return Err(Error::Estado(StatusCode::NOT_FOUND)); }
        let cifra = cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
        let observacion = match datos["accion"].as_str() {
            Some("confirmar") => None,
            Some("observar") => Some(requerido(&datos,"observacion",1000)?),
            _ => return Err(Error::Campo("accion","Selecciona la acción de recepción.")),
        };
        transaccion_empresa(db,sesion.empresa,|db| {
            let (recibido,observado): (bool,bool) = db.exec_first(
                "SELECT f.recibido_at IS NOT NULL,f.observacion_recepcion IS NOT NULL
                 FROM hosp_dispensacion_despachos f JOIN hosp_dispensaciones d ON d.id=f.id_dispensacion
                 JOIN hosp_solicitudes s ON s.id=d.id_solicitud JOIN hosp_estancias e ON e.id=s.id_estancia
                 WHERE e.id_empresa=? AND e.id=? AND f.id=? AND e.egreso_at IS NULL AND d.destino='enfermeria' FOR UPDATE",
                (sesion.empresa,estancia,id),
            )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if recibido && observacion.is_none() { return Ok(()); }
            if recibido || (observado && observacion.is_some()) {
                return Err(Error::Conflicto("Este despacho ya tiene registrado el resultado de la recepción."));
            }
            if let Some(observacion) = observacion {
                let nota = cifra.sellar_valor(&json!(observacion)).map_err(|_| Error::Base)?;
                db.exec_drop("UPDATE hosp_dispensacion_despachos SET observacion_recepcion=? WHERE id=?",(nota,id))?;
            } else {
                let ahora = marca(db);
                db.exec_drop(&format!("UPDATE hosp_dispensacion_despachos SET id_receptor=?,recibido_at={ahora} WHERE id=?"),
                    (sesion.cuenta.usuario.id,id))?;
            }
            Ok(())
        })?;
        Ok(Redirect::to(&format!("/hospital/servicios/enfermeria?estancia={estancia}&panel=medicacion#recepcion-medicamentos")).into_response())
    }).await
}

pub(super) fn validar_entrega_enfermeria(db: &mut Conexion, id: u64) -> Result<(), Error> {
    if existe(db, TABLA, None)? {
        let destino: Option<String> = db.exec_first(
            format!("SELECT destino FROM {TABLA} WHERE id_solicitud=?"),
            (id,),
        )?;
        if destino.as_deref() == Some("paciente") {
            return Err(Error::Conflicto(
                "Farmacia entregó esta prescripción al paciente.",
            ));
        }
    }
    Ok(())
}

pub(super) fn saldo_recibido(db: &mut Conexion, orden: u64) -> Result<Option<u64>, Error> {
    if !existe(db, DESPACHOS, None)? {
        return Ok(None);
    }
    let id: Option<u64> = db.exec_first(
        "SELECT id FROM hosp_dispensaciones WHERE id_solicitud=? AND destino='enfermeria' AND cantidad_prescrita_milesimas IS NOT NULL",
        (orden,),
    )?;
    let Some(id) = id else {
        return Ok(None);
    };
    let suma = db.sql(
        "CAST(COALESCE(SUM(cantidad_milesimas),0) AS UNSIGNED)",
        "CAST(COALESCE(SUM(cantidad_milesimas),0) AS BIGINT)",
    );
    let recibido: u64 = db.exec_first(format!(
        "SELECT {suma} FROM hosp_dispensacion_despachos WHERE id_dispensacion=? AND recibido_at IS NOT NULL"
    ),(id,))?.unwrap_or_default();
    let suma = db.sql(
        "CAST(COALESCE(SUM(cantidad_pauta_milesimas),0) AS UNSIGNED)",
        "CAST(COALESCE(SUM(cantidad_pauta_milesimas),0) AS BIGINT)",
    );
    let usado: u64 = db
        .exec_first(
            format!("SELECT {suma} FROM hosp_consumos WHERE id_solicitud=?"),
            (orden,),
        )?
        .unwrap_or_default();
    let devuelto = devoluciones::total(db, id, None)?;
    Ok(Some(
        recibido.saturating_sub(usado).saturating_sub(devuelto),
    ))
}
