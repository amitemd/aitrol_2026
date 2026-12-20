use std::fmt::Write;

use serde_json::Value;

use crate::{
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    compra::PAGOS,
    dominio::{Ambito, Detalle, Registro},
};

pub(super) struct Opciones<'a> {
    pub corte_pago: Option<&'a str>,
    pub volver: &'a str,
    pub asiento: bool,
    pub documentos: bool,
    pub guia_venta: bool,
    pub kardex: bool,
    pub respaldo: Option<&'a str>,
}

pub(super) fn factura(
    db: &mut Conexion,
    ambito: &Ambito,
    detalle: &Detalle,
    registro: Registro,
    opciones: Opciones<'_>,
) -> mysql::Result<String> {
    let d = &detalle.documento;
    let compra = matches!(registro, Registro::Compra);
    type Cabecera = (
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        u64,
        Option<String>,
        Option<String>,
    );
    let Some((razon, ruc, matriz, telefono, sucursal, fiscal, propina, mime, logo)): Option<Cabecera> = db
        .exec_first(
        "SELECT e.razon_social,e.ruc,e.direccion,e.telefono,s.direccion,d.datos_factura,d.propina,i.logo_mime,i.logo
         FROM com_documentos d JOIN erp_empresas e ON e.id = d.id_empresa
         JOIN erp_sucursales s ON s.id = d.id_sucursal AND s.id_empresa = d.id_empresa
         LEFT JOIN erp_identidad_empresas i ON i.id_empresa = d.id_empresa
         WHERE d.id_empresa = ? AND d.id_sucursal = ? AND d.id = ?",
        (ambito.empresa, ambito.sucursal, d.id),
    )?
    else {
        return Ok(String::new());
    };
    let datos: Value = fiscal
        .as_deref()
        .and_then(|dato| serde_json::from_str(dato).ok())
        .unwrap_or_default();
    let emisor_xml = if compra {
        datos["xml_recibido"].as_str().and_then(emisor_xml)
    } else {
        None
    };
    let emisor = emisor_xml.as_ref().unwrap_or(&datos["emisor"]);
    type Proveedor = (Option<String>, Option<String>, Option<String>);
    let proveedor: Option<Proveedor> = if compra {
        db.exec_first(
            "SELECT p.identificacion,p.direccion,p.telefono FROM com_documentos d
            JOIN erp_proveedores p ON p.id=d.emisor AND p.id_empresa=d.id_empresa
            WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=?",
            (ambito.empresa, ambito.sucursal, d.id),
        )?
    } else {
        None
    };
    let (ruc_proveedor, direccion_proveedor, telefono_proveedor) = proveedor.unwrap_or_default();
    let (nombre_predeterminado, ruc_emisor, matriz_emisor, sucursal_emisor, telefono_emisor) =
        if compra {
            (
                d.tercero.as_str(),
                ruc_proveedor.as_deref(),
                direccion_proveedor.as_deref(),
                emisor["sucursal"].as_str(),
                telefono_proveedor.as_deref(),
            )
        } else {
            (
                razon.as_str(),
                Some(ruc.as_str()),
                matriz.as_deref(),
                sucursal.as_deref(),
                telefono.as_deref(),
            )
        };
    let nombre_emisor = e(emisor["razon_social"]
        .as_str()
        .unwrap_or(nombre_predeterminado));
    let logo = if compra {
        String::new()
    } else {
        crate::modulos::configuracion::empresas::url_logo(mime.as_deref(), logo.as_deref())
            .map_or_else(String::new, |url| {
                format!(
                    r#"<img class="visor-factura__logo" src="{}" alt="Logo de {nombre_emisor}">"#,
                    e(&url)
                )
            })
    };
    let mut ficha = String::new();
    for (etiqueta, valor) in [
        ("RUC", emisor["ruc"].as_str().or(ruc_emisor)),
        ("Matriz", emisor["direccion"].as_str().or(matriz_emisor)),
        ("Sucursal", sucursal_emisor),
        ("Teléfono", telefono_emisor),
    ] {
        campo(&mut ficha, etiqueta, valor);
    }
    let numero = e(&d.numero);
    let fecha: String = d.fecha.split('-').rev().collect::<Vec<_>>().join("/");
    let estado = if !compra { d.estado_venta().0 } else if d.anulado { "Anulado" } else { "Vigente" };
    let mut emision = String::new();
    campo(&mut emision, "Fecha de emisión", Some(&fecha));
    campo(&mut emision, "Estado", Some(estado));
    if let Some(corte) = opciones.corte_pago
        && let Some(pago) = super::cartera_proveedores::resumenes(db, ambito, corte, &[d.id])?.remove(&d.id)
    {
        campo(&mut emision, "Estado de pago", Some(pago.estado.0));
        if let Some(vence) = pago.vence.as_deref() {
            campo(&mut emision, if pago.vencida { "Vencida desde" } else { "Vencimiento" }, Some(vence));
        }
        for (etiqueta, monto) in [("Ajustes y retenciones", pago.ajuste), ("Pagado", pago.pagado), ("Saldo", pago.saldo)] {
            if let Some(importe) = monto {
                campo(&mut emision, etiqueta, Some(&format!("USD {}", super::cartera_proveedores::dinero(importe))));
            }
        }
    }
    if !compra {
        let cartera = d.acciones.cartera;
        if let Some(etiqueta) = d.etiqueta_saldo_venta() {
            let saldo = cartera.saldo(d.total);
            let etiqueta = if saldo > 0 { "Saldo por cobrar" } else { etiqueta };
            campo(&mut emision, etiqueta, Some(&format!("USD {}", decimal(saldo.unsigned_abs(), 100, 2))));
        }
        for (etiqueta, monto) in [("Acreditado", cartera.acreditado), ("Cobrado", cartera.cobrado)] {
            if monto > 0 {
                campo(&mut emision, etiqueta, Some(&format!("USD {}", decimal(monto.into(), 100, 2))));
            }
        }
    }
    let mut cliente = String::new();
    let (tipo, comprador, nombre_cliente, contacto) = if compra {
        (
            "Factura de compra",
            "Comprador",
            e(&razon),
            [Some(ruc.as_str()), matriz.as_deref(), None, None],
        )
    } else {
        (
            "Factura",
            "Facturar a",
            e(datos["cliente"]["nombre"].as_str().unwrap_or(&d.tercero)),
            ["identificacion", "direccion", "telefono", "email"]
                .map(|clave| datos["cliente"][clave].as_str()),
        )
    };
    for campo in contacto {
        if let Some(valor) = campo.filter(|s| !s.is_empty()) {
            write!(cliente, "<div>{}</div>", e(valor)).unwrap();
        }
    }
    if let Some(clave) = &detalle.clave_acceso {
        write!(cliente,r#"<dl class="visor-factura__clave"><dt>Clave de acceso</dt><dd class="font-monospace mb-0">{}</dd></dl>"#,e(clave)).unwrap();
    }
    let mut comprobante = String::new();
    let forma_pago = |codigo: &str| {
        let nombre = PAGOS
            .iter()
            .find(|(id, _)| *id == codigo)
            .map_or("Forma de pago registrada", |(_, nombre)| *nombre);
        format!("{codigo} · {nombre}")
    };
    if let Some(codigo) = datos["forma_pago"].as_str() {
        campo(&mut comprobante, "Forma de pago", Some(&forma_pago(codigo)));
    }
    if let Some(pagos) = datos["pagos"].as_array() {
        for pago in pagos {
            let Some(codigo) = pago["codigo"].as_str() else {
                continue;
            };
            let mut pago_visible = forma_pago(codigo);
            if let Some(importe) = texto(&pago["importe"]) {
                write!(pago_visible, " · USD {importe}").unwrap();
            }
            if let Some(plazo) = texto(&pago["plazo"]) {
                write!(
                    pago_visible,
                    " · {plazo} {}",
                    pago["unidad_tiempo"].as_str().unwrap_or("")
                )
                .unwrap();
            }
            campo(&mut comprobante, "Forma de pago", Some(&pago_visible));
        }
    }
    campo(
        &mut comprobante,
        "Días de crédito",
        texto(&datos["plazo_dias"]).as_deref(),
    );
    campo(&mut comprobante, "Ambiente SRI", detalle.ambiente);
    if opciones.asiento {
        let asientos = super::mysql::referencias(db, ambito.empresa, &[d.id])?;
        if let Some((original, reversion)) = asientos.get(&d.id) {
            let referencias = [
                original.map(|(_, n)| format!("Asiento N.º {n}")),
                reversion.map(|(_, n)| format!("Reversión N.º {n}")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            campo(&mut comprobante, "Contabilidad", Some(&referencias));
        }
    }
    campo(
        &mut comprobante,
        "Fecha de anulación",
        detalle.anulado_el.as_deref(),
    );
    campo(
        &mut comprobante,
        "Motivo de anulación",
        detalle.motivo.as_deref(),
    );
    let mut lineas = String::new();
    for l in &detalle.lineas {
        let codigo = e(l.codigo_producto.as_deref().unwrap_or("-"));
        let bodega = l.bodega.as_deref().map_or_else(String::new, |b| {
            format!(
                r#"<small class="d-block text-body-secondary">Bodega: {}</small>"#,
                e(b)
            )
        });
        let mut destino = String::new();
        if compra {
            let (color, texto) = match l.destino_compra.as_str() {
                "movimiento" => ("success", "Inventario · Entrada registrada"),
                "recepcion" => ("success", "Inventario · Por recepción"),
                "catalogo" => ("secondary", "Producto o servicio vinculado"),
                _ => ("warning", "Gasto · Sin producto vinculado"),
            };
            write!(destino, r#"<div class="d-flex flex-wrap gap-2 align-items-center mt-1"><span class="badge text-bg-{color}">{texto}</span>"#).unwrap();
            if let Some(id) = l.id_producto.filter(|_| opciones.kardex && color == "success") {
                write!(destino, r#"<a class="small fw-normal" href="/inventarios/kardex?id_producto={id}" data-workspace-link="inventarios.kardex.producto.{id}" data-workspace-label="Kárdex · {codigo}" data-workspace-forward>Ver Kárdex</a>"#).unwrap();
            }
            destino.push_str("</div>");
        }
        write!(
            lineas,
            r#"<tr><td>{codigo}</td><th scope="row">{}{bodega}{destino}</th><td class="text-end">{}</td>
            <td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,
            e(&l.descripcion),
            decimal(l.cantidad.into(), 1000, 3),
            decimal(l.precio.into(), 10000, 4),
            decimal(l.total.into(), 100, 2)
        )
        .unwrap();
    }
    let mut adicional = String::new();
    crate::modulos::configuracion::formularios::predeterminados::detalle(&mut adicional, &datos);
    if let Some(campos) = datos["informacion_adicional"].as_array() {
        for dato in campos {
            if let Some(nombre) = dato["nombre"].as_str() {
                campo(&mut adicional, nombre, dato["valor"].as_str());
            }
        }
    }
    campo(
        &mut adicional,
        "Observación",
        detalle.observacion.as_deref(),
    );
    if !adicional.is_empty() {
        adicional = format!(
            r#"<section class="visor-factura__adicional"><h3>Información adicional</h3><dl class="mb-0">{adicional}</dl></section>"#
        );
    }
    let mut totales = String::new();
    campo(
        &mut totales,
        "Subtotal",
        Some(&decimal(d.subtotal.into(), 100, 2)),
    );
    campo(
        &mut totales,
        "IVA",
        Some(&decimal(d.impuesto.into(), 100, 2)),
    );
    if propina > 0 {
        campo(
            &mut totales,
            "Propina",
            Some(&decimal(propina.into(), 100, 2)),
        );
    }
    let total = decimal(d.total.into(), 100, 2);
    let archivo = if compra && opciones.documentos && detalle.xml_compra {
        format!(
            r#"<a class="btn btn-sm btn-outline-primary mt-2" href="/compras/documentos/{}/xml">Descargar XML</a>"#,
            d.id
        )
    } else {
        String::new()
    };
    let mut sri = String::new();
    if !compra && detalle.clave_acceso.is_some() {
        let (etiqueta, clase) =
            super::sri::etiqueta(detalle.estado_sri.as_deref().unwrap_or("PENDIENTE"));
        write!(sri,r#"<div class="d-flex flex-wrap align-items-center gap-2 my-2"><span class="badge {clase}">SRI · {}</span>"#,e(etiqueta)).unwrap();
        if opciones.documentos {
            let id = d.id;
            if super::sri::estados(db, ambito.empresa, &[id])?
                .get(&id)
                .is_some_and(|(estado, tiene_xml)| estado == "AUTORIZADO" && *tiene_xml)
            {
                write!(sri,r#"<a class="btn btn-sm btn-outline-primary" href="/ventas/documentos/{id}/sri/xml">Descargar XML</a>
                    <a class="btn btn-sm btn-outline-primary" href="/ventas/documentos/{id}/sri/pdf">Descargar PDF</a>"#).unwrap();
                if opciones.guia_venta && !d.anulado {
                    write!(sri,r#"<a class="btn btn-sm btn-outline-primary" href="/ventas/documentos/{id}/guia-remision"><i class="bi bi-truck"></i> Guía de remisión</a>"#).unwrap();
                }
            }
            write!(sri,r#"<a class="btn btn-sm btn-outline-secondary" href="/ventas/documentos/{id}/sri">Ver log</a>"#).unwrap();
        }
        sri.push_str("</div>");
    }
    let respaldo = opciones
        .respaldo
        .map_or_else(String::new, |mime| vista_respaldo(d.id, mime));
    let mut cotejo = String::new();
    super::vista::cotejo_detalle(&mut cotejo, detalle);
    let volver = e(opciones.volver);
    Ok(format!(
        r#"<div class="app-content py-3"><div class="container-fluid">
        <h1 class="visually-hidden">{tipo} {numero}</h1><article class="archivo-documentos__hoja visor-factura" data-bs-theme="light" data-ajax-form>
        <header class="visor-factura__encabezado"><div><div class="visor-factura__emisor">{logo}<h3>{nombre_emisor}</h3></div><dl class="visor-factura__ficha mt-2">{ficha}</dl></div>
        <div><span class="visor-factura__tipo">{tipo}</span><p class="visor-factura__numero">{numero}</p><dl class="visor-factura__ficha">{emision}</dl></div></header>
        <div class="visor-factura__datos"><section><h3>{comprador}</h3><p class="fw-semibold mb-1">{nombre_cliente}</p>{cliente}</section>
        <section><h3>Datos del comprobante</h3><dl class="visor-factura__ficha">{comprobante}</dl>{archivo}{sri}</section></div>
        <div class="table-responsive visor-factura__detalle"><table class="table align-middle mb-0"><caption class="visually-hidden">Productos y servicios facturados</caption>
        <thead><tr><th>Código</th><th>Descripción</th><th class="text-end">Cantidad</th><th class="text-end">Precio unitario</th><th class="text-end">Total</th></tr></thead><tbody>{lineas}</tbody></table></div>
        <footer class="visor-factura__pie">{adicional}<dl class="visor-factura__totales">{totales}<div class="visor-factura__gran-total"><dt>Total</dt><dd>USD {total}</dd></div></dl></footer>
        {cotejo}{respaldo}</article>
        <div class="d-flex justify-content-center mt-3"><a href="{volver}" class="btn btn-outline-secondary">Cerrar</a></div></div></div>"#
    ))
}

fn vista_respaldo(id: u64, mime: &str) -> String {
    let ruta = format!("/compras/documentos/{id}/respaldo/archivo");
    let vista = if mime == "application/pdf" {
        format!(
            r#"<iframe class="visor-factura__pdf" src="{ruta}" title="PDF de respaldo de la compra" loading="lazy"></iframe>"#
        )
    } else {
        format!(
            r#"<img class="img-fluid d-block mx-auto" src="{ruta}" alt="Archivo de respaldo de la compra" loading="lazy">"#
        )
    };
    format!(
        r#"<section class="visor-factura__respaldo"><div class="d-flex flex-wrap align-items-center justify-content-between gap-2 mb-3">
        <h3 class="h6 mb-0">Archivo de respaldo</h3><a class="btn btn-sm btn-outline-primary" href="{ruta}?descargar=1">Descargar archivo</a></div>{vista}</section>"#
    )
}

fn emisor_xml(xml: &str) -> Option<Value> {
    let raiz = super::xml::leer(xml).ok()?;
    let comprobante;
    let factura = if raiz.nombre() == "autorizacion" {
        comprobante = super::xml::leer(raiz.valor("comprobante")).ok()?;
        &comprobante
    } else {
        &raiz
    };
    if factura.nombre() != "factura" {
        return None;
    }
    let datos = factura.hijo("infoTributaria")?;
    let sucursal = factura
        .hijo("infoFactura")
        .map_or("", |info| info.valor("dirEstablecimiento"));
    Some(serde_json::json!({
        "razon_social": datos.valor("razonSocial"),
        "ruc": datos.valor("ruc"),
        "direccion": datos.valor("dirMatriz"),
        "sucursal": sucursal,
    }))
}

fn campo(html: &mut String, etiqueta: &str, valor: Option<&str>) {
    if let Some(valor) = valor.filter(|s| !s.is_empty()) {
        write!(
            html,
            "<div><dt>{}</dt><dd>{}</dd></div>",
            e(etiqueta),
            e(valor)
        )
        .unwrap();
    }
}

fn texto(valor: &Value) -> Option<String> {
    match valor {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn decimal(importe: u128, escala: u128, precision: usize) -> String {
    format!("{}.{:0precision$}", importe / escala, importe % escala)
}
