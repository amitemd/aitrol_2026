use std::collections::BTreeMap;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::super::datos as ordenes;
use crate::{
    modulos::{
        comercial::{
            anulacion, compra,
            dominio::Ambito,
            importaciones_compra_datos::costo_unitario,
            movimientos::{self, Movimiento},
            recepcion::compatibilidad,
        },
        configuracion::{
            administracion::{Error, entero, opcional},
            importaciones::uuid_valido,
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::{existe, fecha},
    },
    persistencia::{Conexion, Consulta},
};

const ORIGEN: &str = "fabricacion.parcial";
const REVERSA: &str = "fabricacion.parcial.reversion";
const MAX_CANTIDAD: u64 = 1_000_000_000;
const MAX_IMPORTE: u64 = 9_000_000_000_000;
type Lote = (
    u64,
    String,
    String,
    Option<String>,
    u64,
    u64,
    u64,
    Option<String>,
    Option<u64>,
    Option<u64>,
    Option<u64>,
    Option<u64>,
);
type Material = (u64, String, u64, u64, u64, u64, u64, u64, Option<u64>);

pub(in crate::modulos::comercial::fabricacion) struct Resumen {
    pub lotes: Vec<Lote>,
    pub materiales: Vec<Material>,
    pub saldo: u64,
    pub producida: u64,
    pub costo_terminado: u64,
    pub merma: u64,
    pub materiales_capitalizados: u64,
    pub conversion: u64,
}

impl Resumen {
    pub fn json(&self) -> Value {
        json!({"lotes":self.lotes,"materiales":self.materiales,"saldo_proceso":self.saldo,
            "cantidad_producida":self.producida,"costo_terminado":self.costo_terminado,
            "merma_extraordinaria":self.merma,"materiales_capitalizados":self.materiales_capitalizados,
            "costos_conversion":self.conversion})
    }
}

struct Totales {
    saldo: u64,
    producida: u64,
    costo_terminado: u64,
    merma: u64,
    consumo: u64,
    conversion: u64,
}

fn totales(db: &mut Conexion, a: &Ambito, orden: u64) -> Result<Totales, Error> {
    let (consumo, conversion, costo_terminado, producida, merma): (u64, u64, u64, u64, u64) = db
        .exec_first(
            "SELECT COALESCE(SUM(CASE WHEN tipo='consumo' THEN importe ELSE 0 END),0),
         COALESCE(SUM(CASE WHEN tipo='conversion' THEN importe ELSE 0 END),0),
         COALESCE(SUM(CASE WHEN tipo='produccion' THEN importe ELSE 0 END),0),
         COALESCE(SUM(cantidad),0),COALESCE(SUM(costo_merma),0)
         FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_orden=? AND revertido_at IS NULL",
            (a.empresa, orden),
        )?
        .ok_or(Error::Base)?;
    let saldo = consumo
        .checked_add(conversion)
        .and_then(|t| t.checked_sub(costo_terminado))
        .ok_or(Error::Conflicto(
            "El costo aplicado supera el costo en producción en proceso.",
        ))?;
    Ok(Totales {
        saldo,
        producida,
        costo_terminado,
        merma,
        consumo,
        conversion,
    })
}

pub(in crate::modulos::comercial::fabricacion) fn resumen(
    db: &mut Conexion,
    a: &Ambito,
    orden: u64,
) -> Result<Resumen, Error> {
    let texto = db.sql("CHAR", "TEXT");
    let lotes=db.exec(format!("SELECT id,tipo,CAST(fecha AS {texto}),motivo,cantidad,importe,costo_merma,clase_conversion,
        id_asiento,id_asiento_reversa,id_fuente_asiento,id_operacion
        FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_orden=? ORDER BY id DESC"),(a.empresa,orden))?;
    let materiales=db.exec("SELECT m.id_lote,CONCAT(p.codigo,' · ',p.nombre),m.cantidad,m.merma,m.merma_normal,m.costo,m.costo_merma,m.id_operacion,m.id_operacion_reversa
        FROM inv_fabricacion_lote_materiales m JOIN inv_productos p ON p.id_empresa=m.id_empresa AND p.id=m.id_producto
        WHERE m.id_empresa=? AND m.id_orden=? ORDER BY m.id DESC",(a.empresa,orden))?;
    let t = totales(db, a, orden)?;
    Ok(Resumen {
        lotes,
        materiales,
        saldo: t.saldo,
        producida: t.producida,
        costo_terminado: t.costo_terminado,
        merma: t.merma,
        materiales_capitalizados: t.consumo,
        conversion: t.conversion,
    })
}

pub(in crate::modulos::comercial::fabricacion) fn existe_historial(
    db: &mut Conexion,
    a: &Ambito,
    orden: u64,
) -> Result<bool, Error> {
    Ok(db
        .exec_first::<u64, _>(
            "SELECT id FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_orden=? LIMIT 1",
            (a.empresa, orden),
        )?
        .is_some())
}

pub(in crate::modulos::comercial::fabricacion) fn existen_activos(
    db: &mut Conexion,
    a: &Ambito,
    orden: u64,
) -> Result<bool, Error> {
    Ok(db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_orden=? AND revertido_at IS NULL LIMIT 1",(a.empresa,orden))?.is_some())
}

pub(in crate::modulos) fn fuente_asignada(
    db: &mut Conexion,
    empresa: u64,
    asiento: u64,
) -> mysql::Result<bool> {
    if !existe(db, "inv_fabricacion_lotes", None)? {
        return Ok(false);
    }
    Ok(db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_fuente_asiento=? AND revertido_at IS NULL LIMIT 1",(empresa,asiento))?.is_some())
}

fn numero(v: &Value, campo: &'static str, escala: u32, max: u64) -> Result<u64, Error> {
    compra::numero(Some(v), escala)
        .filter(|n| *n <= max)
        .ok_or(Error::Campo(campo, "Indica un valor válido."))
}

fn cantidad(v: &Value, campo: &'static str) -> Result<u64, Error> {
    numero(v, campo, 3, MAX_CANTIDAD).and_then(|n| {
        if n > 0 {
            Ok(n)
        } else {
            Err(Error::Campo(campo, "La cantidad debe ser positiva."))
        }
    })
}

fn importe(v: &Value) -> Result<u64, Error> {
    numero(v, "importe", 2, MAX_IMPORTE).and_then(|n| {
        if n > 0 {
            Ok(n)
        } else {
            Err(Error::Campo("importe", "Indica un costo positivo."))
        }
    })
}

fn id_opcional(v: &Value, campo: &'static str) -> Result<Option<u64>, Error> {
    if v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()) {
        return Ok(None);
    }
    entero(v)
        .filter(|id| *id > 0 && *id <= i64::MAX as u64)
        .map(Some)
        .ok_or(Error::Campo(campo, "Selecciona una opción válida."))
}

type Consumos = BTreeMap<u64, (u64, u64)>;

enum Solicitud {
    Consumo {
        lineas: Consumos,
        cuenta_merma: Option<u64>,
    },
    Conversion {
        clase: String,
        fuente: u64,
        importe: u64,
        operacion: Option<u64>,
    },
    Produccion {
        cantidad: u64,
        importe: u64,
    },
}

impl Solicitud {
    fn leer(accion: &str, d: &Value) -> Result<Self, Error> {
        match accion {
            "consumir" => {
                let cantidades = d["cantidad_real"].as_object().ok_or(Error::Campo(
                    "consumos",
                    "Indica las cantidades consumidas.",
                ))?;
                let mermas = d["merma_real"].as_object().ok_or(Error::Campo(
                    "merma_real",
                    "Indica la merma de los materiales.",
                ))?;
                if cantidades.is_empty()
                    || cantidades.len() > 50
                    || cantidades.len() != mermas.len()
                {
                    return Err(Error::Campo(
                        "consumos",
                        "Revisa los materiales y cantidades.",
                    ));
                }
                let mut lineas = Consumos::new();
                let valor = |v: &Value, campo| {
                    if v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()) {
                        Ok(0)
                    } else {
                        numero(v, campo, 3, MAX_CANTIDAD)
                    }
                };
                for (id, c) in cantidades {
                    let id_linea = id
                        .parse::<u64>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or(Error::Campo("consumos", "Material inválido."))?;
                    let cantidad = valor(c, "cantidad_real")?;
                    let merma = valor(
                        mermas.get(id).ok_or(Error::Campo(
                            "merma_real",
                            "Completa la merma del material.",
                        ))?,
                        "merma_real",
                    )?;
                    if cantidad + merma > MAX_CANTIDAD {
                        return Err(Error::Campo(
                            "consumos",
                            "La suma de consumo y merma excede el límite.",
                        ));
                    }
                    if cantidad + merma > 0 {
                        lineas.insert(id_linea, (cantidad, merma));
                    }
                }
                if lineas.is_empty() {
                    return Err(Error::Campo(
                        "consumos",
                        "Indica al menos una cantidad o merma positiva.",
                    ));
                }
                Ok(Self::Consumo {
                    lineas,
                    cuenta_merma: id_opcional(&d["id_cuenta_merma"], "id_cuenta_merma")?,
                })
            }
            "convertir" => {
                let clase = d["clase_conversion"]
                    .as_str()
                    .filter(|c| matches!(*c, "mano_obra" | "indirectos"))
                    .ok_or(Error::Campo(
                        "clase_conversion",
                        "Selecciona mano de obra o costos indirectos.",
                    ))?;
                let fuente =
                    id_opcional(&d["id_fuente_linea"], "id_fuente_linea")?.ok_or(Error::Campo(
                        "id_fuente_linea",
                        "Selecciona la partida de costo registrada.",
                    ))?;
                Ok(Self::Conversion {
                    clase: clase.into(),
                    fuente,
                    importe: importe(&d["importe"])?,
                    operacion: id_opcional(&d["id_operacion_ruta"], "id_operacion_ruta")?,
                })
            }
            "producir" => Ok(Self::Produccion {
                cantidad: cantidad(&d["cantidad"], "cantidad")?,
                importe: importe(&d["importe"])?,
            }),
            _ => Err(ordenes::NO_ENCONTRADO),
        }
    }
    fn tipo(&self) -> &'static str {
        match self {
            Self::Consumo { .. } => "consumo",
            Self::Conversion { .. } => "conversion",
            Self::Produccion { .. } => "produccion",
        }
    }
    fn huella(&self, orden: u64, motivo: Option<&str>) -> String {
        let datos = match self {
            Self::Consumo {
                lineas,
                cuenta_merma,
            } => json!([lineas, cuenta_merma]),
            Self::Conversion {
                clase,
                fuente,
                importe,
                operacion,
            } => json!([clase, fuente, importe, operacion]),
            Self::Produccion { cantidad, importe } => json!([cantidad, importe]),
        };
        format!(
            "{:x}",
            Sha256::digest(
                json!([orden, self.tipo(), datos, motivo])
                    .to_string()
                    .as_bytes()
            )
        )
    }
}

fn comprobar_orden(a: &Ambito, o: &ordenes::Orden, anio: u16) -> Result<(), Error> {
    if o.estado != "planificada" {
        return Err(Error::Conflicto(
            "La orden ya no admite movimientos parciales.",
        ));
    }
    if a.periodo != anio {
        return Err(Error::Campo(
            "fecha",
            "Selecciona el período contable actual.",
        ));
    }
    Ok(())
}

pub(super) fn registrar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    orden: u64,
    accion: &str,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let solicitud = Solicitud::leer(accion, d)?;
    let motivo = opcional(&d["motivo"], "motivo", 250)?;
    let clave = opcional(&d["clave_operacion"], "clave_operacion", 36)?
        .filter(|c| uuid_valido(c))
        .ok_or(Error::Campo(
            "clave_operacion",
            "Abre nuevamente el formulario.",
        ))?;
    let huella = solicitud.huella(orden, motivo);
    transaccion_empresa(db, a.empresa, |db| {
        let o = ordenes::orden(db, a, orden, true)?;
        if let Some((id,anterior,h))=db.exec_first::<(u64,u64,String),_>("SELECT id,id_orden,huella FROM inv_fabricacion_lotes WHERE id_empresa=? AND clave_operacion=?",(a.empresa,clave))?{
            return if anterior==orden&&h==huella{Ok((id,false))}else{Err(Error::Conflicto("La referencia ya corresponde a otro movimiento."))};
        }
        let (hoy, anio) = fecha(db)?;
        comprobar_orden(a, &o, anio)?;
        ordenes::cuenta_activa(db, a.empresa, o.cuenta_proceso)?;
        let marca = marca(db);
        let lote = insertar_id(
            db,
            &format!(
                "INSERT INTO inv_fabricacion_lotes(id_empresa,id_orden,tipo,clave_operacion,huella,fecha,motivo,id_usuario,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,{marca},{marca})"
            ),
            (
                a.empresa,
                orden,
                solicitud.tipo(),
                clave,
                &huella,
                &hoy,
                motivo,
                usuario,
            ),
        )?;
        match solicitud {
            Solicitud::Consumo {
                lineas,
                cuenta_merma,
            } => consumir(db, a, usuario, &o, lote, &hoy, &lineas, cuenta_merma)?,
            Solicitud::Conversion {
                clase,
                fuente,
                importe,
                operacion,
            } => convertir(
                db, a, usuario, &o, lote, &hoy, &clase, fuente, importe, operacion,
            )?,
            Solicitud::Produccion { cantidad, importe } => {
                producir(db, a, usuario, &o, lote, &hoy, cantidad, importe)?
            }
        }
        refrescar(db, a, orden)?;
        Ok((lote, true))
    })
}

fn consumir(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    o: &ordenes::Orden,
    lote: u64,
    hoy: &str,
    reales: &Consumos,
    cuenta_merma: Option<u64>,
) -> Result<(), Error> {
    let reglas = compra::reglas_contables(db, a.empresa, hoy).map_err(compatibilidad)?;
    let lineas = ordenes::consumos(db, a, o.id)?;
    let mut creditos = BTreeMap::<u64, u64>::new();
    let mut costo_proceso = 0u64;
    let mut costo_merma = 0u64;
    let referencia = format!("{ORIGEN}/{lote}");
    let motivo = format!("Consumo parcial OF-{:06}", o.id);
    for (linea_id, (cantidad, merma)) in reales {
        let linea = lineas
            .iter()
            .find(|l| l.0 == *linea_id)
            .ok_or(Error::Campo(
                "consumos",
                "Selecciona materiales de la orden.",
            ))?;
        let producto = linea.1;
        movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), producto, o.bodega)
            .map_err(compatibilidad)?;
        let cuenta = ordenes::cuenta_inventario(db, a.empresa, producto, &reglas)?;
        if cuenta == o.cuenta_proceso {
            return Err(Error::Campo(
                "contabilidad",
                "El material debe tener una cuenta distinta de producción en proceso.",
            ));
        }
        let (neto_anterior,merma_normal_anterior):(u64,u64)=db.exec_first(
            "SELECT COALESCE(SUM(m.cantidad),0),COALESCE(SUM(m.merma_normal),0) FROM inv_fabricacion_lote_materiales m
             JOIN inv_fabricacion_lotes l ON l.id_empresa=m.id_empresa AND l.id=m.id_lote
             WHERE m.id_empresa=? AND m.id_orden=? AND m.id_producto=? AND l.revertido_at IS NULL",(a.empresa,o.id,producto))?.ok_or(Error::Base)?;
        let neto = neto_anterior.checked_add(*cantidad).ok_or(Error::Base)?;
        let permitida = (u128::from(neto) * u128::from(linea.9))
            .div_ceil(10_000)
            .min(u128::from(linea.4)) as u64;
        let normal = (*merma).min(permitida.saturating_sub(merma_normal_anterior));
        let (operacion, costo) = movimientos::salida(
            db,
            Movimiento {
                empresa: a.empresa,
                usuario,
                producto,
                bodega: o.bodega,
                cantidad: cantidad + merma,
                motivo: &motivo,
                referencia: &referencia,
            },
        )
        .map_err(compatibilidad)?;
        let unitario: u64 = db
            .exec_first(
                "SELECT costo_unitario FROM inv_operaciones WHERE id_empresa=? AND id=?",
                (a.empresa, operacion),
            )?
            .ok_or(Error::Base)?;
        let extraordinaria = movimientos::valor(merma - normal, unitario);
        costo_proceso = costo_proceso
            .checked_add(costo.checked_sub(extraordinaria).ok_or(Error::Base)?)
            .filter(|n| *n <= MAX_IMPORTE)
            .ok_or(Error::Campo(
                "importe",
                "El costo de materiales excede el límite.",
            ))?;
        costo_merma = costo_merma
            .checked_add(extraordinaria)
            .filter(|n| *n <= MAX_IMPORTE)
            .ok_or(Error::Campo(
                "importe",
                "El costo de merma excede el límite.",
            ))?;
        let credito = creditos.entry(cuenta).or_default();
        *credito = credito.checked_add(costo).ok_or(Error::Base)?;
        db.exec_drop("INSERT INTO inv_fabricacion_lote_materiales(id_empresa,id_orden,id_lote,id_producto,cantidad,merma,merma_normal,costo,costo_merma,costo_unitario,id_operacion) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
            (a.empresa,o.id,lote,producto,cantidad,merma,normal,costo,extraordinaria,unitario,operacion))?;
    }
    if costo_proceso == 0 && costo_merma == 0 {
        return Err(Error::Campo(
            "contabilidad",
            "El consumo no tiene valoración. Registra el costo de los materiales antes de contabilizarlo.",
        ));
    }
    let mut partidas = vec![(o.cuenta_proceso, costo_proceso, 0)];
    let cuenta_merma = if costo_merma > 0 {
        let cuenta = cuenta_merma.ok_or(Error::Campo(
            "id_cuenta_merma",
            "Selecciona una cuenta para la merma extraordinaria.",
        ))?;
        if db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar AND clase='gasto' AND NOT efectivo",(a.empresa,cuenta))?.is_none(){return Err(Error::Campo("id_cuenta_merma","Selecciona una cuenta auxiliar de gasto activa."));}
        partidas.push((cuenta, costo_merma, 0));
        Some(cuenta)
    } else {
        None
    };
    partidas.extend(
        creditos
            .into_iter()
            .map(|(cuenta, costo)| (cuenta, 0, costo)),
    );
    let acumulado = totales(db, a, o.id)?;
    if acumulado
        .saldo
        .checked_add(costo_proceso)
        .is_none_or(|n| n > MAX_IMPORTE)
        || acumulado
            .merma
            .checked_add(costo_merma)
            .is_none_or(|n| n > MAX_IMPORTE)
    {
        return Err(Error::Campo(
            "importe",
            "El saldo de producción en proceso o la merma excede el límite.",
        ));
    }
    let asiento = compra::publicar_asiento_con_origen(
        db, a.empresa, usuario, lote, hoy, &motivo, partidas, ORIGEN,
    )
    .map_err(compatibilidad)?;
    db.exec_drop("UPDATE inv_fabricacion_lotes SET importe=?,costo_merma=?,id_cuenta_merma=?,id_asiento=? WHERE id_empresa=? AND id=?",
        (costo_proceso,costo_merma,cuenta_merma,asiento,a.empresa,lote))?;
    Ok(())
}

fn convertir(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    o: &ordenes::Orden,
    lote: u64,
    hoy: &str,
    clase: &str,
    fuente: u64,
    importe: u64,
    operacion: Option<u64>,
) -> Result<(), Error> {
    if let Some(op) = operacion {
        if db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_ruta_orden WHERE id_empresa=? AND id_orden=? AND id=? AND estado<>'pendiente'",(a.empresa,o.id,op))?.is_none(){
            return Err(Error::Campo("id_operacion_ruta","Selecciona una operación iniciada de esta orden."));
        }
    }
    let (asiento_fuente,cuenta,debe,haber,centro):(u64,u64,u64,u64,Option<u64>)=db.exec_first(
        "SELECT l.id_asiento,l.id_cuenta,l.debe,l.haber,l.id_centro_costo FROM co_lineas l
         JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento
         JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta
         WHERE l.id_empresa=? AND l.id=? AND a.fecha<=? AND a.id_reversa_de IS NULL
           AND (a.origen IS NULL OR (a.origen NOT LIKE 'fabricacion.%' AND a.origen NOT LIKE 'proyectos.costo%'))
           AND c.clase='gasto' AND c.activo AND c.auxiliar AND NOT c.efectivo AND l.debe>l.haber
           AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id) FOR UPDATE",
        (a.empresa,fuente,hoy))?.ok_or(Error::Campo("id_fuente_linea","Selecciona una partida de gasto vigente y contabilizada."))?;
    let asignado:u64=db.exec_first("SELECT COALESCE(SUM(importe),0) FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_fuente_linea=? AND revertido_at IS NULL",(a.empresa,fuente))?.unwrap_or_default();
    let asignado=asignado.checked_add(crate::modulos::proyectos::costos::asignado(db,a.empresa,fuente)?).ok_or(Error::Base)?;
    if importe > debe.saturating_sub(haber).saturating_sub(asignado) {
        return Err(Error::Campo(
            "importe",
            "El valor excede el saldo disponible de esta partida de costo.",
        ));
    }
    if totales(db, a, o.id)?
        .saldo
        .checked_add(importe)
        .is_none_or(|n| n > MAX_IMPORTE)
    {
        return Err(Error::Campo(
            "importe",
            "El saldo de producción en proceso excede el límite.",
        ));
    }
    let concepto = format!(
        "{} OF-{:06}",
        if clase == "mano_obra" {
            "Asignación de mano de obra"
        } else {
            "Asignación de costos indirectos"
        },
        o.id
    );
    let asiento = compra::publicar_asiento_con_origen(
        db,
        a.empresa,
        usuario,
        lote,
        hoy,
        &concepto,
        vec![(o.cuenta_proceso, importe, 0), (cuenta, 0, importe)],
        ORIGEN,
    )
    .map_err(compatibilidad)?;
    if let Some(centro) = centro {
        db.exec_drop(
            "UPDATE co_lineas SET id_centro_costo=? WHERE id_empresa=? AND id_asiento=?",
            (centro, a.empresa, asiento),
        )?;
    }
    db.exec_drop("UPDATE inv_fabricacion_lotes SET importe=?,clase_conversion=?,id_fuente_asiento=?,id_fuente_linea=?,id_operacion_ruta=?,id_asiento=? WHERE id_empresa=? AND id=?",
        (importe,clase,asiento_fuente,fuente,operacion,asiento,a.empresa,lote))?;
    Ok(())
}

fn producir(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    o: &ordenes::Orden,
    lote: u64,
    hoy: &str,
    cantidad: u64,
    importe: u64,
) -> Result<(), Error> {
    let t = totales(db, a, o.id)?;
    if t.producida
        .checked_add(cantidad)
        .is_none_or(|n| n > o.cantidad)
    {
        return Err(Error::Campo(
            "cantidad",
            "La producción acumulada supera la cantidad planificada.",
        ));
    }
    if importe > t.saldo {
        return Err(Error::Campo(
            "importe",
            "El costo aplicado supera el saldo de producción en proceso.",
        ));
    }
    if t.costo_terminado
        .checked_add(importe)
        .is_none_or(|n| n > MAX_IMPORTE)
    {
        return Err(Error::Campo(
            "importe",
            "El costo de productos terminados excede el límite.",
        ));
    }
    if let Some(estado)=db.exec_first::<String,_>("SELECT estado FROM inv_fabricacion_ruta_orden WHERE id_empresa=? AND id_orden=? ORDER BY secuencia DESC LIMIT 1",(a.empresa,o.id))?{
        if estado=="pendiente"{return Err(Error::Conflicto("Inicia la última operación antes de registrar productos terminados."));}
    }
    let (calidad,resultado,aceptada):(u64,String,u64)=db.exec_first("SELECT id,resultado,cantidad_aceptada FROM inv_fabricacion_calidad WHERE id_empresa=? AND id_orden=? ORDER BY id DESC LIMIT 1",(a.empresa,o.id))?
        .ok_or(Error::Conflicto("Registra una inspección de calidad antes de ingresar el producto terminado."))?;
    if resultado != "aprobada" || t.producida + cantidad > aceptada {
        return Err(Error::Campo(
            "cantidad",
            "La producción acumulada supera las unidades aprobadas por calidad.",
        ));
    }
    let reglas = compra::reglas_contables(db, a.empresa, hoy).map_err(compatibilidad)?;
    movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), o.producto, o.destino)
        .map_err(compatibilidad)?;
    let inventario = ordenes::cuenta_inventario(db, a.empresa, o.producto, &reglas)?;
    if inventario == o.cuenta_proceso {
        return Err(Error::Campo(
            "contabilidad",
            "El producto terminado debe tener una cuenta de inventario distinta de producción en proceso.",
        ));
    }
    let unitario = costo_unitario(cantidad, importe)?;
    let ignorar = db.sql(
        "ON DUPLICATE KEY UPDATE id=id",
        "ON CONFLICT (id_empresa,id_producto,id_bodega) DO NOTHING",
    );
    db.exec_drop(&format!("INSERT INTO inv_existencias(id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (?,?,?,0,0) {ignorar}"),(a.empresa,o.producto,o.destino))?;
    let referencia = format!("{ORIGEN}/{lote}");
    let motivo = format!("Producción parcial OF-{:06}", o.id);
    let entrada = movimientos::reponer(
        db,
        Movimiento {
            empresa: a.empresa,
            usuario,
            producto: o.producto,
            bodega: o.destino,
            cantidad,
            motivo: &motivo,
            referencia: &referencia,
        },
        unitario,
    )
    .map_err(compatibilidad)?;
    let asiento = compra::publicar_asiento_con_origen(
        db,
        a.empresa,
        usuario,
        lote,
        hoy,
        &motivo,
        vec![(inventario, importe, 0), (o.cuenta_proceso, 0, importe)],
        ORIGEN,
    )
    .map_err(compatibilidad)?;
    db.exec_drop("UPDATE inv_fabricacion_lotes SET cantidad=?,importe=?,costo_unitario=?,id_calidad=?,id_operacion=?,id_asiento=? WHERE id_empresa=? AND id=?",
        (cantidad,importe,unitario,calidad,entrada,asiento,a.empresa,lote))?;
    Ok(())
}

fn refrescar(db: &mut Conexion, a: &Ambito, orden: u64) -> Result<(), Error> {
    let materiales: Vec<u64> = db.exec(
        "SELECT id_producto FROM inv_fabricacion_consumos WHERE id_empresa=? AND id_orden=?",
        (a.empresa, orden),
    )?;
    for producto in materiales {
        let (cantidad,merma,costo,costo_merma):(Option<u64>,Option<u64>,Option<u64>,Option<u64>)=db.exec_first(
            "SELECT SUM(m.cantidad),SUM(m.merma),SUM(m.costo),SUM(m.costo_merma) FROM inv_fabricacion_lote_materiales m JOIN inv_fabricacion_lotes l ON l.id_empresa=m.id_empresa AND l.id=m.id_lote WHERE m.id_empresa=? AND m.id_orden=? AND m.id_producto=? AND l.revertido_at IS NULL",
            (a.empresa,orden,producto))?.ok_or(Error::Base)?;
        db.exec_drop("UPDATE inv_fabricacion_consumos SET cantidad_real=?,merma_real=?,costo_total=?,costo_merma=? WHERE id_empresa=? AND id_orden=? AND id_producto=?",
            (cantidad,merma,costo,costo_merma,a.empresa,orden,producto))?;
    }
    let t = totales(db, a, orden)?;
    let unitario = (t.producida > 0).then(|| {
        ((u128::from(t.costo_terminado) * 100_000 + u128::from(t.producida / 2))
            / u128::from(t.producida)) as u64
    });
    let marca = marca(db);
    db.exec_drop(&format!("UPDATE inv_fabricacion_ordenes SET cantidad_producida=?,costo_total=?,costo_merma=?,costo_unitario=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),
        (t.producida,t.costo_terminado,t.merma,unitario,a.empresa,a.sucursal,orden))?;
    Ok(())
}

pub(super) fn cerrar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    orden: u64,
    d: &Value,
) -> Result<(), Error> {
    let motivo = opcional(&d["motivo"], "motivo", 250)?.ok_or(Error::Campo(
        "motivo",
        "Indica el motivo o referencia del cierre de producción.",
    ))?;
    transaccion_empresa(db, a.empresa, |db| {
        let o = ordenes::orden(db, a, orden, true)?;
        if !existe_historial(db, a, orden)? {
            return Err(Error::Conflicto(
                "Registra los movimientos de producción antes de cerrar la orden.",
            ));
        }
        if o.estado == "completada" {
            return Ok(());
        }
        let (hoy, anio) = fecha(db)?;
        comprobar_orden(a, &o, anio)?;
        let t = totales(db, a, orden)?;
        if t.producida == 0 || t.saldo != 0 {
            return Err(Error::Conflicto(
                "Registra productos terminados y aplica todo el costo de producción en proceso antes de cerrar.",
            ));
        }
        if db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_ruta_orden WHERE id_empresa=? AND id_orden=? AND estado<>'completada' LIMIT 1",(a.empresa,orden))?.is_some(){
            return Err(Error::Conflicto("Completa las operaciones de fabricación antes de cerrar."));
        }
        let (resultado,aceptada):(String,u64)=db.exec_first("SELECT resultado,cantidad_aceptada FROM inv_fabricacion_calidad WHERE id_empresa=? AND id_orden=? ORDER BY id DESC LIMIT 1",(a.empresa,orden))?.ok_or(Error::Conflicto("Registra la inspección de calidad."))?;
        if resultado != "aprobada" || aceptada < t.producida {
            return Err(Error::Conflicto(
                "La inspección vigente debe aprobar la cantidad producida.",
            ));
        }
        refrescar(db, a, orden)?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_fabricacion_ordenes SET estado='completada',fecha_cierre=?,motivo_cierre=?,cerrado_por=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),
            (hoy,motivo,usuario,a.empresa,a.sucursal,orden))?;
        Ok(())
    })
}

fn revertir_interno(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    o: &ordenes::Orden,
    lote: u64,
    hoy: &str,
    motivo: &str,
    salida_global: Option<u64>,
) -> Result<(), Error> {
    let (tipo,cantidad,importe,entrada,revertido):(String,u64,u64,Option<u64>,bool)=db.exec_first(
        "SELECT tipo,cantidad,importe,id_operacion,revertido_at IS NOT NULL FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_orden=? AND id=? FOR UPDATE",
        (a.empresa,o.id,lote))?.ok_or(ordenes::NO_ENCONTRADO)?;
    if revertido {
        return Ok(());
    }
    let referencia = format!("{REVERSA}/{lote}");
    let concepto = format!("Reversión de movimiento de fabricación OF-{:06}", o.id);
    let mut salida = None;
    match tipo.as_str() {
        "consumo" => {
            let materiales:Vec<(u64,u64,u64,u64,u64,u64,u64)>=db.exec("SELECT id,id_producto,cantidad,merma,costo_unitario,costo,id_operacion FROM inv_fabricacion_lote_materiales WHERE id_empresa=? AND id_orden=? AND id_lote=? ORDER BY id_producto",(a.empresa,o.id,lote))?;
            for (id, producto, cantidad, merma, unitario, costo, original) in materiales {
                if movimientos::valor(cantidad + merma, unitario) != costo {
                    return Err(Error::Base);
                }
                movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), producto, o.bodega)
                    .map_err(compatibilidad)?;
                let entrada = movimientos::reponer_original(
                    db,
                    Movimiento {
                        empresa: a.empresa,
                        usuario,
                        producto,
                        bodega: o.bodega,
                        cantidad: cantidad + merma,
                        motivo: &concepto,
                        referencia: &referencia,
                    },
                    unitario,
                    Some(original),
                )
                .map_err(compatibilidad)?;
                db.exec_drop("UPDATE inv_fabricacion_lote_materiales SET id_operacion_reversa=? WHERE id_empresa=? AND id=?",(entrada,a.empresa,id))?;
            }
        }
        "conversion" => {}
        "produccion" => {
            entrada.ok_or(Error::Base)?;
            salida = if let Some(salida) = salida_global {
                Some(salida)
            } else {
                movimientos::verificar_bodega(
                    db,
                    a.empresa,
                    Some(a.sucursal),
                    o.producto,
                    o.destino,
                )
                .map_err(compatibilidad)?;
                let (salida, valor) = movimientos::salida_original(
                    db,
                    Movimiento {
                        empresa: a.empresa,
                        usuario,
                        producto: o.producto,
                        bodega: o.destino,
                        cantidad,
                        motivo: &concepto,
                        referencia: &referencia,
                    },
                    entrada.ok_or(Error::Base)?,
                )
                .map_err(compatibilidad)?;
                if valor != importe {
                    return Err(Error::Conflicto(
                        "La valoración del producto terminado cambió. Revisa el kardex antes de revertir el movimiento.",
                    ));
                }
                Some(salida)
            };
        }
        _ => return Err(Error::Base),
    }
    if !anulacion::revertir_asiento_vinculado(
        db,
        a.empresa,
        usuario,
        hoy,
        lote,
        &concepto,
        (ORIGEN, REVERSA),
        lote,
    )
    .map_err(compatibilidad)?
    {
        return Err(Error::Conflicto(
            "No se encontró el asiento del movimiento.",
        ));
    }
    let asiento: u64 = db
        .exec_first(
            "SELECT id FROM co_asientos WHERE id_empresa=? AND origen=? AND id_origen=?",
            (a.empresa, REVERSA, lote),
        )?
        .ok_or(Error::Base)?;
    let marca = marca(db);
    db.exec_drop(&format!("UPDATE inv_fabricacion_lotes SET id_asiento_reversa=?,id_operacion_reversa=?,revertido_por=?,motivo_reversion=?,revertido_at={marca},updated_at={marca} WHERE id_empresa=? AND id=?"),
        (asiento,salida,usuario,motivo,a.empresa,lote))?;
    Ok(())
}

pub(super) fn revertir_lote(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    orden: u64,
    lote: u64,
    d: &Value,
) -> Result<(), Error> {
    let motivo = opcional(&d["motivo"], "motivo", 250)?
        .ok_or(Error::Campo("motivo", "Indica el motivo de la reversión."))?;
    transaccion_empresa(db, a.empresa, |db| {
        let o = ordenes::orden(db, a, orden, true)?;
        let revertido:bool=db.exec_first("SELECT revertido_at IS NOT NULL FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_orden=? AND id=?",(a.empresa,orden,lote))?.ok_or(ordenes::NO_ENCONTRADO)?;
        if revertido {
            return Ok(());
        }
        let (hoy, anio) = fecha(db)?;
        comprobar_orden(a, &o, anio)?;
        let ultimo=db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_orden=? AND revertido_at IS NULL ORDER BY id DESC LIMIT 1",(a.empresa,orden))?;
        if ultimo != Some(lote) {
            return Err(Error::Conflicto(
                "Revierte primero el último movimiento vigente de esta orden.",
            ));
        }
        revertir_interno(db, a, usuario, &o, lote, &hoy, motivo, None)?;
        refrescar(db, a, orden)
    })
}

pub(in crate::modulos::comercial::fabricacion) fn revertir_orden_en_transaccion(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    o: &ordenes::Orden,
    hoy: &str,
    motivo: &str,
) -> Result<(), Error> {
    let t = totales(db, a, o.id)?;
    if t.saldo != 0 || t.producida == 0 {
        return Err(Error::Conflicto(
            "Revisa el saldo en producción en proceso antes de revertir la orden.",
        ));
    }
    movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), o.producto, o.destino)
        .map_err(compatibilidad)?;
    let referencia = format!("fabricacion/{}/reversion-parcial", o.id);
    let concepto = format!("Reversión de producción OF-{:06}", o.id);
    let origenes:Vec<(u64,u64)>=db.exec("SELECT id_operacion,cantidad FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_orden=? AND tipo='produccion' AND revertido_at IS NULL ORDER BY id DESC",(a.empresa,o.id))?;
    let (salida, valor) = movimientos::salida_origenes(
        db,
        Movimiento {
            empresa: a.empresa,
            usuario,
            producto: o.producto,
            bodega: o.destino,
            cantidad: t.producida,
            motivo: &concepto,
            referencia: &referencia,
        },
        &origenes,
    )
    .map_err(compatibilidad)?;
    if valor != t.costo_terminado {
        return Err(Error::Conflicto(
            "La valoración acumulada del producto terminado cambió. Revisa el kardex antes de revertir la orden.",
        ));
    }
    let lotes:Vec<u64>=db.exec("SELECT id FROM inv_fabricacion_lotes WHERE id_empresa=? AND id_orden=? AND revertido_at IS NULL ORDER BY id DESC",(a.empresa,o.id))?;
    for lote in lotes {
        revertir_interno(db, a, usuario, o, lote, hoy, motivo, Some(salida))?;
    }
    let marca = marca(db);
    db.exec_drop(&format!("UPDATE inv_fabricacion_ordenes SET estado='revertida',fecha_reversion=?,motivo_cierre=?,id_operacion_reversa=?,revertido_por=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),
        (hoy,motivo,salida,usuario,a.empresa,a.sucursal,o.id))?;
    Ok(())
}

pub(super) fn fuentes(
    db: &mut Conexion,
    a: &Ambito,
    patron: &str,
    salto: u64,
) -> Result<Vec<(u64, String)>, Error> {
    let (hoy, _) = fecha(db)?;
    let texto = db.sql("CHAR", "TEXT");
    let proyectos=if existe(db,"pr_costos",None)?{" UNION ALL SELECT id_fuente_linea,importe FROM pr_costos WHERE id_empresa=(SELECT empresa FROM contexto) AND revertido_at IS NULL"}else{""};
    let filas:Vec<(u64,u64,String,String,String,String,u64)>=db.exec(format!(
        "WITH contexto AS (SELECT CAST(? AS DECIMAL(30,0)) AS empresa), asignaciones AS (
           SELECT id_fuente_linea,importe FROM inv_fabricacion_lotes
           WHERE id_empresa=(SELECT empresa FROM contexto) AND id_fuente_linea IS NOT NULL AND revertido_at IS NULL {proyectos}
         ), asignados AS (SELECT id_fuente_linea,SUM(importe) AS asignado FROM asignaciones GROUP BY id_fuente_linea
         )
         SELECT l.id,a.numero,CAST(a.fecha AS {texto}),a.concepto,c.codigo,c.nombre,l.debe-l.haber-COALESCE(t.asignado,0)
         FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento
         JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta
         LEFT JOIN asignados t ON t.id_fuente_linea=l.id
         WHERE l.id_empresa=? AND a.fecha<=? AND a.id_reversa_de IS NULL AND (a.origen IS NULL OR (a.origen NOT LIKE 'fabricacion.%' AND a.origen NOT LIKE 'proyectos.costo%'))
          AND c.clase='gasto' AND c.activo AND c.auxiliar AND NOT c.efectivo AND l.debe>l.haber+COALESCE(t.asignado,0)
          AND NOT EXISTS(SELECT 1 FROM co_asientos x WHERE x.id_empresa=a.id_empresa AND x.id_reversa_de=a.id)
          AND (LOWER(a.concepto) LIKE ? ESCAPE '!' OR LOWER(c.codigo) LIKE ? ESCAPE '!' OR LOWER(c.nombre) LIKE ? ESCAPE '!' OR CAST(a.numero AS {texto}) LIKE ? ESCAPE '!')
         ORDER BY a.fecha DESC,a.numero DESC,l.id LIMIT 21 OFFSET ?"),(a.empresa,a.empresa,&hoy,patron,patron,patron,patron,salto))?;
    Ok(filas.into_iter().map(|(id,numero,fecha,concepto,codigo,nombre,disponible)|
        (id,format!("Asiento {numero} · {fecha} · {codigo} {nombre} · {concepto} · USD {} disponible",super::super::super::xml_compra::decimal(disponible,2)))).collect())
}
