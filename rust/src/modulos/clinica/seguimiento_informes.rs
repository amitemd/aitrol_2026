use std::{collections::HashMap, fmt::Write};

use axum::{
    Json,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use serde_json::json;

use super::{CRITICO, HOSPITAL, REVISADO, puede_revisar};
use crate::{
    modulos::{
        clinica::{
            hospital::{id_ruta, id_valido, requerido},
            listado, servicios,
        },
        configuracion::{
            administracion::{self, Acceso, Error, Sesion, entero},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        panel::infraestructura::{Cuenta, existe},
        selectores,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

pub(in crate::modulos::clinica) const ASIGNADO: &str = "informe_asignado";
pub(in crate::modulos::clinica) const RECIBIDO: &str = "informe_recibido";
pub(in crate::modulos::clinica) const TABLA: &str = "hosp_seguimiento_informes";

pub(super) fn plazo_local(db: &impl Consulta) -> &'static str {
    db.sql(
        "DATE_FORMAT(DATE_SUB(f.vence_at, INTERVAL 5 HOUR), '%Y-%m-%dT%H:%i')",
        "TO_CHAR(f.vence_at - INTERVAL '5 hours', 'YYYY-MM-DD\"T\"HH24:MI')",
    )
}

struct Seguimiento {
    responsable: u64,
    respaldo: u64,
    vencimiento: String,
    vencido: bool,
    version: u64,
    receptor: Option<u64>,
    nombre_responsable: String,
    nombre_respaldo: String,
    nombre_receptor: Option<String>,
}

impl Seguimiento {
    fn puede_recibir(&self, usuario: u64) -> bool {
        usuario == self.responsable || (self.vencido && usuario == self.respaldo)
    }
}

fn cargar(db: &mut Conexion, informe: u64) -> Result<Option<Seguimiento>, Error> {
    let plazo = plazo_local(db);
    let ahora = marca(db);
    type Fila = (
        u64,
        u64,
        String,
        bool,
        u64,
        Option<u64>,
        String,
        String,
        Option<String>,
    );
    let fila: Option<Fila> = db.exec_first(format!(
        "SELECT f.id_responsable,f.id_respaldo,{plazo},f.vence_at<={ahora},f.version,f.id_receptor,
                titular.name,respaldo.name,receptor.name
         FROM hosp_seguimiento_informes f JOIN users titular ON titular.id=f.id_responsable
         JOIN users respaldo ON respaldo.id=f.id_respaldo LEFT JOIN users receptor ON receptor.id=f.id_receptor
         WHERE f.id_informe=?"), (informe,))?;
    Ok(fila.map(
        |(
            responsable,
            respaldo,
            vencimiento,
            vencido,
            version,
            receptor,
            nombre_responsable,
            nombre_respaldo,
            nombre_receptor,
        )| Seguimiento {
            responsable,
            respaldo,
            vencimiento,
            vencido,
            version,
            receptor,
            nombre_responsable,
            nombre_respaldo,
            nombre_receptor,
        },
    ))
}

pub(super) fn validar_recepcion(
    db: &mut Conexion,
    informe: u64,
    usuario: u64,
) -> Result<(), Error> {
    if !existe(db, TABLA, None)? {
        return Ok(());
    }
    if let Some(seguimiento) = cargar(db, informe)? {
        if !seguimiento.puede_recibir(usuario) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        if seguimiento.receptor != Some(usuario) {
            return Err(Error::Conflicto(
                "Confirma la recepción del informe antes de registrar la revisión.",
            ));
        }
    }
    Ok(())
}

fn elegible(cuenta: &Cuenta, empresa: u64, area: &str) -> bool {
    cuenta.usuario.id_empresa == Some(empresa)
        && cuenta.permiso(HOSPITAL, "leer")
        && super::puede_revisar_cuenta(cuenta, area)
}

pub(super) async fn responsables(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(area): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura(HOSPITAL),
        false,
        move |db, s| {
            if !puede_revisar(&s, &area) {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let Some((patron, salto, inicial)) = selectores::consulta(&q) else {
                return Ok(selectores::respuesta(Vec::<(String, String)>::new()));
            };
            let candidatos: Vec<(u64, String)> = db.exec(
                "SELECT id,name FROM users WHERE id_empresa=? AND activo
            AND LOWER(name) LIKE ? ESCAPE '!' ORDER BY name,id",
                (s.empresa, patron),
            )?;
            let mut filas = Vec::new();
            let mut elegibles = 0;
            for (id, nombre) in candidatos {
                if Cuenta::cargar(db, id)?.is_some_and(|c| elegible(&c, s.empresa, &area)) {
                    if elegibles >= salto {
                        filas.push((id.to_string(), nombre));
                    }
                    elegibles += 1;
                    if filas.len() > selectores::LIMITE {
                        break;
                    }
                }
            }
            Ok(selectores::respuesta_catalogo(filas, inicial))
        },
    )
    .await
}

pub(super) async fn asignar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((area, orden)): Path<(String, String)>,
    solicitud: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(solicitud).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(HOSPITAL),true,move |db,s| {
        if !puede_revisar(&s,&area) { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        let orden = id_ruta(&orden)?;
        let informe = informe_solicitado(&datos)?;
        let version = version_solicitada(&datos)?;
        let titular = id_valido(&datos["responsable"],"responsable")?
            .ok_or(Error::Campo("responsable","Selecciona el responsable de la revisión."))?;
        let respaldo = id_valido(&datos["respaldo"],"respaldo")?
            .filter(|id| *id!=titular).ok_or(Error::Campo("respaldo","Selecciona un profesional de respaldo distinto del responsable."))?;
        let plazo = requerido(&datos,"vence",16)?;
        if !servicios::fecha_hora_valida(plazo) { return Err(Error::Campo("vence","Indica una fecha y hora válidas.")); }
        let motivo = requerido(&datos,"motivo",2000)?;
        let cifrado = cifrado.as_deref().ok_or(Error::Conflicto("Configura el cifrado clínico."))?;
        if !existe(db,TABLA,None)? { return Err(Error::Conflicto("Aplica la migración de seguimiento de informes.")); }
        transaccion_empresa(db,s.empresa,|db| {
            bloquear_informe(db,s.empresa,&area,orden,informe)?;
            let actual = cargar(db,informe)?;
            if actual.as_ref().is_some_and(|a| a.responsable==titular && a.respaldo==respaldo && a.vencimiento==plazo) {
                return Ok(());
            }
            if actual.as_ref().map_or(0,|a| a.version)!=version {
                return Err(Error::Conflicto("La asignación cambió. Recarga el informe antes de guardar."));
            }
            let comprobar = |db: &mut Conexion, campo, id| -> Result<Cuenta,Error> {
                Cuenta::cargar(db,id)?.filter(|c| elegible(c,s.empresa,&area))
                    .ok_or(Error::Campo(campo,"Selecciona un profesional activo con permiso de revisión en esta empresa."))
            };
            let cuenta_titular=comprobar(db,"responsable",titular)?;
            let cuenta_respaldo=comprobar(db,"respaldo",respaldo)?;
            let fecha = db.sql("DATE_ADD(CAST(? AS DATETIME), INTERVAL 5 HOUR)",
                "(CAST(? AS TIMESTAMP) + INTERVAL '5 hours')");
            let plazo_sql = plazo.replace('T'," ");
            let ahora = marca(db);
            if !db.exec_first::<bool,_>(format!("SELECT {fecha}>{ahora}"),(&plazo_sql,))?.unwrap_or(false) {
                return Err(Error::Campo("vence","El plazo debe ser posterior a la hora actual."));
            }
            if actual.is_some() {
                db.exec_drop(&format!("UPDATE hosp_seguimiento_informes SET id_responsable=?,id_respaldo=?,vence_at={fecha},
                    version=version+1,id_receptor=NULL,recibido_at=NULL WHERE id_informe=?"),(titular,respaldo,&plazo_sql,informe))?;
            } else {
                db.exec_drop(&format!("INSERT INTO hosp_seguimiento_informes (id_informe,id_responsable,id_respaldo,vence_at)
                    VALUES (?,?,?,{fecha})"),(informe,titular,respaldo,&plazo_sql))?;
            }
            let carga = cifrado.sellar_valor(&json!({"informe":informe,"responsable":titular,"respaldo":respaldo,
                "resumen":format!("Responsable: {} · Respaldo: {} · Plazo (Guayaquil): {} · {}",
                    cuenta_titular.nombre,cuenta_respaldo.nombre,plazo.replace('T'," "),motivo)})).map_err(|_|Error::Base)?;
            servicios::evento(db,orden,s.cuenta.usuario.id,ASIGNADO,Some(&carga))
        })?;
        Ok(respuesta(&s,&area,orden,"Seguimiento asignado."))
    }).await
}

pub(super) async fn recibir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((area, orden)): Path<(String, String)>,
    solicitud: Request,
) -> Response {
    let datos = match administracion::datos(solicitud).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(HOSPITAL),true,move |db,s| {
        if !puede_revisar(&s,&area) { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        let orden = id_ruta(&orden)?;
        let informe = informe_solicitado(&datos)?;
        let version = version_solicitada(&datos)?;
        if !existe(db,TABLA,None)? { return Err(Error::Conflicto("Aplica la migración de seguimiento de informes.")); }
        transaccion_empresa(db,s.empresa,|db| {
            bloquear_informe(db,s.empresa,&area,orden,informe)?;
            let actual = cargar(db,informe)?.ok_or(Error::Conflicto("Asigna primero el seguimiento."))?;
            if actual.version!=version { return Err(Error::Conflicto("La asignación cambió. Vuelve a abrir el informe.")); }
            let usuario = s.cuenta.usuario.id;
            if !actual.puede_recibir(usuario) { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
            if actual.receptor==Some(usuario) { return Ok(()); }
            if actual.receptor==Some(actual.respaldo) {
                return Err(Error::Conflicto("El profesional de respaldo ya recibió este informe."));
            }
            let ahora = marca(db);
            db.exec_drop(&format!("UPDATE hosp_seguimiento_informes SET id_receptor=?,recibido_at={ahora} WHERE id_informe=?"),
                (usuario,informe))?;
            servicios::evento(db,orden,usuario,RECIBIDO,None)
        })?;
        Ok(respuesta(&s,&area,orden,"Recepción confirmada."))
    }).await
}

fn informe_solicitado(datos: &serde_json::Value) -> Result<u64, Error> {
    id_valido(&datos["informe"], "informe")?
        .ok_or(Error::Campo("informe", "Vuelve a abrir el informe."))
}

fn version_solicitada(datos: &serde_json::Value) -> Result<u64, Error> {
    entero(&datos["version"]).ok_or(Error::Campo("version", "Vuelve a abrir el informe."))
}

fn respuesta(s: &Sesion, area: &str, orden: u64, mensaje: &str) -> Response {
    if s.json {
        Json(json!({"message":mensaje})).into_response()
    } else {
        Redirect::to(&servicios::ficha(area, orden)).into_response()
    }
}

fn bloquear_informe(
    db: &mut Conexion,
    empresa: u64,
    area: &str,
    orden: u64,
    informe: u64,
) -> Result<(), Error> {
    let estado: String = db
        .exec_first(
            "SELECT s.estado FROM hosp_solicitudes s JOIN hosp_estancias h ON h.id=s.id_estancia
        WHERE s.id=? AND s.area=? AND h.id_empresa=? FOR UPDATE",
            (orden, area, empresa),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let actual: Option<u64> = db.exec_first("SELECT id FROM hosp_solicitud_eventos
        WHERE id_solicitud=? AND estado='completada' AND detalle IS NOT NULL ORDER BY id DESC LIMIT 1",(orden,))?;
    if estado != "completada" || actual != Some(informe) {
        return Err(Error::Conflicto(
            "El informe publicado cambió o todavía no está disponible.",
        ));
    }
    let (critico, revisado): (bool, bool) = db
        .exec_first(
            "SELECT
        EXISTS(SELECT 1 FROM hosp_solicitud_eventos WHERE id_solicitud=? AND estado=? AND id>?),
        EXISTS(SELECT 1 FROM hosp_solicitud_eventos WHERE id_solicitud=? AND estado=? AND id>?)",
            (orden, CRITICO, informe, orden, REVISADO, informe),
        )?
        .unwrap_or_default();
    if !critico || revisado {
        return Err(Error::Conflicto(
            "La asignación requiere un informe crítico pendiente.",
        ));
    }
    Ok(())
}

pub(in crate::modulos::clinica) fn panel(
    html: &mut String,
    db: &mut Conexion,
    sesion: &Sesion,
    area: &str,
    orden: u64,
    informe: u64,
    editable: bool,
) -> Result<bool, Error> {
    let seguimiento = cargar(db, informe)?;
    let ruta = servicios::ficha(area, orden);
    html.push_str(r#"<section class="amb-record"><h3>Seguimiento del informe crítico</h3>"#);
    if let Some(a) = &seguimiento {
        write!(
            html,
            "<p>Responsable: {} · Respaldo: {}</p><p>Plazo de revisión: {} (Guayaquil)</p>",
            e(&a.nombre_responsable),
            e(&a.nombre_respaldo),
            listado::fecha_visible(&a.vencimiento)
        )
        .unwrap();
        if let Some(nombre) = &a.nombre_receptor {
            write!(html, "<p>Recepción confirmada por {}</p>", e(nombre)).unwrap();
        } else {
            html.push_str("<p>Recepción pendiente</p>");
        }
        if editable && a.vencido {
            html.push_str("<p>Plazo vencido. El informe también está en la bandeja del profesional de respaldo.</p>");
        }
        if editable
            && a.puede_recibir(sesion.cuenta.usuario.id)
            && a.receptor != Some(sesion.cuenta.usuario.id)
            && a.receptor != Some(a.respaldo)
        {
            write!(html,r#"<form class="amb-form" method="post" action="{ruta}/recepcion">
                <input type="hidden" name="informe" value="{informe}"><input type="hidden" name="version" value="{}">
                <button class="amb-btn hosp-btn-action" type="submit">Confirmar recepción</button></form>"#,a.version).unwrap();
        }
    } else if editable {
        html.push_str("<p>Informe crítico sin responsable asignado.</p>");
    }
    if editable {
        let version = seguimiento.as_ref().map_or(0, |a| a.version);
        let plazo = seguimiento.as_ref().map_or("", |a| a.vencimiento.as_str());
        write!(html,r#"<details><summary>Asignar responsable y respaldo</summary>
            <form class="amb-form" method="post" action="{ruta}/asignacion">
            <input type="hidden" name="informe" value="{informe}"><input type="hidden" name="version" value="{version}">"#).unwrap();
        for (campo, titulo, valor) in [
            (
                "responsable",
                "Responsable",
                seguimiento
                    .as_ref()
                    .map(|a| (a.responsable, a.nombre_responsable.as_str())),
            ),
            (
                "respaldo",
                "Profesional de respaldo",
                seguimiento
                    .as_ref()
                    .map(|a| (a.respaldo, a.nombre_respaldo.as_str())),
            ),
        ] {
            write!(html,r#"<label>{titulo}<select name="{campo}" data-select2-url="/hospital/pendientes/responsables/{area}" data-select2-min="0" required>
                <option value="">Buscar profesional</option>"#).unwrap();
            if let Some((id, nombre)) = valor {
                write!(
                    html,
                    r#"<option value="{id}" selected>{}</option>"#,
                    e(nombre)
                )
                .unwrap();
            }
            html.push_str("</select></label>");
        }
        write!(html,r#"<label>Fecha y hora límite (Guayaquil)<input type="datetime-local" name="vence" value="{}" required></label>
            <label>Motivo de la asignación<textarea name="motivo" maxlength="2000" required></textarea></label>
            <button class="amb-btn hosp-btn-action" type="submit">Guardar asignación</button></form></details>"#,e(plazo)).unwrap();
    }
    html.push_str("</section>");
    Ok(seguimiento.is_none_or(|a| {
        a.receptor == Some(sesion.cuenta.usuario.id) && a.puede_recibir(sesion.cuenta.usuario.id)
    }))
}
