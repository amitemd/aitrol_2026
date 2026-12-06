use std::fmt::Write;

use axum::http::StatusCode;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{
    modulos::{
        comercial::compra::numero,
        configuracion::{
            administracion::{Error, entero},
            importaciones::uuid_valido,
            persistencia::marca,
        },
        contabilidad::{asientos, transaccion_empresa},
        empresas::insertar_id,
    },
    persistencia::{Conexion, Consulta},
};

const MAXIMO: u64 = 1_000_000_000;
const CLAVE_USADA: &str = "La clave ya se usó para otra operación.";

#[derive(Clone, Copy)]
pub(super) struct Contexto {
    pub empresa: u64,
    pub sucursal: u64,
    pub actor: u64,
}

#[derive(Debug)]
pub(super) struct Traslado<'a> {
    producto: u64,
    origen: u64,
    destino: u64,
    cantidad: u64,
    motivo: &'a str,
    referencia: Option<&'a str>,
    clave: Option<String>,
    pub cuentas: Option<(u64, u64)>,
}

pub(super) struct Retorno<'a> {
    cantidad: Option<u64>,
    motivo: &'a str,
    clave: String,
}

type DatosTraslado = (u64, u64, u64, u64, u64, Option<u64>, Option<u64>, bool);

pub(super) fn texto<'a>(
    datos: &'a Value,
    campo: &'static str,
    max: usize,
) -> Result<Option<&'a str>, Error> {
    match &datos[campo] {
        Value::Null => Ok(None),
        Value::String(valor) if !valor.contains('\0') && valor.trim().chars().count() <= max => {
            let valor = valor.trim();
            Ok((!valor.is_empty()).then_some(valor))
        }
        _ => Err(Error::Campo(
            campo,
            "Revisa la longitud y el formato del texto.",
        )),
    }
}

fn motivo(datos: &Value) -> Result<&str, Error> {
    texto(datos, "motivo", 250)?.ok_or(Error::Campo("motivo", "Ingresa el motivo."))
}

fn clave(datos: &Value) -> Result<Option<String>, Error> {
    texto(datos, "clave_operacion", 36)?
        .map(|valor| {
            if uuid_valido(valor) {
                Ok(valor.to_ascii_lowercase())
            } else {
                Err(Error::Campo(
                    "clave_operacion",
                    "La clave de la operación debe ser un UUID.",
                ))
            }
        })
        .transpose()
}

fn obligatorio(datos: &Value, campo: &'static str) -> Result<u64, Error> {
    entero(&datos[campo])
        .filter(|id| (1..=i64::MAX as u64).contains(id))
        .ok_or(Error::Campo(campo, "Selecciona un registro válido."))
}

fn cantidad(datos: &Value) -> Result<u64, Error> {
    numero(datos.get("cantidad"), 3)
        .filter(|cantidad| (1..=MAXIMO).contains(cantidad))
        .ok_or(Error::Campo(
            "cantidad",
            "Ingresa una cantidad positiva de hasta un millón y tres decimales.",
        ))
}

impl<'a> Traslado<'a> {
    pub fn validar(datos: &'a Value) -> Result<Self, Error> {
        if datos["tipo"] != "transferencia" {
            return Err(Error::Campo("tipo", "Selecciona el tipo Transferencia."));
        }
        let origen = obligatorio(datos, "id_bodega")?;
        let destino = obligatorio(datos, "id_bodega_destino")?;
        if origen == destino {
            return Err(Error::Campo(
                "id_bodega_destino",
                "Selecciona una bodega distinta de la bodega de origen.",
            ));
        }
        let cuentas = if ["cuenta_origen", "cuenta_destino"].iter().all(|campo| {
            datos[*campo].is_null()
                || datos[*campo]
                    .as_str()
                    .is_some_and(|valor| valor.trim().is_empty())
        }) {
            None
        } else {
            let origen = obligatorio(datos, "cuenta_origen")?;
            let destino = obligatorio(datos, "cuenta_destino")?;
            if origen == destino {
                return Err(Error::Campo(
                    "cuenta_destino",
                    "Selecciona una cuenta distinta de la cuenta de origen.",
                ));
            }
            Some((origen, destino))
        };
        Ok(Self {
            producto: obligatorio(datos, "id_producto")?,
            origen,
            destino,
            cantidad: cantidad(datos)?,
            motivo: motivo(datos)?,
            referencia: texto(datos, "referencia", 120)?,
            clave: clave(datos)?,
            cuentas,
        })
    }

    fn huella(&self, retorno: Option<(u64, u64)>) -> String {
        let costo = retorno.map_or_else(|| "null".to_owned(), |(_, costo)| costo.to_string());
        let mut texto = format!(
            r#"{{"tipo":"transferencia","id_producto":{},"id_bodega":{},"id_bodega_destino":{},"cantidad":{},"costo_unitario":{costo},"motivo":{},"referencia":{}"#,
            self.producto,
            self.origen,
            self.destino,
            self.cantidad,
            asientos::php_json_texto(Some(self.motivo)),
            asientos::php_json_texto(self.referencia)
        );
        if let Some((id, _)) = retorno {
            write!(texto, r#","id_traslado_original":{id}"#).unwrap();
        }
        if let Some((origen, destino)) = self.cuentas {
            write!(
                texto,
                r#","cuentas_traslado":{{"origen":{origen},"destino":{destino}}}"#
            )
            .unwrap();
        }
        texto.push('}');
        format!("{:x}", Sha256::digest(texto))
    }
}

impl<'a> Retorno<'a> {
    pub fn validar(datos: &'a Value) -> Result<Self, Error> {
        let cantidad = match datos["alcance"].as_str() {
            Some("total") => None,
            Some("parcial") => Some(cantidad(datos)?),
            _ => {
                return Err(Error::Campo(
                    "alcance",
                    "Selecciona reversión total o parcial.",
                ));
            }
        };
        Ok(Self {
            cantidad,
            motivo: motivo(datos)?,
            clave: clave(datos)?.ok_or(Error::Campo(
                "clave_operacion",
                "Ingresa la clave de operación.",
            ))?,
        })
    }
}

fn original(db: &mut Conexion, contexto: Contexto, id: u64) -> Result<DatosTraslado, Error> {
    db.exec_first("SELECT o.id_producto,o.id_bodega,o.id_bodega_destino,o.cantidad,o.costo_unitario,
        d.id_sucursal,o.id_traslado_original,o.recibido_at IS NOT NULL FROM inv_operaciones o
        JOIN inv_bodegas b ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega
        JOIN inv_bodegas d ON d.id_empresa=o.id_empresa AND d.id=o.id_bodega_destino
        WHERE o.id_empresa=? AND o.id=? AND o.tipo='transferencia' AND (b.id_sucursal=? OR d.id_sucursal=?)",
        (contexto.empresa, id, contexto.sucursal, contexto.sucursal))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

pub(super) fn registrar(
    db: &mut Conexion,
    contexto: Contexto,
    datos: &Traslado<'_>,
) -> Result<(u64, bool), Error> {
    transaccion_empresa(db, contexto.empresa, |db| {
        let huella = datos.huella(None);
        if let Some(clave) = &datos.clave {
            let sql = db.sql(
                "SELECT id,huella FROM inv_operaciones WHERE id_empresa=? AND clave_operacion=?",
                "SELECT id,huella FROM inv_operaciones WHERE id_empresa=? AND clave_operacion=CAST(? AS UUID)",
            );
            if let Some((id, anterior)) =
                db.exec_first::<(u64, String), _>(sql, (contexto.empresa, clave))?
            {
                if anterior != huella {
                    return Err(Error::Conflicto(CLAVE_USADA));
                }
                if let Err(error) = original(db, contexto, id) {
                    return Err(match error {
                        Error::Estado(StatusCode::NOT_FOUND) => Error::Conflicto(CLAVE_USADA),
                        otro => otro,
                    });
                }
                return Ok((id, true));
            }
        }
        let (id, valor, origen, destino) = mover(db, contexto, datos, &huella, None)?;
        if let Some((cuenta_origen, cuenta_destino)) = datos.cuentas {
            asientos::publicar_traslado(
                db,
                contexto.empresa,
                contexto.actor,
                id,
                valor,
                (
                    (cuenta_origen, format!("Salida: {origen}")),
                    (cuenta_destino, format!("Entrada: {destino}")),
                ),
            )?;
        }
        Ok((id, false))
    })
}

pub(super) fn recibir(
    db: &mut Conexion,
    contexto: Contexto,
    id: u64,
    datos: &Value,
) -> Result<(), Error> {
    let estado = match datos["estado_recepcion"].as_str() {
        Some(estado @ ("conforme" | "con_novedades")) => estado,
        _ => {
            return Err(Error::Campo(
                "estado_recepcion",
                "Selecciona el estado de recepción.",
            ));
        }
    };
    let observacion = texto(datos, "observacion_recepcion", 250)?;
    if estado == "con_novedades" && observacion.is_none() {
        return Err(Error::Campo(
            "observacion_recepcion",
            "Describe las novedades de la recepción.",
        ));
    }
    transaccion_empresa(db, contexto.empresa, |db| {
        let (_, _, _, cantidad, _, destino, _, recepcion) = original(db, contexto, id)?;
        if destino != Some(contexto.sucursal) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        if recepcion || reversiones(db, contexto.empresa, id)? >= cantidad {
            return Err(Error::Conflicto(
                "El traslado ya fue recibido o revertido en su totalidad.",
            ));
        }
        let marca = marca(db);
        db.exec_drop(
            &format!(
                "UPDATE inv_operaciones SET estado_recepcion=?,observacion_recepcion=?,
            recibido_at={marca},id_receptor=? WHERE id_empresa=? AND id=?"
            ),
            (estado, observacion, contexto.actor, contexto.empresa, id),
        )?;
        Ok(())
    })
}

pub(super) fn reversiones(db: &mut Conexion, empresa: u64, id: u64) -> Result<u64, Error> {
    Ok(db.exec_first("SELECT COALESCE(SUM(cantidad),0) FROM inv_operaciones WHERE id_empresa=? AND id_traslado_original=?",
        (empresa, id))?.unwrap_or_default())
}

pub(super) fn revertir(
    db: &mut Conexion,
    contexto: Contexto,
    id: u64,
    retorno: Retorno<'_>,
) -> Result<(), Error> {
    transaccion_empresa(db, contexto.empresa, |db| {
        let (producto, origen, destino, total, costo, _, anterior, _) = original(db, contexto, id)?;
        if anterior.is_some() {
            return Err(Error::Estado(StatusCode::NOT_FOUND));
        }
        let sql = db.sql(
            "SELECT id_traslado_original,cantidad,motivo FROM inv_operaciones WHERE id_empresa=? AND clave_operacion=?",
            "SELECT id_traslado_original,cantidad,motivo FROM inv_operaciones WHERE id_empresa=? AND clave_operacion=CAST(? AS UUID)",
        );
        if let Some((traslado, cantidad, motivo)) =
            db.exec_first::<(Option<u64>, u64, String), _>(sql, (contexto.empresa, &retorno.clave))?
        {
            return if traslado == Some(id)
                && motivo == retorno.motivo
                && retorno.cantidad.is_none_or(|unidades| unidades == cantidad)
            {
                Ok(())
            } else {
                Err(Error::Conflicto(CLAVE_USADA))
            };
        }
        let devueltas = reversiones(db, contexto.empresa, id)?;
        let pendiente = total.saturating_sub(devueltas);
        let cantidad = retorno.cantidad.unwrap_or(pendiente);
        if cantidad == 0 || cantidad > pendiente {
            return Err(Error::Campo(
                "cantidad",
                "La cantidad debe ser positiva y no superar el saldo por revertir.",
            ));
        }
        let referencia = format!("Reversión de traslado {id}");
        let datos = Traslado {
            producto,
            origen: destino,
            destino: origen,
            cantidad,
            motivo: retorno.motivo,
            referencia: Some(&referencia),
            clave: Some(retorno.clave),
            cuentas: None,
        };
        let huella = datos.huella(Some((id, costo)));
        let (nuevo, _, _, _) = mover(db, contexto, &datos, &huella, Some((id, costo)))?;
        let importe = valor(devueltas + cantidad, costo) - valor(devueltas, costo);
        asientos::revertir_traslado(
            db,
            contexto.empresa,
            contexto.actor,
            (id, nuevo),
            (cantidad == total, importe),
            retorno.motivo,
        )?;
        if cantidad == pendiente {
            let guia: Option<u64> = db.exec_first(
                "SELECT id FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=?
                AND xml_firmado IS NULL AND (estado_sri IS NULL OR estado_sri='PENDIENTE_FIRMA') FOR UPDATE",
                (contexto.empresa, id),
            )?;
            if let Some(guia) = guia {
                let marca = marca(db);
                db.exec_drop(
                    &format!(
                        "UPDATE inv_guias_remision SET estado_sri='ANULADA_INTERNA',
                    updated_at={marca} WHERE id_empresa=? AND id=?"
                    ),
                    (contexto.empresa, guia),
                )?;
                super::guia_estado::registrar(db, contexto, id, super::guia_estado::ANULADO)?;
            }
        }
        Ok(())
    })
}

fn valor(cantidad: u64, costo: u64) -> u64 {
    ((u128::from(cantidad) * u128::from(costo) + 50_000) / 100_000) as u64
}

fn mover(
    db: &mut Conexion,
    contexto: Contexto,
    datos: &Traslado<'_>,
    huella: &str,
    retorno: Option<(u64, u64)>,
) -> Result<(u64, u64, String, String), Error> {
    let empresa = contexto.empresa;
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM inv_productos WHERE id_empresa=? AND id=? AND activo
        AND tipo_producto='producto' FOR UPDATE",
            (empresa, datos.producto),
        )?
        .is_none()
    {
        return Err(Error::Campo(
            "id_producto",
            "Selecciona un producto inventariable activo de tu empresa.",
        ));
    }
    let mut bodegas = [
        (datos.origen, "id_bodega"),
        (datos.destino, "id_bodega_destino"),
    ];
    bodegas.sort_unstable_by_key(|(id, _)| *id);
    let mut nombres = [String::new(), String::new()];
    for (bodega, campo) in bodegas {
        let (codigo, nombre, sucursal) = db.exec_first::<(String, String, Option<u64>), _>(
            "SELECT codigo,nombre,id_sucursal FROM inv_bodegas WHERE id_empresa=? AND id=? AND activo FOR UPDATE",
            (empresa, bodega),
        )?.ok_or(Error::Campo(campo, "Selecciona una bodega activa de tu empresa."))?;
        let es_origen = bodega == datos.origen;
        if es_origen && retorno.is_none() && sucursal != Some(contexto.sucursal) {
            return Err(Error::Campo(
                campo,
                "Selecciona una bodega de la sucursal actual.",
            ));
        }
        nombres[usize::from(!es_origen)] = format!("{codigo} · {nombre}");
    }
    let mut saldos = [(0, 0); 2];
    let sql = db.sql(
        "INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega) VALUES (?,?,?) ON DUPLICATE KEY UPDATE id=id",
        "INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega) VALUES (?,?,?) ON CONFLICT (id_empresa,id_producto,id_bodega) DO NOTHING",
    );
    for (bodega, _) in bodegas {
        let parametros = (empresa, datos.producto, bodega);
        db.exec_drop(sql, parametros)?;
        saldos[usize::from(bodega != datos.origen)] = db.exec_first(
            "SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=? FOR UPDATE",
            parametros,
        )?.ok_or(Error::Base)?;
    }
    let costo = retorno.map_or(saldos[0].1, |(_, costo)| costo);
    let cantidad = datos.cantidad as i64;
    let movimientos = [
        (
            datos.origen,
            -cantidad,
            saldos[0],
            saldo(saldos[0], -cantidad, costo, retorno.is_some())?,
        ),
        (
            datos.destino,
            cantidad,
            saldos[1],
            saldo(saldos[1], cantidad, costo, false)?,
        ),
    ];
    let marca = marca(db);
    let parametro_uuid = db.sql("?", "CAST(? AS UUID)");
    let id = insertar_id(db, &format!("INSERT INTO inv_operaciones (id_empresa,id_usuario,id_producto,id_bodega,id_bodega_destino,
        tipo,cantidad,costo_unitario,motivo,referencia,clave_operacion,huella,id_traslado_original,created_at)
        VALUES (?,?,?,?,?,'transferencia',?,?,?,?,{parametro_uuid},?,?,{marca})"),
        (empresa, contexto.actor, datos.producto, datos.origen, datos.destino, datos.cantidad, costo,
            datos.motivo, datos.referencia, datos.clave.as_deref(), huella, retorno.map(|(id, _)| id)))?;
    for (bodega, variacion, (anterior, _), (saldo, promedio)) in movimientos {
        db.exec_drop("UPDATE inv_existencias SET cantidad=?,costo_promedio=? WHERE id_empresa=? AND id_producto=? AND id_bodega=?",
            (saldo,promedio,empresa,datos.producto,bodega))?;
        db.exec_drop("INSERT INTO inv_kardex (id_empresa,id_operacion,id_producto,id_bodega,variacion,saldo_anterior,saldo,costo_unitario,costo_promedio)
            VALUES (?,?,?,?,?,?,?,?,?)", (empresa,id,datos.producto,bodega,variacion,anterior,saldo,costo,promedio))?;
    }
    let [origen, destino] = nombres;
    Ok((id, valor(datos.cantidad, costo), origen, destino))
}

fn saldo(
    (anterior, promedio): (u64, u64),
    variacion: i64,
    costo: u64,
    retirar_costo_original: bool,
) -> Result<(u64, u64), Error> {
    let saldo = anterior.checked_add_signed(variacion).ok_or(Error::Campo(
        "cantidad",
        "La existencia disponible es insuficiente.",
    ))?;
    if saldo > MAXIMO {
        return Err(Error::Campo(
            "cantidad",
            "El movimiento supera el máximo de existencia admitido.",
        ));
    }
    let promedio = if retirar_costo_original || variacion > 0 {
        let valor =
            i128::from(anterior) * i128::from(promedio) + i128::from(variacion) * i128::from(costo);
        if (saldo > 0 && valor < 0) || (saldo == 0 && valor.abs() >= 50_000) {
            return Err(Error::Campo(
                "cantidad",
                "El valor actual de destino no permite devolver al costo original sin dejar una diferencia contable.",
            ));
        }
        if saldo == 0 {
            0
        } else {
            ((valor + i128::from(saldo / 2)) / i128::from(saldo)) as u64
        }
    } else if saldo == 0 {
        0
    } else {
        promedio
    };
    Ok((saldo, promedio))
}
