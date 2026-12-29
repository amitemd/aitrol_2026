use std::collections::{BTreeMap, BTreeSet};

use aitrol::fiscal;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::{
    modulos::{configuracion::{administracion, formularios::predeterminados, persistencia::marca}, empresas::insertar_id},
    persistencia::{Conexion, Consulta},
};

use super::{dominio::Ambito, xml_compra};
use crate::modulos::proyectos::comercial as proyectos;

pub const RUTA_COMPRA: &str = "/compras/documentos";
pub const PAGOS: [(&str, &str); 8] = [
    ("01", "Sin utilización del sistema financiero"),
    ("15", "Compensación de deudas"),
    ("16", "Tarjeta de débito"),
    ("17", "Dinero electrónico"),
    ("18", "Tarjeta prepago"),
    ("19", "Tarjeta de crédito"),
    ("20", "Otros con utilización del sistema financiero"),
    ("21", "Endoso de títulos"),
];

#[derive(Debug)]
pub enum Error {
    Campo(String, String),
    Conflicto(&'static str),
    SinPermiso,
    Base(mysql::Error),
}

impl From<mysql::Error> for Error {
    fn from(error: mysql::Error) -> Self {
        Self::Base(error)
    }
}

pub(super) fn campo(campo: impl Into<String>, mensaje: impl Into<String>) -> Error {
    Error::Campo(campo.into(), mensaje.into())
}

pub(super) fn error_formulario(error: administracion::Error) -> Error {
    match error {
        administracion::Error::Estado(axum::http::StatusCode::FORBIDDEN) => Error::SinPermiso,
        administracion::Error::Campo(clave, mensaje) => campo(clave,mensaje),
        administracion::Error::CampoDetallado(clave, mensaje) => campo(clave,mensaje),
        administracion::Error::CampoAnidado(clave, mensaje) => campo(clave,mensaje),
        administracion::Error::Conflicto(mensaje) => Error::Conflicto(mensaje),
        _ => Error::Base(mysql::Error::IoError(std::io::Error::other("No se pudieron leer los campos adicionales"))),
    }
}

#[derive(Debug)]
struct Entrada<'a> {
    proveedor: u64,
    proyecto: Option<u64>,
    bodega: Option<u64>,
    numero: String,
    fecha: &'a str,
    observacion: Option<&'a str>,
    usa_iva_producto: bool,
    fiscal: Value,
    lineas: Vec<Fila<'a>>,
}

#[derive(Debug)]
struct Fila<'a> {
    producto: Option<u64>,
    descripcion: Option<&'a str>,
    cantidad: u64,
    precio: u64,
    tasa: u64,
    descuento: u64,
    impuesto_xml: Option<u64>,
}

pub(super) fn texto<'a>(
    datos: &'a Map<String, Value>,
    nombre: &str,
    limite: usize,
) -> Result<Option<&'a str>, Error> {
    match datos.get(nombre) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(valor)) => {
            let valor = valor.trim();
            if valor.chars().count() > limite || valor.contains('\0') {
                return Err(campo(
                    nombre,
                    format!("Ingresa un texto de hasta {limite} caracteres."),
                ));
            }
            Ok((!valor.is_empty()).then_some(valor))
        }
        _ => Err(campo(nombre, "Ingresa un valor de texto.")),
    }
}

pub(super) fn requerido<'a>(
    datos: &'a Map<String, Value>,
    nombre: &str,
    limite: usize,
) -> Result<&'a str, Error> {
    texto(datos, nombre, limite)?.ok_or_else(|| campo(nombre, "Completa este campo."))
}

pub(in crate::modulos) fn numero(valor: Option<&Value>, escala: u32) -> Option<u64> {
    let texto = match valor? {
        Value::String(texto) => texto.trim().to_owned(),
        Value::Number(valor) => valor.to_string(),
        _ => return None,
    };
    let texto = texto.strip_prefix('+').unwrap_or(&texto);
    let (entero, fraccion) = texto.split_once('.').unwrap_or((texto, ""));
    if (entero.is_empty() && fraccion.is_empty())
        || (escala == 0 && texto.contains('.'))
        || !entero.bytes().all(|digito| digito.is_ascii_digit())
        || !fraccion.bytes().all(|digito| digito.is_ascii_digit())
        || fraccion.len() > escala as usize
    {
        return None;
    }
    let entero: u64 = if entero.is_empty() {
        0
    } else {
        entero.parse().ok()?
    };
    let fraccion_valor: u64 = if fraccion.is_empty() {
        0
    } else {
        fraccion.parse().ok()?
    };
    entero
        .checked_mul(10_u64.pow(escala))?
        .checked_add(fraccion_valor * 10_u64.pow(escala - fraccion.len() as u32))
}

pub(in crate::modulos) fn importe(
    datos: &Map<String, Value>,
    nombre: &str,
    escala: u32,
    min: u64,
    max: u64,
    opcional: bool,
) -> Result<Option<u64>, Error> {
    let valor = datos
        .get(nombre)
        .filter(|v| !v.is_null() && !v.as_str().is_some_and(|s| s.trim().is_empty()));
    if opcional && valor.is_none() {
        return Ok(None);
    }
    numero(valor, escala)
        .filter(|valor| (min..=max).contains(valor))
        .map(Some)
        .ok_or_else(|| {
            campo(
                nombre,
                "Ingresa un valor dentro del rango y con la precisión permitida.",
            )
        })
}

fn validar(datos: &Value, periodo: u16, exige_pago: bool) -> Result<Entrada<'_>, Error> {
    let datos = datos
        .as_object()
        .ok_or_else(|| campo("documento", "Envia los datos de la compra."))?;
    if datos
        .get("importacion_compra")
        .is_some_and(|dato| !dato.is_null() && dato.as_str() != Some(""))
    {
        return Err(campo(
            "importacion_compra",
            "Para conservar el XML, registra las compras importadas desde el flujo de Laravel.",
        ));
    }
    let fecha = requerido(datos, "fecha", 10)?;
    if !fiscal::fecha_iso_valida(fecha) || fecha[..4].parse() != Ok(periodo) {
        return Err(campo(
            "fecha",
            format!("La fecha debe pertenecer al período {periodo}."),
        ));
    }
    let proveedor = importe(datos, "id_tercero", 0, 1, i64::MAX as u64, false)?.unwrap();
    let bodega = importe(datos, "id_bodega", 0, 1, i64::MAX as u64, true)?;
    let anterior = texto(datos, "numero", 60)?;
    let establecimiento = texto(datos, "establecimiento", 3)?;
    let punto = texto(datos, "punto_emision", 3)?;
    let secuencial = texto(datos, "secuencial", 9)?;
    let clave = texto(datos, "clave_acceso", 49)?;
    let usa_iva_producto = anterior.is_none()
        || establecimiento.is_some()
        || punto.is_some()
        || secuencial.is_some()
        || clave.is_some();
    let numero = if usa_iva_producto {
        let establecimiento = establecimiento
            .filter(|s| fiscal::serie_valida(s))
            .ok_or_else(|| {
                campo(
                    "establecimiento",
                    "Ingresa los 3 dígitos del establecimiento.",
                )
            })?;
        let punto = punto.filter(|s| fiscal::serie_valida(s)).ok_or_else(|| {
            campo(
                "punto_emision",
                "Ingresa los 3 dígitos del punto de emisión.",
            )
        })?;
        let secuencial = secuencial
            .filter(|s| s.bytes().all(|digito| digito.is_ascii_digit()))
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|n| *n > 0)
            .ok_or_else(|| {
                campo(
                    "secuencial",
                    "Ingresa un comprobante de 1 a 9 dígitos, mayor que cero.",
                )
            })?;
        format!("{establecimiento}-{punto}-{secuencial:09}")
    } else {
        anterior.unwrap().to_uppercase()
    };
    if numero.chars().count() > 60 {
        return Err(campo(
            "numero",
            "El número debe tener hasta 60 caracteres en mayúsculas.",
        ));
    }
    let pago = texto(datos, "forma_pago", 2)?;
    if (exige_pago && pago.is_none()) || pago.is_some_and(|pago| !PAGOS.iter().any(|(codigo, _)| *codigo == pago)) {
        return Err(campo("forma_pago", "Selecciona una forma de pago."));
    }
    let plazo = importe(datos, "plazo_dias", 0, 0, 3650, true)?;
    let observacion = texto(datos, "observacion", 500)?;
    let mut fiscal = json!({});
    if let Some(pago) = pago {
        fiscal["forma_pago"] = json!(pago);
    }
    if let Some(plazo) = plazo {
        fiscal["plazo_dias"] = json!(plazo);
    }
    if let Some(clave) = clave {
        if fiscal::numero_de_compra(clave).as_deref() != Some(&numero) {
            return Err(campo(
                "clave_acceso",
                "Ingresa la clave de 49 dígitos de la factura del proveedor que corresponde al número ingresado.",
            ));
        }
        fiscal["clave_acceso"] = json!(clave);
    }
    let lineas = validar_lineas(datos, usa_iva_producto)?;
    Ok(Entrada { proveedor, proyecto:proyectos::seleccion(datos.get("id_proyecto"))?, bodega, numero, fecha, observacion, usa_iva_producto, fiscal, lineas })
}

fn validar_lineas(datos: &Map<String, Value>, usa_iva_producto: bool) -> Result<Vec<Fila<'_>>, Error> {
    let lineas = datos
        .get("lineas")
        .and_then(Value::as_array)
        .filter(|filas| (1..=100).contains(&filas.len()))
        .ok_or_else(|| campo("lineas", "Agrega entre 1 y 100 líneas."))?;
    lineas
        .iter()
        .enumerate()
        .map(|(indice, fila)| -> Result<Fila<'_>, Error> {
            let fila = fila.as_object().ok_or_else(|| {
                campo(format!("lineas.{indice}"), "Revisa los datos de la línea.")
            })?;
            if fila.keys().any(|clave| {
                ![
                    "id_producto",
                    "descripcion",
                    "cantidad",
                    "precio",
                    "tasa",
                    "descuento",
                ]
                .contains(&clave.as_str())
            }) {
                return Err(campo(
                    format!("lineas.{indice}"),
                    "La línea contiene campos inválidos.",
                ));
            }
            let error = |error| match error {
                Error::Campo(c, m) => campo(format!("lineas.{indice}.{c}"), m),
                otro => otro,
            };
            let producto =
                importe(fila, "id_producto", 0, 1, i64::MAX as u64, true).map_err(error)?;
            let descripcion = texto(fila, "descripcion", 255).map_err(error)?;
            if usa_iva_producto && producto.is_none() {
                return Err(campo(
                    format!("lineas.{indice}.id_producto"),
                    "Selecciona un producto o servicio del catálogo para calcular el IVA.",
                ));
            }
            if producto.is_none() && descripcion.is_none() {
                return Err(campo(
                    format!("lineas.{indice}.descripcion"),
                    "Indica un concepto o selecciona un producto.",
                ));
            }
            Ok(Fila {
                producto,
                descripcion,
                impuesto_xml: None,
                cantidad: importe(fila, "cantidad", 3, 1, 1_000_000_000, false)
                    .map_err(error)?
                    .unwrap(),
                precio: importe(fila, "precio", 4, 1, 1_000_000_000, false)
                    .map_err(error)?
                    .unwrap(),
                tasa: importe(fila, "tasa", 2, 0, 10_000, true)
                    .map_err(error)?
                    .unwrap_or(0),
                descuento: importe(fila, "descuento", 2, 0, 10_000_000_000_000, true)
                    .map_err(error)?
                    .unwrap_or(0),
            })
        })
        .collect()
}

pub(in crate::modulos) struct Linea {
    pub(in crate::modulos) producto: Option<u64>,
    pub(in crate::modulos) descripcion: String,
    inventariable: bool,
    cuenta_compra: Option<u64>,
    pub(in crate::modulos) cantidad: u64,
    pub(in crate::modulos) precio: u64,
    pub(in crate::modulos) tasa: u64,
    pub(in crate::modulos) subtotal: u64,
    pub(in crate::modulos) impuesto: u64,
    descontada: bool,
    operacion: Option<u64>,
}

pub(super) fn linea_certificacion()->Linea {
    Linea{producto:None,descripcion:"SERVICIO DE CERTIFICACION".into(),inventariable:false,cuenta_compra:None,
        cantidad:1000,precio:10000,tasa:1500,subtotal:100,impuesto:15,descontada:false,operacion:None}
}

pub(in crate::modulos) fn id_regla(valor: &Value) -> Option<u64> {
    valor
        .as_u64()
        .or_else(|| valor.as_str()?.parse().ok())
        .filter(|id| *id > 0)
}

fn preparar_lineas(
    db: &mut Conexion,
    empresa: u64,
    filas: &[Fila<'_>],
    usa_iva_producto: bool,
) -> Result<Vec<Linea>, Error> {
    let ids: BTreeSet<_> = filas
        .iter()
        .filter_map(|fila| fila.producto)
        .collect();
    let mut catalogo = BTreeMap::new();
    if !ids.is_empty() {
        let marcas = vec!["?"; ids.len()].join(",");
        let parametros = mysql::Params::Positional(
            std::iter::once(empresa)
                .chain(ids)
                .map(mysql::Value::from)
                .collect(),
        );
        let iva = db.sql("CAST(p.iva_codigo AS CHAR)", "CAST(p.iva_codigo AS TEXT)");
        let registros: Vec<(u64, String, String, Option<String>, Option<String>)> = db.exec(format!(
            "SELECT p.id,p.nombre,COALESCE(p.tipo_producto,'producto'),{iva},COALESCE(t.cuentas,p.cuentas)
            FROM inv_productos p LEFT JOIN inv_categorias c ON c.id_empresa = p.id_empresa AND c.id = p.id_categoria
            LEFT JOIN inv_plantillas_contables t ON t.id_empresa = c.id_empresa AND t.id = c.id_plantilla_contable
            WHERE p.id_empresa = ? AND p.activo AND p.id IN ({marcas})"), parametros)?;
        catalogo.extend(
            registros
                .into_iter()
                .map(|(id, nombre, tipo, iva, cuentas)| (id, (nombre, tipo, iva, cuentas))),
        );
    }
    filas.iter().enumerate().map(|(indice, fila)| {
        let producto = fila.producto.map(|id| catalogo.get(&id).ok_or_else(||
            campo(format!("lineas.{indice}.id_producto"), "Selecciona un producto activo de tu empresa."))).transpose()?;
        let tasa = if usa_iva_producto {
            match producto.and_then(|p| p.2.as_deref()) {
                Some("0" | "6" | "7") => 0,
                Some("2") => 1200,
                Some("3") => 1400,
                Some("4") => 1500,
                Some("5") => 500,
                Some("10") => 1300,
                _ => return Err(campo(format!("lineas.{indice}.id_producto"), "Configura el IVA en la ficha del producto para continuar con la compra.")),
            }
        } else { fila.tasa };
        let base = (fila.cantidad * fila.precio + 50_000) / 100_000;
        if fila.descuento > base {
            return Err(campo(format!("lineas.{indice}.descuento"), "El descuento no puede superar el importe de la línea."));
        }
        if base == 0 {
            return Err(campo(format!("lineas.{indice}.precio"), "El subtotal de cada línea debe ser al menos 0.01."));
        }
        let subtotal = base - fila.descuento;
        let cuenta_compra = producto.filter(|p| p.1 == "no_inventariable")
            .and_then(|p| p.3.as_deref()).and_then(|texto| serde_json::from_str::<Value>(texto).ok())
            .and_then(|mapa| id_regla(&mapa["compras"]));
        Ok(Linea {
            producto: fila.producto,
            descripcion: fila.descripcion.or_else(|| producto.map(|p| p.0.as_str())).unwrap_or_default().into(),
            inventariable: producto.is_some_and(|p| p.1 == "producto"),
            cuenta_compra,
            cantidad: fila.cantidad, precio: fila.precio, tasa, subtotal,
            impuesto: fila.impuesto_xml.unwrap_or_else(|| (subtotal * tasa + 5000) / 10_000),
            descontada: fila.descuento > 0,
            operacion: None,
        })
    }).collect()
}

pub(super) fn preparar_lineas_solicitud(
    db: &mut Conexion, empresa: u64, datos: &Map<String, Value>,
) -> Result<Vec<Linea>, Error> {
    let filas = validar_lineas(datos, false)?;
    if filas.iter().any(|fila| fila.descuento != 0) {
        return Err(campo("lineas", "Las solicitudes se presupuestan sin descuentos."));
    }
    preparar_lineas(db, empresa, &filas, false)
}

pub(in crate::modulos) fn preparar_lineas_sin_descuento(
    db: &mut Conexion, empresa: u64, datos: &Map<String, Value>,
) -> Result<Vec<Linea>, Error> {
    let filas = validar_lineas(datos, false)?;
    if datos["lineas"].as_array().is_some_and(|filas| filas.iter().any(|fila| fila.get("descuento").is_some())) {
        return Err(campo("lineas", "Revisa los campos del documento."));
    }
    preparar_lineas(db, empresa, &filas, false)
}

#[derive(Debug)]
pub struct Guardada {
    pub id: u64,
    pub numero: String,
    pub subtotal: u64,
    pub impuesto: u64,
    pub asiento: u64,
}

pub(super) fn guardar_orden(
    db: &mut Conexion, ambito: &Ambito, usuario: u64, responsable: &str, datos: &Value,
) -> Result<(u64, bool), Error> {
    db.escritura(|db| {
        bloquear_contexto(db, ambito)?;
        guardar_orden_en_transaccion(db, ambito, usuario, responsable, datos, None)
    })
}

pub(in crate::modulos) fn guardar_orden_en_transaccion(
    db: &mut Conexion, ambito: &Ambito, usuario: u64, responsable: &str, datos: &Value,
    solicitud: Option<(u64, u64)>,
) -> Result<(u64, bool), Error> {
    let datos = datos.as_object().ok_or_else(|| campo("orden", "Completa los datos de la orden."))?;
    let fecha = requerido(datos,"fecha",10)?;
    if !fiscal::fecha_iso_valida(fecha) || fecha[..4].parse() != Ok(ambito.periodo) {
        return Err(campo("fecha", format!("La fecha debe pertenecer al período {}.",ambito.periodo)));
    }
    let proveedor = importe(datos,"id_tercero",0,1,i64::MAX as u64,false)?.unwrap();
    let numero = requerido(datos,"numero",60)?.to_uppercase();
    if numero.chars().count()>60 {return Err(campo("numero","Usa hasta 60 caracteres en mayúsculas."));}
    let entrega=texto(datos,"fecha_entrega",10)?;
    let bodega=importe(datos,"id_bodega_entrega",0,1,i64::MAX as u64,true)?;
    match (&entrega,bodega) {
        (Some(entrega),Some(_)) if fiscal::fecha_iso_valida(entrega)&&*entrega>=fecha => (),
        (None,None) => (),
        (Some(_),None) => return Err(campo("id_bodega_entrega","Selecciona la bodega para la entrega prevista.")),
        _ => return Err(campo("fecha_entrega","Indica una fecha de entrega igual o posterior a la emisión.")),
    }
    let entrada = Entrada { proveedor, proyecto:proyectos::seleccion(datos.get("id_proyecto"))?, bodega, numero, fecha, observacion:texto(datos,"observacion",500)?,
        usa_iva_producto:false, fiscal:Value::Null, lineas:validar_lineas(datos,false)? };
    let empresa=ambito.empresa;
    {
        use crate::modulos::configuracion::formularios::predeterminados::{self, Base};
        let mut fiscal = Value::Null;
        predeterminados::capturar(db, empresa, usuario, Base::OrdenCompra, datos, &mut fiscal)
            .map_err(error_formulario)?;
        if let Some(bodega)=bodega {
            if db.exec_first::<u64,_>("SELECT id FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND id=? AND activo FOR UPDATE",(empresa,ambito.sucursal,bodega))?.is_none() {
                return Err(campo("id_bodega_entrega","Selecciona una bodega activa de esta sucursal."));
            }
            fiscal["fecha_entrega_prevista"]=json!(entrega);
        }
        let tercero: String = db.exec_first("SELECT nombre FROM erp_proveedores
            WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL FOR UPDATE",(empresa,proveedor))?
            .ok_or_else(|| campo("id_tercero","Selecciona un proveedor activo de tu empresa."))?;
        if db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND modulo='compras' AND
            tipo='ordenes-compra' AND emisor=? AND numero=? LIMIT 1",(empresa,proveedor,&entrada.numero))?.is_some() {
            return Err(Error::Conflicto("El proveedor ya tiene una orden con ese número."));
        }
        let lineas = preparar_lineas(db,empresa,&entrada.lineas,entrada.usa_iva_producto)?;
        let subtotal:u64=lineas.iter().map(|linea|linea.subtotal).sum();
        let impuesto:u64=lineas.iter().map(|linea|linea.impuesto).sum();
        let total=subtotal+impuesto;
        if solicitud.is_some_and(|(_, reservado)| reservado != total) {
            return Err(Error::Conflicto("El total de la orden debe coincidir con el presupuesto reservado."));
        }
        let umbral:Option<u64>=db.exec_first("SELECT monto_minimo FROM com_politicas_aprobacion_compra
            WHERE id_empresa=? AND activa AND monto_minimo<=? FOR UPDATE",(empresa,total))?;
        let estado=umbral.map(|_|"pendiente");
        let marca=marca(db);
        let id=insertar_id(db,&format!("INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_proveedor,
            tercero,fecha,id_bodega,subtotal,impuesto,total,observacion,id_usuario_creacion,estado_aprobacion,datos_factura,created_at,updated_at)
            VALUES (?,?,'compras','ordenes-compra',?,?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
            mysql::Params::Positional(vec![empresa.into(),ambito.sucursal.into(),entrada.numero.into(),proveedor.into(),
                proveedor.into(),tercero.into(),fecha.into(),entrada.bodega.into(),subtotal.into(),impuesto.into(),total.into(),entrada.observacion.into(),
                usuario.into(),estado.into(),fiscal.as_object().map(|_| fiscal.to_string()).into()]))?;
        proyectos::asignar(db,ambito,id,entrada.proyecto)?;
        for linea in lineas {
            db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total)
                VALUES (?,?,?,?,?,?,?,?,?,?)",(empresa,id,linea.producto,linea.descripcion,linea.cantidad,linea.precio,linea.tasa,
                linea.subtotal,linea.impuesto,linea.subtotal+linea.impuesto))?;
        }
        if let Some(umbral)=umbral {
            db.exec_drop(&format!("INSERT INTO com_decisiones_orden_compra (id_empresa,id_orden,estado,id_usuario,responsable,monto_minimo,created_at)
                VALUES (?,?,'pendiente',?,?,?,{marca})"),(empresa,id,usuario,responsable,umbral))?;
        }
        if let Some((solicitud, _)) = solicitud {
            db.exec_drop("UPDATE com_documentos SET id_solicitud_compra=? WHERE id_empresa=? AND id_sucursal=? AND id=?",
                (solicitud, empresa, ambito.sucursal, id))?;
        }
        Ok((id,umbral.is_some()))
    }
}

pub fn guardar(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    datos: &Value,
) -> Result<Guardada, Error> {
    guardar_documento(db, ambito, usuario, datos, true)
}

pub(super) fn guardar_api(db: &mut Conexion, ambito: &Ambito, usuario: u64, datos: &Value) -> Result<Guardada, Error> {
    guardar_documento(db, ambito, usuario, datos, false)
}

fn guardar_documento(db: &mut Conexion, ambito: &Ambito, usuario: u64, datos: &Value, exige_pago: bool) -> Result<Guardada, Error> {
    let mut entrada = validar(datos, ambito.periodo, exige_pago)?;
    let datos = datos.as_object().ok_or_else(|| campo("compra", "Completa la compra."))?;
    db.escritura(|db| {
        bloquear_contexto(db, ambito)?;
        predeterminados::capturar(db, ambito.empresa, usuario, predeterminados::Base::Compra, datos, &mut entrada.fiscal)
            .map_err(error_formulario)?;
        registrar_en_contexto(db, ambito, usuario, entrada)
    })
}

pub(super) fn guardar_liquidacion(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    config: super::venta::Fiscal,
    datos: &Value,
    proyecto: &std::path::Path,
    consultar_sustento: &impl Fn(&str) -> Result<String, Error>,
) -> Result<Guardada, Error> {
    let recibido = datos.as_object().ok_or_else(|| campo("datos", "Completa la liquidación de compra."))?;
    let clave = requerido(recibido,"clave_operacion",36)?;
    if !crate::modulos::configuracion::importaciones::uuid_valido(clave) {
        return Err(campo("clave_operacion","Vuelve a abrir el formulario de liquidación."));
    }
    let fecha = requerido(recibido,"fecha",10)?;
    if !fiscal::fecha_iso_valida(fecha) || fecha > hoy || fecha[..4].parse() != Ok(ambito.periodo) {
        return Err(campo("fecha","La fecha debe pertenecer al período activo y ser igual o anterior a hoy."));
    }
    let huella = format!("{:x}", Sha256::digest(datos.to_string()));
    let es_reembolso = match datos["modo"].as_str() {
        None | Some("ordinaria") if datos["claves_reembolso"].is_null() => false,
        Some(super::liquidacion_reembolso::MODO) if datos["lineas"].as_array().is_none_or(Vec::is_empty) => true,
        _ => return Err(campo("modo","Selecciona el tipo de liquidación y sus comprobantes de sustento correspondientes.")),
    };
    if let Some(anterior)=liquidacion_previa(db,ambito,clave,&huella)? { return Ok(anterior); }
    // Las consultas externas se completan antes de bloquear el registro contable de la empresa.
    let sustentos = if es_reembolso {
        let ambiente=crate::modulos::configuracion::empresas::ambiente_sri(db,ambito.empresa,config.ambiente)?;
        Some(super::liquidacion_reembolso::preparar(db,ambito,fecha,ambiente,datos,consultar_sustento)?)
    } else { None };
    db.escritura(|db| {
        bloquear_contexto(db,ambito)?;
        if let Some(anterior)=liquidacion_previa(db,ambito,clave,&huella)? { return Ok(anterior); }
        let (ruc,razon_social,direccion):(String,String,String)=db.exec_first("SELECT ruc,razon_social,COALESCE(direccion,'')
            FROM erp_empresas WHERE id=? AND activo AND NOT configuracion_inicial_pendiente AND deleted_at IS NULL",(ambito.empresa,))?
            .filter(|(ruc,nombre,direccion):&(String,String,String)|ruc.len()==13 && ruc.bytes().all(|c|c.is_ascii_digit())
                && !nombre.trim().is_empty() && !direccion.trim().is_empty())
            .ok_or_else(||campo("emisor","Completa el RUC, la razón social y la dirección de tu empresa."))?;
        let proveedor = importe(recibido,"id_tercero",0,1,i64::MAX as u64,false)?.unwrap();
        let (nombre,tipo,identificacion,direccion_proveedor):(String,String,String,Option<String>)=db.exec_first(
            "SELECT nombre,tipo_identificacion,identificacion,direccion FROM erp_proveedores WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL FOR UPDATE",
            (ambito.empresa,proveedor))?.ok_or_else(||campo("id_tercero","Selecciona un proveedor activo de tu empresa."))?;
        let tipo = match tipo.as_str() { "cedula"=>1,"ruc"=>2,"pasaporte"=>3,_=>0 };
        let tipo_sri=super::venta::identificacion_sri(tipo,&identificacion).filter(|_| !nombre.trim().is_empty())
            .ok_or_else(||campo("id_tercero","Completa la identificación fiscal del proveedor."))?;
        if identificacion==ruc {
            return Err(campo("id_tercero","El proveedor debe ser diferente de la empresa emisora."));
        }
        let config=super::venta::Fiscal{ambiente:crate::modulos::configuracion::empresas::ambiente_sri(db,ambito.empresa,config.ambiente)?,..config};
        let identidad=super::venta::identidad(db,ambito,fecha,&ruc,config,fiscal::TipoDocumento::LiquidacionCompra)?;
        let mut entrada=datos.clone();
        entrada["numero"]=json!(identidad.numero);
        for campo in ["establecimiento","punto_emision","secuencial","clave_acceso"] {
            entrada.as_object_mut().unwrap().remove(campo);
        }
        let (codigos,reembolso) = if let Some(sustentos)=&sustentos {
            let reembolso=super::liquidacion_reembolso::verificar(db,ambito,fecha,config.ambiente,datos,sustentos)?;
            let mut codigos=Vec::new();
            let mut filas=Vec::new();
            for linea in sustentos.facturas.iter().flat_map(|f| &f.lineas) {
                let codigo=linea.iva_codigo.ok_or_else(||campo("claves_reembolso","El código de IVA original no es compatible."))?;
                codigos.push(codigo);
                let decimal=|valor,escala|super::reportes_web::decimal(i128::from(valor),escala);
                filas.push(json!({"descripcion":linea.descripcion,"cantidad":decimal(linea.cantidad,3),"precio":decimal(linea.precio,4),
                    "descuento":decimal(linea.descuento,2),"tasa":decimal(linea.tasa,2)}));
            }
            entrada["lineas"]=json!(filas);
            (codigos,Some(reembolso))
        } else {
            let tarifas=super::venta::tarifas(db,ambito.empresa,fecha)?;
            let filas=entrada["lineas"].as_array_mut().filter(|filas|(1..=100).contains(&filas.len()))
                .ok_or_else(||campo("lineas","Agrega entre una y cien líneas."))?;
            let codigos=filas.iter_mut().enumerate().map(|(indice,fila)|{
                let fila=fila.as_object_mut().ok_or_else(||campo(format!("lineas.{indice}"),"Revisa la línea de compra."))?;
                let codigo=numero(fila.get("iva_codigo"),0).filter(|codigo|tarifas.contains_key(codigo))
                    .ok_or_else(||campo(format!("lineas.{indice}.iva_codigo"),"Selecciona un código de IVA vigente."))?;
                fila.remove("iva_codigo");
                fila.insert("tasa".into(),json!(tarifas[&codigo]));
                Ok(codigo)
            }).collect::<Result<Vec<_>,Error>>()?;
            (codigos,None)
        };
        let mut entrada=validar(&entrada,ambito.periodo,true)?;
        let lineas=if let Some(sustentos)=&sustentos {
            sustentos.facturas.iter().flat_map(|f| &f.lineas).map(|l|Linea{producto:None,descripcion:l.descripcion.clone(),inventariable:false,
                cuenta_compra:None,cantidad:l.cantidad,precio:l.precio,tasa:l.tasa,subtotal:l.subtotal,impuesto:l.impuesto,
                descontada:l.descuento>0,operacion:None}).collect()
        } else { preparar_lineas(db,ambito.empresa,&entrada.lineas,false)? };
        let fiscal_lineas=lineas.iter().zip(&entrada.lineas).zip(codigos).map(|((linea,fila),codigo)|json!({
            "iva_codigo":codigo,"descuento_centavos":fila.descuento,
            "cantidad":linea.cantidad,"precio":linea.precio,"subtotal":linea.subtotal,"impuesto":linea.impuesto,
        })).collect::<Vec<_>>();
        entrada.fiscal["emisor"]=json!({"ruc":ruc,"razon_social":razon_social,"direccion":direccion});
        entrada.fiscal["proveedor"]=json!({"nombre":nombre,"identificacion":identificacion,"tipo_sri":tipo_sri,"direccion":direccion_proveedor});
        entrada.fiscal["numero"]=json!(identidad.numero);
        entrada.fiscal["clave_acceso"]=json!(identidad.clave_acceso);
        entrada.fiscal["ambiente"]=json!(config.ambiente.to_string());
        entrada.fiscal["tipo_emision"]=json!("1");
        entrada.fiscal["lineas"]=json!(fiscal_lineas);
        entrada.fiscal["clave_operacion"]=json!(clave);
        entrada.fiscal["huella_operacion"]=json!(huella);
        if let (Some(reembolso), Some(sustentos))=(reembolso,&sustentos) {
            entrada.fiscal["reembolso"]=reembolso;
            entrada.fiscal["claves_reembolso"]=json!(sustentos.claves);
        }
        let xml=super::liquidacion::generar_xml(&entrada.fiscal,fecha,&lineas)?;
        crate::modulos::configuracion::empresas::firma::validar_xml(proyecto,"liquidacionCompra",&xml,false).map_err(error_formulario)?;
        entrada.fiscal["xml_generado"]=json!(xml);
        registrar_compra(db,ambito,usuario,entrada,"liquidaciones",Some(lineas))
    })
}

fn liquidacion_previa(db: &mut Conexion, ambito: &Ambito, clave: &str, huella: &str) -> Result<Option<Guardada>,Error> {
    let campo_clave = db.sql("JSON_UNQUOTE(JSON_EXTRACT(d.datos_factura,'$.clave_operacion'))", "CAST(d.datos_factura AS JSONB)->>'clave_operacion'");
    let campo_huella = db.sql("JSON_UNQUOTE(JSON_EXTRACT(d.datos_factura,'$.huella_operacion'))", "CAST(d.datos_factura AS JSONB)->>'huella_operacion'");
    type Anterior = (u64,String,u64,u64,Option<u64>,Option<String>,bool,u64);
    let anterior:Option<Anterior> = db.exec_first(format!("SELECT d.id,d.numero,d.subtotal,d.impuesto,
        (SELECT a.id FROM co_asientos a WHERE a.id_empresa=d.id_empresa AND a.origen='comercial.documento' AND a.id_origen=d.id LIMIT 1),
        {campo_huella},d.anulado_at IS NOT NULL,d.id_sucursal FROM com_documentos d WHERE d.id_empresa=? AND d.modulo='compras'
        AND d.tipo='liquidaciones' AND {campo_clave}=?"),(ambito.empresa,clave))?;
    let Some((id,numero,subtotal,impuesto,asiento,previa,anulada,sucursal))=anterior else { return Ok(None) };
    if previa.as_deref()!=Some(huella) || anulada || sucursal!=ambito.sucursal {
        return Err(Error::Conflicto("La referencia de operación corresponde a otra liquidación."));
    }
    Ok(Some(Guardada{id,numero,subtotal,impuesto,asiento:asiento.ok_or(Error::Conflicto("La liquidación previa no tiene un asiento vinculado."))?}))
}

pub(super) fn bloquear_contexto(db: &mut Conexion, ambito: &Ambito) -> Result<(), Error> {
    let empresa = ambito.empresa;
    let activo: Option<bool> = db.exec_first(
        "SELECT configuracion_inicial_pendiente FROM erp_empresas
        WHERE id = ? AND deleted_at IS NULL FOR UPDATE",
        (empresa,),
    )?;
    if activo != Some(false) {
        return Err(Error::Conflicto(
            "Completa la configuración inicial antes de registrar compras.",
        ));
    }
    let sucursal: Option<u64> = db.exec_first(
        "SELECT id FROM erp_sucursales WHERE id_empresa = ? AND id = ? FOR UPDATE",
        (empresa, ambito.sucursal),
    )?;
    if sucursal.is_none() {
        return Err(Error::Conflicto("Selecciona una sucursal de tu empresa."));
    }
    Ok(())
}

fn registrar_en_contexto(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    entrada: Entrada<'_>,
) -> Result<Guardada, Error> {
    registrar_compra(db, ambito, usuario, entrada, "documentos", None)
}

fn registrar_compra(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    entrada: Entrada<'_>,
    tipo: &'static str,
    preparadas: Option<Vec<Linea>>,
) -> Result<Guardada, Error> {
    let empresa = ambito.empresa;
    let (tercero,identificacion): (String,String) = db.exec_first("SELECT nombre,identificacion FROM erp_proveedores WHERE id_empresa = ? AND id = ? AND activo AND deleted_at IS NULL FOR UPDATE",
        (empresa, entrada.proveedor))?.ok_or_else(|| campo("id_tercero", "Selecciona un proveedor activo de tu empresa."))?;
    let serie = entrada.numero.replace('-', "");
    let serie = (entrada.numero.len() == 17
        && serie.len() == 15
        && serie.bytes().all(|b| b.is_ascii_digit()))
    .then_some(&serie);
    let emisor = if tipo == "liquidaciones" { 0 } else { entrada.proveedor };
    if tipo=="documentos" && (entrada.fiscal["clave_acceso"].as_str().map(|clave|super::liquidacion_reembolso::usado(db,empresa,clave)).transpose()?.unwrap_or(false)
        || super::liquidacion_reembolso::usado_numero(db,empresa,&identificacion,&entrada.numero)?) {
        return Err(Error::Conflicto("Esta factura ya sustenta una liquidación de reembolso vigente."));
    }
    if db.exec_first::<u64, _>("SELECT id FROM com_documentos WHERE id_empresa = ? AND modulo = 'compras' AND tipo = ? AND emisor = ?
        AND (numero = ? OR (LENGTH(numero) = 49 AND SUBSTR(numero,9,2) = '01' AND SUBSTR(numero,24,1) IN ('1','2') AND SUBSTR(numero,25,15) = ?)) LIMIT 1",
        (empresa, tipo, emisor, &entrada.numero, serie))?.is_some() {
        return Err(Error::Conflicto("El número ya está registrado para este tipo de documento y emisor."));
    }
    let mut lineas = match preparadas {
        Some(lineas) => lineas,
        None => preparar_lineas(db, empresa, &entrada.lineas, entrada.usa_iva_producto)?,
    };
    let bodega = if lineas.iter().any(|linea| linea.inventariable) {
        let principal: u64 = db.exec_first(
            "SELECT id FROM inv_bodegas WHERE id_empresa = ? AND activo AND es_principal LIMIT 1 FOR UPDATE", (empresa,))?
            .ok_or_else(|| campo("id_bodega", "Registra una bodega principal activa para recibir la mercadería de esta compra."))?;
        if entrada.bodega.is_some_and(|id| id != principal) {
            return Err(campo(
                "id_bodega",
                "Selecciona la bodega principal de la empresa para recibir la compra.",
            ));
        }
        Some(principal)
    } else if entrada.bodega.is_some() {
        return Err(campo(
            "id_bodega",
            "Agrega al menos un producto de inventario para usar una bodega.",
        ));
    } else {
        None
    };
    let subtotal: u64 = lineas.iter().map(|linea| linea.subtotal).sum();
    let impuesto: u64 = lineas.iter().map(|linea| linea.impuesto).sum();
    let marca = marca(db);
    let id = insertar_id(db, &format!("INSERT INTO com_documentos
        (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_proveedor,tercero,fecha,id_bodega,subtotal,impuesto,total,observacion,datos_factura,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?, 'compras',?,?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
        mysql::Params::Positional(vec![empresa.into(),ambito.sucursal.into(),tipo.into(),(&entrada.numero).into(),
            emisor.into(),entrada.proveedor.into(),tercero.into(),entrada.fecha.into(),bodega.into(),
            subtotal.into(),impuesto.into(),(subtotal+impuesto).into(),entrada.observacion.into(),
            entrada.fiscal.to_string().into(),usuario.into()]))?;
    proyectos::asignar(db,ambito,id,entrada.proyecto)?;
    if let Some(bodega) = bodega {
        let mut orden: Vec<_> = lineas
            .iter_mut()
            .filter(|linea| linea.inventariable)
            .collect();
        orden.sort_by_key(|linea| linea.producto);
        for linea in orden {
            linea.operacion = Some(entrada_stock(db, empresa, usuario, bodega, id, linea)?);
        }
    }
    for linea in &lineas {
        db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,id_producto,id_operacion,descripcion,cantidad,precio,tasa,subtotal,impuesto,total)
            VALUES (?,?,?,?,?,?,?,?,?,?,?)", (empresa, id, linea.producto, linea.operacion, &linea.descripcion,
            linea.cantidad, linea.precio, linea.tasa, linea.subtotal, linea.impuesto, linea.subtotal + linea.impuesto))?;
    }
    let asiento = if tipo=="liquidaciones" && entrada.fiscal["reembolso"].is_object() {
        super::liquidacion_reembolso::asiento(db,ambito,usuario,id,entrada.fecha,&entrada.numero,subtotal,impuesto,&entrada.fiscal["reembolso"])?
    } else { contabilizar(
        db,
        empresa,
        usuario,
        id,
        (entrada.fecha, &entrada.numero),
        lineas.iter().map(|l| (l.producto, l.inventariable, l.cuenta_compra, l.subtotal)),
        (subtotal, impuesto),
    )? };
    Ok(Guardada {
        id,
        numero: entrada.numero,
        subtotal,
        impuesto,
        asiento,
    })
}

pub fn previsualizar_xml(db: &mut Conexion, ambito: &Ambito, xml: &str) -> Result<Value, Error> {
    let factura = match xml_compra::revisar(xml, &ruc_empresa(db, ambito)?)? {
        xml_compra::Revision::Registrable(factura) => factura,
        xml_compra::Revision::Consulta { motivo, mut datos } => {
            datos["solo_consulta"] = json!(true);
            datos["motivo"] = json!(motivo);
            return Ok(datos);
        }
    };
    validar_compra_xml(db, ambito, &factura)?;
    proveedor_existente(db, ambito.empresa, &factura)?;
    let codigos: BTreeSet<_> = factura
        .lineas
        .iter()
        .map(|linea| linea.codigo.to_lowercase())
        .filter(|codigo| !codigo.is_empty() && codigo.chars().count() <= 128)
        .collect();
    let mut catalogo = BTreeMap::new();
    if !codigos.is_empty() {
        let marcas = vec!["?"; codigos.len()].join(",");
        let parametros = mysql::Params::Positional(
            std::iter::once(ambito.empresa.into())
                .chain(codigos.into_iter().map(mysql::Value::from))
                .collect(),
        );
        let productos: Vec<(u64,String,String,bool)> = db.exec(format!("SELECT id,LOWER(codigo),CONCAT(codigo,' · ',nombre),COALESCE(tipo_producto,'producto')='producto'
            FROM inv_productos WHERE id_empresa = ? AND activo AND LOWER(codigo) IN ({marcas}) ORDER BY id"),parametros)?;
        for (id, codigo, nombre, inventariable) in productos {
            catalogo.entry(codigo).or_insert((id, nombre, inventariable));
        }
    }
    let lineas: Vec<_> = factura.lineas.iter().map(|linea| {
        let producto = catalogo.get(&linea.codigo.to_lowercase()).map(|(id,nombre,inventariable)|
            json!({"id":id.to_string(),"nombre":nombre,"inventariable":inventariable}));
        json!({"codigo":linea.codigo,"descripcion":linea.descripcion,"cantidad":xml_compra::decimal(linea.cantidad,3),
            "precio":xml_compra::decimal(linea.precio,4),"subtotal":xml_compra::decimal(linea.subtotal,2),
            "iva":xml_compra::decimal(linea.impuesto,2),"producto":producto})
    }).collect();
    Ok(
        json!({"numero":factura.numero,"fecha":factura.fecha,"ruc":factura.ruc,"proveedor":factura.proveedor,
        "total":xml_compra::decimal(factura.subtotal + factura.impuesto,2),
        "requiere_pago":factura.fiscal["pagos"].as_array().is_some_and(Vec::is_empty),"lineas":lineas}),
    )
}

pub fn guardar_xml(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    datos: &Value,
) -> Result<Guardada, Error> {
    let datos = datos
        .as_object()
        .ok_or_else(|| campo("xml_compra", "Selecciona una factura XML."))?;
    if datos.contains_key("recepciones") || datos.contains_key("lineas_orden") {
        return Err(campo(
            "recepciones",
            "Confirma desde el cotejo de la orden para aplicar la factura a sus recepciones.",
        ));
    }
    let xml = datos
        .get("xml_compra")
        .and_then(Value::as_str)
        .filter(|xml| !xml.is_empty())
        .ok_or_else(|| campo("xml_compra", "Selecciona una factura XML."))?;
    let asignaciones = datos
        .get("productos")
        .and_then(Value::as_array)
        .filter(|ids| (1..=100).contains(&ids.len()))
        .ok_or_else(|| {
            campo(
                "productos",
                "Confirma la vinculación de todas las líneas del XML.",
            )
        })?
        .iter()
        .enumerate()
        .map(|(i, id)| {
            if id.is_null() {
                return Ok(None);
            }
            numero(Some(id), 0)
                .filter(|id| (1..=i64::MAX as u64).contains(id))
                .map(Some)
                .ok_or_else(|| {
                    campo(
                        format!("lineas.{i}.id_producto"),
                        "Selecciona un producto activo o registra esta línea como gasto.",
                    )
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let observacion = texto(datos, "observacion", 500)?;
    let plazo = importe(datos, "plazo_dias", 0, 0, 3650, true)?;
    let pago = texto(datos, "forma_pago", 2)?;
    db.escritura(|db| {
        bloquear_contexto(db, ambito)?;
        let mut factura = leer_xml(db, ambito, xml)?;
        if factura.lineas.len() != asignaciones.len() {
            return Err(campo(
                "productos",
                "Conserva todas las líneas de la factura importada.",
            ));
        }
        completar_pago_xml(&mut factura, pago, plazo)?;
        predeterminados::capturar(db, ambito.empresa, usuario, predeterminados::Base::Compra, datos, &mut factura.fiscal)
            .map_err(error_formulario)?;
        let proveedor = match proveedor_existente(db, ambito.empresa, &factura)? {
            Some(id) => id,
            None => crear_proveedor_xml(db, ambito.empresa, usuario, &factura)?,
        };
        let lineas = factura
            .lineas
            .iter()
            .zip(asignaciones)
            .map(|(linea, producto)| Fila {
                producto,
                descripcion: Some(&linea.descripcion),
                cantidad: linea.cantidad,
                precio: linea.precio,
                tasa: linea.tasa,
                descuento: linea.descuento,
                impuesto_xml: Some(linea.impuesto),
            })
            .collect();
        let entrada = Entrada {
            proveedor,
            proyecto: proyectos::seleccion(datos.get("id_proyecto"))?,
            bodega: None,
            numero: factura.numero,
            fecha: &factura.fecha,
            observacion,
            usa_iva_producto: false,
            fiscal: factura.fiscal,
            lineas,
        };
        registrar_en_contexto(db, ambito, usuario, entrada)
    })
}

pub(super) fn completar_pago_xml(
    factura: &mut xml_compra::Factura,
    pago: Option<&str>,
    plazo: Option<u64>,
) -> Result<(), Error> {
    if factura.fiscal["pagos"]
        .as_array()
        .is_some_and(Vec::is_empty)
    {
        let pago = pago
            .filter(|pago| PAGOS.iter().any(|(codigo, _)| codigo == pago))
            .ok_or_else(|| campo("forma_pago", "Indica la forma de pago de la compra."))?;
        factura.fiscal["forma_pago"] = json!(pago);
    }
    if let Some(plazo) = plazo {
        factura.fiscal["plazo_dias"] = json!(plazo);
    }
    Ok(())
}

pub(super) fn leer_xml(
    db: &mut Conexion,
    ambito: &Ambito,
    xml: &str,
) -> Result<xml_compra::Factura, Error> {
    let factura = xml_compra::leer(xml, &ruc_empresa(db, ambito)?)?;
    validar_compra_xml(db, ambito, &factura)?;
    Ok(factura)
}

fn ruc_empresa(db: &mut Conexion, ambito: &Ambito) -> Result<String, Error> {
    db.exec_first(
        "SELECT COALESCE(ruc,'') FROM erp_empresas WHERE id = ? AND deleted_at IS NULL",
        (ambito.empresa,),
    )?
    .ok_or(Error::Conflicto("Selecciona una empresa activa."))
}

fn validar_compra_xml(db: &mut Conexion, ambito: &Ambito, factura: &xml_compra::Factura) -> Result<(), Error> {
    if factura.fecha[..4].parse() != Ok(ambito.periodo) {
        return Err(campo(
            "fecha",
            format!(
                "La fecha del XML debe pertenecer al período {}.",
                ambito.periodo
            ),
        ));
    }
    let numero_xml = factura.numero.replace('-', "");
    let duplicada: Option<u64> = db.exec_first(
        "SELECT d.id FROM com_documentos d
        JOIN erp_proveedores p ON p.id_empresa = d.id_empresa AND p.id = d.id_proveedor
        WHERE d.id_empresa = ? AND d.modulo = 'compras' AND d.tipo = 'documentos'
          AND p.tipo_identificacion = 'ruc' AND p.identificacion = ?
          AND (d.numero = ? OR (LENGTH(d.numero) = 49 AND SUBSTR(d.numero,9,2) = '01'
            AND SUBSTR(d.numero,24,1) IN ('1','2') AND SUBSTR(d.numero,25,15) = ?)) LIMIT 1",
        (ambito.empresa, &factura.ruc, &factura.numero, numero_xml),
    )?;
    if duplicada.is_some() {
        return Err(Error::Conflicto(
            "Este comprobante ya está registrado como compra del proveedor.",
        ));
    }
    if super::liquidacion_reembolso::usado_numero(db,ambito.empresa,&factura.ruc,&factura.numero)? {
        return Err(Error::Conflicto("Este comprobante ya sustenta una liquidación de reembolso vigente."));
    }
    Ok(())
}

fn proveedor_existente(
    db: &mut Conexion,
    empresa: u64,
    factura: &xml_compra::Factura,
) -> Result<Option<u64>, Error> {
    let proveedor: Option<(u64,bool)> = db.exec_first("SELECT id,activo AND deleted_at IS NULL
        FROM erp_proveedores WHERE id_empresa = ? AND tipo_identificacion = 'ruc' AND identificacion = ?",
        (empresa,&factura.ruc))?;
    match proveedor {
        Some((_, false)) => Err(campo(
            "id_tercero",
            "El proveedor del XML está inactivo o eliminado. Revisa su ficha antes de continuar.",
        )),
        Some((id, true)) => Ok(Some(id)),
        None => Ok(None),
    }
}

fn crear_proveedor_xml(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    factura: &xml_compra::Factura,
) -> Result<u64, Error> {
    let marca = marca(db);
    let ignorar = db.sql(
        "ON DUPLICATE KEY UPDATE id = id",
        "ON CONFLICT (id_tipo_identificacion,identificacion) DO NOTHING",
    );
    db.exec_drop(&format!("INSERT INTO personas (id_tipo_identificacion,identificacion,nombre,direccion,id_usuario_creacion,created_at,updated_at)
        VALUES (2,?,?,?,?,{marca},{marca}) {ignorar}"), (&factura.ruc,&factura.proveedor,&factura.direccion,usuario))?;
    let (persona,nombre,direccion,email,telefono): (u64,String,Option<String>,Option<String>,Option<String>) = db.exec_first(
        "SELECT id,TRIM(CONCAT(nombre,' ',COALESCE(apellido,''))),direccion,email,telefono FROM personas
         WHERE id_tipo_identificacion = 2 AND identificacion = ? FOR UPDATE", (&factura.ruc,))?
         .ok_or_else(|| campo("id_tercero","Revisa la ficha de la persona del proveedor."))?;
    let nombre = if nombre.is_empty() {
        &factura.proveedor
    } else {
        &nombre
    };
    let nombre = nombre.chars().take(160).collect::<String>();
    let direccion = direccion.as_ref().or(factura.direccion.as_ref());
    let email = email.filter(|dato| dato.chars().count() <= 254);
    let telefono = telefono.filter(|dato| dato.chars().count() <= 30);
    insertar_id(db,&format!("INSERT INTO erp_proveedores (id_empresa,id_persona,tipo_identificacion,identificacion,nombre,direccion,email,telefono,activo,
        created_at,updated_at) VALUES (?,?,'ruc',?,?,?,?,?,TRUE,{marca},{marca})"),
        (empresa,persona,&factura.ruc,nombre,direccion,email,telefono)).map_err(Error::from)
}

fn entrada_stock(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    bodega: u64,
    documento: u64,
    linea: &Linea,
) -> Result<u64, Error> {
    let producto = linea.producto.unwrap();
    let (anterior, promedio): (u64, u64) = db
        .exec_first(
            "SELECT cantidad,costo_promedio FROM inv_existencias
        WHERE id_empresa = ? AND id_producto = ? AND id_bodega = ? FOR UPDATE",
            (empresa, producto, bodega),
        )?
        .unwrap_or_default();
    let saldo = anterior
        .checked_add(linea.cantidad)
        .filter(|saldo| *saldo <= 1_000_000_000)
        .ok_or_else(|| {
            campo(
                "cantidad",
                "El movimiento supera el máximo de existencia admitido.",
            )
        })?;
    let costo = if linea.descontada {
        (linea.subtotal * 100_000 + linea.cantidad / 2) / linea.cantidad
    } else {
        linea.precio
    };
    let promedio = ((u128::from(anterior) * u128::from(promedio)
        + u128::from(linea.cantidad) * u128::from(costo)
        + u128::from(saldo / 2))
        / u128::from(saldo)) as u64;
    let referencia = format!("compras/{documento}");
    let huella = format!("{:x}", Sha256::digest(json!({
        "tipo":"entrada","id_producto":producto,"id_bodega":bodega,"id_bodega_destino":null,
        "cantidad":linea.cantidad,"costo_unitario":costo,"motivo":"Registro de compra","referencia":referencia,
    }).to_string().as_bytes()));
    let marca = marca(db);
    let operacion = insertar_id(db, &format!("INSERT INTO inv_operaciones (id_empresa,id_usuario,id_producto,id_bodega,tipo,cantidad,costo_unitario,motivo,referencia,huella,created_at)
        VALUES (?,?,?,?,'entrada',?,?,'Registro de compra',?,?,{marca})"),
        (empresa, usuario, producto, bodega, linea.cantidad, costo, referencia, huella))?;
    let sql = db.sql(
        "INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (?,?,?,?,?)
        ON DUPLICATE KEY UPDATE cantidad = VALUES(cantidad), costo_promedio = VALUES(costo_promedio)",
        "INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (?,?,?,?,?)
        ON CONFLICT (id_empresa,id_producto,id_bodega) DO UPDATE SET cantidad = EXCLUDED.cantidad,costo_promedio = EXCLUDED.costo_promedio",
    );
    db.exec_drop(sql, (empresa, producto, bodega, saldo, promedio))?;
    db.exec_drop("INSERT INTO inv_kardex (id_empresa,id_operacion,id_producto,id_bodega,variacion,saldo_anterior,saldo,costo_unitario,costo_promedio)
        VALUES (?,?,?,?,?,?,?,?,?)", (empresa, operacion, producto, bodega, linea.cantidad, anterior, saldo, costo, promedio))?;
    use crate::modulos::inventarios::wms;
    wms::entrada(db,wms::Movimiento{empresa,usuario,producto,bodega,operacion,cantidad:linea.cantidad,anterior},None)?;
    Ok(operacion)
}

pub(in crate::modulos) fn reglas_contables(
    db: &mut Conexion,
    empresa: u64,
    fecha: &str,
) -> Result<Value, Error> {
    let inicio = db.sql("CAST(fecha_inicio AS CHAR)", "CAST(fecha_inicio AS TEXT)");
    let Some((true, inicio, reglas)): Option<(bool, Option<String>, String)> = db.exec_first(
        format!(
            "SELECT activa,{inicio},reglas FROM co_integraciones WHERE id_empresa = ? FOR UPDATE"
        ),
        (empresa,),
    )?
    else {
        return Err(campo(
            "contabilidad",
            "Activa la contabilización automática en Contabilidad para registrar la factura de compra.",
        ));
    };
    let inicio = inicio.ok_or_else(|| campo(
        "contabilidad",
        "Configura una fecha de inicio para la contabilización automática.",
    ))?;
    if fecha < inicio.as_str() {
        return Err(campo(
            "contabilidad",
            "La contabilización automática debe estar vigente desde la fecha de la factura de compra.",
        ));
    }
    serde_json::from_str(&reglas).map_err(|_| {
        campo(
            "contabilidad",
            "Revisa las reglas de contabilización automática.",
        )
    })
}

// Para compras anteriores a la integración. No se vuelven a ingresar existencias.
pub(super) fn contabilizar_registrada(
    db: &mut Conexion, ambito: &Ambito, usuario: u64, doc: u64,
) -> Result<Option<u64>, Error> {
    db.escritura(|db| {
        bloquear_contexto(db, ambito)?;
        let empresa = ambito.empresa;
        let texto = db.sql("CHAR", "TEXT");
        let factura: Option<(String, String, u64, u64, u64, bool)> = db.exec_first(format!(
            "SELECT numero,CAST(fecha AS {texto}),subtotal,impuesto,total,anulado_at IS NOT NULL
             FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras'
             AND tipo='documentos' AND fecha BETWEEN ? AND ? FOR UPDATE"),
            (empresa, ambito.sucursal, doc, format!("{}-01-01", ambito.periodo), format!("{}-12-31", ambito.periodo)))?;
        let Some((numero, fecha, subtotal, impuesto, total, anulada)) = factura else { return Ok(None) };
        if anulada { return Err(Error::Conflicto("La factura está anulada.")); }
        if let Some(asiento) = db.exec_first("SELECT id FROM co_asientos WHERE id_empresa=? AND origen='comercial.documento' AND id_origen=?", (empresa, doc))? {
            return Ok(Some(asiento));
        }
        if db.exec_first::<u64, _>("SELECT id_factura FROM com_facturas_recepciones WHERE id_empresa=? AND id_factura=? LIMIT 1", (empresa, doc))?.is_some() {
            return Err(Error::Conflicto("Revisa el asiento del cotejo de recepciones antes de contabilizar esta compra."));
        }
        type Fila = (Option<u64>, Option<u64>, u64, u64, Option<String>, Option<String>, Option<String>);
        let filas: Vec<Fila> = db.exec(
            "SELECT l.id_producto,l.id_operacion,l.subtotal,l.impuesto,p.tipo_producto,COALESCE(t.cuentas,p.cuentas),m.tipo
             FROM com_lineas l LEFT JOIN inv_productos p ON p.id_empresa=l.id_empresa AND p.id=l.id_producto
             LEFT JOIN inv_categorias c ON c.id_empresa=p.id_empresa AND c.id=p.id_categoria
             LEFT JOIN inv_plantillas_contables t ON t.id_empresa=c.id_empresa AND t.id=c.id_plantilla_contable
             LEFT JOIN inv_operaciones m ON m.id_empresa=l.id_empresa AND m.id=l.id_operacion AND m.id_producto=l.id_producto
             WHERE l.id_empresa=? AND l.id_documento=? ORDER BY l.id", (empresa, doc))?;
        if filas.is_empty() || subtotal.checked_add(impuesto) != Some(total)
            || filas.iter().map(|l| u128::from(l.2)).sum::<u128>() != u128::from(subtotal)
            || filas.iter().map(|l| u128::from(l.3)).sum::<u128>() != u128::from(impuesto) {
            return Err(Error::Conflicto("El detalle de la compra no coincide con sus totales."));
        }
        let mut lineas = Vec::new();
        for (producto, operacion, base, _, tipo, cuentas, movimiento) in filas {
            if (operacion.is_some() && movimiento.as_deref() != Some("entrada"))
                || (tipo.as_deref() == Some("producto") && operacion.is_none())
                || (producto.is_some() && tipo.is_none()) {
                return Err(Error::Conflicto("Revisa el producto y su entrada de inventario antes de contabilizar la compra."));
            }
            let cuenta = if tipo.as_deref() == Some("no_inventariable") && operacion.is_none() {
                let mapa: Value = serde_json::from_str(cuentas.as_deref().unwrap_or("null"))
                    .map_err(|_| campo("contabilidad", "Revisa la cuenta de compra del producto."))?;
                id_regla(&mapa["compras"])
            } else { None };
            lineas.push((producto, operacion.is_some(), cuenta, base));
        }
        contabilizar(db, empresa, usuario, doc, (&fecha, &numero), lineas.into_iter(), (subtotal, impuesto)).map(Some)
    })
}

fn contabilizar(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    doc: u64,
    (fecha, numero): (&str, &str),
    lineas: impl Iterator<Item = (Option<u64>, bool, Option<u64>, u64)>,
    (subtotal, impuesto): (u64, u64),
) -> Result<u64, Error> {
    if subtotal == 0 && impuesto == 0 {
        return Err(campo(
            "total",
            "El total de la factura debe ser mayor que cero para generar su asiento contable.",
        ));
    }
    let reglas = reglas_contables(db, empresa, fecha)?;
    let mut inventario = 0;
    let mut compras = 0;
    let mut por_producto = BTreeMap::new();
    for (producto, inventariable, cuenta, base) in lineas {
        if base == 0 { continue; }
        if inventariable {
            inventario += base;
        } else if let (Some(producto), Some(cuenta)) = (producto, cuenta) {
            *por_producto.entry((producto, cuenta)).or_insert(0) += base;
        } else {
            compras += base;
        }
    }
    let mut partidas = Vec::new();
    let regla = |clave, importe, haber| partida(&reglas, clave, importe, haber);
    partidas.extend(regla("inventario", inventario, false)?);
    partidas.extend(
        por_producto
            .into_iter()
            .map(|((_, cuenta), importe)| (cuenta, importe, 0)),
    );
    partidas.extend(regla("compras", compras, false)?);
    partidas.extend(regla("impuesto_compras", impuesto, false)?);
    partidas.extend(regla("proveedores", subtotal + impuesto, true)?);
    publicar_asiento(
        db,
        empresa,
        usuario,
        doc,
        fecha,
        &format!("Compras · {numero}"),
        partidas,
    )
}

pub(super) fn partida(
    reglas: &Value,
    clave: &str,
    importe: u64,
    haber: bool,
) -> Result<Option<(u64, u64, u64)>, Error> {
    if importe == 0 {
        return Ok(None);
    }
    let id = id_regla(&reglas[clave]).ok_or_else(|| {
        campo(
            "contabilidad",
            format!("Configura la regla contable «{clave}»."),
        )
    })?;
    Ok(Some(if haber {
        (id, 0, importe)
    } else {
        (id, importe, 0)
    }))
}

pub(super) fn publicar_asiento(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    doc: u64,
    fecha: &str,
    concepto: &str,
    partidas: Vec<(u64, u64, u64)>,
) -> Result<u64, Error> {
    publicar_asiento_con_origen(db, empresa, usuario, doc, fecha, concepto, partidas, "comercial.documento")
}

pub(super) fn publicar_asiento_con_origen(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    doc: u64,
    fecha: &str,
    concepto: &str,
    partidas: Vec<(u64, u64, u64)>,
    origen: &str,
) -> Result<u64, Error> {
    asiento_operativo(db, empresa, usuario, doc, fecha, concepto, partidas, origen, &[], None, false)
}

pub(super) fn publicar_cobro(
    db: &mut Conexion, empresa: u64, usuario: u64, operacion: u64, fecha: &str, concepto: &str,
    importe: u64, efectivo: u64, cliente: u64,
) -> Result<u64, Error> {
    asiento_operativo(db, empresa, usuario, operacion, fecha, concepto,
        vec![(efectivo,importe,0),(cliente,0,importe)], "tesoreria.operacion", &[efectivo], Some("operacion"), true)
}

pub(in crate::modulos) fn asiento_operativo(
    db: &mut Conexion, empresa: u64, usuario: u64, doc: u64, fecha: &str, concepto: &str,
    partidas: Vec<(u64,u64,u64)>, origen: &str, efectivo: &[u64], flujo: Option<&str>,
    exigir_activos: bool,
) -> Result<u64, Error> {
    let partidas: Vec<_> = partidas.into_iter().filter(|&(_, debe, haber)| debe != 0 || haber != 0).collect();
    let cuentas: BTreeSet<_> = partidas.iter().map(|p| p.0).collect();
    let (debe, haber) = partidas.iter().try_fold((0_u64, 0_u64), |(debe, haber), &(_, cargo, abono)| {
        Some((debe.checked_add(cargo)?, haber.checked_add(abono)?))
    }).filter(|&(debe, haber)| debe <= i64::MAX as u64 && haber <= i64::MAX as u64)
        .ok_or_else(|| campo("contabilidad", "El total del asiento supera el límite admitido."))?;
    if partidas.iter().any(|&(_, debe, haber)| debe > 0 && haber > 0) {
        return Err(campo("contabilidad", "Cada partida debe registrar un importe en el debe o en el haber."));
    }
    if cuentas.len() < 2 || debe == 0 || debe != haber {
        return Err(campo(
            "contabilidad",
            "El asiento debe cuadrar y afectar al menos dos cuentas distintas.",
        ));
    }
    let marcas = vec!["?"; cuentas.len()].join(",");
    let parametros = mysql::Params::Positional(
        std::iter::once(empresa)
            .chain(cuentas.iter().copied())
            .map(mysql::Value::from)
            .collect(),
    );
    let auxiliares: Vec<(u64, String, bool)> = db.exec(
        format!(
            "SELECT id,clase,efectivo FROM co_cuentas
        WHERE id_empresa = ? AND activo AND auxiliar AND id IN ({marcas}) ORDER BY id FOR UPDATE"
        ),
        parametros,
    )?;
    if auxiliares.len() != cuentas.len()
        || auxiliares.iter().any(|cuenta| cuenta.2 != efectivo.contains(&cuenta.0))
        || exigir_activos && auxiliares.iter().any(|cuenta| cuenta.1 != "activo") {
        return Err(campo(
            "contabilidad",
            if exigir_activos {"Configura una cuenta de efectivo y una cuenta por cobrar de activo, auxiliares y activas."}
            else if flujo.is_some() {"Revisa las cuentas auxiliares de efectivo y las contrapartidas de tesorería."}
            else {"Las partidas del asiento requieren cuentas auxiliares activas de la empresa sin efectivo."},
        ));
    }
    if flujo == Some("apertura")
        && auxiliares.iter().any(|(_, clase, _)| matches!(clase.as_str(), "ingreso" | "gasto"))
    {
        return Err(campo("flujo_contable","Una apertura solo puede usar cuentas de activo, pasivo y patrimonio."));
    }
    let periodo: u64 = db
        .exec_first(
            "SELECT id FROM co_periodos WHERE id_empresa = ? AND cerrado_at IS NULL
        AND desde <= ? AND hasta >= ? ORDER BY id LIMIT 1 FOR UPDATE",
            (empresa, fecha, fecha),
        )?
        .ok_or(Error::Conflicto(
            "La fecha debe pertenecer a un período contable abierto.",
        ))?;
    let numero: u64 = db
        .exec_first(
            "SELECT COALESCE(MAX(numero),0)+1 FROM co_asientos WHERE id_empresa = ?",
            (empresa,),
        )?
        .unwrap_or(1);
    let marca = marca(db);
    let id = if let Some(flujo) = flujo {
        insertar_id(db,&format!("INSERT INTO co_asientos (id_empresa,id_periodo,numero,fecha,concepto,referencia,total,origen,id_origen,
            id_usuario_creacion,flujo,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
            (empresa,periodo,numero,fecha,concepto,format!("{origen}/{doc}"),debe,origen,doc,usuario,flujo))?
    } else {
        insertar_id(db,&format!("INSERT INTO co_asientos (id_empresa,id_periodo,numero,fecha,concepto,referencia,total,origen,id_origen,
            id_usuario_creacion,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
            (empresa,periodo,numero,fecha,concepto,format!("{origen}/{doc}"),debe,origen,doc,usuario))?
    };
    let cuentas_pat = auxiliares.iter().filter(|a| a.1 == "patrimonio").map(|a| a.0).collect::<BTreeSet<_>>();
    let tipo_pat = if flujo == Some("apertura") { "apertura" } else { "otro" };
    crate::modulos::contabilidad::asientos::insertar_partidas(db, empresa, id, partidas.into_iter().map(|(cuenta, debe, haber)| [
        cuenta.into(), debe.into(), haber.into(), mysql::Value::NULL,
        cuentas_pat.contains(&cuenta).then_some(tipo_pat).into(), mysql::Value::NULL,
    ]))?;
    proyectos::imputar(db,empresa,doc,id,origen)?;
    Ok(id)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn compra(numero: &str) -> Value {
        json!({
            "fecha":"2026-01-15","establecimiento":"001","punto_emision":"002","secuencial":numero,
            "id_tercero":3,"forma_pago":"20","plazo_dias":15,
            "lineas":[
                {"id_producto":4,"cantidad":"2","precio":"12.00","descuento":"4"},
                {"id_producto":5,"cantidad":"1","precio":"20","tasa":"90"}
            ]
        })
    }

    #[test]
    fn valida_serie_proveedor_periodo_y_precision_de_las_lineas() {
        let datos = compra("5");
        assert_eq!(validar(&datos, 2026, true).unwrap().numero, "001-002-000000005");
        assert!(matches!(validar(&datos, 2025, true), Err(Error::Campo(c, _)) if c == "fecha"));
        let mut invalida = datos.clone();
        invalida["clave_acceso"] = json!("1501202607179001234500110010020000000050012345616");
        assert!(matches!(validar(&invalida, 2026, true), Err(Error::Campo(c, _)) if c == "clave_acceso"));
        invalida = datos.clone();
        invalida["lineas"][0]["cantidad"] = json!("1.0001");
        assert!(
            matches!(validar(&invalida, 2026, true), Err(Error::Campo(c, _)) if c == "lineas.0.cantidad")
        );
        invalida = datos.clone();
        invalida["forma_pago"] = json!("99");
        assert!(matches!(validar(&invalida, 2026, true), Err(Error::Campo(c, _)) if c == "forma_pago"));
        assert!(matches!(validar(&invalida, 2026, false), Err(Error::Campo(c, _)) if c == "forma_pago"));
        invalida.as_object_mut().unwrap().remove("forma_pago");
        assert!(matches!(validar(&invalida, 2026, true), Err(Error::Campo(c, _)) if c == "forma_pago"));
        assert!(validar(&invalida, 2026, false).unwrap().fiscal.get("forma_pago").is_none());
        invalida = datos.clone();
        invalida["lineas"][0]["id_producto"] = Value::Null;
        assert!(
            matches!(validar(&invalida, 2026, true), Err(Error::Campo(c, _)) if c == "lineas.0.id_producto")
        );
        invalida = datos;
        invalida["clave_acceso"] = json!("1501202601179001234500110010020000000050012345618");
        assert!(validar(&invalida, 2026, true).is_ok());
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    #[ignore = "requiere el esquema Laravel en el PostgreSQL local descartable aitrol_pruebas"]
    fn compra_postgresql_guarda_y_revierte_inventario_y_asiento_juntos() {
        use crate::{persistencia::Base, postgresql::Configuracion};
        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores: BTreeMap<_, _> = dotenvy::from_path_iter(perfil)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(Base::Postgres(Configuracion {
            biblioteca: valores["AITROL_LIBPQ"].clone().into(),
            host: valores["DB_HOST"].clone(),
            puerto: valores["DB_PORT"].parse().unwrap(),
            base: valores["DB_DATABASE"].clone(),
            usuario: valores["DB_USERNAME"].clone(),
            clave: valores["DB_PASSWORD"].clone(),
            ssl: "disable".into(),
        }))
        .unwrap();
        for tabla in [
            "erp_empresas",
            "personas",
            "erp_proveedores",
            "erp_sucursales",
            "inv_bodegas",
            "inv_productos",
            "inv_categorias",
            "inv_plantillas_contables",
            "com_documentos",
            "com_lineas",
            "com_politicas_aprobacion_compra",
            "formularios_dinamicos",
            "formularios_versiones",
            "inv_operaciones",
            "inv_existencias",
            "inv_kardex",
            "co_cuentas",
            "co_periodos",
            "co_integraciones",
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
            "CREATE TEMP SEQUENCE proveedores_compra_prueba START WITH 100",
            "ALTER TABLE pg_temp.erp_proveedores ALTER COLUMN id SET DEFAULT nextval('proveedores_compra_prueba')",
            "INSERT INTO erp_empresas (id,ruc,razon_social,configuracion_inicial_pendiente)
                VALUES (1,'1000000000001','Empresa 1',FALSE),(2,'1000000000002','Empresa 2',FALSE)",
            "INSERT INTO erp_sucursales (id,id_empresa,codigo,nombre)
                VALUES (11,1,'MATRIZ','Matriz'),(12,1,'SUR','Sur')",
            "INSERT INTO erp_proveedores (id,id_empresa,id_persona,tipo_identificacion,identificacion,nombre,activo)
                VALUES (3,1,3,'ruc','1700000000001','Proveedor A',TRUE),(6,2,6,'ruc','1700000000002','Proveedor ajeno',TRUE)",
            "INSERT INTO inv_bodegas (id,id_empresa,id_sucursal,codigo,nombre,activo,es_principal)
                VALUES (7,1,11,'001','Principal',TRUE,TRUE)",
            "INSERT INTO inv_productos (id,id_empresa,codigo,nombre,unidad,tipo_producto,iva_codigo,activo,cuentas)
                VALUES (4,1,'P','Producto','unidad','producto',4,TRUE,NULL),
                (5,1,'S','Servicio','unidad','no_inventariable',0,TRUE,'{\"compras\":104}')",
            "INSERT INTO co_cuentas (id,id_empresa,codigo,nombre,clase,activo,auxiliar,efectivo)
                VALUES (101,1,'1','Inventario','activo',TRUE,TRUE,FALSE),
                (102,1,'2','IVA compras','activo',TRUE,TRUE,FALSE),
                (103,1,'3','Proveedores','pasivo',TRUE,TRUE,FALSE),
                (104,1,'4','Servicio','gasto',TRUE,TRUE,FALSE),
                (105,1,'5','Compras','gasto',TRUE,TRUE,FALSE)",
            "INSERT INTO co_periodos (id,id_empresa,nombre,desde,hasta)
                VALUES (9,1,'2026','2026-01-01','2026-12-31')",
            "INSERT INTO co_integraciones (id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES
                (1,TRUE,'2026-01-01','{\"inventario\":101,\"impuesto_compras\":102,\"proveedores\":103,\"compras\":105}','{}')",
        ] { db.exec_drop(sql, ()).unwrap_or_else(|e| panic!("{sql}: {e}")); }

        let ambito = Ambito {
            empresa: 1,
            sucursal: 12,
            periodo: 2026,
        };
        let mut documento = compra("5");
        documento["clave_acceso"] = json!("1501202601179001234500110010020000000050012345618");
        documento["campos_personalizados[orden_cliente]"] = json!("OC-CLIENTE-608");
        let resultado = guardar(&mut db, &ambito, 42, &documento).unwrap();
        assert_eq!(
            (
                resultado.numero.as_str(),
                resultado.subtotal,
                resultado.impuesto
            ),
            ("001-002-000000005", 4000, 300)
        );
        let cabecera: (u64,u64,u64,u64) = db.exec_first(
            "SELECT id_sucursal,id_bodega,total,id_usuario_creacion FROM com_documentos WHERE id = ?", (resultado.id,)).unwrap().unwrap();
        assert_eq!(cabecera, (12, 7, 4300, 42));
        let fiscal: String = db.exec_first("SELECT datos_factura FROM com_documentos WHERE id=?", (resultado.id,)).unwrap().unwrap();
        let fiscal: Value = serde_json::from_str(&fiscal).unwrap();
        assert_eq!(fiscal["campos_personalizados"]["valores"][0]["valor"], "OC-CLIENTE-608");
        let mut ajeno = compra("6");
        ajeno["campos_personalizados"] = json!({"total":"99"});
        assert!(matches!(guardar(&mut db,&ambito,42,&ajeno), Err(Error::Campo(clave,_)) if clave == "campos_personalizados"));
        let mut desactualizado = compra("6");
        desactualizado["revision_campos"] = json!(999);
        assert!(matches!(guardar(&mut db,&ambito,42,&desactualizado), Err(Error::Conflicto(_))));
        let asiento = resultado.asiento;
        let partida_doble: Vec<(u64,u64,u64)> = db.exec(
            "SELECT id_cuenta,debe,haber FROM co_lineas WHERE id_asiento = ? ORDER BY id_cuenta", (asiento,)).unwrap();
        assert_eq!(
            partida_doble,
            vec![
                (101, 2000, 0),
                (102, 300, 0),
                (103, 0, 4300),
                (104, 2000, 0)
            ]
        );
        let referencia: (u64,u64,u64) = db.exec_first(
            "SELECT id_origen,id_periodo,total FROM co_asientos WHERE id = ? AND origen = 'comercial.documento'", (asiento,)).unwrap().unwrap();
        assert_eq!(referencia, (resultado.id, 9, 4300));
        let saldo = |db: &mut Conexion| -> (u64, u64) {
            db.exec_first("SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_bodega = 7 AND id_producto = 4", ()).unwrap().unwrap()
        };
        assert_eq!(saldo(&mut db), (2000, 100000));
        assert!(matches!(
            guardar(&mut db, &ambito, 42, &documento),
            Err(Error::Conflicto(_))
        ));
        let mut ajeno = compra("6");
        ajeno["id_tercero"] = json!(6);
        assert!(
            matches!(guardar(&mut db,&ambito,42,&ajeno), Err(Error::Campo(c,_)) if c == "id_tercero")
        );

        db.exec_drop("UPDATE co_integraciones SET reglas = '{\"inventario\":101,\"proveedores\":103}' WHERE id_empresa = 1", ()).unwrap();
        assert!(
            matches!(guardar(&mut db,&ambito,42,&compra("6")), Err(Error::Campo(c,_)) if c == "contabilidad")
        );
        db.exec_drop("UPDATE co_integraciones SET reglas = '{\"inventario\":101,\"impuesto_compras\":102,\"proveedores\":103}' WHERE id_empresa = 1", ()).unwrap();
        db.exec_drop(
            "UPDATE co_periodos SET cerrado_at = CURRENT_TIMESTAMP WHERE id = 9",
            (),
        )
        .unwrap();
        assert!(matches!(
            guardar(&mut db, &ambito, 42, &compra("6")),
            Err(Error::Conflicto(_))
        ));
        assert_eq!(saldo(&mut db), (2000, 100000));
        for (tabla, total) in [
            ("com_documentos", 1),
            ("com_lineas", 2),
            ("co_asientos", 1),
            ("inv_operaciones", 1),
            ("inv_kardex", 1),
        ] {
            assert_eq!(
                db.exec_first::<u64, _>(format!("SELECT COUNT(*) FROM {tabla}"), ())
                    .unwrap(),
                Some(total),
                "{tabla}"
            );
        }
        db.exec_drop("UPDATE co_periodos SET cerrado_at = NULL WHERE id = 9", ())
            .unwrap();
        let mut sin_importe = compra("6");
        sin_importe["lineas"][0]["descuento"] = json!("24");
        sin_importe["lineas"][1]["descuento"] = json!("20");
        assert!(matches!(guardar(&mut db, &ambito, 42, &sin_importe), Err(Error::Campo(c, _)) if c == "total"));
        assert_eq!(saldo(&mut db), (2000, 100000));
        let mut siguiente = compra("6");
        siguiente["lineas"][0]["precio"] = json!(16);
        assert!(guardar(&mut db, &ambito, 42, &siguiente).unwrap().asiento > 0);
        assert_eq!(saldo(&mut db), (4000, 120000));

        let xml = super::super::xml_compra::pruebas::autorizado_con_iva_sobre_base_exacta();
        let vista = previsualizar_xml(&mut db, &ambito, &xml).unwrap();
        assert_eq!(vista["lineas"][0]["producto"]["id"], "4");
        assert_eq!(vista["lineas"][0]["producto"]["inventariable"], true);
        assert_eq!(vista["total"], "1.88");
        assert_eq!(vista["lineas"][0]["iva"], "0.25");
        assert_eq!(
            db.exec_first::<u64, _>("SELECT COUNT(*) FROM personas", ())
                .unwrap(),
            Some(0)
        );
        let datos = json!({"xml_compra":xml,"productos":[4],"observacion":"Comprobante de prueba",
            "lineas":[{"cantidad":999}],"fecha":"2026-12-31"});
        let saldo_previo = saldo(&mut db);
        db.exec_drop("UPDATE co_integraciones SET fecha_inicio = '2026-01-16' WHERE id_empresa = 1", ()).unwrap();
        assert!(matches!(guardar_xml(&mut db, &ambito, 42, &datos), Err(Error::Campo(c, mensaje))
            if c == "contabilidad" && mensaje.contains("desde la fecha")));
        assert_eq!(saldo(&mut db), saldo_previo);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM com_documentos WHERE numero='001-002-000000077'", ()).unwrap(), Some(0));
        db.exec_drop("UPDATE co_integraciones SET fecha_inicio = '2026-01-01' WHERE id_empresa = 1", ()).unwrap();
        db.exec_drop(
            "UPDATE co_periodos SET cerrado_at = CURRENT_TIMESTAMP WHERE id = 9",
            (),
        )
        .unwrap();
        assert!(matches!(
            guardar_xml(&mut db, &ambito, 42, &datos),
            Err(Error::Conflicto(_))
        ));
        assert_eq!(saldo(&mut db), saldo_previo);
        assert_eq!(
            db.exec_first::<u64, _>("SELECT COUNT(*) FROM personas", ())
                .unwrap(),
            Some(0)
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT COUNT(*) FROM erp_proveedores", ())
                .unwrap(),
            Some(2)
        );
        db.exec_drop("UPDATE co_periodos SET cerrado_at = NULL WHERE id = 9", ())
            .unwrap();
        let importada = guardar_xml(&mut db, &ambito, 42, &datos).unwrap();
        assert_eq!(
            (
                importada.numero.as_str(),
                importada.subtotal,
                importada.impuesto
            ),
            ("001-002-000000077", 163, 25)
        );
        assert_eq!(saldo(&mut db).0, saldo_previo.0 + 2000);
        let (fecha, fiscal, tasa): (String, String, u64) = db
            .exec_first(
                "SELECT CAST(d.fecha AS TEXT),d.datos_factura,l.tasa
            FROM com_documentos d JOIN com_lineas l ON l.id_documento = d.id WHERE d.id = ?",
                (importada.id,),
            )
            .unwrap()
            .unwrap();
        assert_eq!((fecha.as_str(), tasa), ("2026-01-15", 1500));
        let fiscal: Value = serde_json::from_str(&fiscal).unwrap();
        assert_eq!(fiscal["xml_recibido"], xml);
        assert_eq!(fiscal["pagos"][0]["importe"], "1.88");
        let partidas: Vec<(u64, u64, u64)> = db
            .exec(
                "SELECT id_cuenta,debe,haber FROM co_lineas
            WHERE id_asiento = ? ORDER BY id_cuenta",
                (importada.asiento,),
            )
            .unwrap();
        assert_eq!(
            partidas,
            vec![(101, 163, 0), (102, 25, 0), (103, 0, 188)]
        );
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM erp_proveedores p JOIN personas s ON s.id = p.id_persona
            WHERE p.id_empresa = 1 AND p.identificacion = '1792049504001' AND s.identificacion = p.identificacion",()).unwrap(),Some(1));
        assert!(matches!(
            guardar_xml(&mut db, &ambito, 42, &datos),
            Err(Error::Conflicto(_))
        ));
        assert!(matches!(
            previsualizar_xml(&mut db, &ambito, &xml),
            Err(Error::Conflicto(_))
        ));
        let campos = json!([{"tipo":"texto","etiqueta":"Referencia del cliente","clave_dato":"referencia",
            "lienzo":{"base":"orden-compra"}}]).to_string();
        db.exec_drop("INSERT INTO formularios_dinamicos (id,id_empresa,titulo,campos)
            VALUES (7,1,'Extensión de orden',?)", (&campos,)).unwrap();
        db.exec_drop("INSERT INTO formularios_versiones (id,id_formulario,revision,titulo,campos,publicado_por,publicado_at)
            VALUES (8,7,1,'Extensión de orden',?,42,CURRENT_TIMESTAMP)", (&campos,)).unwrap();
        let orden = json!({"id_tercero":3,"numero":"OC-94","fecha":"2026-01-15","revision_campos":8,
            "campos_personalizados":{"referencia":"Cliente-94"},
            "lineas":[{"id_producto":4,"cantidad":"1","precio":"10","tasa":"0"}]});
        let (id, pendiente) = guardar_orden(&mut db, &ambito, 42, "Compras", &orden).unwrap();
        assert!(!pendiente);
        let guardado: String = db.exec_first("SELECT datos_factura FROM com_documentos WHERE id_empresa=1 AND tipo='ordenes-compra' AND id=?", (id,)).unwrap().unwrap();
        let guardado: Value = serde_json::from_str(&guardado).unwrap();
        assert_eq!(guardado["campos_personalizados"]["valores"][0]["valor"], "Cliente-94");
    }
}
