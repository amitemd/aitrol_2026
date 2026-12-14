use std::fmt::Write;

use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use mysql::{Params, Value};
use serde_json::json;

use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        panel::infraestructura::existe,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    super::{cifrado::CifradoClinico, filiacion, hospital, listado, servicios},
    CRITICO, Fila, HOSPITAL, REVISADO, puede_revisar,
};

pub(in crate::modulos::clinica) const COMUNICADO: &str = "informe_avisado";
pub(in crate::modulos::clinica) const ENTREGA: &str = "informe_entrega";
pub(in crate::modulos::clinica) const INTENTO: &str = "informe_intento";

pub(in crate::modulos::clinica) fn admite_plazos(db: &mut Conexion) -> mysql::Result<bool> {
    existe(db, "hosp_solicitud_eventos", Some("proximo_contacto_at"))
}

const DESTINATARIOS: &[(&str, &str)] = &[
    ("paciente", "Paciente"),
    ("representante", "Representante autorizado"),
    ("equipo", "Profesional que continúa la atención"),
];
const CANALES: &[(&str, &str)] = &[
    ("presencial", "Presencial"),
    ("telefonico", "Teléfono"),
    ("institucional", "Canal institucional"),
];
const RESULTADOS: &[(&str, &str)] = &[
    ("confirmada", "Recepción confirmada"),
    ("pendiente", "Recepción sin confirmar"),
];

pub(super) async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((area, orden)): Path<(String, String)>,
    solicitud: Request,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    let datos = match administracion::datos(solicitud).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, Acceso::Lectura(HOSPITAL), true, move |db, sesion| {
        if !puede_revisar(&sesion, &area) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        let orden = hospital::id_ruta(&orden)?;
        let informe = hospital::id_valido(&datos["informe"], "informe")?
            .ok_or(Error::Campo("informe", "Vuelve a abrir el informe."))?;
        let destino = hospital::opcion(&datos, "destino", DESTINATARIOS)?;
        let canal = hospital::opcion(&datos, "canal", CANALES)?;
        let resultado = hospital::opcion(&datos, "resultado", RESULTADOS)?;
        let receptor = hospital::texto(&datos, "receptor", 160)?;
        if destino != "paciente" && receptor.is_none() {
            return Err(Error::Campo("receptor", "Indica el representante, profesional o servicio de destino."));
        }
        let momento = hospital::requerido(&datos, "momento", 16)?;
        if !servicios::fecha_hora_valida(momento) {
            return Err(Error::Campo("momento", "Indica una fecha y hora válidas."));
        }
        let nota = hospital::requerido(&datos, "nota", 2000)?;
        let cobertura = hospital::texto(&datos, "cobertura", 500)?;
        let evento = match (resultado, destino) {
            ("pendiente", _) => INTENTO,
            (_, "equipo") => ENTREGA,
            _ => COMUNICADO,
        };
        let proximo = if evento == COMUNICADO { None }
            else { hospital::texto(&datos, "proximo_contacto", 16)? };
        if proximo.is_some_and(|fecha| !servicios::fecha_hora_valida(fecha) || fecha <= momento) {
            return Err(Error::Campo("proximo_contacto", "El próximo contacto debe ser posterior a la hora del contacto registrado."));
        }
        let actor = sesion.cuenta.usuario.id;
        let cifrado = cifrado.as_deref()
            .ok_or(Error::Conflicto("Configura el cifrado clínico para registrar la comunicación."))?;

        transaccion_empresa(db, sesion.empresa, |db| {
            let estado: String = db.exec_first(
                "SELECT s.estado FROM hosp_solicitudes s JOIN hosp_estancias h ON h.id=s.id_estancia
                 WHERE h.id_empresa=? AND s.id=? AND s.area=? FOR UPDATE",
                 (sesion.empresa, orden, &area),
            )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let fecha = fecha_local(db, "e.created_at");
            let publicado: Option<(u64, String)> = db.exec_first(format!(
                "SELECT e.id,{fecha} FROM hosp_solicitud_eventos e WHERE id_solicitud=?
                 AND estado='completada' AND detalle IS NOT NULL ORDER BY id DESC LIMIT 1"
            ), (orden,))?;
            let Some((_, publicado)) = publicado.filter(|(id, _)| *id == informe && estado == "completada") else {
                return Err(Error::Conflicto("Vuelve a abrir el informe publicado."));
            };
            let revision: Option<(u64, u64)> = db.exec_first(format!(
                "SELECT r.id,r.id_usuario FROM hosp_solicitud_eventos r
                 WHERE r.id_solicitud=? AND r.estado='{REVISADO}' AND r.id>?
                 AND EXISTS (SELECT 1 FROM hosp_solicitud_eventos c WHERE c.id_solicitud=r.id_solicitud
                     AND c.estado='{CRITICO}' AND c.id>? AND c.id<r.id)
                 ORDER BY r.id DESC LIMIT 1"
            ), (orden, informe, informe))?;
            let (revision, responsable) = revision.ok_or(Error::Conflicto(
                "Registra la revisión clínica del informe crítico antes de documentar la comunicación.",
            ))?;
            if actor != responsable && cobertura.is_none() {
                return Err(Error::Campo("cobertura", "Explica por qué estás cubriendo al profesional responsable."));
            }
            let sql_ahora = db.sql(
                "SELECT DATE_FORMAT(UTC_TIMESTAMP() - INTERVAL 5 HOUR, '%Y-%m-%dT%H:%i')",
                "SELECT TO_CHAR(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD\"T\"HH24:MI')",
            );
            let ahora: String = db.exec_first(sql_ahora, ())?.ok_or(Error::Base)?;
            if momento < publicado.as_str() || momento > ahora.as_str() {
                return Err(Error::Campo("momento", "La comunicación debe estar entre la publicación del informe y la hora actual."));
            }
            let mut contacto = json!({
                "id_informe": informe, "id_revision": revision, "destino": destino, "canal": canal,
                "receptor": receptor, "momento": momento, "nota": nota, "cobertura": cobertura,
            });
            if let Some(plazo) = proximo {
                contacto["proximo_contacto"] = json!(plazo);
            }
            let repetidos: Vec<String> = db.exec(
                "SELECT detalle FROM hosp_solicitud_eventos WHERE id_solicitud=? AND id>? AND estado=?
                 AND id_usuario=? AND detalle IS NOT NULL",
                (orden, revision, evento, actor),
            )?;
            if repetidos.iter().any(|valor| cifrado.abrir(valor).ok().as_ref() == Some(&contacto)) {
                return Ok(());
            }
            if db.exec_first::<u64,_>(
                "SELECT id FROM hosp_solicitud_eventos WHERE id_solicitud=? AND id>? AND estado=? LIMIT 1",
                (orden, revision, COMUNICADO),
            )?.is_some() {
                return Err(Error::Conflicto("Ya existe una comunicación confirmada para este informe."));
            }
            let admite_plazos = admite_plazos(db)?;
            if proximo.is_some() && !admite_plazos {
                return Err(Error::Conflicto("Aplica la migración de plazos de contacto para programar el seguimiento."));
            }
            if admite_plazos && evento != COMUNICADO && proximo.is_none() {
                return Err(Error::Campo("proximo_contacto", "Indica cuándo se hará el próximo contacto."));
            }
            if proximo.is_some_and(|plazo| plazo <= ahora.as_str()) {
                return Err(Error::Campo("proximo_contacto", "Programa el próximo contacto después de la hora actual."));
            }
            let sellado = cifrado.sellar_valor(&contacto).map_err(|_| Error::Base)?;
            if let Some(plazo) = proximo {
                let fecha_utc = db.sql(
                    "DATE_ADD(CAST(? AS DATETIME), INTERVAL 5 HOUR)",
                    "(CAST(? AS TIMESTAMP) + INTERVAL '5 hours')",
                );
                let ahora_utc = marca(db);
                db.exec_drop(&format!(
                    "INSERT INTO hosp_solicitud_eventos (id_solicitud,id_usuario,estado,detalle,created_at,proximo_contacto_at)
                     VALUES (?,?,?,?,{ahora_utc},{fecha_utc})"
                ), (orden,actor,evento,&sellado,plazo.replace('T'," ")))?;
                Ok(())
            } else {
                servicios::evento(db, orden, actor, evento, Some(&sellado))
            }
        })?;

        let mensaje = match evento {
            COMUNICADO => "Comunicación con el paciente o su representante confirmada.",
            ENTREGA => "Entrega registrada. Sigue pendiente la confirmación con el paciente o su representante.",
            _ => "Intento registrado. El resultado sigue pendiente de comunicar.",
        };
        if sesion.json {
            Ok(Json(json!({"message": mensaje})).into_response())
        } else {
            Ok(Redirect::to(&servicios::ficha(&area, orden)).into_response())
        }
    }).await
}

fn fecha_local(db: &impl Consulta, columna: &str) -> String {
    db.sql(
        "DATE_FORMAT({columna} - INTERVAL 5 HOUR, '%Y-%m-%dT%H:%i')",
        "TO_CHAR({columna} - INTERVAL '5 hours', 'YYYY-MM-DD\"T\"HH24:MI')",
    )
    .replace("{columna}", columna)
}

pub(super) struct Filtros {
    pub responsable: Option<u64>,
    pub vencidos: bool,
    pub plazos: bool,
}

pub(super) fn pendientes(
    db: &mut Conexion,
    empresa: u64,
    areas: &[&str],
    salto: u64,
    cifrado: Option<&CifradoClinico>,
    filtros: Filtros,
) -> Result<Vec<Fila>, Error> {
    let marcas = vec!["?"; areas.len()].join(",");
    let fecha = fecha_local(db, "r.created_at");
    let filiacion = filiacion::faltantes_sql();
    let mut parametros = vec![Value::from(empresa)];
    parametros.extend(areas.iter().map(|area| Value::from(*area)));
    let propio = if let Some(responsable) = filtros.responsable {
        parametros.push(responsable.into());
        "AND r.id_usuario=?"
    } else {
        ""
    };
    parametros.push(salto.into());
    let (plazo, limitado, orden) = if filtros.plazos {
        let fecha = fecha_local(db, "x.proximo_contacto_at");
        let ahora = marca(db);
        let vencido = format!("x.proximo_contacto_at<={ahora}");
        (
            format!("{fecha},COALESCE({vencido},FALSE)"),
            if filtros.vencidos {
                format!("AND {vencido}")
            } else {
                String::new()
            },
            format!(
                "CASE WHEN {vencido} THEN 0 WHEN x.proximo_contacto_at IS NULL THEN 1 ELSE 2 END,
                x.proximo_contacto_at,r.created_at,s.id"
            ),
        )
    } else {
        (
            "NULLIF('',''),FALSE".into(),
            String::new(),
            "r.created_at,s.id".into(),
        )
    };
    type Registro = (
        u64,
        String,
        String,
        String,
        String,
        String,
        String,
        bool,
        bool,
        u8,
        Option<String>,
        bool,
    );
    let filas: Vec<Registro> = db.exec(format!(
        "SELECT s.id,s.area,s.contenido,TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),h.unidad,
                {fecha},u.name,h.egreso_at IS NOT NULL,
                x.id IS NOT NULL,{filiacion},{plazo}
         FROM hosp_solicitudes s JOIN hosp_estancias h ON h.id=s.id_estancia JOIN personas p ON p.id=h.id_persona
         JOIN hosp_solicitud_eventos e ON e.id=(SELECT MAX(v.id) FROM hosp_solicitud_eventos v
                WHERE v.id_solicitud=s.id AND v.estado='completada' AND v.detalle IS NOT NULL)
         JOIN hosp_solicitud_eventos r ON r.id=(SELECT MAX(v.id) FROM hosp_solicitud_eventos v
                WHERE v.id_solicitud=s.id AND v.estado='{REVISADO}' AND v.id>e.id)
         JOIN users u ON u.id=r.id_usuario
         LEFT JOIN hosp_solicitud_eventos x ON x.id=(SELECT MAX(v.id) FROM hosp_solicitud_eventos v
                WHERE v.id_solicitud=s.id AND v.id>r.id AND v.estado IN ('{INTENTO}','{ENTREGA}'))
         WHERE h.id_empresa=? AND s.estado='completada' AND s.area IN ({marcas})
           AND EXISTS(SELECT 1 FROM hosp_solicitud_eventos c WHERE c.id_solicitud=s.id
               AND c.estado='{CRITICO}' AND c.id>e.id AND c.id<r.id)
           AND NOT EXISTS(SELECT 1 FROM hosp_solicitud_eventos c WHERE c.id_solicitud=s.id
               AND c.estado='{COMUNICADO}' AND c.id>r.id)
           {propio} {limitado}
         ORDER BY {orden} LIMIT 26 OFFSET ?"
    ), Params::Positional(parametros))?;
    Ok(filas
        .into_iter()
        .map(
            |(
                id,
                area,
                carga,
                paciente,
                unidad,
                fecha,
                responsable,
                egresada,
                gestionado,
                filiacion,
                plazo,
                vencido,
            )| {
                let solicitud = cifrado
                    .and_then(|c| c.abrir(&carga).ok())
                    .unwrap_or_default();
                let mut marca = format!(
                    "{} · Responsable: {responsable}",
                    match (vencido, plazo.is_some(), gestionado) {
                        (true, _, _) => "Contacto vencido",
                        (_, true, _) => "Contacto programado",
                        (_, _, true) => "Seguimiento en curso · Sin próximo contacto",
                        _ => "Por comunicar · Sin próximo contacto",
                    }
                );
                if egresada {
                    marca.push_str(" · Egresada");
                }
                Fila {
                    paciente,
                    filiacion,
                    unidad: hospital::nombre_unidad(&unidad).into(),
                    fecha: plazo.unwrap_or(fecha),
                    marca,
                    actividad: format!(
                        "{} · {}",
                        super::super::vista::ficha_listado(&area).0,
                        solicitud["titulo"].as_str().unwrap_or("Informe crítico")
                    ),
                    url: format!("{}#comunicacion-informe", servicios::ficha(&area, id)),
                    accion: "Abrir comunicación",
                }
            },
        )
        .collect())
}

pub(in crate::modulos::clinica) struct PlanContacto {
    disponible: bool,
    fecha: Option<String>,
    vencido: bool,
}

pub(in crate::modulos::clinica) fn plan(
    db: &mut Conexion,
    orden: u64,
    revision: u64,
) -> mysql::Result<PlanContacto> {
    let disponible = admite_plazos(db)?;
    let (fecha, vencido) = if disponible {
        let fecha_local = fecha_local(db, "e.proximo_contacto_at");
        let ahora = marca(db);
        db.exec_first(
            format!(
                "SELECT {fecha_local},COALESCE(e.proximo_contacto_at<={ahora},FALSE)
             FROM hosp_solicitud_eventos e WHERE e.id_solicitud=? AND e.id>?
               AND e.estado IN ('{INTENTO}','{ENTREGA}') ORDER BY e.id DESC LIMIT 1"
            ),
            (orden, revision),
        )?
        .unwrap_or_default()
    } else {
        (None, false)
    };
    Ok(PlanContacto {
        disponible,
        fecha,
        vencido,
    })
}

pub(in crate::modulos::clinica) fn panel(
    html: &mut String,
    ruta: &str,
    informe: u64,
    responsable: &str,
    puede_escribir: bool,
    cobertura: bool,
    plan: &PlanContacto,
) {
    write!(
        html,
        r#"<section class="amb-record" id="comunicacion-informe">
        <h3>Comunicación pendiente con el paciente o su representante</h3><p>Responsable: {}</p>"#,
        e(responsable)
    )
    .unwrap();
    if let Some(plazo) = &plan.fecha {
        let etiqueta = if plan.vencido {
            "Contacto vencido"
        } else {
            "Próximo contacto"
        };
        write!(
            html,
            "<p><strong>{etiqueta}</strong> · {} (Guayaquil)</p>",
            listado::fecha_visible(plazo)
        )
        .unwrap();
    }
    if puede_escribir {
        write!(
            html,
            r#"<form class="amb-form" method="post" action="{ruta}/comunicacion">
            <input type="hidden" name="informe" value="{informe}">"#
        )
        .unwrap();
        for (campo, etiqueta, opciones) in [
            ("destino", "Destinatario", DESTINATARIOS),
            ("canal", "Canal utilizado", CANALES),
            ("resultado", "Resultado del contacto", RESULTADOS),
        ] {
            write!(html, r#"<label>{etiqueta}<select name="{campo}" required><option value="">Selecciona</option>"#).unwrap();
            for (valor, titulo) in opciones {
                write!(html, r#"<option value="{valor}">{titulo}</option>"#).unwrap();
            }
            html.push_str("</select></label>");
        }
        html.push_str(r#"<label>Representante, profesional o servicio de destino, cuando corresponda
                <input name="receptor" maxlength="160"></label>
            <label>Fecha y hora del contacto (Guayaquil)<input type="datetime-local" name="momento" required></label>
            <label>Qué se comunicó o qué queda por hacer<textarea name="nota" maxlength="2000" required></textarea></label>"#);
        if plan.disponible {
            html.push_str(r#"<label>Próximo contacto (Guayaquil)
                <input type="datetime-local" name="proximo_contacto">
                <small>Indica el plazo si sigue pendiente confirmar con el paciente o su representante.</small></label>"#);
        }
        if cobertura {
            html.push_str(r#"<label>Motivo de cobertura del responsable<input name="cobertura" maxlength="500" required></label>"#);
        }
        html.push_str(r#"<button class="amb-btn hosp-btn-action" type="submit">Registrar contacto</button></form>"#);
    }
    html.push_str("</section>");
}

pub(in crate::modulos::clinica) fn resumen(datos: &serde_json::Value) -> Option<String> {
    let etiqueta = |opciones: &[(&str, &str)], valor: &str| {
        opciones
            .iter()
            .find(|(clave, _)| *clave == valor)
            .map(|(_, nombre)| (*nombre).to_owned())
    };
    let destino = etiqueta(DESTINATARIOS, datos["destino"].as_str()?)?;
    let canal = etiqueta(CANALES, datos["canal"].as_str()?)?;
    let mut partes = vec![
        listado::fecha_visible(datos["momento"].as_str()?),
        destino,
        canal,
    ];
    partes.extend(datos["receptor"].as_str().map(str::to_owned));
    partes.push(datos["nota"].as_str()?.to_owned());
    partes.extend(datos["proximo_contacto"].as_str().map(|fecha| {
        format!(
            "Próximo contacto: {} (Guayaquil)",
            listado::fecha_visible(fecha)
        )
    }));
    partes.extend(
        datos["cobertura"]
            .as_str()
            .map(|motivo| format!("Cobertura: {motivo}")),
    );
    Some(partes.join(" · "))
}
