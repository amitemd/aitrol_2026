use crate::persistencia::{Conexion, Consulta};
use aitrol::fiscal;
use mysql::{Params, Value};
use std::collections::BTreeMap;

use super::dominio::{
    Ambito, DatosAcciones, Detalle, Documento, ErrorRepositorio, Filtros, Linea, Pagina, Registro, Repositorio,
};

pub struct DocumentosSql<'a>(pub &'a mut Conexion);

impl Repositorio for DocumentosSql<'_> {
    fn listar(
        &mut self,
        registro: Registro,
        ambito: &Ambito,
        filtros: &Filtros<'_>,
    ) -> Result<Pagina, ErrorRepositorio> {
        self.0
            .lectura(|db| consultar(db, registro, ambito, filtros))
            .map_err(|_| ErrorRepositorio)
    }

    fn detalle(
        &mut self,
        registro: Registro,
        ambito: &Ambito,
        id: u64,
    ) -> Result<Option<Detalle>, ErrorRepositorio> {
        self.0
            .lectura(|db| buscar(db, registro, ambito, id))
            .map_err(|_| ErrorRepositorio)
    }
}

fn consultar(
    db: &mut Conexion,
    registro: Registro,
    ambito: &Ambito,
    filtros: &Filtros<'_>,
) -> mysql::Result<Pagina> {
    let (modulo, tipo) = registro.origen();
    let inicio = format!("{:04}-01-01", ambito.periodo);
    let fin = format!("{:04}-12-31", ambito.periodo);
    let mut condiciones = String::from("WHERE id_empresa = ? AND id_sucursal = ? AND modulo = ?");
    let mut valores = vec![ambito.empresa.into(),ambito.sucursal.into(),modulo.into()];
    match filtros.compras.as_ref().filter(|_|matches!(registro,Registro::Compra)) {
        Some(f) if f.liquidaciones && f.comprobante!="factura" => {
            if matches!(f.comprobante,"liquidacion"|"reembolso") {
                condiciones.push_str(" AND tipo='liquidaciones'");
                if f.comprobante=="reembolso" {
                    condiciones.push_str(db.sql(" AND JSON_TYPE(JSON_EXTRACT(datos_factura,'$.reembolso'))='OBJECT'"," AND jsonb_typeof(CAST(datos_factura AS jsonb)->'reembolso')='object'"));
                }
            } else {
                condiciones.push_str(" AND tipo IN ('documentos','liquidaciones')");
            }
        }
        _=>{condiciones.push_str(" AND tipo=?");valores.push(tipo.into());}
    }
    condiciones.push_str(" AND fecha BETWEEN ? AND ?");
    valores.extend([
        filtros
            .desde
            .map_or(inicio.as_str(), |d| d.max(&inicio))
            .into(),
        filtros.hasta.map_or(fin.as_str(), |h| h.min(&fin)).into(),
    ]);
    if !filtros.q.is_empty() {
        let patron = format!("%{}%", filtros.q);
        condiciones.push_str(" AND (LOWER(numero) LIKE LOWER(?) OR LOWER(tercero) LIKE LOWER(?)");
        valores.extend([Value::from(patron.as_str()), Value::from(patron.as_str())]);
        if matches!(registro, Registro::Compra) {
            condiciones.push_str(" OR numero = ?");
            valores.push(filtros.q.into());
            if let [a, b, c] = filtros.q.split('-').collect::<Vec<_>>().as_slice()
                && [*a, *b, *c]
                    .into_iter()
                    .zip([3, 3, 9])
                    .all(|(texto, largo)| {
                        texto.len() == largo && texto.bytes().all(|x| x.is_ascii_digit())
                    })
            {
                condiciones.push_str(" OR (LENGTH(numero) = 49 AND SUBSTR(numero, 9, 2) = '01' AND SUBSTR(numero, 24, 1) IN ('1','2') AND SUBSTR(numero, 25, 15) = ?)");
                valores.push(format!("{a}{b}{c}").into());
            }
            if let Some(clave) = fiscal::clave_de_acceso(filtros.q) {
                condiciones.push_str(db.sql(
                    " OR JSON_UNQUOTE(JSON_EXTRACT(datos_factura, '$.clave_acceso')) = ?",
                    " OR datos_factura->>'clave_acceso' = ?",
                ));
                valores.push(clave.into());
            }
        }
        condiciones.push(')');
    }

    let (cte,fuente,marca_destino)=if let Some(f)=filtros.compras.as_ref().filter(|_|matches!(registro,Registro::Compra)) {
        let cte=format!("WITH seleccion AS (SELECT * FROM com_documentos {condiciones}),
            tipos_linea AS (
                SELECT d.id,l.subtotal,CASE WHEN l.id_producto IS NOT NULL AND COALESCE(p.tipo_producto,'producto')='producto'
                    THEN CASE WHEN EXISTS(SELECT 1 FROM inv_fabricacion_componentes c
                        JOIN inv_fabricacion_recetas r ON r.id_empresa=c.id_empresa AND r.id=c.id_receta
                        WHERE c.id_empresa=l.id_empresa AND c.id_producto=l.id_producto AND r.activa)
                    THEN 'materia_prima' ELSE 'inventario' END ELSE 'gasto' END AS destino
                FROM seleccion d JOIN com_lineas l ON l.id_empresa=d.id_empresa AND l.id_documento=d.id
                LEFT JOIN inv_productos p ON p.id_empresa=l.id_empresa AND p.id=l.id_producto
            ), bases AS (
                SELECT id,SUM(CASE WHEN destino='inventario' THEN subtotal ELSE 0 END) mercaderia,
                    SUM(CASE WHEN destino='materia_prima' THEN subtotal ELSE 0 END) materia_prima,
                    SUM(CASE WHEN destino='gasto' THEN subtotal ELSE 0 END) servicios
                FROM tipos_linea GROUP BY id
            ), bienes AS (
                SELECT d.id,SUM(a.costo) costo FROM seleccion d
                JOIN af_activos a ON a.id_empresa=d.id_empresa AND a.id_sucursal=d.id_sucursal AND a.id_compra=d.id GROUP BY d.id
            ), clasificados AS (
                SELECT d.*,COALESCE(b.mercaderia,0) mercaderia,COALESCE(b.materia_prima,0) materia_prima,
                    COALESCE(a.costo,0) activos,GREATEST(0,COALESCE(b.servicios,0)-COALESCE(a.costo,0)) gastos
                FROM seleccion d LEFT JOIN bases b ON b.id=d.id LEFT JOIN bienes a ON a.id=d.id
            )");
        let condicion=match f.destino {
            "inventario"=>"mercaderia>0 OR materia_prima>0",
            "materia_prima"=>"materia_prima>0",
            "activo"=>"activos>0",
            "gasto"=>"gastos>0",
            "mixta"=>"(CASE WHEN mercaderia>0 THEN 1 ELSE 0 END + CASE WHEN materia_prima>0 THEN 1 ELSE 0 END + CASE WHEN activos>0 THEN 1 ELSE 0 END + CASE WHEN gastos>0 THEN 1 ELSE 0 END)>1",
            "sin_clasificar"=>"mercaderia=0 AND materia_prima=0 AND activos=0 AND gastos=0",
            _=>"TRUE",
        };
        let destinos="CONCAT(CASE WHEN mercaderia>0 THEN 'inventario,' ELSE '' END,CASE WHEN materia_prima>0 THEN 'materia_prima,' ELSE '' END,CASE WHEN activos>0 THEN 'activo,' ELSE '' END,CASE WHEN gastos>0 THEN 'gasto,' ELSE '' END)";
        (cte,format!("FROM clasificados WHERE ({condicion})"),destinos)
    }else{(String::new(),format!("FROM com_documentos {condiciones}"),"''")};
    let total: Option<u64> = db.exec_first(
        format!("{cte} SELECT COUNT(*) {fuente}"),
        Params::Positional(valores.clone()),
    )?;
    valores.extend([
        Value::from(filtros.por_pagina),
        Value::from((filtros.pagina - 1) * filtros.por_pagina),
    ]);
    let fecha = db.sql(
        "DATE_FORMAT(fecha, '%Y-%m-%d')",
        "to_char(fecha, 'YYYY-MM-DD')",
    );
    let aprobacion = if matches!(registro,Registro::OrdenCompra)
        && crate::modulos::panel::infraestructura::existe(db,"com_documentos",Some("estado_aprobacion"))? {
        "estado_aprobacion"
    } else { "NULL" };
    let filas: Vec<(u64,String,String,String,u64,u64,u64,bool,Option<String>,Option<String>,String,String)> = db.exec(
        format!("{cte} SELECT id, numero, {fecha}, tercero, subtotal, impuesto, total, anulado_at IS NOT NULL,datos_factura,{aprobacion},tipo,{marca_destino}
            {fuente} ORDER BY fecha DESC, id DESC LIMIT ? OFFSET ?"),
        Params::Positional(valores),
    )?;
    let ids: Vec<_> = filas.iter().map(|fila| fila.0).collect();
    let asientos=referencias(db,ambito.empresa,&ids)?;
    let mut autores = if registro.origen().0 == "ventas" || matches!(registro, Registro::Compra | Registro::OrdenCompra) {
        auditoria_documentos(db, ambito, &ids)?
    } else { BTreeMap::new() };
    let mut cartera = if matches!(registro,Registro::Venta) { super::cobro::cartera(db,ambito,&ids)? } else { BTreeMap::new() };
    let estados=if matches!(registro,Registro::Venta|Registro::NotaCreditoVenta|Registro::NotaDebitoVenta|Registro::NotaDebitoCompra|Registro::NotaCreditoCompra|Registro::Compra|Registro::RetencionCompra|Registro::RetencionVenta) { super::sri::estados(db,ambito.empresa,&ids)? } else { BTreeMap::new() };
    let cotejadas = if matches!(registro,Registro::Compra) && !ids.is_empty()
        && crate::modulos::panel::infraestructura::existe(db,"com_facturas_recepciones",None)? {
        let marcas=vec!["?";ids.len()].join(",");
        db.exec::<u64,_>(format!("SELECT DISTINCT id_factura FROM com_facturas_recepciones WHERE id_empresa=? AND id_factura IN ({marcas})"),
            Params::Positional(std::iter::once(ambito.empresa).chain(ids.iter().copied()).map(Value::from).collect()))?
    } else { Vec::new() };
    let devoluciones_fisicas:Vec<u64>=if matches!(registro,Registro::NotaCreditoCompra) && !ids.is_empty() {
        let marcas=vec!["?";ids.len()].join(",");
        db.exec(format!("SELECT DISTINCT id_documento FROM com_lineas WHERE id_empresa=? AND id_documento IN ({marcas}) AND id_linea_recepcion IS NOT NULL AND id_operacion IS NOT NULL"),
            Params::Positional(std::iter::once(ambito.empresa).chain(ids.iter().copied()).map(Value::from).collect()))?
    } else { Vec::new() };
    let documentos = filas.into_iter().map(|(id, mut numero, fecha, tercero, subtotal, impuesto, total, anulado, fiscal, estado_aprobacion,tipo,destinos_compra)| {
        let datos: serde_json::Value = fiscal.as_deref().and_then(|texto|serde_json::from_str(texto).ok()).unwrap_or_default();
        let liquidacion=tipo=="liquidaciones";
        let reembolso=liquidacion && datos["reembolso"].is_object();
        let tiene_clave = datos["clave_acceso"].as_str().and_then(fiscal::clave_de_acceso).is_some() || matches!(registro,Registro::Compra) && fiscal::clave_de_acceso(&numero).is_some();
        let (asiento,reversion)=asientos.get(&id).copied().unwrap_or_default();
        let clave_compra = matches!(registro,Registro::Compra).then(||
            datos["clave_acceso"].as_str().and_then(fiscal::clave_de_acceso).or_else(||fiscal::clave_de_acceso(&numero))).flatten().map(str::to_owned);
        if matches!(registro,Registro::Compra) && fiscal::clave_de_acceso(&numero).is_some()
            && let Some(serie)=fiscal::numero_de_compra(&numero) { numero=serie; }
        let xml = match registro {
            Registro::Venta | Registro::NotaCreditoVenta | Registro::NotaDebitoVenta | Registro::NotaDebitoCompra => estados.get(&id).is_some_and(|(_,xml)|*xml),
            Registro::Compra if liquidacion => estados.get(&id).is_some_and(|(_,xml)|*xml),
            Registro::Compra => datos["xml_recibido"].as_str().is_some_and(|s|!s.is_empty()),
            Registro::NotaCreditoCompra => datos["xml_recibido"].as_str().is_some_and(|s|!s.is_empty()),
            Registro::RetencionCompra | Registro::RetencionVenta =>
                ["xml_firmado","xml_retencion"].iter().any(|campo|datos[campo].as_str().is_some_and(|s|!s.is_empty())),
            _=>false,
        };
        Documento { id, numero, fecha, tercero, subtotal, impuesto, total, anulado,
            acciones: DatosAcciones { asiento,reversion,estado_aprobacion,clave_compra,xml,
                respaldo: datos["respaldo_compra"]["ruta"].as_str().is_some_and(|s|!s.is_empty()),cotejada:cotejadas.contains(&id),devolucion_fisica:devoluciones_fisicas.contains(&id),
                cartera: cartera.remove(&id).unwrap_or_default(),
                estado_sri:(matches!(registro,Registro::Venta|Registro::NotaCreditoVenta|Registro::NotaDebitoVenta|Registro::NotaDebitoCompra|Registro::NotaCreditoCompra|Registro::Compra|Registro::RetencionCompra|Registro::RetencionVenta) && (estados.contains_key(&id) || tiene_clave))
                    .then(||estados.get(&id).map_or_else(||if !liquidacion&&matches!(registro,Registro::NotaCreditoCompra|Registro::Compra|Registro::RetencionVenta)&&xml{"XML_RECIBIDO".to_owned()}else{"PENDIENTE".to_owned()},|(estado,_)|estado.clone())),
                mostrar_estado_sri: matches!(registro,Registro::Venta|Registro::NotaCreditoVenta|Registro::NotaDebitoVenta|Registro::NotaDebitoCompra|Registro::NotaCreditoCompra|Registro::Compra|Registro::RetencionCompra|Registro::RetencionVenta) && tiene_clave,
                auditoria: autores.remove(&id).unwrap_or_default(),liquidacion,reembolso,destinos_compra } }
    }).collect();
    Ok(Pagina {
        total: total.unwrap_or(0),
        documentos,
    })
}

type Referencia = (Option<(u64,u64)>, Option<(u64,u64)>);

fn auditoria_documentos(db: &mut Conexion, ambito: &Ambito, ids: &[u64]) -> mysql::Result<BTreeMap<u64,[Option<String>;4]>> {
    if ids.is_empty() { return Ok(BTreeMap::new()); }
    let marcas = vec!["?"; ids.len()].join(",");
    let p = Params::Positional([ambito.empresa,ambito.sucursal].into_iter().chain(ids.iter().copied()).map(Value::from).collect());
    let creada = db.sql("DATE_FORMAT(d.created_at - INTERVAL 5 HOUR,'%d/%m/%Y')","to_char(d.created_at - INTERVAL '5 hours','DD/MM/YYYY')");
    let editada = db.sql("DATE_FORMAT(d.updated_at - INTERVAL 5 HOUR,'%d/%m/%Y')","to_char(d.updated_at - INTERVAL '5 hours','DD/MM/YYYY')");
    type Fila = (u64, Option<String>, Option<String>, Option<String>, Option<String>);
    let filas: Vec<Fila> = db.exec(format!("SELECT d.id,creador.name,{creada},editor.name,
        CASE WHEN d.id_usuario_anulacion IS NULL AND d.updated_at=d.created_at THEN NULL ELSE {editada} END
        FROM com_documentos d LEFT JOIN users creador ON creador.id=d.id_usuario_creacion AND creador.id_empresa=d.id_empresa
        LEFT JOIN users editor ON editor.id=d.id_usuario_anulacion AND editor.id_empresa=d.id_empresa
        WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id IN ({marcas})"), p)?;
    Ok(filas.into_iter().map(|(id,creador,creada,editor,editada)| (id,[creador,creada,editor,editada])).collect())
}

pub(super) fn referencias(db:&mut Conexion,empresa:u64,ids:&[u64])->mysql::Result<BTreeMap<u64,Referencia>> {
    let mut referencias=BTreeMap::<u64,Referencia>::new();
    if ids.is_empty() || !crate::modulos::panel::infraestructura::existe(db,"co_asientos",None)? {
        return Ok(referencias);
    }
    let marcas=vec!["?";ids.len()].join(",");
    let parametros=Params::Positional(std::iter::once(empresa).chain(ids.iter().copied()).map(Value::from).collect());
    let filas:Vec<(u64,String,u64,u64)>=db.exec(format!("SELECT id_origen,origen,id,numero FROM co_asientos WHERE id_empresa=?
        AND id_origen IN ({marcas}) AND origen IN ('comercial.documento','comercial.anulacion','comercial.recepcion','comercial.anulacion-recepcion') ORDER BY id DESC"),parametros)?;
    for (documento,origen,id,numero) in filas {
        let (asiento,reversion)=referencias.entry(documento).or_default();
        if matches!(origen.as_str(),"comercial.anulacion" | "comercial.anulacion-recepcion") {reversion.get_or_insert((id,numero));}
        else {asiento.get_or_insert((id,numero));}
    }
    Ok(referencias)
}

fn buscar(
    db: &mut Conexion,
    registro: Registro,
    ambito: &Ambito,
    id: u64,
) -> mysql::Result<Option<Detalle>> {
    let (modulo, tipo) = registro.origen();
    let inicio = format!("{:04}-01-01", ambito.periodo);
    let fin = format!("{:04}-12-31", ambito.periodo);
    type Cabecera = (
        u64,
        String,
        String,
        String,
        u64,
        u64,
        u64,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let fecha = db.sql(
        "DATE_FORMAT(d.fecha, '%Y-%m-%d')",
        "to_char(d.fecha, 'YYYY-MM-DD')",
    );
    let anulado = db.sql(
        "DATE_FORMAT(d.anulado_at, '%Y-%m-%d %H:%i:%s')",
        "to_char(d.anulado_at, 'YYYY-MM-DD HH24:MI:SS')",
    );
    let cabecera: Option<Cabecera> = db.exec_first(
        format!("SELECT d.id, d.numero, {fecha}, d.tercero, d.subtotal, d.impuesto, d.total,
                d.observacion, d.motivo_anulacion, {anulado}, origen.numero, d.datos_factura
         FROM com_documentos d
         LEFT JOIN com_documentos origen ON origen.id = d.id_documento_origen
            AND origen.id_empresa = d.id_empresa AND origen.id_sucursal = d.id_sucursal AND origen.modulo = d.modulo
         WHERE d.id_empresa = ? AND d.id_sucursal = ? AND d.modulo = ? AND d.tipo = ?
           AND d.fecha BETWEEN ? AND ? AND d.id = ?"),
        (ambito.empresa, ambito.sucursal, modulo, tipo, inicio, fin, id),
    )?;
    let Some((
        id,
        numero,
        fecha,
        tercero,
        subtotal,
        impuesto,
        total,
        observacion,
        motivo,
        anulado_el,
        origen,
        datos_factura,
    )) = cabecera
    else {
        return Ok(None);
    };
    let datos: serde_json::Value = datos_factura
        .as_deref()
        .and_then(|texto| serde_json::from_str(texto).ok())
        .unwrap_or_default();
    let clave_acceso = datos["clave_acceso"]
        .as_str()
        .and_then(fiscal::clave_de_acceso)
        .or_else(|| matches!(registro, Registro::Compra).then(|| fiscal::clave_de_acceso(&numero)).flatten())
        .map(str::to_owned);
    let ambiente = match datos["ambiente"].as_str().or_else(|| clave_acceso.as_deref().map(|clave| &clave[23..24])) {
        Some("1") => Some("Pruebas"),
        Some("2") => Some("Producción"),
        _ => None,
    };
    let consulta_sri: Option<String> = if (clave_acceso.is_some() || matches!(registro,Registro::Venta | Registro::RetencionVenta))
        && crate::modulos::panel::infraestructura::existe(db, "com_sri_consultas", None)? {
        super::sri::estados(db,ambito.empresa,&[id])?.remove(&id).map(|(estado,_)|estado)
    } else {
        None
    };
    let estado_sri = consulta_sri.or_else(|| datos["estado_retencion"].as_str().map(str::to_owned)).or_else(||datos["estado_nota_credito_recibida"].as_str().map(str::to_owned));
    let numero_asiento = if crate::modulos::panel::infraestructura::existe(db, "co_asientos", None)? {
        db.exec_first("SELECT numero FROM co_asientos WHERE id_empresa = ? AND origen = 'comercial.documento' AND id_origen = ?", (ambito.empresa, id))?
    } else {
        None
    };
    let numero = if matches!(registro, Registro::Compra) && fiscal::clave_de_acceso(&numero).is_some() {
        fiscal::numero_de_compra(&numero).unwrap_or_else(|| "Serie sin registrar".into())
    } else {
        numero
    };
    let lineas = db
        .exec(
            "SELECT l.descripcion, l.id_producto, p.codigo,
                CASE WHEN o.id IS NOT NULL THEN 'movimiento'
                    WHEN l.id_linea_orden IS NOT NULL AND COALESCE(p.tipo_producto,'producto')='producto'
                        AND l.id_producto IS NOT NULL THEN 'recepcion'
                    WHEN l.id_producto IS NOT NULL THEN 'catalogo' ELSE 'gasto' END,
                b.nombre, l.tipo_retencion, l.codigo_retencion,
                l.base_retencion, l.porcentaje_retencion, l.cantidad, l.precio, l.total
         FROM com_lineas l
         LEFT JOIN inv_productos p ON p.id = l.id_producto AND p.id_empresa = l.id_empresa
         LEFT JOIN inv_operaciones o ON o.id = l.id_operacion AND o.id_empresa = l.id_empresa
         LEFT JOIN inv_bodegas b ON b.id = COALESCE(l.id_bodega,o.id_bodega) AND b.id_empresa = l.id_empresa
         WHERE l.id_empresa = ? AND l.id_documento = ? ORDER BY l.id",
            (ambito.empresa, id),
        )?
        .into_iter()
        .map(
            |(
                descripcion,
                id_producto,
                codigo_producto,
                destino_compra,
                bodega,
                tipo_retencion,
                codigo_retencion,
                base_retencion,
                porcentaje_retencion,
                cantidad,
                precio,
                total,
            )| Linea {
                descripcion,
                id_producto,
                codigo_producto,
                destino_compra,
                bodega,
                tipo_retencion,
                codigo_retencion,
                base_retencion,
                porcentaje_retencion,
                cantidad,
                precio,
                total,
            },
        )
        .collect();
    let cotejo = if matches!(registro, Registro::Compra) && datos["cotejo"].is_object() {
        let aplicaciones: Vec<(String,String,u64,u64,u64)> = db.exec("SELECT r.numero,l.descripcion,v.cantidad,v.subtotal,v.impuesto
            FROM com_aplicaciones_recepcion v JOIN com_lineas l ON l.id_empresa = v.id_empresa AND l.id = v.id_linea_recepcion
            JOIN com_documentos r ON r.id_empresa = l.id_empresa AND r.id = l.id_documento
            WHERE v.id_empresa = ? AND v.id_factura = ? ORDER BY r.fecha,r.id,l.id", (ambito.empresa,id))?;
        Some(super::dominio::CotejoDetalle {
            diferencia: datos["cotejo"]["diferencia_mercaderia"].as_i64().unwrap_or_default(),
            motivo: datos["cotejo"]["aprobacion"]["motivo"].as_str().map(str::to_owned),
            aplicaciones: aplicaciones.into_iter().map(|(numero,descripcion,cantidad,subtotal,impuesto)|
                super::dominio::AplicacionRecepcion {numero,descripcion,cantidad,subtotal,impuesto}).collect(),
        })
    } else { None };
    let compra_cotejada = matches!(registro, Registro::Compra) &&
        (cotejo.is_some() || (crate::modulos::panel::infraestructura::existe(db,"com_facturas_recepciones",None)? &&
            db.exec_first::<u64,_>("SELECT id_factura FROM com_facturas_recepciones
                WHERE id_empresa = ? AND id_factura = ? LIMIT 1",(ambito.empresa,id))?.is_some()));
    let factura_devolucion = if matches!(registro, Registro::DevolucionCompra | Registro::NotaCreditoCompra) {
        db.exec_first::<u64,_>("SELECT n.id_documento_origen FROM com_documentos n
            WHERE n.id_empresa = ? AND n.id_sucursal = ? AND n.id = ? AND n.id_documento_origen IS NOT NULL
              AND EXISTS(SELECT 1 FROM com_lineas l WHERE l.id_empresa = n.id_empresa AND l.id_documento = n.id AND l.id_linea_recepcion IS NOT NULL)",
            (ambito.empresa,ambito.sucursal,id))?
    } else { None };
    if matches!(registro, Registro::DevolucionCompra) && factura_devolucion.is_none() {
        return Ok(None);
    }
    let cartera = if matches!(registro, Registro::Venta) {
        super::cobro::cartera(db, ambito, &[id])?.remove(&id).unwrap_or_default()
    } else {
        Default::default()
    };
    let mut extension=serde_json::json!({"campos_personalizados":datos["campos_personalizados"]});
    if matches!(registro,Registro::OrdenCompra) {
        if let Some(fecha)=datos["fecha_entrega_prevista"].as_str().filter(|f|aitrol::fiscal::fecha_iso_valida(f)) {
            let bodega:Option<String>=db.exec_first("SELECT b.nombre FROM com_documentos d JOIN inv_bodegas b ON b.id_empresa=d.id_empresa AND b.id=d.id_bodega AND b.id_sucursal=d.id_sucursal WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=?",(ambito.empresa,ambito.sucursal,id))?;
            extension["fecha_entrega_prevista"]=serde_json::json!(fecha);
            extension["bodega_entrega"]=serde_json::json!(bodega);
        }
    }
    Ok(Some(Detalle {
        documento: Documento {
            id,
            numero,
            fecha,
            tercero,
            subtotal,
            impuesto,
            total,
            anulado: anulado_el.is_some(),
            acciones: DatosAcciones { cartera, ..DatosAcciones::default() },
        },
        observacion,
        motivo,
        anulado_el,
        origen,
        clave_acceso,
        ambiente,
        estado_sri,
        extension,
        xml_compra: datos["xml_recibido"].as_str().is_some_and(|xml| !xml.is_empty()),
        respaldo_mime: datos["respaldo_compra"]["ruta"].as_str()
            .filter(|ruta| !ruta.is_empty())
            .and_then(|_| datos["respaldo_compra"]["mime"].as_str())
            .filter(|mime| matches!(*mime, "application/pdf" | "image/jpeg" | "image/png" | "image/webp"))
            .map(str::to_owned),
        xml_retencion: ["xml_retencion", "xml_firmado"].iter().any(|clave| datos[*clave].as_str().is_some_and(|xml| !xml.is_empty())),
        numero_asiento,
        cotejo,
        compra_cotejada,
        factura_devolucion,
        lineas,
    }))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use mysql::{Conn, prelude::Queryable};

    #[test]
    #[ignore = "requiere MariaDB aislada y AITROL_PRUEBA_MYSQL"]
    fn separa_empresa_sucursal_periodo_y_tipo() {
        let config = serde_json::from_str(&std::env::var("AITROL_PRUEBA_MYSQL").unwrap()).unwrap();
        let mut db = Conn::new(crate::preferencias_mysql::opciones(&config).unwrap()).unwrap();
        db.query_drop(
            "CREATE TEMPORARY TABLE com_documentos (
            id BIGINT UNSIGNED, id_empresa BIGINT UNSIGNED, id_sucursal BIGINT UNSIGNED,
            modulo VARCHAR(10), tipo VARCHAR(24), numero VARCHAR(60), fecha DATE,
            tercero VARCHAR(255), subtotal BIGINT UNSIGNED, impuesto BIGINT UNSIGNED,
            total BIGINT UNSIGNED, anulado_at DATETIME NULL, datos_factura JSON NULL
        )",
        )
        .unwrap();
        db.query_drop(
            "INSERT INTO com_documentos VALUES
            (1,7,1,'ventas','documentos','V1','2026-01-02','Cliente',12345,1852,14197,NULL,NULL),
            (2,8,1,'ventas','documentos','V2','2026-01-03','Otra empresa',1,0,1,NULL,NULL),
            (3,7,2,'ventas','documentos','V3','2026-01-03','Otra sucursal',1,0,1,NULL,NULL),
            (4,7,1,'ventas','documentos','V4','2025-12-30','Otro período',1,0,1,NULL,NULL),
            (5,7,1,'ventas','retenciones','RV1','2026-01-03','Cliente',99,0,99,NOW(),NULL),
            (6,7,1,'compras','documentos','C1','2026-01-03','Proveedor',29,5,34,NULL,NULL),
            (7,7,1,'compras','retenciones','RC1','2026-01-03','Proveedor',2,0,2,NULL,NULL)
        ",
        )
        .unwrap();
        db.query_drop("ALTER TABLE com_documentos ADD id_usuario_creacion BIGINT, ADD id_usuario_anulacion BIGINT,
            ADD id_documento_origen BIGINT UNSIGNED NULL, ADD created_at DATETIME, ADD updated_at DATETIME").unwrap();
        db.query_drop("CREATE TEMPORARY TABLE users (id BIGINT, id_empresa BIGINT, name VARCHAR(100))").unwrap();
        let mut db = Conexion::Maria(db);
        let ambito = Ambito {
            empresa: 7,
            sucursal: 1,
            periodo: 2026,
        };
        let mut filtros = Filtros {
            desde: None,
            hasta: None,
            q: "",
            pagina: 1,
            por_pagina: 20,
            compras: None,
        };
        for (registro, numero, total, anulado) in [
            (Registro::Venta, "V1", 14197, false),
            (Registro::Compra, "C1", 34, false),
            (Registro::RetencionVenta, "RV1", 99, true),
            (Registro::RetencionCompra, "RC1", 2, false),
        ] {
            let pagina = consultar(&mut db, registro, &ambito, &filtros).unwrap();
            assert_eq!(pagina.total, 1);
            let d = &pagina.documentos[0];
            assert_eq!(
                (d.numero.as_str(), d.total, d.anulado),
                (numero, total, anulado)
            );
        }
        filtros.desde = Some("2026-01-03");
        assert_eq!(
            consultar(&mut db, Registro::Venta, &ambito, &filtros)
                .unwrap()
                .total,
            0
        );
        filtros.q = "Proveedor";
        assert_eq!(
            consultar(&mut db, Registro::Compra, &ambito, &filtros)
                .unwrap()
                .total,
            1
        );
    }
}
