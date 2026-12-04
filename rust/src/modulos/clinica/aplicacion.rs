use std::collections::HashMap;

use crate::modulos::comercial::http::fecha_valida;

use super::dominio::{DIAS_SEMANA, ESTADOS, FiltrosAgenda, Horario, Reserva, TIPOS};

pub fn reserva(form: &HashMap<String, String>) -> Option<Reserva> {
    let tipo_documento = form.get("tipo_documento")?.parse().ok()?;
    let documento = form.get("amb_documento")?.trim().to_ascii_uppercase();
    let valido = match tipo_documento {
        1 => documento.len() == 10 && documento.bytes().all(|b| b.is_ascii_digit()),
        3 => {
            (3..=30).contains(&documento.len())
                && documento
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }
        _ => false,
    };
    if !valido {
        return None;
    }
    let horario = horario(form)?;
    let tipo = form
        .get("tipo")
        .filter(|tipo| TIPOS.iter().any(|(clave, _)| clave == *tipo))?
        .clone();
    Some(Reserva {
        tipo_documento,
        documento,
        profesional: horario.profesional,
        minutos: horario.minutos,
        tipo,
        inicio: horario.inicio,
        nombres: opcional(form, "amb_nombre", 255)?,
        apellidos: opcional(form, "amb_apellido", 100)?,
        consultorio: horario.consultorio,
        especialidad: opcional(form, "especialidad", 100)?,
        seguro: opcional(form, "seguro", 100)?,
    })
}

pub fn horario(form: &HashMap<String, String>) -> Option<Horario> {
    let profesional = form
        .get("id_profesional")?
        .parse::<u64>()
        .ok()
        .filter(|&id| id > 0)?;
    let minutos = form
        .get("duracion")?
        .parse::<u16>()
        .ok()
        .filter(|&minutos| (5..=480).contains(&minutos))?;
    let (fecha, hora) = form.get("inicio")?.split_once('T')?;
    let (hh, mm) = hora.split_once(':')?;
    if !fecha_valida(fecha)
        || fecha < "1000-01-01"
        || ![hh, mm].into_iter().zip([23, 59]).all(|(valor, maximo)| {
            valor.len() == 2
                && valor.bytes().all(|b| b.is_ascii_digit())
                && valor.parse::<u8>().is_ok_and(|numero| numero <= maximo)
        })
    {
        return None;
    }
    Some(Horario {
        profesional,
        minutos,
        inicio: format!("{fecha} {hora}:00"),
        consultorio: opcional(form, "consultorio", 80)?,
    })
}

fn opcional(form: &HashMap<String, String>, campo: &str, maximo: usize) -> Option<Option<String>> {
    let valor = form
        .get(campo)
        .map(|valor| valor.trim())
        .filter(|valor| !valor.is_empty());
    (!valor
        .is_some_and(|valor| valor.chars().count() > maximo || valor.chars().any(char::is_control)))
    .then(|| valor.map(str::to_owned))
}

pub fn recurso(form: &HashMap<String, String>, tipo: &str) -> Option<(String, String)> {
    let nombre = opcional(form, "nombre", 160)??;
    let detalle = if tipo == "horarios" {
        if !DIAS_SEMANA.contains(&nombre.as_str()) {
            return None;
        }
        let desde = form.get("desde")?;
        let hasta = form.get("hasta")?;
        let hora_valida = |hora: &str| {
            hora.split_once(':').is_some_and(|(h, m)| {
                h.len() == 2
                    && m.len() == 2
                    && h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
                    && h.parse::<u8>().is_ok_and(|h| h < 24)
                    && m.parse::<u8>().is_ok_and(|m| m < 60)
            })
        };
        if !hora_valida(desde) || !hora_valida(hasta) || desde >= hasta {
            return None;
        }
        format!("{desde}-{hasta}")
    } else {
        let detalle = form.get("detalle")?.trim();
        if detalle.is_empty()
            || detalle.chars().count() > 5000
            || detalle
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return None;
        }
        detalle.to_owned()
    };
    Some((nombre, detalle))
}

pub fn filtros(form: &HashMap<String, String>) -> Option<FiltrosAgenda> {
    let desde = form.get("desde").filter(|fecha| fecha_valida(fecha))?;
    let hasta = form
        .get("hasta")
        .filter(|fecha| fecha_valida(fecha) && *fecha >= desde)?;
    let opcional = |campo, maximo| opcional(form, campo, maximo);
    let tipo = opcional("tipo", 20)?;
    let estado = opcional("estado", 20)?;
    if tipo
        .as_ref()
        .is_some_and(|valor| !TIPOS.iter().any(|(clave, _)| clave == valor))
        || estado
            .as_ref()
            .is_some_and(|valor| !ESTADOS.iter().any(|(clave, _)| clave == valor))
    {
        return None;
    }
    let profesional = match opcional("id_profesional", 20)? {
        Some(valor) => Some(valor.parse::<u64>().ok().filter(|&id| id > 0)?),
        None => None,
    };
    Some(FiltrosAgenda {
        desde: desde.clone(),
        hasta: hasta.clone(),
        tipo,
        estado,
        profesional,
        especialidad: opcional("especialidad", 100)?,
        seguro: opcional("seguro", 100)?,
        identificacion: opcional("amb_documento", 30)?,
        nombres: opcional("amb_nombre", 80)?,
        apellidos: opcional("amb_apellido", 80)?,
    })
}
