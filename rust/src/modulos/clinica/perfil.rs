use serde_json::{Map, Value, json};

use crate::persistencia::{Conexion, Consulta};

use super::{cifrado::CifradoClinico, consulta::Error};

pub(super) const SEXOS: &[(&str, &str)] = &[
    ("femenino", "Femenino"),
    ("masculino", "Masculino"),
    ("indeterminado", "Indeterminado"),
    ("otro", "Otro registro"),
];
pub(super) const GRUPOS: &[&str] = &["A+", "A-", "B+", "B-", "AB+", "AB-", "O+", "O-"];
pub(super) const FUENTES: &[(&str, &str)] = &[
    ("laboratorio", "Resultado de laboratorio"),
    ("documento", "Documento presentado"),
    ("referido", "Referido por el paciente"),
];
pub(super) const CAMPOS: &[(&str, &str)] = &[
    ("sexo", "amb_sexo_registrado"),
    ("sangre", "amb_grupo_sanguineo"),
    ("fuente", "amb_fuente_sangre"),
];

#[derive(Default)]
pub(super) struct Perfil {
    pub datos: Map<String, Value>,
    pub revision: u64,
}

pub(super) fn persona(db: &mut Conexion, empresa: u64, turno: u64) -> Result<u64, Error> {
    db.exec_first(
        "SELECT p.id_persona FROM amb_turnos t JOIN amb_pacientes p ON p.id = t.id_paciente AND p.id_empresa = t.id_empresa
         WHERE t.id_empresa = ? AND t.id = ?", (empresa, turno),
    )?.ok_or(Error::NoEncontrado)
}

pub(super) fn leer(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    persona: u64,
) -> Result<Perfil, Error> {
    if let Some((contenido, revision)) = db.exec_first::<(String, u64), _>(
        "SELECT contenido, revision FROM persona_perfiles_clinicos WHERE id_empresa = ? AND id_persona = ?",
        (empresa, persona),
    )? {
        let datos = descifrar(cifrado, &contenido)?.as_object().cloned().ok_or(Error::Cifrado)?;
        return Ok(Perfil { datos, revision });
    }
    let fecha = db.sql("CAST(r.created_at AS CHAR)", "CAST(r.created_at AS TEXT)");
    let anterior = db.exec_first::<(u64, String, String), _>(
        format!("SELECT r.id, r.contenido, {fecha} FROM amb_registros r JOIN amb_turnos t ON t.id = r.id_turno
            JOIN amb_pacientes p ON p.id = t.id_paciente AND p.id_empresa = t.id_empresa
            WHERE t.id_empresa = ? AND p.id_persona = ? AND r.tipo = 'datos_clinicos' AND NOT r.incompleto
            ORDER BY r.id DESC LIMIT 1"), (empresa, persona),
    )?;
    let (id_ambulatorio, fecha_ambulatorio, mut datos) = match anterior {
        Some((id, contenido, fecha)) => {
            let anterior = descifrar(cifrado, &contenido)?;
            let mut datos: Map<String, Value> = CAMPOS
                .iter()
                .filter_map(|&(campo, clave)| {
                    anterior
                        .get(clave)
                        .map(|valor| (campo.to_owned(), valor.clone()))
                })
                .collect();
            if datos.get("sangre").is_none_or(Value::is_null) {
                datos.insert("fuente".into(), Value::Null);
            }
            (id, fecha, datos)
        }
        None => (0, String::new(), Map::new()),
    };
    let fecha = db.sql("CAST(ingreso_at AS CHAR)", "CAST(ingreso_at AS TEXT)");
    let consulta = |campo| {
        format!("SELECT id, {fecha}, {campo} FROM hosp_estancias
        WHERE id_empresa = ? AND id_persona = ? AND {campo} IS NOT NULL ORDER BY ingreso_at DESC, id DESC LIMIT 1")
    };
    let sexo =
        db.exec_first::<(u64, String, String), _>(consulta("sexo_registrado"), (empresa, persona))?;
    let sangre =
        db.exec_first::<(u64, String, String), _>(consulta("grupo_sanguineo"), (empresa, persona))?;
    if let Some((_, fecha, sexo)) = &sexo
        && (!datos.contains_key("sexo") || fecha > &fecha_ambulatorio)
    {
        let valor = match sexo.as_str() {
            "F" => Some("femenino"),
            "M" => Some("masculino"),
            "I" => Some("indeterminado"),
            "O" => Some("otro"),
            _ => None,
        };
        datos.insert("sexo".into(), json!(valor));
    }
    if let Some((_, fecha, sangre)) = &sangre
        && (!datos.contains_key("sangre") || fecha > &fecha_ambulatorio)
    {
        let sangre = descifrar(cifrado, sangre)?;
        datos.insert("sangre".into(), sangre[0].clone());
        datos.insert("fuente".into(), sangre[1].clone());
    }
    let revision = if datos.is_empty() {
        0
    } else {
        let origen = format!(
            "{id_ambulatorio}:{}:{}",
            sexo.map_or(0, |(id, _, _)| id),
            sangre.map_or(0, |(id, _, _)| id)
        );
        crc32(&origen)
    };
    Ok(Perfil { datos, revision })
}

pub(super) fn guardar(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    turno: u64,
    actor: u64,
    revision: u64,
    cambios: &[(&str, Value)],
) -> Result<(), Error> {
    let persona = persona(db, empresa, turno)?;
    let datos: Vec<_> = CAMPOS
        .iter()
        .map(|&(campo, clave)| {
            let valor = cambios
                .iter()
                .find(|(nombre, _)| *nombre == clave)
                .map_or(Value::Null, |(_, valor)| valor.clone());
            (campo, valor)
        })
        .collect();
    guardar_persona(db, cifrado, empresa, persona, actor, Some(revision), &datos)
}

pub(super) fn guardar_persona(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    persona: u64,
    actor: u64,
    revision: Option<u64>,
    cambios: &[(&str, Value)],
) -> Result<(), Error> {
    db.exec_first::<u64, _>(
        "SELECT id FROM personas WHERE id = ? FOR UPDATE",
        (persona,),
    )?
    .ok_or(Error::NoEncontrado)?;
    let mut perfil = leer(db, cifrado, empresa, persona)?;
    if revision.is_some_and(|revision| perfil.revision != revision) {
        return Err(Error::Campo(
            "amb_revision_datos_clinicos",
            "Los datos clínicos cambiaron. Recarga la ficha antes de guardar.",
        ));
    }
    for (campo, valor) in cambios {
        perfil.datos.insert((*campo).into(), valor.clone());
    }
    let contenido = cifrado
        .sellar(
            perfil
                .datos
                .iter()
                .map(|(campo, valor)| (campo.as_str(), valor)),
        )
        .map_err(|_| Error::Cifrado)?;
    let sql = db.sql(
        "INSERT INTO persona_perfiles_clinicos (id_empresa, id_persona, id_usuario, contenido, revision, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, UTC_TIMESTAMP(), UTC_TIMESTAMP()) ON DUPLICATE KEY UPDATE
         id_usuario = VALUES(id_usuario), contenido = VALUES(contenido), revision = VALUES(revision), updated_at = VALUES(updated_at)",
        "INSERT INTO persona_perfiles_clinicos (id_empresa, id_persona, id_usuario, contenido, revision, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, CURRENT_TIMESTAMP AT TIME ZONE 'UTC', CURRENT_TIMESTAMP AT TIME ZONE 'UTC') ON CONFLICT (id_empresa, id_persona)
         DO UPDATE SET id_usuario = EXCLUDED.id_usuario, contenido = EXCLUDED.contenido, revision = EXCLUDED.revision, updated_at = EXCLUDED.updated_at",
    );
    db.exec_drop(
        sql,
        (
            empresa,
            persona,
            actor,
            contenido,
            perfil.revision.checked_add(1).ok_or(Error::Base)?,
        ),
    )?;
    Ok(())
}

fn descifrar(cifrado: &CifradoClinico, contenido: &str) -> Result<Value, Error> {
    cifrado.abrir(contenido).map_err(|_| Error::Cifrado)
}

fn crc32(texto: &str) -> u64 {
    let crc = texto.bytes().fold(u32::MAX, |crc, byte| {
        let mut crc = crc ^ u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 * (crc & 1));
        }
        crc
    });
    u64::from(!crc)
}
