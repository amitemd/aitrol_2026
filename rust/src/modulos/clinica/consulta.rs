use axum::http::StatusCode;
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};

use crate::persistencia::{Conexion, Consulta};

use super::cifrado::CifradoClinico;

pub(super) const CAMPOS_CONSULTA: &[(&str, &str, usize, u8)] = &[
    ("amb_motivo", "Motivo", 4000, 2),
    ("amb_enfermedad_actual", "Enfermedad actual", 10000, 3),
    (
        "amb_revision_sistemas",
        "Revisión de órganos y sistemas",
        6000,
        3,
    ),
    ("amb_examen", "Examen y hallazgos", 10000, 3),
    ("amb_signos", "Signos vitales", 1500, 2),
    ("amb_diagnostico", "Diagnóstico", 4000, 2),
    ("amb_plan", "Plan y seguimiento", 10000, 3),
    ("amb_control", "Próximo control e indicaciones", 4000, 2),
    ("amb_signos_alarma", "Signos de alarma registrados", 4000, 2),
];
pub(super) const CAMPOS_EVOLUCION: &[(&str, &str, usize, u8)] = &[
    ("amb_titulo", "Motivo del seguimiento", 180, 1),
    ("amb_detalle", "Evolución clínica", 16000, 5),
];
pub(super) const TIPOS_DIAGNOSTICO: &[(&str, &str)] =
    &[("presuntivo", "Presuntivo"), ("definitivo", "Definitivo")];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tipo {
    Consulta,
    Evolucion,
}

impl Tipo {
    pub(super) fn clave(self) -> &'static str {
        match self {
            Self::Consulta => "consulta",
            Self::Evolucion => "evolucion",
        }
    }

    pub(super) fn campos(self) -> impl Iterator<Item = (&'static str, &'static str, usize, u8)> {
        let (inicio, detalle) = match self {
            Self::Consulta => (&[][..], CAMPOS_CONSULTA),
            Self::Evolucion => (CAMPOS_EVOLUCION, &CAMPOS_CONSULTA[1..]),
        };
        inicio.iter().chain(detalle).copied()
    }

    pub(super) fn editable(self, estado: &str) -> bool {
        estado == "atencion" || (self == Self::Evolucion && estado == "atendido")
    }
}

pub(super) struct Nota {
    pub clave: String,
    pub revision: u32,
    pub datos: Value,
    pub incompleta: bool,
}

impl Nota {
    pub(super) fn posterior_al_cierre(&self) -> bool {
        self.datos["posterior_al_cierre"].as_bool() == Some(true)
    }
}

pub(super) fn ultima(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    turno: u64,
    actor: u64,
    tipo: Tipo,
) -> Result<Option<Nota>, Error> {
    let clave = db.sql("clave", "CAST(clave AS TEXT)");
    let fila = db.exec_first::<(String, u32, String, bool), _>(
        format!(
            "SELECT {clave}, revision_nota, contenido, incompleto FROM amb_registros
            WHERE id_turno = ? AND id_usuario = ? AND tipo = ? AND revision_nota IS NOT NULL
            ORDER BY id DESC LIMIT 1"
        ),
        (turno, actor, tipo.clave()),
    )?;
    fila.map(|(clave, revision, contenido, incompleta)| {
        let datos = cifrado.abrir(&contenido).map_err(|_| Error::Cifrado)?;
        Ok(Nota {
            clave,
            revision,
            datos,
            incompleta,
        })
    })
    .transpose()
}

pub(super) fn resumen(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    turno: u64,
) -> mysql::Result<Option<Value>> {
    Ok(db
        .exec_first::<String, _>(
            "SELECT r.contenido FROM amb_registros r JOIN amb_turnos t ON t.id = r.id_turno
         WHERE t.id_empresa = ? AND t.id = ? AND r.tipo = 'consulta' AND NOT r.incompleto
         ORDER BY r.id DESC LIMIT 1",
            (empresa, turno),
        )?
        .and_then(|contenido| cifrado.abrir(&contenido).ok()))
}

pub(super) struct Solicitud {
    tipo: Tipo,
    clave: String,
    revision: u32,
    campos: Vec<(&'static str, Value)>,
    incompleta: bool,
}

impl Solicitud {
    pub(super) fn leer(valor: Value) -> Result<Self, Error> {
        let tipo = match valor["tipo_registro"].as_str() {
            Some("consulta") => Tipo::Consulta,
            Some("evolucion") => Tipo::Evolucion,
            _ => {
                return Err(Error::Campo(
                    "tipo_registro",
                    "Selecciona un tipo de nota válido.",
                ));
            }
        };
        let clave = valor["clave"]
            .as_str()
            .filter(|clave| uuid_valido(clave))
            .ok_or(Error::Campo(
                "clave",
                "La referencia de la nota es inválida.",
            ))?
            .to_ascii_lowercase();
        let revision = valor["revision"]
            .as_u64()
            .and_then(|numero| u32::try_from(numero).ok())
            .filter(|revision| *revision < u32::MAX)
            .ok_or(Error::Campo(
                "revision",
                "La revisión de la nota es inválida.",
            ))?;
        let mut campos = Vec::new();
        let mut incompleta = false;
        for (clave, _, maximo, _) in tipo.campos() {
            if tipo == Tipo::Evolucion
                && !matches!(clave, "amb_titulo" | "amb_detalle")
                && valor.get(clave).is_none()
            {
                continue;
            }
            let texto = if valor[clave].is_null() {
                ""
            } else {
                valor[clave]
                    .as_str()
                    .filter(|texto| texto.chars().count() <= maximo)
                    .ok_or(Error::Campo(
                        clave,
                        "Revisa el texto y la longitud de este campo.",
                    ))?
                    .trim()
            };
            if match tipo {
                Tipo::Consulta => matches!(clave, "amb_motivo" | "amb_diagnostico" | "amb_plan"),
                Tipo::Evolucion => matches!(clave, "amb_titulo" | "amb_detalle"),
            } {
                incompleta |= texto.is_empty();
            }
            campos.push((clave, json!(texto.to_uppercase())));
        }
        if tipo == Tipo::Consulta || valor.get("amb_cie10").is_some() {
            let codigos = match valor.get("amb_cie10") {
                None => Vec::new(),
                Some(valor) => valor
                    .as_array()
                    .filter(|codigos| codigos.len() <= 20)
                    .ok_or(Error::Campo(
                        "amb_cie10",
                        "Selecciona hasta 20 códigos CIE-10.",
                    ))?
                    .clone(),
            };
            let mut unicos = std::collections::HashSet::new();
            if !codigos.iter().all(|codigo| {
                codigo
                    .as_str()
                    .is_some_and(|codigo| codigo_valido(codigo) && unicos.insert(codigo))
            }) {
                return Err(Error::Campo(
                    "amb_cie10",
                    "Selecciona códigos CIE-10 válidos y distintos.",
                ));
            }
            campos.push(("amb_cie10", Value::Array(codigos)));
        }
        if let Some(clase) = valor.get("amb_tipo_diagnostico") {
            if !clase.is_null()
                && !TIPOS_DIAGNOSTICO
                    .iter()
                    .any(|(clave, _)| clase.as_str() == Some(clave))
            {
                return Err(Error::Campo(
                    "amb_tipo_diagnostico",
                    "Selecciona Presuntivo o Definitivo.",
                ));
            }
            campos.push(("amb_tipo_diagnostico", clase.clone()));
        }
        Ok(Self {
            tipo,
            clave,
            revision,
            campos,
            incompleta,
        })
    }
}

#[derive(Debug)]
pub(super) enum Error {
    Campo(&'static str, &'static str),
    NoEncontrado,
    Responsable,
    Cifrado,
    Base,
}

impl From<mysql::Error> for Error {
    fn from(_: mysql::Error) -> Self {
        Self::Base
    }
}

impl Error {
    pub(super) fn respuesta(self) -> (StatusCode, &'static str, &'static str) {
        match self {
            Self::Campo(campo, mensaje) => (StatusCode::UNPROCESSABLE_ENTITY, campo, mensaje),
            Self::NoEncontrado => (StatusCode::NOT_FOUND, "turno", "No se encontró el turno."),
            Self::Responsable => (
                StatusCode::FORBIDDEN,
                "turno",
                "El turno está asignado a otro profesional.",
            ),
            Self::Cifrado => (
                StatusCode::SERVICE_UNAVAILABLE,
                "nota",
                "No se pudo abrir o cifrar la nota clínica.",
            ),
            Self::Base => (
                StatusCode::SERVICE_UNAVAILABLE,
                "nota",
                "No se pudo acceder a la nota. Intenta de nuevo.",
            ),
        }
    }
}

pub(super) fn guardar(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    turno: u64,
    actor: u64,
    administrador: bool,
    mut nota: Solicitud,
) -> Result<(u32, bool), Error> {
    db.escritura(|db| {
        let estado = bloquear_turno(db, empresa, turno, actor, administrador)?;
        if !nota.tipo.editable(&estado) {
            return Err(Error::Campo("tipo_registro", "El estado del turno no permite editar esta nota."));
        }
        let anterior = ultima(db, cifrado, turno, actor, nota.tipo)?;
        let misma = anterior.as_ref().filter(|anterior| anterior.clave == nota.clave);
        let posterior = estado == "atendido" && nota.tipo == Tipo::Evolucion;
        if posterior {
            if misma.is_some_and(|anterior| !anterior.posterior_al_cierre()) {
                return Err(Error::Campo("revision_nota", "La atención está cerrada. Registra los cambios en una nueva evolución."));
            }
            nota.campos.push(("posterior_al_cierre", Value::Bool(true)));
        }
        let conflicto = Error::Campo("revision_nota", "La nota cambió en otra ventana. Copia el texto pendiente antes de recargar.");
        let clave_sql = db.sql("?", "CAST(? AS UUID)");
        if let Some(anterior) = misma {
            let conservar = nota.tipo.campos().map(|(clave, _, _, _)| clave).chain(["amb_cie10", "amb_tipo_diagnostico"]);
            for clave in conservar {
                if !nota.campos.iter().any(|(campo, _)| *campo == clave)
                    && let Some(valor) = anterior.datos.get(clave)
                {
                    nota.campos.push((clave, valor.clone()));
                }
            }
            if anterior.revision == nota.revision + 1
                && anterior.datos.as_object().is_some_and(|datos| datos.len() == nota.campos.len()
                    && nota.campos.iter().all(|(clave, valor)| datos.get(*clave) == Some(valor)))
            {
                return Ok((anterior.revision, anterior.incompleta));
            }
            if anterior.revision != nota.revision {
                return Err(conflicto);
            }
        } else if nota.revision != 0
            || anterior.as_ref().is_some_and(|anterior| {
                (!posterior || anterior.posterior_al_cierre())
                    && (nota.tipo == Tipo::Consulta || anterior.incompleta)
            })
            || db.exec_first::<u64, _>(
                format!("SELECT id FROM amb_registros WHERE id_turno = ? AND id_usuario = ? AND clave = {clave_sql}"),
                (turno, actor, &nota.clave),
            )?.is_some()
        {
            return Err(conflicto);
        }
        if let Some((_, codigos)) = nota.campos.iter().find(|(clave, _)| *clave == "amb_cie10") {
            let codigos = lista_codigos(codigos);
            if describir(db, &codigos)?.len() != codigos.len() {
                return Err(Error::Campo("amb_cie10", "Selecciona códigos del catálogo CIE-10."));
            }
        }
        let revision = nota.revision + 1;
        let contenido = cifrado.sellar(nota.campos.iter().map(|(clave, valor)| (*clave, valor)))
            .map_err(|_| Error::Cifrado)?;
        if misma.is_some() {
            db.exec_drop(
                &format!("UPDATE amb_registros SET contenido = ?, revision_nota = ?, incompleto = ?
                WHERE id_turno = ? AND id_usuario = ? AND tipo = ? AND clave = {clave_sql}"),
                (contenido, revision, nota.incompleta, turno, actor, nota.tipo.clave(), nota.clave),
            )?;
        } else {
            let ahora = db.sql("UTC_TIMESTAMP()", "CURRENT_TIMESTAMP AT TIME ZONE 'UTC'");
            db.exec_drop(
                &format!("INSERT INTO amb_registros
                (contenido, revision_nota, incompleto, id_turno, id_usuario, tipo, clave, created_at)
                VALUES (?, ?, ?, ?, ?, ?, {clave_sql}, {ahora})"),
                (contenido, revision, nota.incompleta, turno, actor, nota.tipo.clave(), nota.clave),
            )?;
        }
        Ok((revision, nota.incompleta))
    })
}

pub(super) fn bloquear_turno(
    db: &mut Conexion,
    empresa: u64,
    turno: u64,
    actor: u64,
    administrador: bool,
) -> Result<String, Error> {
    let (estado, responsable) = db.exec_first::<(String, u64), _>(
        "SELECT estado, id_profesional FROM amb_turnos WHERE id = ? AND id_empresa = ? FOR UPDATE",
        (turno, empresa),
    )?.ok_or(Error::NoEncontrado)?;
    if responsable != actor && !administrador {
        return Err(Error::Responsable);
    }
    Ok(estado)
}

pub(super) fn uuid_valido(clave: &str) -> bool {
    clave.len() == 36
        && clave.bytes().enumerate().all(|(indice, byte)| {
            if matches!(indice, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn codigo_valido(codigo: &str) -> bool {
    match codigo.as_bytes() {
        [letra, primero, segundo, resto @ ..] => {
            letra.is_ascii_uppercase()
                && primero.is_ascii_digit()
                && segundo.is_ascii_digit()
                && (resto.is_empty()
                    || (matches!(resto, [b'.', ..] if matches!(resto.len(), 2 | 3))
                        && resto[1..]
                            .iter()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())))
        }
        _ => false,
    }
}

pub(super) fn lista_codigos(datos: &Value) -> Vec<&str> {
    if let Some(texto) = datos.as_str() {
        return texto
            .split(',')
            .map(str::trim)
            .filter(|codigo| !codigo.is_empty())
            .take(20)
            .collect();
    }
    datos
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(20)
        .collect()
}

pub(super) fn describir(
    db: &mut Conexion,
    codigos: &[&str],
) -> mysql::Result<Vec<(String, String)>> {
    if codigos.is_empty() {
        return Ok(Vec::new());
    }
    db.exec(
        format!(
            "SELECT codigo, descripcion FROM amb_cie10 WHERE codigo IN ({})",
            vec!["?"; codigos.len()].join(", ")
        ),
        Params::Positional(codigos.iter().map(|codigo| Sql::from(*codigo)).collect()),
    )
}

pub(super) fn buscar(db: &mut Conexion, q: &str, pagina: u32) -> mysql::Result<Value> {
    let termino: String = q
        .trim()
        .to_uppercase()
        .chars()
        .map(|caracter| match caracter {
            'Á' | 'À' | 'Ä' | 'Â' => 'A',
            'É' | 'È' | 'Ë' | 'Ê' => 'E',
            'Í' | 'Ì' | 'Ï' | 'Î' => 'I',
            'Ó' | 'Ò' | 'Ö' | 'Ô' => 'O',
            'Ú' | 'Ù' | 'Ü' | 'Û' => 'U',
            'Ñ' => 'N',
            caracter if caracter.is_ascii_alphanumeric() || caracter == '.' => caracter,
            _ => ' ',
        })
        .collect();
    let compacto = termino.replace('.', "");
    let codigo = if compacto.len() > 3 {
        format!("{}.{}", &compacto[..3], &compacto[3..])
    } else {
        compacto
    };
    let palabras: Vec<_> = termino
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    if palabras.is_empty() {
        return Ok(json!({"results": [], "pagination": {"more": false}}));
    }
    let expresion = vec!["busqueda LIKE ?"; palabras.len()].join(" AND ");
    let mut valores = vec![Sql::from(format!("{codigo}%"))];
    valores.extend(palabras.into_iter().map(|p| Sql::from(format!("%{p}%"))));
    valores.extend([Sql::from(codigo), Sql::from(u64::from(pagina - 1) * 25)]);
    let filas: Vec<(String, String)> = db.exec(
        format!(
            "SELECT codigo, descripcion FROM amb_cie10 WHERE codigo LIKE ? OR ({expresion})
            ORDER BY CASE WHEN codigo = ? THEN 0 ELSE 1 END, codigo LIMIT 26 OFFSET ?"
        ),
        Params::Positional(valores),
    )?;
    let more = filas.len() > 25;
    let results: Vec<_> = filas
        .into_iter()
        .take(25)
        .map(|(id, descripcion)| json!({"text": format!("{id} · {descripcion}"), "id": id}))
        .collect();
    Ok(json!({"results": results, "pagination": {"more": more}}))
}
