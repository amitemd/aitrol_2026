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

pub(super) fn factura(
    db: &mut Conexion,
    ambito: &Ambito,
    detalle: &Detalle,
    registro: Registro,
    ver_asiento: bool,
    ver_documentos: bool,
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
    let codigos: Vec<String> = db.exec(
        "SELECT COALESCE(p.codigo,'-') FROM com_lineas l LEFT JOIN inv_productos p ON p.id = l.id_producto AND p.id_empresa = l.id_empresa
         WHERE l.id_empresa = ? AND l.id_documento = ? ORDER BY l.id", (ambito.empresa,d.id),
    )?;
    let saldo = if d.anulado || compra {
        None
    } else {
        let ajuste = super::cobro::saldos(db, ambito, &[d.id])?
            .remove(&d.id)
            .unwrap_or(0);
        Some(i128::from(d.total) + ajuste)
    };
    let emisor = &datos["emisor"];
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
    let logo = mime
        .zip(logo)
        .filter(|(mime, logo)| {
            !compra
                && matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp")
                && !logo.is_empty()
        })
        .map_or_else(String::new, |(mime, logo)| {
            format!(
                r#"<img class="visor-factura__logo" src="data:{mime};base64,{}" alt="">"#,
                e(&logo)
            )
        });
    let nombre_emisor = e(emisor["razon_social"]
        .as_str()
        .unwrap_or(nombre_predeterminado));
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
    let estado = if d.anulado { "Anulado" } else { "Vigente" };
    let mut emision = String::new();
    campo(&mut emision, "Fecha de emisión", Some(&fecha));
    campo(&mut emision, "Estado", Some(estado));
    if let Some(saldo) = saldo {
        let etiqueta = if saldo < 0 {
            "Saldo a favor"
        } else {
            "Saldo por cobrar"
        };
        campo(
            &mut emision,
            etiqueta,
            Some(&format!("USD {}", decimal(saldo.unsigned_abs(), 100, 2))),
        );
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
    campo(
        &mut comprobante,
        "Estado SRI",
        detalle.estado_sri.as_deref(),
    );
    if ver_asiento {
        campo(
            &mut comprobante,
            "Contabilidad",
            detalle
                .numero_asiento
                .map(|n| format!("Asiento N.º {n}"))
                .as_deref(),
        );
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
    for (i, l) in detalle.lineas.iter().enumerate() {
        let codigo = e(codigos.get(i).map(String::as_str).unwrap_or("-"));
        let bodega = l.bodega.as_deref().map_or_else(String::new, |b| {
            format!(
                r#"<small class="d-block text-body-secondary">Bodega: {}</small>"#,
                e(b)
            )
        });
        write!(
            lineas,
            r#"<tr><td>{codigo}</td><th scope="row">{}{bodega}</th><td class="text-end">{}</td>
            <td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,
            e(&l.descripcion),
            decimal(l.cantidad.into(), 1000, 3),
            decimal(l.precio.into(), 10000, 4),
            decimal(l.total.into(), 100, 2)
        )
        .unwrap();
    }
    let mut adicional = String::new();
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
    let archivo = if compra && ver_documentos && detalle.xml_compra {
        format!(
            r#"<a class="btn btn-sm btn-outline-primary mt-2" href="/compras/documentos/{}/xml">Descargar XML</a>"#,
            d.id
        )
    } else {
        String::new()
    };
    Ok(format!(
        r#"<div class="app-content"><div class="container-fluid"><article class="archivo-documentos__hoja visor-factura" data-bs-theme="light" data-ajax-form>
        <header class="visor-factura__encabezado"><div><div class="visor-factura__emisor">{logo}<h3>{nombre_emisor}</h3></div><dl class="visor-factura__ficha mt-2">{ficha}</dl></div>
        <div><span class="visor-factura__tipo">{tipo}</span><p class="visor-factura__numero">{numero}</p><dl class="visor-factura__ficha">{emision}</dl></div></header>
        <div class="visor-factura__datos"><section><h3>{comprador}</h3><p class="fw-semibold mb-1">{nombre_cliente}</p>{cliente}</section>
        <section><h3>Datos del comprobante</h3><dl class="visor-factura__ficha">{comprobante}</dl>{archivo}</section></div>
        <div class="table-responsive visor-factura__detalle"><table class="table align-middle mb-0"><caption class="visually-hidden">Productos y servicios facturados</caption>
        <thead><tr><th>Código</th><th>Descripción</th><th class="text-end">Cantidad</th><th class="text-end">Precio unitario</th><th class="text-end">Total</th></tr></thead><tbody>{lineas}</tbody></table></div>
        <footer class="visor-factura__pie">{adicional}<dl class="visor-factura__totales">{totales}<div class="visor-factura__gran-total"><dt>Total</dt><dd>USD {total}</dd></div></dl></footer>
        </article></div></div>"#
    ))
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
