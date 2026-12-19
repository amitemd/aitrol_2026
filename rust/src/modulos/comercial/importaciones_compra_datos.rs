use super::{
    compra,
    movimientos::{self, Movimiento},
    recepcion::compatibilidad,
};
use crate::{
    modulos::{
        configuracion::{
            administracion::{Error, entero, opcional},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    persistencia::{Conexion, Consulta},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) struct Ambito {
    pub empresa: u64,
    pub sucursal: u64,
    pub usuario: u64,
}
pub(super) const NO_ENCONTRADO: Error = Error::Estado(axum::http::StatusCode::NOT_FOUND);
pub(super) struct Expediente {
    pub orden: u64,
    pub bodega: u64,
    pub transito: u64,
    pub numero: String,
    pub procedencia: String,
    pub embarque: Option<String>,
    pub observacion: Option<String>,
    pub fecha: String,
    pub estado: String,
    pub asiento: Option<u64>,
}
pub(super) struct Documento {
    pub id: u64,
    pub clase: String,
    pub tipo: String,
    pub numero: String,
    pub tercero: String,
    pub fecha: String,
    pub base: u64,
    pub impuesto: u64,
    pub total: u64,
    pub anulado: bool,
}
pub(super) struct Partida {
    pub linea: u64,
    pub producto: u64,
    pub nombre: String,
    pub cantidad: u64,
    pub peso: u64,
}

pub(in crate::modulos) fn documento_vinculado(
    db: &mut Conexion,
    empresa: u64,
    documento: u64,
) -> mysql::Result<bool> {
    if !crate::modulos::panel::infraestructura::existe(db, "com_documentos_importacion", None)? {
        return Ok(false);
    }
    Ok(db.exec_first::<u64,_>("SELECT v.id FROM com_documentos_importacion v JOIN com_importaciones_compra i ON i.id_empresa=v.id_empresa AND i.id=v.id_importacion WHERE v.id_empresa=? AND v.id_documento=? AND i.estado<>'cancelada' LIMIT 1",(empresa,documento))?.is_some())
}
pub(super) fn orden_vinculada(db: &mut Conexion, empresa: u64, orden: u64) -> mysql::Result<bool> {
    if !crate::modulos::panel::infraestructura::existe(db, "com_importaciones_compra", None)? {
        return Ok(false);
    }
    Ok(db.exec_first::<u64,_>("SELECT id FROM com_importaciones_compra WHERE id_empresa=? AND id_orden=? AND estado<>'cancelada' LIMIT 1",(empresa,orden))?.is_some())
}

pub(super) fn texto<'a>(d: &'a Value, c: &'static str, max: usize) -> Result<&'a str, Error> {
    opcional(&d[c], c, max)?.ok_or(Error::Campo(c, "Completa este campo."))
}
pub(super) fn id(d: &Value, c: &'static str) -> Result<u64, Error> {
    entero(&d[c])
        .filter(|n| (1..=i64::MAX as u64).contains(n))
        .ok_or(Error::Campo(c, "Selecciona un registro de la empresa."))
}
fn numero(d: &Value, c: &'static str, escala: u32, min: u64, max: u64) -> Result<u64, Error> {
    compra::numero(d.get(c), escala)
        .filter(|n| (min..=max).contains(n))
        .ok_or(Error::Campo(c, "Indica un valor válido."))
}
fn dia<'a>(d: &'a Value, hoy: &str) -> Result<&'a str, Error> {
    let dia = texto(d, "fecha", 10)?;
    if !aitrol::fiscal::fecha_iso_valida(dia) || dia > hoy {
        return Err(Error::Campo("fecha", "Indica una fecha válida hasta hoy."));
    }
    Ok(dia)
}

pub(super) fn expediente(
    db: &mut Conexion,
    a: Ambito,
    id: u64,
    bloqueo: bool,
) -> Result<Expediente, Error> {
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let (orden,bodega,transito,numero,procedencia,embarque,observacion,fecha,estado,asiento):(u64,u64,u64,String,String,Option<String>,Option<String>,String,String,Option<u64>)=db.exec_first(format!("SELECT id_orden,id_bodega,id_cuenta_transito,numero,procedencia,referencia_embarque,observacion,{fecha},estado,id_asiento FROM com_importaciones_compra WHERE id_empresa=? AND id_sucursal=? AND id=?{}",if bloqueo{" FOR UPDATE"}else{""}),(a.empresa,a.sucursal,id))?.ok_or(NO_ENCONTRADO)?;
    Ok(Expediente {
        orden,
        bodega,
        transito,
        numero,
        procedencia,
        embarque,
        observacion,
        fecha,
        estado,
        asiento,
    })
}
fn abierta(exp: &Expediente) -> Result<(), Error> {
    if exp.estado == "abierta" {
        Ok(())
    } else {
        Err(Error::Conflicto(
            "La importación ya está liquidada o cancelada.",
        ))
    }
}
fn cuenta_transito(db: &mut Conexion, a: Ambito, id: u64) -> Result<(), Error> {
    db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND clase='activo' AND auxiliar AND activo AND NOT efectivo",(a.empresa,id))?.ok_or(Error::Campo("id_cuenta_transito","Selecciona una cuenta auxiliar de activo para mercadería en tránsito."))?;
    Ok(())
}
fn orden(db: &mut Conexion, a: Ambito, id: u64) -> Result<(u64, String), Error> {
    db.exec_first("SELECT id_proveedor,numero FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='ordenes-compra' AND id_proveedor IS NOT NULL AND anulado_at IS NULL AND (estado_aprobacion IS NULL OR estado_aprobacion='aprobada')",(a.empresa,a.sucursal,id))?.ok_or(Error::Campo("id_orden","Selecciona una orden aprobada y vigente de la sucursal."))
}
fn sin_recepciones(db: &mut Conexion, a: Ambito, orden: u64) -> Result<(), Error> {
    if db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id_documento_origen=? AND modulo='compras' AND tipo='recepciones' AND anulado_at IS NULL LIMIT 1",(a.empresa,a.sucursal,orden))?.is_some(){return Err(Error::Conflicto("La orden ya tiene recepciones vigentes."));}
    Ok(())
}
pub(super) fn partidas_orden(
    db: &mut Conexion,
    a: Ambito,
    orden: u64,
) -> Result<Vec<Partida>, Error> {
    let filas:Vec<(u64,Option<u64>,String,u64,u64,Option<String>,Option<bool>)>=db.exec("SELECT l.id,l.id_producto,l.descripcion,l.cantidad,l.subtotal,p.tipo_producto,p.activo FROM com_lineas l LEFT JOIN inv_productos p ON p.id_empresa=l.id_empresa AND p.id=l.id_producto WHERE l.id_empresa=? AND l.id_documento=? ORDER BY l.id",(a.empresa,orden))?;
    if filas.is_empty() {
        return Err(Error::Campo(
            "id_orden",
            "La orden debe incluir mercadería inventariable.",
        ));
    }
    filas.into_iter().map(|(linea,producto,nombre,cantidad,peso,tipo,activo)|{if tipo.as_deref()!=Some("producto")||activo!=Some(true)||cantidad==0||peso==0{return Err(Error::Campo("id_orden","La orden debe incluir únicamente productos activos, cantidades y costos positivos."));}Ok(Partida{linea,producto:producto.ok_or(Error::Base)?,nombre,cantidad,peso})}).collect()
}
pub(super) fn crear(db: &mut Conexion, a: Ambito, d: &Value) -> Result<u64, Error> {
    let (hoy, _) = fecha(db)?;
    let fecha = dia(d, &hoy)?;
    let oc = id(d, "id_orden")?;
    let bodega = id(d, "id_bodega")?;
    let cuenta = id(d, "id_cuenta_transito")?;
    let numero = texto(d, "numero", 60)?;
    let pais = d.get("id_pais").map(|_| id(d,"id_pais")).transpose()?;
    let proveedor = d.get("id_proveedor").map(|_| id(d,"id_proveedor")).transpose()?;
    let embarque = opcional(&d["referencia_embarque"], "referencia_embarque", 120)?;
    let obs = opcional(&d["observacion"], "observacion", 500)?;
    transaccion_empresa(db, a.empresa, |db| {
        let (proveedor_orden, _) = orden(db, a, oc)?;
        if proveedor.is_some_and(|id| id != proveedor_orden) {
            return Err(Error::Campo("id_proveedor", "El proveedor debe corresponder a la orden de compra."));
        }
        let procedencia = if let Some(pais)=pais {
            db.exec_first::<String,_>("SELECT nombre FROM paises WHERE id=?",(pais,))?.ok_or(Error::Campo("id_pais","Selecciona un país del catálogo."))?
        } else { texto(d,"procedencia",120)?.to_owned() };
        sin_recepciones(db, a, oc)?;
        cuenta_transito(db, a, cuenta)?;
        partidas_orden(db, a, oc)?;
        if db.exec_first::<u64,_>("SELECT id FROM com_importaciones_compra WHERE id_empresa=? AND (numero=? OR id_orden=?)",(a.empresa,numero,oc))?.is_some(){return Err(Error::Conflicto("La orden o referencia ya pertenece a un expediente."));}
        if db.exec_first::<u64,_>("SELECT id FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND id=? AND activo",(a.empresa,a.sucursal,bodega))?.is_none(){return Err(Error::Campo("id_bodega","Selecciona una bodega activa de la sucursal."));}
        let marca = marca(db);
        Ok(insertar_id(
            db,
            &format!(
                "INSERT INTO com_importaciones_compra(id_empresa,id_sucursal,id_orden,id_bodega,id_cuenta_transito,numero,procedencia,referencia_embarque,observacion,fecha,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"
            ),
            (
                a.empresa,
                a.sucursal,
                oc,
                bodega,
                cuenta,
                numero,
                &procedencia,
                embarque,
                obs,
                fecha,
                a.usuario,
            ),
        )?)
    })
}
pub(super) fn documentos(db: &mut Conexion, a: Ambito, exp: u64) -> Result<Vec<Documento>, Error> {
    let fecha = db.sql("CAST(d.fecha AS CHAR)", "CAST(d.fecha AS TEXT)");
    let filas:Vec<(u64,String,String,String,String,String,u64,u64,u64,bool)>=db.exec(format!("SELECT d.id,v.clase,d.tipo,d.numero,d.tercero,{fecha},d.subtotal,d.impuesto,d.total,d.anulado_at IS NOT NULL FROM com_documentos_importacion v JOIN com_documentos d ON d.id_empresa=v.id_empresa AND d.id=v.id_documento WHERE v.id_empresa=? AND v.id_importacion=? ORDER BY v.id"),(a.empresa,exp))?;
    Ok(filas
        .into_iter()
        .map(
            |(id, clase, tipo, numero, tercero, fecha, base, impuesto, total, anulado)| Documento {
                id,
                clase,
                tipo,
                numero,
                tercero,
                fecha,
                base,
                impuesto,
                total,
                anulado,
            },
        )
        .collect())
}
pub(super) fn totales(docs: &[Documento]) -> (u64, u64) {
    let mut base = 0;
    let mut gastos = 0;
    for d in docs.iter().filter(|d| !d.anulado) {
        if d.clase == "mercaderia" {
            base += d.base;
        } else {
            gastos += d.base;
        }
    }
    (base, gastos)
}
pub(super) fn repartir(pesos: &[u64], total: u64) -> Vec<u64> {
    let suma: u128 = pesos.iter().map(|p| u128::from(*p)).sum();
    if suma == 0 {
        return vec![0; pesos.len()];
    }
    let mut acumulado = 0u128;
    let mut anterior = 0u128;
    pesos
        .iter()
        .map(|p| {
            acumulado += u128::from(*p);
            let actual = u128::from(total) * acumulado / suma;
            let parte = (actual - anterior) as u64;
            anterior = actual;
            parte
        })
        .collect()
}
pub(super) fn costo_unitario(cantidad: u64, importe: u64) -> Result<u64, Error> {
    if cantidad == 0 {
        return Err(Error::Campo("cantidad", "La cantidad debe ser positiva."));
    }
    let costo = u64::try_from(
        (u128::from(importe) * 100_000 + u128::from(cantidad / 2)) / u128::from(cantidad),
    )
    .map_err(|_| Error::Campo("costo", "Costo fuera de límite."))?;
    if costo == 0 || movimientos::valor(cantidad, costo) != importe {
        return Err(Error::Campo(
            "costo",
            "La línea no admite el costo exacto con cuatro decimales. Revisa cantidades y valores.",
        ));
    }
    Ok(costo)
}

pub(super) fn factura(db: &mut Conexion, a: Ambito, exp_id: u64, d: &Value) -> Result<(), Error> {
    let (hoy, _) = fecha(db)?;
    let fecha = dia(d, &hoy)?;
    let proveedor = id(d, "id_proveedor")?;
    let clase = texto(d, "clase", 20)?;
    if !matches!(clase, "mercaderia" | "gasto") {
        return Err(Error::Campo("clase", "Selecciona mercadería o gasto."));
    }
    let referencia = texto(d, "referencia", 50)?;
    let moneda = texto(d, "moneda", 3)?.to_ascii_uppercase();
    if moneda.len() != 3 || !moneda.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(Error::Campo("moneda", "Usa un código de tres letras."));
    }
    let original = numero(d, "importe", 2, 1, 100_000_000_000)?;
    let cambio = numero(d, "tipo_cambio", 6, 1, 1_000_000_000)?;
    if moneda == "USD" && cambio != 1_000_000 {
        return Err(Error::Campo("tipo_cambio", "Para USD usa una tasa de 1."));
    }
    let importe = ((u128::from(original) * u128::from(cambio) + 500_000) / 1_000_000) as u64;
    if !(1..=100_000_000_000).contains(&importe) {
        return Err(Error::Campo(
            "importe",
            "El valor convertido a USD está fuera del límite.",
        ));
    }
    let plazo = numero(d, "plazo_dias", 0, 0, 365)?;
    transaccion_empresa(db, a.empresa, |db| {
        let exp = expediente(db, a, exp_id, true)?;
        abierta(&exp)?;
        let (proveedor_orden, _) = orden(db, a, exp.orden)?;
        if clase == "mercaderia" && proveedor != proveedor_orden {
            return Err(Error::Campo(
                "id_proveedor",
                "Usa el proveedor de la orden para la mercadería.",
            ));
        }
        if fecha < exp.fecha.as_str() {
            return Err(Error::Campo(
                "fecha",
                "La factura no puede ser anterior al expediente.",
            ));
        }
        let nombre:String=db.exec_first("SELECT nombre FROM erp_proveedores WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL",(a.empresa,proveedor))?.ok_or(Error::Campo("id_proveedor","Selecciona un proveedor activo."))?;
        cuenta_transito(db, a, exp.transito)?;
        let reglas = compra::reglas_contables(db, a.empresa, fecha).map_err(compatibilidad)?;
        let pasivo = compra::id_regla(&reglas["proveedores"]).ok_or(Error::Campo(
            "contabilidad",
            "Configura la cuenta de proveedores.",
        ))?;
        if db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND clase='pasivo' AND auxiliar AND activo AND NOT efectivo",(a.empresa,pasivo))?.is_none(){return Err(Error::Campo("contabilidad","La cuenta de proveedores debe ser auxiliar de pasivo."));}
        let numero = format!("IMP-{referencia}");
        if db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND modulo='compras' AND tipo='facturas-importacion' AND emisor=? AND numero=?",(a.empresa,proveedor,&numero))?.is_some(){return Err(Error::Conflicto("La factura internacional ya fue registrada."));}
        let meta = json!({"plazo_dias":plazo,"moneda_original":moneda,"importe_original":original,"tipo_cambio":cambio,"referencia_extranjera":referencia});
        let marca = marca(db);
        let obs = format!("Importación {} · {clase}", exp.numero);
        let doc = insertar_id(
            db,
            &format!(
                "INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,emisor,fecha,id_proveedor,tercero,observacion,subtotal,impuesto,total,datos_factura,id_usuario_creacion,created_at,updated_at) VALUES (?,?,'compras','facturas-importacion',?,?,?,?,?,?,?,0,?,?,?,{marca},{marca})"
            ),
            mysql::Params::Positional(vec![
                a.empresa.into(),
                a.sucursal.into(),
                numero.as_str().into(),
                proveedor.into(),
                fecha.into(),
                proveedor.into(),
                nombre.into(),
                obs.as_str().into(),
                importe.into(),
                importe.into(),
                meta.to_string().into(),
                a.usuario.into(),
            ]),
        )?;
        db.exec_drop("INSERT INTO com_documentos_importacion(id_empresa,id_importacion,id_documento,clase,moneda,referencia_original) VALUES (?,?,?,?,?,?)",(a.empresa,exp_id,doc,clase,&moneda,referencia))?;
        compra::publicar_asiento(
            db,
            a.empresa,
            a.usuario,
            doc,
            fecha,
            &obs,
            vec![(exp.transito, importe, 0), (pasivo, 0, importe)],
        )
        .map_err(compatibilidad)?;
        Ok(())
    })
}

// Recupera las partidas reales de la base capitalizable, conservando impuestos en su cuenta original.
fn debitos(
    db: &mut Conexion,
    a: Ambito,
    exp: &Expediente,
    d: &Documento,
) -> Result<BTreeMap<u64, u64>, Error> {
    if d.anulado || d.base == 0 || d.base.checked_add(d.impuesto) != Some(d.total) {
        return Err(Error::Conflicto("Revisa los importes del documento."));
    }
    if d.tipo == "documentos" {
        if db.exec_first::<u64,_>("SELECT id FROM com_lineas WHERE id_empresa=? AND id_documento=? AND id_operacion IS NOT NULL LIMIT 1",(a.empresa,d.id))?.is_some()||db.exec_first::<u64,_>("SELECT id_factura FROM com_facturas_recepciones WHERE id_empresa=? AND id_factura=? LIMIT 1",(a.empresa,d.id))?.is_some()||db.exec_first::<u64,_>("SELECT id FROM af_activos WHERE id_empresa=? AND id_compra=? LIMIT 1",(a.empresa,d.id))?.is_some(){return Err(Error::Conflicto("El gasto ya fue reconocido en inventario o activo fijo."));}
        if db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND id_documento_origen=? AND tipo IN ('notas-credito','notas-debito') AND anulado_at IS NULL LIMIT 1",(a.empresa,d.id))?.is_some(){return Err(Error::Conflicto("La compra presenta ajustes. Revisa su base antes de vincularla."));}
    }
    let filas:Vec<(u64,u64)>=db.exec("SELECT l.id_cuenta,l.debe FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? AND l.debe>0 AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id)",(a.empresa,d.id))?;
    let impuesto = if d.impuesto > 0 {
        let reglas = compra::reglas_contables(db, a.empresa, &d.fecha).map_err(compatibilidad)?;
        compra::id_regla(&reglas["impuesto_compras"])
    } else {
        None
    };
    let mut debitos = BTreeMap::new();
    let mut iva = 0;
    for (cuenta, monto) in filas {
        if impuesto == Some(cuenta) {
            iva += monto;
        } else {
            *debitos.entry(cuenta).or_insert(0) += monto;
        }
    }
    if iva != d.impuesto
        || debitos.values().sum::<u64>() != d.base
        || d.tipo == "facturas-importacion"
            && (debitos.len() != 1 || debitos.get(&exp.transito) != Some(&d.base))
    {
        return Err(Error::Conflicto(
            "El asiento de origen no coincide con la base capitalizable e impuestos.",
        ));
    }
    Ok(debitos)
}
pub(super) fn gasto(db: &mut Conexion, a: Ambito, exp_id: u64, d: &Value) -> Result<(), Error> {
    let doc = id(d, "id_documento")?;
    transaccion_empresa(db, a.empresa, |db| {
        let exp = expediente(db, a, exp_id, true)?;
        abierta(&exp)?;
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM com_documentos_importacion WHERE id_empresa=? AND id_documento=?",
                (a.empresa, doc),
            )?
            .is_some()
        {
            return Err(Error::Conflicto(
                "El gasto ya está vinculado a una importación.",
            ));
        }
        let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
        let (numero,tercero,fecha,base,impuesto,total):(String,String,String,u64,u64,u64)=db.exec_first(format!("SELECT numero,tercero,{fecha},subtotal,impuesto,total FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='documentos' AND anulado_at IS NULL"),(a.empresa,a.sucursal,doc))?.ok_or(NO_ENCONTRADO)?;
        let d = Documento {
            id: doc,
            clase: "gasto".into(),
            tipo: "documentos".into(),
            numero,
            tercero,
            fecha,
            base,
            impuesto,
            total,
            anulado: false,
        };
        debitos(db, a, &exp, &d)?;
        db.exec_drop("INSERT INTO com_documentos_importacion(id_empresa,id_importacion,id_documento,clase) VALUES (?,?,?,'gasto')",(a.empresa,exp_id,doc))?;
        Ok(())
    })
}

pub(super) fn liquidar(db: &mut Conexion, a: Ambito, exp_id: u64, d: &Value) -> Result<(), Error> {
    let (hoy, _) = fecha(db)?;
    let dia = dia(d, &hoy)?;
    transaccion_empresa(db, a.empresa, |db| {
        let exp = expediente(db, a, exp_id, true)?;
        if exp.estado == "liquidada" {
            return Ok(());
        }
        abierta(&exp)?;
        orden(db, a, exp.orden)?;
        sin_recepciones(db, a, exp.orden)?;
        if dia < exp.fecha.as_str() {
            return Err(Error::Campo(
                "fecha",
                "La liquidación debe ser posterior al expediente.",
            ));
        }
        let docs = documentos(db, a, exp_id)?;
        let (base, gastos) = totales(&docs);
        if base == 0 {
            return Err(Error::Conflicto("Registra la factura de mercadería."));
        }
        let mut haber = BTreeMap::new();
        for d in docs.iter().filter(|d| !d.anulado) {
            if dia < d.fecha.as_str() {
                return Err(Error::Campo(
                    "fecha",
                    "La liquidación debe ser posterior o igual a las facturas vinculadas.",
                ));
            }
            for (cuenta, monto) in debitos(db, a, &exp, d)? {
                *haber.entry(cuenta).or_insert(0) += monto;
            }
        }
        let reglas = compra::reglas_contables(db, a.empresa, dia).map_err(compatibilidad)?;
        let inventario = compra::id_regla(&reglas["inventario"]).ok_or(Error::Campo(
            "contabilidad",
            "Configura la cuenta de inventario.",
        ))?;
        if haber.contains_key(&inventario) {
            return Err(Error::Campo(
                "contabilidad",
                "Utiliza una cuenta de tránsito diferente de inventario.",
            ));
        }
        if db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND clase='activo' AND activo AND auxiliar AND NOT efectivo",(a.empresa,inventario))?.is_none(){return Err(Error::Campo("contabilidad","La cuenta de inventario debe ser auxiliar de activo."));}
        let partidas = partidas_orden(db, a, exp.orden)?;
        let pesos = partidas.iter().map(|p| p.peso).collect::<Vec<_>>();
        let bases = repartir(&pesos, base);
        let cargos = repartir(&pesos, gastos);
        let mut entradas = Vec::new();
        for (i, p) in partidas.into_iter().enumerate() {
            let costo = costo_unitario(p.cantidad, bases[i] + cargos[i])?;
            movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), p.producto, exp.bodega)
                .map_err(compatibilidad)?;
            entradas.push((p, bases[i], cargos[i], costo));
        }
        entradas.sort_by_key(|(p, _, _, _)| (p.producto, p.linea));
        let referencia = format!("importacion-compra/{exp_id}");
        let motivo = format!("Liquidación importación {}", exp.numero);
        for (p, base, gasto, costo) in entradas {
            let ignorar = db.sql(
                "ON DUPLICATE KEY UPDATE id=id",
                "ON CONFLICT (id_empresa,id_producto,id_bodega) DO NOTHING",
            );
            db.exec_drop(&format!("INSERT INTO inv_existencias(id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (?,?,?,0,0) {ignorar}"),(a.empresa,p.producto,exp.bodega))?;
            let op = movimientos::reponer(
                db,
                Movimiento {
                    empresa: a.empresa,
                    usuario: a.usuario,
                    producto: p.producto,
                    bodega: exp.bodega,
                    cantidad: p.cantidad,
                    motivo: &motivo,
                    referencia: &referencia,
                },
                costo,
            )
            .map_err(compatibilidad)?;
            db.exec_drop("INSERT INTO com_partidas_importacion(id_empresa,id_importacion,id_linea_orden,id_producto,cantidad,costo_mercaderia,costo_gastos,costo_unitario,id_operacion) VALUES (?,?,?,?,?,?,?,?,?)",(a.empresa,exp_id,p.linea,p.producto,p.cantidad,base,gasto,costo,op))?;
        }
        let mut partidas = vec![(inventario, base + gastos, 0)];
        partidas.extend(haber.into_iter().map(|(cuenta, monto)| (cuenta, 0, monto)));
        let asiento = compra::publicar_asiento_con_origen(
            db,
            a.empresa,
            a.usuario,
            exp_id,
            dia,
            &motivo,
            partidas,
            "comercial.importacion-liquidacion",
        )
        .map_err(compatibilidad)?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE com_importaciones_compra SET estado='liquidada',fecha_liquidacion=?,id_asiento=?,liquidado_por=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(dia,asiento,a.usuario,a.empresa,a.sucursal,exp_id))?;
        Ok(())
    })
}

pub(super) fn retirar(
    db: &mut Conexion,
    a: Ambito,
    exp_id: u64,
    doc: u64,
    datos: &Value,
) -> Result<(), Error> {
    transaccion_empresa(db, a.empresa, |db| {
        let exp = expediente(db, a, exp_id, true)?;
        abierta(&exp)?;
        let d = documentos(db, a, exp_id)?
            .into_iter()
            .find(|d| d.id == doc)
            .ok_or(NO_ENCONTRADO)?;
        if d.tipo == "documentos" {
            db.exec_drop("DELETE FROM com_documentos_importacion WHERE id_empresa=? AND id_importacion=? AND id_documento=?",(a.empresa,exp_id,doc))?;
            return Ok(());
        }
        if d.anulado {
            return Err(Error::Conflicto("La factura ya fue anulada."));
        }
        if db.exec_first::<u64,_>("SELECT p.id FROM cb_operaciones p WHERE p.id_empresa=? AND p.id_factura_compra=? AND p.id_reversa_de IS NULL AND NOT EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=p.id_empresa AND r.id_reversa_de=p.id) LIMIT 1",(a.empresa,doc))?.is_some(){return Err(Error::Conflicto("Revierte primero los pagos vigentes."));}
        let motivo = texto(datos, "motivo", 250)?;
        let (hoy, _) = fecha(db)?;
        if !super::anulacion::revertir_asiento(db, a.empresa, a.usuario, &hoy, doc, motivo)
            .map_err(compatibilidad)?
        {
            return Err(Error::Conflicto("La factura requiere su asiento original."));
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE com_documentos SET anulado_at={marca},id_usuario_anulacion=?,motivo_anulacion=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(a.usuario,motivo,a.empresa,a.sucursal,doc))?;
        Ok(())
    })
}
pub(super) fn cancelar(db: &mut Conexion, a: Ambito, exp_id: u64) -> Result<(), Error> {
    transaccion_empresa(db, a.empresa, |db| {
        let exp = expediente(db, a, exp_id, true)?;
        abierta(&exp)?;
        if documentos(db, a, exp_id)?.iter().any(|d| !d.anulado) {
            return Err(Error::Conflicto(
                "Retira o revierte los documentos vigentes antes de cancelar.",
            ));
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE com_importaciones_compra SET estado='cancelada',updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(a.empresa,a.sucursal,exp_id))?;
        Ok(())
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    #[test]
    fn reparto_conserva_centavos() {
        assert_eq!(repartir(&[1, 1, 1], 100), vec![33, 33, 34]);
        assert_eq!(repartir(&[200, 300], 1051), vec![420, 631]);
        assert_eq!(costo_unitario(1000, 500).unwrap(), 50000);
    }
}
