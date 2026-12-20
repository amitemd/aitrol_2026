use std::{fmt::Write, path::Path as Ruta};

use aitrol::fiscal::{
    DatosEmision, IdentidadElectronica, TipoDocumento, fecha_iso_valida, identidad, serie_valida,
};
use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};

use crate::{
    modulos::{
        configuracion::{empresas::firma, persistencia::marca}, contabilidad::transaccion_empresa,
        panel::infraestructura::fecha,
    },
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    Acceso, Error, Estado, MOVIMIENTOS, PERMISO, administracion, contexto, id,
    traslados::{Contexto, reversiones, texto},
};

const CAMPOS: [(&str, &str, usize); 6] = [
    ("direccion_origen", "Dirección de salida", 255),
    ("direccion_destino", "Dirección de destino", 255),
    ("transportista", "Transportista", 160),
    (
        "identificacion_transportista",
        "Identificación del transportista",
        13,
    ),
    ("placa", "Placa", 20),
    ("ruta", "Ruta", 255),
];

type FilaTraslado = (
    u64,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);
type FilaTransporte = (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
);

fn traslado(db: &mut Conexion, contexto: Contexto, id: u64) -> Result<FilaTraslado, Error> {
    db.exec_first("SELECT o.cantidad,o.motivo,p.codigo,p.nombre,so.establecimiento_sri,so.punto_emision_sri,
        sd.establecimiento_sri,so.direccion,sd.direccion FROM inv_operaciones o
        JOIN inv_productos p ON p.id_empresa=o.id_empresa AND p.id=o.id_producto
        JOIN inv_bodegas b ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega
        JOIN inv_bodegas d ON d.id_empresa=o.id_empresa AND d.id=o.id_bodega_destino
        LEFT JOIN erp_sucursales so ON so.id_empresa=b.id_empresa AND so.id=b.id_sucursal
        LEFT JOIN erp_sucursales sd ON sd.id_empresa=d.id_empresa AND sd.id=d.id_sucursal
        WHERE o.id_empresa=? AND o.id=? AND o.tipo='transferencia' AND (b.id_sucursal=? OR d.id_sucursal=?)",
        (contexto.empresa,id,contexto.sucursal,contexto.sucursal))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

#[derive(Debug)]
struct Transporte<'a> {
    origen: &'a str,
    destino: &'a str,
    nombre: &'a str,
    identificacion: &'a str,
    placa: String,
    ruta: &'a str,
    inicio: &'a str,
    fin: &'a str,
    tipo: &'a str,
    obligado: Option<&'a str>,
    especial: Option<&'a str>,
}

impl<'a> Transporte<'a> {
    fn validar(datos: &'a Value) -> Result<Self, Error> {
        let requerido = |campo, max| {
            texto(datos, campo, max)?.ok_or(Error::Campo(campo, "Completa este campo."))
        };
        let [origen, destino, nombre, identificacion, placa, ruta] = [
            requerido(CAMPOS[0].0, 255)?,
            requerido(CAMPOS[1].0, 255)?,
            requerido(CAMPOS[2].0, 160)?,
            requerido(CAMPOS[3].0, 13)?,
            requerido(CAMPOS[4].0, 20)?,
            requerido(CAMPOS[5].0, 255)?,
        ];
        let inicio = requerido("fecha_inicio", 10)?;
        let fin = requerido("fecha_fin", 10)?;
        if !fecha_iso_valida(inicio) {
            return Err(Error::Campo(
                "fecha_inicio",
                "Ingresa una fecha de inicio válida.",
            ));
        }
        if !fecha_iso_valida(fin) || fin < inicio {
            return Err(Error::Campo(
                "fecha_fin",
                "La fecha final debe ser igual o posterior al inicio.",
            ));
        }
        let tipo = requerido("tipo_transportista", 2)?;
        if !matches!(tipo, "04" | "05" | "06") {
            return Err(Error::Campo(
                "tipo_transportista",
                "Selecciona RUC, cédula o pasaporte.",
            ));
        }
        let obligado = texto(datos, "obligado_contabilidad", 2)?;
        if obligado.is_some_and(|valor| !matches!(valor, "SI" | "NO")) {
            return Err(Error::Campo("obligado_contabilidad", "Selecciona Sí o No."));
        }
        let especial = texto(datos, "contribuyente_especial", 13)?;
        if especial.is_some_and(|valor| {
            valor.len() < 3 || !valor.bytes().all(|b| b.is_ascii_alphanumeric())
        }) {
            return Err(Error::Campo(
                "contribuyente_especial",
                "Ingresa de 3 a 13 letras o números.",
            ));
        }
        let placa = placa.to_uppercase();
        if placa.chars().count() > 20 {
            return Err(Error::Campo(
                "placa",
                "Ingresa una placa de hasta 20 caracteres.",
            ));
        }
        Ok(Self {
            origen,
            destino,
            nombre,
            identificacion,
            placa,
            ruta,
            inicio,
            fin,
            tipo,
            obligado,
            especial,
        })
    }
}

pub(super) async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    let config = (estado.fiscal.ambiente, estado.inicio_guia_remision);
    let proyecto = estado.raiz_proyecto.clone();
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),true,move |db,sesion| {
        if !sesion.cuenta.permiso(PERMISO,"escribir") {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        let id = id(&registro)?;
        generar(db,contexto(&sesion)?,id,config,Transporte::validar(&datos)?,&proyecto)?;
        let ruta = format!("{MOVIMIENTOS}/{id}/guia-remision");
        Ok(if sesion.json {
            Json(json!({"message":"Guía electrónica generada. El XML está disponible.","modalUrl":ruta,
                "actualizarListado":true})).into_response()
        } else { Redirect::to(&ruta).into_response() })
    }).await
}

fn generar(
    db: &mut Conexion,
    contexto: Contexto,
    id: u64,
    (ambiente_del_servidor, secuencial_inicial): (u8, u32),
    transporte: Transporte<'_>,
    proyecto: &Ruta,
) -> Result<(), Error> {
    let empresa = contexto.empresa;
    transaccion_empresa(db, empresa, |db| {
        let (cantidad, motivo, codigo, producto, estab, punto, cod_destino, dir_estab, _) =
            traslado(db, contexto, id)?;
        let existente = db.exec_first::<(Option<String>, Option<String>), _>(
            "SELECT numero_sri,estado_sri
            FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=?",
            (empresa, id),
        )?;
        if let Some((numero, estado)) = &existente {
            if estado.as_deref() == Some("ANULADA_INTERNA") {
                return Err(Error::Campo(
                    "sri",
                    "La guía quedó anulada al revertir el traslado.",
                ));
            }
            if numero.is_some() {
                return Ok(());
            }
        }
        if reversiones(db, empresa, id)? >= cantidad {
            return Err(Error::Campo(
                "sri",
                "El traslado fue revertido en su totalidad.",
            ));
        }
        let (ruc, razon, comercial, direccion): (String, String, Option<String>, Option<String>) =
            db.exec_first(
                "SELECT ruc,razon_social,nombre_comercial,direccion FROM erp_empresas WHERE id=?",
                (empresa,),
            )?
            .ok_or(Error::Base)?;
        let direccion = direccion
            .as_deref()
            .filter(|valor| !valor.trim().is_empty());
        let dir_matriz = direccion
            .filter(|_| {
                !razon.trim().is_empty()
                    && ruc.len() == 13
                    && ruc.bytes().all(|b| b.is_ascii_digit())
            })
            .ok_or(Error::Campo(
                "sri",
                "Completa el RUC, la razón social y la dirección matriz en la ficha de la empresa.",
            ))?;
        let (establecimiento, punto) = estab
            .as_deref()
            .zip(punto.as_deref())
            .filter(|(estab, punto)| serie_valida(estab) && serie_valida(punto))
            .ok_or(Error::Campo(
                "sri",
                "Completa el establecimiento y punto de emisión SRI de la sucursal de origen.",
            ))?;
        let cod_destino = cod_destino
            .as_deref()
            .filter(|valor| serie_valida(valor))
            .ok_or(Error::Campo(
                "sri",
                "Completa el establecimiento SRI de la sucursal de destino.",
            ))?;
        let identificacion = transporte.identificacion.as_bytes();
        let valida = match transporte.tipo {
            "04" => identificacion.len() == 13 && identificacion.iter().all(u8::is_ascii_digit),
            "05" => identificacion.len() == 10 && identificacion.iter().all(u8::is_ascii_digit),
            _ => identificacion.len() <= 13 && identificacion.iter().all(u8::is_ascii_alphanumeric),
        };
        if !valida {
            return Err(Error::Campo(
                "sri",
                "Revisa la identificación del transportista y el tipo seleccionado.",
            ));
        }
        let (hoy, _) = fecha(db)?;
        if transporte.inicio < hoy.as_str() {
            return Err(Error::Campo(
                "sri",
                "La fecha de inicio del transporte debe ser igual o posterior a la emisión de la guía.",
            ));
        }
        let ambiente = crate::modulos::configuracion::empresas::ambiente_sri(
            db, empresa, ambiente_del_servidor,
        )?;
        if !matches!(ambiente, 1 | 2) || !(1..=999_999_999).contains(&secuencial_inicial) {
            return Err(Error::Campo(
                "sri",
                "Revisa el ambiente SRI de la empresa y el secuencial inicial de guías del servidor.",
            ));
        }
        let serie = format!("{establecimiento}-{punto}-");
        let ultimo: Option<String> = db.exec_first(
            "SELECT numero_sri FROM inv_guias_remision
            WHERE id_empresa=? AND numero_sri BETWEEN ? AND ? ORDER BY numero_sri DESC LIMIT 1",
            (
                empresa,
                format!("{serie}000000001"),
                format!("{serie}999999999"),
            ),
        )?;
        let secuencial = secuencial_inicial.max(
            1 + ultimo
                .as_deref()
                .and_then(|numero| numero.strip_prefix(&serie))
                .and_then(|secuencial| secuencial.parse::<u32>().ok())
                .unwrap_or_default(),
        );
        let mut aleatorio = [0; 4];
        getrandom::fill(&mut aleatorio).map_err(|_| Error::Base)?;
        let documento = identidad(DatosEmision {
            fecha: &hoy,
            tipo: TipoDocumento::GuiaRemision,
            ruc: &ruc,
            ambiente,
            establecimiento,
            punto_emision: punto,
            secuencial,
            codigo_numerico: u32::from_le_bytes(aleatorio) % 100_000_000,
        })
        .ok_or(Error::Campo(
            "sri",
            "Se agotó el secuencial de guías de este punto de emisión.",
        ))?;
        let fiscal = Emisor {
            ruc: &ruc,
            razon: &razon,
            comercial: comercial.as_deref(),
            dir_matriz,
            dir_establecimiento: dir_estab
                .as_deref()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or(transporte.origen),
            ambiente,
            establecimiento,
            punto,
            cod_destino,
            secuencial,
        };
        let xml = xml(
            &documento,
            &fiscal,
            &transporte,
            (&codigo, &producto, &motivo, cantidad),
        )?;
        firma::validar_xml(proyecto, "guiaRemision", &xml, false)?;
        let marca = marca(db);
        let datos = vec![
            Sql::from(transporte.origen),
            Sql::from(transporte.destino),
            Sql::from(transporte.nombre),
            Sql::from(transporte.identificacion),
            Sql::from(transporte.placa),
            Sql::from(transporte.inicio),
            Sql::from(transporte.fin),
            Sql::from(transporte.ruta),
            Sql::from(documento.numero),
            Sql::from(documento.clave_acceso),
            Sql::from(xml),
        ];
        let mut parametros = datos;
        let sql = if existente.is_some() {
            parametros.extend([Sql::from(empresa), Sql::from(id)]);
            format!("UPDATE inv_guias_remision SET direccion_origen=?,direccion_destino=?,transportista=?,identificacion_transportista=?,
                placa=?,fecha_inicio=CAST(? AS DATE),fecha_fin=CAST(? AS DATE),ruta=?,numero_sri=?,clave_acceso=?,xml_generado=?,
                estado_sri='PENDIENTE_FIRMA',updated_at={marca} WHERE id_empresa=? AND id_operacion=?")
        } else {
            parametros.extend([Sql::from(empresa), Sql::from(id), Sql::from(contexto.actor)]);
            format!("INSERT INTO inv_guias_remision (direccion_origen,direccion_destino,transportista,identificacion_transportista,
                placa,fecha_inicio,fecha_fin,ruta,numero_sri,clave_acceso,xml_generado,id_empresa,id_operacion,id_usuario,estado_sri,created_at,updated_at)
                VALUES (?,?,?,?,?,CAST(? AS DATE),CAST(? AS DATE),?,?,?,?,?,?,?,'PENDIENTE_FIRMA',{marca},{marca})")
        };
        db.exec_drop(&sql, Params::Positional(parametros))?;
        super::guia_estado::registrar(db, contexto, id, super::guia_estado::PREPARADO)
    })
}

struct Emisor<'a> {
    ruc: &'a str,
    razon: &'a str,
    comercial: Option<&'a str>,
    dir_matriz: &'a str,
    dir_establecimiento: &'a str,
    ambiente: u8,
    establecimiento: &'a str,
    punto: &'a str,
    cod_destino: &'a str,
    secuencial: u32,
}

fn fecha_xml(fecha: &str) -> String {
    format!("{}/{}/{}", &fecha[8..10], &fecha[5..7], &fecha[..4])
}

fn campos(xml: &mut String, campos: &[(&str, &str)]) -> Result<(), Error> {
    for &(nombre, valor) in campos {
        if valor.trim().is_empty() {
            continue;
        }
        if valor.chars().any(|letra| matches!(letra,'\u{0}'..='\u{8}'|'\u{b}'|'\u{c}'|'\u{e}'..='\u{1f}'|'\u{fffe}'|'\u{ffff}')) {
            return Err(Error::Campo("sri","Revisa los caracteres de los datos de la guía."));
        }
        write!(xml, "<{nombre}>{}</{nombre}>", e(valor)).unwrap();
    }
    Ok(())
}

fn xml(
    documento: &IdentidadElectronica,
    fiscal: &Emisor<'_>,
    t: &Transporte<'_>,
    (codigo, producto, motivo, cantidad): (&str, &str, &str, u64),
) -> Result<String, Error> {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<guiaRemision id="comprobante" version="1.1.0"><infoTributaria>"#,
    );
    campos(
        &mut xml,
        &[
            ("ambiente", &fiscal.ambiente.to_string()),
            ("tipoEmision", "1"),
            ("razonSocial", fiscal.razon),
            ("nombreComercial", fiscal.comercial.unwrap_or_default()),
            ("ruc", fiscal.ruc),
            ("claveAcceso", &documento.clave_acceso),
            ("codDoc", "06"),
            ("estab", fiscal.establecimiento),
            ("ptoEmi", fiscal.punto),
            ("secuencial", &format!("{:09}", fiscal.secuencial)),
            ("dirMatriz", fiscal.dir_matriz),
        ],
    )?;
    xml.push_str("</infoTributaria><infoGuiaRemision>");
    campos(
        &mut xml,
        &[
            ("dirEstablecimiento", fiscal.dir_establecimiento),
            ("dirPartida", t.origen),
            ("razonSocialTransportista", t.nombre),
            ("tipoIdentificacionTransportista", t.tipo),
            ("rucTransportista", t.identificacion),
            ("obligadoContabilidad", t.obligado.unwrap_or_default()),
            ("contribuyenteEspecial", t.especial.unwrap_or_default()),
            ("fechaIniTransporte", &fecha_xml(t.inicio)),
            ("fechaFinTransporte", &fecha_xml(t.fin)),
            ("placa", &t.placa),
        ],
    )?;
    xml.push_str("</infoGuiaRemision><destinatarios><destinatario>");
    campos(
        &mut xml,
        &[
            ("identificacionDestinatario", fiscal.ruc),
            ("razonSocialDestinatario", fiscal.razon),
            ("dirDestinatario", t.destino),
            ("motivoTraslado", motivo),
            ("codEstabDestino", fiscal.cod_destino),
            ("ruta", t.ruta),
        ],
    )?;
    xml.push_str("<detalles><detalle>");
    let codigo = if codigo.chars().count() <= 25 {
        codigo
    } else {
        ""
    };
    campos(
        &mut xml,
        &[
            ("codigoInterno", codigo),
            ("descripcion", producto),
            (
                "cantidad",
                &format!("{}.{:03}", cantidad / 1000, cantidad % 1000),
            ),
        ],
    )?;
    xml.push_str("</detalle></detalles></destinatario></destinatarios></guiaRemision>\n");
    Ok(xml)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn guia_prueba() -> String {
        let fiscal = Emisor {
            ruc: "1792049504001",
            razon: "Emisor de prueba",
            comercial: None,
            dir_matriz: "Matriz",
            dir_establecimiento: "Bodega de origen",
            ambiente: 1,
            establecimiento: "001",
            punto: "002",
            cod_destino: "003",
            secuencial: 7,
        };
        let transporte = Transporte {
            origen: "Bodega de origen",
            destino: "Bodega de destino",
            nombre: "Transportista de prueba",
            identificacion: "0912345678",
            placa: "ABC1234".into(),
            ruta: "Ruta de prueba",
            inicio: "2026-12-12",
            fin: "2026-12-12",
            tipo: "05",
            obligado: None,
            especial: None,
        };
        let documento = identidad(DatosEmision {
            fecha: transporte.inicio,
            tipo: TipoDocumento::GuiaRemision,
            ruc: fiscal.ruc,
            ambiente: fiscal.ambiente,
            establecimiento: fiscal.establecimiento,
            punto_emision: fiscal.punto,
            secuencial: fiscal.secuencial,
            codigo_numerico: 12345678,
        })
        .unwrap();
        xml(&documento, &fiscal, &transporte, ("P01", "Material", "Traslado", 1000)).unwrap()
    }

    #[test]
    #[ignore = "requiere libxml2 local y los esquemas XSD del proyecto"]
    fn guia_de_traslado_cumple_xsd_1_1() {
        let xml=guia_prueba();
        let proyecto = Ruta::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        firma::validar_xml(proyecto, "guiaRemision", &xml, false).unwrap();
    }

    #[test]
    #[ignore = "requiere libxml2, OpenSSL 3 y PHP de referencia para verificar la firma de prueba"]
    fn guia_firmada_nativa_verifica_las_tres_referencias() {
        let proyecto=Ruta::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let xml=guia_prueba().replace("<guiaRemision id=", "<guiaRemision xmlns:prueba=\"urn:aitrol:prueba\" id=")
            .replace("Material", "Material &amp; café");
        firma::verificar_motor_prueba(proyecto,"guiaRemision",&xml);
    }
}

pub(super) fn formulario(
    db: &mut Conexion,
    contexto: Contexto,
    id: u64,
    anterior: Option<FilaTransporte>,
) -> Result<String, Error> {
    let (cantidad, _, _, _, _, _, _, salida, llegada) = traslado(db, contexto, id)?;
    if reversiones(db, contexto.empresa, id)? >= cantidad {
        return Err(Error::Conflicto(
            "El traslado fue revertido en su totalidad.",
        ));
    }
    let (hoy, _) = fecha(db)?;
    let (salida, llegada, nombre, identificacion, placa, inicio, fin, ruta) = anterior
        .unwrap_or_else(|| {
            (
                salida.unwrap_or_default(),
                llegada.unwrap_or_default(),
                String::new(),
                String::new(),
                String::new(),
                hoy.clone(),
                hoy,
                String::new(),
            )
        });
    let mut html = format!(
        r#"<div class="container-fluid py-3"><a href="{MOVIMIENTOS}/{id}">Volver al traslado #{id}</a>
        <h1 class="h3 mt-3">Generar guía de remisión</h1><div class="card"><div class="card-body">
        <form method="post" action="{MOVIMIENTOS}/{id}/guia-remision" class="row g-3">"#
    );
    for ((campo, etiqueta, max), valor) in
        CAMPOS
            .into_iter()
            .zip([salida, llegada, nombre, identificacion, placa, ruta])
    {
        write!(html,r#"<label class="col-md-6">{etiqueta}<input required class="form-control" name="{campo}" value="{}" maxlength="{max}"></label>"#,e(&valor)).unwrap();
    }
    for (campo, etiqueta, valor) in [
        ("fecha_inicio", "Inicio del transporte", inicio),
        ("fecha_fin", "Fin del transporte", fin),
    ] {
        write!(html,r#"<label class="col-md-6">{etiqueta}<input required class="form-control" type="date" name="{campo}" value="{}"></label>"#,e(&valor)).unwrap();
    }
    html.push_str(r#"<label class="col-md-4">Tipo de identificación<select class="form-select" name="tipo_transportista" required>
        <option value="">Selecciona</option><option value="04">RUC</option><option value="05">Cédula</option><option value="06">Pasaporte</option></select></label>
        <label class="col-md-4">Obligado a llevar contabilidad<select class="form-select" name="obligado_contabilidad">
        <option value=""></option><option value="SI">Sí</option><option value="NO">No</option></select></label>
        <label class="col-md-4">Contribuyente especial<input class="form-control" name="contribuyente_especial" minlength="3" maxlength="13"></label>
        <div class="col-12"><button class="btn btn-primary" type="submit">Generar XML</button></div></form></div></div></div>"#);
    Ok(html)
}
