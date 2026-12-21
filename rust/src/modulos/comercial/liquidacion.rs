//! Liquidaciones de compra nacionales, con XML fiscal y registro contable.
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write,
};

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use serde_json::{Value, json};

use super::{
    compra::{self, Linea},
    dominio::Ambito,
    factura_xml::campos,
    recepcion::compatibilidad,
    reportes_web::decimal,
    venta,
};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error},
            importaciones::identificador,
        },
        contabilidad::api::{self, Accion},
        panel::infraestructura::fecha,
        selectores,
    },
    nativo::Estado,
    persistencia::Consulta,
    vista_acceso::escapar as e,
};

pub(super) const RUTA: &str = "/proveedores/documentos/liquidaciones-de-compra";
pub(super) const PERMISO: &str = "proveedores.documentos.liquidaciones-de-compra";

pub(in crate::modulos) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/proveedores/documentos/liquidaciones-de-compra/crear",
            get(formulario),
        )
        .route(
            "/proveedores/documentos/liquidaciones-de-compra/opciones/{catalogo}",
            get(opciones),
        )
        .route(
            "/proveedores/documentos/liquidaciones-de-compra/reembolsos/revisar",
            axum::routing::post(revisar_reembolso),
        )
        .route(
            "/proveedores/documentos/liquidaciones-de-compra/{id}/sustentos/{indice}/xml",
            get(descargar_sustento),
        )
        .route(
            "/proveedores/documentos/liquidaciones-de-compra/{id}/anular",
            get(formulario_anular).post(anular),
        )
        .route(
            "/proveedores/documentos/liquidaciones-de-compra",
            axum::routing::post(guardar),
        )
        .route(
            "/api/v1/proveedores/documentos/liquidaciones-de-compra",
            axum::routing::post(guardar_api),
        )
}

async fn descargar_sustento(State(estado):State<Estado>,headers:HeaderMap,Path((id,indice)):Path<(u64,usize)>)->Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let fiscal:String=db.exec_first("SELECT datos_factura FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='liquidaciones' AND datos_factura IS NOT NULL",
            (s.empresa,s.sucursal()?,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let fiscal:Value=serde_json::from_str(&fiscal).map_err(|_|Error::Base)?;
        let comprobante=fiscal["reembolso"]["comprobantes"].get(indice).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let clave=comprobante["clave_acceso"].as_str().filter(|c|aitrol::fiscal::numero_de_compra(c).is_some()).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let xml=comprobante["xml_autorizado"].as_str().ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let cabeceras=[(axum::http::header::CONTENT_TYPE,"application/xml; charset=utf-8".to_owned()),
            (axum::http::header::CONTENT_DISPOSITION,format!("attachment; filename=\"{clave}.xml\"")),(axum::http::header::CACHE_CONTROL,"private, no-store".into())];
        Ok((cabeceras,xml.to_owned()).into_response())
    }).await
}

async fn formulario_anular(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"actualizar"),false,move|db,s|{
        if !s.cuenta.permiso(PERMISO,"leer"){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let (numero,total,anulada):(String,u64,bool)=db.exec_first("SELECT numero,total,anulado_at IS NOT NULL FROM com_documentos
            WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='liquidaciones'",(s.empresa,s.sucursal()?,id))?
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if anulada{return Ok(Redirect::to(&format!("{RUTA}/{id}")).into_response());}
        let html=format!(r#"<div class="app-content"><div class="container-fluid"><form class="card" method="post" action="{RUTA}/{id}/anular" data-anulacion-nativa>
          <div class="card-header"><h1 class="h5 mb-0">Anular liquidación {}</h1></div><div class="card-body">
          <p>Se revertirá el asiento de USD {} y las entradas de inventario asociadas, si corresponde. Los comprobantes firmados o enviados requieren su gestión fiscal.</p>
          <div class="alert alert-danger" role="alert" hidden></div><label class="form-label" for="liq-motivo">Motivo de anulación</label>
          <textarea id="liq-motivo" class="form-control" name="motivo" maxlength="250" required rows="3"></textarea></div>
          <div class="card-footer d-flex justify-content-end gap-2"><a class="btn btn-outline-secondary" href="{RUTA}/{id}">Cancelar</a>
          <button class="btn btn-danger" type="submit">Confirmar anulación</button></div></form></div></div>"#,e(&numero),decimal(i128::from(total),2));
        s.pagina(db,"Anular liquidación de compra",PERMISO,&html)
    }).await
}

async fn anular(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "actualizar"),
        true,
        move |db, s| {
            if !s.cuenta.permiso(PERMISO, "leer") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let (hoy, _) = fecha(db)?;
            let ambito = Ambito {
                empresa: s.empresa,
                sucursal: s.sucursal()?,
                periodo: s.periodo(db)?,
            };
            super::anulacion::anular_liquidacion(
                db,
                &ambito,
                s.cuenta.usuario.id,
                &hoy,
                id,
                &datos,
            )
            .map_err(compatibilidad)?
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            Ok(if s.json {
                Json(json!({"message":"Liquidación anulada."})).into_response()
            } else {
                Redirect::to(&format!("{RUTA}/{id}")).into_response()
            })
        },
    )
    .await
}

pub(super) fn generar_xml(
    fiscal: &Value,
    fecha: &str,
    lineas: &[Linea],
) -> Result<String, compra::Error> {
    let emisor = &fiscal["emisor"];
    let proveedor = &fiscal["proveedor"];
    let texto = |valor: &Value| valor.as_str().unwrap_or_default().to_owned();
    let numero = texto(&fiscal["numero"]);
    let metadatos = fiscal["lineas"]
        .as_array()
        .filter(|v| v.len() == lineas.len())
        .ok_or_else(|| compra::campo("lineas", "Completa los datos fiscales de las líneas."))?;
    let moneda = |valor: u64| decimal(i128::from(valor), 2);
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><liquidacionCompra id="comprobante" version="1.1.0"><infoTributaria>"#,
    );
    campos(
        &mut xml,
        &[
            ("ambiente", &texto(&fiscal["ambiente"])),
            ("tipoEmision", "1"),
            ("razonSocial", &texto(&emisor["razon_social"])),
            ("ruc", &texto(&emisor["ruc"])),
            ("claveAcceso", &texto(&fiscal["clave_acceso"])),
            ("codDoc", "03"),
            ("estab", &numero[..3]),
            ("ptoEmi", &numero[4..7]),
            ("secuencial", &numero[8..]),
            ("dirMatriz", &texto(&emisor["direccion"])),
        ],
    );
    xml.push_str("</infoTributaria><infoLiquidacionCompra>");
    campos(
        &mut xml,
        &[
            (
                "fechaEmision",
                &format!("{}/{}/{}", &fecha[8..], &fecha[5..7], &fecha[..4]),
            ),
            (
                "tipoIdentificacionProveedor",
                &texto(&proveedor["tipo_sri"]),
            ),
            ("razonSocialProveedor", &texto(&proveedor["nombre"])),
            (
                "identificacionProveedor",
                &texto(&proveedor["identificacion"]),
            ),
            ("direccionProveedor", &texto(&proveedor["direccion"])),
        ],
    );
    let subtotal: u64 = lineas.iter().map(|l| l.subtotal).sum();
    let impuesto: u64 = lineas.iter().map(|l| l.impuesto).sum();
    let mut descuentos = 0;
    let mut impuestos = BTreeMap::<u64, (u64, u64, u64)>::new();
    let mut detalles = String::from("<detalles>");
    for (linea, datos) in lineas.iter().zip(metadatos) {
        let codigo = datos["iva_codigo"]
            .as_u64()
            .ok_or_else(|| compra::campo("iva_codigo", "Completa el código fiscal de IVA."))?;
        let descuento = datos["descuento_centavos"]
            .as_u64()
            .ok_or_else(|| compra::campo("descuento", "Completa el descuento de la línea."))?;
        descuentos += descuento;
        let impuesto = impuestos.entry(codigo).or_insert((linea.tasa, 0, 0));
        impuesto.1 += linea.subtotal;
        impuesto.2 += linea.impuesto;
        detalles.push_str("<detalle>");
        campos(
            &mut detalles,
            &[
                ("descripcion", &linea.descripcion),
                ("cantidad", &decimal(i128::from(linea.cantidad), 3)),
                ("precioUnitario", &decimal(i128::from(linea.precio), 4)),
                ("descuento", &moneda(descuento)),
                ("precioTotalSinImpuesto", &moneda(linea.subtotal)),
            ],
        );
        detalles.push_str("<impuestos><impuesto>");
        campos(
            &mut detalles,
            &[
                ("codigo", "2"),
                ("codigoPorcentaje", &codigo.to_string()),
                ("tarifa", &moneda(linea.tasa)),
                ("baseImponible", &moneda(linea.subtotal)),
                ("valor", &moneda(linea.impuesto)),
            ],
        );
        detalles.push_str("</impuesto></impuestos></detalle>");
    }
    campos(
        &mut xml,
        &[
            ("totalSinImpuestos", &moneda(subtotal)),
            ("totalDescuento", &moneda(descuentos)),
        ],
    );
    let reembolsos = if fiscal["reembolso"].is_object() {
        let comprobantes=fiscal["reembolso"]["comprobantes"].as_array().filter(|c| !c.is_empty())
            .ok_or_else(||compra::campo("claves_reembolso","Faltan los comprobantes fiscales de sustento."))?;
        let base=comprobantes.iter().try_fold(0u64,|total,c| total.checked_add(c["subtotal"].as_u64()?));
        let iva=comprobantes.iter().try_fold(0u64,|total,c| total.checked_add(c["impuesto"].as_u64()?));
        if base!=Some(subtotal) || iva!=Some(impuesto) {
            return Err(compra::campo("claves_reembolso","Los totales de las facturas de sustento no cuadran con la liquidación."));
        }
        campos(&mut xml,&[("codDocReembolso","41"),("totalComprobantesReembolso",&moneda(subtotal+impuesto)),
            ("totalBaseImponibleReembolso",&moneda(subtotal)),("totalImpuestoReembolso",&moneda(impuesto))]);
        Some(xml_reembolsos(comprobantes)?)
    } else { None };
    xml.push_str("<totalConImpuestos>");
    for (codigo, (tasa, base, valor)) in impuestos {
        xml.push_str("<totalImpuesto>");
        campos(
            &mut xml,
            &[
                ("codigo", "2"),
                ("codigoPorcentaje", &codigo.to_string()),
                ("baseImponible", &moneda(base)),
                ("tarifa", &moneda(tasa)),
                ("valor", &moneda(valor)),
            ],
        );
        xml.push_str("</totalImpuesto>");
    }
    xml.push_str("</totalConImpuestos>");
    campos(
        &mut xml,
        &[
            ("importeTotal", &moneda(subtotal + impuesto)),
            ("moneda", "DOLAR"),
        ],
    );
    xml.push_str("<pagos><pago>");
    campos(
        &mut xml,
        &[
            ("formaPago", &texto(&fiscal["forma_pago"])),
            ("total", &moneda(subtotal + impuesto)),
        ],
    );
    if let Some(plazo) = fiscal["plazo_dias"].as_u64().filter(|n| *n > 0) {
        campos(
            &mut xml,
            &[("plazo", &plazo.to_string()), ("unidadTiempo", "dias")],
        );
    }
    xml.push_str("</pago></pagos></infoLiquidacionCompra>");
    xml.push_str(&detalles);
    xml.push_str("</detalles>");
    if let Some(reembolsos)=reembolsos { xml.push_str(&reembolsos); }
    xml.push_str("</liquidacionCompra>");
    Ok(xml)
}

fn xml_reembolsos(comprobantes: &[Value]) -> Result<String, compra::Error> {
    let invalido=||compra::campo("claves_reembolso","El comprobante de sustento tiene datos fiscales incompletos.");
    let moneda=|valor|decimal(i128::from(valor),2);
    let mut xml=String::from("<reembolsos>");
    for c in comprobantes {
        let clave=c["clave_acceso"].as_str().filter(|c|aitrol::fiscal::numero_de_compra(c).is_some()).ok_or_else(invalido)?;
        let fecha=c["fecha"].as_str().filter(|f|aitrol::fiscal::fecha_iso_valida(f)).ok_or_else(invalido)?;
        let tipo=c["tipo_proveedor"].as_str().filter(|t|matches!(*t,"01"|"02")).ok_or_else(invalido)?;
        xml.push_str("<reembolsoDetalle>");
        campos(&mut xml,&[("tipoIdentificacionProveedorReembolso","04"),("identificacionProveedorReembolso",&clave[10..23]),
            ("tipoProveedorReembolso",tipo),("codDocReembolso","01"),("estabDocReembolso",&clave[24..27]),
            ("ptoEmiDocReembolso",&clave[27..30]),("secuencialDocReembolso",&clave[30..39]),
            ("fechaEmisionDocReembolso",&format!("{}/{}/{}",&fecha[8..],&fecha[5..7],&fecha[..4])),("numeroautorizacionDocReemb",clave)]);
        xml.push_str("<detalleImpuestos>");
        for i in c["impuestos"].as_array().filter(|i|!i.is_empty()).ok_or_else(invalido)? {
            xml.push_str("<detalleImpuesto>");
            campos(&mut xml,&[("codigo","2"),("codigoPorcentaje",&i["codigo"].as_u64().ok_or_else(invalido)?.to_string()),
                ("tarifa",&moneda(i["tasa"].as_u64().ok_or_else(invalido)?)),("baseImponibleReembolso",&moneda(i["base"].as_u64().ok_or_else(invalido)?)),
                ("impuestoReembolso",&moneda(i["valor"].as_u64().ok_or_else(invalido)?))]);
            xml.push_str("</detalleImpuesto>");
        }
        xml.push_str("</detalleImpuestos></reembolsoDetalle>");
    }
    xml.push_str("</reembolsos>");
    Ok(xml)
}

async fn formulario(State(estado): State<Estado>, headers: HeaderMap, Query(query):Query<HashMap<String,String>>) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s| {
        let (hoy,_)=fecha(db)?;
        let periodo=s.periodo(db)?;
        let fecha=if hoy.starts_with(&periodo.to_string()){hoy.clone()}else{format!("{periodo}-12-31")};
        let clave=identificador().ok_or(Error::Base)?;
        let pagos:String=compra::PAGOS.iter().map(|(codigo,nombre)|format!(r#"<option value="{codigo}">{codigo} · {}</option>"#,e(nombre))).collect();
        if query.get("modo").map(String::as_str)==Some(super::liquidacion_reembolso::MODO) {
            let html=formulario_reembolso(&fecha,&hoy,periodo,&clave,&pagos);
            return s.pagina(db,"Reembolso de gastos a empleado",PERMISO,&html);
        }
        let selector_proyecto=crate::modulos::proyectos::comercial::selector(s.cuenta.permiso("proyectos.index","leer"));
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
          <header class="factura-cabecera"><div><a href="{RUTA}" data-workspace-link="{PERMISO}" data-workspace-label="Liquidaciones de compra" data-workspace-forward><i class="bi bi-arrow-left"></i> Liquidaciones de compra</a>
          <h1>Nueva liquidación de compra</h1><p>Período {periodo} · USD</p></div></header>
          <form class="factura-distribucion" action="{RUTA}" method="post" data-liquidacion-compra>
            <input type="hidden" name="clave_operacion" value="{clave}">
            <div class="factura-cuerpo"><div class="alert alert-danger" data-liquidacion-error role="alert" hidden></div>
              <section class="factura-seccion"><h2><i class="bi bi-receipt"></i> Proveedor y datos fiscales</h2>
                <div class="row g-3">
                  <label class="col-md-7"><span class="form-label d-block">Proveedor</span><select class="form-select" name="id_tercero" required data-select2-url="/comercial/terceros/liquidacion" data-tercero-vincular="proveedor" data-select2-min="0" data-select2-placeholder="Buscar nombre o identificación"><option value=""></option></select></label>
                  <label class="col-md-5"><span class="form-label d-block">Fecha de emisión</span><input class="form-control" type="date" name="fecha" required value="{fecha}" min="{periodo}-01-01" max="{hoy}"></label>
                  <label class="col-md-7"><span class="form-label d-block">Forma de pago</span><select name="forma_pago" class="form-select" required><option value="">Seleccionar</option>{pagos}</select></label>
                  <label class="col-md-5"><span class="form-label d-block">Plazo (días)</span><input name="plazo_dias" class="form-control" type="number" min="0" max="3650" step="1" value="0"></label>
                {selector_proyecto}</div><p class="form-text mb-0">La numeración y la clave de acceso se asignan al registrar el comprobante.</p>
              </section>
              <section class="factura-seccion"><div class="factura-seccion-barra"><h2><i class="bi bi-box-seam"></i> Bienes y servicios</h2><button type="button" class="btn btn-sm btn-outline-primary" data-liquidacion-agregar><i class="bi bi-plus-lg"></i> Agregar línea</button></div>
                <div class="d-grid gap-2" data-liquidacion-lineas></div>
                <template data-liquidacion-plantilla><fieldset class="factura-linea">
                  <div class="factura-linea-conceptos"><label><span class="form-label d-block">Producto o servicio</span><select name="id_producto" class="form-select" data-select2-url="{RUTA}/opciones/productos" data-select2-min="0" data-select2-notificar data-select2-placeholder="Buscar producto"><option value=""></option></select></label>
                    <label><span class="form-label d-block">Concepto</span><input class="form-control" name="descripcion" maxlength="255"></label></div>
                  <div class="row g-2 align-items-end mt-1">
                    <label class="col-sm"><span class="form-label d-block">Cantidad</span><input name="cantidad" class="form-control" type="number" min="0.001" max="1000000" step="0.001" value="1" required></label>
                    <label class="col-sm"><span class="form-label d-block">Precio unitario</span><input name="precio" class="form-control" type="number" min="0.0001" max="100000" step="0.0001" required></label>
                    <label class="col-sm"><span class="form-label d-block">IVA</span><select class="form-select" name="iva_codigo" required></select></label>
                    <label class="col-sm"><span class="form-label d-block">Descuento USD</span><input name="descuento" class="form-control" type="number" min="0" step="0.01" value="0"></label>
                    <div class="col-auto"><span class="form-label d-block">Total</span><strong data-liquidacion-total-linea>USD 0,00</strong></div>
                    <div class="col-auto"><button type="button" class="btn btn-outline-danger" data-liquidacion-quitar aria-label="Quitar línea"><i class="bi bi-trash"></i></button></div>
                  </div></fieldset></template>
              </section>
              <section class="factura-seccion"><label class="form-label w-100">Observación<textarea class="form-control" name="observacion" maxlength="500" rows="2"></textarea></label></section>
            </div><aside class="factura-resumen"><section class="factura-seccion"><h2>Resumen de liquidación</h2><dl class="factura-totales">
              <div><dt>Subtotal sin impuestos</dt><dd data-liquidacion-total="subtotal">$0,00</dd></div><div><dt>IVA</dt><dd data-liquidacion-total="iva">$0,00</dd></div><div class="factura-total"><dt>Total</dt><dd data-liquidacion-total="total">$0,00</dd></div></dl>
              <button class="btn btn-primary w-100" type="submit"><i class="bi bi-check2-circle"></i> Registrar liquidación</button>
            </section></aside>
          </form></div></main><script src="/liquidacion-compra.js" defer></script>"#);
        if periodo.to_string().as_str()>hoy.get(..4).unwrap_or_default() {
            write!(html,r#"<p class="alert alert-warning">Selecciona el período contable correspondiente a la fecha de emisión.</p>"#).unwrap();
        }
        s.pagina(db,"Nueva liquidación de compra",PERMISO,&html)
    }).await
}

fn formulario_reembolso(fecha: &str, hoy: &str, periodo: u16, clave: &str, pagos: &str) -> String {
    format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
      <header class="factura-cabecera"><div><a href="{RUTA}"><i class="bi bi-arrow-left"></i> Liquidaciones de compra</a><h1>Reembolso de gastos a empleado</h1><p>Período {periodo} · USD</p></div></header>
      <form class="factura-distribucion" action="{RUTA}" method="post" data-liquidacion-reembolso>
        <input type="hidden" name="modo" value="reembolso"><input type="hidden" name="clave_operacion" value="{clave}">
        <div class="factura-cuerpo"><div class="alert alert-danger" data-reembolso-error role="alert" hidden></div>
        <section class="factura-seccion"><h2><i class="bi bi-person-badge"></i> Empleado y emisión</h2><div class="row g-3">
          <label class="col-md-7"><span class="form-label d-block">Empleado (proveedor)</span><select name="id_tercero" class="form-select" required data-select2-url="/comercial/terceros/liquidacion" data-tercero-vincular="proveedor" data-select2-min="0" data-select2-placeholder="Buscar empleado por identificación"><option value=""></option></select><span class="form-text">Selecciona la ficha vinculada a un empleado vigente de la sucursal.</span></label>
          <label class="col-md-5"><span class="form-label d-block">Fecha de emisión</span><input class="form-control" type="date" name="fecha" required value="{fecha}" min="{periodo}-01-01" max="{hoy}"></label>
          <label class="col-md-7"><span class="form-label d-block">Forma de pago</span><select name="forma_pago" class="form-select" required><option value="">Seleccionar</option>{pagos}</select></label>
          <label class="col-md-5"><span class="form-label d-block">Plazo (días)</span><input name="plazo_dias" type="number" class="form-control" min="0" max="3650" value="0"></label></div></section>
        <section class="factura-seccion"><h2><i class="bi bi-file-earmark-check"></i> Facturas originales del gasto</h2>
          <label class="form-label w-100">Claves de acceso del SRI<textarea name="claves" class="form-control font-monospace" rows="5" maxlength="300" required placeholder="Una clave de 49 dígitos por línea"></textarea></label>
          <p class="form-text">Consulta hasta cinco facturas electrónicas a nombre del empleado. Aitrol verificará su vigencia y recuperará los importes y los XML autorizados.</p>
          <button class="btn btn-outline-primary" type="button" data-reembolso-revisar><i class="bi bi-search"></i> Consultar comprobantes</button>
          <div class="table-responsive mt-3" data-reembolso-tabla hidden><table class="table align-middle"><thead><tr><th>Factura / proveedor</th><th>Fecha</th><th class="text-end">Subtotal</th><th class="text-end">IVA</th></tr></thead><tbody></tbody></table></div></section>
        <section class="factura-seccion"><h2><i class="bi bi-journal-text"></i> Contabilización</h2><div class="row g-3">
          <label class="col-md-6"><span class="form-label d-block">Cuenta del gasto</span><select name="id_cuenta_gasto" class="form-select" required data-select2-url="{RUTA}/opciones/gastos" data-select2-min="0" data-select2-placeholder="Buscar cuenta de gasto"><option value=""></option></select></label>
          <label class="col-md-6"><span class="form-label d-block">Cuenta por pagar al empleado</span><select name="id_cuenta_pasivo" class="form-select" required data-select2-url="{RUTA}/opciones/pasivos" data-select2-min="0" data-select2-placeholder="Buscar cuenta de pasivo"><option value=""></option></select></label>
          <label class="col-md-6"><span class="form-label d-block">Tratamiento contable del IVA</span><select name="iva_credito" class="form-select" required><option value="">Seleccionar</option><option value="1">Crédito tributario, si corresponde</option><option value="0">Incluir el IVA en el gasto</option></select></label>
          <label class="col-12"><span class="form-label d-block">Observación</span><textarea name="observacion" class="form-control" maxlength="500" rows="2"></textarea></label>
          <label class="col-12 form-check ms-3"><input type="checkbox" class="form-check-input" name="confirmar_gastos" value="1" required><span class="form-check-label">Confirmo que el empleado pagó los gastos por cuenta de la empresa y se atendieron las retenciones de los comprobantes originales cuando correspondían.</span></label>
        </div></section></div>
        <aside class="factura-resumen"><section class="factura-seccion"><h2>Resumen de reembolso</h2><dl class="factura-totales"><div><dt>Subtotal</dt><dd data-reembolso-total="subtotal">—</dd></div><div><dt>IVA</dt><dd data-reembolso-total="impuesto">—</dd></div><div class="factura-total"><dt>Total por pagar</dt><dd data-reembolso-total="total">—</dd></div></dl>
          <button class="btn btn-primary w-100" type="submit" disabled><i class="bi bi-check2-circle"></i> Registrar liquidación</button><p class="form-text mt-2 mb-0">El pago al empleado se registra después de emitir la liquidación.</p></section></aside>
      </form></div></main><script src="/liquidacion-compra.js?v=20261221-reembolso" defer></script>"#)
}

async fn revisar_reembolso(State(estado):State<Estado>,headers:HeaderMap,request:Request)->Response {
    let datos=match administracion::datos(request).await {Ok(datos)=>datos,Err(r)=>return r};
    let ambiente=estado.fiscal.ambiente;
    #[cfg(test)] let simulado=estado.sri_simulado.clone();
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),true,move|db,s|{
        super::terceros::limitar("revisar-reembolso-sri",s.cuenta.usuario.id,8)?;
        let (hoy,_)=fecha(db)?;
        let periodo=s.periodo(db)?;
        let fecha=datos["fecha"].as_str().filter(|f|aitrol::fiscal::fecha_iso_valida(f)&&*f<=hoy.as_str()&&f[..4].parse()==Ok(periodo))
            .ok_or(Error::Campo("fecha","Selecciona una fecha válida del período activo."))?;
        let a=Ambito{empresa:s.empresa,sucursal:s.sucursal()?,periodo};
        let ambiente=crate::modulos::configuracion::empresas::ambiente_sri(db,a.empresa,ambiente)?;
        let datos=super::liquidacion_reembolso::preparar(db,&a,fecha,ambiente,&datos,&|clave|super::liquidacion_reembolso::consultar(clave,#[cfg(test)] simulado.as_deref())).map_err(compatibilidad)?;
        Ok(Json(json!({"data":super::liquidacion_reembolso::resumen(&datos)})).into_response())
    }).await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s|{
        if catalogo=="tarifas" {
            let fecha=q.get("fecha").filter(|f|aitrol::fiscal::fecha_iso_valida(f)).ok_or(Error::Campo("fecha","Selecciona una fecha válida."))?;
            return Ok(Json(venta::tarifas(db,s.empresa,fecha).map_err(compatibilidad)?).into_response());
        }
        if catalogo=="proveedores" {
            super::terceros::limitar("buscar-tercero-documento",s.cuenta.usuario.id,60)?;
            return super::terceros::buscar(db,s.empresa,&q,true,s.cuenta.permiso("proveedores.lista","escribir"),false,super::terceros::FormatoBusqueda::Web);
        }
        let Some((patron,salto,inicial))=selectores::consulta(&q) else {return Err(Error::Campo("q","Revisa los parámetros de búsqueda."));};
        let filas:Vec<(u64,String)>=match catalogo.as_str(){
            "productos"=>db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_productos
                WHERE id_empresa=? AND activo AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",
                (s.empresa,&patron,&patron,salto))?,
            "gastos"|"pasivos"=>db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND activo AND auxiliar AND NOT efectivo AND clase=?
                AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo) LIKE ? ESCAPE '!') ORDER BY codigo,id LIMIT 21 OFFSET ?",
                (s.empresa,if catalogo=="gastos"{"gasto"}else{"pasivo"},&patron,&patron,salto))?,
            _=>return Err(Error::Estado(StatusCode::NOT_FOUND)),
        };
        Ok(selectores::respuesta_catalogo(filas,inicial))
    }).await
}

fn respuesta(registro: compra::Guardada) -> Response {
    (StatusCode::CREATED,Json(json!({"data":{"id":registro.id,"numero":registro.numero,"id_asiento":registro.asiento}}))).into_response()
}

async fn guardar(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(r) => return r,
    };
    let config = venta::Fiscal {
        inicio: estado.inicio_liquidacion,
        ..estado.fiscal
    };
    let proyecto = estado.raiz_proyecto.clone();
    #[cfg(test)] let simulado=estado.sri_simulado.clone();
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "escribir"),
        true,
        move |db, s| {
            if datos["modo"]==super::liquidacion_reembolso::MODO { super::terceros::limitar("guardar-reembolso-sri",s.cuenta.usuario.id,8)?; }
            let (hoy, _) = fecha(db)?;
            let ambito = Ambito {
                empresa: s.empresa,
                sucursal: s.sucursal()?,
                periodo: s.periodo(db)?,
            };
            compra::guardar_liquidacion(
                db,
                &ambito,
                s.cuenta.usuario.id,
                &hoy,
                config,
                &datos,
                &proyecto,
                &|clave|super::liquidacion_reembolso::consultar(clave,#[cfg(test)] simulado.as_deref()),
            )
            .map(respuesta)
            .map_err(compatibilidad)
        },
    )
    .await
}

async fn guardar_api(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let datos = match api::documento(request).await {
        Ok(datos) => datos,
        Err(r) => return r,
    };
    let config = venta::Fiscal {
        inicio: estado.inicio_liquidacion,
        ..estado.fiscal
    };
    let proyecto = estado.raiz_proyecto.clone();
    #[cfg(test)] let simulado=estado.sri_simulado.clone();
    api::ejecutar_con_alcance(
        estado,
        headers,
        PERMISO,
        Accion::Escribir,
        "proveedores:escribir",
        move |db, c| {
            if datos["modo"]==super::liquidacion_reembolso::MODO { super::terceros::limitar("guardar-reembolso-sri",c.usuario,8)?; }
            let (hoy, _) = fecha(db)?;
            let periodo = datos["fecha"]
                .as_str()
                .filter(|f| aitrol::fiscal::fecha_iso_valida(f))
                .and_then(|f| f[..4].parse().ok())
                .ok_or(Error::Campo("fecha", "Selecciona una fecha válida."))?;
            let ambito = Ambito {
                empresa: c.empresa,
                sucursal: c.sucursal(db, &datos["id_sucursal"])?,
                periodo,
            };
            compra::guardar_liquidacion(db, &ambito, c.usuario, &hoy, config, &datos, &proyecto,
                &|clave|super::liquidacion_reembolso::consultar(clave,#[cfg(test)] simulado.as_deref()))
                .map(respuesta)
                .map_err(compatibilidad)
        },
    )
    .await
}
