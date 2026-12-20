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
const PERMISO: &str = "proveedores.documentos.liquidaciones-de-compra";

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
    xml.push_str("</detalles></liquidacionCompra>");
    Ok(xml)
}

async fn formulario(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s| {
        let (hoy,_)=fecha(db)?;
        let periodo=s.periodo(db)?;
        let fecha=if hoy.starts_with(&periodo.to_string()){hoy.clone()}else{format!("{periodo}-12-31")};
        let clave=identificador().ok_or(Error::Base)?;
        let pagos:String=compra::PAGOS.iter().map(|(codigo,nombre)|format!(r#"<option value="{codigo}">{codigo} · {}</option>"#,e(nombre))).collect();
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
          <header class="factura-cabecera"><div><a href="{RUTA}" data-workspace-link="{PERMISO}" data-workspace-label="Liquidaciones de compra" data-workspace-forward><i class="bi bi-arrow-left"></i> Liquidaciones de compra</a>
          <h1>Nueva liquidación de compra</h1><p>Período {periodo} · USD</p></div></header>
          <form class="factura-distribucion" action="{RUTA}" method="post" data-liquidacion-compra>
            <input type="hidden" name="clave_operacion" value="{clave}">
            <div class="factura-cuerpo"><div class="alert alert-danger" data-liquidacion-error role="alert" hidden></div>
              <section class="factura-seccion"><h2><i class="bi bi-receipt"></i> Proveedor y datos fiscales</h2>
                <div class="row g-3">
                  <label class="col-md-7"><span class="form-label d-block">Proveedor</span><select class="form-select" name="id_tercero" required data-select2-url="{RUTA}/opciones/proveedores" data-select2-min="0" data-select2-placeholder="Buscar nombre o identificación"><option value=""></option></select></label>
                  <label class="col-md-5"><span class="form-label d-block">Fecha de emisión</span><input class="form-control" type="date" name="fecha" required value="{fecha}" min="{periodo}-01-01" max="{hoy}"></label>
                  <label class="col-md-7"><span class="form-label d-block">Forma de pago</span><select name="forma_pago" class="form-select" required><option value="">Seleccionar</option>{pagos}</select></label>
                  <label class="col-md-5"><span class="form-label d-block">Plazo (días)</span><input name="plazo_dias" class="form-control" type="number" min="0" max="3650" step="1" value="0"></label>
                </div><p class="form-text mb-0">La numeración y la clave de acceso se asignan al registrar el comprobante.</p>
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
        let Some((patron,salto,inicial))=selectores::consulta(&q) else {return Err(Error::Campo("q","Revisa los parámetros de búsqueda."));};
        let filas:Vec<(u64,String)>=match catalogo.as_str(){
            "proveedores"=>db.exec("SELECT id,CONCAT(identificacion,' · ',nombre) FROM erp_proveedores
                WHERE id_empresa=? AND activo AND deleted_at IS NULL AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(identificacion) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",
                (s.empresa,&patron,&patron,salto))?,
            "productos"=>db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_productos
                WHERE id_empresa=? AND activo AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",
                (s.empresa,&patron,&patron,salto))?,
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
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "escribir"),
        true,
        move |db, s| {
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
    api::ejecutar_con_alcance(
        estado,
        headers,
        PERMISO,
        Accion::Escribir,
        "proveedores:escribir",
        move |db, c| {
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
            compra::guardar_liquidacion(db, &ambito, c.usuario, &hoy, config, &datos, &proyecto)
                .map(respuesta)
                .map_err(compatibilidad)
        },
    )
    .await
}
