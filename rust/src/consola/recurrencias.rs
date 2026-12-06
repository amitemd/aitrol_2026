use std::io;

use super::{entrada, falla_base, transaccion};
use crate::persistencia::{Conexion, Consulta};

pub(super) fn generar(db: &mut Conexion, hoy: &str) -> io::Result<u32> {
    let ordenadas: Vec<u64> = db
        .exec(
            "SELECT id FROM com_recurrencias WHERE activa=TRUE AND proxima_fecha<=CAST(? AS DATE)
         ORDER BY proxima_fecha,id LIMIT 100",
            (hoy,),
        )
        .map_err(|_| falla_base())?;
    let mut preparadas = 0;
    for id in ordenadas {
        preparadas += transaccion(db, |db| {
            let texto = db.sql("CHAR", "TEXT");
            let pendiente: Option<(String, String, String)> = db.exec_first(
                format!("SELECT frecuencia,CAST(primera_fecha AS {texto}),CAST(proxima_fecha AS {texto})
                         FROM com_recurrencias WHERE id=? AND activa=TRUE AND proxima_fecha<=CAST(? AS DATE) FOR UPDATE"),
                (id, hoy),
            ).map_err(|_| falla_base())?;
            let Some((frecuencia, primera, fecha)) = pendiente else {
                return Ok(0);
            };
            let siguiente = avanzar(&fecha, &primera, &frecuencia)
                .ok_or_else(|| entrada("Una recurrencia tiene frecuencia o fechas inválidas."))?;
            let existente = db.exec_first::<u64, _>(
                "SELECT id FROM com_facturas_programadas WHERE id_recurrencia=? AND fecha=CAST(? AS DATE)",
                (id, &fecha),
            ).map_err(|_| falla_base())?.is_some();
            let marca = db.sql("UTC_TIMESTAMP()", "(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')");
            if !existente {
                db.exec_drop(&format!(
                    "INSERT INTO com_facturas_programadas (id_recurrencia,fecha,created_at,updated_at)
                     VALUES (?,CAST(? AS DATE),{marca},{marca})"), (id, &fecha),
                ).map_err(|_| falla_base())?;
            }
            db.exec_drop(&format!(
                "UPDATE com_recurrencias SET proxima_fecha=CAST(? AS DATE),updated_at={marca} WHERE id=?"),
                (siguiente, id),
            ).map_err(|_| falla_base())?;
            Ok(u32::from(!existente))
        })?;
    }
    Ok(preparadas)
}

fn avanzar(fecha: &str, primera: &str, frecuencia: &str) -> Option<String> {
    fn partes(fecha: &str) -> Option<(u32, u32, u32)> {
        if !aitrol::fiscal::fecha_iso_valida(fecha) {
            return None;
        }
        Some((
            fecha[..4].parse().ok()?,
            fecha[5..7].parse().ok()?,
            fecha[8..].parse().ok()?,
        ))
    }
    fn dias(anio: u32, mes: u32) -> u32 {
        match mes {
            2 => {
                28 + u32::from(
                    anio.is_multiple_of(4)
                        && (!anio.is_multiple_of(100) || anio.is_multiple_of(400)),
                )
            }
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
    let (mut anio, mut mes, mut dia) = partes(fecha)?;
    let (_, _, ancla) = partes(primera)?;
    match frecuencia {
        "semanal" => {
            dia += 7;
            let ultimo = dias(anio, mes);
            if dia > ultimo {
                dia -= ultimo;
                mes += 1;
                if mes == 13 {
                    mes = 1;
                    anio += 1;
                }
            }
        }
        "mensual" | "anual" => {
            if frecuencia == "anual" {
                anio += 1;
            } else if mes == 12 {
                mes = 1;
                anio += 1;
            } else {
                mes += 1;
            }
            dia = ancla.min(dias(anio, mes));
        }
        _ => return None,
    }
    (anio <= 9999).then(|| format!("{anio:04}-{mes:02}-{dia:02}"))
}

#[cfg(test)]
mod pruebas {
    use super::avanzar;

    #[test]
    fn conserva_el_dia_original_despues_de_meses_cortos() {
        assert_eq!(
            avanzar("2028-01-31", "2028-01-31", "mensual").as_deref(),
            Some("2028-02-29")
        );
        assert_eq!(
            avanzar("2028-02-29", "2028-01-31", "mensual").as_deref(),
            Some("2028-03-31")
        );
        assert_eq!(
            avanzar("2028-02-29", "2028-02-29", "anual").as_deref(),
            Some("2029-02-28")
        );
        assert_eq!(
            avanzar("2026-12-29", "2026-12-29", "semanal").as_deref(),
            Some("2027-01-05")
        );
        assert_eq!(avanzar("9999-12-31", "9999-12-31", "mensual"), None);
    }
}
