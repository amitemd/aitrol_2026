use std::{collections::BTreeMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use super::{
    anulacion::revertir_asiento_con_origen,
    compra::{self, publicar_asiento_con_origen},
    cotejo::proporcionar,
    movimientos::{self, Movimiento},
};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion, entero},
            importaciones::{identificador, uuid_valido},
            persistencia::marca,
        },
        contabilidad::{api::{self,Accion},transaccion_empresa},
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const ORDEN: &str = "compras.ordenes-compra.index";
const MOVIMIENTOS: &str = "inventarios.movimientos.index";
const ORIGEN: &str = "comercial.recepcion";
const REVERSA: &str = "comercial.anulacion-recepcion";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/compras/ordenes-compra/{orden}/recepciones/gestionar",
            get(pantalla),
        )
        .route("/compras/ordenes-compra/{orden}/recepciones", post(guardar))
        .route("/compras/ordenes-compra/{orden}/entrega", post(programar_entrega))
        .route(
            "/compras/ordenes-compra/{orden}/recepciones/{recepcion}/anular",
            post(anular),
        )
        .route("/api/v1/compras/ordenes-compra/{orden}/recepciones", get(seguimiento_api).post(guardar_api))
        .route("/api/v1/compras/ordenes-compra/{orden}/recepciones/{recepcion}/anular", post(anular_api))
        .layer(DefaultBodyLimit::max(64 * 1024))
}

struct Orden {
    proveedor: u64,
    tercero: String,
    numero: String,
    fecha: String,
    aprobacion: Option<String>,
    anulada: bool,
    bodega_entrega: Option<u64>,
    fecha_entrega: Option<String>,
}

impl Orden {
    fn admite_recepcion(&self, hoy: &str) -> bool {
        !self.anulada
            && self.fecha.as_str() <= hoy
            && self
                .aprobacion
                .as_deref()
                .is_none_or(|estado| estado == "aprobada")
    }
}

struct LineaOrden {
    id: u64,
    producto: u64,
    descripcion: String,
    cantidad: u64,
    precio: u64,
    tasa: u64,
    base: u64,
    impuesto: u64,
    recibida: u64,
    base_recibida: u64,
    impuesto_recibido: u64,
}

struct Partida {
    linea: LineaOrden,
    cantidad: u64,
    base: u64,
    impuesto: u64,
}

fn id(valor: &str) -> Result<u64, Error> {
    valor
        .parse()
        .ok()
        .filter(|id| (1..=i64::MAX as u64).contains(id))
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn operacion_permitida(sesion: &Sesion) -> bool {
    sesion.cuenta.permiso(ORDEN, "actualizar") && sesion.cuenta.permiso(MOVIMIENTOS, "escribir")
}

fn exigir_operacion(sesion: &Sesion) -> Result<(), Error> {
    operacion_permitida(sesion)
        .then_some(())
        .ok_or(Error::Estado(StatusCode::FORBIDDEN))
}

pub(in crate::modulos) fn compatibilidad(error: compra::Error) -> Error {
    match error {
        compra::Error::Conflicto(mensaje) => Error::Conflicto(mensaje),
        compra::Error::Campo(campo, mensaje) => Error::CampoDetallado(campo, mensaje),
        compra::Error::SinPermiso => Error::Estado(StatusCode::FORBIDDEN),
        compra::Error::Base(error) => error.into(),
    }
}

fn orden(db: &mut Conexion, empresa: u64, sucursal: u64, id: u64) -> Result<Orden, Error> {
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let (proveedor, tercero, numero, fecha, aprobacion, anulada, bodega_entrega, datos): (
        Option<u64>,
        String,
        String,
        String,
        Option<String>,
        bool,
        Option<u64>,
        Option<String>,
    ) = db
        .exec_first(
            format!(
            "SELECT id_proveedor,tercero,numero,{fecha},estado_aprobacion,anulado_at IS NOT NULL,id_bodega,datos_factura
        FROM com_documentos WHERE id_empresa = ? AND id_sucursal = ? AND id = ?
        AND modulo = 'compras' AND tipo = 'ordenes-compra'"
        ),
            (empresa, sucursal, id),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let proveedor = proveedor.ok_or(Error::Conflicto(
        "La orden necesita un proveedor vinculado.",
    ))?;
    Ok(Orden {
        proveedor,
        tercero,
        numero,
        fecha,
        aprobacion,
        anulada,
        bodega_entrega,
        fecha_entrega: datos.and_then(|datos|serde_json::from_str::<Value>(&datos).ok())
            .and_then(|datos|datos["fecha_entrega_prevista"].as_str().filter(|f|aitrol::fiscal::fecha_iso_valida(f)).map(str::to_owned)),
    })
}

fn lineas_orden(db: &mut Conexion, empresa: u64, orden: u64) -> Result<Vec<LineaOrden>, Error> {
    let filas = db.exec("SELECT l.id,p.id,l.descripcion,l.cantidad,l.precio,l.tasa,l.subtotal,l.impuesto,
        COALESCE(r.cantidad,0),COALESCE(r.base,0),COALESCE(r.impuesto,0)
        FROM com_lineas l JOIN inv_productos p ON p.id = l.id_producto AND p.id_empresa = l.id_empresa
        LEFT JOIN (
            SELECT m.id_linea_orden,SUM(m.cantidad) cantidad,SUM(m.subtotal) base,SUM(m.impuesto) impuesto
            FROM com_lineas m JOIN com_documentos d ON d.id = m.id_documento AND d.id_empresa = m.id_empresa
            WHERE d.id_empresa = ? AND d.id_documento_origen = ? AND d.modulo = 'compras'
                AND d.tipo = 'recepciones' AND d.anulado_at IS NULL
            GROUP BY m.id_linea_orden
        ) r ON r.id_linea_orden = l.id
        WHERE l.id_empresa = ? AND l.id_documento = ? AND p.activo AND p.tipo_producto = 'producto'
        ORDER BY l.id", (empresa,orden,empresa,orden))?;
    Ok(filas
        .into_iter()
        .map(
            |(
                id,
                producto,
                descripcion,
                cantidad,
                precio,
                tasa,
                base,
                impuesto,
                recibida,
                base_recibida,
                impuesto_recibido,
            )| LineaOrden {
                id,
                producto,
                descripcion,
                cantidad,
                precio,
                tasa,
                base,
                impuesto,
                recibida,
                base_recibida,
                impuesto_recibido,
            },
        )
        .collect())
}

fn partir(linea: LineaOrden, cantidad: u64) -> Result<Partida, Error> {
    let pendiente = linea.cantidad.saturating_sub(linea.recibida);
    if cantidad == 0 || cantidad > pendiente {
        return Err(Error::Campo(
            "lineas",
            "La cantidad no puede superar lo pendiente de recibir.",
        ));
    }
    let base_pendiente = linea.base.saturating_sub(linea.base_recibida);
    let iva_pendiente = linea.impuesto.saturating_sub(linea.impuesto_recibido);
    let completa = cantidad == pendiente;
    let base = if completa {
        base_pendiente
    } else {
        base_pendiente.min(proporcionar(linea.base, cantidad, linea.cantidad))
    };
    if base == 0 || (!completa && base >= base_pendiente) {
        return Err(Error::Campo(
            "lineas",
            "La cantidad o el saldo de la línea no alcanza un centavo. Agrupa una cantidad mayor.",
        ));
    }
    let impuesto = if completa {
        iva_pendiente
    } else {
        iva_pendiente.min(proporcionar(base, linea.tasa, 10_000))
    };
    Ok(Partida {
        linea,
        cantidad,
        base,
        impuesto,
    })
}

fn cantidades(datos: &Value) -> Result<BTreeMap<u64, u64>, Error> {
    let invalida = || {
        Error::Campo(
            "lineas",
            "Selecciona de 1 a 100 líneas distintas con cantidades de hasta tres decimales.",
        )
    };
    let filas: Vec<_> = match datos {
        Value::Object(filas) => filas
            .iter()
            .filter(|(_, cantidad)| {
                cantidad
                    .as_str()
                    .is_none_or(|valor| !valor.trim().is_empty())
            })
            .map(|(id, cantidad)| (id.parse().ok(), cantidad))
            .collect(),
        Value::Array(filas) if filas.len() <= 100 => filas
            .iter()
            .map(|fila| (entero(&fila["id_linea_orden"]), &fila["cantidad"]))
            .collect(),
        _ => return Err(invalida()),
    };
    let mut cantidades = BTreeMap::new();
    for (id, cantidad) in filas {
        let id = id
            .filter(|id| (1..=i64::MAX as u64).contains(id))
            .ok_or_else(invalida)?;
        let cantidad = compra::numero(Some(cantidad), 3)
            .filter(|cantidad| (1..=1_000_000_000).contains(cantidad))
            .ok_or_else(invalida)?;
        if cantidades.insert(id, cantidad).is_some() {
            return Err(invalida());
        }
    }
    if cantidades.is_empty() || cantidades.len() > 100 {
        return Err(invalida());
    }
    Ok(cantidades)
}

fn texto<'a>(
    datos: &'a Value,
    campo: &'static str,
    limite: usize,
) -> Result<Option<&'a str>, Error> {
    match &datos[campo] {
        Value::Null => Ok(None),
        Value::String(texto) if texto.trim().chars().count() <= limite && !texto.contains('\0') => {
            let texto = texto.trim();
            Ok((!texto.is_empty()).then_some(texto))
        }
        _ => Err(Error::Campo(campo, "Revisa la longitud del texto.")),
    }
}

fn reglas(db: &mut Conexion, empresa: u64, vigente: Option<&str>) -> Result<Value, Error> {
    let reglas: Option<String> = match vigente {
        Some(hoy) => db.exec_first(
            "SELECT reglas FROM co_integraciones WHERE id_empresa = ?
            AND activa AND fecha_inicio <= ? FOR UPDATE",
            (empresa, hoy),
        )?,
        None => db.exec_first(
            "SELECT reglas FROM co_integraciones WHERE id_empresa = ? FOR UPDATE",
            (empresa,),
        )?,
    };
    reglas
        .and_then(|reglas| serde_json::from_str(&reglas).ok())
        .ok_or(Error::Campo(
            "contabilidad",
            "Configura la contabilización automática para la fecha de la recepción.",
        ))
}

fn cuenta(
    db: &mut Conexion,
    empresa: u64,
    reglas: &Value,
    clave: &str,
    clase: Option<&str>,
) -> Result<u64, Error> {
    let error = Error::Campo(
        "contabilidad",
        "Configura las cuentas auxiliares activas de inventario, recepciones por facturar o ajustes que correspondan.",
    );
    let cuenta = entero(&reglas[clave]).ok_or(error)?;
    let actual: Option<String> = db.exec_first(
        "SELECT clase FROM co_cuentas
        WHERE id_empresa = ? AND id = ? AND activo AND auxiliar AND NOT efectivo FOR UPDATE",
        (empresa, cuenta),
    )?;
    if actual.is_none() || clase.is_some_and(|clase| actual.as_deref() != Some(clase)) {
        return Err(Error::Campo(
            "contabilidad",
            "La cuenta configurada para la recepción no cumple los requisitos contables.",
        ));
    }
    Ok(cuenta)
}

fn decimal(valor: u64, escala: usize) -> String {
    let divisor = 10u64.pow(escala as u32);
    format!("{}.{:0escala$}", valor / divisor, valor % divisor)
}

fn resumen(id: u64, numero: &str, fecha: &str, base: u64, iva: u64, anulada: bool) -> Value {
    json!({"id":id,"numero":numero,"fecha":fecha,"subtotal":decimal(base,2),
        "impuesto":decimal(iva,2),"total":decimal(base+iva,2),"anulada":anulada})
}

async fn guardar(
    State(estado): State<Estado>,
    Path(orden_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado, headers, Acceso::Operativo(ORDEN,"leer"), true, move |db,sesion| {
        exigir_operacion(&sesion)?;
        let orden_id = id(&orden_id)?;
        let (guardada,repetida)=registrar_recepcion(db,sesion.empresa,sesion.sucursal()?,sesion.cuenta.usuario.id,orden_id,&datos)?;
        Ok(respuesta(&sesion,orden_id,if repetida { StatusCode::OK } else { StatusCode::CREATED },guardada))
    }).await
}

fn registrar_recepcion(db:&mut Conexion,empresa:u64,sucursal:u64,usuario:u64,orden_id:u64,datos:&Value)->Result<(Value,bool),Error>{
        let bodega = entero(&datos["id_bodega"]).filter(|id| (1..=i64::MAX as u64).contains(id))
            .ok_or(Error::Campo("id_bodega", "Selecciona la bodega que recibe los productos."))?;
        let clave = texto(&datos, "clave_operacion", 36)?.filter(|clave| uuid_valido(clave))
            .ok_or(Error::Campo("clave_operacion", "Recarga el formulario para iniciar una nueva recepción."))?;
        let numero = format!("REC-{}",clave.to_ascii_uppercase());
        let observacion = texto(&datos,"observacion",500)?;
        let cantidades = cantidades(&datos["lineas"])?;
        transaccion_empresa(db, empresa, |db| {
            let orden = orden(db,empresa,sucursal,orden_id)?;
            if super::importaciones_compra_datos::orden_vinculada(db,empresa,orden_id)? {
                return Err(Error::Conflicto("Gestiona el ingreso de esta orden desde su expediente de importación de compras."));
            }
            let fecha_sql = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
            let previa: Option<(u64,u64,u64,Option<String>,String,u64,u64,bool)> = db.exec_first(format!(
                "SELECT id,id_documento_origen,id_bodega,observacion,{fecha_sql},subtotal,impuesto,anulado_at IS NOT NULL
                FROM com_documentos WHERE id_empresa = ? AND modulo = 'compras' AND tipo = 'recepciones' AND emisor = 0 AND numero = ?"),
                (empresa,&numero))?;
            if let Some((id,orden,bodega_previa,nota,fecha,base,iva,anulada)) = previa {
                let cantidades_previas: BTreeMap<u64,u64> = db.exec(
                    "SELECT id_linea_orden,cantidad FROM com_lineas WHERE id_empresa = ? AND id_documento = ?",(empresa,id))?.into_iter().collect();
                if orden != orden_id || bodega_previa != bodega || nota.as_deref() != observacion || cantidades_previas != cantidades {
                    return Err(Error::Conflicto("La clave ya se utilizó para una recepción con otros datos."));
                }
                return Ok((resumen(id,&numero,&fecha,base,iva,anulada),true));
            }

            let (hoy, _) = fecha(db)?;
            if !orden.admite_recepcion(&hoy) {
                return Err(Error::Conflicto("Usa una orden aprobada y vigente con fecha igual o anterior a la recepción."));
            }
            let mut lineas: BTreeMap<_,_> = lineas_orden(db,empresa,orden_id)?.into_iter().map(|linea| (linea.id,linea)).collect();
            let mut partidas = Vec::with_capacity(cantidades.len());
            for (&id,&cantidad) in &cantidades {
                let linea = lineas.remove(&id).ok_or(Error::Campo("lineas","Selecciona productos inventariables activos de la orden."))?;
                movimientos::verificar_bodega(db,empresa,Some(sucursal),linea.producto,bodega).map_err(compatibilidad)?;
                partidas.push(partir(linea,cantidad)?);
            }
            let base = partidas.iter().map(|partida| partida.base).sum::<u64>();
            let iva = partidas.iter().map(|partida| partida.impuesto).sum::<u64>();
            let reglas = reglas(db,empresa,Some(&hoy))?;
            let inventario = cuenta(db,empresa,&reglas,"inventario",Some("activo"))?;
            let transitoria = cuenta(db,empresa,&reglas,"recepciones_por_facturar",Some("pasivo"))?;
            if entero(&reglas["proveedores"]) == Some(transitoria) {
                return Err(Error::Campo("contabilidad","Usa una cuenta de recepciones por facturar distinta de proveedores."));
            }
            let marca = marca(db);
            let recepcion = insertar_id(db,&format!("INSERT INTO com_documentos
                (id_empresa,id_sucursal,modulo,tipo,id_documento_origen,id_proveedor,emisor,tercero,id_bodega,
                 numero,fecha,subtotal,impuesto,total,observacion,id_usuario_creacion,created_at,updated_at)
                VALUES (?,?,'compras','recepciones',?,?,0,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
                mysql::Params::Positional(vec![empresa.into(),sucursal.into(),orden_id.into(),orden.proveedor.into(),
                    orden.tercero.into(),bodega.into(),numero.as_str().into(),hoy.as_str().into(),base.into(),
                    iva.into(),(base+iva).into(),observacion.into(),usuario.into()]))?;
            partidas.sort_by_key(|partida| (partida.linea.producto,partida.linea.id));
            let referencia = format!("recepciones-compra/{recepcion}");
            let motivo = format!("Recepción de orden {}",orden.numero);
            for Partida { linea,cantidad,base,impuesto } in partidas {
                let producto = linea.producto;
                let ignorar = db.sql("ON DUPLICATE KEY UPDATE id=id","ON CONFLICT (id_empresa,id_producto,id_bodega) DO NOTHING");
                db.exec_drop(&format!("INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega,cantidad,costo_promedio)
                    VALUES (?,?,?,0,0) {ignorar}"),(empresa,producto,bodega))?;
                let costo = proporcionar(base,100_000,cantidad);
                let operacion = movimientos::reponer(db,Movimiento {
                    empresa,usuario,producto,bodega,cantidad,motivo:&motivo,referencia:&referencia,
                },costo).map_err(compatibilidad)?;
                db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,id_linea_orden,id_producto,descripcion,cantidad,
                    precio,tasa,subtotal,impuesto,total,id_operacion,id_bodega) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)",
                    mysql::Params::Positional(vec![empresa.into(),recepcion.into(),linea.id.into(),producto.into(),linea.descripcion.into(),
                        cantidad.into(),linea.precio.into(),linea.tasa.into(),base.into(),impuesto.into(),(base+impuesto).into(),
                        operacion.into(),bodega.into()]))?;
            }
            publicar_asiento_con_origen(db,empresa,usuario,recepcion,&hoy,&format!("Recepción de compra · {numero}"),
                vec![(inventario,base,0),(transitoria,0,base)],ORIGEN).map_err(compatibilidad)?;
            Ok((resumen(recepcion,&numero,&hoy,base,iva,false),false))
        })
}

async fn anular(
    State(estado): State<Estado>,
    Path((orden_id, recepcion)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"leer"),true,move |db,sesion| {
        exigir_operacion(&sesion)?;
        let orden_id = id(&orden_id)?;
        let recepcion = id(&recepcion)?;
        anular_recepcion(db,sesion.empresa,sesion.sucursal()?,sesion.cuenta.usuario.id,orden_id,recepcion,&datos)?;
        Ok(respuesta(&sesion,orden_id,StatusCode::OK,json!({"id":recepcion,"anulada":true})))
    }).await
}

fn anular_recepcion(db:&mut Conexion,empresa:u64,sucursal:u64,usuario:u64,orden_id:u64,recepcion:u64,datos:&Value)->Result<(),Error>{
        let motivo = texto(&datos,"motivo",250)?.ok_or(Error::Campo("motivo","Ingresa el motivo de la anulación."))?;
        transaccion_empresa(db,empresa,|db| {
            let orden = orden(db,empresa,sucursal,orden_id)?;
            let (bodega,base,anulada): (u64,u64,bool) = db.exec_first(
                "SELECT id_bodega,subtotal,anulado_at IS NOT NULL FROM com_documentos
                 WHERE id_empresa = ? AND id_sucursal = ? AND id_documento_origen = ? AND id = ?
                   AND modulo = 'compras' AND tipo = 'recepciones' FOR UPDATE", (empresa,sucursal,orden_id,recepcion))?
                .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if anulada { return Err(Error::Conflicto("La recepción ya fue anulada.")); }
            if facturada(db,empresa,recepcion)? {
                return Err(Error::Conflicto("Anula primero las facturas vigentes vinculadas a la recepción."));
            }
            let (hoy,_) = fecha(db)?;
            let reglas = reglas(db,empresa,None)?;
            let inventario: u64 = db.exec_first("SELECT l.id_cuenta FROM co_asientos a JOIN co_lineas l
                ON l.id_empresa = a.id_empresa AND l.id_asiento = a.id
                WHERE a.id_empresa = ? AND a.origen = ? AND a.id_origen = ? AND l.debe > 0 ORDER BY l.id LIMIT 1",
                (empresa,ORIGEN,recepcion))?.ok_or(Error::Conflicto("La recepción requiere su asiento original para poderse anular."))?;
            let lineas: Vec<(u64,u64,u64,u64)> = db.exec("SELECT id,id_producto,cantidad,id_operacion FROM com_lineas
                WHERE id_empresa = ? AND id_documento = ? ORDER BY id_producto,id",(empresa,recepcion))?;
            let referencia = format!("recepciones-compra/{recepcion}");
            let motivo_inventario = format!("Reversión de recepción de {}",orden.numero);
            let mut retirado = 0;
            for (linea,producto,cantidad,original) in lineas {
                movimientos::verificar_bodega(db,empresa,Some(sucursal),producto,bodega).map_err(compatibilidad)?;
                let (operacion,valor) = movimientos::salida_original(db,Movimiento {
                    empresa,usuario,producto,bodega,cantidad,motivo:&motivo_inventario,referencia:&referencia,
                },original).map_err(compatibilidad)?;
                retirado += valor;
                db.exec_drop("UPDATE com_lineas SET id_operacion_reversa = ? WHERE id_empresa = ? AND id = ?",
                    (operacion,empresa,linea))?;
            }
            if !revertir_asiento_con_origen(db,empresa,usuario,&hoy,recepcion,motivo,(ORIGEN,REVERSA)).map_err(compatibilidad)? {
                return Err(Error::Conflicto("La recepción requiere su asiento original para poderse anular."));
            }
            if retirado != base {
                let ajuste = cuenta(db,empresa,&reglas,"ajustes_inventario",None)?;
                let importe = retirado.abs_diff(base);
                let (debe,haber) = if retirado > base { (ajuste,inventario) } else { (inventario,ajuste) };
                publicar_asiento_con_origen(db,empresa,usuario,recepcion,&hoy,"Diferencia de costo en reversión de recepción",
                    vec![(debe,importe,0),(haber,0,importe)],"comercial.ajuste-recepcion").map_err(compatibilidad)?;
            }
            let marca = marca(db);
            db.exec_drop(&format!("UPDATE com_documentos SET anulado_at = {marca},id_usuario_anulacion = ?,motivo_anulacion = ?,
                updated_at = {marca} WHERE id_empresa = ? AND id = ?"),(usuario,motivo,empresa,recepcion))?;
            Ok(())
        })
}

async fn guardar_api(
    State(estado): State<Estado>,
    Path(orden_id): Path<String>,
    Query(q): Query<std::collections::HashMap<String, String>>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let datos = match api::documento(request).await {
        Ok(datos) => datos,
        Err(r) => return r,
    };
    api::ejecutar_con_requisitos(
        estado,
        headers,
        ORDEN,
        Accion::Leer,
        vec!["compras:leer", "compras:escribir"],
        vec![(ORDEN, Accion::Actualizar), (MOVIMIENTOS, Accion::Escribir)],
        move |db, c| {
            let seleccion = if datos["id_sucursal"].is_null() {
                json!(q.get("id_sucursal"))
            } else {
                datos["id_sucursal"].clone()
            };
            if !datos["lineas"].as_array().is_some_and(|filas| {
                filas.iter().all(|fila| {
                    fila.as_object().is_some_and(|campos| {
                        campos
                            .keys()
                            .all(|clave| matches!(clave.as_str(), "id_linea_orden" | "cantidad"))
                    })
                })
            }) {
                return Err(Error::Campo(
                    "lineas",
                    "Selecciona las líneas de la recepción.",
                ));
            }
            let sucursal = c.sucursal(db, &seleccion)?;
            let (guardada, repetida) =
                registrar_recepcion(db, c.empresa, sucursal, c.usuario, id(&orden_id)?, &datos)?;
            Ok((
                if repetida {
                    StatusCode::OK
                } else {
                    StatusCode::CREATED
                },
                Json(json!({"data":guardada})),
            )
                .into_response())
        },
    )
    .await
}

async fn anular_api(
    State(estado): State<Estado>,
    Path((orden_id, recepcion)): Path<(String, String)>,
    Query(q): Query<std::collections::HashMap<String, String>>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let datos = match api::documento(request).await {
        Ok(datos) => datos,
        Err(r) => return r,
    };
    api::ejecutar_con_requisitos(
        estado,
        headers,
        ORDEN,
        Accion::Leer,
        vec!["compras:leer", "compras:escribir"],
        vec![(ORDEN, Accion::Actualizar), (MOVIMIENTOS, Accion::Escribir)],
        move |db, c| {
            let seleccion = if datos["id_sucursal"].is_null() {
                json!(q.get("id_sucursal"))
            } else {
                datos["id_sucursal"].clone()
            };
            let sucursal = c.sucursal(db, &seleccion)?;
            anular_recepcion(
                db,
                c.empresa,
                sucursal,
                c.usuario,
                id(&orden_id)?,
                id(&recepcion)?,
                &datos,
            )?;
            Ok(StatusCode::NO_CONTENT.into_response())
        },
    )
    .await
}

async fn seguimiento_api(
    State(estado): State<Estado>,
    Path(orden_id): Path<String>,
    Query(q): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    api::ejecutar_con_requisitos(estado,headers,ORDEN,Accion::Leer,vec!["compras:leer"],vec![],move|db,c|{
        let sucursal=c.sucursal(db,&json!(q.get("id_sucursal")))?;
        let pagina=q.get("page").and_then(|p|p.parse::<u64>().ok()).filter(|p|(1..=100_000).contains(p)).unwrap_or(1);
        let orden_id=id(&orden_id)?;
        let fecha=db.sql("CAST(fecha AS CHAR)","CAST(fecha AS TEXT)");
        let (numero,fecha_orden,base,iva,proveedor,anulada,aprobacion,bodega_entrega,datos):(String,String,u64,u64,String,bool,Option<String>,Option<u64>,Option<String>)=db.exec_first(format!("SELECT numero,{fecha},subtotal,impuesto,tercero,anulado_at IS NOT NULL,estado_aprobacion,id_bodega,datos_factura FROM com_documentos
            WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='ordenes-compra'"),(c.empresa,sucursal,orden_id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let mut orden=resumen(orden_id,&numero,&fecha_orden,base,iva,anulada);
        orden["proveedor"]=json!(proveedor);orden["estado_aprobacion"]=json!(aprobacion);
        orden["id_bodega_entrega"]=json!(bodega_entrega);
        orden["fecha_entrega_prevista"]=datos.and_then(|datos|serde_json::from_str::<Value>(&datos).ok()).map_or(Value::Null,|datos|datos["fecha_entrega_prevista"].clone());
        let lineas:Vec<(u64,String,Option<String>,u64,u64,u64,u64,u64)>=db.exec("SELECT l.id,l.descripcion,p.tipo_producto,l.cantidad,l.precio,l.tasa,
            COALESCE((SELECT SUM(m.cantidad) FROM com_lineas m JOIN com_documentos d ON d.id=m.id_documento AND d.id_empresa=m.id_empresa
                WHERE m.id_empresa=l.id_empresa AND m.id_linea_orden=l.id AND d.id_documento_origen=l.id_documento AND d.id_sucursal=? AND d.modulo='compras' AND d.tipo='recepciones' AND d.anulado_at IS NULL),0),
            COALESCE((SELECT SUM(m.cantidad) FROM com_lineas m JOIN com_documentos d ON d.id=m.id_documento AND d.id_empresa=m.id_empresa
                WHERE m.id_empresa=l.id_empresa AND m.id_linea_orden=l.id AND d.id_documento_origen=l.id_documento AND d.modulo='compras' AND d.tipo='documentos' AND d.anulado_at IS NULL),0)
            FROM com_lineas l LEFT JOIN inv_productos p ON p.id=l.id_producto AND p.id_empresa=l.id_empresa WHERE l.id_empresa=? AND l.id_documento=? ORDER BY l.id",(sucursal,c.empresa,orden_id))?;
        let diferencia=|total:u64,aplicado:u64,escala|super::reportes_web::decimal(i128::from(total)-i128::from(aplicado),escala);
        let lineas:Vec<_>=lineas.into_iter().map(|(id,descripcion,tipo,cantidad,precio,tasa,recibida,facturada)|{
            let inventariable=tipo.as_deref()==Some("producto")||recibida>0;
            json!({"id":id,"descripcion":descripcion,"inventariable":inventariable,"cantidad":decimal(cantidad,3),"recibida":decimal(recibida,3),"pendiente":diferencia(cantidad,recibida,3),"precio":decimal(precio,4),"tasa":decimal(tasa,2),
                "servicio_por_facturar":(!inventariable).then(||diferencia(cantidad,facturada,3))})
        }).collect();
        let total:u64=db.exec_first("SELECT COUNT(*) FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id_documento_origen=? AND modulo='compras' AND tipo='recepciones'",(c.empresa,sucursal,orden_id))?.ok_or(Error::Base)?;
        let texto=db.sql("CHAR","TEXT");
        let recepciones:Vec<(u64,String,String,u64,u64,Option<u64>,Option<String>,Option<u64>,Option<String>,Option<String>)>=db.exec(format!("SELECT d.id,d.numero,CAST(d.fecha AS {texto}),d.subtotal,d.impuesto,d.id_bodega,b.nombre,(SELECT a.numero FROM co_asientos a WHERE a.id_empresa=d.id_empresa AND a.origen='{ORIGEN}' AND a.id_origen=d.id LIMIT 1),CAST(d.anulado_at AS {texto}),d.motivo_anulacion
            FROM com_documentos d LEFT JOIN inv_bodegas b ON b.id_empresa=d.id_empresa AND b.id=d.id_bodega WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id_documento_origen=? AND d.modulo='compras' AND d.tipo='recepciones' ORDER BY d.id DESC LIMIT 25 OFFSET ?"),(c.empresa,sucursal,orden_id,(pagina-1)*25))?;
        let mut resultados=Vec::with_capacity(recepciones.len());
        for (id,numero,fecha,base,iva,bodega,nombre,asiento,anulado,motivo) in recepciones {
            let facturas:Vec<(u64,String)>=db.exec("SELECT d.id,d.numero FROM com_facturas_recepciones v JOIN com_documentos d ON d.id=v.id_factura AND d.id_empresa=v.id_empresa WHERE v.id_empresa=? AND v.id_recepcion=? AND d.anulado_at IS NULL ORDER BY d.id",(c.empresa,id))?;
            let completa:bool=db.exec_first("SELECT EXISTS(SELECT 1 FROM com_facturas_recepciones v JOIN com_documentos d ON d.id=v.id_factura AND d.id_empresa=v.id_empresa WHERE v.id_empresa=? AND v.id_recepcion=? AND d.anulado_at IS NULL AND NOT EXISTS(SELECT 1 FROM com_aplicaciones_recepcion x WHERE x.id_empresa=v.id_empresa AND x.id_factura=v.id_factura))",(c.empresa,id))?.ok_or(Error::Base)?;
            let partidas:Vec<(Option<u64>,String,u64,u64,u64,u64,Option<u64>,u64,u64,u64)>=db.exec("SELECT l.id_linea_orden,l.descripcion,l.cantidad,l.precio,l.subtotal,l.impuesto,l.id_operacion,COALESCE(a.cantidad,0),COALESCE(a.subtotal,0),COALESCE(a.impuesto,0)
                FROM com_lineas l LEFT JOIN (SELECT x.id_linea_recepcion,SUM(x.cantidad) cantidad,SUM(x.subtotal) subtotal,SUM(x.impuesto) impuesto FROM com_aplicaciones_recepcion x JOIN com_documentos d ON d.id=x.id_factura AND d.id_empresa=x.id_empresa WHERE x.id_empresa=? AND d.anulado_at IS NULL GROUP BY x.id_linea_recepcion) a ON a.id_linea_recepcion=l.id
                WHERE l.id_empresa=? AND l.id_documento=? ORDER BY l.id",(c.empresa,c.empresa,id))?;
            let mut base_pendiente=0i128;let mut facturable=false;
            let partidas:Vec<_>=partidas.into_iter().map(|(linea,descripcion,cantidad,precio,subtotal,impuesto,operacion,aplicada,base_aplicada,iva_aplicado)|{
                let (pendiente,base,iva)=if completa||anulado.is_some(){(0,0,0)}else{(i128::from(cantidad)-i128::from(aplicada),i128::from(subtotal)-i128::from(base_aplicada),i128::from(impuesto)-i128::from(iva_aplicado))};
                base_pendiente+=base;facturable|=pendiente>0;
                json!({"id_linea_orden":linea,"descripcion":descripcion,"cantidad":decimal(cantidad,3),"precio":decimal(precio,4),"subtotal":decimal(subtotal,2),"impuesto":decimal(impuesto,2),"cantidad_por_facturar":super::reportes_web::decimal(pendiente,3),"base_por_facturar":super::reportes_web::decimal(base,2),"impuesto_por_facturar":super::reportes_web::decimal(iva,2),"id_operacion":operacion})
            }).collect();
            let mut fila=resumen(id,&numero,&fecha,base,iva,anulado.is_some());
            fila["id_bodega"]=json!(bodega);fila["bodega"]=json!(nombre);fila["numero_asiento"]=json!(asiento);fila["id_factura"]=json!(facturas.first().map(|f|f.0));fila["anulado_at"]=json!(anulado);fila["motivo_anulacion"]=json!(motivo);
            fila["facturas"]=json!(facturas.into_iter().map(|(id,numero)|json!({"id":id,"numero":numero})).collect::<Vec<_>>());fila["facturable"]=json!(facturable);fila["base_por_facturar"]=json!(super::reportes_web::decimal(base_pendiente,2));fila["lineas"]=json!(partidas);
            resultados.push(fila);
        }
        let ruta=format!("/api/v1/compras/ordenes-compra/{orden_id}/recepciones");
        let filtros=if q.contains_key("id_sucursal"){format!("id_sucursal={sucursal}&")}else{String::new()};
        Ok(Json(json!({"data":{"orden":orden,"lineas":lineas,"recepciones":api::paginado(pagina,25,total,&ruta,&filtros,resultados)}})).into_response())
    }).await
}

fn facturada(db: &mut Conexion, empresa: u64, recepcion: u64) -> Result<bool, Error> {
    Ok(db
        .exec_first::<u64, _>(
            "SELECT d.id FROM com_facturas_recepciones v
        JOIN com_documentos d ON d.id_empresa = v.id_empresa AND d.id = v.id_factura
        WHERE v.id_empresa = ? AND v.id_recepcion = ? AND d.anulado_at IS NULL LIMIT 1",
            (empresa, recepcion),
        )?
        .is_some())
}

fn ruta(orden: u64) -> String {
    format!("/compras/ordenes-compra/{orden}/recepciones")
}

async fn programar_entrega(
    State(estado): State<Estado>, Path(orden_id): Path<String>, headers: HeaderMap, req: Request,
) -> Response {
    let datos=match administracion::datos(req).await {Ok(d)=>d,Err(r)=>return r};
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"actualizar"),true,move|db,sesion|{
        let orden_id=id(&orden_id)?;
        let empresa=sesion.empresa;
        let sucursal=sesion.sucursal()?;
        let entrega=administracion::opcional(&datos["fecha_entrega"],"fecha_entrega",10)?
            .filter(|f|aitrol::fiscal::fecha_iso_valida(f)).ok_or(Error::Campo("fecha_entrega","Indica la fecha de entrega prevista."))?;
        let bodega=entero(&datos["id_bodega_entrega"]).filter(|b|*b>0&&*b<=i64::MAX as u64)
            .ok_or(Error::Campo("id_bodega_entrega","Selecciona la bodega de destino."))?;
        let motivo=administracion::opcional(&datos["motivo"],"motivo",250)?
            .ok_or(Error::Campo("motivo","Indica el motivo del cambio de programación."))?;
        transaccion_empresa(db,empresa,|db|{
            let (_,metadata):(u64,Option<String>)=db.exec_first(
                "SELECT id,datos_factura FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='ordenes-compra' FOR UPDATE",
                (empresa,sucursal,orden_id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let o=orden(db,empresa,sucursal,orden_id)?;
            if o.anulada||o.aprobacion.as_deref().is_some_and(|estado|!matches!(estado,"aprobada"|"pendiente")){
                return Err(Error::Conflicto("Solo una orden vigente puede reprogramarse."));
            }
            if entrega<o.fecha.as_str(){
                return Err(Error::Campo("fecha_entrega","La fecha de entrega debe ser igual o posterior a la emisión."));
            }
            if o.fecha_entrega.as_deref()==Some(entrega)&&o.bodega_entrega==Some(bodega){return Ok(());}
            if db.exec_first::<u64,_>("SELECT id FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND id=? AND activo FOR UPDATE",(empresa,sucursal,bodega))?.is_none(){
                return Err(Error::Campo("id_bodega_entrega","Selecciona una bodega activa de esta sucursal."));
            }
            if !lineas_orden(db,empresa,orden_id)?.iter().any(|l|l.recibida<l.cantidad){
                return Err(Error::Conflicto("La orden ya no tiene productos pendientes de recibir."));
            }
            if db.exec_first::<u64,_>("SELECT id FROM com_importaciones_compra WHERE id_empresa=? AND id_orden=? AND estado='liquidada'",(empresa,orden_id))?.is_some(){
                return Err(Error::Conflicto("La importación asociada ya fue liquidada."));
            }
            let mut fiscal=metadata.map_or(Ok(json!({})),|m|serde_json::from_str::<Value>(&m).map_err(|_|Error::Base))?;
            let ahora=marca(db);
            let texto=db.sql("CHAR","TEXT");
            let registro:String=db.exec_first(format!("SELECT CAST({ahora} AS {texto})"),())?.ok_or(Error::Base)?;
            let mut historial=fiscal["historial_entrega"].as_array().cloned().unwrap_or_default();
            historial.push(json!({"fecha_anterior":o.fecha_entrega,"bodega_anterior":o.bodega_entrega,
                "fecha_nueva":entrega,"bodega_nueva":bodega,"motivo":motivo,"usuario":sesion.cuenta.usuario.id,"registrado_en":registro}));
            fiscal["historial_entrega"]=json!(historial);
            fiscal["fecha_entrega_prevista"]=json!(entrega);
            db.exec_drop(&format!("UPDATE com_documentos SET datos_factura=?,id_bodega=?,updated_at={ahora} WHERE id_empresa=? AND id_sucursal=? AND id=?"),
                (fiscal.to_string(),bodega,empresa,sucursal,orden_id))?;
            Ok(())
        })?;
        Ok(respuesta(&sesion,orden_id,StatusCode::OK,json!({"data":{"id":orden_id,"fecha_entrega_prevista":entrega,"id_bodega_entrega":bodega},"message":"Entrega programada."})))
    }).await
}

fn respuesta(sesion: &Sesion, orden: u64, estado: StatusCode, datos: Value) -> Response {
    if sesion.json {
        (estado, Json(datos)).into_response()
    } else {
        Redirect::to(&format!("{}/gestionar", ruta(orden))).into_response()
    }
}

async fn pantalla(
    State(estado): State<Estado>,
    Path(orden_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(ORDEN,"leer"),false,move |db,sesion| {
        let orden_id = id(&orden_id)?;
        let empresa = sesion.empresa;
        let sucursal = sesion.sucursal()?;
        let orden = orden(db,empresa,sucursal,orden_id)?;
        let (hoy,_) = fecha(db)?;
        let editable = operacion_permitida(&sesion);
        let ruta = ruta(orden_id);
        let mut html = format!(r#"<div class="app-content py-3"><div class="container-fluid">
            <a class="btn btn-sm btn-outline-secondary mb-3" href="/compras/ordenes-compra/{orden_id}">Volver a la orden</a>
            <h1 class="h4 mb-1">Recepciones de compra</h1><p class="text-body-secondary">Orden {} · {}</p>"#,e(&orden.numero),e(&orden.tercero));
        if let Some(entrega)=&orden.fecha_entrega {
            let bodega:Option<String>=db.exec_first("SELECT nombre FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND id=?",(empresa,sucursal,orden.bodega_entrega))?;
            let _=write!(html,r#"<p class="alert alert-info">Entrega prevista {} · {}</p>"#,e(entrega),e(bodega.as_deref().unwrap_or("Bodega de destino")));
        }
        if sesion.cuenta.permiso(ORDEN,"actualizar")&&!orden.anulada&&orden.aprobacion.as_deref().is_none_or(|estado|matches!(estado,"pendiente"|"aprobada"))
            &&lineas_orden(db,empresa,orden_id)?.iter().any(|l|l.recibida<l.cantidad){
            let bodegas:Vec<(u64,String)>=db.exec("SELECT id,nombre FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND activo ORDER BY nombre,id",(empresa,sucursal))?;
            let _=write!(html,r#"<details class="card mb-3"><summary class="card-header fw-semibold">Programar entrega pendiente</summary><form method="post" action="/compras/ordenes-compra/{orden_id}/entrega" class="card-body" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}/gestionar"><div class="row g-3"><div class="col-md-4"><label class="form-label" for="entrega-fecha">Fecha de entrega</label><input class="form-control" id="entrega-fecha" type="date" name="fecha_entrega" value="{}" required></div><div class="col-md-4"><label class="form-label" for="entrega-bodega">Bodega de destino</label><select id="entrega-bodega" name="id_bodega_entrega" class="form-select" required><option value="">Seleccionar</option>"#,e(orden.fecha_entrega.as_deref().unwrap_or(&hoy)));
            for (id,nombre) in bodegas {let _=write!(html,r#"<option value="{id}" {}>{}</option>"#,if orden.bodega_entrega==Some(id){"selected"}else{""},e(&nombre));}
            html.push_str(r#"</select></div><div class="col-md-4"><label class="form-label" for="entrega-motivo">Motivo</label><input class="form-control" id="entrega-motivo" name="motivo" maxlength="250" required></div></div><button class="btn btn-outline-primary mt-3" type="submit"><i class="bi bi-calendar-check me-1"></i>Guardar programación</button></form></details>"#);
        }
        if editable && orden.admite_recepcion(&hoy) {
            let bodegas: Vec<(u64,String)> = db.exec("SELECT id,nombre FROM inv_bodegas
                WHERE id_empresa = ? AND id_sucursal = ? AND activo ORDER BY nombre,id",(empresa,sucursal))?;
            let pendientes: Vec<_> = lineas_orden(db,empresa,orden_id)?.into_iter().filter(|l| l.cantidad > l.recibida).collect();
            if bodegas.is_empty() || pendientes.is_empty() {
                let mensaje = if bodegas.is_empty() { "La sucursal necesita una bodega activa para recibir productos." }
                    else { "La orden no tiene cantidades pendientes de recibir." };
                let _ = write!(html,r#"<p class="alert alert-info">{mensaje}</p>"#);
            } else {
                let clave = identificador().ok_or(Error::Base)?;
                let _ = write!(html,r#"<form class="card mb-3" action="{ruta}" method="post">
                    <h2 class="card-header h6">Registrar recepción</h2><div class="card-body">
                    <input type="hidden" name="clave_operacion" value="{clave}">
                    <div class="row g-3 mb-3"><div class="col-md-5"><label class="form-label" for="bodega-recepcion">Bodega</label>
                    <select class="form-select" id="bodega-recepcion" name="id_bodega" required><option value="">Selecciona una bodega</option>"#);
                for (id,nombre) in bodegas { let _ = write!(html,r#"<option value="{id}" {}>{}</option>"#,if orden.bodega_entrega==Some(id){"selected"}else{""},e(&nombre)); }
                html.push_str(r#"</select></div><div class="col-md-7"><label class="form-label" for="nota-recepcion">Observación</label>
                    <input class="form-control" name="observacion" id="nota-recepcion" maxlength="500"></div></div>
                    <div class="table-responsive"><table class="table align-middle"><thead><tr><th>Producto</th><th>Pendiente</th><th>Cantidad a recibir</th></tr></thead><tbody>"#);
                for linea in pendientes {
                    let pendiente = decimal(linea.cantidad-linea.recibida,3);
                    let _ = write!(html,r#"<tr><td>{}</td><td>{pendiente}</td><td><input class="form-control" aria-label="Cantidad para {}"
                        type="number" name="lineas[{}]" min="0.001" max="{pendiente}" step="0.001" inputmode="decimal"></td></tr>"#,
                        e(&linea.descripcion),e(&linea.descripcion),linea.id);
                }
                html.push_str(r#"</tbody></table></div><button class="btn btn-primary">Registrar recepción</button></div></form>"#);
            }
        } else if editable {
            html.push_str(r#"<p class="alert alert-info">La orden debe estar aprobada, vigente y con fecha igual o anterior a hoy para recibir productos.</p>"#);
        }
        let fecha_sql = db.sql("CAST(d.fecha AS CHAR)", "CAST(d.fecha AS TEXT)");
        let historial: Vec<(u64,String,String,u64,bool,Option<String>)> = db.exec(format!(
            "SELECT d.id,d.numero,{fecha_sql},d.total,d.anulado_at IS NOT NULL,b.nombre
             FROM com_documentos d LEFT JOIN inv_bodegas b ON d.id_empresa = b.id_empresa AND d.id_bodega = b.id
             WHERE d.id_empresa = ? AND d.id_sucursal = ? AND d.id_documento_origen = ?
               AND d.modulo = 'compras' AND d.tipo = 'recepciones' ORDER BY d.id DESC"),(empresa,sucursal,orden_id))?;
        html.push_str(r#"<section class="card"><h2 class="card-header h6">Recepciones registradas</h2><div class="card-body p-0">"#);
        if historial.is_empty() {
            html.push_str(r#"<p class="m-3">Aún no hay recepciones para esta orden.</p>"#);
        } else {
            html.push_str(r#"<div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Recepción</th><th>Fecha</th>
                <th>Bodega</th><th>Total USD</th><th>Estado</th><th>Acción</th></tr></thead><tbody>"#);
            for (id,numero,fecha,total,anulada,bodega) in historial {
                let vinculada = !anulada && facturada(db,empresa,id)?;
                let estado = if anulada { "Anulada" } else if vinculada { "Con facturas vinculadas" } else { "Registrada" };
                let _ = write!(html,"<tr id=\"recepcion-{id}\"><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{estado}</td><td>",
                    e(&numero),e(&fecha),e(bodega.as_deref().unwrap_or("—")),decimal(total,2));
                if editable && !anulada && !vinculada {
                    let _ = write!(html,r#"<details><summary>Anular</summary>
                        <form action="{ruta}/{id}/anular" method="post" class="my-2">
                        <label class="form-label" for="motivo-{id}">Motivo de anulación</label>
                        <input class="form-control mb-2" id="motivo-{id}" name="motivo" required maxlength="250">
                        <button class="btn btn-sm btn-outline-danger">Confirmar anulación</button></form></details>"#);
                }
                html.push_str("</td></tr>");
            }
            html.push_str("</tbody></table></div>");
        }
        html.push_str("</div></section></div></div>");
        let mut respuesta = sesion.pagina(db,"Recepciones de compra",ORDEN,&html)?;
        respuesta.headers_mut().insert(header::CACHE_CONTROL,"private, no-store".parse().unwrap());
        Ok(respuesta)
    }).await
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;

    pub(crate) fn recepciones_web(
        db: &mut Conexion,
        pedir: &impl Fn(&str, &str, &str, &str, u16) -> String,
        empresa: u64,
        sesion: &str,
    ) {
        let (hoy, _) = fecha(db).unwrap();
        let (bodega, sucursal): (u64, u64) = db
            .exec_first(
                "SELECT id,id_sucursal FROM inv_bodegas
            WHERE id_empresa=? AND codigo='ORIGEN PRUEBA'",
                (empresa,),
            )
            .unwrap()
            .unwrap();
        let (ajena, otra_sucursal): (u64, u64) = db
            .exec_first(
                "SELECT id,id_sucursal FROM inv_bodegas
            WHERE id_empresa=? AND codigo='DESTINO PRUEBA'",
                (empresa,),
            )
            .unwrap()
            .unwrap();
        let nueva_persona: u64 = db
            .exec_first(
                "INSERT INTO personas (id_tipo_identificacion,identificacion,nombre)
            VALUES (3,?,'Proveedor sintético') RETURNING id",
                (format!("REC-PROV-{empresa}"),),
            )
            .unwrap()
            .unwrap();
        let proveedor: u64 = db.exec_first("INSERT INTO erp_proveedores (id_empresa,id_persona,tipo_identificacion,identificacion,nombre)
            VALUES (?,?,'pasaporte',?,'Proveedor sintético') RETURNING id",(empresa,nueva_persona,format!("REC-PROV-{empresa}"))).unwrap().unwrap();
        let producto: u64 = db
            .exec_first(
                "INSERT INTO inv_productos (id_empresa,codigo,nombre,unidad)
            VALUES (?,'REC-TEST','Producto por recibir','UNIDAD') RETURNING id",
                (empresa,),
            )
            .unwrap()
            .unwrap();
        let crear_doc = |db: &mut Conexion, tipo: &str, numero: &str| -> u64 {
            db.exec_first("INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,fecha,id_proveedor,tercero,subtotal,impuesto,total)
                VALUES (?,?,'compras',?,?,CAST(? AS DATE),?,'Proveedor sintético',1001,150,1151) RETURNING id",
                (empresa,sucursal,tipo,numero,&hoy,proveedor)).unwrap().unwrap()
        };
        let orden = crear_doc(db, "ordenes-compra", "ORD-REC-TEST");
        let linea: u64 = db.exec_first("INSERT INTO com_lineas (id_empresa,id_documento,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total)
            VALUES (?,?,?,'Producto por recibir',3000,33367,1500,1001,150,1151) RETURNING id",(empresa,orden,producto)).unwrap().unwrap();
        let nueva_cuenta = |db: &mut Conexion, codigo, clase| -> u64 {
            db.exec_first("INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase,auxiliar) VALUES (?,?,?,?,TRUE) RETURNING id",
                (empresa,codigo,codigo,clase)).unwrap().unwrap()
        };
        let inventario = nueva_cuenta(db, "REC-INV", "activo");
        let transitoria = nueva_cuenta(db, "REC-TRANS", "pasivo");
        let ajuste = nueva_cuenta(db, "REC-AJUSTE", "gasto");
        db.exec_drop("UPDATE co_integraciones SET activa=FALSE,fecha_inicio=CAST(? AS DATE),reglas=CAST(? AS JSON) WHERE id_empresa=?",
            (&hoy,json!({"inventario":inventario,"recepciones_por_facturar":transitoria,"ajustes_inventario":ajuste}).to_string(),empresa)).unwrap();
        let ruta = ruta(orden);
        let pantalla = format!("{ruta}/gestionar");
        assert!(pedir("GET", &pantalla, sesion, "", 200).contains("Producto por recibir"));
        let clave = "51f65a29-5997-4f91-8fd1-ac4f8ccb25ab";
        let datos = |clave, bodega, cantidad| {
            json!({"clave_operacion":clave,"id_bodega":bodega,
            "lineas":[{"id_linea_orden":linea,"cantidad":cantidad}]})
            .to_string()
        };
        let saldos = |db: &mut Conexion| {
            db.exec_first::<(u64, u64), _>(
                "SELECT cantidad,costo_promedio FROM inv_existencias
            WHERE id_empresa=? AND id_bodega=? AND id_producto=?",
                (empresa, bodega, producto),
            )
            .unwrap()
        };
        pedir("POST", &ruta, sesion, &datos(clave, bodega, "1"), 422);
        assert_eq!(saldos(db), None);
        db.exec_drop(
            "UPDATE co_integraciones SET activa=TRUE WHERE id_empresa=?",
            (empresa,),
        )
        .unwrap();
        pedir(
            "POST",
            "/configuraciones/contexto-operativo",
            sesion,
            &format!("id_sucursal={otra_sucursal}"),
            302,
        );
        pedir("POST", &ruta, sesion, &datos(clave, ajena, "1"), 404);
        pedir(
            "POST",
            "/configuraciones/contexto-operativo",
            sesion,
            &format!("id_sucursal={sucursal}"),
            302,
        );
        pedir("POST", &ruta, sesion, &datos(clave, ajena, "1"), 422);
        pedir("POST", &ruta, sesion, &datos(clave, bodega, "3.001"), 422);
        let primera = pedir("POST", &ruta, sesion, &datos(clave, bodega, "1"), 201);
        let primera: Value =
            serde_json::from_str(primera.split_once("\r\n\r\n").unwrap().1).unwrap();
        let recepcion = primera["id"].as_u64().unwrap();
        assert_eq!(primera["subtotal"], "3.34");
        assert_eq!(primera["impuesto"], "0.50");
        pedir("POST", &ruta, sesion, &datos(clave, bodega, "1.000"), 200);
        pedir("POST", &ruta, sesion, &datos(clave, bodega, "1.001"), 409);
        assert_eq!(saldos(db), Some((1000, 33400)));
        let clave2 = "6b7d7e8f-8fb1-47ee-813f-da78659b6dab";
        pedir(
            "POST",
            &ruta,
            sesion,
            &format!("clave_operacion={clave2}&id_bodega={bodega}&lineas%5B{linea}%5D=2"),
            303,
        );
        assert_eq!(saldos(db), Some((3000, 33367)));
        let partidas = |db: &mut Conexion, origen| {
            db.exec::<(u64,u64,u64),_>("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a
            JOIN co_lineas l ON l.id_asiento=a.id AND l.id_empresa=a.id_empresa WHERE a.id_empresa=? AND a.id_origen=? AND a.origen=? ORDER BY l.id",
            (empresa,recepcion,origen)).unwrap()
        };
        assert_eq!(
            partidas(db, ORIGEN),
            [(inventario, 334, 0), (transitoria, 0, 334)]
        );
        let anular = format!("{ruta}/{recepcion}/anular");
        let factura = crear_doc(db, "documentos", "099-099-000000989");
        db.exec_drop("INSERT INTO com_facturas_recepciones (id_empresa,id_factura,id_recepcion) VALUES (?,?,?)",
            (empresa,factura,recepcion)).unwrap();
        pedir("POST", &anular, sesion, "motivo=Recepcion+duplicada", 409);
        db.exec_drop(
            "UPDATE com_documentos SET anulado_at=CURRENT_TIMESTAMP WHERE id_empresa=? AND id=?",
            (empresa, factura),
        )
        .unwrap();
        db.exec_drop("UPDATE inv_existencias SET costo_promedio=31000 WHERE id_empresa=? AND id_bodega=? AND id_producto=?",
            (empresa,bodega,producto)).unwrap();
        pedir("POST", &anular, sesion, "motivo=Recepcion+duplicada", 303);
        assert_eq!(saldos(db), Some((2000, 31000)));
        assert_eq!(
            partidas(db, REVERSA),
            [(inventario, 0, 334), (transitoria, 334, 0)]
        );
        assert_eq!(
            partidas(db, "comercial.ajuste-recepcion"),
            [(inventario, 24, 0), (ajuste, 0, 24)]
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT COUNT(*) FROM inv_kardex WHERE id_empresa=? AND id_producto=?",
                (empresa, producto)
            )
            .unwrap(),
            Some(3)
        );
        pedir("POST", &anular, sesion, "motivo=Otra+anulacion", 409);
    }
}
