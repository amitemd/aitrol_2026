use std::{collections::BTreeMap, fmt::Write, path::Path};

use aitrol::fiscal::{self, IdentidadElectronica, TipoDocumento};
use serde_json::{Value, json};

use super::{
    compra::{Error, PAGOS, campo, importe, numero, partida, publicar_asiento, requerido, texto},
    dominio::Ambito,
    venta::{Fiscal, TARIFAS, identidad},
};
use crate::{
    modulos::{configuracion::{empresas::firma, persistencia::marca}, empresas::insertar_id},
    persistencia::{Conexion, Consulta},
};

pub const RUTA_RETENCION_COMPRA: &str = "/compras/retenciones";
pub const RUTA_RETENCION_VENTA: &str = "/ventas/retenciones";

use crate::modulos::configuracion::formularios::predeterminados::{self, Base};

pub(super) fn guardar_recibida(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    datos: &Value,
) -> Result<u64, Error> {
    guardar_recibida_interna(db,ambito,usuario,hoy,datos,None)
}

pub(super) fn importar_recibida(db:&mut Conexion,ambito:&Ambito,usuario:u64,hoy:&str,contenido:&str,consultada:Option<&str>,origen:Option<u64>)->Result<u64,Error>{
    let xml=super::xml_retencion::leer(contenido,consultada)?;
    let datos=json!({"numero":xml.numero,"fecha":xml.fecha,"id_documento_origen":origen,"lineas":xml.lineas});
    guardar_recibida_interna(db,ambito,usuario,hoy,&datos,Some(&xml))
}

fn guardar_recibida_interna(db:&mut Conexion,ambito:&Ambito,usuario:u64,hoy:&str,datos:&Value,importada:Option<&super::xml_retencion::Recibida>)->Result<u64,Error>{
    let datos = datos.as_object().ok_or_else(|| campo("retencion", "Completa la retención."))?;
    let numero = requerido(datos, "numero", 60)?;
    let fecha = requerido(datos, "fecha", 10)?;
    if !fiscal::fecha_iso_valida(fecha) || fecha > hoy || fecha[..4].parse() != Ok(ambito.periodo) {
        return Err(campo("fecha", "Elige una fecha del ejercicio seleccionado hasta el día de hoy."));
    }
    let origen = importe(datos, "id_documento_origen", 0, 1, i64::MAX as u64, importada.is_some())?;
    let observacion = texto(datos, "observacion", 500)?;
    let filas = datos.get("lineas").and_then(Value::as_array).filter(|f| (1..=100).contains(&f.len()))
        .ok_or_else(|| campo("lineas", "Agrega entre una y cien líneas de retención."))?;
    db.escritura(|db| {
        super::compra::bloquear_contexto(db, ambito)?;
        let empresa = ambito.empresa;
        let sucursal = ambito.sucursal;
        let origen=if let Some(xml)=importada {
            let ruc:String=db.exec_first("SELECT ruc FROM erp_empresas WHERE id=?",(empresa,))?.ok_or(Error::Conflicto("Selecciona la empresa."))?;
            if xml.retenido!=ruc {return Err(campo("xml_retencion","La retención corresponde a otro contribuyente."));}
            let registro:Option<(u64,String,Option<String>)>=db.exec_first("SELECT d.id,p.identificacion,d.datos_factura FROM com_documentos d JOIN erp_clientes c ON c.id=d.id_cliente AND c.id_empresa=d.id_empresa JOIN personas p ON p.id=c.id_persona WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='ventas' AND d.tipo='documentos' AND d.anulado_at IS NULL AND d.numero=? AND d.fecha=? AND (?=0 OR d.id=?) FOR UPDATE",
                (empresa,sucursal,&xml.factura,&xml.fecha_factura,origen.unwrap_or(0),origen.unwrap_or(0)))?;
            let (id,identificacion,fiscal)=registro.ok_or_else(||campo("id_documento_origen","La factura de sustento no coincide con una venta vigente de esta sucursal."))?;
            let fiscal:Value=fiscal.as_deref().map(serde_json::from_str).transpose().map_err(|_|campo("xml_retencion","Los datos fiscales de la factura no son válidos."))?.unwrap_or_default();
            let identificacion=fiscal["cliente"]["identificacion"].as_str().unwrap_or(&identificacion);
            if identificacion!=xml.emisor && format!("{identificacion}001")!=xml.emisor || (!xml.clave_factura.is_empty()&&fiscal["clave_acceso"].as_str().is_some_and(|c|c!=xml.clave_factura)) {
                return Err(campo("xml_retencion","El emisor o la clave de la factura no coincide con la venta."));
            }
            id
        } else {origen.ok_or_else(||campo("id_documento_origen","Selecciona una factura de venta."))?};
        let fecha_sql = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
        let factura: Option<(u64, String, String, u64, u64, u64)> = db.exec_first(
            format!("SELECT id_cliente,tercero,{fecha_sql},subtotal,impuesto,total FROM com_documentos
                WHERE id_empresa = ? AND id_sucursal = ? AND id = ? AND modulo = 'ventas' AND tipo = 'documentos'
                AND id_cliente IS NOT NULL AND anulado_at IS NULL AND fecha >= ? FOR UPDATE"),
            (empresa, sucursal, origen, format!("{}-01-01", ambito.periodo)),
        )?;
        let (cliente, tercero, fecha_factura, subtotal, impuesto, valor) = factura.ok_or_else(|| {
            campo("id_documento_origen", "Selecciona una factura de venta vigente del ejercicio y la sucursal activos.")
        })?;
        if fecha < fecha_factura.as_str() {
            return Err(campo("fecha", "La retención debe tener fecha igual o posterior a la factura."));
        }
        let duplicada: Option<u64> = db.exec_first("SELECT id FROM com_documentos
            WHERE id_empresa = ? AND modulo = 'ventas' AND tipo = 'retenciones' AND id_cliente = ? AND numero = ? LIMIT 1",
            (empresa, cliente, numero))?;
        if duplicada.is_some() {
            return Err(campo("numero", "Ya se registró una retención de este cliente con ese número."));
        }
        let mut lineas = Vec::with_capacity(filas.len());
        let mut total = 0u64;
        for (i, fila) in filas.iter().enumerate() {
            let invalidar = |nombre, mensaje| campo(format!("lineas.{i}.{nombre}"), mensaje);
            let datos = fila.as_object().ok_or_else(|| invalidar("descripcion", "Revisa esta línea."))?;
            let preparar = || {
                let descripcion = requerido(datos, "descripcion", 255)?;
                let codigo = requerido(datos, "codigo_retencion", 32)?;
                let tipo = requerido(datos, "tipo_retencion", 5)?;
                let base_factura = match tipo { "renta" => subtotal, "iva" => impuesto, "otra" if importada.is_some()=>valor, _ => 0 };
                let base=if importada.is_some(){importe(datos,"base_retencion",2,1,base_factura,false)?.unwrap()}else{base_factura};
                if base == 0 {
                    return Err(campo("tipo_retencion", "La factura de origen no tiene base para este tipo de retención."));
                }
                let tasa = importe(datos, "porcentaje_retencion", 2, if importada.is_some(){0}else{1}, 10_000, false)?.unwrap();
                let retenido = ((u128::from(base) * u128::from(tasa) + 5000) / 10_000) as u64;
                if retenido == 0 && importada.is_none() {
                    return Err(campo("porcentaje_retencion", "El importe retenido debe ser al menos 0.01."));
                }
                Ok((descripcion, Linea { tipo, codigo, tasa, base, retenido }))
            };
            let linea = preparar().map_err(|e| match e {
                Error::Campo(clave, mensaje) => campo(format!("lineas.{i}.{clave}"), mensaje),
                e => e,
            })?;
            total = total.checked_add(linea.1.retenido).filter(|n| *n <= i64::MAX as u64)
                .ok_or_else(|| campo("lineas", "El total de la retención excede el importe permitido."))?;
            lineas.push(linea);
        }
        validar_saldo(db, ambito, "ventas", origen, valor, total)?;
        let mut fiscal = importada.map_or(Value::Null,|xml|xml.fiscal.clone());
        predeterminados::capturar(db, empresa, usuario, Base::RetencionVenta, datos, &mut fiscal)
            .map_err(super::compra::error_formulario)?;
        let marca = marca(db);
        let id = insertar_id(db, &format!("INSERT INTO com_documentos
            (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_cliente,tercero,fecha,id_documento_origen,subtotal,
             impuesto,total,observacion,id_usuario_creacion,datos_factura,created_at,updated_at)
            VALUES (?,?,'ventas','retenciones',?,?,?,?,?,?,?,0,?,?,?,?,{marca},{marca})"),
            mysql::Params::Positional(vec![empresa.into(),sucursal.into(),numero.into(),cliente.into(),cliente.into(),
                tercero.into(),fecha.into(),origen.into(),total.into(),total.into(),observacion.into(),usuario.into(),
                fiscal.as_object().map(|_| fiscal.to_string()).into()]))?;
        for (descripcion, linea) in lineas {
            db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,descripcion,tipo_retencion,codigo_retencion,base_retencion,
                porcentaje_retencion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,?,?,?,1000,?,0,?,0,?)",
                (empresa,id,descripcion,linea.tipo,linea.codigo,linea.base,linea.tasa,linea.retenido * 100,linea.retenido,linea.retenido))?;
        }
        contabilizar(db, ambito, usuario, id, fecha, origen, &fecha_factura, total, numero, true)?;
        Ok(id)
    })
}
pub const SUSTENTOS: [(&str, &str); 6] = [
    ("01", "Crédito tributario de IVA"),
    ("02", "Costo o gasto para impuesto a la renta"),
    ("03", "Activo fijo con crédito tributario de IVA"),
    ("04", "Activo fijo como costo o gasto"),
    ("06", "Inventario con crédito tributario de IVA"),
    ("07", "Inventario como costo o gasto"),
];

struct Solicitud<'a> {
    origen: u64,
    fecha: &'a str,
    sustento: &'a str,
    relacionada: &'a str,
    iva_cero: Option<u64>,
    forma_pago: Option<&'a str>,
    observacion: Option<&'a str>,
    lineas: Vec<Linea<'a>>,
}

struct Linea<'a> {
    tipo: &'a str,
    codigo: &'a str,
    tasa: u64,
    base: u64,
    retenido: u64,
}

struct Compra {
    id: u64,
    codigo_doc: &'static str,
    proveedor: u64,
    identificacion: String,
    tipo_id: &'static str,
    nombre: String,
    numero: String,
    fecha: String,
    subtotal: u64,
    impuesto: u64,
    total: u64,
    fiscal: Value,
}

struct Emisor {
    ruc: String,
    razon_social: String,
    matriz: String,
    sucursal: Option<String>,
}

pub struct Guardada {
    pub id: u64,
    pub identidad: IdentidadElectronica,
    pub total: u64,
    pub asiento: Option<u64>,
}

fn validar<'a>(datos: &'a Value, ambito: &Ambito, hoy: &str) -> Result<Solicitud<'a>, Error> {
    let datos = datos
        .as_object()
        .ok_or_else(|| campo("retencion", "Completa la retención."))?;
    let fecha = requerido(datos, "fecha", 10)?;
    if !fiscal::fecha_iso_valida(fecha) || fecha > hoy || fecha[..4].parse() != Ok(ambito.periodo) {
        return Err(campo(
            "fecha",
            "Elige una fecha del ejercicio seleccionado hasta el día de hoy.",
        ));
    }
    let sustento = requerido(datos, "codigo_sustento", 2)?;
    if !SUSTENTOS.iter().any(|(codigo, _)| *codigo == sustento) {
        return Err(campo(
            "codigo_sustento",
            "Selecciona un sustento tributario válido.",
        ));
    }
    let relacionada = requerido(datos, "parte_relacionada", 2)?;
    if !matches!(relacionada, "SI" | "NO") {
        return Err(campo(
            "parte_relacionada",
            "Indica si el proveedor es parte relacionada.",
        ));
    }
    let forma_pago = texto(datos, "forma_pago", 2)?;
    if forma_pago.is_some_and(|pago| !PAGOS.iter().any(|(codigo, _)| *codigo == pago)) {
        return Err(campo("forma_pago", "Selecciona una forma de pago válida."));
    }
    let iva_cero = importe(datos, "iva_cero", 0, 0, 7, true)?;
    if iva_cero.is_some_and(|codigo| !matches!(codigo, 0 | 6 | 7)) {
        return Err(campo(
            "iva_cero",
            "Selecciona el tratamiento de IVA para las líneas sin impuesto.",
        ));
    }
    let origen = importe(datos, "id_documento_origen", 0, 1, i64::MAX as u64, false)?.unwrap();
    let observacion = texto(datos, "observacion", 500)?;
    let filas = datos
        .get("lineas")
        .and_then(Value::as_array)
        .filter(|v| (1..=100).contains(&v.len()))
        .ok_or_else(|| campo("lineas", "Agrega entre una y cien líneas de retención."))?;
    let lineas = filas
        .iter()
        .enumerate()
        .map(|(i, fila)| {
            let resultado = (|| {
                let fila = fila
                    .as_object()
                    .filter(|m| {
                        m.keys().all(|k| {
                            matches!(
                                k.as_str(),
                                "tipo_retencion"
                                    | "codigo_retencion"
                                    | "porcentaje_retencion"
                                    | "base_retencion"
                            )
                        })
                    })
                    .ok_or_else(|| campo("datos", "Revisa los campos de esta línea."))?;
                let tipo = requerido(fila, "tipo_retencion", 5)?;
                if !matches!(tipo, "renta" | "iva") {
                    return Err(campo("tipo_retencion", "Selecciona Renta o IVA."));
                }
                let codigo = requerido(fila, "codigo_retencion", 5)?;
                if !codigo
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                {
                    return Err(campo(
                        "codigo_retencion",
                        "Ingresa un código de retención válido.",
                    ));
                }
                let tasa = importe(fila, "porcentaje_retencion", 2, 0, 10_000, false)?.unwrap();
                Ok(Linea {
                    tipo,
                    codigo,
                    tasa,
                    base: 0,
                    retenido: 0,
                })
            })();
            resultado.map_err(|error| match error {
                Error::Campo(clave, mensaje) => campo(format!("lineas.{i}.{clave}"), mensaje),
                error => error,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Solicitud {
        origen,
        fecha,
        sustento,
        relacionada,
        iva_cero,
        forma_pago,
        observacion,
        lineas,
    })
}

pub fn guardar(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    config: Fiscal,
    datos: &Value,
    proyecto: &Path,
) -> Result<Guardada, Error> {
    let solicitud = validar(datos, ambito, hoy)?;
    let entrada = datos.as_object().ok_or_else(|| campo("retencion", "Completa la retención."))?;
    db.escritura(|db| registrar(db, ambito, usuario, config, solicitud, entrada, proyecto))
}

fn registrar(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    config: Fiscal,
    mut solicitud: Solicitud<'_>,
    entrada: &serde_json::Map<String, Value>,
    proyecto: &Path,
) -> Result<Guardada, Error> {
    let empresa = ambito.empresa;
    let emisor = obtener_emisor(db, ambito)?;
    let config = Fiscal {
        ambiente: crate::modulos::configuracion::empresas::ambiente_sri(db, empresa, config.ambiente)?,
        ..config
    };
    let compra = obtener_compra(db, ambito, solicitud.origen)?;
    if solicitud.fecha < compra.fecha.as_str() {
        return Err(campo(
            "fecha",
            "La retención debe tener fecha igual o posterior a la compra.",
        ));
    }
    calcular_lineas(db, &mut solicitud, &compra)?;
    if compra.codigo_doc=="03" && compra.impuesto>0 {
        let entero=db.sql("SIGNED","BIGINT");
        let previo:u64=db.exec_first(format!("SELECT CAST(COALESCE(SUM(l.total),0) AS {entero})
            FROM com_documentos r JOIN com_lineas l ON l.id_empresa=r.id_empresa AND l.id_documento=r.id
            WHERE r.id_empresa=? AND r.id_sucursal=? AND r.modulo='compras' AND r.tipo='retenciones'
            AND r.id_documento_origen=? AND r.anulado_at IS NULL AND l.tipo_retencion='iva'"),
            (empresa,ambito.sucursal,solicitud.origen))?.unwrap_or_default();
        let nuevo:u64=solicitud.lineas.iter().filter(|linea|linea.tipo=="iva").map(|linea|linea.retenido).sum();
        if previo.checked_add(nuevo)!=Some(compra.impuesto) {
            return Err(campo("lineas","La retención de una liquidación de compra debe cubrir el 100 % del IVA causado."));
        }
    }
    let total: u64 = solicitud.lineas.iter().map(|fila| fila.retenido).sum();
    validar_saldo(db, ambito, "compras", solicitud.origen, compra.total, total)?;
    let impuestos = impuestos_sustento(db, empresa, &emisor.ruc, &compra, solicitud.iva_cero)?;
    let pagos = pagos_sustento(&compra, solicitud.forma_pago)?;
    let identidad = identidad(
        db,
        ambito,
        solicitud.fecha,
        &emisor.ruc,
        config,
        TipoDocumento::Retencion,
    )?;
    let xml = xml_ats(
        &solicitud,
        &compra,
        &emisor,
        &identidad,
        config.ambiente,
        &impuestos,
        &pagos,
    );
    firma::validar_xml(proyecto, "comprobanteRetencion", &xml, false)
        .map_err(super::compra::error_formulario)?;
    let mut fiscal = json!({
        "numero":identidad.numero,"clave_acceso":identidad.clave_acceso,"ambiente":config.ambiente.to_string(),
        "tipo_emision":"1","xml_retencion":xml,"estado_retencion":"Generada · pendiente de firma y envío"
    });
    predeterminados::capturar(db, empresa, usuario, Base::RetencionCompra, entrada, &mut fiscal)
        .map_err(super::compra::error_formulario)?;
    let marca = marca(db);
    let id = insertar_id(db, &format!("INSERT INTO com_documentos
        (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_proveedor,tercero,fecha,id_documento_origen,subtotal,
         impuesto,total,observacion,datos_factura,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?,'compras','retenciones',?,0,?,?,?,?,?,0,?,?,?,?,{marca},{marca})"),
        mysql::Params::Positional(vec![empresa.into(),ambito.sucursal.into(),(&identidad.numero).into(),
          compra.proveedor.into(),compra.nombre.into(),solicitud.fecha.into(),solicitud.origen.into(),total.into(),total.into(),
          solicitud.observacion.into(),fiscal.to_string().into(),usuario.into()]))?;
    for linea in &solicitud.lineas {
        db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,descripcion,tipo_retencion,codigo_retencion,base_retencion,
          porcentaje_retencion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,?,?,?,1000,?,0,?,0,?)",
          (empresa,id,format!("Retención {} {}",linea.tipo.to_ascii_uppercase(),linea.codigo),linea.tipo,linea.codigo,
            linea.base,linea.tasa,linea.retenido * 100,linea.retenido,linea.retenido))?;
    }
    let asiento = contabilizar(
        db,
        ambito,
        usuario,
        id,
        solicitud.fecha,
        solicitud.origen,
        &compra.fecha,
        total,
        &identidad.numero,
        false,
    )?;
    Ok(Guardada {
        id,
        identidad,
        total,
        asiento,
    })
}

fn obtener_emisor(db: &mut Conexion, ambito: &Ambito) -> Result<Emisor, Error> {
    let (ruc, razon_social, matriz): (String,String,String) = db.exec_first("SELECT ruc,razon_social,COALESCE(direccion,'')
        FROM erp_empresas WHERE id = ? AND activo AND NOT configuracion_inicial_pendiente AND deleted_at IS NULL FOR UPDATE",
        (ambito.empresa,))?.filter(|(ruc, razon, dir): &(String,String,String)| digitos(ruc, 13)
            && !razon.trim().is_empty() && !dir.trim().is_empty()).ok_or_else(||
            campo("emisor", "Completa el RUC, la razón social y la dirección de la empresa."))?;
    let sucursal: Option<String> = db.exec_first(
        "SELECT COALESCE(direccion,'') FROM erp_sucursales WHERE id_empresa = ? AND id = ? FOR UPDATE",
        (ambito.empresa, ambito.sucursal),
    )?;
    let sucursal =
        sucursal.ok_or_else(|| campo("emisor", "Selecciona una sucursal de tu empresa."))?;
    Ok(Emisor {
        ruc,
        razon_social,
        matriz,
        sucursal: (!sucursal.is_empty()).then_some(sucursal),
    })
}

fn obtener_compra(db: &mut Conexion, ambito: &Ambito, id: u64) -> Result<Compra, Error> {
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let compra: Option<(Option<u64>,String,String,u64,u64,u64,Option<String>,String)> = db.exec_first(format!("SELECT id_proveedor,numero,{fecha},
        subtotal,impuesto,total,datos_factura,tipo FROM com_documentos WHERE id_empresa = ? AND id_sucursal = ? AND id = ?
        AND modulo = 'compras' AND tipo IN ('documentos','liquidaciones') AND anulado_at IS NULL FOR UPDATE"),
        (ambito.empresa,ambito.sucursal,id))?;
    let (id_proveedor, numero, fecha, subtotal, impuesto, total, fiscal, tipo_documento) =
        compra.ok_or_else(|| {
            campo(
                "id_documento_origen",
                "Selecciona una factura de compra vigente de esta sucursal.",
            )
        })?;
    let id_proveedor = id_proveedor.ok_or_else(|| {
        campo(
            "id_documento_origen",
            "La factura de sustento debe tener un proveedor.",
        )
    })?;
    let proveedor: Option<(String, String, String)> = db.exec_first(
        "SELECT nombre,tipo_identificacion,identificacion FROM erp_proveedores
        WHERE id_empresa = ? AND id = ? AND deleted_at IS NULL FOR UPDATE",
        (ambito.empresa, id_proveedor),
    )?;
    let invalido = || {
        campo(
            "id_documento_origen",
            "Completa la identificación fiscal del proveedor.",
        )
    };
    let (nombre, tipo, identificacion) = proveedor.ok_or_else(invalido)?;
    let tipo_id = match tipo.as_str() {
        "ruc" if digitos(&identificacion, 13) => "04",
        "cedula" if digitos(&identificacion, 10) => "05",
        "pasaporte"
            if (1..=20).contains(&identificacion.len())
                && identificacion.bytes().all(|c| c.is_ascii_alphanumeric()) =>
        {
            "06"
        }
        _ => return Err(invalido()),
    };
    let mut fiscal: Value =
        serde_json::from_str(fiscal.as_deref().unwrap_or("{}")).map_err(|_| {
            campo(
                "id_documento_origen",
                "Revisa los datos fiscales de la factura de sustento.",
            )
        })?;
    if tipo_documento=="liquidaciones" && fiscal["reembolso"].is_object() {
        return Err(campo("id_documento_origen", "La liquidación de reembolso al empleado no genera retención sobre el reembolso. Revisa las retenciones de los comprobantes originales cuando correspondan."));
    }
    let mut numero = numero.replace('-', "");
    if let Some(serie) = fiscal::numero_de_compra(&numero) {
        if fiscal["clave_acceso"].is_null() {
            if !fiscal.is_object() {
                fiscal = json!({});
            }
            fiscal["clave_acceso"] = json!(&numero);
        }
        numero = serie.replace('-', "");
    }
    if !digitos(&numero, 15) || !fiscal::fecha_iso_valida(&fecha) {
        return Err(campo(
            "id_documento_origen",
            "La factura de sustento debe tener fecha y número de comprobante de 15 dígitos válidos.",
        ));
    }
    Ok(Compra {
        id,
        codigo_doc: if tipo_documento=="liquidaciones" {"03"} else {"01"},
        proveedor: id_proveedor,
        identificacion,
        tipo_id,
        nombre,
        numero,
        fecha,
        subtotal,
        impuesto,
        total,
        fiscal,
    })
}

fn calcular_lineas(
    db: &mut Conexion,
    solicitud: &mut Solicitud<'_>,
    compra: &Compra,
) -> Result<(), Error> {
    let valor = db.sql("CAST(porcentaje AS CHAR)", "CAST(porcentaje AS TEXT)");
    for (i, linea) in solicitud.lineas.iter_mut().enumerate() {
        let vigente: Option<String> = db.exec_first(format!("SELECT COALESCE({valor},'') FROM sri_codigos_retencion
            WHERE tipo = ? AND codigo = ? AND vigente_desde <= ? AND (vigente_hasta IS NULL OR vigente_hasta >= ?)
            ORDER BY vigente_desde DESC LIMIT 1"),
            (linea.tipo,linea.codigo,solicitud.fecha,solicitud.fecha))?;
        if let Some(tasa) = vigente.filter(|tasa| !tasa.is_empty()) {
            if numero(Some(&json!(&tasa)), 2) != Some(linea.tasa) {
                return Err(campo(
                    format!("lineas.{i}.porcentaje_retencion"),
                    format!(
                        "El código {} tiene una retención vigente de {tasa} %.",
                        linea.codigo
                    ),
                ));
            }
        }
        linea.base = if linea.tipo == "iva" {
            compra.impuesto
        } else {
            compra.subtotal
        };
        linea.retenido = ((u128::from(linea.base) * u128::from(linea.tasa) + 5000) / 10_000) as u64;
        if linea.retenido == 0 && linea.tasa != 0 {
            return Err(campo(
                format!("lineas.{i}.porcentaje_retencion"),
                "El importe retenido debe ser al menos 0.01.",
            ));
        }
    }
    Ok(())
}

fn validar_saldo(
    db: &mut Conexion,
    ambito: &Ambito,
    modulo: &str,
    origen: u64,
    valor: u64,
    retencion: u64,
) -> Result<(), Error> {
    let aplicada=super::nota_debito::aplicada_sql(db,"n");
    let documentos: Vec<(String,u64)> = db.exec(format!("SELECT tipo,total FROM com_documentos n WHERE id_empresa = ? AND id_sucursal = ?
        AND modulo = ? AND id_documento_origen = ? AND anulado_at IS NULL AND (tipo<>'notas-debito' OR {aplicada}) ORDER BY id FOR UPDATE"),
        (ambito.empresa,ambito.sucursal,modulo,origen))?;
    let mut neto = i128::from(valor);
    let mut retenido = i128::from(retencion);
    for (tipo, total) in documentos {
        match tipo.as_str() {
            "notas-debito" => neto += i128::from(total),
            "notas-credito" => neto -= i128::from(total),
            "retenciones" => retenido += i128::from(total),
            _ => {}
        }
    }
    if neto < retenido {
        return Err(campo(
            "lineas",
            "El importe retenido supera el saldo del comprobante de sustento.",
        ));
    }
    Ok(())
}

#[derive(Default)]
struct Impuesto {
    base: u64,
    iva: u64,
    tasa: u64,
}

fn impuestos_sustento(
    db: &mut Conexion,
    empresa: u64,
    ruc: &str,
    compra: &Compra,
    iva_cero: Option<u64>,
) -> Result<BTreeMap<u64, Impuesto>, Error> {
    let importada = compra.fiscal["xml_recibido"]
        .as_str()
        .filter(|xml| !xml.is_empty())
        .map(|xml| super::xml_compra::leer(xml, ruc))
        .transpose()?;
    let filas: Vec<(u64,u64,u64)> = db.exec("SELECT tasa,subtotal,impuesto FROM com_lineas WHERE id_empresa = ? AND id_documento = ? ORDER BY id",
        (empresa,compra.id))?;
    if filas.is_empty() {
        return Err(campo(
            "id_documento_origen",
            "La factura de sustento debe tener líneas registradas.",
        ));
    }
    if importada
        .as_ref()
        .is_some_and(|factura| factura.lineas.len() != filas.len())
    {
        return Err(campo(
            "id_documento_origen",
            "El detalle registrado difiere del XML de la compra.",
        ));
    }
    let mut impuestos = BTreeMap::<u64, Impuesto>::new();
    for (indice, (tasa, base, iva)) in filas.into_iter().enumerate() {
        let codigo = if let Some(factura) = &importada {
            let linea = &factura.lineas[indice];
            if (linea.tasa,linea.subtotal,linea.impuesto) != (tasa,base,iva) {
                return Err(campo("id_documento_origen", "Los importes registrados difieren del XML de la compra."));
            }
            linea.iva_codigo
        } else if compra.codigo_doc=="03" {
            compra.fiscal["lineas"].get(indice).and_then(|linea|linea["iva_codigo"].as_u64())
        } else if tasa == 0 {
            iva_cero
        } else {
            TARIFAS.iter().find(|(_, nominal)| nominal * 100 == tasa).map(|(codigo, _)| *codigo)
        }
        .ok_or_else(|| {
            campo(
                "iva_cero",
                "Indica el tratamiento del IVA 0 % de la compra manual o revisa el código de IVA del sustento.",
            )
        })?;
        let agregado = impuestos.entry(codigo).or_default();
        agregado.base += base;
        agregado.iva += iva;
        agregado.tasa = tasa;
    }
    Ok(impuestos)
}

fn pagos_sustento(
    compra: &Compra,
    alternativa: Option<&str>,
) -> Result<Vec<(String, String)>, Error> {
    if let Some(pagos) = compra.fiscal["pagos"]
        .as_array()
        .filter(|pagos| !pagos.is_empty())
    {
        return pagos
            .iter()
            .map(|pago| {
                let codigo = pago["codigo"]
                    .as_str()
                    .filter(|c| PAGOS.iter().any(|(valido, _)| valido == c));
                let importe = numero(pago.get("importe"), 2);
                codigo
                    .zip(importe)
                    .map(|(c, i)| (c.to_owned(), decimal(i)))
                    .ok_or_else(|| {
                        campo(
                            "forma_pago",
                            "Revisa los datos de pago del comprobante de sustento.",
                        )
                    })
            })
            .collect();
    }
    let codigo = compra.fiscal["forma_pago"]
        .as_str()
        .or(alternativa)
        .filter(|c| PAGOS.iter().any(|(valido, _)| valido == c))
        .ok_or_else(|| {
            campo(
                "forma_pago",
                "Indica la forma de pago del comprobante de sustento.",
            )
        })?;
    Ok(vec![(codigo.to_owned(), decimal(compra.total))])
}

fn contabilizar(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    id: u64,
    fecha_retencion: &str,
    origen: u64,
    fecha_origen: &str,
    total: u64,
    numero: &str,
    venta: bool,
) -> Result<Option<u64>, Error> {
    if total == 0 {
        return Ok(None);
    }
    let fecha = db.sql("CAST(fecha_inicio AS CHAR)", "CAST(fecha_inicio AS TEXT)");
    let config: Option<(bool, Option<String>, String)> = db.exec_first(
        format!(
            "SELECT activa,{fecha},reglas FROM co_integraciones
        WHERE id_empresa = ? FOR UPDATE"
        ),
        (ambito.empresa,),
    )?;
    let Some((true, inicio, reglas)) = config else {
        return Ok(None);
    };
    let inicio = inicio.ok_or_else(|| {
        campo(
            "contabilidad",
            "Configura la fecha de inicio de la contabilización automática.",
        )
    })?;
    if fecha_retencion < inicio.as_str() {
        return Ok(None);
    }
    let asiento: Option<u64> = db.exec_first(
        "SELECT id FROM co_asientos WHERE id_empresa = ? AND origen = 'comercial.documento'
        AND id_origen = ?",
        (ambito.empresa, origen),
    )?;
    if asiento.is_none() && fecha_origen >= inicio.as_str() {
        return Err(Error::Conflicto(
            "La factura de sustento aún no tiene un asiento contable.",
        ));
    }
    let reglas: Value = serde_json::from_str(&reglas).map_err(|_| {
        campo(
            "contabilidad",
            "Revisa las reglas de contabilización automática.",
        )
    })?;
    let mut partidas = Vec::with_capacity(2);
    let (debito, credito, modulo) = if venta {
        ("retencion_ventas", "clientes", "Ventas")
    } else {
        ("proveedores", "retencion_compras", "Compras")
    };
    partidas.extend(partida(&reglas, debito, total, false)?);
    partidas.extend(partida(&reglas, credito, total, true)?);
    publicar_asiento(
        db,
        ambito.empresa,
        usuario,
        id,
        fecha_retencion,
        &format!("{modulo} · {numero}"),
        partidas,
    )
    .map(Some)
}

fn digitos(texto: &str, cantidad: usize) -> bool {
    texto.len() == cantidad && texto.bytes().all(|c| c.is_ascii_digit())
}

fn decimal(valor: u64) -> String {
    format!("{}.{:02}", valor / 100, valor % 100)
}

fn fecha_xml(fecha: &str) -> String {
    format!("{}/{}/{}", &fecha[8..], &fecha[5..7], &fecha[..4])
}

fn elemento(xml: &mut String, etiqueta: &str, valor: &str) {
    if valor.trim().is_empty() {
        return;
    }
    write!(xml, "<{etiqueta}>").unwrap();
    for c in valor.chars() {
        match c {
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '"' => xml.push_str("&quot;"),
            '\'' => xml.push_str("&apos;"),
            '\t' | '\n' | '\r' => xml.push(c),
            c if c >= '\u{20}' && !matches!(c, '\u{fffe}' | '\u{ffff}') => xml.push(c),
            _ => {}
        }
    }
    write!(xml, "</{etiqueta}>").unwrap();
}

pub(super) fn ejemplo_certificacion(emisor:&super::xml::Nodo<'_>,proveedor:&super::xml::Nodo<'_>,numero:&str,fecha:&str,clave:&str,hoy:&str,identidad:&IdentidadElectronica)->String {
    let emisor=Emisor{ruc:emisor.valor("ruc").into(),razon_social:emisor.valor("razonSocial").into(),matriz:emisor.valor("dirMatriz").into(),sucursal:None};
    let compra=Compra{id:0,codigo_doc:"03",proveedor:0,identificacion:proveedor.valor("identificacionProveedor").into(),tipo_id:"06",nombre:proveedor.valor("razonSocialProveedor").into(),
        numero:numero.replace("-",""),fecha:fecha.into(),subtotal:100,impuesto:15,total:115,fiscal:json!({"clave_acceso":clave})};
    let solicitud=Solicitud{origen:0,fecha:hoy,sustento:"01",relacionada:"NO",iva_cero:None,forma_pago:Some("01"),observacion:None,
        lineas:vec![Linea{tipo:"iva",codigo:"3",tasa:10000,base:15,retenido:15}]};
    xml_ats(&solicitud,&compra,&emisor,identidad,1,&BTreeMap::from([(4,Impuesto{base:100,iva:15,tasa:1500})]),&[("01".into(),"1.15".into())])
}

fn xml_ats(
    solicitud: &Solicitud<'_>,
    compra: &Compra,
    emisor: &Emisor,
    identidad: &IdentidadElectronica,
    ambiente: u8,
    impuestos: &BTreeMap<u64, Impuesto>,
    pagos: &[(String, String)],
) -> String {
    let numero = &identidad.numero;
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><comprobanteRetencion id=\"comprobante\" version=\"2.0.0\"><infoTributaria>",
    );
    for (campo, valor) in [
        ("ambiente", ambiente.to_string().as_str()),
        ("tipoEmision", "1"),
        ("razonSocial", emisor.razon_social.as_str()),
        ("ruc", emisor.ruc.as_str()),
        ("claveAcceso", &identidad.clave_acceso),
        ("codDoc", "07"),
        ("estab", &numero[..3]),
        ("ptoEmi", &numero[4..7]),
        ("secuencial", &numero[8..]),
        ("dirMatriz", &emisor.matriz),
    ] {
        elemento(&mut xml, campo, valor);
    }
    xml.push_str("</infoTributaria><infoCompRetencion>");
    for (campo, valor) in [
        ("fechaEmision", fecha_xml(solicitud.fecha).as_str()),
        (
            "dirEstablecimiento",
            emisor.sucursal.as_deref().unwrap_or(""),
        ),
        ("tipoIdentificacionSujetoRetenido", compra.tipo_id),
        ("parteRel", solicitud.relacionada),
        ("razonSocialSujetoRetenido", &compra.nombre),
        ("identificacionSujetoRetenido", &compra.identificacion),
        (
            "periodoFiscal",
            format!("{}/{}", &solicitud.fecha[5..7], &solicitud.fecha[..4]).as_str(),
        ),
    ] {
        elemento(&mut xml, campo, valor);
    }
    xml.push_str("</infoCompRetencion><docsSustento><docSustento>");
    for (campo, valor) in [
        ("codSustento", solicitud.sustento),
        ("codDocSustento", compra.codigo_doc),
        ("numDocSustento", compra.numero.as_str()),
        ("fechaEmisionDocSustento", fecha_xml(&compra.fecha).as_str()),
        (
            "numAutDocSustento",
            compra.fiscal["clave_acceso"].as_str().unwrap_or(""),
        ),
        ("pagoLocExt", "01"),
        ("totalSinImpuestos", decimal(compra.subtotal).as_str()),
        ("importeTotal", decimal(compra.total).as_str()),
    ] {
        elemento(&mut xml, campo, valor);
    }
    xml.push_str("<impuestosDocSustento>");
    for (codigo, impuesto) in impuestos {
        xml.push_str("<impuestoDocSustento>");
        elemento(&mut xml, "codImpuestoDocSustento", "2");
        elemento(&mut xml, "codigoPorcentaje", &codigo.to_string());
        elemento(&mut xml, "baseImponible", &decimal(impuesto.base));
        elemento(&mut xml, "tarifa", &decimal(impuesto.tasa));
        elemento(&mut xml, "valorImpuesto", &decimal(impuesto.iva));
        xml.push_str("</impuestoDocSustento>");
    }
    xml.push_str("</impuestosDocSustento><retenciones>");
    for linea in &solicitud.lineas {
        xml.push_str("<retencion>");
        elemento(
            &mut xml,
            "codigo",
            if linea.tipo == "renta" { "1" } else { "2" },
        );
        elemento(&mut xml, "codigoRetencion", linea.codigo);
        elemento(&mut xml, "baseImponible", &decimal(linea.base));
        elemento(&mut xml, "porcentajeRetener", &decimal(linea.tasa));
        elemento(&mut xml, "valorRetenido", &decimal(linea.retenido));
        xml.push_str("</retencion>");
    }
    xml.push_str("</retenciones><pagos>");
    for (codigo, importe) in pagos {
        xml.push_str("<pago>");
        elemento(&mut xml, "formaPago", codigo);
        elemento(&mut xml, "total", importe);
        xml.push_str("</pago>");
    }
    xml.push_str("</pagos></docSustento></docsSustento></comprobanteRetencion>");
    xml
}
pub fn catalogo(
    db: &mut Conexion,
    filtros: &std::collections::HashMap<String, String>,
) -> Result<axum::response::Response, Error> {
    use axum::{Json, http::header, response::IntoResponse};
    let tipo = filtros
        .get("tipo")
        .map(String::as_str)
        .filter(|tipo| matches!(*tipo, "renta" | "iva" | "otra"))
        .ok_or_else(|| campo("tipo", "Elige el tipo de retención."))?;
    let fecha = filtros
        .get("fecha")
        .filter(|fecha| fiscal::fecha_iso_valida(fecha))
        .ok_or_else(|| campo("fecha", "Indica una fecha válida."))?;
    let termino = filtros.get("q").map_or("", |q| q.trim());
    let pagina = filtros
        .get("page")
        .map_or(Some(1), |p| p.parse::<u64>().ok())
        .filter(|p| (1..=1000).contains(p))
        .ok_or_else(|| campo("page", "Indica una página válida."))?;
    if termino.chars().count() > 80 {
        return Err(campo("q", "Busca con hasta 80 caracteres."));
    }
    let termino = termino
        .to_lowercase()
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_");
    let tasa = db.sql("CAST(porcentaje AS CHAR)", "CAST(porcentaje AS TEXT)");
    let filas: Vec<(String,String,Option<String>)> = db.exec(format!("SELECT codigo,descripcion,{tasa}
        FROM sri_codigos_retencion WHERE tipo = ? AND vigente_desde <= ? AND (vigente_hasta IS NULL OR vigente_hasta >= ?)
        AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(descripcion) LIKE ? ESCAPE '!')
        ORDER BY codigo,vigente_desde DESC LIMIT 16 OFFSET ?"),
        (tipo,fecha,fecha,format!("{termino}%"),format!("%{termino}%"),(pagina-1)*15))?;
    let mas = filas.len() > 15;
    let resultados: Vec<_> = filas.into_iter().take(15).map(|(codigo,descripcion,tasa)| {
        let texto = tasa.as_ref().map_or_else(|| "Tarifa variable".into(), |tasa| format!("{tasa} %"));
        json!({"id":codigo,"descripcion":descripcion,"text":format!("{codigo} · {descripcion} · {texto}"),"porcentaje":tasa})
    }).collect();
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"results":resultados,"pagination":{"more":mas}})),
    )
        .into_response())
}
#[cfg(test)]
mod pruebas {
    use super::*;

    fn solicitud() -> Value {
        json!({"id_documento_origen":30,"fecha":"2026-01-16","codigo_sustento":"02","parte_relacionada":"NO",
            "lineas":[{"tipo_retencion":"renta","codigo_retencion":"312","base_retencion":"999.00","porcentaje_retencion":"1.75"},
                      {"tipo_retencion":"iva","codigo_retencion":"9","porcentaje_retencion":"30"}]})
    }

    #[test]
    fn valida_campos_y_ignora_base_enviada() {
        let ambito = Ambito {
            empresa: 1,
            sucursal: 11,
            periodo: 2026,
        };
        let datos = solicitud();
        let validada = validar(&datos, &ambito, "2026-01-17").unwrap();
        assert_eq!((validada.lineas[0].tasa, validada.lineas[0].base), (175, 0));
        let mut datos = datos;
        datos.as_object_mut().unwrap().remove("lineas");
        assert!(
            matches!(validar(&datos,&ambito,"2026-01-17"),Err(Error::Campo(c,_)) if c == "lineas")
        );
        assert!(
            matches!(validar(&datos,&ambito,"2026-01-15"),Err(Error::Campo(c,_)) if c == "fecha")
        );
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    #[ignore = "requiere el esquema Laravel en el PostgreSQL local descartable aitrol_pruebas"]
    fn retencion_postgresql_guarda_xml_ats_asiento_y_revierte_fallos() {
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
            "sri_codigos_retencion",
            "com_documentos",
            "com_lineas",
            "co_integraciones",
            "co_periodos",
            "co_cuentas",
            "co_asientos",
            "co_lineas",
            "com_sri_consultas",
        ] {
            db.exec_drop(
                &format!("CREATE TEMP TABLE {tabla} (LIKE public.{tabla} INCLUDING ALL)"),
                (),
            )
            .unwrap();
        }
        for sql in [
            "INSERT INTO erp_empresas (id,ruc,razon_social,direccion,configuracion_inicial_pendiente)
                VALUES (1,'1000000000001','Emisor','Matriz',FALSE),(2,'1000000000002','Otra','Matriz',FALSE)",
            "INSERT INTO erp_sucursales (id,id_empresa,codigo,nombre,direccion,establecimiento_sri,punto_emision_sri)
                VALUES (11,1,'MATRIZ','Matriz','Quito','001','002'),(12,1,'SUR','Sur','Sur','001','003'),(21,2,'MATRIZ','Matriz','Otra','001','002')",
            "INSERT INTO erp_proveedores (id,id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo)
                VALUES (7,1,7,'ruc','1792049504001','Proveedor & Asociados',TRUE)",
            "INSERT INTO sri_codigos_retencion (tipo,codigo,descripcion,porcentaje,vigente_desde) VALUES
                ('renta','312','Bienes muebles',1.75,'2025-01-01'),('iva','9','IVA 30%',30,'2025-01-01')",
            "INSERT INTO com_documentos (id,id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_proveedor,tercero,fecha,subtotal,impuesto,total,datos_factura)
                VALUES (30,1,11,'compras','documentos','052-070-000054468',7,7,'Proveedor & Asociados','2026-01-15',1000,150,1150,'{\"forma_pago\":\"20\"}'),
                  (31,1,11,'ventas','documentos','001-002-000000105',0,NULL,'Cliente','2026-01-15',1000,0,1000,NULL)",
            "INSERT INTO com_lineas (id_empresa,id_documento,descripcion,cantidad,precio,tasa,subtotal,impuesto,total)
                VALUES (1,30,'Servicio',1000,100000,1500,1000,150,1150)",
            "INSERT INTO co_periodos (id,id_empresa,nombre,desde,hasta) VALUES (8,1,'2026','2026-01-01','2026-12-31')",
            "INSERT INTO co_cuentas (id,id_empresa,codigo,nombre,clase,activo,auxiliar,efectivo)
                VALUES (101,1,'1','Proveedores','pasivo',TRUE,TRUE,FALSE),(102,1,'2','Retenciones por pagar','pasivo',TRUE,TRUE,FALSE)",
            "INSERT INTO co_integraciones (id_empresa,activa,fecha_inicio,reglas,tesoreria)
                VALUES (1,TRUE,'2026-01-01','{\"proveedores\":101,\"retencion_compras\":102}','{}')",
        ] { db.exec_drop(sql,()).unwrap_or_else(|e| panic!("{sql}: {e}")); }
        let ambito = Ambito {
            empresa: 1,
            sucursal: 11,
            periodo: 2026,
        };
        let fiscal = Fiscal {
            ambiente: 1,
            inicio: 7,
        };
        let hoy = "2026-01-17";
        let proyecto = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let registrar =
            |db: &mut Conexion, datos: &Value| guardar(db, &ambito, 42, hoy, fiscal, datos, proyecto);
        let datos = solicitud();
        assert!(matches!(
            registrar(&mut db, &datos),
            Err(Error::Conflicto(_))
        ));
        db.exec_drop("INSERT INTO co_asientos (id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen)
            VALUES (1,8,1,'2026-01-15','Compra',1150,'comercial.documento',30)",()).unwrap();
        let mut invalida = datos.clone();
        invalida["lineas"][0]["porcentaje_retencion"] = json!("2");
        assert!(
            matches!(registrar(&mut db,&invalida),Err(Error::Campo(c,_)) if c == "lineas.0.porcentaje_retencion")
        );
        let ajena = Ambito {
            empresa: 1,
            sucursal: 12,
            periodo: 2026,
        };
        assert!(
            matches!(guardar(&mut db,&ajena,42,hoy,fiscal,&datos,proyecto),Err(Error::Campo(c,_)) if c == "id_documento_origen")
        );
        db.exec_drop("UPDATE co_periodos SET cerrado_at = CURRENT_TIMESTAMP", ())
            .unwrap();
        assert!(matches!(
            registrar(&mut db, &datos),
            Err(Error::Conflicto(_))
        ));
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM com_documentos WHERE tipo = 'retenciones'",
                ()
            )
            .unwrap(),
            Some(0)
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM com_lineas", ())
                .unwrap(),
            Some(1)
        );
        db.exec_drop("UPDATE co_periodos SET cerrado_at = NULL", ())
            .unwrap();

        let guardada = registrar(&mut db, &datos).unwrap();
        assert_eq!(guardada.identidad.numero, "001-002-000000007");
        assert_eq!(guardada.total, 63);
        assert_eq!(&guardada.identidad.clave_acceso[8..10], "07");
        let (origen, datos_fiscales): (u64, String) = db
            .exec_first(
                "SELECT id_documento_origen,datos_factura FROM com_documentos WHERE id = ?",
                (guardada.id,),
            )
            .unwrap()
            .unwrap();
        assert_eq!(origen, 30);
        let datos_fiscales: Value = serde_json::from_str(&datos_fiscales).unwrap();
        let xml = datos_fiscales["xml_retencion"].as_str().unwrap();
        assert!(xml.contains(
            "<razonSocialSujetoRetenido>Proveedor &amp; Asociados</razonSocialSujetoRetenido>"
        ));
        assert!(xml.contains("<numDocSustento>052070000054468</numDocSustento>"));
        assert!(xml.contains("<formaPago>20</formaPago>"));
        assert!(xml.contains("<baseImponible>10.00</baseImponible><porcentajeRetener>1.75</porcentajeRetener><valorRetenido>0.18</valorRetenido>"));
        assert!(xml.contains("<baseImponible>1.50</baseImponible><porcentajeRetener>30.00</porcentajeRetener><valorRetenido>0.45</valorRetenido>"));
        let partidas: Vec<(u64, u64, u64)> = db
            .exec(
                "SELECT id_cuenta,debe,haber FROM co_lineas
            WHERE id_asiento = ? ORDER BY id_cuenta",
                (guardada.asiento.unwrap(),),
            )
            .unwrap();
        assert_eq!(partidas, vec![(101, 63, 0), (102, 0, 63)]);
        let mut supera = datos.clone();
        supera["lineas"] = json!([{"tipo_retencion":"renta","codigo_retencion":"999","porcentaje_retencion":"100"},
            {"tipo_retencion":"iva","codigo_retencion":"999","porcentaje_retencion":"100"}]);
        assert!(matches!(registrar(&mut db,&supera),Err(Error::Campo(c,_)) if c == "lineas"));
        let mut cero = datos;
        cero["lineas"] =
            json!([{"tipo_retencion":"renta","codigo_retencion":"999","porcentaje_retencion":"0"}]);
        db.exec_drop("UPDATE erp_empresas SET ambiente_sri=2 WHERE id=1", ()).unwrap();
        let retencion_cero = registrar(&mut db, &cero).unwrap();
        assert_eq!(retencion_cero.identidad.numero, "001-002-000000008");
        assert_eq!(&retencion_cero.identidad.clave_acceso[23..24], "2");
        let configurado: String = db.exec_first(
            "SELECT datos_factura FROM com_documentos WHERE id=?", (retencion_cero.id,)
        ).unwrap().unwrap();
        let configurado: Value = serde_json::from_str(&configurado).unwrap();
        assert!(configurado["xml_retencion"].as_str().unwrap().contains("<ambiente>2</ambiente>"));
        assert_eq!((retencion_cero.total, retencion_cero.asiento), (0, None));
        let asiento = guardada.asiento.unwrap();
        let motivo = json!({"motivo":"Corrección de retención"});
        let anular = |db: &mut Conexion, ambito: &Ambito| {
            super::super::anulacion::anular_retencion_compra(
                db,
                ambito,
                42,
                hoy,
                guardada.id,
                &motivo,
            )
        };
        assert_eq!(anular(&mut db, &ajena).unwrap(), None);
        db.exec_drop(
            "INSERT INTO com_sri_consultas (id_empresa,id_documento,estado,mensajes,created_at)
            VALUES (1,?,'RECEPCION_INCIERTA','[]',CURRENT_TIMESTAMP)",
            (guardada.id,),
        )
        .unwrap();
        assert!(matches!(anular(&mut db, &ambito), Err(Error::Conflicto(_))));
        db.exec_drop(
            "DELETE FROM com_sri_consultas WHERE id_documento = ?",
            (guardada.id,),
        )
        .unwrap();
        db.exec_drop("UPDATE co_periodos SET cerrado_at = CURRENT_TIMESTAMP", ())
            .unwrap();
        assert!(matches!(anular(&mut db, &ambito), Err(Error::Conflicto(_))));
        assert_eq!(
            db.exec_first::<bool, _>(
                "SELECT anulado_at IS NULL FROM com_documentos WHERE id = ?",
                (guardada.id,)
            )
            .unwrap(),
            Some(true)
        );
        db.exec_drop("UPDATE co_periodos SET cerrado_at = NULL", ())
            .unwrap();
        db.exec_drop("UPDATE co_lineas SET haber=62 WHERE id_asiento=? AND id_cuenta=102", (asiento,)).unwrap();
        assert!(matches!(
            anular(&mut db, &ambito),
            Err(Error::Conflicto(mensaje)) if mensaje.contains("asiento original tiene inconsistencias")
        ));
        assert_eq!(db.exec_first::<bool, _>(
            "SELECT anulado_at IS NULL FROM com_documentos WHERE id=?",
            (guardada.id,),
        ).unwrap(), Some(true));
        assert_eq!(db.exec_first::<u64, _>(
            "SELECT COUNT(*) FROM co_asientos WHERE id_empresa=1 AND id_reversa_de=?",
            (asiento,),
        ).unwrap(), Some(0));
        db.exec_drop("UPDATE co_lineas SET haber=63 WHERE id_asiento=? AND id_cuenta=102", (asiento,)).unwrap();
        assert_eq!(anular(&mut db, &ambito).unwrap(), Some(true));
        assert!(matches!(anular(&mut db, &ambito), Err(Error::Conflicto(_))));
        let reversa: Vec<(u64, u64, u64)> = db
            .exec(
                "SELECT l.id_cuenta,l.debe,l.haber FROM co_lineas l
            JOIN co_asientos a ON a.id_empresa = l.id_empresa AND a.id = l.id_asiento
            WHERE a.origen = 'comercial.anulacion' AND a.id_reversa_de = ? ORDER BY l.id_cuenta",
                (asiento,),
            )
            .unwrap();
        assert_eq!(reversa, vec![(101, 0, 63), (102, 63, 0)]);
        let nueva = registrar(&mut db, &supera).unwrap();
        assert_eq!(nueva.total, 1150);
        assert_eq!(nueva.identidad.numero, "001-002-000000009");
    }
}
