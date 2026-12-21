use super::xml::{self, Nodo};

pub(super) fn generar(xml: &str) -> Option<Vec<u8>> {
    let autorizacion = xml::leer(xml).ok()?;
    let comprobante = xml::leer(autorizacion.valor("comprobante")).ok()?;
    let (titulo, info) = match comprobante.nombre() {
        "factura" => ("Factura electrónica", "infoFactura"),
        "liquidacionCompra" => ("Liquidación de compra electrónica", "infoLiquidacionCompra"),
        "notaCredito" => ("Nota de crédito electrónica", "infoNotaCredito"),
        "comprobanteRetencion" => ("Comprobante de retención electrónico", "infoCompRetencion"),
        "notaDebito" => ("Nota de débito electrónica", "infoNotaDebito"),
        _ => return None,
    };
    let emisor = comprobante.hijo("infoTributaria")?;
    let datos = comprobante.hijo(info)?;
    let clave = aitrol::fiscal::clave_de_acceso(emisor.valor("claveAcceso"))?;
    if autorizacion.valor("estado") != "AUTORIZADO"
        || autorizacion.valor("numeroAutorizacion") != clave
        || autorizacion.valor("fechaAutorizacion").is_empty()
        || emisor.valor("ambiente") != &clave[23..24]
    {
        return None;
    }
    let numero = [&clave[24..27], &clave[27..30], &clave[30..39]].join("-");
    let ambiente = if &clave[23..24] == "2" {
        "Producción"
    } else {
        "Pruebas"
    };
    let mut lineas = vec![
        format!("RIDE · {numero} · AUTORIZADO"),
        format!("Ambiente {ambiente} | Emisión normal"),
        format!("Autorización {clave}"),
        format!(
            "Fecha de autorización {}",
            autorizacion.valor("fechaAutorizacion")
        ),
        format!("Clave de acceso {clave}"),
    ];
    agregar(
        &mut lineas,
        emisor,
        &[
            ("razonSocial", "Razón social"),
            ("nombreComercial", "Nombre comercial"),
            ("ruc", "RUC"),
            ("dirMatriz", "Dirección matriz"),
        ],
    );
    agregar(
        &mut lineas,
        datos,
        &[
            ("dirEstablecimiento", "Establecimiento"),
            ("obligadoContabilidad", "Obligado a llevar contabilidad"),
            ("contribuyenteEspecial", "Contribuyente especial"),
            ("fechaEmision", "Fecha de emisión"),
            ("razonSocialComprador", "Cliente"),
            ("identificacionComprador", "Identificación"),
            ("direccionComprador", "Dirección"),
            ("razonSocialProveedor", "Proveedor"),
            ("identificacionProveedor", "Identificación del proveedor"),
            ("direccionProveedor", "Dirección del proveedor"),
            ("numDocModificado", "Factura sustento"),
            ("fechaEmisionDocSustento", "Fecha del sustento"),
            ("motivo", "Motivo"),
            ("razonSocialSujetoRetenido", "Sujeto retenido"),
            ("identificacionSujetoRetenido", "Identificación del sujeto retenido"),
            ("periodoFiscal", "Período fiscal"),
        ],
    );
    lineas.push(String::new());
    if comprobante.nombre()=="comprobanteRetencion" {
        lineas.push("RETENCIONES · Impuesto | Código | Base | % | Valor retenido".into());
        let mut total=0u64;
        if let Some(documentos)=comprobante.hijo("docsSustento") {
            for documento in &documentos.hijos {
                agregar(&mut lineas,documento,&[("numDocSustento","Documento sustento"),("fechaEmisionDocSustento","Fecha del sustento"),("numAutDocSustento","Autorización del sustento")]);
                for retencion in &documento.hijo("retenciones")?.hijos {
                    total=total.checked_add(linea_retencion(&mut lineas,retencion)?)?;
                }
            }
        } else {
            for retencion in &comprobante.hijo("impuestos")?.hijos {
                agregar(&mut lineas,retencion,&[("numDocSustento","Documento sustento"),("fechaEmisionDocSustento","Fecha del sustento")]);
                total=total.checked_add(linea_retencion(&mut lineas,retencion)?)?;
            }
        }
        lineas.push(format!("Total retenido USD {}.{:02}",total/100,total%100));
    } else if comprobante.nombre()=="notaDebito" {
        lineas.push("MOTIVOS · Concepto | Valor".into());
        for motivo in &comprobante.hijo("motivos")?.hijos {
            lineas.push(format!("{} | {}",motivo.valor("razon"),motivo.valor("valor")));
        }
    } else {
        lineas.push("DETALLE · Código | Descripción | Cantidad | Precio | Descuento | Base".into());
        for linea in &comprobante.hijo("detalles")?.hijos {
            let codigo = ["codigoPrincipal", "codigoInterno"]
                .into_iter()
                .map(|c| linea.valor(c))
                .find(|v| !v.is_empty())
                .unwrap_or("—");
            lineas.push(format!(
                "{codigo} | {} | {} | {} | {} | {}",
                linea.valor("descripcion"),
                linea.valor("cantidad"),
                linea.valor("precioUnitario"),
                linea.valor("descuento"),
                linea.valor("precioTotalSinImpuesto")
            ));
        }
    }
    lineas.push(String::new());
    agregar(
        &mut lineas,
        datos,
        &[
            ("totalSinImpuestos", "Subtotal sin impuestos"),
            ("totalDescuento", "Descuento total"),
        ],
    );
    if let Some(impuestos) = datos.hijo("totalConImpuestos").or_else(||datos.hijo("impuestos")) {
        for impuesto in &impuestos.hijos {
            lineas.push(format!(
                "Impuesto {} / tarifa {} | Base {} | Valor {}",
                impuesto.valor("codigo"),
                impuesto.valor("codigoPorcentaje"),
                impuesto.valor("baseImponible"),
                impuesto.valor("valor")
            ));
        }
    }
    agregar(
        &mut lineas,
        datos,
        &[
            ("propina", "Propina"),
            ("importeTotal", "Importe total"),
            ("valorModificacion", "Valor de la nota"),
            ("valorTotal", "Valor total de la nota"),
            ("moneda", "Moneda"),
        ],
    );
    if let Some(pagos) = datos.hijo("pagos") {
        for pago in &pagos.hijos {
            lineas.push(format!(
                "Forma de pago {} | Importe {}",
                pago.valor("formaPago"),
                pago.valor("total")
            ));
        }
    }
    if let Some(reembolsos)=comprobante.hijo("reembolsos") {
        lineas.push(String::new());
        lineas.push("COMPROBANTES ORIGINALES DEL REEMBOLSO".into());
        for c in &reembolsos.hijos {
            lineas.push(format!("RUC {} | {}-{}-{} | {}",c.valor("identificacionProveedorReembolso"),c.valor("estabDocReembolso"),
                c.valor("ptoEmiDocReembolso"),c.valor("secuencialDocReembolso"),c.valor("fechaEmisionDocReembolso")));
            lineas.push(format!("Autorización {}",c.valor("numeroautorizacionDocReemb")));
            for i in &c.hijo("detalleImpuestos")?.hijos {
                lineas.push(format!("IVA {} % | Base {} | Valor {}",i.valor("tarifa"),i.valor("baseImponibleReembolso"),i.valor("impuestoReembolso")));
            }
        }
        agregar(&mut lineas,datos,&[("totalBaseImponibleReembolso","Base reembolsada"),("totalImpuestoReembolso","IVA reembolsado"),("totalComprobantesReembolso","Total reembolsado")]);
    }
    Some(crate::modulos::inventarios::guia_pdf::documento(
        titulo,
        &lineas,
        Some(clave),
    ))
}

fn linea_retencion(lineas: &mut Vec<String>, retencion: &Nodo<'_>) -> Option<u64> {
    let valor=retencion.valor("valorRetenido");
    let total=super::compra::numero(Some(&serde_json::Value::String(valor.to_owned())),2)?;
    lineas.push(format!("{} | {} | {} | {} | {}",retencion.valor("codigo"),retencion.valor("codigoRetencion"),retencion.valor("baseImponible"),retencion.valor("porcentajeRetener"),valor));
    Some(total)
}

fn agregar(lineas: &mut Vec<String>, nodo: &Nodo<'_>, campos: &[(&str, &str)]) {
    for (campo, etiqueta) in campos {
        let valor = nodo.valor(campo);
        if !valor.is_empty() {
            lineas.push(format!("{etiqueta} {valor}"));
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn ride_retencion_versiones_uno_y_dos() {
        let clave="1501202607179001234500110010020000000050012345616";
        let retencion="<codigo>1</codigo><codigoRetencion>312</codigoRetencion><baseImponible>100.00</baseImponible><porcentajeRetener>2</porcentajeRetener><valorRetenido>2.00</valorRetenido>";
        for (version,detalle) in [
            ("1.0.0",format!("<impuestos><impuesto>{retencion}<numDocSustento>001002000000003</numDocSustento></impuesto></impuestos>")),
            ("2.0.0",format!("<docsSustento><docSustento><numDocSustento>001002000000003</numDocSustento><retenciones><retencion>{retencion}</retencion></retenciones></docSustento></docsSustento>")),
        ] {
            let xml=format!("<autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>{clave}</numeroAutorizacion><fechaAutorizacion>2026-01-15T10:00:00</fechaAutorizacion><comprobante><![CDATA[<comprobanteRetencion version='{version}'><infoTributaria><ambiente>1</ambiente><claveAcceso>{clave}</claveAcceso><ruc>1790012345001</ruc></infoTributaria><infoCompRetencion><razonSocialSujetoRetenido>Proveedor</razonSocialSujetoRetenido><periodoFiscal>01/2026</periodoFiscal></infoCompRetencion>{detalle}</comprobanteRetencion>]]></comprobante></autorizacion>");
            assert!(generar(&xml).is_some_and(|pdf|pdf.starts_with(b"%PDF")));
            assert!(generar(&xml.replace(">AUTORIZADO<",">ANULADO<")).is_none());
        }
    }
}
