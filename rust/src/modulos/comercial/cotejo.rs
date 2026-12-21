use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{
    compra::{self, Error, Guardada, campo, importe, numero, partida, publicar_asiento, texto},
    dominio::Ambito,
    xml_compra::{Factura, decimal},
};
use crate::{
    modulos::{configuracion::persistencia::marca, empresas::insertar_id},
    persistencia::{Conexion, Consulta},
};

struct Orden {
    proveedor: u64,
    tercero: String,
    ruc: String,
}

struct LineaOrden {
    producto: Option<u64>,
    titulo: String,
    codigo: Option<String>,
    mercaderia: bool,
    cantidad: u64,
    precio: u64,
    tasa: u64,
    base: u64,
    iva: u64,
}

#[derive(Clone)]
struct Saldo {
    recepcion: u64,
    linea: u64,
    orden: u64,
    cantidad: u64,
    base: u64,
    iva: u64,
}

struct Recepcion {
    numero: String,
    fecha: String,
}

struct Seguimiento {
    orden: Orden,
    lineas: BTreeMap<u64, LineaOrden>,
    recepciones: BTreeMap<u64, Recepcion>,
    saldos: Vec<Saldo>,
    facturadas: BTreeMap<u64, u64>,
}

struct Cotejo {
    aplicaciones: Vec<Saldo>,
    servicios: u64,
    diferencia: i64,
    discrepancias: Vec<Value>,
}

pub(super) fn buscar_ordenes(
    db: &mut Conexion,
    ambito: &Ambito,
    ruc: &str,
    patron: &str,
    salto: u64,
) -> Result<Vec<(u64, String)>, Error> {
    if ruc.len() != 13 || !ruc.bytes().all(|c| c.is_ascii_digit()) {
        return Err(campo("ruc", "Revisa el RUC del proveedor en el XML."));
    }
    Ok(db.exec("SELECT d.id,CONCAT(d.numero,' · ',d.tercero) FROM com_documentos d
        JOIN erp_proveedores p ON p.id_empresa = d.id_empresa AND p.id = d.id_proveedor
        WHERE d.id_empresa = ? AND d.id_sucursal = ? AND d.modulo = 'compras' AND d.tipo = 'ordenes-compra'
        AND d.anulado_at IS NULL AND (d.estado_aprobacion IS NULL OR d.estado_aprobacion = 'aprobada')
        AND p.tipo_identificacion = 'ruc' AND p.identificacion = ?
        AND (LOWER(d.numero) LIKE ? ESCAPE '!' OR LOWER(d.tercero) LIKE ? ESCAPE '!')
        AND EXISTS (SELECT 1 FROM com_documentos r WHERE r.id_empresa = d.id_empresa AND r.id_sucursal = d.id_sucursal
          AND r.id_documento_origen = d.id AND r.modulo = 'compras' AND r.tipo = 'recepciones' AND r.anulado_at IS NULL)
        ORDER BY d.fecha DESC,d.id DESC LIMIT 21 OFFSET ?",
        (ambito.empresa,ambito.sucursal,ruc,patron,patron,salto))?)
}

pub(super) fn opciones(db: &mut Conexion, ambito: &Ambito, orden: u64) -> Result<Value, Error> {
    let s = seguimiento(db, ambito, orden)?;
    let pendientes: BTreeSet<_> = s.saldos.iter().map(|l| l.recepcion).collect();
    let recepciones: Vec<_> = s
        .recepciones
        .iter()
        .filter(|(id, _)| pendientes.contains(id))
        .map(|(id, r)| json!({"id":id.to_string(),"numero":r.numero,"fecha":r.fecha}))
        .collect();
    let lineas: Vec<_> = s
        .lineas
        .into_iter()
        .filter_map(|(id, linea)| {
            let recibidas: Vec<_> = s
                .saldos
                .iter()
                .filter(|saldo| saldo.orden == id)
                .map(|saldo| {
                    json!({
                        "id_recepcion":saldo.recepcion.to_string(),"cantidad":saldo.cantidad,
                        "subtotal":saldo.base,"impuesto":saldo.iva
                    })
                })
                .collect();
            let facturadas = s.facturadas.get(&id).copied().unwrap_or_default();
            let servicio = (!linea.mercaderia).then_some(linea.cantidad.saturating_sub(facturadas));
            if recibidas.is_empty() && servicio.unwrap_or_default() == 0 {
                return None;
            }
            Some(
                json!({"id":id.to_string(),"descripcion":linea.titulo,"codigo":linea.codigo,
            "precio":decimal(linea.precio,4),"tasa":decimal(linea.tasa,2),
            "recepciones":recibidas,"saldo_servicio":servicio}),
            )
        })
        .collect();
    Ok(json!({"ruc":s.orden.ruc,"recepciones":recepciones,"lineas":lineas}))
}

fn seguimiento(db: &mut Conexion, ambito: &Ambito, id: u64) -> Result<Seguimiento, Error> {
    let empresa = ambito.empresa;
    let sucursal = ambito.sucursal;
    let orden: Option<(u64,String,String,bool,Option<String>)> = db.exec_first(
        "SELECT p.id,d.tercero,p.identificacion,d.anulado_at IS NOT NULL,d.estado_aprobacion
         FROM com_documentos d JOIN erp_proveedores p ON p.id_empresa = d.id_empresa AND p.id = d.id_proveedor
         WHERE d.id_empresa = ? AND d.id_sucursal = ? AND d.id = ? AND d.modulo = 'compras' AND d.tipo = 'ordenes-compra'
           AND p.tipo_identificacion = 'ruc'", (empresa,sucursal,id))?;
    let (proveedor,tercero,ruc,anulada,estado) = orden.ok_or_else(|| campo("id_orden","Selecciona una orden de compra de la sucursal activa con un proveedor identificado por RUC."))?;
    if anulada || estado.as_deref().is_some_and(|estado| estado != "aprobada") {
        return Err(Error::Conflicto(
            "La orden debe estar vigente y aprobada para cotejar una factura.",
        ));
    }

    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let recepciones: BTreeMap<_, _> = db
        .exec::<(u64, String, String), _>(
            format!(
                "SELECT id,numero,{fecha}
        FROM com_documentos WHERE id_empresa = ? AND id_sucursal = ? AND modulo = 'compras'
        AND tipo = 'recepciones' AND id_documento_origen = ? AND anulado_at IS NULL"
            ),
            (empresa, sucursal, id),
        )?
        .into_iter()
        .map(|(id, numero, fecha)| (id, Recepcion { numero, fecha }))
        .collect();

    let lineas: Vec<(u64,Option<u64>,String,Option<String>,bool,u64,u64,u64,u64,u64)> = db.exec(
        "SELECT l.id,l.id_producto,l.descripcion,p.codigo,COALESCE(p.tipo_producto = 'producto',FALSE),l.cantidad,l.precio,l.tasa,l.subtotal,l.impuesto
        FROM com_lineas l LEFT JOIN inv_productos p ON p.id_empresa = l.id_empresa AND p.id = l.id_producto
        WHERE l.id_empresa = ? AND l.id_documento = ?", (empresa,id))?;
    let mut lineas: BTreeMap<_, _> = lineas
        .into_iter()
        .map(
            |(id, producto, titulo, codigo, mercaderia, cantidad, precio, tasa, base, iva)| {
                (
                    id,
                    LineaOrden {
                        producto,
                        titulo,
                        codigo,
                        mercaderia,
                        cantidad,
                        precio,
                        tasa,
                        base,
                        iva,
                    },
                )
            },
        )
        .collect();

    let aplicadas: Vec<(u64,u64,u64,u64)> = db.exec("SELECT a.id_linea_recepcion,SUM(a.cantidad),SUM(a.subtotal),SUM(a.impuesto)
        FROM com_aplicaciones_recepcion a
        JOIN com_documentos f ON f.id_empresa = a.id_empresa AND f.id = a.id_factura AND f.anulado_at IS NULL
        JOIN com_lineas l ON l.id_empresa = a.id_empresa AND l.id = a.id_linea_recepcion
        JOIN com_documentos r ON r.id_empresa = l.id_empresa AND r.id = l.id_documento
        WHERE r.id_empresa = ? AND r.id_sucursal = ? AND r.modulo = 'compras' AND r.tipo = 'recepciones'
          AND r.id_documento_origen = ? AND r.anulado_at IS NULL GROUP BY a.id_linea_recepcion", (empresa,sucursal,id))?;
    let aplicadas: BTreeMap<_, _> = aplicadas
        .into_iter()
        .map(|(linea, cantidad, base, iva)| (linea, (cantidad, base, iva)))
        .collect();

    let bloques: Vec<(u64,u64,u64,u64,u64,u64,bool)> = db.exec(
        "SELECT r.id,l.id,l.id_linea_orden,l.cantidad,l.subtotal,l.impuesto,
          EXISTS(SELECT 1 FROM com_facturas_recepciones v
            JOIN com_documentos f ON f.id_empresa = v.id_empresa AND f.id = v.id_factura AND f.anulado_at IS NULL
            WHERE v.id_empresa = r.id_empresa AND v.id_recepcion = r.id
            AND NOT EXISTS(SELECT 1 FROM com_aplicaciones_recepcion a WHERE a.id_empresa = v.id_empresa AND a.id_factura = v.id_factura))
        FROM com_documentos r JOIN com_lineas l ON l.id_empresa = r.id_empresa AND l.id_documento = r.id
        WHERE r.id_empresa = ? AND r.id_sucursal = ? AND r.modulo = 'compras' AND r.tipo = 'recepciones'
          AND r.id_documento_origen = ? AND r.anulado_at IS NULL AND l.id_linea_orden IS NOT NULL
        ORDER BY r.fecha,r.id,l.id", (empresa,sucursal,id))?;
    let mut saldos = Vec::new();
    for (recepcion, linea, orden, cantidad, base, iva, completa) in bloques {
        if let Some(linea) = lineas.get_mut(&orden) {
            linea.mercaderia = true;
        }
        let (antes, base_aplicada, iva_aplicada) =
            aplicadas.get(&linea).copied().unwrap_or_default();
        if !completa && (antes > cantidad || base_aplicada > base || iva_aplicada > iva) {
            return Err(campo(
                "recepciones",
                "Revisa las aplicaciones registradas. Superan el saldo de la recepción.",
            ));
        }
        if !completa && cantidad > antes {
            saldos.push(Saldo {
                recepcion,
                linea,
                orden,
                cantidad: cantidad - antes,
                base: base.saturating_sub(base_aplicada),
                iva: iva.saturating_sub(iva_aplicada),
            });
        }
    }

    let facturadas: BTreeMap<_,_> = db.exec::<(u64,u64),_>("SELECT l.id_linea_orden,SUM(l.cantidad)
        FROM com_documentos f JOIN com_lineas l ON l.id_empresa = f.id_empresa AND l.id_documento = f.id
        WHERE f.id_empresa = ? AND f.id_sucursal = ? AND f.modulo = 'compras' AND f.tipo = 'documentos'
          AND f.id_documento_origen = ? AND f.anulado_at IS NULL AND l.id_linea_orden IS NOT NULL
        GROUP BY l.id_linea_orden", (empresa,sucursal,id))?.into_iter().collect();
    Ok(Seguimiento {
        orden: Orden {
            proveedor,
            tercero,
            ruc,
        },
        lineas,
        recepciones,
        saldos,
        facturadas,
    })
}

fn ids(datos: Option<&Value>, campo_id: &str, limite: usize) -> Result<Vec<u64>, Error> {
    let mensaje = || campo(campo_id, "Selecciona registros válidos y distintos.");
    let valores = datos
        .and_then(Value::as_array)
        .filter(|v| (1..=limite).contains(&v.len()))
        .ok_or_else(mensaje)?;
    let mut vistos = BTreeSet::new();
    valores
        .iter()
        .map(|valor| {
            numero(Some(valor), 0)
                .filter(|id| (1..=i64::MAX as u64).contains(id) && vistos.insert(*id))
                .ok_or_else(mensaje)
        })
        .collect()
}

pub(super) struct Actor<'a> {
    pub id: u64,
    pub nombre: &'a str,
    pub aprueba_diferencias: bool,
}

pub(super) fn guardar(
    db: &mut Conexion,
    ambito: &Ambito,
    actor: Actor<'_>,
    hoy: &str,
    id_orden: u64,
    datos: &Value,
) -> Result<Guardada, Error> {
    let datos = datos
        .as_object()
        .ok_or_else(|| campo("xml_compra", "Selecciona una factura XML."))?;
    let xml = datos
        .get("xml_compra")
        .and_then(Value::as_str)
        .filter(|xml| !xml.is_empty())
        .ok_or_else(|| campo("xml_compra", "Selecciona una factura XML."))?;
    let recepciones = ids(datos.get("recepciones"), "recepciones", 25)?
        .into_iter()
        .collect::<BTreeSet<_>>();
    let lineas = ids(datos.get("lineas_orden"), "lineas_orden", 100)?;
    let motivo = texto(datos, "motivo_diferencia", 500)?;
    let observacion = texto(datos, "observacion", 500)?;
    let pago = texto(datos, "forma_pago", 2)?;
    let plazo = importe(datos, "plazo_dias", 0, 0, 3650, true)?;
    db.escritura(|db| {
        compra::bloquear_contexto(db,ambito)?;
        let mut factura = compra::leer_xml(db,ambito,xml)?;
        if factura.subtotal == 0 {
            return Err(campo("subtotal", "El subtotal de la factura cotejada debe ser mayor que cero."));
        }
        let seguimiento = seguimiento(db,ambito,id_orden)?;
        if factura.ruc != seguimiento.orden.ruc {
            return Err(campo("id_orden","El RUC de la orden debe coincidir con el proveedor del XML."));
        }
        if recepciones.iter().any(|id| !seguimiento.recepciones.contains_key(id)) {
            return Err(campo("recepciones","Selecciona recepciones vigentes de esta orden."));
        }
        if factura.fecha.as_str() > hoy || recepciones.iter().any(|id| factura.fecha < seguimiento.recepciones[id].fecha) {
            return Err(campo("fecha","La factura debe tener fecha entre la última recepción seleccionada y el día de hoy."));
        }
        let cotejo = preparar(&seguimiento,&factura,&recepciones,&lineas)?;
        let marca = marca(db);
        let mut fiscal = json!({"subtotal_servicios":cotejo.servicios,"diferencia_mercaderia":cotejo.diferencia});
        if !cotejo.discrepancias.is_empty() {
            if !actor.aprueba_diferencias { return Err(Error::SinPermiso); }
            let motivo = motivo.ok_or_else(|| campo("motivo_diferencia","Indica el motivo para aprobar las diferencias de precio, base o IVA."))?;
            let fecha_sql = db.sql("DATE_FORMAT(UTC_TIMESTAMP(),'%Y-%m-%dT%H:%i:%sZ')",
                "TO_CHAR(CURRENT_TIMESTAMP AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')");
            let fecha: String = db.exec_first(format!("SELECT {fecha_sql}"),())?.ok_or(Error::Conflicto("No se pudo registrar la fecha de aprobación."))?;
            fiscal["aprobacion"] = json!({"id_usuario":actor.id,"usuario":actor.nombre,"fecha":fecha,
                "motivo":motivo,"lineas":cotejo.discrepancias});
        }
        factura.fiscal["cotejo"] = fiscal;
        compra::completar_pago_xml(&mut factura,pago,plazo)?;
        use crate::modulos::configuracion::formularios::predeterminados::{self, Base};
        predeterminados::capturar(db,ambito.empresa,actor.id,Base::Compra,datos,&mut factura.fiscal).map_err(compra::error_formulario)?;
        let partidas = partidas_cotejo(db,ambito.empresa,&factura,&cotejo)?;
        let id = insertar_id(db,&format!("INSERT INTO com_documentos
            (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_proveedor,tercero,fecha,id_documento_origen,subtotal,impuesto,total,
            observacion,datos_factura,id_usuario_creacion,created_at,updated_at)
            VALUES (?,?,'compras','documentos',?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
            mysql::Params::Positional(vec![ambito.empresa.into(),ambito.sucursal.into(),(&factura.numero).into(),
                seguimiento.orden.proveedor.into(),seguimiento.orden.proveedor.into(),seguimiento.orden.tercero.into(),
                (&factura.fecha).into(),id_orden.into(),factura.subtotal.into(),factura.impuesto.into(),
                (factura.subtotal+factura.impuesto).into(),observacion.into(),factura.fiscal.to_string().into(),actor.id.into()]))?;
        let proyecto=crate::modulos::proyectos::comercial::seleccion(datos.get("id_proyecto"))?;
        crate::modulos::proyectos::comercial::asignar(db,ambito,id,proyecto)?;
        for (orden, linea) in lineas.iter().zip(&factura.lineas) {
            db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,id_linea_orden,id_producto,descripcion,cantidad,precio,tasa,
                subtotal,impuesto,total) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
                (ambito.empresa,id,orden,seguimiento.lineas[orden].producto,&linea.descripcion,linea.cantidad,linea.precio,linea.tasa,
                linea.subtotal,linea.impuesto,linea.subtotal+linea.impuesto))?;
        }
        for recepcion in recepciones {
            db.exec_drop("INSERT INTO com_facturas_recepciones (id_empresa,id_factura,id_recepcion) VALUES (?,?,?)",(ambito.empresa,id,recepcion))?;
        }
        for aplicacion in cotejo.aplicaciones {
            db.exec_drop("INSERT INTO com_aplicaciones_recepcion (id_empresa,id_factura,id_linea_recepcion,cantidad,subtotal,impuesto)
                VALUES (?,?,?,?,?,?)",(ambito.empresa,id,aplicacion.linea,aplicacion.cantidad,aplicacion.base,aplicacion.iva))?;
        }
        let asiento = publicar_asiento(db,ambito.empresa,actor.id,id,&factura.fecha,
            &format!("Compra cotejada · {}",factura.numero),partidas)?;
        Ok(Guardada {id,numero:factura.numero,subtotal:factura.subtotal,impuesto:factura.impuesto,asiento})
    })
}

fn preparar(
    s: &Seguimiento,
    factura: &Factura,
    recepciones: &BTreeSet<u64>,
    lineas: &[u64],
) -> Result<Cotejo, Error> {
    if factura.lineas.len() != lineas.len() {
        return Err(campo(
            "lineas_orden",
            "Vincula todas las líneas del XML con la orden de compra.",
        ));
    }
    let mut cotejo = Cotejo {
        aplicaciones: Vec::new(),
        servicios: 0,
        diferencia: 0,
        discrepancias: Vec::new(),
    };
    for (indice, (id, linea)) in lineas.iter().zip(&factura.lineas).enumerate() {
        let orden = s.lineas.get(id).ok_or_else(|| {
            campo(
                format!("lineas.{indice}.id_linea_orden"),
                "Selecciona una línea de la orden de compra.",
            )
        })?;
        let mut base_esperada = 0;
        let mut iva_esperado = 0;
        if orden.mercaderia {
            let mut pendiente = linea.cantidad;
            for saldo in s
                .saldos
                .iter()
                .filter(|l| l.orden == *id && recepciones.contains(&l.recepcion))
            {
                let cantidad = pendiente.min(saldo.cantidad);
                let base = proporcionar(saldo.base, cantidad, saldo.cantidad);
                let iva = proporcionar(saldo.iva, cantidad, saldo.cantidad);
                cotejo.aplicaciones.push(Saldo {
                    cantidad,
                    base,
                    iva,
                    ..saldo.clone()
                });
                base_esperada += base;
                iva_esperado += iva;
                pendiente -= cantidad;
                if pendiente == 0 {
                    break;
                }
            }
            if pendiente != 0 {
                return Err(campo(
                    format!("lineas.{indice}.cantidad"),
                    "La cantidad del XML supera el saldo de las recepciones elegidas.",
                ));
            }
            cotejo.diferencia += linea.subtotal as i64 - base_esperada as i64;
        } else {
            let previo = s.facturadas.get(id).copied().unwrap_or_default();
            if previo.saturating_add(linea.cantidad) > orden.cantidad {
                return Err(campo(
                    format!("lineas.{indice}.cantidad"),
                    "La cantidad del servicio supera el saldo de la orden.",
                ));
            }
            base_esperada = proporcionar(orden.base, previo + linea.cantidad, orden.cantidad)
                - proporcionar(orden.base, previo, orden.cantidad);
            iva_esperado = proporcionar(orden.iva, previo + linea.cantidad, orden.cantidad)
                - proporcionar(orden.iva, previo, orden.cantidad);
            cotejo.servicios += linea.subtotal;
        }
        if (linea.precio, linea.tasa, linea.subtotal, linea.impuesto)
            != (orden.precio, orden.tasa, base_esperada, iva_esperado)
        {
            cotejo.discrepancias.push(json!({"id_linea_orden":id,"precio_esperado":decimal(orden.precio,4),
                "precio_facturado":decimal(linea.precio,4),"tasa_esperada":decimal(orden.tasa,2),"tasa_facturada":decimal(linea.tasa,2),
                "diferencia_base":linea.subtotal as i64 - base_esperada as i64,
                "diferencia_impuesto":linea.impuesto as i64 - iva_esperado as i64}));
        }
    }
    let utilizadas: BTreeSet<_> = cotejo.aplicaciones.iter().map(|l| l.recepcion).collect();
    if utilizadas != *recepciones {
        return Err(campo(
            "recepciones",
            "Selecciona solo las recepciones que aportan mercancía a esta factura.",
        ));
    }
    Ok(cotejo)
}

pub(super) fn proporcionar(importe: u64, cantidad: u64, total: u64) -> u64 {
    ((u128::from(importe) * u128::from(cantidad) + u128::from(total / 2)) / u128::from(total))
        as u64
}

fn partidas_cotejo(
    db: &mut Conexion,
    empresa: u64,
    factura: &Factura,
    cotejo: &Cotejo,
) -> Result<Vec<(u64, u64, u64)>, Error> {
    let reglas = compra::reglas_contables(db, empresa, &factura.fecha)?;
    let mut por_recepcion = BTreeMap::new();
    for aplicacion in &cotejo.aplicaciones {
        *por_recepcion.entry(aplicacion.recepcion).or_insert(0_u64) += aplicacion.base;
    }
    let mut partidas = Vec::new();
    for (recepcion, base) in por_recepcion {
        let creditos: Vec<(u64,u64)> = db.exec("SELECT l.id_cuenta,SUM(l.haber) FROM co_asientos a
            JOIN co_lineas l ON l.id_empresa = a.id_empresa AND l.id_asiento = a.id
            WHERE a.id_empresa = ? AND a.origen = 'comercial.recepcion' AND a.id_origen = ? AND l.haber > 0
            AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa = a.id_empresa AND r.id_reversa_de = a.id)
            GROUP BY l.id_cuenta",(empresa,recepcion))?;
        let [(cuenta, valor)] = creditos.as_slice() else {
            return Err(campo(
                "recepciones",
                "La recepción debe tener un asiento vigente con una cuenta transitoria identificable.",
            ));
        };
        if base > *valor {
            return Err(campo(
                "contabilidad",
                "El importe aplicado supera la cuenta transitoria de la recepción.",
            ));
        }
        if base != 0 {
            partidas.push((*cuenta, base, 0));
        }
    }
    partidas.extend(partida(&reglas, "compras", cotejo.servicios, false)?);
    partidas.extend(partida(
        &reglas,
        "diferencias_precio_compras",
        cotejo.diferencia.unsigned_abs(),
        cotejo.diferencia < 0,
    )?);
    partidas.extend(partida(
        &reglas,
        "impuesto_compras",
        factura.impuesto,
        false,
    )?);
    partidas.extend(partida(
        &reglas,
        "proveedores",
        factura.subtotal + factura.impuesto,
        true,
    )?);
    Ok(partidas)
}
#[cfg(test)]
mod pruebas {
    use super::*;

    fn xml() -> &'static str {
        crate::modulos::comercial::comprobante_xml_prueba()
    }

    fn factura() -> Factura {
        super::super::xml_compra::leer(xml(), "1000000000001").unwrap()
    }

    #[test]
    fn aplica_en_orden_y_exige_saldo_para_todas_las_recepciones() {
        let linea = LineaOrden {
            producto: Some(4),
            titulo: "Material".into(),
            codigo: Some("P".into()),
            mercaderia: true,
            cantidad: 4000,
            precio: 125000,
            tasa: 1200,
            base: 5000,
            iva: 600,
        };
        let s = Seguimiento {
            orden: Orden {
                proveedor: 3,
                tercero: "Proveedor".into(),
                ruc: "1792049504001".into(),
            },
            lineas: BTreeMap::from([(5, linea)]),
            recepciones: BTreeMap::new(),
            facturadas: BTreeMap::new(),
            saldos: vec![
                Saldo {
                    recepcion: 90,
                    linea: 100,
                    orden: 5,
                    cantidad: 1000,
                    base: 1000,
                    iva: 120,
                },
                Saldo {
                    recepcion: 80,
                    linea: 101,
                    orden: 5,
                    cantidad: 3000,
                    base: 3000,
                    iva: 360,
                },
            ],
        };
        let seleccion = BTreeSet::from([80, 90]);
        let cotejo = preparar(&s, &factura(), &seleccion, &[5]).unwrap();
        assert_eq!(
            cotejo
                .aplicaciones
                .iter()
                .map(|l| (l.recepcion, l.cantidad, l.base))
                .collect::<Vec<_>>(),
            vec![(90, 1000, 1000), (80, 1000, 1000)]
        );
        assert_eq!(cotejo.diferencia, 400);
        assert_eq!(cotejo.discrepancias[0]["diferencia_impuesto"], 48);
        assert!(
            matches!(preparar(&s,&factura(),&BTreeSet::from([90]),&[5]),Err(Error::Campo(c,_)) if c == "lineas.0.cantidad")
        );
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    #[ignore = "requiere las migraciones Laravel en el PostgreSQL descartable aitrol_pruebas"]
    fn cotejo_postgresql_guarda_aplicaciones_saldo_y_asiento_sin_mover_stock() {
        use crate::{persistencia::Base, postgresql::Configuracion};
        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let v: BTreeMap<_, _> = dotenvy::from_path_iter(perfil)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(v["DB_HOST"], "127.0.0.1");
        assert_eq!(v["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(Base::Postgres(Configuracion {
            biblioteca: v["AITROL_LIBPQ"].clone().into(),
            host: v["DB_HOST"].clone(),
            puerto: v["DB_PORT"].parse().unwrap(),
            base: v["DB_DATABASE"].clone(),
            usuario: v["DB_USERNAME"].clone(),
            clave: v["DB_PASSWORD"].clone(),
            ssl: "disable".into(),
        }))
        .unwrap();
        for tabla in [
            "erp_empresas",
            "erp_sucursales",
            "erp_proveedores",
            "inv_productos",
            "inv_bodegas",
            "cb_operaciones",
            "af_activos",
            "inv_existencias",
            "inv_operaciones",
            "inv_kardex",
            "com_documentos",
            "com_lineas",
            "com_facturas_recepciones",
            "com_aplicaciones_recepcion",
            "com_sri_consultas",
            "co_integraciones",
            "co_periodos",
            "co_cuentas",
            "co_asientos",
            "co_lineas",
        ] {
            db.exec_drop(
                &format!("CREATE TEMP TABLE {tabla} (LIKE public.{tabla} INCLUDING ALL)"),
                (),
            )
            .unwrap();
        }
        for sql in [
            "INSERT INTO erp_empresas (id,ruc,razon_social,configuracion_inicial_pendiente)
                VALUES (1,'1000000000001','Empresa',FALSE)",
            "INSERT INTO erp_sucursales (id,id_empresa,codigo,nombre) VALUES (11,1,'MATRIZ','Matriz'),(12,1,'SUR','Sur')",
            "INSERT INTO erp_proveedores (id,id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo)
                VALUES (3,1,3,'ruc','1792049504001','Proveedor',TRUE)",
            "INSERT INTO inv_productos (id,id_empresa,codigo,nombre,unidad,tipo_producto,iva_codigo,activo)
                VALUES (4,1,'P','Material','unidad','producto',2,TRUE)",
            "INSERT INTO com_documentos (id,id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_proveedor,tercero,fecha,subtotal,impuesto,total,estado_aprobacion,id_documento_origen)
                VALUES (70,1,11,'compras','ordenes-compra','OC-70',0,3,'Proveedor','2026-01-10',5500,660,6160,'aprobada',NULL),
                       (90,1,11,'compras','recepciones','REC-PRIMERA',0,3,'Proveedor','2026-01-13',1000,120,1120,NULL,70),
                       (80,1,11,'compras','recepciones','REC-SEGUNDA',0,3,'Proveedor','2026-01-14',3000,360,3360,NULL,70)",
            "INSERT INTO com_lineas (id,id_empresa,id_documento,id_linea_orden,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total)
                VALUES (105,1,70,NULL,4,'Material',4000,100000,1200,4000,480,4480),
                       (106,1,70,NULL,NULL,'Servicio',1000,150000,1200,1500,180,1680),
                       (110,1,90,105,4,'Material',1000,100000,1200,1000,120,1120),
                       (111,1,80,105,4,'Material',3000,100000,1200,3000,360,3360)",
            "INSERT INTO inv_bodegas (id,id_empresa,id_sucursal,codigo,nombre,activo)
                VALUES (7,1,11,'001','Principal',TRUE),(8,1,11,'002','Secundaria',TRUE)",
            "UPDATE com_lineas SET id_bodega = CASE id WHEN 110 THEN 7 WHEN 111 THEN 8 END WHERE id IN (110,111)",
            "INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega,cantidad,costo_promedio)
                VALUES (1,4,7,1000,100000),(1,4,8,3000,100000)",
            "INSERT INTO inv_operaciones (id,id_empresa,id_usuario,id_producto,id_bodega,tipo,cantidad,costo_unitario,motivo,referencia,huella,created_at)
                VALUES (201,1,42,4,7,'entrada',1000,100000,'Recepción','recepciones-compra/90','a',CURRENT_TIMESTAMP),
                       (202,1,42,4,8,'entrada',3000,100000,'Recepción','recepciones-compra/80','b',CURRENT_TIMESTAMP)",
            "INSERT INTO inv_kardex (id_empresa,id_operacion,id_producto,id_bodega,variacion,saldo_anterior,saldo,costo_unitario,costo_promedio)
                VALUES (1,201,4,7,1000,0,1000,100000,100000),(1,202,4,8,3000,0,3000,100000,100000)",
            "UPDATE com_lineas SET id_operacion = CASE id WHEN 110 THEN 201 WHEN 111 THEN 202 END WHERE id IN (110,111)",
            "INSERT INTO co_periodos (id,id_empresa,nombre,desde,hasta) VALUES (10,1,'2026','2026-01-01','2026-12-31')",
            "INSERT INTO co_cuentas (id,id_empresa,codigo,nombre,clase,activo,auxiliar,efectivo)
                VALUES (101,1,'1','Inventario','activo',TRUE,TRUE,FALSE),(102,1,'2','IVA compras','activo',TRUE,TRUE,FALSE),
                       (103,1,'3','Proveedores','pasivo',TRUE,TRUE,FALSE),(104,1,'4','Diferencia','gasto',TRUE,TRUE,FALSE),
                       (105,1,'5','Servicios','gasto',TRUE,TRUE,FALSE),(106,1,'6','Tránsito anterior','pasivo',TRUE,TRUE,FALSE),
                       (107,1,'7','Tránsito segundo','pasivo',TRUE,TRUE,FALSE)",
            "INSERT INTO co_integraciones (id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES
                (1,TRUE,'2026-01-01','{\"proveedores\":103,\"compras\":105,\"impuesto_compras\":102,\"diferencias_precio_compras\":104,\"recepciones_por_facturar\":107}','{}')",
            "INSERT INTO co_asientos (id,id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen)
                VALUES (600,1,10,1,'2026-01-13','Recepción primera',1000,'comercial.recepcion',90),
                       (601,1,10,2,'2026-01-14','Recepción segunda',3000,'comercial.recepcion',80)",
            "INSERT INTO co_lineas (id_empresa,id_asiento,id_cuenta,debe,haber)
                VALUES (1,600,101,1000,0),(1,600,106,0,1000),(1,601,101,3000,0),(1,601,107,0,3000)",
        ] { db.exec_drop(sql,()).unwrap_or_else(|e| panic!("{sql}: {e}")); }

        let ambito = Ambito {
            empresa: 1,
            sucursal: 11,
            periodo: 2026,
        };
        let actor = |permiso| Actor {
            id: 42,
            nombre: "Prueba",
            aprueba_diferencias: permiso,
        };
        let ordenes = buscar_ordenes(&mut db, &ambito, "1792049504001", "%%", 0).unwrap();
        assert_eq!(ordenes.iter().map(|o| o.0).collect::<Vec<_>>(), vec![70]);
        let seleccion = opciones(&mut db, &ambito, 70).unwrap();
        assert_eq!(seleccion["recepciones"].as_array().unwrap().len(), 2);
        let mut datos = json!({"xml_compra":xml(),"lineas_orden":[105],"recepciones":[80,90]});
        assert!(matches!(
            guardar(&mut db, &ambito, actor(false), "2026-01-15", 70, &datos),
            Err(Error::SinPermiso)
        ));
        assert!(
            matches!(guardar(&mut db,&ambito,actor(true),"2026-01-15",70,&datos),Err(Error::Campo(c,_)) if c == "motivo_diferencia")
        );
        datos["motivo_diferencia"] = json!("Precio aceptado");
        let otra_sucursal = Ambito {
            empresa: 1,
            sucursal: 12,
            periodo: 2026,
        };
        assert!(
            matches!(guardar(&mut db,&otra_sucursal,actor(true),"2026-01-15",70,&datos),Err(Error::Campo(c,_)) if c == "id_orden")
        );
        db.exec_drop("UPDATE co_periodos SET cerrado_at = CURRENT_TIMESTAMP", ())
            .unwrap();
        assert!(matches!(
            guardar(&mut db, &ambito, actor(true), "2026-01-15", 70, &datos),
            Err(Error::Conflicto(_))
        ));
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM com_aplicaciones_recepcion", ())
                .unwrap(),
            Some(0)
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM com_documentos WHERE tipo = 'documentos'",
                ()
            )
            .unwrap(),
            Some(0)
        );
        db.exec_drop("UPDATE co_periodos SET cerrado_at = NULL", ())
            .unwrap();
        let primera = guardar(&mut db, &ambito, actor(true), "2026-01-15", 70, &datos).unwrap();
        assert_eq!((primera.subtotal, primera.impuesto), (2400, 288));
        let partida_doble: Vec<(u64,u64,u64)> = db.exec("SELECT id_cuenta,debe,haber FROM co_lineas WHERE id_asiento = ? ORDER BY id_cuenta",
            (primera.asiento,)).unwrap();
        assert_eq!(
            partida_doble,
            vec![
                (102, 288, 0),
                (103, 0, 2688),
                (104, 400, 0),
                (106, 1000, 0),
                (107, 1000, 0)
            ]
        );
        let aplicaciones: Vec<(u64,u64,u64,u64)> = db.exec("SELECT id_linea_recepcion,cantidad,subtotal,impuesto FROM com_aplicaciones_recepcion
            WHERE id_factura = ? ORDER BY id_linea_recepcion",(primera.id,)).unwrap();
        assert_eq!(
            aplicaciones,
            vec![(110, 1000, 1000, 120), (111, 1000, 1000, 120)]
        );
        let (origen, fiscal): (u64, String) = db
            .exec_first(
                "SELECT id_documento_origen,datos_factura FROM com_documentos WHERE id = ?",
                (primera.id,),
            )
            .unwrap()
            .unwrap();
        let fiscal: Value = serde_json::from_str(&fiscal).unwrap();
        assert_eq!(origen, 70);
        assert_eq!(fiscal["xml_recibido"], xml());
        assert_eq!(
            fiscal["cotejo"]["aprobacion"]["lineas"][0]["diferencia_impuesto"],
            48
        );
        assert_eq!(
            opciones(&mut db, &ambito, 70).unwrap()["recepciones"][0]["id"],
            "80"
        );
        datos["recepciones"] = json!([80]);
        datos["xml_compra"] = json!(xml().replace("000000077", "000000078"));
        assert!(guardar(&mut db, &ambito, actor(true), "2026-01-15", 70, &datos).is_ok());
        datos["xml_compra"] = json!(xml().replace("000000077", "000000079"));
        assert!(
            matches!(guardar(&mut db,&ambito,actor(true),"2026-01-15",70,&datos),Err(Error::Campo(c,_)) if c == "lineas.0.cantidad")
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT SUM(cantidad) FROM inv_existencias", ())
                .unwrap(),
            Some(4000)
        );
        for tabla in ["inv_operaciones", "inv_kardex"] {
            assert_eq!(
                db.exec_first::<u64, _>(format!("SELECT COUNT(*) FROM {tabla}"), ())
                    .unwrap(),
                Some(2)
            );
        }
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT COUNT(*) FROM com_lineas l JOIN com_documentos d ON d.id = l.id_documento
            WHERE d.tipo = 'documentos' AND l.id_operacion IS NOT NULL",
                ()
            )
            .unwrap(),
            Some(0)
        );

        use super::super::{anulacion, devolucion};
        let devolucion_json = json!({"numero":"nc-xml-1","motivo":"Producto recibido con daño",
            "lineas":[{"id_linea_recepcion":111,"cantidad":"1.000"}]});
        let motivo = json!({"motivo":"Corrección del comprobante"});
        let hoy = "2026-01-16";
        let stock = |db: &mut Conexion| {
            db.exec_first::<u64,_>(
            "SELECT cantidad FROM inv_existencias WHERE id_empresa = 1 AND id_producto = 4 AND id_bodega = 8",()
        ).unwrap().unwrap()
        };
        let notas = |db: &mut Conexion| {
            db.exec_first::<u64, _>(
                "SELECT COUNT(*) FROM com_documentos WHERE tipo = 'notas-credito'",
                (),
            )
            .unwrap()
            .unwrap()
        };
        let err = devolucion::guardar(
            &mut db,
            &ambito,
            42,
            hoy,
            primera.id,
            &json!({
                "numero":"X","motivo":"Excedente","lineas":[{"id_linea_recepcion":111,"cantidad":"1.001"}]
            }),
        );
        assert!(matches!(err,Err(Error::Campo(c,_)) if c == "lineas.0.cantidad"));
        db.exec_drop("UPDATE co_periodos SET cerrado_at = CURRENT_TIMESTAMP", ())
            .unwrap();
        assert!(matches!(
            devolucion::guardar(&mut db, &ambito, 42, hoy, primera.id, &devolucion_json),
            Err(Error::Conflicto(_))
        ));
        assert_eq!(notas(&mut db), 0);
        assert_eq!(stock(&mut db), 3000);
        db.exec_drop("UPDATE co_periodos SET cerrado_at = NULL", ())
            .unwrap();
        let nota = devolucion::guardar(&mut db, &ambito, 42, hoy, primera.id, &devolucion_json)
            .unwrap()
            .unwrap();
        assert_eq!(nota.total, 1344);
        assert_eq!(stock(&mut db), 2000);
        let movimientos: Vec<(u64, u64, u64)> = db
            .exec(
                "SELECT id_cuenta,debe,haber FROM co_lineas
            WHERE id_asiento = ? ORDER BY id_cuenta",
                (nota.asiento,),
            )
            .unwrap();
        assert_eq!(
            movimientos,
            vec![(101, 0, 1000), (102, 0, 144), (103, 1344, 0), (104, 0, 200)]
        );
        let ver = devolucion::seguimiento(&mut db, &ambito, primera.id, 1)
            .unwrap()
            .unwrap();
        assert_eq!(ver["lineas"][1]["cantidad_disponible"], "0.000");
        assert_eq!(ver["notas"]["data"][0]["numero"], "NC-XML-1");
        assert!(matches!(
            devolucion::guardar(&mut db, &ambito, 42, hoy, primera.id, &devolucion_json),
            Err(Error::Conflicto(_))
        ));
        assert!(matches!(
            anulacion::anular_compra(&mut db, &ambito, 42, hoy, primera.id, &motivo),
            Err(Error::Conflicto(_))
        ));
        assert_eq!(
            anulacion::anular_devolucion_compra(&mut db, &ambito, 42, hoy, nota.id, &motivo)
                .unwrap(),
            Some(true)
        );
        assert_eq!(stock(&mut db), 3000);
        let reposicion: (u64, u64) = db
            .exec_first(
                "SELECT cantidad,costo_unitario FROM inv_operaciones
            WHERE referencia = ? AND tipo = 'entrada'",
                (format!("compras/{}", nota.id),),
            )
            .unwrap()
            .unwrap();
        assert_eq!(reposicion, (1000, 100000));
        let reversa: Vec<(u64, u64, u64)> = db
            .exec(
                "SELECT l.id_cuenta,l.haber,l.debe FROM co_asientos a
            JOIN co_lineas l ON l.id_empresa = a.id_empresa AND l.id_asiento = a.id
            WHERE a.id_reversa_de = ? AND a.origen = 'comercial.anulacion' ORDER BY l.id_cuenta",
                (nota.asiento,),
            )
            .unwrap();
        assert_eq!(reversa, movimientos);
        let ver = devolucion::seguimiento(&mut db, &ambito, primera.id, 1)
            .unwrap()
            .unwrap();
        assert_eq!(ver["lineas"][1]["cantidad_disponible"], "1.000");
        assert_eq!(ver["notas"]["data"][0]["anulada"], true);

        db.exec_drop("INSERT INTO cb_operaciones (id,id_empresa,tipo,fecha,moneda,importe,concepto,id_factura_compra)
            VALUES (305,1,'egreso','2026-01-16','USD',100,'Pago a proveedor',?)",(primera.id,)).unwrap();
        // La factura cotejada contiene el XML recibido. La anulación requiere
        // la confirmación fiscal antes de revertir aplicaciones y partidas.
        assert!(
            matches!(anulacion::anular_compra(&mut db,&ambito,42,hoy,primera.id,&motivo),Err(Error::Conflicto(m)) if m.contains("fiscal"))
        );
        assert!(
            matches!(anulacion::anular_fiscal_confirmada(&mut db,&ambito,42,hoy,primera.id,&motivo,"compras","documentos"),Err(Error::Conflicto(m)) if m.contains("confirmado"))
        );
        db.exec_drop("INSERT INTO com_sri_consultas(id_empresa,id_documento,id_usuario,estado,mensajes,created_at)
            VALUES (1,?,42,'ANULADO','[]','2026-01-16 12:00:00')",(primera.id,)).unwrap();
        assert!(
            matches!(anulacion::anular_fiscal_confirmada(&mut db,&ambito,42,hoy,primera.id,&motivo,"compras","documentos"),Err(Error::Conflicto(m)) if m.contains("pagos"))
        );
        db.exec_drop("DELETE FROM cb_operaciones WHERE id = 305", ())
            .unwrap();
        assert_eq!(
            anulacion::anular_fiscal_confirmada(&mut db, &ambito, 42, hoy, primera.id, &motivo,"compras","documentos").unwrap(),
            Some(true)
        );
        assert_eq!(
            anulacion::anular_fiscal_confirmada(&mut db, &ambito, 42, hoy, primera.id, &motivo,"compras","documentos").unwrap(),
            Some(false)
        );
        assert_eq!(stock(&mut db), 3000);
        assert_eq!(
            db.exec_first::<u64, _>("SELECT COUNT(*) FROM inv_operaciones", ())
                .unwrap(),
            Some(4)
        );
        let pendientes = opciones(&mut db, &ambito, 70).unwrap();
        let cantidades: Vec<_> = pendientes["lineas"][0]["recepciones"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["cantidad"].as_u64().unwrap())
            .collect();
        assert_eq!(cantidades, vec![1000, 1000]);
        let reversa_compra: Vec<(u64, u64, u64)> = db
            .exec(
                "SELECT l.id_cuenta,l.haber,l.debe FROM co_asientos a
            JOIN co_lineas l ON l.id_empresa = a.id_empresa AND l.id_asiento = a.id
            WHERE a.id_reversa_de = ? AND a.origen = 'comercial.anulacion' ORDER BY l.id_cuenta",
                (primera.asiento,),
            )
            .unwrap();
        assert_eq!(reversa_compra, partida_doble);
    }
}
