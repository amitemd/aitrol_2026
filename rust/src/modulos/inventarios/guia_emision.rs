use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write,
    path::Path as Ruta,
};

use aitrol::fiscal::{
    DatosEmision, IdentidadElectronica, TipoDocumento, fecha_iso_valida, identidad, serie_valida,
};
use axum::{
    Json,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};

use crate::{
    modulos::{
        configuracion::{empresas::firma, persistencia::marca},
        contabilidad::transaccion_empresa,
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

#[derive(Clone)]
struct DestinoGuia {
    identificacion: Option<String>,
    nombre: Option<String>,
    motivo: String,
    establecimiento: Option<String>,
    sustento: Option<(String, String, String)>,
}

struct CargaGuia {
    establecimiento: Option<String>,
    punto: Option<String>,
    direccion_establecimiento: Option<String>,
    destinatario: DestinoGuia,
    productos: Vec<(String, String, u64)>,
}

fn traslado(db: &mut Conexion, contexto: Contexto, id: u64) -> Result<FilaTraslado, Error> {
    db.exec_first("SELECT o.cantidad,o.motivo,p.codigo,p.nombre,so.establecimiento_sri,so.punto_emision_sri,
        sd.establecimiento_sri,so.direccion,sd.direccion FROM inv_operaciones o
        JOIN inv_productos p ON p.id_empresa=o.id_empresa AND p.id=o.id_producto
        JOIN inv_bodegas b ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega
        JOIN inv_bodegas d ON d.id_empresa=o.id_empresa AND d.id=o.id_bodega_destino
        LEFT JOIN erp_sucursales so ON so.id_empresa=b.id_empresa AND so.id=b.id_sucursal
        LEFT JOIN erp_sucursales sd ON sd.id_empresa=d.id_empresa AND sd.id=d.id_sucursal
        WHERE o.id_empresa=? AND o.id=? AND o.tipo='transferencia' AND b.id_sucursal=?",
        (contexto.empresa,id,contexto.sucursal))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))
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
    aduanero: Option<&'a str>,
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
        let aduanero = texto(datos, "documento_aduanero", 20)?;
        if aduanero.is_some_and(|v|v.contains(['\n','\r'])) {
            return Err(Error::Campo("documento_aduanero","Ingresa el número aduanero en una sola línea."));
        }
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
            aduanero,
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
        generar(db,contexto(&sesion)?,id,config,Transporte::validar(&datos)?,&datos,&proyecto)?;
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
    datos: &Value,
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
        let destinatario = destino_traslado(db,empresa,datos,motivo,cod_destino)?;
        let carga = CargaGuia {
            establecimiento: estab,
            punto,
            direccion_establecimiento: dir_estab,
            destinatario,
            productos: vec![(codigo, producto, cantidad)],
        };
        emitir(
            db,
            contexto,
            id,
            (ambiente_del_servidor, secuencial_inicial),
            transporte,
            carga,
            existente.is_some(),
            proyecto,
        )
    })
}

fn destino_traslado(
    db: &mut Conexion, empresa: u64, datos: &Value, motivo: String, codigo_destino: Option<String>,
) -> Result<DestinoGuia,Error> {
    let clase = texto(datos,"clase_destino",20)?;
    let tipo = texto(datos,"tipo_identificacion",15)?;
    let numero = texto(datos,"identificacion",20)?;
    let nombre = texto(datos,"nombre",300)?;
    if clase.is_none() {
        if tipo.is_some() || numero.is_some() || nombre.is_some() {
            return Err(Error::Campo("clase_destino","Selecciona el motivo de traslado al destinatario externo."));
        }
        let codigo = codigo_destino.filter(|c| serie_valida(c)).ok_or(Error::Campo(
            "sri","Completa el establecimiento SRI de la sucursal de destino.",
        ))?;
        return Ok(DestinoGuia { identificacion:None,nombre:None,motivo,establecimiento:Some(codigo),sustento:None });
    }
    let motivo_fiscal = match clase {
        Some("consignacion") => "Traslado para venta en consignación",
        Some("exhibicion") => "Traslado para exhibición",
        Some("demostracion") => "Traslado para demostración",
        _ => return Err(Error::Campo("clase_destino","Selecciona un motivo de traslado válido.")),
    };
    let tipo = tipo.ok_or(Error::Campo("tipo_identificacion","Selecciona el tipo de identificación del destinatario."))?;
    let numero = numero.ok_or(Error::Campo("identificacion","Ingresa la identificación del destinatario."))?.to_ascii_uppercase();
    if !crate::identificacion::formato_valido(tipo,&numero).unwrap_or(false) {
        return Err(Error::Campo("identificacion","La identificación del destinatario no corresponde al tipo seleccionado."));
    }
    let nombre = crate::modulos::personas::nombre_destinatario_guia(db,empresa,tipo,&numero)?
        .filter(|n|!n.trim().is_empty())
        .or_else(||nombre.map(str::to_owned))
        .ok_or(Error::Campo("nombre","Completa el nombre del destinatario."))?;
    if nombre.chars().count()>300 || nombre.contains(['\n','\r']) {
        return Err(Error::Campo("nombre","El nombre o razón social debe tener hasta 300 caracteres en una sola línea."));
    }
    let ruc: String = db.exec_first("SELECT ruc FROM erp_empresas WHERE id=?", (empresa,))?.ok_or(Error::Base)?;
    if numero == ruc {
        return Err(Error::Campo("identificacion","Para trasladar bienes a otro establecimiento de la empresa, utiliza el traslado interno."));
    }
    Ok(DestinoGuia {
        identificacion:Some(numero),
        nombre:Some(nombre),
        motivo:format!("{motivo_fiscal}: {motivo}"),
        establecimiento:None,
        sustento:None,
    })
}

struct Despacho {
    ancla: u64,
    bodega: String,
    guia: bool,
    carga: CargaGuia,
}

fn despachos(
    db: &mut Conexion,
    contexto: Contexto,
    factura: u64,
) -> Result<(String, String, BTreeMap<u64, Despacho>), Error> {
    use crate::modulos::comercial::xml::leer;
    let fecha_sql = db.sql("CAST(d.fecha AS CHAR)", "CAST(d.fecha AS TEXT)");
    let (numero, fecha, ruc, autorizacion): (String, String, String, Option<String>) = db
        .exec_first(
            format!(
        "SELECT d.numero,{fecha_sql},e.ruc,(SELECT c.xml_autorizado FROM com_sri_consultas c
         WHERE c.id_empresa=d.id_empresa AND c.id_documento=d.id AND c.estado='AUTORIZADO'
         AND c.xml_autorizado IS NOT NULL ORDER BY c.id DESC LIMIT 1)
         FROM com_documentos d JOIN erp_empresas e ON e.id=d.id_empresa
         WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=? AND d.modulo='ventas'
         AND d.tipo='documentos' AND d.anulado_at IS NULL"),
            (contexto.empresa, contexto.sucursal, factura),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let prioridad=crate::modulos::comercial::PRIORIDAD_ESTADO_SRI;
    let estado:Option<String>=db.exec_first(format!("SELECT c.estado FROM com_sri_consultas c WHERE c.id_empresa=? AND c.id_documento=? ORDER BY {prioridad} LIMIT 1"),(contexto.empresa,factura))?;
    if estado.as_deref()!=Some("AUTORIZADO") {
        return Err(Error::Conflicto("La factura de venta debe estar autorizada y vigente en el SRI."));
    }
    let invalida = || Error::Conflicto("La factura de venta debe tener un XML autorizado válido.");
    let autorizacion = autorizacion.ok_or_else(invalida)?;
    let raiz = leer(&autorizacion).map_err(|_| invalida())?;
    if raiz.nombre() != "autorizacion"
        || raiz.valor("estado") != "AUTORIZADO"
        || !fecha_iso_valida(&fecha)
    {
        return Err(invalida());
    }
    let xml = leer(raiz.valor("comprobante")).map_err(|_| invalida())?;
    let tributaria = xml.hijo("infoTributaria").ok_or_else(invalida)?;
    let comprador = xml.hijo("infoFactura").ok_or_else(invalida)?;
    let clave =
        aitrol::fiscal::clave_de_acceso(tributaria.valor("claveAcceso")).ok_or_else(invalida)?;
    let identificacion = comprador.valor("identificacionComprador");
    let nombre = comprador.valor("razonSocialComprador");
    if xml.nombre() != "factura"
        || tributaria.valor("ruc") != ruc
        || &clave[8..10] != "01"
        || clave != raiz.valor("numeroAutorizacion")
        || [&clave[24..27], &clave[27..30], &clave[30..39]].join("-") != numero
        || identificacion.is_empty()
        || nombre.is_empty()
    {
        return Err(invalida());
    }
    if identificacion == "9999999999999" {
        return Err(Error::Conflicto(
            "Para emitir una guía, la factura debe identificar al destinatario de la mercadería.",
        ));
    }
    let direccion = comprador.valor("direccionComprador").to_owned();
    let destinatario=DestinoGuia{
        identificacion:Some(identificacion.to_owned()),nombre:Some(nombre.to_owned()),
        motivo:"Venta de mercadería".into(),establecimiento:None,
        sustento:Some((numero.clone(),clave.to_owned(),fecha)),
    };
    let grupos=agrupar_despachos(db,contexto,factura,destinatario)?;
    Ok((numero,direccion,grupos))
}

fn agrupar_despachos(db:&mut Conexion,contexto:Contexto,documento:u64,destinatario:DestinoGuia)->Result<BTreeMap<u64,Despacho>,Error> {
    type Fila = (
        u64,
        u64,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        String,
        u64,
        bool,
    );
    let filas:Vec<Fila>=db.exec(
        "SELECT o.id,b.id,b.nombre,s.establecimiento_sri,s.punto_emision_sri,s.direccion,
         p.codigo,l.descripcion,o.cantidad,EXISTS(SELECT 1 FROM inv_guias_remision g
             WHERE g.id_empresa=o.id_empresa AND g.id_operacion=o.id)
         FROM com_lineas l JOIN inv_operaciones o ON o.id_empresa=l.id_empresa AND o.id=l.id_operacion
         JOIN inv_bodegas b ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega
         JOIN erp_sucursales s ON s.id_empresa=b.id_empresa AND s.id=b.id_sucursal
         JOIN inv_productos p ON p.id_empresa=o.id_empresa AND p.id=o.id_producto
         WHERE l.id_empresa=? AND l.id_documento=? AND b.id_sucursal=? AND o.tipo='salida'
         AND o.id_producto=l.id_producto AND o.cantidad=l.cantidad ORDER BY b.id,o.id",
        (contexto.empresa,documento,contexto.sucursal))?;
    let (esperadas,unicas):(u64,u64)=db.exec_first(
        "SELECT COUNT(*),COUNT(DISTINCT id_operacion) FROM com_lineas WHERE id_empresa=? AND id_documento=? AND id_operacion IS NOT NULL",
        (contexto.empresa,documento))?.ok_or(Error::Base)?;
    if esperadas != filas.len() as u64 || unicas != esperadas {
        return Err(Error::Conflicto(
            "Hay movimientos de inventario que requieren revisión antes de emitir la guía.",
        ));
    }
    let mut grupos = BTreeMap::new();
    for (ancla, bodega, etiqueta, estab, punto, partida, codigo, producto, cantidad, guia) in filas
    {
        let despacho = grupos.entry(bodega).or_insert_with(|| Despacho {
            ancla,
            bodega: etiqueta,
            guia,
            carga: CargaGuia {
                establecimiento: estab,
                punto,
                direccion_establecimiento: partida,
                destinatario: destinatario.clone(),
                productos: Vec::new(),
            },
        });
        despacho.carga.productos.push((codigo, producto, cantidad));
    }
    if grupos.is_empty() {
        return Err(Error::Conflicto(
            "El documento no tiene salidas de inventario en la sucursal seleccionada.",
        ));
    }
    Ok(grupos)
}

fn devoluciones(db:&mut Conexion,contexto:Contexto,nota:u64)->Result<(String,String,BTreeMap<u64,Despacho>),Error> {
    let fecha=db.sql("CAST(f.fecha AS CHAR)","CAST(f.fecha AS TEXT)");
    let (numero,origen,numero_factura,fecha_factura,datos,ruc,nombre,direccion):(String,u64,String,String,Option<String>,String,String,Option<String>)=
        db.exec_first(format!("SELECT n.numero,f.id,f.numero,{fecha},f.datos_factura,p.identificacion,p.nombre,p.direccion
        FROM com_documentos n JOIN com_documentos f ON f.id_empresa=n.id_empresa AND f.id=n.id_documento_origen AND f.id_sucursal=n.id_sucursal
        JOIN erp_proveedores p ON p.id_empresa=n.id_empresa AND p.id=n.id_proveedor AND p.id=f.id_proveedor
        WHERE n.id_empresa=? AND n.id_sucursal=? AND n.id=? AND n.modulo='compras' AND n.tipo='notas-credito' AND n.anulado_at IS NULL
        AND f.modulo='compras' AND f.tipo='documentos' AND f.anulado_at IS NULL
        AND EXISTS(SELECT 1 FROM co_asientos a WHERE a.id_empresa=n.id_empresa AND a.origen='comercial.documento' AND a.id_origen=n.id AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id))
        AND EXISTS(SELECT 1 FROM com_lineas l WHERE l.id_empresa=n.id_empresa AND l.id_documento=n.id AND l.id_linea_recepcion IS NOT NULL)"),
        (contexto.empresa,contexto.sucursal,nota))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let prioridad=crate::modulos::comercial::PRIORIDAD_ESTADO_SRI;
    for documento in [origen,nota] {
        let estado:Option<String>=db.exec_first(format!("SELECT c.estado FROM com_sri_consultas c WHERE c.id_empresa=? AND c.id_documento=? ORDER BY {prioridad} LIMIT 1"),(contexto.empresa,documento))?;
        if matches!(estado.as_deref(),Some("ANULADO"|"PENDIENTE_ANULAR"|"VIGENCIA_NO_AUTORIZADO")) {
            return Err(Error::Conflicto("Revisa la vigencia fiscal de los documentos relacionados con la devolución."));
        }
    }
    let fiscal:Value=datos.as_deref().and_then(|v|serde_json::from_str(v).ok()).unwrap_or_default();
    let clave=fiscal["clave_acceso"].as_str().or_else(||aitrol::fiscal::clave_de_acceso(&numero_factura))
        .and_then(aitrol::fiscal::clave_de_acceso).filter(|clave|clave.get(8..10)==Some("01") && clave.get(10..23)==Some(ruc.as_str())
            && aitrol::fiscal::verificador(&clave[..48])==Some(clave.as_bytes()[48]-b'0'))
        .ok_or(Error::Conflicto("Registra la clave de acceso de la factura electrónica del proveedor antes de emitir la guía de devolución."))?;
    let serie=[&clave[24..27],&clave[27..30],&clave[30..39]].join("-");
    if (numero_factura!=serie && numero_factura!=clave) || !fecha_iso_valida(&fecha_factura) ||
        format!("{}{}{}",&fecha_factura[8..],&fecha_factura[5..7],&fecha_factura[..4])!=&clave[..8] {
        return Err(Error::Conflicto("La clave de acceso no coincide con la numeración y fecha de la compra."));
    }
    let destinatario=DestinoGuia{identificacion:Some(ruc),nombre:Some(nombre),motivo:"Devolución de mercadería a proveedor".into(),
        establecimiento:None,sustento:Some((serie,clave.to_owned(),fecha_factura))};
    Ok((numero,direccion.unwrap_or_default(),agrupar_despachos(db,contexto,nota,destinatario)?))
}

fn validar_despacho(db: &mut Conexion, contexto: Contexto, factura: u64) -> Result<(), Error> {
    let notas:Vec<String>=db.exec(
        "SELECT COALESCE(datos_factura,'null') FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id_documento_origen=?
         AND modulo='ventas' AND tipo='notas-credito' AND anulado_at IS NULL",
        (contexto.empresa,contexto.sucursal,factura))?;
    for nota in notas {
        let datos: Value = serde_json::from_str(&nota).unwrap_or_default();
        if datos["nota_credito_aplicada"] != "0"
            && !datos["nota_credito_reposiciones"]
                .as_array()
                .is_some_and(|v| v.is_empty())
        {
            return Err(Error::Conflicto(
                "La factura tiene devoluciones o ajustes de inventario. Revisa las cantidades antes de emitir otra guía.",
            ));
        }
    }
    Ok(())
}

pub(super) async fn formulario_venta(State(estado): State<Estado>,headers:HeaderMap,Path(registro):Path<String>,Query(consulta):Query<HashMap<String,String>>)->Response {
    formulario_despacho(estado,headers,registro,consulta,false).await
}
pub(super) async fn formulario_devolucion(State(estado): State<Estado>,headers:HeaderMap,Path(registro):Path<String>,Query(consulta):Query<HashMap<String,String>>)->Response {
    formulario_despacho(estado,headers,registro,consulta,true).await
}
async fn formulario_despacho(estado:Estado,headers:HeaderMap,registro:String,consulta:HashMap<String,String>,devolucion:bool)->Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,sesion|{
        let (permiso,base,etiqueta)=if devolucion {("compras.notas-credito.index","/compras/notas-credito","Devolución")} else {("ventas.documentos.index","/ventas/documentos","Factura")};
        if !sesion.cuenta.permiso(permiso,"leer") {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        let factura=id(&registro)?;
        let contexto=contexto(&sesion)?;
        let (numero,direccion,mut grupos)=if devolucion {devoluciones(db,contexto,factura)?} else {despachos(db,contexto,factura)?};
        let ruta=format!("{base}/{factura}/guia-remision");
        let bodega=consulta.get("bodega").and_then(|v|v.parse::<u64>().ok())
            .or_else(||(grupos.len()==1).then(||*grupos.keys().next().unwrap()));
        let mut html=format!(r#"<div class="container-fluid py-3"><a href="{base}/{factura}">Volver al documento</a>
            <h1 class="h3 mt-3">Guía de remisión</h1><p>{etiqueta} {}</p><div class="card"><div class="card-body">"#,e(&numero));
        let Some(bodega)=bodega else {
            html.push_str("<h2 class=\"h5\">Selecciona la bodega de salida</h2>");
            for (bodega,despacho) in grupos {
                write!(html,r#"<p><a class="btn btn-outline-primary" href="{ruta}?bodega={bodega}">{}{}</a></p>"#,
                    e(&despacho.bodega),if despacho.guia{" · Ver guía"}else{""}).unwrap();
            }
            html.push_str("</div></div></div>");
            return sesion.pagina(db,"Guía de remisión",super::MENU,&html);
        };
        let despacho=grupos.remove(&bodega).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if despacho.guia {
            return Ok(Redirect::to(&format!("{MOVIMIENTOS}/{}/guia-remision",despacho.ancla)).into_response());
        }
        if !devolucion { validar_despacho(db,contexto,factura)?; }
        let destinatario=&despacho.carga.destinatario;
        write!(html,"<h2 class=\"h5\">{} · {}</h2><p>{}</p><ul>",
            e(&despacho.bodega),e(destinatario.nombre.as_deref().unwrap_or_default()),e(destinatario.identificacion.as_deref().unwrap_or_default())).unwrap();
        for (codigo,nombre,cantidad) in &despacho.carga.productos {
            write!(html,"<li>{} · {} · {}.{:03}</li>",e(codigo),e(nombre),cantidad/1000,cantidad%1000).unwrap();
        }
        write!(html,r#"</ul><form method="post" action="{ruta}" class="row g-3"><input type="hidden" name="id_bodega" value="{bodega}">"#).unwrap();
        let (hoy,_)=fecha(db)?;
        campos_formulario(&mut html,[despacho.carga.direccion_establecimiento.unwrap_or_default(),direccion,String::new(),String::new(),String::new(),String::new()],hoy.clone(),hoy);
        html.push_str("</div></div></div>");
        sesion.pagina(db,"Guía de remisión",super::MENU,&html)
    }).await
}

pub(super) async fn guardar_venta(State(estado): State<Estado>,headers:HeaderMap,Path(registro):Path<String>,request:Request)->Response {
    guardar_despacho(estado,headers,registro,request,false).await
}
pub(super) async fn guardar_devolucion(State(estado): State<Estado>,headers:HeaderMap,Path(registro):Path<String>,request:Request)->Response {
    guardar_despacho(estado,headers,registro,request,true).await
}
async fn guardar_despacho(estado:Estado,headers:HeaderMap,registro:String,request:Request,devolucion:bool)->Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let config = (estado.fiscal.ambiente, estado.inicio_guia_remision);
    let proyecto = estado.raiz_proyecto.clone();
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),true,move|db,sesion|{
        if texto(&datos,"clase_destino",20)?.is_some() {
            return Err(Error::Campo("clase_destino","La guía de venta o devolución conserva el destinatario del documento original."));
        }
        let permiso=if devolucion {"compras.notas-credito.index"} else {"ventas.documentos.index"};
        if !sesion.cuenta.permiso(permiso,"leer") { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        let factura=id(&registro)?;
        let contexto=contexto(&sesion)?;
        let bodega=datos["id_bodega"].as_u64().or_else(||datos["id_bodega"].as_str()?.parse().ok())
            .ok_or(Error::Campo("id_bodega","Selecciona una bodega de salida."))?;
        let ancla=transaccion_empresa(db,contexto.empresa,|db|{
            let (_,_,mut grupos)=if devolucion {devoluciones(db,contexto,factura)?} else {despachos(db,contexto,factura)?};
            let despacho=grupos.remove(&bodega).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if !despacho.guia {
                if !devolucion { validar_despacho(db,contexto,factura)?; }
                emitir(db,contexto,despacho.ancla,config,Transporte::validar(&datos)?,despacho.carga,false,&proyecto)?;
            }
            Ok(despacho.ancla)
        })?;
        let ruta=format!("{MOVIMIENTOS}/{ancla}/guia-remision");
        Ok(if sesion.json {Json(json!({"message":"Guía electrónica generada.","modalUrl":ruta,"data":{"id":ancla}})).into_response()}
            else {Redirect::to(&ruta).into_response()})
    }).await
}

fn emitir(
    db: &mut Conexion,
    contexto: Contexto,
    id: u64,
    (ambiente_del_servidor, secuencial_inicial): (u8, u32),
    transporte: Transporte<'_>,
    carga: CargaGuia,
    existente: bool,
    proyecto: &Ruta,
) -> Result<(), Error> {
    let empresa = contexto.empresa;
    let (ruc, razon, comercial, direccion): (String, String, Option<String>, Option<String>) = db
        .exec_first(
            "SELECT ruc,razon_social,nombre_comercial,direccion FROM erp_empresas WHERE id=?",
            (empresa,),
        )?
        .ok_or(Error::Base)?;
    let direccion = direccion
        .as_deref()
        .filter(|valor| !valor.trim().is_empty());
    let dir_matriz = direccion
        .filter(|_| {
            !razon.trim().is_empty() && ruc.len() == 13 && ruc.bytes().all(|b| b.is_ascii_digit())
        })
        .ok_or(Error::Campo(
            "sri",
            "Completa el RUC, la razón social y la dirección matriz en la ficha de la empresa.",
        ))?;
    let (establecimiento, punto) = carga
        .establecimiento
        .as_deref()
        .zip(carga.punto.as_deref())
        .filter(|(estab, punto)| serie_valida(estab) && serie_valida(punto))
        .ok_or(Error::Campo(
            "sri",
            "Completa el establecimiento y punto de emisión SRI de la sucursal de origen.",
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
    let ambiente =
        crate::modulos::configuracion::empresas::ambiente_sri(db, empresa, ambiente_del_servidor)?;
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
        dir_establecimiento: carga
            .direccion_establecimiento
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(transporte.origen),
        ambiente,
        establecimiento,
        punto,
        secuencial,
    };
    let xml = xml(
        &documento,
        &fiscal,
        &transporte,
        &carga.destinatario,
        &carga.productos,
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
    let sql = if existente {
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

pub(in crate::modulos) fn ejemplo_certificacion(
    emisor:&crate::modulos::comercial::xml::Nodo<'_>,
    comprador:&crate::modulos::comercial::xml::Nodo<'_>,
    numero:&str,clave_sustento:&str,fecha_sustento:&str,hoy:&str,documento:&IdentidadElectronica,
)->Result<String,Error> {
    let clave=&documento.clave_acceso;
    let fiscal=Emisor{ruc:emisor.valor("ruc"),razon:emisor.valor("razonSocial"),comercial:None,dir_matriz:emisor.valor("dirMatriz"),
        dir_establecimiento:emisor.valor("dirMatriz"),ambiente:1,establecimiento:&clave[24..27],punto:&clave[27..30],
        secuencial:clave[30..39].parse().map_err(|_|Error::Base)?};
    let transporte=Transporte{origen:"DOMICILIO DE CERTIFICACION",destino:"DESTINO DE CERTIFICACION",nombre:emisor.valor("razonSocial"),
        identificacion:emisor.valor("ruc"),placa:"ABC1234".into(),ruta:"RECORRIDO DE CERTIFICACION",inicio:hoy,fin:hoy,tipo:"04",obligado:None,especial:None,aduanero:None};
    let destino=DestinoGuia{identificacion:Some(comprador.valor("identificacionComprador").into()),nombre:Some(comprador.valor("razonSocialComprador").into()),
        motivo:"PRUEBA CERTIFICACION - VENTA".into(),establecimiento:None,sustento:Some((numero.into(),clave_sustento.into(),fecha_sustento.into()))};
    xml(documento,&fiscal,&transporte,&destino,&[("CERT01".into(),"MERCADERIA DE CERTIFICACION".into(),1000)])
}

fn xml(
    documento: &IdentidadElectronica,
    fiscal: &Emisor<'_>,
    t: &Transporte<'_>,
    destino: &DestinoGuia,
    productos: &[(String, String, u64)],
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
            (
                "identificacionDestinatario",
                destino.identificacion.as_deref().unwrap_or(fiscal.ruc),
            ),
            (
                "razonSocialDestinatario",
                destino.nombre.as_deref().unwrap_or(fiscal.razon),
            ),
            ("dirDestinatario", t.destino),
            ("motivoTraslado", &destino.motivo),
            ("docAduaneroUnico", t.aduanero.unwrap_or_default()),
            (
                "codEstabDestino",
                destino.establecimiento.as_deref().unwrap_or_default(),
            ),
            ("ruta", t.ruta),
        ],
    )?;
    if let Some((numero, clave, fecha)) = &destino.sustento {
        campos(
            &mut xml,
            &[
                ("codDocSustento", "01"),
                ("numDocSustento", numero),
                ("numAutDocSustento", clave),
                ("fechaEmisionDocSustento", &fecha_xml(fecha)),
            ],
        )?;
    }
    xml.push_str("<detalles>");
    for (codigo, producto, cantidad) in productos {
        xml.push_str("<detalle>");
        let codigo = if codigo.chars().count() <= 25 {
            codigo.as_str()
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
        xml.push_str("</detalle>");
    }
    xml.push_str("</detalles></destinatario></destinatarios></guiaRemision>\n");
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
            aduanero: None,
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
        let destino = DestinoGuia {
            identificacion: None,
            nombre: None,
            motivo: "Traslado".into(),
            establecimiento: Some("003".into()),
            sustento: None,
        };
        xml(
            &documento,
            &fiscal,
            &transporte,
            &destino,
            &[("P01".into(), "Material".into(), 1000)],
        )
        .unwrap()
    }

    #[test]
    #[ignore = "requiere libxml2 local y los esquemas XSD del proyecto"]
    fn guia_de_traslado_cumple_xsd_1_1() {
        let xml = guia_prueba();
        let proyecto = Ruta::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        firma::validar_xml(proyecto, "guiaRemision", &xml, false).unwrap();
    }

    #[test]
    #[ignore = "requiere PostgreSQL local descartable aitrol_pruebas y libxml2"]
    fn guia_consignacion_custodia_y_dau_en_postgresql() {
        use crate::modulos::empresas::insertar_id;
        use super::super::traslados::{Traslado,registrar};
        let perfil=std::path::PathBuf::from(std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
        let valores=crate::nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(valores["DB_HOST"],"127.0.0.1");
        assert_eq!(valores["DB_DATABASE"],"aitrol_pruebas");
        let mut db=Conexion::abrir(crate::nativo::configurar_base(&valores).unwrap()).unwrap();
        assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
        let empresa=insertar_id(&mut db,"INSERT INTO erp_empresas(ruc,razon_social,direccion) VALUES ('9900000000001','Emisor de prueba','Matriz')",()).unwrap();
        let otra=insertar_id(&mut db,"INSERT INTO erp_empresas(ruc,razon_social,direccion) VALUES ('9900000000002','Otra empresa','Otra matriz')",()).unwrap();
        let actor=insertar_id(&mut db,"INSERT INTO users(id_empresa,name,email,password,is_admin) VALUES (?,'Usuario de prueba','guias@example.invalid','prueba',TRUE)",(empresa,)).unwrap();
        let sucursal=insertar_id(&mut db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre,establecimiento_sri,punto_emision_sri,direccion) VALUES (?,'M','Matriz','001','001','Origen')",(empresa,)).unwrap();
        let custodia=insertar_id(&mut db,"INSERT INTO erp_sucursales(id_empresa,codigo,nombre,direccion) VALUES (?,'C','Custodia externa','Destino')",(empresa,)).unwrap();
        let origen=insertar_id(&mut db,"INSERT INTO inv_bodegas(id_empresa,id_sucursal,codigo,nombre) VALUES (?,?,'M','Bodega matriz')",(empresa,sucursal)).unwrap();
        let destino=insertar_id(&mut db,"INSERT INTO inv_bodegas(id_empresa,id_sucursal,codigo,nombre) VALUES (?,?,'C','Mercadería en custodia')",(empresa,custodia)).unwrap();
        let producto=insertar_id(&mut db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad) VALUES (?,'P-01','Mercadería de prueba','UN')",(empresa,)).unwrap();
        db.exec_drop("INSERT INTO inv_existencias(id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (?,?,?,10000,100000)",(empresa,producto,origen)).unwrap();
        let (hoy,periodo)=fecha(&mut db).unwrap();
        db.exec_drop("INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,?,?,?)",(empresa,periodo.to_string(),format!("{periodo}-01-01"),format!("{periodo}-12-31"))).unwrap();
        db.exec_drop("INSERT INTO co_integraciones(id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,?,'{}','{}')",(empresa,&hoy)).unwrap();
        let cuenta=|db:&mut Conexion,codigo:&str,nombre:&str| insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,efectivo) VALUES (?,?,?,'activo',TRUE,FALSE)",(empresa,codigo,nombre)).unwrap();
        let cuenta_origen=cuenta(&mut db,"1.01","Inventario bodega");
        let cuenta_destino=cuenta(&mut db,"1.02","Inventario en custodia");
        let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (2,'9999900000001','Persona general')",()).unwrap();
        db.exec_drop("INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre) VALUES (?,?,'ruc','9999900000001','Consignatario de prueba')",(empresa,persona)).unwrap();
        let externa=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (2,'9999900000002','Persona del catálogo')",()).unwrap();
        db.exec_drop("INSERT INTO erp_proveedores(id_empresa,id_persona,tipo_identificacion,identificacion,nombre) VALUES (?,?,'ruc','9999900000002','Nombre privado otra empresa')",(otra,externa)).unwrap();
        assert_eq!(crate::modulos::personas::nombre_destinatario_guia(&mut db,empresa,"ruc","9999900000002").unwrap().as_deref(),Some("Persona del catálogo"));
        assert_eq!(crate::modulos::personas::nombre_destinatario_guia(&mut db,otra,"ruc","9999900000002").unwrap().as_deref(),Some("Nombre privado otra empresa"));
        let exhibicion=destino_traslado(&mut db,empresa,&json!({
            "clase_destino":"exhibicion","tipo_identificacion":"ruc","identificacion":"9999900000002","nombre":"Ignorar"
        }),"Material en exposición".into(),None).unwrap();
        assert_eq!(exhibicion.nombre.as_deref(),Some("Persona del catálogo"));
        assert!(exhibicion.motivo.contains("exhibición")&&exhibicion.establecimiento.is_none());
        let demostracion=destino_traslado(&mut db,empresa,&json!({
            "clase_destino":"demostracion","tipo_identificacion":"pasaporte","identificacion":"PRUEBA-001","nombre":"Destinatario nuevo"
        }),"Muestra de material".into(),None).unwrap();
        assert_eq!(demostracion.nombre.as_deref(),Some("Destinatario nuevo"));
        assert!(demostracion.motivo.contains("demostración")&&demostracion.establecimiento.is_none());
        let contexto=Contexto{empresa,sucursal,actor};
        let datos=json!({"tipo":"transferencia","id_bodega":origen,"id_bodega_destino":destino,"id_producto":producto,"cantidad":"2.500","motivo":"Custodia comercial","cuenta_origen":cuenta_origen,"cuenta_destino":cuenta_destino});
        let (id,repetido)=registrar(&mut db,contexto,&Traslado::validar(&datos).unwrap()).unwrap();
        assert!(!repetido);
        let pantalla=formulario(&mut db,contexto,id,None).unwrap();
        assert!(pantalla.contains("/personas/formularios/guia-destinatario")&&pantalla.contains("Documento aduanero único"));
        let mut transporte=json!({"direccion_origen":"Origen","direccion_destino":"Custodia","transportista":"Transportista de prueba","identificacion_transportista":"0912345678","placa":"ABC1234","ruta":"Origen a destino","fecha_inicio":hoy,"fecha_fin":hoy,"tipo_transportista":"05","clase_destino":"consignacion","tipo_identificacion":"ruc","identificacion":"9999900000001","nombre":"Nombre a resolver","documento_aduanero":"DAU-PRUEBA-001"});
        let proyecto=Ruta::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let emitida=|db:&mut Conexion| db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=?",(empresa,id)).unwrap().unwrap();
        transporte["identificacion"]=json!("123");
        assert!(matches!(generar(&mut db,contexto,id,(1,1),Transporte::validar(&transporte).unwrap(),&transporte,proyecto),Err(Error::Campo("identificacion",_))));
        assert_eq!(emitida(&mut db),0);
        transporte["identificacion"]=json!("9999900000001");
        let contexto_destino=Contexto{empresa,sucursal:custodia,actor};
        assert!(generar(&mut db,contexto_destino,id,(1,1),Transporte::validar(&transporte).unwrap(),&transporte,proyecto).is_err());
        assert_eq!(emitida(&mut db),0);
        generar(&mut db,contexto,id,(1,1),Transporte::validar(&transporte).unwrap(),&transporte,proyecto).unwrap();
        let (numero,documento):(String,String)=db.exec_first("SELECT numero_sri,xml_generado FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=?",(empresa,id)).unwrap().unwrap();
        assert!(numero.starts_with("001-001-"));
        let raiz=crate::modulos::comercial::xml::leer(&documento).unwrap();
        let destinatario=raiz.hijo("destinatarios").unwrap().hijo("destinatario").unwrap();
        assert_eq!(destinatario.valor("razonSocialDestinatario"),"Consignatario de prueba");
        assert_eq!(destinatario.valor("identificacionDestinatario"),"9999900000001");
        assert_eq!(destinatario.valor("docAduaneroUnico"),"DAU-PRUEBA-001");
        assert!(destinatario.valor("codEstabDestino").is_empty());
        assert!(destinatario.valor("motivoTraslado").contains("consignación"));
        assert_eq!(destinatario.hijo("detalles").unwrap().hijo("detalle").unwrap().valor("cantidad"),"2.500");
        let pdf=super::super::guia_pdf::generar(&documento,None,"PENDIENTE_FIRMA").unwrap();
        assert!(pdf.windows(b"DAU-PRUEBA-001".len()).any(|v|v==b"DAU-PRUEBA-001"));
        generar(&mut db,contexto,id,(1,1),Transporte::validar(&transporte).unwrap(),&transporte,proyecto).unwrap();
        assert_eq!(emitida(&mut db),1);
        assert_eq!(db.exec_first::<String,_>("SELECT numero_sri FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=?",(empresa,id)).unwrap().as_deref(),Some(numero.as_str()));
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_bodega=? AND id_producto=?",(empresa,origen,producto)).unwrap(),Some(7500));
        assert_eq!(db.exec_first::<u64,_>("SELECT cantidad FROM inv_existencias WHERE id_empresa=? AND id_bodega=? AND id_producto=?",(empresa,destino,producto)).unwrap(),Some(2500));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_operaciones WHERE id_empresa=?",(empresa,)).unwrap(),Some(1));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=?",(empresa,)).unwrap(),Some(1));
        assert_eq!(db.exec_first::<(u64,u64),_>("SELECT CAST(SUM(debe) AS BIGINT),CAST(SUM(haber) AS BIGINT) FROM co_lineas WHERE id_empresa=?",(empresa,)).unwrap(),Some((2500,2500)));
    }

    #[test]
    #[ignore = "requiere libxml2, OpenSSL 3 y PHP de referencia para verificar la firma de prueba"]
    fn guia_firmada_nativa_verifica_las_tres_referencias() {
        let proyecto = Ruta::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let xml = guia_prueba()
            .replace(
                "<guiaRemision id=",
                "<guiaRemision xmlns:prueba=\"urn:aitrol:prueba\" id=",
            )
            .replace("Material", "Material &amp; café");
        firma::verificar_motor_prueba(proyecto, "guiaRemision", &xml);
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
    html.push_str(r#"<details class="col-12 border rounded p-3">
        <summary class="fw-semibold">Destinatario externo (opcional)</summary>
        <div class="row g-3 mt-1"><label class="col-md-6">Motivo especial
        <select name="clase_destino" class="form-select"><option value="">Traslado interno entre bodegas</option>
        <option value="consignacion">Consignación sin ICE</option><option value="exhibicion">Exhibición</option><option value="demostracion">Demostración</option></select></label>
        <label class="col-md-6">Tipo de identificación del destinatario<select name="tipo_identificacion" class="form-select">
        <option value="">Selecciona si es externo</option><option value="ruc">RUC</option><option value="cedula">Cédula</option><option value="pasaporte">Pasaporte</option></select></label>
        <div class="col-md-6"><label class="form-label" for="guia-destinatario-id">Identificación del destinatario</label>
        <div data-selector-persona="/personas/formularios/guia-destinatario" data-persona-permitir-existente data-persona-uso-documento>
        <input id="guia-destinatario-id" name="identificacion" class="form-control" maxlength="20" autocomplete="off" data-identificacion-persona>
        <div class="list-group mt-1" data-persona-resultados hidden></div><small class="text-body-secondary" data-persona-estado hidden></small></div></div>
        <label class="col-md-6">Nombre o razón social<input name="nombre" maxlength="300" class="form-control"></label>
        <p class="form-text mb-0">En consignación, exhibición o demostración, selecciona la bodega que controla las existencias en custodia y registra al destinatario externo.</p></div></details>"#);
    campos_formulario(
        &mut html,
        [salida, llegada, nombre, identificacion, placa, ruta],
        inicio,
        fin,
    );
    html.push_str("</div></div></div>");
    Ok(html)
}

fn campos_formulario(html: &mut String, valores: [String; 6], inicio: String, fin: String) {
    for ((campo, etiqueta, max), valor) in CAMPOS.into_iter().zip(valores) {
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
        <label class="col-md-6">Documento aduanero único (cuando corresponda)<input class="form-control" name="documento_aduanero" maxlength="20"></label>
        <div class="col-12"><button class="btn btn-primary" type="submit">Generar XML</button></div></form>"#);
}
