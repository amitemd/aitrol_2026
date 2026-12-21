use std::fmt::Write;

use axum::http::StatusCode;

use super::{Error, Sesion, TIPOS, Tipo, e, sri, xml};

pub(super) struct Consulta<'a> {
    clave: &'a str,
    tipo: Tipo,
    vigencia: Option<sri::Vigencia>,
    respuesta_vigencia: Option<sri::Intercambio>,
    autorizacion: Option<sri::Resultado>,
}

fn tipo_clave(clave: &str) -> Result<Tipo, Error> {
    let invalida = || {
        Error::Campo(
            "clave_acceso",
            "Ingresa una clave de acceso SRI válida de 49 dígitos.",
        )
    };
    let clave = aitrol::fiscal::clave_de_acceso(clave).ok_or_else(invalida)?;
    if !matches!(clave.as_bytes()[23], b'1' | b'2')
        || aitrol::fiscal::verificador(&clave[..48]) != Some(clave.as_bytes()[48] - b'0')
    {
        return Err(invalida());
    }
    let fecha = format!("{}-{}-{}", &clave[4..8], &clave[2..4], &clave[..2]);
    if !aitrol::fiscal::fecha_iso_valida(&fecha) {
        return Err(invalida());
    }
    TIPOS
        .into_iter()
        .find(|tipo| tipo.codigo == &clave[8..10])
        .ok_or(Error::Campo(
            "clave_acceso",
            "La clave corresponde a un tipo de comprobante que Aitrol todavía no consulta.",
        ))
}

pub(super) fn verificar<'a>(sesion: &Sesion, clave: &'a str, _configuracion: &crate::nativo::Estado) -> Result<Consulta<'a>, Error> {
    let tipo = tipo_clave(clave)?;
    if !TIPOS.iter().any(|opcion| opcion.codigo == tipo.codigo && sesion.cuenta.permiso(opcion.permiso, "leer")) {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    let (vigencia, respuesta_vigencia) = sri::consultar_vigencia(clave, #[cfg(test)] _configuracion.sri_simulado.as_deref());
    let autorizacion = vigencia
        .as_ref()
        .is_none_or(|vigencia| matches!(vigencia.estado, "AUTORIZADO" | "PENDIENTE_ANULAR"))
        .then(|| sri::consultar(clave, tipo.xml, #[cfg(test)] _configuracion.sri_simulado.as_deref()));
    Ok(Consulta {
        clave,
        tipo,
        vigencia,
        respuesta_vigencia: Some(respuesta_vigencia),
        autorizacion,
    })
}

pub(super) fn formulario(
    html: &mut String,
    ruta: &str,
    clave: &str,
    consulta: Option<&Consulta<'_>>,
    tiene_acciones: bool,
) {
    let clave_comprobante = clave;
    let clave = consulta.map_or(clave, |consulta| consulta.clave);
    write!(html, r##"<section class="card mt-3" id="consulta-clave"><h2 class="card-header h6">Consultar por clave de acceso</h2>
        <div class="card-body"><p class="small text-body-secondary mb-2">La verificación consulta el estado de una clave. Envía el XML desde las acciones del comprobante.</p>
        <form method="post" action="{ruta}#consulta-clave" class="row g-2 align-items-end">
        <div class="col-lg-8"><label for="sri-clave-consulta" class="form-label">Clave de acceso SRI</label>
        <input id="sri-clave-consulta" name="clave_acceso" class="form-control" inputmode="numeric" autocomplete="off"
            maxlength="49" minlength="49" required pattern="[0-9]{{49}}" value="{}"></div>
        <div class="col-auto"><button type="submit" class="btn btn-outline-primary"><i class="bi bi-search me-1" aria-hidden="true"></i>Verificar clave</button></div>
        </form>"##, e(clave)).unwrap();
    if let Some(consulta) = consulta {
        resultado(html, consulta, tiene_acciones && consulta.clave == clave_comprobante);
    }
    html.push_str("</div></section>");
}

fn resultado(html: &mut String, consulta: &Consulta<'_>, tiene_acciones: bool) {
    let clave = consulta.clave;
    let estado = consulta
        .vigencia
        .as_ref()
        .map(|vigencia| vigencia.estado)
        .or_else(|| {
            consulta
                .autorizacion
                .as_ref()
                .map(|autorizacion| autorizacion.estado)
        })
        .unwrap_or("ERROR");
    let (mut etiqueta, clase) = sri::etiqueta(estado);
    if consulta.vigencia.is_none() && estado == "AUTORIZADO" {
        etiqueta = "Autorización registrada · vigencia pendiente de confirmar";
    } else if estado == "SIN_RESPUESTA" {
        etiqueta = "Sin resultado de autorización";
    }
    write!(html, r#"<div class="border rounded p-3 mt-3">
        <div class="d-flex align-items-center flex-wrap gap-2 mb-2"><h3 class="h6 mb-0">Resultado de la consulta</h3>
        <span class="badge {clase}">{}</span></div><dl class="row mb-0">"#, e(etiqueta)).unwrap();
    let numero = format!("{}-{}-{}", &clave[24..27], &clave[27..30], &clave[30..39]);
    let fecha = format!("{}/{}/{}", &clave[..2], &clave[2..4], &clave[4..8]);
    let ambiente = if clave.as_bytes()[23] == b'1' {
        "Pruebas"
    } else {
        "Producción"
    };
    for (campo, valor) in [
        ("Tipo", consulta.tipo.titulo),
        ("Número", numero.as_str()),
        ("RUC del emisor", &clave[10..23]),
        ("Fecha de emisión", fecha.as_str()),
        ("Ambiente", ambiente),
    ] {
        dato(html, campo, valor);
    }
    let respuesta = consulta
        .autorizacion
        .as_ref()
        .and_then(|resultado| resultado.xml.as_deref())
        .and_then(|xml| xml::leer(xml).ok());
    let fecha = consulta
        .vigencia
        .as_ref()
        .map(|vigencia| vigencia.fecha.as_str())
        .filter(|fecha| !fecha.is_empty())
        .or_else(|| {
            respuesta
                .as_ref()
                .map(|nodo| nodo.valor("fechaAutorizacion"))
        });
    dato(html, "Fecha de autorización", fecha.unwrap_or(""));
    html.push_str("</dl>");
    if let Some(codigo) = consulta.respuesta_vigencia.as_ref().and_then(sri::Intercambio::codigo_redireccion) {
        write!(html, r#"<p class="small text-body-secondary mb-2">La consulta de vigencia devolvió una redirección HTTP {codigo}. Aitrol consultó la autorización en el servicio oficial de {ambiente}.</p>"#).unwrap();
    }
    if let Some(estructura) = respuesta
        .as_ref()
        .and_then(|nodo| xml::leer(nodo.valor("comprobante")).ok())
    {
        cabecera_y_detalle(html, &estructura);
    } else if let Some(resultado) = &consulta.autorizacion {
        if estado == "AUTORIZADO" {
            html.push_str(r#"<p class="mb-0 text-body-secondary">El SRI confirmó la autorización. La cabecera y el detalle requieren el XML autorizado.</p>"#);
        }
        for mensaje in &resultado.mensajes {
            write!(
                html,
                r#"<p class="mb-0 text-body-secondary">{}</p>"#,
                e(mensaje)
            )
            .unwrap();
        }
    }
    if estado == "SIN_RESPUESTA" && tiene_acciones {
        html.push_str(r##"<p class="small mb-2">Si el XML está pendiente de envío, abre las <a href="#acciones-sri">acciones del comprobante</a>. Si el historial ya muestra recepción confirmada, vuelve a consultar la autorización más tarde.</p>"##);
    }
    let original = sri::texto_original(
        consulta.respuesta_vigencia.iter().chain(
            consulta
                .autorizacion
                .iter()
                .flat_map(|resultado| &resultado.intercambios),
        ),
    );
    if !original.is_empty() {
        write!(
            html,
            r#"<details class="mt-2"><summary>Ver respuesta original del SRI</summary><pre class="small border rounded p-2 mt-2 overflow-auto">{}</pre></details>"#,
            e(&original),
        )
        .unwrap();
    }
    html.push_str("</div>");
}

fn dato(html: &mut String, etiqueta: &str, valor: &str) {
    if !valor.is_empty() {
        write!(
            html,
            r#"<dt class="col-md-4">{}</dt><dd class="col-md-8 text-break">{}</dd>"#,
            e(etiqueta),
            e(valor)
        )
        .unwrap();
    }
}

fn cabecera_y_detalle(html: &mut String, raiz: &xml::Nodo<'_>) {
    html.push_str(r#"<h4 class="h6 mt-3">Cabecera del comprobante</h4><dl class="row mb-0">"#);
    if let Some(emisor) = raiz.hijo("infoTributaria") {
        dato(html, "Emisor", emisor.valor("razonSocial"));
        dato(html, "Nombre comercial", emisor.valor("nombreComercial"));
        dato(html, "Dirección matriz", emisor.valor("dirMatriz"));
    }
    let grupo = match raiz.nombre() {
        "factura" => "infoFactura",
        "liquidacionCompra" => "infoLiquidacionCompra",
        "notaCredito" => "infoNotaCredito",
        "notaDebito" => "infoNotaDebito",
        "comprobanteRetencion" => "infoCompRetencion",
        "guiaRemision" => "infoGuiaRemision",
        _ => "",
    };
    let cabecera = raiz.hijo(grupo);
    if let Some(cabecera) = cabecera {
        for (campo, etiqueta) in [
            ("razonSocialComprador", "Comprador"),
            ("identificacionComprador", "Identificación del comprador"),
            ("razonSocialProveedor", "Proveedor"),
            ("identificacionProveedor", "Identificación del proveedor"),
            ("razonSocialSujetoRetenido", "Sujeto retenido"),
            (
                "identificacionSujetoRetenido",
                "Identificación del sujeto retenido",
            ),
            ("periodoFiscal", "Período fiscal"),
            ("numDocModificado", "Comprobante modificado"),
            ("razonSocialTransportista", "Transportista"),
            ("placa", "Placa"),
            ("fechaIniTransporte", "Inicio de transporte"),
            ("fechaFinTransporte", "Fin de transporte"),
            ("totalSinImpuestos", "Subtotal sin impuestos"),
            ("importeTotal", "Total"),
            ("valorTotal", "Total"),
            ("valorModificacion", "Valor de modificación"),
            ("moneda", "Moneda"),
        ] {
            dato(html, etiqueta, cabecera.valor(campo));
        }
    }
    html.push_str("</dl>");
    let productos = [
        ("descripcion", "Descripción"),
        ("cantidad", "Cantidad"),
        ("precioUnitario", "Precio unitario"),
        ("descuento", "Descuento"),
        ("precioTotalSinImpuesto", "Subtotal"),
    ];
    if let Some(detalles) = raiz.hijo("detalles") {
        tabla(html, "Detalle", &detalles.hijos, &productos);
    }
    if let Some(impuestos) = cabecera.and_then(|nodo| {
        nodo.hijo("totalConImpuestos")
            .or_else(|| nodo.hijo("impuestos"))
    }) {
        tabla(
            html,
            "Impuestos",
            &impuestos.hijos,
            &[
                ("codigo", "Impuesto"),
                ("codigoPorcentaje", "Código de tarifa"),
                ("baseImponible", "Base imponible"),
                ("valor", "Valor"),
            ],
        );
    }
    if let Some(motivos) = raiz.hijo("motivos") {
        tabla(
            html,
            "Motivos",
            &motivos.hijos,
            &[("razon", "Motivo"), ("valor", "Valor")],
        );
    }
    if let Some(documentos) = raiz.hijo("docsSustento") {
        for documento in &documentos.hijos {
            if let Some(retenciones) = documento.hijo("retenciones") {
                let titulo = format!("Retenciones de {}", documento.valor("numDocSustento"));
                tabla(
                    html,
                    &titulo,
                    &retenciones.hijos,
                    &[
                        ("codigoRetencion", "Código"),
                        ("baseImponible", "Base"),
                        ("porcentajeRetener", "Porcentaje"),
                        ("valorRetenido", "Valor retenido"),
                    ],
                );
            }
        }
    }
    if let Some(destinatarios) = raiz.hijo("destinatarios") {
        for destinatario in &destinatarios.hijos {
            if let Some(detalles) = destinatario.hijo("detalles") {
                let titulo = format!(
                    "Destinatario · {}",
                    destinatario.valor("razonSocialDestinatario")
                );
                tabla(
                    html,
                    &titulo,
                    &detalles.hijos,
                    &[("descripcion", "Descripción"), ("cantidad", "Cantidad")],
                );
            }
        }
    }
}

fn tabla(html: &mut String, titulo: &str, filas: &[xml::Nodo<'_>], columnas: &[(&str, &str)]) {
    if filas.is_empty() {
        return;
    }
    write!(html, r#"<h4 class="h6 mt-3">{}</h4><div class="table-responsive"><table class="table table-sm align-middle mb-0"><thead><tr>"#, e(titulo)).unwrap();
    for (_, etiqueta) in columnas {
        write!(html, r#"<th scope="col">{}</th>"#, e(etiqueta)).unwrap();
    }
    html.push_str("</tr></thead><tbody>");
    for fila in filas {
        html.push_str("<tr>");
        for (campo, _) in columnas {
            write!(html, "<td>{}</td>", e(fila.valor(campo))).unwrap();
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table></div>");
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn consulta_valida_digito_verificador_y_muestra_el_xml_autorizado() {
        let clave = "1501202601179204950400110010020000000771234567819";
        let tipo = tipo_clave(clave).unwrap();
        assert!(tipo_clave("1501202601179204950400110010020000000771234567818").is_err());
        let documento = "<factura><infoTributaria><razonSocial>A &amp; B</razonSocial></infoTributaria><infoFactura><importeTotal>11.50</importeTotal></infoFactura><detalles><detalle><descripcion>Servicio &lt;prueba&gt;</descripcion><cantidad>1</cantidad></detalle></detalles></factura>";
        let autorizacion = sri::Resultado {
            estado: "AUTORIZADO",
            mensajes: Vec::new(),
            xml: Some(format!(
                "<autorizacion><comprobante><![CDATA[{documento}]]></comprobante></autorizacion>"
            )),
            intercambios: Vec::new(),
        };
        let mut html = String::new();
        resultado(
            &mut html,
            &Consulta {
                clave,
                tipo,
                vigencia: None,
                respuesta_vigencia: None,
                autorizacion: Some(autorizacion),
            },
            false,
        );
        assert!(html.contains("Autorización registrada") && html.contains("001-002-000000077"));
        assert!(
            html.contains("A &amp; B")
                && html.contains("11.50")
                && html.contains("Servicio &lt;prueba&gt;")
        );
    }

    #[test]
    fn redireccion_en_produccion_muestra_la_consulta_alternativa_y_las_acciones_de_su_factura() {
        let clave = aitrol::fiscal::identidad(aitrol::fiscal::DatosEmision {
            fecha: "2026-01-15", tipo: aitrol::fiscal::TipoDocumento::Factura,
            ruc: "1792049504001", ambiente: 2, establecimiento: "001", punto_emision: "002",
            secuencial: 77, codigo_numerico: 12345678,
        }).unwrap().clave_acceso;
        let consulta = Consulta {
            clave: &clave,
            tipo: tipo_clave(&clave).unwrap(),
            vigencia: None,
            respuesta_vigencia: sri::Intercambio::desde_json(&serde_json::json!({
                "servicio": "ConsultaComprobante", "ambiente": "Producción",
                "url": "https://cel.sri.gob.ec/comprobantes-electronicos-ws/ConsultaComprobante",
                "http": 302, "cuerpo": "<html>Found</html>"
            })),
            autorizacion: Some(sri::Resultado::nuevo("SIN_RESPUESTA", "numeroComprobantes=0")),
        };
        for (clave_ficha, tiene_acciones, muestra_enlace) in [
            (clave.as_str(), true, true),
            (clave.as_str(), false, false),
            ("otra clave", true, false),
        ] {
            let mut html = String::new();
            formulario(&mut html, "/comprobante", clave_ficha, Some(&consulta), tiene_acciones);
            assert!(html.contains("redirección HTTP 302") && html.contains("servicio oficial de Producción"));
            assert!(html.contains("Sin resultado de autorización") && html.contains("numeroComprobantes=0"));
            assert!(html.contains("&lt;html&gt;Found&lt;/html&gt;"));
            assert_eq!(html.contains(r##"href="#acciones-sri""##), muestra_enlace);
        }
    }
}
