use super::{compra, dominio::Ambito, sri, xml};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            empresas::{ambiente_sri, firma},
            persistencia::marca,
        },
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
const PERMISO: &str = "compras.notas-credito.index";
const RUTA: &str = "/compras/notas-credito";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/compras/notas-credito/importar",
            get(formulario)
                .post(importar)
                .layer(DefaultBodyLimit::max(3 * 1024 * 1024)),
        )
        .route("/compras/notas-credito/importar/opciones", get(opciones))
        .route("/compras/notas-credito/importar/cuentas/{id}", get(cuentas))
        .route("/compras/notas-credito/{id}/xml", get(descargar))
}
fn ambito(db: &mut Conexion, s: &Sesion) -> Result<Ambito, Error> {
    if !s.cuenta.permiso("compras.documentos.index", "leer") {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(Ambito {
        empresa: s.empresa,
        sucursal: s.sucursal()?,
        periodo: s.periodo(db)?,
    })
}
async fn formulario(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}">Volver a notas de crédito</a><h1>Importar nota de crédito recibida</h1><p>Período {} · USD</p></div></header>
          <section class="factura-seccion"><h2><i class="bi bi-file-earmark-code"></i> Comprobante electrónico del proveedor</h2><form method="post" action="{RUTA}/importar" enctype="multipart/form-data" data-nota-credito-importar>
          <div class="alert alert-danger" role="alert" data-nota-credito-error hidden></div><div class="row g-3">
          <label class="col-12">Factura de sustento<select required name="id_documento_origen" class="form-select mt-2" data-select2-url="{RUTA}/importar/opciones" data-select2-min="0" data-select2-placeholder="Buscar factura o proveedor"><option value=""></option></select></label>
          <label class="col-md-6">XML autorizado<input type="file" name="xml" accept=".xml,application/xml,text/xml" class="form-control mt-2"></label>
          <label class="col-md-6">Clave de acceso del SRI<input name="clave_acceso" maxlength="49" inputmode="numeric" pattern="[0-9]{{49}}" class="form-control mt-2"></label>
          <div class="col-12" data-nc-distribucion hidden><h3 class="h6">Distribución contable del crédito</h3><p class="small text-body-secondary">Si el crédito es parcial, indica el importe sin IVA que corresponde a cada cuenta del asiento original.</p><div data-nc-cuentas class="row g-2"></div></div>
          <div class="col-12"><p class="form-text">Usa una de las dos opciones. Para mercadería, vincula primero la devolución registrada con el mismo número. Para compras de servicios, Aitrol aplica el ajuste a las cuentas del asiento original.</p><button class="btn btn-primary" type="submit"><i class="bi bi-download me-1"></i>Importar y contabilizar</button></div></div></form></section></div></main>"#,a.periodo);
        s.pagina(db,"Nota de crédito recibida",PERMISO,&html)
    }).await
}
async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let (patron,salto,inicial)=crate::modulos::selectores::consulta(&q).ok_or(Error::Campo("q","Revisa la búsqueda."))?;
        let filas:Vec<(u64,String)>=db.exec("SELECT id,CONCAT(numero,' · ',tercero) FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo='compras' AND tipo='documentos' AND anulado_at IS NULL AND id_proveedor IS NOT NULL AND (LOWER(numero) LIKE ? ESCAPE '!' OR LOWER(tercero) LIKE ? ESCAPE '!') ORDER BY fecha DESC,id DESC LIMIT 21 OFFSET ?",(a.empresa,a.sucursal,&patron,&patron,salto))?;
        Ok(crate::modulos::selectores::respuesta_catalogo(filas,inicial))
    }).await
}

async fn cuentas(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>)->Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let existe=db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='documentos' AND anulado_at IS NULL",(a.empresa,a.sucursal,id))?.is_some();
        if !existe { return Err(Error::Estado(StatusCode::NOT_FOUND)); }
        let filas:Vec<(u64,String,String,u64)>=db.exec("SELECT l.id_cuenta,c.codigo,c.nombre,SUM(l.debe) FROM co_asientos a
            JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id
            JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta
            WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? AND c.clase IN ('gasto','costo') AND l.debe>0 AND l.haber=0
            GROUP BY l.id_cuenta,c.codigo,c.nombre ORDER BY c.codigo",(a.empresa,id))?;
        let mut disponibles=filas.iter().map(|(id,_,_,debe)|(*id,*debe)).collect();
        restar_creditos(db,a.empresa,id,&mut disponibles)?;
        let cuentas=filas.into_iter().map(|(id,codigo,nombre,_)|json!({"id":id.to_string(),"codigo":codigo,"nombre":nombre,"disponible":format!("{}.{:02}",disponibles[&id]/100,disponibles[&id]%100)})).collect::<Vec<_>>();
        Ok(Json(json!({"data":cuentas})).into_response())
    }).await
}

fn restar_creditos(db:&mut Conexion,empresa:u64,origen:u64,gastos:&mut BTreeMap<u64,u64>)->Result<(),Error> {
    let filas:Vec<(u64,u64,u64)>=db.exec("SELECT l.id_cuenta,SUM(l.debe),SUM(l.haber)
        FROM com_documentos n JOIN co_asientos a ON a.id_empresa=n.id_empresa AND a.id_origen=n.id AND a.origen='comercial.documento'
        JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id
        JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta
        WHERE n.id_empresa=? AND n.id_documento_origen=? AND n.modulo='compras' AND n.tipo='notas-credito' AND n.anulado_at IS NULL
        AND c.clase IN ('gasto','costo') GROUP BY l.id_cuenta",(empresa,origen))?;
    for (cuenta,debe,haber) in filas {
        let disponible=gastos.get_mut(&cuenta).ok_or(Error::Conflicto("Una nota previa afecta una cuenta distinta del asiento original."))?;
        if debe!=0 || haber>*disponible { return Err(Error::Conflicto("Revisa la distribución de las notas de crédito anteriores.")); }
        *disponible-=haber;
    }
    Ok(())
}

fn distribuir(gastos:&BTreeMap<u64,u64>,base:u64,datos:&Value)->Result<BTreeMap<u64,u64>,Error> {
    if base==0 { return Ok(BTreeMap::new()); }
    let invalida=||Error::Campo("distribucion","Distribuye exactamente la base sin IVA entre las cuentas disponibles del asiento original.");
    let valor;
    let datos=if let Some(texto)=datos.as_str() {
        valor=serde_json::from_str::<Value>(texto).map_err(|_|invalida())?;
        &valor
    } else {datos};
    let distribucion=if datos.is_null() || datos.as_object().is_some_and(|v|v.is_empty()) {
        if gastos.values().sum::<u64>()==base { return Ok(gastos.clone()); }
        let mut cuentas=gastos.iter().filter(|(_,disponible)|**disponible>0);
        if let Some((cuenta,disponible))=cuentas.next() {
            if cuentas.next().is_none() && *disponible>=base { return Ok(BTreeMap::from([(*cuenta,base)])); }
        }
        return Err(invalida());
    } else {datos.as_object().ok_or_else(invalida)?};
    let mut importes=BTreeMap::new();
    for (cuenta,importe) in distribucion {
        let cuenta=cuenta.parse::<u64>().map_err(|_|invalida())?;
        let importe=compra::numero(Some(importe),2).ok_or_else(invalida)?;
        if importe>*gastos.get(&cuenta).ok_or_else(invalida)? || importes.insert(cuenta,importe).is_some() { return Err(invalida()); }
    }
    if importes.values().try_fold(0u64,|suma,importe|suma.checked_add(*importe))!=Some(base) { return Err(invalida()); }
    Ok(importes)
}

fn clave_valida(clave: &str) -> bool {
    aitrol::fiscal::clave_de_acceso(clave).is_some()
        && &clave[8..10] == "04"
        && matches!(clave.as_bytes()[23], b'1' | b'2')
        && clave.as_bytes()[47] == b'1'
        && aitrol::fiscal::verificador(&clave[..48]) == Some(clave.as_bytes()[48] - b'0')
}
fn fecha_xml(fecha: &str) -> String {
    format!("{}/{}/{}", &fecha[8..], &fecha[5..7], &fecha[..4])
}
fn fecha_clave(clave: &str) -> String {
    format!("{}-{}-{}", &clave[4..8], &clave[2..4], &clave[..2])
}
fn numero_clave(clave: &str) -> String {
    format!("{}-{}-{}", &clave[24..27], &clave[27..30], &clave[30..39])
}
fn invalida() -> Error {
    Error::Campo(
        "xml",
        "El XML, la clave o los datos de la nota no coinciden con una nota de crédito válida de la factura seleccionada.",
    )
}
fn importe(nodo: &xml::Nodo<'_>, campo: &str) -> Result<u64, Error> {
    compra::numero(Some(&json!(nodo.valor(campo))), 2)
        .filter(|n| *n <= 10_000_000_000)
        .ok_or_else(invalida)
}
struct Nota {
    clave: String,
    numero: String,
    fecha: String,
    sustento: String,
    fecha_sustento: String,
    comprador: String,
    motivo: String,
    base: u64,
    iva: u64,
    total: u64,
    impuestos: Vec<(u64, u64, u64)>,
}
fn leer(contenido: &str, estado: &Estado) -> Result<Nota, Error> {
    let autorizacion = xml::leer(contenido).map_err(|_| invalida())?;
    let clave = autorizacion.valor("numeroAutorizacion");
    if autorizacion.nombre() != "autorizacion"
        || autorizacion.valor("estado") != "AUTORIZADO"
        || autorizacion.valor("fechaAutorizacion").is_empty()
        || !clave_valida(clave)
    {
        return Err(invalida());
    }
    let comprobante = autorizacion.valor("comprobante");
    let nota = xml::leer(comprobante).map_err(|_| invalida())?;
    firma::validar_xml(&estado.raiz_proyecto, "notaCredito", comprobante, true)?;
    let em = nota.hijo("infoTributaria").ok_or_else(invalida)?;
    let info = nota.hijo("infoNotaCredito").ok_or_else(invalida)?;
    let fecha = fecha_clave(clave);
    if nota.nombre() != "notaCredito"
        || em.valor("claveAcceso") != clave
        || em.valor("ruc") != &clave[10..23]
        || em.valor("codDoc") != "04"
        || em.valor("ambiente") != &clave[23..24]
        || em.valor("tipoEmision") != "1"
        || em.valor("estab") != &clave[24..27]
        || em.valor("ptoEmi") != &clave[27..30]
        || em.valor("secuencial") != &clave[30..39]
        || !aitrol::fiscal::fecha_iso_valida(&fecha)
        || info.valor("fechaEmision") != fecha_xml(&fecha)
        || info.valor("codDocModificado") != "01"
    {
        return Err(invalida());
    }
    let base = importe(info, "totalSinImpuestos")?;
    let total = importe(info, "valorModificacion")?;
    let iva = total.checked_sub(base).ok_or_else(invalida)?;
    if base == 0 || total == 0 {
        return Err(invalida());
    }
    let mut impuestos = Vec::new();
    for impuesto in &info.hijo("totalConImpuestos").ok_or_else(invalida)?.hijos {
        if impuesto.nombre() != "totalImpuesto" || impuesto.valor("codigo") != "2" {
            return Err(Error::Campo(
                "xml",
                "Revisa los tributos distintos del IVA antes de importar.",
            ));
        }
        let codigo = impuesto
            .valor("codigoPorcentaje")
            .parse::<u64>()
            .map_err(|_| invalida())?;
        impuestos.push((
            codigo,
            importe(impuesto, "baseImponible")?,
            importe(impuesto, "valor")?,
        ));
    }
    if impuestos.is_empty()
        || impuestos.len() > 100
        || impuestos.iter().map(|l| l.1).sum::<u64>() != base
        || impuestos.iter().map(|l| l.2).sum::<u64>() != iva
    {
        return Err(invalida());
    }
    let detalles = nota.hijo("detalles").ok_or_else(invalida)?;
    let mut sumas = (0_u64, 0_u64);
    let mut impuestos_detalle = std::collections::BTreeMap::<u64, (u64, u64)>::new();
    for linea in &detalles.hijos {
        let subtotal = importe(linea, "precioTotalSinImpuesto")?;
        let mut impuesto = 0;
        let mut base_impuesto = 0;
        for l in &linea.hijo("impuestos").ok_or_else(invalida)?.hijos {
            if l.valor("codigo") != "2" {
                return Err(invalida());
            }
            let codigo = l
                .valor("codigoPorcentaje")
                .parse::<u64>()
                .map_err(|_| invalida())?;
            let (base, valor) = (importe(l, "baseImponible")?, importe(l, "valor")?);
            let acumulado = impuestos_detalle.entry(codigo).or_default();
            acumulado.0 += base;
            acumulado.1 += valor;
            base_impuesto += base;
            impuesto += valor;
        }
        if base_impuesto != subtotal {
            return Err(invalida());
        }
        sumas.0 += subtotal;
        sumas.1 += impuesto;
    }
    let mut impuestos_cabecera = std::collections::BTreeMap::<u64, (u64, u64)>::new();
    for (codigo, base, valor) in &impuestos {
        let acumulado = impuestos_cabecera.entry(*codigo).or_default();
        acumulado.0 += base;
        acumulado.1 += valor;
    }
    if detalles.hijos.is_empty()
        || detalles.hijos.len() > 100
        || sumas != (base, iva)
        || impuestos_cabecera != impuestos_detalle
    {
        return Err(invalida());
    }
    let motivo = info.valor("motivo").to_owned();
    if motivo.trim().is_empty() {
        return Err(invalida());
    }
    Ok(Nota {
        clave: clave.into(),
        numero: numero_clave(clave),
        fecha,
        sustento: info.valor("numDocModificado").into(),
        fecha_sustento: info.valor("fechaEmisionDocSustento").into(),
        comprador: info.valor("identificacionComprador").into(),
        motivo,
        base,
        iva,
        total,
        impuestos,
    })
}

async fn importar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    solicitud: Request,
) -> Response {
    let datos = match crate::modulos::contabilidad::api::documento(solicitud).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let config = estado.clone();
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),true,move|db,s|{
        let a=ambito(db,&s)?;
        let id=administracion::entero(&datos["id_documento_origen"]).filter(|id|*id>0).ok_or(Error::Campo("id_documento_origen","Selecciona una factura de compra."))?;
        let ruc_proveedor:String=db.exec_first("SELECT p.identificacion FROM com_documentos d JOIN erp_proveedores p ON p.id_empresa=d.id_empresa AND p.id=d.id_proveedor WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=? AND d.modulo='compras' AND d.tipo='documentos' AND d.anulado_at IS NULL",(a.empresa,a.sucursal,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let clave=datos["clave_acceso"].as_str().map(str::trim).filter(|v|!v.is_empty());
        let archivo=datos["xml"].as_str().filter(|v|!v.is_empty()).map(str::to_owned).or_else(||{
            let archivo=&datos["xml"];
            archivo["nombre"].as_str().filter(|n|n.to_ascii_lowercase().ends_with(".xml"))?;
            String::from_utf8(STANDARD.decode(archivo["base64"].as_str()?).ok()?).ok().filter(|v|!v.is_empty())
        });
        let (xml,consulta)=match (clave,archivo){
            (Some(clave),None) if clave_valida(clave)&&clave[10..23]==ruc_proveedor&&clave.as_bytes()[23]==b'0'+ambiente_sri(db,a.empresa,config.fiscal.ambiente)?=>{
                let resultado=sri::consultar(clave,"notaCredito",#[cfg(test)] config.sri_simulado.as_deref());
                let xml=resultado.xml.clone().ok_or_else(||Error::CampoDetallado("clave_acceso".into(),resultado.mensajes.join(" ")))?;
                (xml,Some(resultado))
            }
            (None,Some(xml)) if xml.len()<=1024*1024=>(xml,None),
            _=>return Err(Error::Campo("xml","Selecciona un XML autorizado o ingresa su clave de acceso de 49 dígitos."))
        };
        let nota=leer(&xml,&config)?;
        let (hoy,_)=fecha(db)?;
        let registrado=db.escritura(|db|registrar(db,&a,s.cuenta.usuario.id,id,&hoy,&nota,&xml,consulta.as_ref(),&config,&datos["distribucion"]))?;
        Ok(if s.json{Json(json!({"message":"Nota de crédito recibida registrada.","data":{"id":registrado}})).into_response()}else{Redirect::to(&format!("{RUTA}/{registrado}")).into_response()})
    }).await
}

fn registrar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    origen: u64,
    hoy: &str,
    nota: &Nota,
    contenido: &str,
    consulta: Option<&sri::Resultado>,
    estado: &Estado,
    distribucion: &Value,
) -> Result<u64, Error> {
    let convertir = super::recepcion::compatibilidad;
    compra::bloquear_contexto(db, a).map_err(convertir)?;
    if super::importaciones_compra_datos::documento_vinculado(db, a.empresa, origen)? {
        return Err(Error::Conflicto(
            "La factura está vinculada a una importación de compras.",
        ));
    }
    let texto = db.sql("CHAR", "TEXT");
    let (numero,fecha_factura,proveedor,tercero,base,iva,total,identificacion): (String,String,u64,String,u64,u64,u64,String)=db.exec_first(format!("SELECT d.numero,CAST(d.fecha AS {texto}),d.id_proveedor,d.tercero,d.subtotal,d.impuesto,d.total,p.identificacion FROM com_documentos d JOIN erp_proveedores p ON p.id=d.id_proveedor AND p.id_empresa=d.id_empresa WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=? AND d.modulo='compras' AND d.tipo='documentos' AND d.anulado_at IS NULL FOR UPDATE"),(a.empresa,a.sucursal,origen))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let numero = aitrol::fiscal::numero_de_compra(&numero).unwrap_or(numero);
    let ruc: String = db
        .exec_first("SELECT ruc FROM erp_empresas WHERE id=?", (a.empresa,))?
        .ok_or(Error::Base)?;
    if numero.replace('-', "") != nota.sustento.replace('-', "")
        || fecha_xml(&fecha_factura) != nota.fecha_sustento
        || nota.fecha < fecha_factura
        || nota.fecha.as_str() > hoy
        || nota.fecha[..4].parse() != Ok(a.periodo)
        || identificacion != nota.clave[10..23]
        || (nota.comprador != ruc && format!("{}001", nota.comprador) != ruc)
        || nota.clave.as_bytes()[23] != b'0' + ambiente_sri(db, a.empresa, estado.fiscal.ambiente)?
    {
        return Err(invalida());
    }
    let previa:Option<(u64,Option<u64>,String,u64,u64,u64,bool,Option<String>)>=db.exec_first(format!("SELECT id,id_documento_origen,CAST(fecha AS {texto}),subtotal,impuesto,total,anulado_at IS NOT NULL,datos_factura FROM com_documentos WHERE id_empresa=? AND modulo='compras' AND tipo='notas-credito' AND emisor=? AND numero=? FOR UPDATE"),(a.empresa,proveedor,&nota.numero))?;
    let marca = marca(db);
    let documento = if let Some((id, sustento, fecha, base, iva, total, anulada, datos)) = previa {
        if anulada
            || sustento != Some(origen)
            || fecha != nota.fecha
            || (base, iva, total) != (nota.base, nota.iva, nota.total)
        {
            return Err(Error::Conflicto(
                "El número ya está registrado con una devolución diferente.",
            ));
        }
        let anterior: Value =
            serde_json::from_str(datos.as_deref().unwrap_or("{}")).map_err(|_| Error::Base)?;
        if anterior["clave_acceso"]
            .as_str()
            .is_some_and(|c| c != nota.clave)
        {
            return Err(invalida());
        }
        if !db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM co_asientos a WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id))",(a.empresa,id))?.unwrap_or_default(){return Err(Error::Conflicto("La devolución debe tener su asiento contable vigente."));}
        if anterior["xml_recibido"].is_string()
            && (consulta.is_none()
                || anterior["estado_nota_credito_recibida"] == "Autorizada en el SRI")
        {
            return Ok(id);
        }
        id
    } else {
        if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM com_lineas l LEFT JOIN inv_productos p ON p.id_empresa=l.id_empresa AND p.id=l.id_producto WHERE l.id_empresa=? AND l.id_documento=? AND (l.id_operacion IS NOT NULL OR p.tipo_producto='producto'))",(a.empresa,origen))?==Some(true){
            return Err(Error::Conflicto("Registra la devolución física desde la factura antes de vincular esta nota electrónica."));
        }
        let previas:Vec<(u64,u64,u64)>=db.exec("SELECT subtotal,impuesto,total FROM com_documentos WHERE id_empresa=? AND id_documento_origen=? AND modulo='compras' AND tipo='notas-credito' AND anulado_at IS NULL FOR UPDATE",(a.empresa,origen))?;
        if previas.iter().map(|l| l.0).sum::<u64>() + nota.base > base
            || previas.iter().map(|l| l.1).sum::<u64>() + nota.iva > iva
        {
            return Err(Error::Conflicto(
                "La nota supera la base o el IVA pendiente de acreditar.",
            ));
        }
        let (retenciones,debitos):(Option<u64>,Option<u64>)=db.exec_first("SELECT SUM(CASE WHEN tipo='retenciones' THEN total ELSE 0 END),SUM(CASE WHEN tipo='notas-debito' THEN total ELSE 0 END) FROM com_documentos WHERE id_empresa=? AND id_documento_origen=? AND modulo='compras' AND anulado_at IS NULL",(a.empresa,origen))?.unwrap_or_default();
        if u128::from(retenciones.unwrap_or_default())
            + u128::from(nota.total)
            + previas.iter().map(|l| u128::from(l.2)).sum::<u128>()
            > u128::from(total) + u128::from(debitos.unwrap_or_default())
        {
            return Err(Error::Conflicto(
                "La nota excede el saldo después de retenciones y ajustes vigentes.",
            ));
        }
        let reglas = compra::reglas_contables(db, a.empresa, &nota.fecha).map_err(convertir)?;
        let asientos:Vec<(u64,String,u64,u64)>=db.exec("SELECT l.id_cuenta,c.clase,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id) ORDER BY l.id",(a.empresa,origen))?;
        let proveedores = asientos
            .iter()
            .filter(|l| l.1 == "pasivo" && l.3 == total && l.2 == 0)
            .map(|l| l.0)
            .collect::<Vec<_>>();
        if proveedores.len() != 1 {
            return Err(Error::Campo(
                "contabilidad",
                "Revisa la cuenta por pagar del asiento original.",
            ));
        }
        let cuenta_iva = compra::id_regla(&reglas["impuesto_compras"]);
        let mut gastos = std::collections::BTreeMap::new();
        for (cuenta, clase, debe, haber) in &asientos {
            if *debe == 0 {
                continue;
            }
            if *haber != 0 {
                return Err(Error::Campo(
                    "contabilidad",
                    "Revisa las partidas del asiento original.",
                ));
            }
            if Some(*cuenta) == cuenta_iva && clase == "activo" {
                continue;
            }
            if !matches!(clase.as_str(), "gasto" | "costo") {
                return Err(Error::Campo(
                    "contabilidad",
                    "La nota requiere revisión de las cuentas de activos o inventario de la compra.",
                ));
            }
            *gastos.entry(*cuenta).or_insert(0_u64) += *debe;
        }
        if gastos.values().sum::<u64>() != base
            || gastos.is_empty()
            || (iva > 0
                && !asientos
                    .iter()
                    .any(|l| Some(l.0) == cuenta_iva && l.2 == iva && l.3 == 0))
        {
            return Err(Error::Campo(
                "contabilidad",
                "Las cuentas del asiento original no coinciden con la factura.",
            ));
        }
        restar_creditos(db,a.empresa,origen,&mut gastos)?;
        if gastos.values().sum::<u64>() != base-previas.iter().map(|l|l.0).sum::<u64>() {
            return Err(Error::Conflicto("Las notas anteriores no concilian con el saldo de las cuentas de origen."));
        }
        let mut partidas = vec![(proveedores[0], nota.total, 0)];
        for (cuenta, importe) in distribuir(&gastos,nota.base,distribucion)? {
            if importe>0 { partidas.push((cuenta,0,importe)); }
        }
        if nota.iva > 0 {
            partidas.push((cuenta_iva.ok_or(Error::Base)?, 0, nota.iva));
        }
        let descripcion = nota.motivo.chars().take(500).collect::<String>();
        let doc = insertar_id(
            db,
            &format!(
                "INSERT INTO com_documentos(id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_proveedor,tercero,fecha,id_documento_origen,subtotal,impuesto,total,observacion,id_usuario_creacion,created_at,updated_at) VALUES (?,?,'compras','notas-credito',?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"
            ),
            mysql::Params::Positional(vec![
                a.empresa.into(),
                a.sucursal.into(),
                (&nota.numero).into(),
                proveedor.into(),
                proveedor.into(),
                tercero.into(),
                (&nota.fecha).into(),
                origen.into(),
                nota.base.into(),
                nota.iva.into(),
                nota.total.into(),
                (&descripcion).into(),
                usuario.into(),
            ]),
        )?;
        let linea = descripcion.chars().take(255).collect::<String>();
        let tarifas = super::venta::tarifas(db, a.empresa, &fecha_factura).map_err(convertir)?;
        for (codigo, base, iva) in &nota.impuestos {
            let tasa = tarifas.get(codigo).map(|t| t * 100).ok_or_else(invalida)?;
            db.exec_drop("INSERT INTO com_lineas(id_empresa,id_documento,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,1000,?,?,?,?,?)",(a.empresa,doc,&linea,base*100,tasa,base,iva,base+iva))?;
        }
        compra::publicar_asiento(
            db,
            a.empresa,
            usuario,
            doc,
            &nota.fecha,
            &format!("Nota de crédito recibida · {}", nota.numero),
            partidas,
        )
        .map_err(convertir)?;
        doc
    };
    let mut fiscal: Value = db
        .exec_first::<String, _>(
            "SELECT COALESCE(datos_factura,'{}') FROM com_documentos WHERE id_empresa=? AND id=?",
            (a.empresa, documento),
        )?
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|_| Error::Base)?
        .unwrap_or_else(|| json!({}));
    if !fiscal.is_object() {
        fiscal = json!({});
    }
    fiscal["clave_acceso"] = json!(nota.clave);
    fiscal["xml_recibido"] = json!(contenido);
    fiscal["ambiente"] = json!(&nota.clave[23..24]);
    fiscal["usuario_importacion_xml"] = json!(usuario);
    fiscal["fecha_importacion_xml"] = json!(hoy);
    if consulta.is_some() || fiscal["estado_nota_credito_recibida"] != "Autorizada en el SRI" {
        fiscal["estado_nota_credito_recibida"] = json!(if consulta.is_some() {
            "Autorizada en el SRI"
        } else {
            "XML recibido"
        });
    }
    db.exec_drop(&format!("UPDATE com_documentos SET datos_factura=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(fiscal.to_string(),a.empresa,documento))?;
    if let Some(consulta) = consulta {
        let existe=db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND estado='AUTORIZADO' AND xml_autorizado IS NOT NULL)",(a.empresa,documento))?.unwrap_or_default();
        if !existe {
            let respuestas = Value::Array(
                consulta
                    .intercambios
                    .iter()
                    .map(sri::Intercambio::json)
                    .collect(),
            )
            .to_string();
            db.exec_drop(&format!("INSERT INTO com_sri_consultas(id_empresa,id_documento,id_usuario,estado,mensajes,respuestas_sri,xml_autorizado,created_at) VALUES (?,?,?,'AUTORIZADO',?,?,?,{marca})"),(a.empresa,documento,usuario,json!(consulta.mensajes).to_string(),respuestas,contenido))?;
        }
    }
    Ok(documento)
}
async fn descargar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let datos:String=db.exec_first("SELECT datos_factura FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='notas-credito' AND datos_factura IS NOT NULL",(s.empresa,s.sucursal()?,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let datos:Value=serde_json::from_str(&datos).map_err(|_|Error::Base)?;
        let xml=datos["xml_recibido"].as_str().ok_or(Error::Estado(StatusCode::NOT_FOUND))?.to_owned();
        Ok(([(header::CONTENT_TYPE,"application/xml"),(header::CACHE_CONTROL,"private, no-store"),(header::CONTENT_DISPOSITION,"attachment; filename=nota-credito-recibida.xml")],xml).into_response())
    }).await
}

#[cfg(test)]
mod pruebas_distribucion {
    use super::*;
    #[test]
    fn credito_parcial_distribuido_por_cuenta() {
        let gastos=BTreeMap::from([(10,350),(20,650)]);
        assert!(distribuir(&gastos,500,&Value::Null).is_err());
        assert_eq!(distribuir(&gastos,500,&json!({"10":"2.00","20":"3.00"})).unwrap(),BTreeMap::from([(10,200),(20,300)]));
        assert!(distribuir(&gastos,500,&json!({"10":"4.00","20":"1.00"})).is_err());
        assert!(distribuir(&gastos,500,&json!({"30":"5.00"})).is_err());
        assert_eq!(distribuir(&gastos,1000,&Value::Null).unwrap(),gastos);
    }
}
