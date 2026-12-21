use std::collections::{BTreeMap, BTreeSet};
use axum::{Json,Router,extract::{Path,Query,Request,State},http::{HeaderMap,StatusCode},response::{IntoResponse,Redirect,Response},routing::get};
use std::collections::HashMap;

use serde_json::{Value, json};

use super::{
    compra::{self, Error, campo, importe, numero, partida, publicar_asiento, requerido},
    cotejo::proporcionar,
    dominio::Ambito,
    movimientos::{self, Movimiento},
    xml_compra::decimal,
};
use crate::{
    modulos::{configuracion::{administracion::{self,Acceso,Error as ErrorWeb,Sesion},persistencia::marca}, empresas::insertar_id},
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

const NOTAS:&str="compras.notas-credito.index";
const RUTA_NOTAS:&str="/compras/notas-credito";

pub(super) fn rutas()->Router<Estado> {
    Router::new().route("/compras/notas-credito/crear",get(formulario_nota))
        .route("/compras/notas-credito/opciones/{catalogo}",get(opciones_nota))
        .route("/compras/notas-credito",axum::routing::post(guardar_nota))
}

fn ambito_nota(db:&mut Conexion,s:&Sesion)->Result<Ambito,ErrorWeb>{
    if !s.cuenta.permiso("compras.documentos.index","leer")||!s.cuenta.permiso("inventarios.movimientos.index","escribir"){
        return Err(ErrorWeb::Estado(StatusCode::FORBIDDEN));
    }
    Ok(Ambito{empresa:s.empresa,sucursal:s.sucursal()?,periodo:s.periodo(db)?})
}

async fn formulario_nota(State(estado):State<Estado>,headers:HeaderMap,Query(q):Query<HashMap<String,String>>)->Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(NOTAS,"escribir"),false,move|db,s|{
        let a=ambito_nota(db,&s)?;
        if let Some(origen)=q.get("origen"){
            let id=super::http::id_documento(origen).ok_or(ErrorWeb::Campo("origen","Selecciona una factura válida."))?;
            let f=factura(db,&a,id).map_err(super::recepcion::compatibilidad)?.ok_or(ErrorWeb::Estado(StatusCode::NOT_FOUND))?;
            if f.anulada{return Err(ErrorWeb::Conflicto("La factura de compra está anulada."));}
            return Ok(Redirect::to(&format!("/compras/documentos/{id}/devoluciones")).into_response());
        }
        let html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid">
            <header class="factura-cabecera"><div><a href="{RUTA_NOTAS}">Volver a notas de crédito</a><h1>Registrar devolución y nota de crédito</h1><p>Período {} · USD</p></div></header>
            <section class="factura-seccion"><h2>Factura de compra cotejada</h2><p><a class="btn btn-outline-primary" href="{RUTA_NOTAS}/importar"><i class="bi bi-file-earmark-code me-1"></i>Importar nota electrónica recibida</a></p>
            <form method="get" action="{RUTA_NOTAS}/crear" class="row g-3 align-items-end"><label class="col-md-9">Factura de sustento
            <select name="origen" class="form-select" required data-select2-url="{RUTA_NOTAS}/opciones/origenes" data-select2-min="0" data-select2-placeholder="Buscar número o proveedor"><option value=""></option></select></label>
            <div class="col-md-3"><button class="btn btn-primary w-100">Continuar</button></div></form></section></div></main>"#,a.periodo);
        s.pagina(db,"Nueva nota de crédito de compra",NOTAS,&html)
    }).await
}

async fn opciones_nota(State(estado):State<Estado>,headers:HeaderMap,Path(catalogo):Path<String>,Query(q):Query<HashMap<String,String>>)->Response{
    administracion::ejecutar(estado,headers,Acceso::Operativo(NOTAS,"escribir"),false,move|db,s|{
        if catalogo!="origenes"{return Err(ErrorWeb::Estado(StatusCode::NOT_FOUND));}
        let a=ambito_nota(db,&s)?;
        let (patron,salto,inicial)=crate::modulos::selectores::consulta(&q).ok_or(ErrorWeb::Campo("q","Revisa los parámetros de búsqueda."))?;
        let filas:Vec<(u64,String)>=db.exec("SELECT f.id,CONCAT(f.numero,' · ',f.tercero) FROM com_documentos f
            WHERE f.id_empresa=? AND f.id_sucursal=? AND f.modulo='compras' AND f.tipo='documentos' AND f.anulado_at IS NULL
            AND EXISTS(SELECT 1 FROM com_facturas_recepciones v WHERE v.id_empresa=f.id_empresa AND v.id_factura=f.id)
            AND (LOWER(f.numero) LIKE ? ESCAPE '!' OR LOWER(f.tercero) LIKE ? ESCAPE '!') ORDER BY f.fecha DESC,f.id DESC LIMIT 21 OFFSET ?",
            (a.empresa,a.sucursal,&patron,&patron,salto))?;
        Ok(crate::modulos::selectores::respuesta_catalogo(filas,inicial))
    }).await
}

async fn guardar_nota(State(estado):State<Estado>,headers:HeaderMap,request:Request)->Response {
    let datos=match administracion::datos(request).await {Ok(v)=>v,Err(r)=>return r};
    administracion::ejecutar(estado,headers,Acceso::Operativo(NOTAS,"escribir"),true,move|db,s|{
        let a=ambito_nota(db,&s)?;
        let origen=administracion::entero(&datos["id_documento_origen"]).ok_or(ErrorWeb::Campo("id_documento_origen","Selecciona la factura de compra."))?;
        let (hoy,_)=crate::modulos::panel::infraestructura::fecha(db)?;
        let guardada=guardar(db,&a,s.cuenta.usuario.id,&hoy,origen,&datos).map_err(super::recepcion::compatibilidad)?
            .ok_or(ErrorWeb::Estado(StatusCode::NOT_FOUND))?;
        Ok(if s.json {(StatusCode::CREATED,Json(json!({"data":{"id":guardada.id,"id_asiento":guardada.asiento,"total":decimal(guardada.total,2)}}))).into_response()}
            else {Redirect::to(&format!("{RUTA_NOTAS}/{}",guardada.id)).into_response()})
    }).await
}

pub(super) struct Factura {
    pub numero: String,
    proveedor: u64,
    tercero: String,
    pub fecha: String,
    total: u64,
    impuesto: u64,
    pub anulada: bool,
    parcial: bool,
}

#[derive(Default)]
struct Montos {
    cantidad: u64,
    subtotal: u64,
    impuesto: u64,
}

impl Montos {
    fn sumar(&mut self, cantidad: u64, subtotal: u64, impuesto: u64) {
        self.cantidad += cantidad;
        self.subtotal += subtotal;
        self.impuesto += impuesto;
    }

    fn aplicar(&self, consumido: &Self, cantidad: u64) -> Option<Self> {
        let saldo = self.cantidad.checked_sub(consumido.cantidad)?;
        if cantidad == 0 || saldo < cantidad {
            return None;
        }
        Some(Self {
            cantidad,
            subtotal: proporcionar(
                self.subtotal.checked_sub(consumido.subtotal)?,
                cantidad,
                saldo,
            ),
            impuesto: proporcionar(
                self.impuesto.checked_sub(consumido.impuesto)?,
                cantidad,
                saldo,
            ),
        })
    }
}

struct Recibida {
    id: u64,
    recepcion: u64,
    orden: Option<u64>,
    producto: u64,
    bodega: u64,
    descripcion: String,
    nombre_bodega: String,
    precio: u64,
    tasa: u64,
    montos: Montos,
}

struct Facturada {
    precio: u64,
    tasa: u64,
    montos: Montos,
}

struct Devuelta<'a> {
    recibida: &'a Recibida,
    precio: u64,
    tasa: u64,
    montos: Montos,
}

#[derive(Default)]
struct Acumuladas {
    por_recepcion: BTreeMap<u64, Montos>,
    por_orden: BTreeMap<u64, Montos>,
}

pub(super) struct Guardada {
    pub id: u64,
    pub total: u64,
    pub asiento: u64,
}

pub(super) fn factura(
    db: &mut Conexion,
    ambito: &Ambito,
    id: u64,
) -> Result<Option<Factura>, Error> {
    let fecha = db.sql("CAST(f.fecha AS CHAR)", "CAST(f.fecha AS TEXT)");
    let fila: Option<(String,u64,String,String,u64,u64,bool,Option<String>)> = db.exec_first(format!("SELECT f.numero,f.id_proveedor,
        f.tercero,{fecha},f.total,f.impuesto,f.anulado_at IS NOT NULL,f.datos_factura
        FROM com_documentos f WHERE f.id_empresa = ? AND f.id_sucursal = ? AND f.id = ?
          AND f.modulo = 'compras' AND f.tipo = 'documentos' AND f.id_proveedor IS NOT NULL
          AND EXISTS (SELECT 1 FROM com_facturas_recepciones v WHERE v.id_empresa = f.id_empresa AND v.id_factura = f.id)"),
        (ambito.empresa,ambito.sucursal,id))?;
    fila.map(
        |(numero, proveedor, tercero, fecha, total, impuesto, anulada, fiscal)| {
            let fiscal: Value = serde_json::from_str(fiscal.as_deref().unwrap_or("{}"))
                .map_err(|_| campo("factura", "Revisa los datos de cotejo de la factura."))?;
            Ok(Factura {
                numero,
                proveedor,
                tercero,
                fecha,
                total,
                impuesto,
                anulada,
                parcial: fiscal["cotejo"].is_object(),
            })
        },
    )
    .transpose()
}

fn mercaderia(
    db: &mut Conexion,
    ambito: &Ambito,
    factura: u64,
    parcial: bool,
) -> Result<Vec<Recibida>, Error> {
    let filas: Vec<(u64,u64,Option<u64>,u64,u64,String,String,u64,u64,u64,u64,u64)> = db.exec(
        "SELECT l.id,r.id,l.id_linea_orden,l.id_producto,l.id_bodega,l.descripcion,b.nombre,
           l.precio,l.tasa,CASE WHEN ? THEN a.cantidad ELSE l.cantidad END,
           CASE WHEN ? THEN a.subtotal ELSE l.subtotal END,CASE WHEN ? THEN a.impuesto ELSE l.impuesto END
        FROM com_facturas_recepciones v
        JOIN com_documentos r ON r.id_empresa = v.id_empresa AND r.id = v.id_recepcion
        JOIN com_lineas l ON l.id_empresa = r.id_empresa AND l.id_documento = r.id
        JOIN inv_bodegas b ON b.id_empresa = l.id_empresa AND b.id = l.id_bodega
        LEFT JOIN com_aplicaciones_recepcion a ON a.id_empresa = v.id_empresa AND a.id_factura = v.id_factura AND a.id_linea_recepcion = l.id
        WHERE v.id_empresa = ? AND v.id_factura = ? AND r.id_sucursal = ? AND r.modulo = 'compras' AND r.tipo = 'recepciones'
          AND r.anulado_at IS NULL AND l.id_producto IS NOT NULL AND (NOT ? OR a.cantidad > 0)
        ORDER BY l.id", (parcial,parcial,parcial,ambito.empresa,factura,ambito.sucursal,parcial))?;
    Ok(filas
        .into_iter()
        .map(
            |(
                id,
                recepcion,
                orden,
                producto,
                bodega,
                descripcion,
                nombre_bodega,
                precio,
                tasa,
                cantidad,
                subtotal,
                impuesto,
            )| Recibida {
                id,
                recepcion,
                orden,
                producto,
                bodega,
                descripcion,
                nombre_bodega,
                precio,
                tasa,
                montos: Montos {
                    cantidad,
                    subtotal,
                    impuesto,
                },
            },
        )
        .collect())
}

fn acumuladas(db: &mut Conexion, empresa: u64, factura: u64) -> Result<Acumuladas, Error> {
    let previas: Vec<(u64,Option<u64>,u64,u64,u64)> = db.exec("SELECT l.id_linea_recepcion,l.id_linea_orden,
         SUM(l.cantidad),SUM(l.subtotal),SUM(l.impuesto) FROM com_documentos d
         JOIN com_lineas l ON l.id_empresa = d.id_empresa AND l.id_documento = d.id
         WHERE d.id_empresa = ? AND d.id_documento_origen = ? AND d.modulo = 'compras' AND d.tipo = 'notas-credito'
           AND d.anulado_at IS NULL AND l.id_linea_recepcion IS NOT NULL
         GROUP BY l.id_linea_recepcion,l.id_linea_orden", (empresa,factura))?;
    let mut importes = Acumuladas::default();
    for (recepcion, orden, cantidad, subtotal, impuesto) in previas {
        importes
            .por_recepcion
            .entry(recepcion)
            .or_default()
            .sumar(cantidad, subtotal, impuesto);
        if let Some(orden) = orden {
            importes
                .por_orden
                .entry(orden)
                .or_default()
                .sumar(cantidad, subtotal, impuesto);
        }
    }
    Ok(importes)
}

pub(super) fn seguimiento(
    db: &mut Conexion,
    ambito: &Ambito,
    id: u64,
    pagina: u64,
) -> Result<Option<Value>, Error> {
    let Some(factura) = factura(db, ambito, id)? else {
        return Ok(None);
    };
    let acumuladas = acumuladas(db, ambito.empresa, id)?;
    let partidas = mercaderia(db, ambito, id, factura.parcial)?;
    let recepciones: BTreeMap<_,_> = db.exec::<(u64,String),_>("SELECT r.id,r.numero
        FROM com_facturas_recepciones v JOIN com_documentos r ON r.id_empresa = v.id_empresa AND r.id = v.id_recepcion
        WHERE v.id_empresa = ? AND v.id_factura = ? AND r.id_sucursal = ?",
        (ambito.empresa,id,ambito.sucursal))?.into_iter().collect();
    let lineas: Vec<_> = partidas.into_iter().map(|linea| {
        let previa = acumuladas.por_recepcion.get(&linea.id).map_or(0, |v| v.cantidad);
        let disponible = if factura.anulada { 0 } else { linea.montos.cantidad.saturating_sub(previa) };
        json!({"id_linea_recepcion":linea.id.to_string(),"id_recepcion":linea.recepcion.to_string(),
            "numero_recepcion":recepciones.get(&linea.recepcion),"descripcion":linea.descripcion,"bodega":linea.nombre_bodega,"cantidad_facturada":decimal(linea.montos.cantidad,3),
            "cantidad_disponible":decimal(disponible,3)})
    }).collect();
    let fecha = db.sql("CAST(n.fecha AS CHAR)", "CAST(n.fecha AS TEXT)");
    let condicion = "FROM com_documentos n WHERE n.id_empresa = ? AND n.id_sucursal = ? AND n.id_documento_origen = ?
          AND n.modulo = 'compras' AND n.tipo = 'notas-credito' AND EXISTS (
            SELECT 1 FROM com_lineas l WHERE l.id_empresa = n.id_empresa AND l.id_documento = n.id AND l.id_linea_recepcion IS NOT NULL)";
    let total: u64 = db.exec_first(format!("SELECT COUNT(*) {condicion}"),(ambito.empresa,ambito.sucursal,id))?.unwrap_or_default();
    let notas: Vec<(u64,String,String,Option<String>,u64,bool)> = db.exec(format!("SELECT n.id,n.numero,{fecha},n.observacion,n.total,n.anulado_at IS NOT NULL {condicion}
        ORDER BY n.id DESC LIMIT 25 OFFSET ?"), (ambito.empresa,ambito.sucursal,id,(pagina-1)*25))?;
    let mas = pagina < total.div_ceil(25);
    let notas: Vec<_> = notas.into_iter().map(|(id,numero,fecha,motivo,total,anulada)| json!({
        "id":id.to_string(),"numero":numero,"fecha":fecha,"motivo":motivo,"total":decimal(total,2),"anulada":anulada
    })).collect();
    Ok(Some(
        json!({"factura":{"id":id.to_string(),"numero":factura.numero,"proveedor":factura.tercero,"anulada":factura.anulada},
        "lineas":lineas,"notas":{"data":notas,"pagina":pagina,"mas":mas,"total":total}}),
    ))
}

pub(super) fn guardar(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    factura_id: u64,
    datos: &Value,
) -> Result<Option<Guardada>, Error> {
    let datos = datos
        .as_object()
        .ok_or_else(|| campo("devolucion", "Completa la devolución."))?;
    let comprobante = requerido(datos, "numero", 60)?.to_uppercase();
    if comprobante.chars().count() > 60 {
        return Err(campo(
            "numero",
            "El número debe tener hasta 60 caracteres en mayúsculas.",
        ));
    }
    let motivo = requerido(datos, "motivo", 250)?;
    let filas = datos
        .get("lineas")
        .and_then(Value::as_array)
        .filter(|v| (1..=100).contains(&v.len()))
        .ok_or_else(|| campo("lineas", "Indica entre una y cien líneas para devolver."))?;
    let mut vistas = BTreeSet::new();
    let solicitadas = filas
        .iter()
        .enumerate()
        .map(|(i, fila)| {
            let fila = fila
                .as_object()
                .filter(|fila| {
                    fila.keys()
                        .all(|clave| matches!(clave.as_str(), "id_linea_recepcion" | "cantidad"))
                })
                .ok_or_else(|| campo(format!("lineas.{i}"), "Revisa los datos de esta línea."))?;
            let id = numero(fila.get("id_linea_recepcion"), 0)
                .filter(|id| (1..=i64::MAX as u64).contains(id) && vistas.insert(*id))
                .ok_or_else(|| {
                    campo(
                        format!("lineas.{i}.id_linea_recepcion"),
                        "Selecciona una línea de recepción distinta.",
                    )
                })?;
            let cantidad = importe(fila, "cantidad", 3, 1, 1_000_000_000, false)
                .map_err(|_| {
                    campo(
                        format!("lineas.{i}.cantidad"),
                        "Ingresa una cantidad válida de hasta tres decimales.",
                    )
                })?
                .unwrap();
            Ok((id, cantidad))
        })
        .collect::<Result<Vec<_>, Error>>()?;

    db.escritura(|db| {
        compra::bloquear_contexto(db, ambito)?;
        if super::importaciones_compra_datos::documento_vinculado(db,ambito.empresa,factura_id)? {
            return Err(Error::Conflicto("Retira la factura del expediente de importación antes de registrar una devolución."));
        }
        let Some(factura) = factura(db, ambito, factura_id)? else {
            return Ok(None);
        };
        if factura.anulada || factura.fecha.as_str() > hoy {
            return Err(Error::Conflicto(
                "La devolución requiere una factura vigente con fecha igual o anterior a hoy.",
            ));
        }
        let empresa = ambito.empresa;
        let duplicada: Option<u64> = db.exec_first(
            "SELECT id FROM com_documentos WHERE id_empresa = ? AND modulo = 'compras'
            AND tipo = 'notas-credito' AND emisor = ? AND numero = ?",
            (empresa, factura.proveedor, &comprobante),
        )?;
        if duplicada.is_some() {
            return Err(Error::Conflicto(
                "El número de nota de crédito ya existe para el proveedor.",
            ));
        }
        let recibidas = mercaderia(db, ambito, factura_id, factura.parcial)?;
        let facturadas: BTreeMap<_, _> = db
            .exec::<(u64, u64, u64, u64, u64, u64), _>(
                "SELECT id_linea_orden,precio,tasa,cantidad,subtotal,impuesto FROM com_lineas
             WHERE id_empresa = ? AND id_documento = ? AND id_linea_orden IS NOT NULL",
                (empresa, factura_id),
            )?
            .into_iter()
            .map(|(id, precio, tasa, cantidad, subtotal, impuesto)| {
                (
                    id,
                    Facturada {
                        precio,
                        tasa,
                        montos: Montos {
                            cantidad,
                            subtotal,
                            impuesto,
                        },
                    },
                )
            })
            .collect();
        let acumuladas = acumuladas(db, empresa, factura_id)?;
        let lineas = preparar(&recibidas, &facturadas, acumuladas, &solicitadas)?;
        registrar(
            db,
            ambito,
            usuario,
            hoy,
            factura_id,
            &factura,
            &comprobante,
            motivo,
            lineas,
        )
        .map(Some)
    })
}

fn preparar<'a>(
    recibidas: &'a [Recibida],
    facturadas: &BTreeMap<u64, Facturada>,
    mut acumuladas: Acumuladas,
    solicitadas: &[(u64, u64)],
) -> Result<Vec<Devuelta<'a>>, Error> {
    let mut lineas = Vec::new();
    for (i, (id, cantidad)) in solicitadas.iter().copied().enumerate() {
        let excedida = || {
            campo(
                format!("lineas.{i}.cantidad"),
                "La cantidad excede lo facturado y aún no devuelto para esta recepción.",
            )
        };
        let recibida = recibidas.iter().find(|r| r.id == id).ok_or_else(excedida)?;
        let por_recepcion = acumuladas.por_recepcion.entry(id).or_default();
        if por_recepcion.cantidad.saturating_add(cantidad) > recibida.montos.cantidad {
            return Err(excedida());
        }
        let de_orden = recibida
            .orden
            .and_then(|orden| facturadas.get(&orden).map(|facturada| (orden, facturada)));
        let (precio, tasa, saldo, consumido) = match de_orden {
            Some((orden, f)) => (
                f.precio,
                f.tasa,
                &f.montos,
                acumuladas.por_orden.entry(orden).or_default(),
            ),
            None => (
                recibida.precio,
                recibida.tasa,
                &recibida.montos,
                por_recepcion,
            ),
        };
        let montos = saldo.aplicar(consumido, cantidad).ok_or_else(excedida)?;
        consumido.sumar(cantidad, montos.subtotal, montos.impuesto);
        lineas.push(Devuelta {
            recibida,
            precio,
            tasa,
            montos,
        });
    }
    lineas.sort_by_key(|l| (l.recibida.producto, l.recibida.bodega, l.recibida.id));
    Ok(lineas)
}

fn registrar(
    db: &mut Conexion,
    ambito: &Ambito,
    usuario: u64,
    hoy: &str,
    factura_id: u64,
    factura: &Factura,
    numero: &str,
    motivo: &str,
    lineas: Vec<Devuelta<'_>>,
) -> Result<Guardada, Error> {
    let empresa = ambito.empresa;
    let subtotal = lineas.iter().map(|l| l.montos.subtotal).sum::<u64>();
    let impuesto = lineas.iter().map(|l| l.montos.impuesto).sum::<u64>();
    let total = subtotal + impuesto;
    let transacciones: Vec<(String, u64)> = db.exec(
        "SELECT tipo,total FROM com_documentos WHERE id_empresa = ? AND id_sucursal = ?
        AND modulo = 'compras' AND id_documento_origen = ? AND anulado_at IS NULL FOR UPDATE",
        (empresa, ambito.sucursal, factura_id),
    )?;
    let saldo = transacciones.into_iter().fold(
        i128::from(factura.total) - i128::from(total),
        |saldo, (tipo, total)| match tipo.as_str() {
            "notas-debito" => saldo + i128::from(total),
            "notas-credito" | "retenciones" => saldo - i128::from(total),
            _ => saldo,
        },
    );
    if total == 0 || saldo < 0 {
        return Err(campo(
            "lineas",
            "La nota debe tener un importe positivo y conservar el saldo requerido por las retenciones vigentes.",
        ));
    }
    let regla_fecha = db.sql("CAST(fecha_inicio AS CHAR)", "CAST(fecha_inicio AS TEXT)");
    let reglas: Option<String> = db.exec_first(
        format!(
            "SELECT reglas FROM co_integraciones
        WHERE id_empresa = ? AND activa AND {regla_fecha} <= ? FOR UPDATE"
        ),
        (empresa, hoy),
    )?;
    let reglas: Value = reglas
        .and_then(|reglas| serde_json::from_str(&reglas).ok())
        .ok_or_else(|| {
            campo(
                "contabilidad",
                "Activa la contabilización automática para la fecha de la devolución.",
            )
        })?;
    let provisiones = cuenta_factura(db, empresa, factura_id, "pasivo", factura.total, false)?
        .ok_or_else(|| {
            campo(
                "contabilidad",
                "No se encontró la cuenta por pagar del asiento original.",
            )
        })?;
    let mut partidas = vec![(provisiones, total, 0)];
    if impuesto > 0 {
        let iva = cuenta_factura(db, empresa, factura_id, "activo", factura.impuesto, true)?
            .ok_or_else(|| {
                campo(
                    "contabilidad",
                    "No se encontró el IVA de compras del asiento original.",
                )
            })?;
        partidas.push((iva, 0, impuesto));
    }
    let marca = marca(db);
    let nota = insertar_id(db,&format!("INSERT INTO com_documentos
        (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_proveedor,tercero,fecha,id_documento_origen,subtotal,impuesto,total,
        observacion,id_usuario_creacion,created_at,updated_at) VALUES (?,?,'compras','notas-credito',?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
        mysql::Params::Positional(vec![empresa.into(),ambito.sucursal.into(),numero.into(),factura.proveedor.into(),factura.proveedor.into(),
            (&factura.tercero).into(),hoy.into(),factura_id.into(),subtotal.into(),impuesto.into(),total.into(),motivo.into(),usuario.into()]))?;
    let mut costos = BTreeMap::new();
    let motivo_stock = format!("Devolución de compra {}", factura.numero);
    let referencia = format!("devoluciones-compra/{nota}");
    for linea in lineas {
        let r = linea.recibida;
        movimientos::verificar_bodega(db, empresa, Some(ambito.sucursal), r.producto, r.bodega)?;
        let original:u64=db.exec_first("SELECT id_operacion FROM com_lineas WHERE id_empresa=? AND id=?",(empresa,r.id))?.ok_or(Error::Conflicto("La recepción carece de movimiento de inventario."))?;
        let (operacion, costo) = movimientos::salida_original(
            db,
            Movimiento {
                empresa,
                usuario,
                producto: r.producto,
                bodega: r.bodega,
                cantidad: linea.montos.cantidad,
                motivo: &motivo_stock,
                referencia: &referencia,
            },
            original,
        )?;
        db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,id_linea_recepcion,id_linea_orden,id_bodega,id_producto,id_operacion,
            descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            mysql::Params::Positional(vec![empresa.into(),nota.into(),r.id.into(),r.orden.into(),r.bodega.into(),r.producto.into(),
                operacion.into(),(&r.descripcion).into(),linea.montos.cantidad.into(),linea.precio.into(),linea.tasa.into(),
                linea.montos.subtotal.into(),linea.montos.impuesto.into(),(linea.montos.subtotal+linea.montos.impuesto).into()]))?;
        *costos.entry(r.recepcion).or_insert(0_u64) += costo;
    }
    let costo_total: u64 = costos.values().sum();
    for (recepcion, costo) in costos {
        let cuenta: u64 = db.exec_first("SELECT l.id_cuenta FROM co_asientos a
            JOIN co_lineas l ON l.id_empresa = a.id_empresa AND l.id_asiento = a.id
            WHERE a.id_empresa = ? AND a.origen = 'comercial.recepcion' AND a.id_origen = ? AND l.debe > 0
            AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa = a.id_empresa AND r.id_reversa_de = a.id)
            ORDER BY l.id LIMIT 1",(empresa,recepcion))?
            .ok_or_else(|| campo("contabilidad","No se encontró el inventario del asiento de la recepción."))?;
        if costo > 0 {
            partidas.push((cuenta, 0, costo));
        }
    }
    partidas.extend(partida(
        &reglas,
        "diferencias_precio_compras",
        costo_total.abs_diff(subtotal),
        costo_total < subtotal,
    )?);
    let asiento = publicar_asiento(
        db,
        empresa,
        usuario,
        nota,
        hoy,
        &format!("Devolución de compra · {numero}"),
        partidas,
    )?;
    Ok(Guardada {
        id: nota,
        total,
        asiento,
    })
}

fn cuenta_factura(
    db: &mut Conexion,
    empresa: u64,
    factura: u64,
    clase: &str,
    importe: u64,
    debe: bool,
) -> Result<Option<u64>, Error> {
    let columna = if debe { "debe" } else { "haber" };
    Ok(db.exec_first(format!("SELECT l.id_cuenta FROM co_asientos a
        JOIN co_lineas l ON l.id_empresa = a.id_empresa AND l.id_asiento = a.id
        JOIN co_cuentas c ON c.id_empresa = a.id_empresa AND c.id = l.id_cuenta
        WHERE a.id_empresa = ? AND a.origen = 'comercial.documento' AND a.id_origen = ? AND c.clase = ? AND l.{columna} = ?
        AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa = a.id_empresa AND r.id_reversa_de = a.id)
        ORDER BY l.id DESC LIMIT 1"),(empresa,factura,clase,importe))?)
}
#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn distribuye_el_redondeo_hasta_agotar_el_importe_facturado() {
        let original = Montos {
            cantidad: 3000,
            subtotal: 100,
            impuesto: 15,
        };
        let mut consumido = Montos::default();
        let importes: Vec<_> = (0..3)
            .map(|_| {
                let parcial = original.aplicar(&consumido, 1000).unwrap();
                consumido.sumar(parcial.cantidad, parcial.subtotal, parcial.impuesto);
                (parcial.subtotal, parcial.impuesto)
            })
            .collect();
        assert_eq!(importes, vec![(33, 5), (34, 5), (33, 5)]);
        assert!(original.aplicar(&consumido, 1).is_none());
    }
}
