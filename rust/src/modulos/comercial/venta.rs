use std::{collections::{BTreeMap, BTreeSet}, path::Path};

use aitrol::fiscal::{self, DatosEmision, IdentidadElectronica, TipoDocumento};
use serde_json::{Value, json};

use super::{
    compra::{
        Error, PAGOS, campo, id_regla, importe, numero, partida, publicar_asiento, requerido, texto,
    },
    dominio::Ambito,
};
use crate::{
    modulos::{configuracion::{empresas::firma, persistencia::marca}, empresas::insertar_id},
    persistencia::{Conexion, Consulta},
};

pub const RUTA_VENTA: &str = "/ventas/documentos";
pub(super) const LIMITE_CONSUMIDOR_FINAL: u64 = 5_000;
pub const TARIFAS: [(u64, u64); 9] = [
    (0, 0),
    (2, 12),
    (3, 14),
    (4, 15),
    (5, 5),
    (6, 0),
    (7, 0),
    (8, 8),
    (10, 13),
];

#[derive(Clone, Copy)]
pub(crate) struct Fiscal {
    pub ambiente: u8,
    pub inicio: u32,
}

pub struct Guardada {
    pub id: u64,
    pub numero: String,
    pub clave_acceso: String,
    pub subtotal: u64,
    pub impuesto: u64,
    pub total: u64,
    pub asiento: u64,
}

struct Factura<'a> {
    fecha: &'a str,
    cliente: Option<u64>,
    pago: &'a str,
    plazo: u64,
    observacion: Option<&'a str>,
    propina: bool,
    adicionales: Vec<Value>,
    filas: Vec<Fila<'a>>,
    borrador: Option<u64>,
    recurrencia: Option<(&'a str,&'a str)>,
}

struct Fila<'a> {
    producto: Option<u64>,
    bodega: Option<u64>,
    descripcion: Option<&'a str>,
    cantidad: u64,
    precio: u64,
    descuento: u64,
    iva: Option<u64>,
}

struct Linea {
    descripcion: String,
    codigo: Option<String>,
    iva: u64,
    tasa: u64,
    subtotal: u64,
    impuesto: u64,
    cuentas: Value,
    operacion: Option<u64>,
}

fn validar<'a>(datos: &'a Value, ambito: &Ambito, hoy: &str, consumidor_final: bool) -> Result<Factura<'a>, Error> {
    let datos = datos
        .as_object()
        .ok_or_else(|| campo("factura", "Completa la factura."))?;
    let fecha = requerido(datos, "fecha", 10)?;
    if !fiscal::fecha_iso_valida(fecha) || fecha > hoy || fecha[..4].parse() != Ok(ambito.periodo) {
        return Err(campo(
            "fecha",
            "Elige una fecha del ejercicio seleccionado hasta el día de hoy.",
        ));
    }
    for clave in ["id_bodega"] {
        if datos
            .get(clave)
            .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
        {
            return Err(campo(
                clave,
                "Este campo no está disponible en el registro de factura individual.",
            ));
        }
    }
    let borrador=importe(datos,"borrador",0,1,i64::MAX as u64,true)?;
    let frecuencia=texto(datos,"frecuencia",12)?;
    let primera=texto(datos,"primera_fecha",10)?;
    let recurrencia=match (frecuencia,primera) {
        (None,None)=>None,
        (Some(f),Some(p)) if matches!(f,"semanal"|"mensual"|"anual")&&borrador.is_none()
            &&fiscal::fecha_iso_valida(p)&&p>fecha&&p>=hoy=>Some((f,p)),
        _=>return Err(campo("primera_fecha","Selecciona una frecuencia y una primera fecha futura posterior a la emisión."))
    };
    let cliente = importe(datos, "id_tercero", 0, 1, i64::MAX as u64, consumidor_final)?;
    if consumidor_final && (cliente.is_some() || borrador.is_some() || recurrencia.is_some()) {
        return Err(campo("id_tercero", "El consumidor final corresponde a una venta puntual sin cliente identificado."));
    }
    let pago = requerido(datos, "forma_pago", 2)?;
    if !PAGOS.iter().any(|(codigo, _)| *codigo == pago) {
        return Err(campo("forma_pago", "Selecciona una forma de pago válida."));
    }
    let plazo = importe(datos, "plazo_dias", 0, 0, 3650, true)?.unwrap_or_default();
    if consumidor_final && plazo != 0 { return Err(campo("plazo_dias", "El punto de venta a consumidor final requiere pago inmediato.")); }
    let observacion = texto(datos, "observacion", 500)?;
    let propina = match datos.get("aplicar_propina") {
        None | Some(Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(v) => match numero(Some(v), 0) {
            Some(0) => false,
            Some(1) => true,
            _ => {
                return Err(campo(
                    "aplicar_propina",
                    "Elige si corresponde aplicar propina.",
                ));
            }
        },
    };
    let mut adicionales = Vec::new();
    if let Some(valor) = datos.get("informacion_adicional") {
        let filas = valor.as_array().filter(|v| v.len() <= 5).ok_or_else(|| {
            campo(
                "informacion_adicional",
                "Ingresa hasta cinco campos adicionales.",
            )
        })?;
        for fila in filas {
            let fila = fila
                .as_object()
                .filter(|m| m.keys().all(|k| matches!(k.as_str(), "nombre" | "valor")))
                .ok_or_else(|| campo("informacion_adicional", "Revisa los campos adicionales."))?;
            match (texto(fila, "nombre", 299)?, texto(fila, "valor", 299)?) {
                (Some(nombre), Some(valor)) => {
                    adicionales.push(json!({"nombre":nombre,"valor":valor}))
                }
                (None, None) => {}
                _ => {
                    return Err(campo(
                        "informacion_adicional",
                        "Completa el nombre y el valor de cada campo adicional.",
                    ));
                }
            }
        }
    }
    let filas = datos
        .get("lineas")
        .and_then(Value::as_array)
        .filter(|v| (1..=100).contains(&v.len()))
        .ok_or_else(|| campo("lineas", "Agrega entre una y cien líneas."))?;
    let filas = filas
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
                                "id_producto"
                                    | "id_bodega"
                                    | "descripcion"
                                    | "cantidad"
                                    | "precio"
                                    | "iva_codigo"
                                    | "descuento"
                            )
                        })
                    })
                    .ok_or_else(|| campo("datos", "Revisa los campos de esta línea."))?;
                Ok(Fila {
                    producto: importe(fila, "id_producto", 0, 1, i64::MAX as u64, true)?,
                    bodega: importe(fila, "id_bodega", 0, 1, i64::MAX as u64, true)?,
                    descripcion: texto(fila, "descripcion", 255)?,
                    cantidad: importe(fila, "cantidad", 3, 1, 1_000_000_000, false)?.unwrap(),
                    precio: importe(fila, "precio", 4, 1, 1_000_000_000_000, false)?.unwrap(),
                    descuento: importe(fila, "descuento", 2, 0, 10_000_000_000_000, true)?
                        .unwrap_or_default(),
                    iva: importe(fila, "iva_codigo", 0, 0, 10, true)?
                        .map(|id| {
                            TARIFAS
                                .iter()
                                .any(|t| t.0 == id)
                                .then_some(id)
                                .ok_or_else(|| {
                                    campo("iva_codigo", "Selecciona un tratamiento de IVA válido.")
                                })
                        })
                        .transpose()?,
                })
            })();
            resultado.map_err(|error| match error {
                Error::Campo(clave, mensaje) => campo(format!("lineas.{i}.{clave}"), mensaje),
                error => error,
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(Factura {
        fecha,
        cliente,
        pago,
        plazo,
        observacion,
        propina,
        adicionales,
        filas,
        borrador,
        recurrencia,
    })
}

pub fn guardar(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    fiscal: Fiscal,
    datos: &Value,
    proyecto: &Path,
) -> Result<Guardada, Error> {
    db.escritura(|db| guardar_en_transaccion(db, ambito, usuario, hoy, fiscal, datos, proyecto))
}

fn pagos_fiscales(entrada:Option<&Value>,forma:&str,plazo:u64,total:u64)->Result<Option<Value>,Error>{
    let Some(entrada)=entrada else{return Ok(None);};
    let error=||campo("pagos_fiscales","Las formas de pago deben ser válidas y sumar exactamente el total de la factura.");
    let pagos=entrada.as_array().filter(|v|(1..=8).contains(&v.len())&&plazo==0).ok_or_else(error)?;
    let mut resultado=Vec::new();
    let mut suma=0_u64;
    let mut formas=BTreeSet::new();
    for pago in pagos{
        let campos=pago.as_object().filter(|v|v.keys().all(|k|matches!(k.as_str(),"forma_pago"|"importe"))).ok_or_else(error)?;
        let codigo=requerido(campos,"forma_pago",2)?;
        if !PAGOS.iter().any(|(k,_)|*k==codigo)||!formas.insert(codigo){return Err(error());}
        let monto=importe(campos,"importe",2,1,10_000_000_000,false)?.unwrap();
        suma=suma.checked_add(monto).ok_or_else(error)?;
        resultado.push(json!({"forma_pago":codigo,"total_centavos":monto}));
    }
    if suma!=total||resultado[0]["forma_pago"]!=forma{return Err(error());}
    Ok(Some(json!(resultado)))
}

pub(in crate::modulos) fn guardar_en_transaccion(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    fiscal: Fiscal,
    datos: &Value,
    proyecto: &Path,
) -> Result<Guardada, Error> {
    guardar_pos_en_transaccion(db, ambito, usuario, hoy, fiscal, datos, proyecto, false)
}

pub(super) fn guardar_pos_en_transaccion(
    db: &mut Conexion, ambito: &Ambito, usuario: u64, hoy: &str, fiscal: Fiscal,
    datos: &Value, proyecto: &Path, consumidor_final: bool,
) -> Result<Guardada, Error> {
    let factura = validar(datos, ambito, hoy, consumidor_final)?;
    let datos = datos.as_object().ok_or_else(|| campo("venta", "Completa la factura."))?;
    registrar(db, ambito, usuario, fiscal, factura, datos, proyecto,None)
}

pub(in crate::modulos) fn guardar_wms_en_transaccion(
    db:&mut Conexion,ambito:&Ambito,usuario:u64,hoy:&str,fiscal:Fiscal,datos:&Value,proyecto:&Path,reservas:&[Vec<(u64,u64)>],
)->Result<Guardada,Error>{
    let factura=validar(datos,ambito,hoy,false)?;
    if factura.filas.len()!=reservas.len(){return Err(Error::Conflicto("El despacho debe corresponder a las partidas de la factura."));}
    let datos=datos.as_object().ok_or_else(||campo("venta","Completa la factura."))?;
    registrar(db,ambito,usuario,fiscal,factura,datos,proyecto,Some(reservas))
}

fn registrar(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    fiscal: Fiscal,
    factura: Factura<'_>,
    datos: &serde_json::Map<String, Value>,
    proyecto: &Path,
    reservas: Option<&[Vec<(u64,u64)>]>,
) -> Result<Guardada, Error> {
    let empresa = ambito.empresa;
    let (ruc, razon_social, direccion): (String, String, String) = db.exec_first(
        "SELECT ruc,razon_social,COALESCE(direccion,'') FROM erp_empresas
         WHERE id = ? AND activo AND NOT configuracion_inicial_pendiente AND deleted_at IS NULL FOR UPDATE", (empresa,)
    )?.filter(|(ruc, razon, dir): &(String, String, String)| ruc.len() == 13 && ruc.bytes().all(|c| c.is_ascii_digit())
        && !razon.trim().is_empty() && !dir.trim().is_empty()).ok_or_else(||
        campo("emisor", "Configura el RUC, la razón social y la dirección de la empresa activa."))?;
    let fiscal = Fiscal {
        ambiente: crate::modulos::configuracion::empresas::ambiente_sri(db, empresa, fiscal.ambiente)?,
        ..fiscal
    };
    if let Some(borrador)=factura.borrador {
        if db.exec_first::<u64,_>("SELECT p.id FROM com_facturas_programadas p JOIN com_recurrencias r ON r.id=p.id_recurrencia
            WHERE p.id=? AND r.id_empresa=? AND r.id_sucursal=? AND p.id_documento IS NULL FOR UPDATE",
            (borrador,empresa,ambito.sucursal))?.is_none(){
            return Err(campo("borrador","La factura programada ya fue registrada o no está disponible."));
        }
    }
    let (nombre, identificacion, tipo_sri, dir, telefono, email) = if let Some(id_cliente)=factura.cliente {
    let cliente: Option<(String, String, u64, Option<String>, Option<String>, Option<String>)> = db.exec_first(
        "SELECT TRIM(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))),COALESCE(p.identificacion,''),COALESCE(p.id_tipo_identificacion,0),p.direccion,p.telefono,p.email
         FROM erp_clientes c JOIN personas p ON p.id = c.id_persona WHERE c.id_empresa = ? AND c.id = ? AND c.activo AND c.deleted_at IS NULL FOR UPDATE", (empresa, id_cliente)
    )?;
    let invalido = || {
        campo(
            "id_tercero",
            "Elige un cliente activo de la empresa con identificación fiscal válida.",
        )
    };
    let (nombre, identificacion, tipo, dir, telefono, email) = cliente.ok_or_else(invalido)?;
    let identificacion = identificacion.trim().to_ascii_uppercase();
    let tipo_sri = identificacion_sri(tipo, &identificacion)
        .filter(|_| !nombre.is_empty())
        .ok_or_else(invalido)?;
    (nombre, identificacion, tipo_sri, dir, telefono, email)
    } else { ("CONSUMIDOR FINAL".into(), "9999999999999".into(), "07", None, None, None) };
    let tarifas = tarifas_venta(db, empresa, factura.fecha)?;
    let mut lineas = factura
        .filas
        .iter()
        .enumerate()
        .map(|(i, fila)| preparar_linea(db, ambito, &tarifas, i, fila))
        .collect::<Result<Vec<_>, _>>()?;
    let subtotal = lineas.iter().map(|l| l.subtotal).sum::<u64>();
    let impuesto = lineas.iter().map(|l| l.impuesto).sum::<u64>();
    let propina = if factura.propina {
        (subtotal + 5) / 10
    } else {
        0
    };
    let total = subtotal + impuesto + propina;
    if factura.cliente.is_none() && total > LIMITE_CONSUMIDOR_FINAL {
        return Err(campo("id_tercero", "La venta a consumidor final supera USD 50,00. Identifica al comprador antes de facturar."));
    }
    let pagos_fiscales=pagos_fiscales(datos.get("pagos_fiscales"),factura.pago,factura.plazo,total)?;
    let reglas = reglas_venta(db, empresa, factura.fecha)?;
    let identidad = identidad(
        db,
        ambito,
        factura.fecha,
        &ruc,
        fiscal,
        TipoDocumento::Factura,
    )?;
    let mut detalle_fiscal = json!({
        "emisor":{"ruc":ruc,"razon_social":razon_social,"direccion":direccion},
        "cliente":{"nombre":nombre,"identificacion":identificacion,"tipo_sri":tipo_sri,"direccion":dir,"telefono":telefono,"email":email},
        "forma_pago":factura.pago,"plazo_dias":factura.plazo,"informacion_adicional":factura.adicionales,
        "lineas":lineas.iter().zip(&factura.filas).map(|(l,f)| json!({
            "iva_codigo":l.iva,"descuento":f.descuento as f64 / 100.0,"codigo_producto":l.codigo
        })).collect::<Vec<_>>(),
        "numero":identidad.numero,"clave_acceso":identidad.clave_acceso,"ambiente":fiscal.ambiente.to_string(),
        "tipo_emision":"1","propina_centavos":propina,"total_pago_centavos":total
    });
    if let Some(pagos)=pagos_fiscales{detalle_fiscal["pagos_fiscales"]=pagos;}
    use crate::modulos::configuracion::formularios::predeterminados::{self, Base};
    predeterminados::capturar(db, empresa, usuario, Base::Venta, datos, &mut detalle_fiscal).map_err(super::compra::error_formulario)?;
    let marca = marca(db);
    let id = insertar_id(db, &format!("INSERT INTO com_documentos
        (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_cliente,tercero,fecha,subtotal,impuesto,propina,total,observacion,datos_factura,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?, 'ventas','documentos',?,0,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
        mysql::Params::Positional(vec![empresa.into(),ambito.sucursal.into(),(&identidad.numero).into(),
            factura.cliente.into(),nombre.into(),factura.fecha.into(),subtotal.into(),impuesto.into(),propina.into(),total.into(),
            factura.observacion.into(),detalle_fiscal.to_string().into(),usuario.into()]))?;
    let id_proyecto=crate::modulos::proyectos::comercial::seleccion(datos.get("id_proyecto"))?;
    crate::modulos::proyectos::comercial::asignar(db,ambito,id,id_proyecto)?;
    let mut partidas = partidas_cabecera(&reglas, total, subtotal, impuesto, propina)?;
    let mut orden = factura
        .filas
        .iter()
        .enumerate()
        .filter(|(_, f)| f.bodega.is_some())
        .collect::<Vec<_>>();
    orden.sort_by_key(|(_, f)| (f.producto, f.bodega));
    let mut costos = BTreeMap::new();
    for (i, fila) in orden {
        let producto = fila.producto.unwrap();
        let referencia=format!("ventas/{id}");
        let movimiento=super::movimientos::Movimiento {
            empresa,usuario,producto,bodega:fila.bodega.unwrap(),cantidad:fila.cantidad,
            motivo:"Registro de venta",referencia:&referencia,
        };
        let (operacion,costo)=if let Some(reservas)=reservas{
            super::movimientos::salida_reservada(db,movimiento,&reservas[i])?
        }else{
            super::movimientos::salida(db,movimiento)?
        };
        lineas[i].operacion = Some(operacion);
        if costo > 0 {
            let (cuenta_costo, cuenta_inventario) = cuentas_costo(&lineas[i].cuentas, &reglas)?;
            *costos
                .entry((producto, cuenta_costo, cuenta_inventario))
                .or_insert(0) += costo;
        }
    }
    for ((_, cuenta_costo, cuenta_inventario), costo) in costos {
        partidas.extend([(cuenta_costo, costo, 0), (cuenta_inventario, 0, costo)]);
    }
    for (linea, fila) in lineas.iter().zip(&factura.filas) {
        db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,id_producto,id_bodega,id_operacion,descripcion,cantidad,precio,tasa,subtotal,impuesto,total)
          VALUES (?,?,?,?,?,?,?,?,?,?,?,?)", (empresa,id,fila.producto,fila.bodega,linea.operacion,&linea.descripcion,
            fila.cantidad,fila.precio,linea.tasa,linea.subtotal,linea.impuesto,linea.subtotal + linea.impuesto))?;
    }
    let xml = super::factura_xml::generar(
        db, empresa, id, factura.fecha, &identidad.clave_acceso, &detalle_fiscal,
    ).map_err(super::compra::error_formulario)?;
    firma::validar_xml(proyecto, "factura", &xml, false).map_err(super::compra::error_formulario)?;
    let asiento = publicar_asiento(
        db,
        empresa,
        usuario,
        id,
        factura.fecha,
        &format!("Ventas · {}", identidad.numero),
        partidas,
    )?;
    if let Some(borrador)=factura.borrador {
        db.exec_drop(&format!("UPDATE com_facturas_programadas SET id_documento=?,updated_at={marca} WHERE id=?"),(id,borrador))?;
    }
    if let Some((frecuencia,primera))=factura.recurrencia {
        use super::xml_compra::decimal;
        let plantilla=json!({
            "id_tercero":factura.cliente,"forma_pago":factura.pago,"plazo_dias":factura.plazo,"id_proyecto":id_proyecto,
            "observacion":factura.observacion,"aplicar_propina":factura.propina,"informacion_adicional":factura.adicionales,
            "lineas":factura.filas.iter().zip(&lineas).map(|(fila,linea)|json!({
                "id_producto":fila.producto,"id_bodega":fila.bodega,"descripcion":linea.descripcion,
                "cantidad":decimal(fila.cantidad,3),"precio":decimal(fila.precio,4),
                "iva_codigo":linea.iva,"descuento":decimal(fila.descuento,2)
            })).collect::<Vec<_>>()
        });
        db.exec_drop(&format!("INSERT INTO com_recurrencias (id_empresa,id_sucursal,id_documento,frecuencia,primera_fecha,proxima_fecha,datos,created_at,updated_at)
            VALUES (?,?,?,?,CAST(? AS DATE),CAST(? AS DATE),?,{marca},{marca})"),
            (empresa,ambito.sucursal,id,frecuencia,primera,primera,plantilla.to_string()))?;
    }
    Ok(Guardada {
        id,
        numero: identidad.numero,
        clave_acceso: identidad.clave_acceso,
        subtotal,
        impuesto,
        total,
        asiento,
    })
}

fn partidas_cabecera(reglas: &Value, total: u64, subtotal: u64, impuesto: u64, propina: u64) -> Result<Vec<(u64,u64,u64)>,Error> {
    let mut partidas=Vec::new();
    for (clave,monto,haber) in [
        ("clientes",total,false), ("ventas",subtotal,true),
        ("impuesto_ventas",impuesto,true), ("propinas_por_pagar",propina,true),
    ] {
        partidas.extend(partida(reglas,clave,monto,haber)?);
    }
    Ok(partidas)
}

pub(super) fn cuentas_costo(cuentas: &Value, reglas: &Value) -> Result<(u64,u64),Error> {
    let cuenta = |clave:&str| id_regla(&cuentas[clave]).or_else(||id_regla(&reglas[clave]))
        .ok_or_else(||campo("contabilidad",format!("Configura la regla contable «{clave}».")));
    Ok((cuenta("costo_ventas")?,cuenta("inventario")?))
}

pub(super) fn contabilizar_registrada(db: &mut Conexion, ambito: &Ambito, usuario: u64, documento: u64) -> Result<Option<u64>, Error> {
    db.escritura(|db| {
        super::compra::bloquear_contexto(db, ambito)?;
        let empresa=ambito.empresa;
        let fecha_sql=db.sql("CAST(fecha AS CHAR)","CAST(fecha AS TEXT)");
        let factura: Option<(String,String,u64,u64,u64,u64,bool)>=db.exec_first(format!(
            "SELECT numero,{fecha_sql},total,subtotal,impuesto,propina,anulado_at IS NOT NULL FROM com_documentos
             WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='ventas' AND tipo='documentos'
             AND fecha BETWEEN ? AND ? FOR UPDATE"),
            (empresa,ambito.sucursal,documento,format!("{}-01-01",ambito.periodo),format!("{}-12-31",ambito.periodo)))?;
        let Some((numero,fecha,total,subtotal,impuesto,propina,anulada))=factura else {return Ok(None);};
        if anulada {return Err(Error::Conflicto("La factura está anulada."));}
        if let Some(asiento)=db.exec_first("SELECT id FROM co_asientos WHERE id_empresa=? AND origen='comercial.documento' AND id_origen=?",
            (empresa,documento))? {return Ok(Some(asiento));}
        let reglas=reglas_venta(db,empresa,&fecha)?;
        let mut partidas=partidas_cabecera(&reglas,total,subtotal,impuesto,propina)?;
        let movimientos:Vec<(u64,Option<u64>,Option<u64>,Option<String>,Option<String>)>=db.exec(
            "SELECT l.id,m.cantidad,m.costo_unitario,COALESCE(t.cuentas,p.cuentas),m.tipo FROM com_lineas l
             LEFT JOIN inv_operaciones m ON m.id_empresa=l.id_empresa AND m.id=l.id_operacion AND m.id_producto=l.id_producto
             LEFT JOIN inv_productos p ON p.id_empresa=l.id_empresa AND p.id=l.id_producto
             LEFT JOIN inv_categorias c ON c.id_empresa=p.id_empresa AND c.id=p.id_categoria
             LEFT JOIN inv_plantillas_contables t ON t.id_empresa=c.id_empresa AND t.id=c.id_plantilla_contable AND t.activo
             WHERE l.id_empresa=? AND l.id_documento=? AND l.id_operacion IS NOT NULL ORDER BY l.id",
            (empresa,documento))?;
        let mut costos=BTreeMap::new();
        for (_,cantidad,unitario,cuentas,tipo) in movimientos {
            let (Some(cantidad),Some(unitario),Some("salida"))=(cantidad,unitario,tipo.as_deref()) else {
                return Err(Error::Conflicto("Revisa las salidas de inventario asociadas a la factura."));
            };
            let costo=super::movimientos::valor(cantidad,unitario);
            if costo==0 {continue;}
            let cuentas:Value=serde_json::from_str(cuentas.as_deref().unwrap_or("null")).map_err(|_|campo("contabilidad","Revisa las cuentas de inventario del producto."))?;
            *costos.entry(cuentas_costo(&cuentas,&reglas)?).or_insert(0)+=costo;
        }
        for ((costo,inventario),monto) in costos {
            partidas.extend([(costo,monto,0),(inventario,0,monto)]);
        }
        if partidas.is_empty() {return Err(campo("contabilidad","La factura no tiene importes para generar un asiento."));}
        publicar_asiento(db,empresa,usuario,documento,&fecha,&format!("Ventas · {numero}"),partidas).map(Some)
    })
}

pub(super) fn identificacion_sri(tipo: u64, id: &str) -> Option<&'static str> {
    let digitos = |cantidad| id.len() == cantidad && id.bytes().all(|c| c.is_ascii_digit());
    match tipo {
        1 if digitos(10) => Some("05"),
        2 if digitos(13) && id != "9999999999999" => Some("04"),
        3 if id.len() <= 30
            && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
        {
            Some("06")
        }
        _ => None,
    }
}

pub(super) fn identidad(
    db: &mut Conexion,
    ambito: &Ambito,
    fecha: &str,
    ruc: &str,
    config: Fiscal,
    tipo: TipoDocumento,
) -> Result<IdentidadElectronica, Error> {
    let serie: Option<(Option<String>, Option<String>)> = db.exec_first(
        "SELECT establecimiento_sri,punto_emision_sri FROM erp_sucursales WHERE id_empresa = ? AND id = ? FOR UPDATE",
        (ambito.empresa, ambito.sucursal))?;
    let (establecimiento, punto_emision) = match serie {
        Some((Some(e), Some(p))) if fiscal::serie_valida(&e) && fiscal::serie_valida(&p) => (e, p),
        _ => {
            return Err(campo(
                "emisor",
                "Configura el establecimiento y el punto de emisión SRI de la sucursal activa.",
            ));
        }
    };
    let minimo = format!("{establecimiento}-{punto_emision}-000000001");
    let maximo = format!("{establecimiento}-{punto_emision}-999999999");
    let formato = db.sql(
        "numero REGEXP '^[0-9]{3}-[0-9]{3}-[0-9]{9}$'",
        "numero ~ '^[0-9]{3}-[0-9]{3}-[0-9]{9}$'",
    );
    let (modulo, seccion, emisor) = match tipo {
        TipoDocumento::Factura => ("ventas", "documentos", "AND emisor = 0"),
        TipoDocumento::LiquidacionCompra => ("compras", "liquidaciones", ""),
        TipoDocumento::NotaCredito => ("ventas", "notas-credito", "AND emisor = 0"),
        TipoDocumento::NotaDebito => ("ventas", "notas-debito", "AND emisor = 0"),
        TipoDocumento::Retencion => ("compras", "retenciones", ""),
        TipoDocumento::GuiaRemision => return Err(campo("emisor", "Usa la numeración de guías de Inventarios.")),
    };
    let previo: Option<String> = db.exec_first(format!("SELECT numero FROM com_documentos WHERE id_empresa = ? AND modulo = ?
        AND tipo = ? {emisor} AND numero BETWEEN ? AND ? AND {formato} ORDER BY numero DESC LIMIT 1"),
        (ambito.empresa, modulo, seccion, minimo, maximo))?;
    let ultimo = previo
        .and_then(|numero| numero.get(8..)?.parse::<u32>().ok())
        .unwrap_or_default();
    if config.inicio == 0 || config.inicio > 999_999_999 || !matches!(config.ambiente, 1 | 2) {
        return Err(campo(
            "emisor",
            "Revisa el ambiente y el secuencial inicial configurados para el SRI.",
        ));
    }
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).map_err(|_| {
        Error::Conflicto("No se pudo generar la identidad fiscal. Vuelve a intentar.")
    })?;
    fiscal::identidad(DatosEmision {
        fecha,
        tipo,
        ruc,
        ambiente: config.ambiente,
        establecimiento: &establecimiento,
        punto_emision: &punto_emision,
        secuencial: config.inicio.max(ultimo + 1),
        codigo_numerico: (u64::from_ne_bytes(bytes) % 100_000_000) as u32,
    })
    .ok_or_else(|| {
        campo(
            "emisor",
            "Se agotó el secuencial del punto de emisión. Configura otro punto autorizado.",
        )
    })
}

pub fn tarifas(db: &mut Conexion, empresa: u64, fecha: &str) -> Result<BTreeMap<u64, u64>, Error> {
    let valor = db.sql("CAST(valor AS CHAR)", "CAST(valor AS TEXT)");
    let filas: Vec<(String, String, bool)> = db.exec(
        format!(
            "SELECT codigo,{valor},activo FROM erp_parametros_fiscales
        WHERE id_empresa = ? AND concepto = 'iva' AND unidad = 'porcentaje' AND vigente_desde <= ?
        ORDER BY vigente_desde DESC,id DESC"
        ),
        (empresa, fecha),
    )?;
    Ok(tarifas_habituales(filas))
}

fn tarifas_habituales(filas: Vec<(String, String, bool)>) -> BTreeMap<u64, u64> {
    let mut tarifas = BTreeMap::from([(0, 0), (6, 0), (7, 0)]);
    let mut fiscales = BTreeSet::new();
    let mut internos = BTreeSet::new();
    let mut equivalencias = BTreeMap::new();
    for (codigo, valor, activo) in filas {
        if let Ok(codigo) = codigo.parse::<u64>() {
            if let Some(nominal) = tasa_iva_habitual(codigo)
                && fiscales.insert(codigo)
            {
                if !activo {
                    tarifas.remove(&codigo);
                } else if valor.parse::<f64>() == Ok(nominal as f64) {
                    tarifas.insert(codigo, nominal);
                }
            }
        } else if internos.insert(codigo.to_ascii_uppercase())
            && activo
            && let Some((codigo, tasa)) = equivalencia_iva_general(&codigo, &valor)
        {
            equivalencias.insert(codigo, tasa);
        }
    }
    // Un código SRI explícito prevalece, incluso si su vigencia más reciente lo inactiva.
    tarifas.extend(equivalencias.into_iter().filter(|(codigo, _)| !fiscales.contains(codigo)));
    tarifas
}

pub(crate) fn tasa_iva_habitual(codigo: u64) -> Option<u64> {
    TARIFAS.iter().find_map(|&(c, tasa)| (c == codigo && c != 8).then_some(tasa))
}

pub(crate) fn equivalencia_iva_general(codigo: &str, porcentaje: &str) -> Option<(u64, u64)> {
    let codigo = codigo.to_ascii_uppercase();
    let sufijo = codigo.strip_prefix("IVA-")?;
    if sufijo.is_empty() || !sufijo.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let porcentaje = porcentaje.parse::<f64>().ok()?;
    TARIFAS.iter().copied().find(|&(c, tasa)| iva_general(c) && porcentaje == tasa as f64)
}

pub(crate) const fn iva_general(codigo: u64) -> bool {
    matches!(codigo, 2 | 3 | 4 | 10)
}

pub(crate) struct TarifasVenta {
    pub habituales: BTreeMap<u64, u64>,
    pub temporal: Option<(u64, u64)>,
}

impl TarifasVenta {
    pub(crate) fn producto(&self, codigo: u64, turistico: bool) -> Option<(u64, u64)> {
        if let Some((temporal, tasa)) = self.temporal
            && iva_general(codigo)
            && self.habituales.contains_key(&codigo)
            && (temporal != 8 || turistico)
        {
            return Some((temporal, tasa));
        }
        self.habituales.get(&codigo).map(|&tasa| (codigo, tasa))
    }
}

pub(crate) fn tarifas_venta(
    db: &mut Conexion, empresa: u64, fecha: &str,
) -> Result<TarifasVenta, Error> {
    let habituales = tarifas(db, empresa, fecha)?;
    let temporal: Option<String> = db.exec_first(
        "SELECT codigo FROM erp_parametros_fiscales
         WHERE id_empresa=? AND concepto='iva_temporal' AND activo
         AND vigente_desde<=? AND vigente_hasta>=?
         ORDER BY vigente_desde DESC,id DESC LIMIT 1",
        (empresa, fecha, fecha),
    )?;
    let temporal = temporal.and_then(|codigo| codigo.parse().ok())
        .filter(|&codigo| codigo == 8 || iva_general(codigo))
        .and_then(|codigo| TARIFAS.iter().copied().find(|t| t.0 == codigo));
    Ok(TarifasVenta { habituales, temporal })
}

fn preparar_linea(
    db: &mut Conexion,
    ambito: &Ambito,
    tarifas: &TarifasVenta,
    i: usize,
    fila: &Fila<'_>,
) -> Result<Linea, Error> {
    let campo = |clave, mensaje| campo(format!("lineas.{i}.{clave}"), mensaje);
    let (nombre, codigo, iva, fisico, turistico, cuentas) = if let Some(id) = fila.producto {
        let (nombre,codigo,tipo,iva,turistico,cuentas): (String,String,String,Option<u64>,bool,Option<String>) = db.exec_first(
            "SELECT p.nombre,p.codigo,p.tipo_producto,p.iva_codigo,p.iva_turistico,COALESCE(t.cuentas,p.cuentas)
             FROM inv_productos p LEFT JOIN inv_categorias c ON c.id_empresa = p.id_empresa AND c.id = p.id_categoria
             LEFT JOIN inv_plantillas_contables t ON t.id_empresa = p.id_empresa AND t.id = c.id_plantilla_contable AND t.activo
             WHERE p.id_empresa = ? AND p.id = ? AND p.activo", (ambito.empresa,id)
        )?.ok_or_else(|| campo("id_producto", "Selecciona un producto o servicio activo de la empresa."))?;
        let cuentas = cuentas
            .map(|valor| serde_json::from_str(&valor))
            .transpose()
            .map_err(|_| campo("id_producto", "Revisa la plantilla contable del producto."))?
            .unwrap_or(Value::Null);
        (Some(nombre), Some(codigo), iva, tipo == "producto", turistico && tipo == "servicio", cuentas)
    } else {
        (None, None, fila.iva, false, false, Value::Null)
    };
    if fisico {
        let activo: Option<u64> = db.exec_first(
            "SELECT id FROM inv_bodegas WHERE id_empresa = ? AND id_sucursal = ? AND id = ? AND activo FOR UPDATE",
            (ambito.empresa,ambito.sucursal,fila.bodega))?;
        if activo.is_none() {
            return Err(campo(
                "id_bodega",
                "Selecciona una bodega activa de esta sucursal.",
            ));
        }
    } else if fila.bodega.is_some() {
        return Err(campo(
            "id_bodega",
            "La bodega corresponde a productos inventariables.",
        ));
    }
    let iva = iva.ok_or_else(|| {
        campo(
            "iva_codigo",
            "Indica el tratamiento de IVA del concepto o en la ficha del producto.",
        )
    })?;
    let efectiva = if fila.producto.is_some() {
        tarifas.producto(iva, turistico)
    } else {
        tarifas.habituales.get(&iva).map(|&tasa| (iva, tasa))
    };
    let (iva, porcentaje) = efectiva.ok_or_else(|| {
        campo(
            "iva_codigo",
            "Selecciona una tarifa vigente para la fecha de la factura.",
        )
    })?;
    let tasa = porcentaje * 100;
    let descripcion = fila
        .descripcion
        .map(str::to_owned)
        .or(nombre)
        .ok_or_else(|| campo("descripcion", "Ingresa el concepto de la línea."))?;
    let base = ((u128::from(fila.cantidad) * u128::from(fila.precio) + 50_000) / 100_000) as u64;
    let subtotal = base
        .checked_sub(fila.descuento)
        .ok_or_else(|| campo("descuento", "El descuento supera el importe de la línea."))?;
    let impuesto = (subtotal * tasa + 5_000) / 10_000;
    Ok(Linea {
        descripcion,
        codigo,
        iva,
        tasa,
        subtotal,
        impuesto,
        cuentas,
        operacion: None,
    })
}

pub(super) fn reglas_venta(db: &mut Conexion, empresa: u64, fecha: &str) -> Result<Value, Error> {
    let inicio = db.sql("CAST(fecha_inicio AS CHAR)", "CAST(fecha_inicio AS TEXT)");
    let configuracion: Option<(bool, Option<String>, String)> = db.exec_first(
        format!(
            "SELECT activa,{inicio},reglas FROM co_integraciones WHERE id_empresa = ? FOR UPDATE"
        ),
        (empresa,),
    )?;
    let (true, Some(inicio), reglas) = configuracion.ok_or_else(|| {
        campo(
            "contabilidad",
            "Activa la contabilización automática para registrar facturas.",
        )
    })?
    else {
        return Err(campo(
            "contabilidad",
            "Activa la contabilización automática y configura su fecha de inicio.",
        ));
    };
    if fecha < inicio.as_str() {
        return Err(campo(
            "contabilidad",
            "La contabilización automática debe estar vigente desde la fecha de la factura.",
        ));
    }
    serde_json::from_str(&reglas).map_err(|_| {
        campo(
            "contabilidad",
            "Revisa las reglas de contabilización automática.",
        )
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn usa_el_porcentaje_de_claves_internas_y_respeta_la_configuracion_fiscal() {
        let resolver = |filas: &[(&str, &str, bool)]| {
            tarifas_habituales(filas.iter().map(|&(codigo, valor, activo)| (codigo.into(), valor.into(), activo)).collect())
        };

        let vigentes = resolver(&[("IVA-001", "15.000000", true), ("5", "5", true), ("IVA-002", "8", true)]);
        assert_eq!(vigentes, BTreeMap::from([(0, 0), (4, 15), (5, 5), (6, 0), (7, 0)]));

        let inactiva = resolver(&[("IVA-001", "15", false), ("iva-001", "15", true)]);
        assert!(!inactiva.contains_key(&4));

        let cambio = resolver(&[("IVA-001", "13", true), ("IVA-001", "15", true)]);
        assert_eq!(cambio.get(&10), Some(&13));
        assert!(!cambio.contains_key(&4));

        let fiscal_inactiva = resolver(&[("IVA-001", "15", true), ("4", "15", false)]);
        assert!(!fiscal_inactiva.contains_key(&4));
        let fiscal_distinta = resolver(&[("4", "13", true), ("IVA-001", "15", true)]);
        assert!(!fiscal_distinta.contains_key(&4));
    }

    fn factura() -> Value {
        json!({"fecha":"2026-11-20","id_tercero":3,"forma_pago":"20","aplicar_propina":true,
            "informacion_adicional":[{"nombre":"Pedido","valor":"123"}],
            "lineas":[{"id_producto":4,"id_bodega":7,"cantidad":"2.005","precio":"10","descuento":"1"},
                       {"descripcion":"Consulta","cantidad":1,"precio":"10","iva_codigo":0}]})
    }

    #[test]
    fn valida_empresa_fiscal_y_precision_de_factura() {
        assert_eq!(identificacion_sri(3, "AB-819"), Some("06"));
        assert_eq!(identificacion_sri(2, "9999999999999"), None);
        assert_eq!(identificacion_sri(1, "0921234567"), Some("05"));
        let ambito = Ambito {
            empresa: 1,
            sucursal: 11,
            periodo: 2026,
        };
        let mut entrada = factura();
        assert!(validar(&entrada, &ambito, "2026-11-20", false).is_ok());
        entrada["lineas"][0]["precio"] = json!("1.00001");
        assert!(
            matches!(validar(&entrada,&ambito,"2026-11-20",false), Err(Error::Campo(c,_)) if c == "lineas.0.precio")
        );
        assert!(
            matches!(validar(&entrada,&ambito,"2026-11-19",false), Err(Error::Campo(c,_)) if c == "fecha")
        );
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    #[ignore = "requiere el esquema Laravel en el PostgreSQL local descartable aitrol_pruebas"]
    fn venta_postgresql_guarda_clave_kardex_asiento_y_revierte_fallos() {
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
            "personas",
            "erp_clientes",
            "erp_parametros_fiscales",
            "inv_productos",
            "inv_bodegas",
            "inv_plantillas_contables",
            "inv_categorias",
            "inv_existencias",
            "inv_operaciones",
            "inv_kardex",
            "com_documentos",
            "com_lineas",
            "co_integraciones",
            "co_periodos",
            "co_cuentas",
            "co_asientos",
            "co_lineas",
            "cb_operaciones",
            "com_firmas_facturas",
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
            "INSERT INTO erp_sucursales (id,id_empresa,codigo,nombre,establecimiento_sri,punto_emision_sri)
                VALUES (11,1,'MATRIZ','Matriz','001','002'),(12,1,'SUR','Sur','001','003')",
            "INSERT INTO personas (id,nombre,apellido,identificacion,id_tipo_identificacion) VALUES
                (3,'Ana','Paz','0921234567',1),(6,'Luis','Paz','0921234568',1)",
            "INSERT INTO erp_clientes (id,id_empresa,id_persona,activo) VALUES (3,1,3,TRUE),(6,2,6,TRUE)",
            "INSERT INTO erp_parametros_fiscales (id_empresa,concepto,codigo,nombre,unidad,valor,vigente_desde,activo)
                VALUES (1,'iva','4','IVA','porcentaje',15,'2026-01-01',TRUE)",
            "INSERT INTO inv_plantillas_contables (id,id_empresa,codigo,nombre,cuentas,activo)
                VALUES (8,1,'MED','Medicamentos','{\"costo_ventas\":104,\"inventario\":105}',TRUE)",
            "INSERT INTO inv_categorias (id,id_empresa,codigo,nombre,id_plantilla_contable,activo) VALUES (9,1,'MED','Medicamentos',8,TRUE)",
            "INSERT INTO inv_productos (id,id_empresa,codigo,nombre,unidad,tipo_producto,iva_codigo,id_categoria,activo)
                VALUES (4,1,'P','Producto','unidad','producto',4,9,TRUE)",
            "INSERT INTO inv_bodegas (id,id_empresa,id_sucursal,codigo,nombre,activo) VALUES
                (7,1,11,'001','Principal',TRUE),(8,1,12,'002','Sur',TRUE)",
            "INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (1,4,7,5000,25000)",
            "INSERT INTO co_cuentas (id,id_empresa,codigo,nombre,clase,activo,auxiliar,efectivo)
                VALUES (101,1,'1','Clientes','activo',TRUE,TRUE,FALSE),(102,1,'2','Ventas','ingreso',TRUE,TRUE,FALSE),
                   (103,1,'3','IVA ventas','pasivo',TRUE,TRUE,FALSE),(104,1,'4','Costo venta','gasto',TRUE,TRUE,FALSE),
                   (105,1,'5','Inventario','activo',TRUE,TRUE,FALSE),(106,1,'6','Propinas','pasivo',TRUE,TRUE,FALSE)",
            "INSERT INTO co_periodos (id,id_empresa,nombre,desde,hasta) VALUES (9,1,'2026','2026-01-01','2026-12-31')",
            "INSERT INTO co_integraciones (id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES
                (1,TRUE,'2026-01-01','{\"clientes\":101,\"ventas\":102,\"impuesto_ventas\":103,\"propinas_por_pagar\":106}','{}')",
        ] { db.exec_drop(sql,()).unwrap_or_else(|e| panic!("{sql}: {e}")); }

        let ambito = Ambito {
            empresa: 1,
            sucursal: 11,
            periodo: 2026,
        };
        let config = Fiscal {
            ambiente: 1,
            inicio: 17,
        };
        let hoy = "2026-11-20";
        let registrar =
            |db: &mut Conexion, datos: &Value| guardar(db, &ambito, 42, hoy, config, datos,
                Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap());
        let entrada = factura();
        let venta = registrar(&mut db, &entrada).unwrap();
        assert_eq!(
            (&*venta.numero, venta.subtotal, venta.impuesto, venta.total),
            ("001-002-000000017", 2905, 286, 3482)
        );
        assert_eq!(&venta.clave_acceso[..30], "201120260110000000000011001002");
        assert_eq!(
            fiscal::verificador(&venta.clave_acceso[..48]).unwrap() + b'0',
            venta.clave_acceso.as_bytes()[48]
        );
        let (datos, propina): (String, u64) = db
            .exec_first(
                "SELECT datos_factura,propina FROM com_documentos WHERE id = ?",
                (venta.id,),
            )
            .unwrap()
            .unwrap();
        let datos: Value = serde_json::from_str(&datos).unwrap();
        assert_eq!(datos["cliente"]["nombre"], "Ana Paz");
        assert_eq!(datos["clave_acceso"], venta.clave_acceso);
        assert_eq!(propina, 291);
        let partidas: Vec<(u64,u64,u64)> = db.exec(
            "SELECT id_cuenta,debe,haber FROM co_lineas WHERE id_asiento = ? ORDER BY id_cuenta",(venta.asiento,)).unwrap();
        assert_eq!(
            partidas,
            vec![
                (101, 3482, 0),
                (102, 0, 2905),
                (103, 0, 286),
                (104, 501, 0),
                (105, 0, 501),
                (106, 0, 291)
            ]
        );
        let kardex: (i64, u64, u64) = db
            .exec_first("SELECT variacion,saldo,costo_unitario FROM inv_kardex", ())
            .unwrap()
            .unwrap();
        assert_eq!(kardex, (-2005, 2995, 25000));

        let mut ajena = entrada.clone();
        ajena["id_tercero"] = json!(6);
        assert!(matches!(registrar(&mut db,&ajena),Err(Error::Campo(c,_)) if c == "id_tercero"));
        ajena = entrada.clone();
        ajena["lineas"][0]["id_bodega"] = json!(8);
        assert!(
            matches!(registrar(&mut db,&ajena),Err(Error::Campo(c,_)) if c == "lineas.0.id_bodega")
        );
        ajena["lineas"][0]["id_bodega"] = json!(7);
        ajena["lineas"][0]["cantidad"] = json!("3");
        assert!(matches!(
            registrar(&mut db, &ajena),
            Err(Error::Conflicto(_))
        ));
        db.exec_drop("UPDATE co_periodos SET cerrado_at = CURRENT_TIMESTAMP", ())
            .unwrap();
        assert!(matches!(
            registrar(&mut db, &entrada),
            Err(Error::Conflicto(_))
        ));
        for tabla in [
            "com_documentos",
            "inv_operaciones",
            "inv_kardex",
            "co_asientos",
        ] {
            assert_eq!(
                db.exec_first::<u64, _>(format!("SELECT count(*) FROM {tabla}"), ())
                    .unwrap(),
                Some(1)
            );
        }
        assert_eq!(
            db.exec_first::<u64, _>("SELECT cantidad FROM inv_existencias", ())
                .unwrap(),
            Some(2995)
        );
        db.exec_drop("UPDATE co_periodos SET cerrado_at = NULL", ())
            .unwrap();
        db.exec_drop("UPDATE erp_empresas SET ambiente_sri=2 WHERE id=1", ()).unwrap();
        let siguiente = registrar(&mut db, &entrada).unwrap();
        assert_eq!(siguiente.numero, "001-002-000000018");
        assert_eq!(&siguiente.clave_acceso[23..24], "2");
        let anterior: String = db.exec_first(
            "SELECT datos_factura FROM com_documentos WHERE id=?", (venta.id,)
        ).unwrap().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&anterior).unwrap()["ambiente"], "1");
        let motivo = json!({"motivo":"Pedido cancelado"});
        let anular = |db: &mut Conexion, ambito: &Ambito| {
            super::super::anulacion::anular_venta(db, ambito, 42, hoy, venta.id, &motivo)
        };
        let otra_sucursal = Ambito {
            empresa: 1,
            sucursal: 12,
            periodo: 2026,
        };
        assert_eq!(anular(&mut db, &otra_sucursal).unwrap(), None);
        db.exec_drop("INSERT INTO cb_operaciones (id,id_empresa,id_factura_venta,tipo,fecha,moneda,importe,concepto)
            VALUES (25,1,?,'ingreso','2026-11-20','USD',3482,'Cobro')", (venta.id,)).unwrap();
        assert!(matches!(anular(&mut db, &ambito), Err(Error::Conflicto(_))));
        db.exec_drop("DELETE FROM cb_operaciones WHERE id = 25", ())
            .unwrap();
        db.exec_drop("UPDATE co_periodos SET cerrado_at = CURRENT_TIMESTAMP", ())
            .unwrap();
        assert!(matches!(anular(&mut db, &ambito), Err(Error::Conflicto(_))));
        assert_eq!(
            db.exec_first::<bool, _>(
                "SELECT anulado_at IS NULL FROM com_documentos WHERE id = ?",
                (venta.id,)
            )
            .unwrap(),
            Some(true)
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT cantidad FROM inv_existencias", ())
                .unwrap(),
            Some(990)
        );
        db.exec_drop("UPDATE co_periodos SET cerrado_at = NULL", ())
            .unwrap();
        assert_eq!(anular(&mut db, &ambito).unwrap(), Some(true));
        assert!(matches!(anular(&mut db, &ambito), Err(Error::Conflicto(_))));
        assert_eq!(
            db.exec_first::<u64, _>("SELECT cantidad FROM inv_existencias", ())
                .unwrap(),
            Some(2995)
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT id_usuario_anulacion FROM com_documentos WHERE id = ?",
                (venta.id,)
            )
            .unwrap(),
            Some(42)
        );
        let revertidas: Vec<(u64,u64,u64)> = db.exec("SELECT l.id_cuenta,l.haber,l.debe FROM co_lineas l
            JOIN co_asientos a ON a.id_empresa = l.id_empresa AND a.id = l.id_asiento
            WHERE a.id_reversa_de = ? AND a.origen = 'comercial.anulacion' AND a.id_origen = ? ORDER BY l.id_cuenta",
            (venta.asiento,venta.id)).unwrap();
        assert_eq!(revertidas, partidas);

        db.exec_drop("UPDATE erp_parametros_fiscales SET codigo='IVA-001' WHERE id_empresa=1 AND concepto='iva' AND codigo='4'", ()).unwrap();
        db.exec_drop("INSERT INTO erp_parametros_fiscales (id_empresa,concepto,codigo,nombre,unidad,valor,vigente_desde,vigente_hasta,activo)
            VALUES (1,'iva_temporal','8','Turismo','porcentaje',8,'2026-11-18','2026-11-19',TRUE)", ()).unwrap();
        db.exec_drop("INSERT INTO inv_productos (id,id_empresa,codigo,nombre,unidad,tipo_producto,iva_codigo,iva_turistico,activo) VALUES
            (5,1,'S1','Servicio elegible','unidad','servicio',4,TRUE,TRUE),
            (6,1,'S2','Servicio común','unidad','servicio',4,FALSE,TRUE),
            (7,1,'S3','Servicio exento','unidad','servicio',7,TRUE,TRUE)", ()).unwrap();
        let venta_turistica = |db: &mut Conexion, fecha: &str| registrar(db, &json!({
            "fecha": fecha, "id_tercero": 3, "forma_pago": "20",
            "lineas": [
                {"id_producto":5,"cantidad":1,"precio":"100"},
                {"id_producto":6,"cantidad":1,"precio":"100"},
                {"id_producto":7,"cantidad":1,"precio":"100"}
            ]
        })).unwrap();
        for (fecha, esperado) in [("2026-11-17", 3000), ("2026-11-18", 2300), ("2026-11-19", 2300), ("2026-11-20", 3000)] {
            let documento = venta_turistica(&mut db, fecha);
            assert_eq!(documento.impuesto, esperado);
            let fiscal: String = db.exec_first("SELECT datos_factura FROM com_documentos WHERE id=?", (documento.id,)).unwrap().unwrap();
            let fiscal = serde_json::from_str(&fiscal).unwrap();
            let xml = super::super::factura_xml::generar(&mut db, 1, documento.id, fecha, &documento.clave_acceso, &fiscal).unwrap();
            assert_eq!(xml.contains("<codigoPorcentaje>8</codigoPorcentaje>"), esperado == 2300);
            assert!(xml.contains("<codigoPorcentaje>7</codigoPorcentaje>"));
            assert_eq!(db.exec_first::<u64, _>("SELECT haber FROM co_lineas WHERE id_asiento=? AND id_cuenta=103", (documento.asiento,)).unwrap(), Some(esperado));
        }
        assert!(tarifas_venta(&mut db, 2, "2026-11-18").unwrap().temporal.is_none());
        assert_eq!(db.exec_first::<u64, _>("SELECT iva_codigo FROM inv_productos WHERE id=5", ()).unwrap(), Some(4));
    }
}
