use std::{collections::BTreeMap, fmt::Write};

use serde_json::Value;

use crate::{
    modulos::configuracion::administracion::Error,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar,
};

use super::{compra::numero, xml_compra::decimal};

pub(super) const VERSION: &str = "2.1.0";
type Partida = (String, u64, u64, u64, u64, u64);

pub(super) fn generar(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
    fecha: &str,
    clave: &str,
    fiscal: &Value,
) -> Result<String, Error> {
    let (subtotal, iva, propina, total): (u64, u64, u64, u64) = db.exec_first(
        "SELECT subtotal,impuesto,propina,total FROM com_documentos WHERE id_empresa=? AND id=?", (empresa,id),
    )?.ok_or(Error::Base)?;
    let partidas: Vec<Partida> = db.exec(
        "SELECT descripcion,cantidad,precio,tasa,subtotal,impuesto FROM com_lineas
         WHERE id_empresa=? AND id_documento=? ORDER BY id",
        (empresa, id),
    )?;
    construir(
        fecha,
        clave,
        fiscal,
        (subtotal, iva, propina, total),
        &partidas,
    )
}

pub(super) fn construir(
    fecha: &str,
    clave: &str,
    fiscal: &Value,
    (subtotal, iva, propina, total): (u64, u64, u64, u64),
    partidas: &[Partida],
) -> Result<String, Error> {
    let incompleta = || {
        Error::Campo(
            "xml",
            "La factura no conserva todos los datos fiscales necesarios para emitir el XML.",
        )
    };
    let [emisor, cliente] = [&fiscal["emisor"], &fiscal["cliente"]];
    let texto = |valor: &Value| valor.as_str().unwrap_or("").to_owned();
    let ruc = texto(&emisor["ruc"]);
    let razon = texto(&emisor["razon_social"]);
    let matriz = texto(&emisor["direccion"]);
    let comprador = texto(&cliente["nombre"]);
    let identificacion = texto(&cliente["identificacion"]);
    let tipo_identificacion = texto(&cliente["tipo_sri"]);
    let pago = texto(&fiscal["forma_pago"]);
    if !aitrol::fiscal::fecha_iso_valida(fecha)
        || aitrol::fiscal::numero_de_compra(clave).is_none()
        || clave.get(10..23) != Some(ruc.as_str())
        || fiscal["tipo_emision"] != "1"
        || [
            &razon,
            &matriz,
            &comprador,
            &identificacion,
            &tipo_identificacion,
            &pago,
        ]
        .iter()
        .any(|valor| valor.trim().is_empty())
        || partidas.is_empty()
        || partidas.iter().map(|fila| fila.4).sum::<u64>() != subtotal
        || partidas.iter().map(|fila| fila.5).sum::<u64>() != iva
        || subtotal + iva + propina != total
    {
        return Err(incompleta());
    }
    let fiscal_lineas = fiscal["lineas"]
        .as_array()
        .filter(|lineas| lineas.len() == partidas.len())
        .ok_or_else(incompleta)?;
    let mut detalles = String::from("<detalles>");
    let mut impuestos = BTreeMap::<u64, (u64, u64)>::new();
    let mut descuentos = 0_u64;
    for ((descripcion, cantidad, precio, tasa, base, impuesto), datos) in
        partidas.iter().zip(fiscal_lineas)
    {
        let codigo = numero(datos.get("iva_codigo"), 0)
            .filter(|codigo| *codigo <= 9999)
            .ok_or_else(incompleta)?;
        let descuento = numero(datos.get("descuento"), 2).ok_or_else(incompleta)?;
        let producto = datos["codigo_producto"]
            .as_str()
            .filter(|codigo| !codigo.trim().is_empty())
            .unwrap_or("SERVICIO");
        if producto.chars().count() > 25 {
            return Err(Error::Campo(
                "xml",
                "El código principal de un producto supera los 25 caracteres admitidos por el SRI.",
            ));
        }
        descuentos += descuento;
        let acumulado = impuestos.entry(codigo).or_default();
        acumulado.0 += base;
        acumulado.1 += impuesto;
        detalles.push_str("<detalle>");
        campos(
            &mut detalles,
            &[
                ("codigoPrincipal", producto),
                ("descripcion", descripcion),
                ("cantidad", &decimal(*cantidad, 3)),
                ("precioUnitario", &decimal(*precio, 4)),
                ("descuento", &decimal(descuento, 2)),
                ("precioTotalSinImpuesto", &decimal(*base, 2)),
            ],
        );
        detalles.push_str("<impuestos><impuesto>");
        campos(
            &mut detalles,
            &[
                ("codigo", "2"),
                ("codigoPorcentaje", &codigo.to_string()),
                ("tarifa", &decimal(*tasa, 2)),
                ("baseImponible", &decimal(*base, 2)),
                ("valor", &decimal(*impuesto, 2)),
            ],
        );
        detalles.push_str("</impuesto></impuestos></detalle>");
    }
    detalles.push_str("</detalles>");
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><factura xmlns:ds="http://www.w3.org/2000/09/xmldsig#" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="factura_V{VERSION}.xsd" id="comprobante" version="{VERSION}"><infoTributaria>"#,
    );
    campos(
        &mut xml,
        &[
            ("ambiente", &clave[23..24]),
            ("tipoEmision", "1"),
            ("razonSocial", &razon),
            ("nombreComercial", &texto(&emisor["nombre_comercial"])),
            ("ruc", &ruc),
            ("claveAcceso", clave),
            ("codDoc", "01"),
            ("estab", &clave[24..27]),
            ("ptoEmi", &clave[27..30]),
            ("secuencial", &clave[30..39]),
            ("dirMatriz", &matriz),
        ],
    );
    xml.push_str("</infoTributaria><infoFactura>");
    campos(
        &mut xml,
        &[
            (
                "fechaEmision",
                &format!("{}/{}/{}", &fecha[8..10], &fecha[5..7], &fecha[..4]),
            ),
            ("dirEstablecimiento", &texto(&emisor["direccion_sucursal"])),
            (
                "contribuyenteEspecial",
                &texto(&emisor["contribuyente_especial"]),
            ),
            (
                "obligadoContabilidad",
                &texto(&emisor["obligado_contabilidad"]),
            ),
            ("tipoIdentificacionComprador", &tipo_identificacion),
            ("razonSocialComprador", &comprador),
            ("identificacionComprador", &identificacion),
            ("direccionComprador", &texto(&cliente["direccion"])),
            ("totalSinImpuestos", &decimal(subtotal, 2)),
            ("totalDescuento", &decimal(descuentos, 2)),
        ],
    );
    xml.push_str("<totalConImpuestos>");
    for (codigo, (base, valor)) in impuestos {
        xml.push_str("<totalImpuesto>");
        campos(
            &mut xml,
            &[
                ("codigo", "2"),
                ("codigoPorcentaje", &codigo.to_string()),
                ("baseImponible", &decimal(base, 2)),
                ("valor", &decimal(valor, 2)),
            ],
        );
        xml.push_str("</totalImpuesto>");
    }
    xml.push_str("</totalConImpuestos>");
    campos(
        &mut xml,
        &[
            ("propina", &decimal(propina, 2)),
            ("importeTotal", &decimal(total, 2)),
            ("moneda", "DOLAR"),
        ],
    );
    xml.push_str("<pagos>");
    if let Some(pagos)=fiscal.get("pagos_fiscales"){
        let pagos=pagos.as_array().filter(|v|(1..=8).contains(&v.len())).ok_or_else(incompleta)?;
        let mut suma=0_u64;
        let mut formas=std::collections::BTreeSet::new();
        for item in pagos{
            let codigo=item["forma_pago"].as_str().filter(|c|super::compra::PAGOS.iter().any(|(k,_)|k==c)&&formas.insert(*c)).ok_or_else(incompleta)?;
            let monto=item["total_centavos"].as_u64().filter(|v|*v>0).ok_or_else(incompleta)?;
            suma=suma.checked_add(monto).ok_or_else(incompleta)?;
            xml.push_str("<pago>");campos(&mut xml,&[("formaPago",codigo),("total",&decimal(monto,2))]);xml.push_str("</pago>");
        }
        if suma!=total||pagos[0]["forma_pago"].as_str()!=Some(pago.as_str())||numero(fiscal.get("plazo_dias"),0).is_some_and(|n|n>0){return Err(incompleta());}
    }else{
        xml.push_str("<pago>");
        campos(&mut xml,&[("formaPago",&pago),("total",&decimal(total,2))]);
        if let Some(plazo)=numero(fiscal.get("plazo_dias"),0).filter(|plazo|*plazo>0){
            campos(&mut xml,&[("plazo",&plazo.to_string()),("unidadTiempo","dias")]);
        }
        xml.push_str("</pago>");
    }
    xml.push_str("</pagos></infoFactura>");
    xml.push_str(&detalles);
    if let Some(adicionales) = fiscal["informacion_adicional"]
        .as_array()
        .filter(|items| !items.is_empty())
    {
        xml.push_str("<infoAdicional>");
        for campo in adicionales {
            if let (Some(nombre), Some(valor)) = (campo["nombre"].as_str(), campo["valor"].as_str())
            {
                write!(
                    xml,
                    r#"<campoAdicional nombre="{}">{}</campoAdicional>"#,
                    escapar(nombre),
                    escapar(valor)
                )
                .unwrap();
            }
        }
        xml.push_str("</infoAdicional>");
    }
    xml.push_str("</factura>");
    Ok(xml)
}

pub(super) fn campos(xml: &mut String, campos: &[(&str, &str)]) {
    for (nombre, valor) in campos.iter().filter(|(_, valor)| !valor.trim().is_empty()) {
        write!(xml, "<{nombre}>{}</{nombre}>", escapar(valor)).unwrap();
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    #[test]
    fn factura_incluye_impuestos_pagos_identidad_y_escapa_texto() {
        let clave = "1501202601179204950400110010020000000771234567817";
        let fiscal = json!({
            "tipo_emision":"1","emisor":{"ruc":"1792049504001","razon_social":"A & B","direccion":"Matriz"},
            "cliente":{"nombre":"Cliente","identificacion":"0912345678","tipo_sri":"05"},
            "forma_pago":"20","plazo_dias":15,"lineas":[{"iva_codigo":4,"descuento":1.25}],
            "informacion_adicional":[{"nombre":"Orden","valor":"<OC>"}]
        });
        let partidas = [("Servicio <1>".to_owned(), 1000, 112500, 1500, 1000, 150)];
        let xml = construir(
            "2026-01-15",
            clave,
            &fiscal,
            (1000, 150, 10, 1160),
            &partidas,
        )
        .unwrap();
        let leido = super::super::xml::leer(&xml).unwrap();
        assert_eq!(
            leido.hijo("infoTributaria").unwrap().valor("razonSocial"),
            "A & B"
        );
        let info = leido.hijo("infoFactura").unwrap();
        assert_eq!(
            (info.valor("importeTotal"), info.valor("totalDescuento")),
            ("11.60", "1.25")
        );
        assert!(
            xml.contains("<codigoPorcentaje>4</codigoPorcentaje>")
                && xml.contains("<plazo>15</plazo>")
        );
        assert!(xml.contains("&lt;OC&gt;"));
        assert!(
            construir(
                "2026-01-15",
                clave,
                &fiscal,
                (1000, 150, 10, 1150),
                &partidas
            )
            .is_err()
        );
    }
}
