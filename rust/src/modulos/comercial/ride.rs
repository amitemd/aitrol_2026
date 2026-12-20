use super::xml::{self, Nodo};

pub(super) fn generar(xml: &str) -> Option<Vec<u8>> {
    let autorizacion = xml::leer(xml).ok()?;
    let comprobante = xml::leer(autorizacion.valor("comprobante")).ok()?;
    let (titulo, info) = match comprobante.nombre() {
        "factura" => ("Factura electrónica", "infoFactura"),
        "liquidacionCompra" => ("Liquidación de compra electrónica", "infoLiquidacionCompra"),
        "notaCredito" => ("Nota de crédito electrónica", "infoNotaCredito"),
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
        ],
    );
    lineas.push(String::new());
    if comprobante.nombre()=="notaDebito" {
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
    Some(crate::modulos::inventarios::guia_pdf::documento(
        titulo,
        &lineas,
        Some(clave),
    ))
}

fn agregar(lineas: &mut Vec<String>, nodo: &Nodo<'_>, campos: &[(&str, &str)]) {
    for (campo, etiqueta) in campos {
        let valor = nodo.valor(campo);
        if !valor.is_empty() {
            lineas.push(format!("{etiqueta} {valor}"));
        }
    }
}
