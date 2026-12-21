use super::{
    super::{anulacion, compra, dominio::Ambito},
    *,
};
use crate::modulos::panel::infraestructura;

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/tributario/comprobantes-electronicos/{tipo}/{id}/accion/vigencia",
            post(consultar),
        )
        .route(
            "/tributario/comprobantes-electronicos/{tipo}/{id}/anular-local",
            post(aplicar).layer(DefaultBodyLimit::max(2048)),
        )
}

fn permiso(s: &Sesion, tipo: Tipo) -> bool {
    s.cuenta.permiso(tipo.permiso, "actualizar")
        || tipo.guia() && s.cuenta.permiso(tipo.permiso, "escribir")
}

pub(super) fn acciones(html: &mut String, s: &Sesion, tipo: Tipo, d: &Documento, ruta: &str) {
    if d.clave.is_empty() || !permiso(s, tipo) || tipo.guia() && d.anulado {
        return;
    }
    write!(html, r#"<div class="card-footer"><h2 class="h6">Vigencia y anulación fiscal</h2>
        <p class="small text-body-secondary">Consulta el estado actual del comprobante. Las solicitudes y aceptaciones de anulación se gestionan en el portal oficial del SRI.</p>
        <div class="d-flex gap-2 flex-wrap"><form method="post" action="{ruta}/accion/vigencia" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}">
        <button class="btn btn-outline-primary">Actualizar vigencia SRI</button></form>
        <a class="btn btn-outline-secondary" href="https://srienlinea.sri.gob.ec/" target="_blank" rel="noopener noreferrer">SRI en línea</a></div>"#).unwrap();
    if d.estado.as_deref() == Some("ANULADO") {
        if tipo.guia() {
            html.push_str(r#"<p class="alert alert-warning mt-3 mb-0">La guía fue anulada fiscalmente. El movimiento físico relacionado conserva su propia trazabilidad.</p>"#);
        } else if d.anulado {
            html.push_str(r#"<p class="alert alert-success mt-3 mb-0">Anulación fiscal conciliada en Aitrol.</p>"#);
        } else {
            write!(html, r#"<form method="post" action="{ruta}/anular-local" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}" class="mt-3 border rounded p-3">
                <p class="alert alert-warning">El SRI confirmó la anulación. Registra la reversión en Aitrol para actualizar la contabilidad y los saldos vinculados.</p>
                <label class="form-label" for="motivo-anulacion-fiscal">Motivo de la reversión</label>
                <textarea class="form-control mb-2" id="motivo-anulacion-fiscal" name="motivo" required maxlength="250" rows="2"></textarea>
                <button class="btn btn-outline-danger">Conciliar anulación fiscal</button></form>"#).unwrap();
        }
    }
    html.push_str("</div>");
}

fn validar_clave(
    db: &mut Conexion,
    s: &Sesion,
    tipo: Tipo,
    id: u64,
    d: &Documento,
) -> Result<(), Error> {
    if !tipo.recibido() {
        return clave_valida(db, s.empresa, tipo, &d.clave);
    }
    let clave = &d.clave;
    let valida = aitrol::fiscal::clave_de_acceso(clave).is_some()
        && clave.get(8..10) == Some(tipo.codigo)
        && matches!(clave.as_bytes().get(23), Some(b'1' | b'2'))
        && aitrol::fiscal::verificador(&clave[..48]) == Some(clave.as_bytes()[48] - b'0');
    if !valida {
        return Err(Error::Campo(
            "clave_acceso",
            "El comprobante recibido debe tener una clave de acceso SRI válida.",
        ));
    }
    let emisor: Option<String> = if tipo.modulo == "compras" {
        db.exec_first("SELECT p.identificacion FROM com_documentos d JOIN erp_proveedores p ON p.id_empresa=d.id_empresa AND p.id=d.id_proveedor
            WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=?", (s.empresa,s.sucursal()?,id))?
    } else {
        db.exec_first("SELECT p.identificacion FROM com_documentos d JOIN erp_clientes c ON c.id_empresa=d.id_empresa AND c.id=d.id_cliente JOIN personas p ON p.id=c.id_persona
            WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=?", (s.empresa,s.sucursal()?,id))?
    };
    let ruc = &clave[10..23];
    if !emisor.is_some_and(|identificacion| {
        identificacion == ruc
            || (identificacion.len() == 10 && format!("{identificacion}001") == ruc)
    }) {
        return Err(Error::Campo(
            "clave_acceso",
            "El RUC de la clave no coincide con el emisor registrado.",
        ));
    }
    let numero = format!("{}-{}-{}", &clave[24..27], &clave[27..30], &clave[30..39]);
    let fecha = format!("{}-{}-{}", &clave[4..8], &clave[2..4], &clave[..2]);
    if (d.numero != numero && d.numero != *clave) || d.fecha != fecha {
        return Err(Error::Campo(
            "clave_acceso",
            "El número o la fecha del comprobante no coincide con la clave de acceso.",
        ));
    }
    Ok(())
}

fn coincide_recibido(
    db: &mut Conexion,
    s: &Sesion,
    tipo: Tipo,
    id: u64,
    d: &Documento,
    contenido: &str,
) -> Result<bool, Error> {
    let ruc: String = db
        .exec_first("SELECT ruc FROM erp_empresas WHERE id=?", (s.empresa,))?
        .ok_or(Error::Base)?;
    let (total,sustento):(u64,Option<String>)=db.exec_first("SELECT d.total,o.numero FROM com_documentos d LEFT JOIN com_documentos o ON o.id_empresa=d.id_empresa AND o.id=d.id_documento_origen WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=?",(s.empresa,s.sucursal()?,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    if tipo.codigo == "07" {
        let Ok(retencion) = super::super::xml_retencion::leer(contenido, Some(&d.clave)) else {
            return Ok(false);
        };
        let valor = retencion.lineas.iter().try_fold(0u64, |suma, linea| {
            let base = compra::numero(linea.get("base_retencion"), 2)?;
            let tasa = compra::numero(linea.get("porcentaje_retencion"), 2)?;
            let retenido = (u128::from(base) * u128::from(tasa) + 5000) / 10000;
            suma.checked_add(u64::try_from(retenido).ok()?)
        });
        return Ok(retencion.retenido == ruc
            && sustento.as_deref() == Some(retencion.factura.as_str())
            && valor == Some(total));
    }
    if tipo.codigo == "01" {
        let Ok(factura) = super::super::xml_compra::leer(contenido, &ruc) else {
            return Ok(false);
        };
        return Ok(factura.numero
            == format!(
                "{}-{}-{}",
                &d.clave[24..27],
                &d.clave[27..30],
                &d.clave[30..39]
            )
            && factura.fecha == d.fecha
            && factura.subtotal + factura.impuesto == total);
    }
    let Ok(autorizacion) = xml::leer(contenido) else {
        return Ok(false);
    };
    let Ok(comprobante) = xml::leer(autorizacion.valor("comprobante")) else {
        return Ok(false);
    };
    let (info, campo_total) = if tipo.codigo == "04" {
        ("infoNotaCredito", "valorModificacion")
    } else {
        ("infoNotaDebito", "valorTotal")
    };
    let Some(info) = comprobante.hijo(info) else {
        return Ok(false);
    };
    let importe = compra::numero(Some(&json!(info.valor(campo_total))), 2);
    Ok(info.valor("identificacionComprador") == ruc
        && importe == Some(total)
        && sustento.as_deref() == Some(info.valor("numDocModificado")))
}

async fn consultar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((tipo, id)): Path<(String, u64)>,
) -> Response {
    let _configuracion = estado.clone();
    administracion::ejecutar(estado, headers, Acceso::Operativo(PERMISO,"leer"), true, move |db,s| {
        let tipo = Tipo::validar(&s,&tipo)?;
        if !permiso(&s,tipo) { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        let mut aplicar_nota = false;
        let mensaje = db.escritura(|db| -> Result<&'static str,Error> {
            let d = cargar(db,&s,tipo,id,true)?;
            if tipo.guia() && d.anulado { return Err(Error::Conflicto("La guía fue anulada internamente antes de su emisión.")); }
            validar_clave(db,&s,tipo,id,&d)?;
            let (vigencia,intercambio) = sri::consultar_vigencia(&d.clave, #[cfg(test)] _configuracion.sri_simulado.as_deref());
            let estado = match vigencia.as_ref().map(|v| v.estado) {
                Some("ANULADO") => "ANULADO",
                _ if d.estado.as_deref() == Some("ANULADO") => "ANULADO",
                Some("NO_AUTORIZADO") if d.autorizado() => "VIGENCIA_NO_AUTORIZADO",
                Some("NO_AUTORIZADO") => if recepcion_en_espera(d.estado.as_deref()) { "RECEPCION_CONFIRMADA" } else { "NO_AUTORIZADO" },
                Some("AUTORIZADO") => "AUTORIZADO",
                Some("PENDIENTE_ANULAR") => "PENDIENTE_ANULAR",
                _ => "VIGENCIA_ERROR",
            };
            let mensaje = if vigencia.is_none() { "El SRI no devolvió una vigencia válida. Revisa la respuesta original y vuelve a consultar." } else { sri::etiqueta(estado).0 };
            let mut resultado = sri::Resultado::nuevo(estado,mensaje);
            resultado.intercambios.push(intercambio);
            if let Some(vigencia) = vigencia {
                resultado.mensajes.push(format!("Estado informado por el SRI: {}. Fecha de autorización: {}",sri::etiqueta(vigencia.estado).0,vigencia.fecha));
            }
            if estado == "AUTORIZADO" && d.autorizado.is_none() {
                let mut autorizacion = sri::consultar(&d.clave,tipo.xml,#[cfg(test)] _configuracion.sri_simulado.as_deref());
                resultado.intercambios.append(&mut autorizacion.intercambios);
                resultado.mensajes.append(&mut autorizacion.mensajes);
                if autorizacion.estado=="AUTORIZADO" {
                    if let Some(xml)=autorizacion.xml {
                        if !tipo.recibido() || coincide_recibido(db,&s,tipo,id,&d,&xml)? {
                            resultado.xml=Some(xml);
                        } else {
                            resultado.mensajes.push("El XML de autorización no coincide con el destinatario, sustento o importe registrado; revisa el documento recibido.".into());
                        }
                    }
                }
            }
            // Con una sola fila de guía se conserva el último estado válido incluso si falla la red.
            if tipo.guia() && estado == "VIGENCIA_ERROR" {
                resultado.estado = match d.estado.as_deref() {
                    Some("AUTORIZADO") => "AUTORIZADO",
                    Some("PENDIENTE_ANULAR") => "PENDIENTE_ANULAR",
                    Some("VIGENCIA_NO_AUTORIZADO") => "VIGENCIA_NO_AUTORIZADO",
                    Some("ANULADA_INTERNA") => "ANULADA_INTERNA",
                    Some("PENDIENTE_FIRMA") => "PENDIENTE_FIRMA",
                    Some("FIRMADO") => "FIRMADO",
                    Some("EN_PROCESO") => "EN_PROCESO",
                    Some("RECIBIDA") => "RECIBIDA",
                    Some("RECEPCION_CONFIRMADA") => "RECEPCION_CONFIRMADA",
                    Some("RECEPCION_INCIERTA") => "RECEPCION_INCIERTA",
                    Some("RECEPCION_RECHAZADA") => "RECEPCION_RECHAZADA",
                    Some("XML_INVALIDO") => "XML_INVALIDO",
                    _ => "VIGENCIA_ERROR",
                };
            }
            aplicar_nota = !d.anulado && estado == "AUTORIZADO"
                && (d.autorizado.is_some() || resultado.xml.is_some()) && aplicacion_pendiente(tipo,&d.fiscal);
            registrar(db,&s,tipo,id,resultado)?;
            Ok(mensaje)
        })?;
        let mensaje = if aplicar_nota { aplicar_nota_autorizada(db,&s,tipo,id)? } else { mensaje };
        Ok(respuesta(&s,tipo,id,mensaje))
    }).await
}

fn error_contable(error: compra::Error) -> Error {
    match error {
        compra::Error::Campo(campo, mensaje) => Error::CampoDetallado(campo, mensaje),
        compra::Error::Conflicto(mensaje) => Error::Conflicto(mensaje),
        compra::Error::SinPermiso => Error::Estado(StatusCode::FORBIDDEN),
        compra::Error::Base(_) => Error::Base,
    }
}

async fn aplicar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((tipo, id)): Path<(String, u64)>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        true,
        move |db, s| {
            let tipo = Tipo::validar(&s, &tipo)?;
            if tipo.guia() || !permiso(&s, tipo) {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let d = cargar(db, &s, tipo, id, false)?;
            validar_clave(db, &s, tipo, id, &d)?;
            if d.estado.as_deref() != Some("ANULADO") {
                return Err(Error::Conflicto(
                    "Primero consulta y confirma el estado Anulado por el SRI.",
                ));
            }
            let periodo = d
                .fecha
                .get(..4)
                .and_then(|v| v.parse().ok())
                .ok_or(Error::Base)?;
            let a = Ambito {
                empresa: s.empresa,
                sucursal: s.sucursal()?,
                periodo,
            };
            let (hoy, _) = infraestructura::fecha(db)?;
            anulacion::anular_fiscal_confirmada(
                db,
                &a,
                s.cuenta.usuario.id,
                &hoy,
                id,
                &datos,
                tipo.modulo,
                tipo.seccion,
            )
            .map_err(error_contable)?
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            Ok(respuesta(&s, tipo, id, "Anulación fiscal conciliada."))
        },
    )
    .await
}

fn respuesta(s: &Sesion, tipo: Tipo, id: u64, mensaje: &str) -> Response {
    if s.json {
        Json(json!({"message":mensaje})).into_response()
    } else {
        Redirect::to(&format!("{RUTA}/{}/{id}", tipo.ruta)).into_response()
    }
}
