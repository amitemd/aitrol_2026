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

pub(super) fn registrar_directo(db: &mut Conexion, contexto: Contexto, datos: &Value, ajuste: bool) -> Result<(u64, bool), Error> {
    let tipo = datos["tipo"].as_str().filter(|tipo| if ajuste { matches!(*tipo,"ajuste_entrada"|"ajuste_salida") } else { matches!(*tipo,"entrada"|"salida") })
        .ok_or(Error::Campo("tipo","Selecciona un tipo de movimiento válido."))?;
    let producto = obligatorio(datos,"id_producto")?;
    let bodega = obligatorio(datos,"id_bodega")?;
    let cantidad = cantidad(datos)?;
    let motivo = motivo(datos)?;
    let referencia = texto(datos,"referencia",120)?;
    let clave = clave(datos)?;
    let entrada = matches!(tipo,"entrada"|"ajuste_entrada");
    let precio = if entrada && !datos["costo_unitario"].is_null() && datos["costo_unitario"].as_str()!=Some("") {
        Some(numero(datos.get("costo_unitario"),4).filter(|n| *n<=1_000_000_000).ok_or(Error::Campo("costo_unitario","Ingresa un costo válido de hasta 100000 y cuatro decimales."))?)
    } else { None };
    if tipo=="entrada" && precio.is_none() {return Err(Error::Campo("costo_unitario","Indica el costo unitario de la entrada."));}
    let precio_huella=precio.map_or("null".to_owned(),|n|n.to_string());
    let huella=format!("{:x}",Sha256::digest(format!(r#"{{"tipo":"{tipo}","id_producto":{producto},"id_bodega":{bodega},"id_bodega_destino":null,"cantidad":{cantidad},"costo_unitario":{precio_huella},"motivo":{},"referencia":{}}}"#,asientos::php_json_texto(Some(motivo)),asientos::php_json_texto(referencia))));
    transaccion_empresa(db,contexto.empresa,|db|{
        let empresa=contexto.empresa;
        let entero_uuid=db.sql("?","CAST(? AS UUID)");
        if let Some(clave)=&clave {
            if let Some((id,previa,ambito))=db.exec_first::<(u64,String,Option<u64>),_>(format!("SELECT o.id,o.huella,b.id_sucursal FROM inv_operaciones o JOIN inv_bodegas b ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega WHERE o.id_empresa=? AND o.clave_operacion={entero_uuid}"),(empresa,clave))? {
                if previa!=huella || ambito!=Some(contexto.sucursal) {return Err(Error::Conflicto(CLAVE_USADA));}
                return Ok((id,true));
            }
        }
        if db.exec_first::<u64,_>("SELECT id FROM inv_productos WHERE id_empresa=? AND id=? AND activo AND tipo_producto='producto' FOR UPDATE",(empresa,producto))?.is_none() {
            return Err(Error::Campo("id_producto","Selecciona un producto inventariable activo de tu empresa."));
        }
        if db.exec_first::<u64,_>("SELECT id FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND id=? AND activo FOR UPDATE",(empresa,contexto.sucursal,bodega))?.is_none() {
            return Err(Error::Campo("id_bodega","Selecciona una bodega activa de la sucursal actual."));
        }
        let sql=db.sql("INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega) VALUES (?,?,?) ON DUPLICATE KEY UPDATE id=id","INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega) VALUES (?,?,?) ON CONFLICT (id_empresa,id_producto,id_bodega) DO NOTHING");
        db.exec_drop(sql,(empresa,producto,bodega))?;
        let anterior:(u64,u64)=db.exec_first("SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=? FOR UPDATE",(empresa,producto,bodega))?.ok_or(Error::Base)?;
        let costo=precio.unwrap_or(anterior.1);
        let variacion=if entrada {cantidad as i64}else{-(cantidad as i64)};
        let (nuevo,promedio)=saldo(anterior,variacion,costo,false)?;
        let importe=valor(cantidad,costo);
        if ajuste && importe==0 {return Err(Error::Campo("costo_unitario","El ajuste debe tener un valor de al menos USD 0,01."));}
        let marca=marca(db);
        let id=insertar_id(db,&format!("INSERT INTO inv_operaciones (id_empresa,id_usuario,id_producto,id_bodega,tipo,cantidad,costo_unitario,motivo,referencia,clave_operacion,huella,created_at) VALUES (?,?,?,?,?,?,?,?,?,{entero_uuid},?,{marca})"),(empresa,contexto.actor,producto,bodega,tipo,cantidad,costo,motivo,referencia,clave.as_deref(),huella))?;
        db.exec_drop("UPDATE inv_existencias SET cantidad=?,costo_promedio=? WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(nuevo,promedio,empresa,producto,bodega))?;
        db.exec_drop("INSERT INTO inv_kardex (id_empresa,id_operacion,id_producto,id_bodega,variacion,saldo_anterior,saldo,costo_unitario,costo_promedio) VALUES (?,?,?,?,?,?,?,?,?)",(empresa,id,producto,bodega,variacion,anterior.0,nuevo,costo,promedio))?;
        let fisico=super::wms::Movimiento{empresa,usuario:contexto.actor,producto,bodega,operacion:id,cantidad,anterior:anterior.0};
        if entrada{super::wms::entrada(db,fisico,None)}else{super::wms::salida(db,fisico,None)}.map_err(crate::modulos::comercial::compatibilidad_contable)?;
        if importe>0 {contabilizar_directo(db,contexto,id,producto,entrada,importe,motivo)?;}
        Ok((id,false))
    })
}

fn contabilizar_directo(db:&mut Conexion,contexto:Contexto,id:u64,producto:u64,entrada:bool,importe:u64,motivo:&str)->Result<(),Error>{
    use crate::modulos::comercial::{compra,compatibilidad_contable};
    let (fecha,_)=crate::modulos::panel::infraestructura::fecha(db)?;
    let texto=db.sql("CHAR","TEXT");
    let reglas:String=db.exec_first(format!("SELECT CAST(reglas AS {texto}) FROM co_integraciones WHERE id_empresa=? AND activa AND fecha_inicio<=? FOR UPDATE"),(contexto.empresa,&fecha))?.ok_or(Error::Campo("contabilidad","Activa la contabilización automática para la fecha del movimiento."))?;
    let reglas:Value=serde_json::from_str(&reglas).map_err(|_|Error::Base)?;
    let propias:Option<String>=db.exec_first::<(Option<String>,u64),_>(format!("SELECT CAST(CASE WHEN t.id IS NOT NULL THEN t.cuentas ELSE p.cuentas END AS {texto}),p.id FROM inv_productos p LEFT JOIN inv_categorias c ON c.id_empresa=p.id_empresa AND c.id=p.id_categoria LEFT JOIN inv_plantillas_contables t ON t.id_empresa=c.id_empresa AND t.id=c.id_plantilla_contable WHERE p.id_empresa=? AND p.id=?"),(contexto.empresa,producto))?.ok_or(Error::Base)?.0;
    let propias:Value=propias.map(|r|serde_json::from_str(&r)).transpose().map_err(|_|Error::Base)?.unwrap_or_else(||serde_json::json!({}));
    let cuenta=|clave:&str|compra::id_regla(&propias[clave]).or_else(||compra::id_regla(&reglas[clave])).ok_or(Error::CampoDetallado("contabilidad".into(),format!("Configura la cuenta contable de {clave}.")));
    let inventario=cuenta("inventario")?;
    let ajustes=cuenta("ajustes_inventario")?;
    let (debe,haber)=if entrada{(inventario,ajustes)}else{(ajustes,inventario)};
    compra::asiento_operativo(db,contexto.empresa,contexto.actor,id,&fecha,motivo,vec![(debe,importe,0),(haber,0,importe)],"inventario.movimiento",&[],None,false).map_err(compatibilidad_contable)?;
    Ok(())
}

pub(super) fn ajuste_wms(db:&mut Conexion,contexto:Contexto,bodega:u64,producto:u64,ubicacion:u64,traza:u64,variacion:i64,precio:Option<u64>,original:Option<u64>,referencia:&str,motivo:&str)->Result<(u64,u64,u64),Error>{
    use crate::modulos::comercial::{movimientos,compatibilidad_contable,revertir_asiento_vinculado};
    let empresa=contexto.empresa;
    movimientos::verificar_bodega(db,empresa,Some(contexto.sucursal),producto,bodega).map_err(compatibilidad_contable)?;
    let cantidad=variacion.unsigned_abs();let entrada=variacion>0;
    if cantidad==0||cantidad>MAXIMO{return Err(Error::Campo("cantidad","El ajuste físico debe ser positivo y estar dentro del límite admitido."));}
    let insertar=db.sql("INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega) VALUES (?,?,?) ON DUPLICATE KEY UPDATE id=id","INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega) VALUES (?,?,?) ON CONFLICT (id_empresa,id_producto,id_bodega) DO NOTHING");
    db.exec_drop(insertar,(empresa,producto,bodega))?;
    let anterior:(u64,u64)=db.exec_first("SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND id_bodega=? FOR UPDATE",(empresa,producto,bodega))?.ok_or(Error::Base)?;
    let costo=if original.is_some(){precio.ok_or(Error::Base)?}else if entrada&&anterior.1==0{precio.ok_or(Error::Campo("costo_unitario","Indica el costo unitario para valorar las unidades encontradas."))?}else{anterior.1};
    let (nuevo,promedio)=saldo(anterior,variacion,costo,original.is_some()&&!entrada)?;
    let importe=valor(cantidad,costo);
    if importe==0{return Err(Error::Campo("costo_unitario","La diferencia del conteo debe tener un valor de al menos USD 0,01."));}
    let tipo=if entrada{"ajuste_entrada"}else{"ajuste_salida"};
    let huella=format!("{:x}",Sha256::digest(serde_json::json!({"tipo":tipo,"id_producto":producto,"id_bodega":bodega,"cantidad":cantidad,"costo_unitario":costo,"id_ubicacion":ubicacion,"id_traza":traza,"motivo":motivo,"referencia":referencia,"id_movimiento_original":original}).to_string().as_bytes()));
    let marca=marca(db);
    let operacion=insertar_id(db,&format!("INSERT INTO inv_operaciones(id_empresa,id_usuario,id_producto,id_bodega,tipo,cantidad,costo_unitario,motivo,referencia,huella,created_at) VALUES (?,?,?,?,?,?,?,?,?,?,{marca})"),(empresa,contexto.actor,producto,bodega,tipo,cantidad,costo,motivo,referencia,huella))?;
    db.exec_drop("UPDATE inv_existencias SET cantidad=?,costo_promedio=? WHERE id_empresa=? AND id_producto=? AND id_bodega=?",(nuevo,promedio,empresa,producto,bodega))?;
    db.exec_drop("INSERT INTO inv_kardex(id_empresa,id_operacion,id_producto,id_bodega,variacion,saldo_anterior,saldo,costo_unitario,costo_promedio) VALUES (?,?,?,?,?,?,?,?,?)",(empresa,operacion,producto,bodega,variacion,anterior.0,nuevo,costo,promedio))?;
    let fisico=super::wms::Movimiento{empresa,usuario:contexto.actor,producto,bodega,operacion,cantidad,anterior:anterior.0};
    super::wms::ajuste_fisico(db,fisico,ubicacion,traza,entrada,original).map_err(compatibilidad_contable)?;
    if let Some(original)=original{
        let (hoy,_)=crate::modulos::panel::infraestructura::fecha(db)?;
        if !revertir_asiento_vinculado(db,empresa,contexto.actor,&hoy,original,motivo,("inventario.movimiento","inventario.movimiento"),operacion).map_err(compatibilidad_contable)?{return Err(Error::Conflicto("No se encontró el asiento de origen del ajuste."));}
    }else{contabilizar_directo(db,contexto,operacion,producto,entrada,importe,motivo)?;}
    let asiento=db.exec_first("SELECT id FROM co_asientos WHERE id_empresa=? AND origen='inventario.movimiento' AND id_origen=?",(empresa,operacion))?.ok_or(Error::Base)?;
    Ok((operacion,asiento,costo))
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
        let fisico=super::wms::Movimiento{empresa,usuario:contexto.actor,producto:datos.producto,bodega,operacion:id,cantidad:datos.cantidad,anterior};
        if variacion<0{super::wms::salida(db,fisico,retorno.map(|(id,_)|id))}else{super::wms::entrada(db,fisico,Some(id))}.map_err(crate::modulos::comercial::compatibilidad_contable)?;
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
