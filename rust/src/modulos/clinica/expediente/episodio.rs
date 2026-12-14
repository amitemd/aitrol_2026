use serde_json::json;

use super::super::{cifrado::CifradoClinico, hospital, listado};
use super::{Documento, Formulario, Fuente, Parte, entrada, literal, msp, ordenes, permiso};
use crate::{
    modulos::{
        configuracion::administracion::{Error, Sesion},
        panel::infraestructura::existe,
    },
    persistencia::{Conexion, Consulta},
};

pub(super) fn formulario(codigo: &str) -> Option<Formulario> {
    let renglon = if codigo == "053" {
        35
    } else {
        codigo.strip_prefix("msp-")?.parse::<u8>().ok()?
    };
    let ficha =
        msp::catalogo().find(|ficha| ficha.renglon == renglon && ficha.registros.is_none())?;
    Some(Formulario {
        codigo: ficha.edicion.map_or(
            if ficha.codigo.is_empty() { ficha.alias } else { ficha.codigo },
            |(codigo, _, _)| codigo,
        ),
        titulo: ficha.nombre(),
        fuente: Fuente::Complemento(renglon),
    })
}

pub(super) struct Movimiento {
    pub titulo: String,
    pub fecha: String,
    pub actor: String,
    pub campos: Vec<(&'static str, String)>,
    pub traslado: bool,
    pub externo: bool,
}

pub(super) fn movimientos(
    db: &mut Conexion,
    s: &Sesion,
    estancia: u64,
    cifrado: Option<&CifradoClinico>,
) -> Result<Vec<Movimiento>, Error> {
    let fecha = db.sql(
        "DATE_FORMAT(DATE_SUB(m.created_at, INTERVAL 5 HOUR), '%Y-%m-%d %H:%i')",
        "to_char(m.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD HH24:MI')",
    );
    let filas: Vec<(u64,String,String,String,String,Option<String>,Option<String>,Option<String>,Option<String>)> = db.exec(
        format!("SELECT m.id,m.tipo,m.unidad,{fecha},u.name,a.codigo,d.codigo,h.egreso,h.resumen_alta
         FROM hosp_movimientos m JOIN hosp_estancias h ON h.id=m.id_estancia JOIN users u ON u.id=m.id_usuario
         LEFT JOIN hosp_camas a ON a.id=m.cama_anterior AND a.id_empresa=h.id_empresa
         LEFT JOIN hosp_camas d ON d.id=m.cama_destino AND d.id_empresa=h.id_empresa
         WHERE h.id_empresa=? AND h.id=? ORDER BY m.id"), (s.empresa, estancia),
    )?;
    let entregas: std::collections::HashMap<
        u64,
        (
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        ),
    > = if existe(db, "hosp_entregas_traslado", None)? {
        let filas: Vec<(u64,String,String,Option<String>,Option<String>,Option<String>)> = db.exec(
                "SELECT m.id,t.unidad_origen,t.contenido,u.name,CASE WHEN t.recibido_at IS NOT NULL THEN CONCAT_WS('',t.recibido_at) END,t.confirmacion
                 FROM hosp_entregas_traslado t JOIN hosp_movimientos m ON m.id=t.id_movimiento
                 JOIN hosp_estancias h ON h.id=m.id_estancia LEFT JOIN users u ON u.id=t.id_receptor
                 WHERE h.id_empresa=? AND h.id=?", (s.empresa, estancia),
            )?;
        filas
            .into_iter()
            .map(|(id, origen, carga, receptor, recibido, confirmacion)| {
                (id, (origen, carga, receptor, recibido, confirmacion))
            })
            .collect()
    } else {
        Default::default()
    };
    let mut unidad_anterior: Option<String> = None;
    let mut salida = Vec::new();
    for (id, tipo, unidad, fecha, actor, cama_anterior, cama_destino, egreso, alta) in filas {
        let (traslado, externo) = (
            tipo == "traslado",
            tipo == "egreso" && egreso.as_deref() == Some("traslado") && permiso(s, "alta", "leer"),
        );
        let destino = hospital::nombre_unidad(&unidad);
        let titulo = if traslado {
            let origen = entregas
                .get(&id)
                .map(|entrega| hospital::nombre_unidad(&entrega.0))
                .or_else(|| unidad_anterior.as_deref().map(hospital::nombre_unidad));
            origen.filter(|origen| *origen != destino).map_or_else(
                || format!("Movimiento interno · {destino}"),
                |origen| format!("Traslado interno · De {origen} a {destino}"),
            )
        } else if externo {
            format!("Egreso por traslado externo · {destino}")
        } else {
            let evento = match tipo.as_str() {
                "ingreso" => "Ingreso",
                "egreso" => "Egreso",
                _ => "Movimiento",
            };
            format!("{evento} · {destino}")
        };
        let mut campos = Vec::new();
        if let Some(cama) = cama_anterior {
            campos.push(("Cama anterior", cama));
        }
        if let Some(cama) = cama_destino {
            campos.push(("Cama de destino", cama));
        }
        if externo
            && let Some(resumen) = alta.as_deref().and_then(|carga| cifrado?.abrir(carga).ok())
            && let Some(nota) = resumen.as_str()
        {
            campos.push(("Resumen registrado al egreso", nota.to_owned()));
        }
        if let Some((_, carga, receptor, recibido, confirmacion)) = entregas.get(&id) {
            if let Some(datos) = cifrado.and_then(|c| c.abrir(carga).ok()) {
                for (clave, titulo) in [
                    ("resumen", "Resumen y alertas"),
                    ("pendientes", "Pendientes y plan"),
                    ("medicacion", "Revisión de medicación"),
                ] {
                    if let Some(valor) = datos[clave].as_str().filter(|texto| !texto.is_empty()) {
                        campos.push((titulo, valor.into()));
                    }
                }
            }
            if let Some(fecha) = recibido {
                let fecha = listado::fecha_visible(fecha);
                campos.push((
                    "Recepción confirmada",
                    format!("{} · {fecha}", receptor.as_deref().unwrap_or_default()),
                ));
                if let Some(nota) = confirmacion
                    .as_deref()
                    .and_then(|carga| cifrado?.abrir(carga).ok())
                    && let Some(nota) = nota.as_str().filter(|nota| !nota.is_empty())
                {
                    campos.push(("Observaciones de recepción", nota.into()));
                }
            } else {
                campos.push(("Recepción", "Pendiente de confirmación".into()));
            }
        }
        unidad_anterior = Some(unidad);
        salida.push(Movimiento {
            titulo,
            fecha,
            actor,
            campos,
            traslado,
            externo,
        });
    }
    Ok(salida)
}

pub(super) fn mostrar_movimientos(
    html: &mut Documento,
    movimientos: &[Movimiento],
    solo_traslados: bool,
) {
    let mut vistos = false;
    for movimiento in movimientos
        .iter()
        .filter(|m| !solo_traslados || m.traslado || m.externo)
    {
        if !vistos {
            html.linea("Movimientos registrados del episodio", true);
        }
        vistos = true;
        entrada(
            html,
            &movimiento.titulo,
            "",
            &movimiento.actor,
            &movimiento.fecha,
        );
        for (etiqueta, valor) in &movimiento.campos {
            literal(
                html,
                "Datos del movimiento",
                &json!({"valor":valor}),
                &[("valor", etiqueta)],
            );
        }
    }
    if !vistos && solo_traslados {
        html.mensaje("Sin traslados registrados en este episodio.");
    }
}

pub(super) fn contenido(
    html: &mut Documento,
    db: &mut Conexion,
    s: &Sesion,
    id: u64,
    renglon: u8,
    cifrado: Option<&CifradoClinico>,
) -> Result<(), Error> {
    let ingreso_sql = db.sql(
        "DATE_FORMAT(DATE_SUB(ingreso_at, INTERVAL 5 HOUR), '%Y-%m-%d %H:%i')",
        "to_char(ingreso_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD HH24:MI')",
    );
    let (unidad, ingreso, activa): (String,String,bool) = db.exec_first(
        format!("SELECT unidad,{ingreso_sql},egreso_at IS NULL FROM hosp_estancias WHERE id_empresa=? AND id=?"),
        (s.empresa,id),
    )?.ok_or(Error::Base)?;
    literal(
        html,
        "Datos del episodio",
        &json!({
            "unidad":hospital::nombre_unidad(&unidad),"ingreso":listado::fecha_visible(&ingreso),
            "estado":if activa { "Activo" } else { "Egresado" }
        }),
        &[
            ("unidad", "Unidad registrada"),
            ("ingreso", "Ingreso"),
            ("estado", "Estado"),
        ],
    );

    match renglon {
        35 | 46 => {
            mostrar_movimientos(html, &movimientos(db, s, id, cifrado)?, true);
            html.mensaje(if renglon == 35 {
                "Los traslados internos se muestran como antecedentes. La referencia o derivación requiere su registro específico."
            } else {
                "Los movimientos de la estancia se muestran como antecedentes del transporte."
            });
        }
        18 | 41 | 51 | 63 => cirugia(html, db, s, id, renglon == 18, cifrado)?,
        58 => ordenes(
            html,
            db,
            s,
            id,
            &["laboratorio", "imagenes", "procedimientos"],
            Parte::Informe,
            cifrado,
        )?,
        59 => ordenes(html, db, s, id, &["laboratorio"], Parte::Informe, cifrado)?,
        60 => ordenes(
            html,
            db,
            s,
            id,
            &["procedimientos"],
            Parte::Informe,
            cifrado,
        )?,
        61 => ordenes(html, db, s, id, &["enfermeria"], Parte::Completa, cifrado)?,
        64 => consumos_quirurgicos(html, db, s, id)?,
        _ => {
            html.mensaje(
                "Los campos clínicos de este formulario requieren un registro específico.",
            );
            for movimiento in movimientos(db, s, id, None)? {
                entrada(
                    html,
                    &movimiento.titulo,
                    "",
                    &movimiento.actor,
                    &movimiento.fecha,
                );
            }
        }
    }
    Ok(())
}

fn consumos_quirurgicos(
    html: &mut Documento,
    db: &mut Conexion,
    s: &Sesion,
    id: u64,
) -> Result<(), Error> {
    if !permiso(s, "cirugia", "leer") || !existe(db, "hosp_consumos", None)? {
        html.mensaje("Sin descargos quirúrgicos autorizados.");
        return Ok(());
    }
    let filas: Vec<(String,u64,String,String,String)> = db.exec(
        "SELECT p.nombre,c.cantidad_milesimas,c.estado,u.name,CONCAT_WS('',c.created_at)
         FROM hosp_consumos c JOIN hosp_estancias h ON h.id=c.id_estancia JOIN inv_productos p ON p.id=c.id_producto
         JOIN users u ON u.id=c.id_usuario LEFT JOIN hosp_solicitudes o ON o.id=c.id_solicitud AND o.id_estancia=h.id
         WHERE h.id_empresa=? AND h.id=? AND (c.area='cirugia' OR o.area='cirugia') ORDER BY c.id",
        (s.empresa,id),
    )?;
    if filas.is_empty() {
        html.mensaje("Sin descargos quirúrgicos registrados.");
    }
    for (producto, cantidad, estado, autor, fecha) in filas {
        entrada(
            html,
            &producto,
            &format!(
                "Cantidad registrada: {:.3} · Estado: {estado}",
                cantidad as f64 / 1000.0
            ),
            &autor,
            &fecha,
        );
    }
    Ok(())
}

fn cirugia(
    html: &mut Documento,
    db: &mut Conexion,
    s: &Sesion,
    id: u64,
    recuperacion: bool,
    cifrado: Option<&CifradoClinico>,
) -> Result<(), Error> {
    let mut registrados = false;
    if permiso(s, "cirugia", "leer") {
        let filas: Vec<(String,String,String)> = db.exec(
            "SELECT o.contenido,u.name,CONCAT_WS('',o.created_at) FROM hosp_solicitudes o
             JOIN hosp_estancias h ON h.id=o.id_estancia JOIN users u ON u.id=o.id_usuario
             WHERE h.id_empresa=? AND h.id=? AND o.area='cirugia' AND o.estado<>'cancelada' ORDER BY o.id",
            (s.empresa,id),
        )?;
        let campos = if recuperacion {
            &[
                ("ingreso_recuperacion", "Ingreso a recuperación"),
                ("salida_recuperacion", "Salida de recuperación"),
            ][..]
        } else {
            &[
                ("preparacion_preoperatoria", "Preparación preoperatoria"),
                ("pausa_quirurgica", "Pausa quirúrgica"),
                ("cierre_quirofano", "Verificación de salida de quirófano"),
            ][..]
        };
        for (carga, actor, fecha) in filas {
            if let Some(datos) = cifrado.and_then(|c| c.abrir(&carga).ok())
                && campos.iter().any(|(clave, _)| datos[*clave].is_string())
            {
                registrados = true;
                entrada(
                    html,
                    datos["titulo"].as_str().unwrap_or("Cirugía"),
                    "",
                    &actor,
                    &fecha,
                );
                literal(html, "Etapas registradas", &datos, campos);
            }
        }
    }
    if !registrados {
        html.mensaje("No hay etapas registradas y autorizadas para este formulario.");
    }
    Ok(())
}

pub(super) fn constantes_enfermeria(
    html: &mut Documento,
    db: &mut Conexion,
    s: &Sesion,
    id: u64,
    cifrado: Option<&CifradoClinico>,
) -> Result<(), Error> {
    let filas: Vec<(String,String,String)> = db.exec(
        "SELECT o.contenido,u.name,CONCAT_WS('',o.created_at) FROM hosp_solicitudes o
         JOIN hosp_estancias h ON h.id=o.id_estancia JOIN users u ON u.id=o.id_usuario
         WHERE h.id_empresa=? AND h.id=? AND o.area='enfermeria' AND o.estado='completada' ORDER BY o.id",
        (s.empresa,id),
    )?;
    for (carga, autor, fecha) in filas {
        if let Some(datos) = cifrado.and_then(|c| c.abrir(&carga).ok())
            && datos["campos"]["categoria"] == "SIGNOS VITALES"
        {
            entrada(
                html,
                "Control de signos vitales de Enfermería",
                datos["detalle"].as_str().unwrap_or_default(),
                &autor,
                datos["campos"]["momento"].as_str().unwrap_or(&fecha),
            );
        }
    }
    Ok(())
}
