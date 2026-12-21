use std::{collections::{BTreeMap, HashMap}, fmt::Write};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use super::{
    compra::{self, bloquear_contexto, publicar_asiento},
    cotejo::proporcionar as repartir,
    dominio::Ambito,
    movimientos, venta, xml,
    xml_compra::decimal,
};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            empresas::{ambiente_sri, firma},
            persistencia::marca,
        },
        empresas::insertar_id,
        panel::infraestructura,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const PERMISO: &str = "ventas.notas-credito.index";
const VENTA: &str = "ventas.documentos.index";
const INVALIDA: Error =
    Error::Conflicto("La factura debe tener un XML autorizado y estar vigente.");

pub(super) fn solicita_reposicion(datos: &Value) -> Result<bool, Error> {
    if datos["reponer"].is_null() { return Ok(false); }
    administracion::bandera(&datos["reponer"]).ok_or(Error::Campo("reponer", "Indica si la mercadería será devuelta al inventario."))
}

fn error_comercial(error: compra::Error) -> Error {
    match error {
        compra::Error::Campo(campo, mensaje) => Error::CampoDetallado(campo, mensaje),
        compra::Error::Conflicto(mensaje) => Error::Conflicto(mensaje),
        compra::Error::SinPermiso => Error::Estado(StatusCode::FORBIDDEN),
        compra::Error::Base(_) => Error::Base,
    }
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/ventas/notas-credito/crear", get(elegir_factura))
        .route("/ventas/notas-credito", post(guardar_desde_lista))
        .route("/ventas/notas-credito/opciones/{catalogo}", get(opciones_factura))
        .route(
        "/ventas/documentos/{id}/nota-credito",
        get(formulario)
            .post(guardar)
            .layer(DefaultBodyLimit::max(64 * 1024)),
    )
}

async fn elegir_factura(
    State(estado): State<Estado>, headers: HeaderMap, Query(q): Query<HashMap<String,String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s|{
        let a=ambito(&s,db)?;
        if let Some(origen)=q.get("origen") {
            let id=super::http::id_documento(origen).ok_or(Error::Campo("origen","Selecciona una factura válida."))?;
            factura(db,&a,id,false)?;
            return Ok(Redirect::to(&format!("/ventas/documentos/{id}/nota-credito")).into_response());
        }
        let html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
            <header class="factura-cabecera"><div><a href="/ventas/notas-credito" data-workspace-link="{PERMISO}" data-workspace-label="Notas de crédito" data-workspace-forward><i class="bi bi-arrow-left"></i> Notas de crédito</a>
            <h1>Nueva nota de crédito</h1><p>Período {} · USD</p></div></header>
            <section class="factura-seccion"><h2><i class="bi bi-receipt"></i> Factura de sustento</h2>
            <form method="get" action="/ventas/notas-credito/crear" class="row g-3 align-items-end"><label class="col-md-9"><span class="form-label d-block">Selecciona la factura autorizada</span>
            <select name="origen" class="form-select" required data-select2-url="/ventas/notas-credito/opciones/origenes" data-select2-min="0" data-select2-placeholder="Buscar número o cliente"><option value=""></option></select></label>
            <div class="col-md-3"><button class="btn btn-primary w-100" type="submit">Continuar <i class="bi bi-arrow-right"></i></button></div>
            </form></section></div></main>"#,a.periodo);
        s.pagina(db,"Nueva nota de crédito",PERMISO,&html)
    }).await
}

async fn opciones_factura(
    State(estado): State<Estado>, headers: HeaderMap, Path(catalogo): Path<String>, Query(q): Query<HashMap<String,String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s|{
        if catalogo!="origenes"{return Err(Error::Estado(StatusCode::NOT_FOUND));}
        let a=ambito(&s,db)?;
        let Some((patron,salto,inicial))=crate::modulos::selectores::consulta(&q) else {
            return Err(Error::Campo("q","Revisa los parámetros de búsqueda."));
        };
        let filas:Vec<(u64,String)>=db.exec("SELECT d.id,CONCAT(d.numero,' · ',d.tercero) FROM com_documentos d
            WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='ventas' AND d.tipo='documentos' AND d.anulado_at IS NULL
            AND d.propina=0 AND EXISTS (SELECT 1 FROM com_sri_consultas c WHERE c.id_empresa=d.id_empresa AND c.id_documento=d.id AND c.estado='AUTORIZADO' AND c.xml_autorizado IS NOT NULL)
            AND (LOWER(d.numero) LIKE ? ESCAPE '!' OR LOWER(d.tercero) LIKE ? ESCAPE '!') ORDER BY d.fecha DESC,d.id DESC LIMIT 21 OFFSET ?",
            (a.empresa,a.sucursal,&patron,&patron,salto))?;
        Ok(crate::modulos::selectores::respuesta_catalogo(filas,inicial))
    }).await
}

// Las notas históricas sin esta marca siguen el tratamiento de cartera existente.
pub(in crate::modulos) fn aplicada_sql(db: &Conexion, alias: &str) -> String {
    let valor = db.sql("JSON_UNQUOTE(JSON_EXTRACT(", "(");
    let fin = db.sql(
        ", '$.nota_credito_aplicada'))",
        "->>'nota_credito_aplicada')",
    );
    format!("COALESCE({valor}{alias}.datos_factura{fin}, '1') = '1'")
}

type Partida = (u64, u64, u64);
type Reposicion = (u64, u64, usize, u64, u64);

struct Factura {
    numero: String,
    fecha: String,
    cliente: Option<u64>,
    tercero: String,
    subtotal: u64,
    impuesto: u64,
    total: u64,
    autorizado: String,
}

struct Linea {
    id: u64,
    descripcion: String,
    cantidad: u64,
    precio: u64,
    tasa: u64,
    base: u64,
    iva: u64,
    producto: Option<u64>,
    bodega: Option<u64>,
    operacion: Option<u64>,
}

struct Acreditada<'a> {
    origen: &'a Linea,
    cantidad: u64,
    cantidad_previa: u64,
    base: u64,
    iva: u64,
    codigo: String,
    tarifa: String,
}

fn ambito(s: &Sesion, db: &mut Conexion) -> Result<Ambito, Error> {
    if !s.cuenta.permiso(VENTA, "leer") || !s.cuenta.permiso(super::electronicos::PERMISO, "leer") {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(Ambito {
        empresa: s.empresa,
        sucursal: s.sucursal()?,
        periodo: s.periodo(db)?,
    })
}

fn factura(db: &mut Conexion, a: &Ambito, id: u64, bloquear: bool) -> Result<Factura, Error> {
    let fecha = db.sql("CAST(f.fecha AS CHAR)", "CAST(f.fecha AS TEXT)");
    let lock = if bloquear { " FOR UPDATE" } else { "" };
    type Fila = (String, String, Option<u64>, String, u64, u64, u64, u64);
    let (numero,fecha,cliente,tercero,subtotal,impuesto,total,propina): Fila = db.exec_first(format!(
        "SELECT f.numero,{fecha},f.id_cliente,f.tercero,f.subtotal,f.impuesto,f.total,f.propina FROM com_documentos f
          WHERE f.id_empresa=? AND f.id_sucursal=? AND f.id=? AND f.modulo='ventas' AND f.tipo='documentos' AND f.anulado_at IS NULL{lock}"), (a.empresa,a.sucursal,id))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    if !super::sri::estados(db,a.empresa,&[id])?.get(&id).is_some_and(|(estado,_)|estado=="AUTORIZADO") {
        return Err(INVALIDA);
    }
    let autorizado: String = db
        .exec_first(
            "SELECT xml_autorizado FROM com_sri_consultas WHERE id_empresa=? AND id_documento=?
        AND estado='AUTORIZADO' AND xml_autorizado IS NOT NULL ORDER BY id DESC LIMIT 1",
            (a.empresa, id),
        )?
        .ok_or(INVALIDA)?;
    if propina != 0 {
        return Err(Error::Conflicto(
            "La nota de crédito de una factura con propina requiere el tratamiento separado de ese importe.",
        ));
    }
    Ok(Factura {
        numero,
        fecha,
        cliente,
        tercero,
        subtotal,
        impuesto,
        total,
        autorizado,
    })
}

fn lineas(db: &mut Conexion, a: &Ambito, id: u64) -> Result<Vec<Linea>, Error> {
    type Fila = (
        u64,
        String,
        u64,
        u64,
        u64,
        u64,
        u64,
        Option<u64>,
        Option<u64>,
        Option<u64>,
    );
    let filas: Vec<Fila> = db.exec("SELECT id,descripcion,cantidad,precio,tasa,subtotal,impuesto,id_producto,id_bodega,id_operacion
        FROM com_lineas WHERE id_empresa=? AND id_documento=? ORDER BY id", (a.empresa,id))?;
    Ok(filas
        .into_iter()
        .map(
            |(id, descripcion, cantidad, precio, tasa, base, iva, producto, bodega, operacion)| {
                Linea {
                    id,
                    descripcion,
                    cantidad,
                    precio,
                    tasa,
                    base,
                    iva,
                    producto,
                    bodega,
                    operacion,
                }
            },
        )
        .collect())
}

type Valores = (u64, u64, u64, u64);

fn reservadas(
    db: &mut Conexion,
    a: &Ambito,
    id: u64,
    solo_aplicadas: bool,
) -> Result<BTreeMap<u64, (u64, u64, u64)>, Error> {
    let filtro = if solo_aplicadas {
        format!(" AND {}", aplicada_sql(db, "n"))
    } else {
        String::new()
    };
    let notas: Vec<String> = db.exec(format!("SELECT COALESCE(n.datos_factura, 'null') FROM com_documentos n WHERE n.id_empresa=? AND n.id_sucursal=? AND n.id_documento_origen=?
        AND n.modulo='ventas' AND n.tipo='notas-credito' AND n.anulado_at IS NULL{filtro}"), (a.empresa,a.sucursal,id))?;
    let mut consumidas = BTreeMap::new();
    for fiscal in notas {
        let fiscal: Value = serde_json::from_str(&fiscal).map_err(|_| Error::Base)?;
        let importes: Vec<Valores> = serde_json::from_value(fiscal["nota_credito_lineas"].clone())
            .map_err(|_| Error::Conflicto("Revisa las notas de crédito anteriores de la factura para determinar el saldo por línea."))?;
        for (linea, cantidad, base, iva) in importes {
            let saldo = consumidas.entry(linea).or_insert((0, 0, 0));
            *saldo = (saldo.0 + cantidad, saldo.1 + base, saldo.2 + iva);
        }
    }
    Ok(consumidas)
}

async fn formulario(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Operativo(PERMISO,"escribir"), false, move |db,s| {
        let a = ambito(&s,db)?;
        let f = factura(db,&a,id,false)?;
        let consumidas = reservadas(db,&a,id,false)?;
        let operacion = super::cobro::clave_nueva().map_err(error_comercial)?;
        let reponer = if s.cuenta.permiso("inventarios.movimientos.index","escribir") { "" } else { "disabled" };
        let mut html = format!(r#"<div class="container-fluid py-3"><a href="/ventas/documentos">Volver a ventas</a>
            <form method="post" action="/ventas/documentos/{id}/nota-credito" class="card mt-3">
            <input type="hidden" name="clave_operacion" value="{operacion}">
            <header class="card-header"><h1 class="h5 mb-0">Nota de crédito · {}</h1></header><div class="card-body">
            <p class="mb-3">{}</p><div class="row g-3 mb-3"><label class="col-md-4">Alcance<select class="form-select mt-1" name="alcance"><option value="total">Total pendiente</option><option value="parcial">Parcial por cantidad</option></select></label>
            <label class="col-md-8">Motivo <input class="form-control mt-1" name="motivo" maxlength="250" required></label></div>
            <label class="form-check mb-1"><input class="form-check-input" name="reponer" type="checkbox" value="1" {reponer}> Reingresar al inventario la mercadería devuelta</label>
            <p class="form-text mb-3">Al autorizarse la nota en el SRI, se devolverán las cantidades acreditadas a su bodega de origen y se revertirá el costo de venta.</p>
            <div class="table-responsive"><table class="table"><thead><tr><th>Detalle</th><th>Disponible</th><th>Cantidad para nota parcial</th></tr></thead><tbody>"#, e(&f.numero),e(&f.tercero));
        let mut hay_saldo = false;
        for l in lineas(db,&a,id)? {
            let disponible = l.cantidad.saturating_sub(consumidas.get(&l.id).map_or(0, |v|v.0));
            if disponible == 0 { continue; }
            hay_saldo = true;
            write!(html,r#"<tr><td>{}</td><td>{}</td><td><input class="form-control" aria-label="Cantidad a acreditar de {}" type="number" min="0" step="0.001" max="{}" name="cantidad_{}"></td></tr>"#,
                e(&l.descripcion),decimal(disponible,3),e(&l.descripcion),decimal(disponible,3),l.id).unwrap();
        }
        html.push_str("</tbody></table></div></div>");
        if hay_saldo { html.push_str(r#"<div class="card-footer"><button class="btn btn-primary" type="submit">Preparar nota de crédito</button></div>"#); }
        else { html.push_str(r#"<p class="px-3">El importe de la factura ya está reservado o acreditado.</p>"#); }
        html.push_str("</form></div>");
        s.pagina(db,"Nota de crédito",PERMISO,&html)
    }).await
}

async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    req: Request,
) -> Response {
    let datos = match administracion::datos(req).await {
        Ok(datos) => datos,
        Err(r) => return r,
    };
    guardar_respuesta(estado,headers,Some(id),datos).await
}

async fn guardar_desde_lista(State(estado):State<Estado>,headers:HeaderMap,req:Request)->Response {
    let datos=match administracion::datos(req).await {Ok(datos)=>datos,Err(r)=>return r};
    guardar_respuesta(estado,headers,None,datos).await
}

async fn guardar_respuesta(estado:Estado,headers:HeaderMap,id:Option<u64>,datos:Value)->Response {
    let configuracion = estado.clone();
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "escribir"),
        true,
        move |db, s| {
            let a = ambito(&s, db)?;
            if datos["credito_total"]==true&&!s.cuenta.permiso(VENTA,"actualizar") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            if solicita_reposicion(&datos)?&&!s.cuenta.permiso("inventarios.movimientos.index","escribir") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let id=id.or_else(||administracion::entero(&datos["id_documento_origen"]))
                .ok_or(Error::Campo("id_documento_origen","Selecciona la factura de sustento."))?;
            let nota = registrar(db,&a,s.cuenta.usuario.id,id,&datos,&configuracion)?;
            let url = format!("/tributario/comprobantes-electronicos/notas-credito/{nota}");
            Ok(if s.json {
                (
                    StatusCode::CREATED,
                    Json(json!({"data":{"id":nota,"url":url}})),
                )
                    .into_response()
            } else {
                Redirect::to(&url).into_response()
            })
        },
    )
    .await
}

pub(super) fn registrar(db:&mut Conexion,a:&Ambito,usuario:u64,id:u64,datos:&Value,estado:&Estado)->Result<u64,Error> {
    let mut datos=datos.clone();
    if datos["alcance"].is_null() && matches!(&datos["credito_total"],Value::Bool(true)) {
        datos["alcance"]=json!("total");
    }
    if datos["motivo"].is_null() {
        datos["motivo"]=datos["observacion"].clone();
    }
    let (hoy,_)=infraestructura::fecha(db)?;
    if datos["fecha"].as_str().is_some_and(|fecha|fecha!=hoy) {
        return Err(Error::Campo("fecha","La nota electrónica se emite con la fecha actual."));
    }
    db.escritura(|db| preparar(db,a,usuario,id,&datos,estado))
}

fn preparar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    datos: &Value,
    estado: &Estado,
) -> Result<u64, Error> {
    bloquear_contexto(db, a).map_err(error_comercial)?;
    let f = factura(db, a, id, true)?;
    let operacion = datos["clave_operacion"].as_str();
    if let Some(operacion) = operacion {
        if !crate::modulos::configuracion::importaciones::uuid_valido(operacion) {
            return Err(Error::Campo(
                "clave_operacion",
                "Abre nuevamente el formulario de nota de crédito.",
            ));
        }
        let campo = db.sql(
            "JSON_UNQUOTE(JSON_EXTRACT(datos_factura, '$.nota_credito_operacion'))",
            "datos_factura->>'nota_credito_operacion'",
        );
        let existente = db.exec_first(format!("SELECT id FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id_documento_origen=?
            AND modulo='ventas' AND tipo='notas-credito' AND {campo}=? LIMIT 1"), (a.empresa,a.sucursal,id,operacion))?;
        if let Some(nota) = existente {
            return Ok(nota);
        }
    }
    let (hoy, anio) = infraestructura::fecha(db)?;
    if hoy < f.fecha || a.periodo != anio {
        return Err(Error::Conflicto(
            "Selecciona el período actual para emitir una nota posterior a la factura.",
        ));
    }
    if db.exec_first::<u64,_>("SELECT id FROM co_periodos WHERE id_empresa=? AND cerrado_at IS NULL AND desde<=? AND hasta>=? LIMIT 1",(a.empresa,&hoy,&hoy))?.is_none() {
        return Err(Error::Conflicto("Abre un período contable para emitir la nota de crédito."));
    }
    let motivo = datos["motivo"]
        .as_str()
        .map(str::trim)
        .filter(|m| !m.is_empty() && m.chars().count() <= 250)
        .ok_or(Error::Campo(
            "motivo",
            "Ingresa el motivo de la nota de crédito.",
        ))?;
    let total = match datos["alcance"].as_str() {
        Some("total") => true,
        Some("parcial") => false,
        _ => return Err(Error::Campo("alcance", "Selecciona nota total o parcial.")),
    };
    let restituir = solicita_reposicion(datos)?;
    let autorizacion = xml::leer(&f.autorizado).map_err(|_| INVALIDA)?;
    let original = xml::leer(autorizacion.valor("comprobante")).map_err(|_| INVALIDA)?;
    let cabecera = original.hijo("infoFactura").ok_or(INVALIDA)?;
    let emisor = original.hijo("infoTributaria").ok_or(INVALIDA)?;
    let clave = aitrol::fiscal::clave_de_acceso(emisor.valor("claveAcceso")).ok_or(INVALIDA)?;
    if original.nombre() != "factura"
        || autorizacion.valor("estado") != "AUTORIZADO"
        || !aitrol::fiscal::fecha_iso_valida(&f.fecha)
        || importe_xml(cabecera, "importeTotal", 2) != Some(f.total)
        || importe_xml(cabecera, "totalSinImpuestos", 2) != Some(f.subtotal)
        || autorizacion.valor("numeroAutorizacion") != clave
        || aitrol::fiscal::numero_de_compra(clave).as_deref() != Some(&f.numero)
    {
        return Err(INVALIDA);
    }
    if cabecera.valor("tipoIdentificacionComprador") == "07"
        || cabecera.valor("identificacionComprador") == "9999999999999"
    {
        return Err(Error::Conflicto(
            "El SRI restringe la emisión de notas de crédito para facturas de consumidor final.",
        ));
    }
    if original.hijo("tipoNegociable").is_some() {
        return Err(Error::Conflicto(
            "Verifica el estado de la factura comercial negociable en el SRI antes de emitir una nota.",
        ));
    }
    let ambiente = ambiente_sri(db, a.empresa, estado.fiscal.ambiente)?;
    if ambiente.checked_add(b'0') != clave.as_bytes().get(23).copied() {
        return Err(Error::Conflicto(
            "La nota de crédito debe emitirse en el ambiente de la factura sustento.",
        ));
    }
    let ruc = emisor.valor("ruc");
    if db
        .exec_first::<String, _>("SELECT ruc FROM erp_empresas WHERE id=?", (a.empresa,))?
        .as_deref()
        != Some(ruc)
    {
        return Err(INVALIDA);
    }
    let originales = lineas(db, a, id)?;
    let detalle_xml = &original.hijo("detalles").ok_or(INVALIDA)?.hijos;
    if detalle_xml.len() != originales.len() || originales.is_empty() {
        return Err(INVALIDA);
    }
    let reservadas = reservadas(db, a, id, false)?;
    let mut acreditadas = Vec::new();
    for (l, x) in originales.iter().zip(detalle_xml) {
        let (usada, base_usada, iva_usado) = reservadas.get(&l.id).copied().unwrap_or_default();
        let saldo = l.cantidad.checked_sub(usada).ok_or(Error::Base)?;
        let campo = format!("cantidad_{}", l.id);
        let cantidad = if total {
            saldo
        } else {
            compra::importe(
                datos.as_object().ok_or(INVALIDA)?,
                &campo,
                3,
                0,
                saldo,
                true,
            )
            .map_err(error_comercial)?
            .unwrap_or(0)
        };
        if cantidad == 0 {
            continue;
        }
        let impuesto = x
            .hijo("impuestos")
            .and_then(|i| i.hijo("impuesto"))
            .ok_or(INVALIDA)?;
        if impuesto.valor("codigo") != "2"
            || x.hijo("impuestos").is_none_or(|i| i.hijos.len() != 1)
            || importe_xml(x, "cantidad", 3) != Some(l.cantidad)
            || importe_xml(x, "precioTotalSinImpuesto", 2) != Some(l.base)
            || importe_xml(impuesto, "valor", 2) != Some(l.iva)
        {
            return Err(INVALIDA);
        }
        acreditadas.push(Acreditada {
            origen: l,
            cantidad,
            cantidad_previa: usada,
            base: repartir(
                l.base.checked_sub(base_usada).ok_or(Error::Base)?,
                cantidad,
                saldo,
            ),
            iva: repartir(
                l.iva.checked_sub(iva_usado).ok_or(Error::Base)?,
                cantidad,
                saldo,
            ),
            codigo: x.valor("codigoPrincipal").to_owned(),
            tarifa: impuesto.valor("codigoPorcentaje").to_owned(),
        });
    }
    let subtotal = acreditadas.iter().map(|l| l.base).sum::<u64>();
    let impuesto = acreditadas.iter().map(|l| l.iva).sum::<u64>();
    let total_nota = subtotal + impuesto;
    if total_nota == 0 || total_nota + reservadas.values().map(|v| v.1 + v.2).sum::<u64>() > f.total
    {
        return Err(Error::Conflicto(
            "La nota debe tener un importe positivo dentro del saldo de la factura.",
        ));
    }
    let (partidas, reposiciones) = plan_contable(
        db,
        a,
        id,
        &f,
        &acreditadas,
        restituir,
        &hoy,
        subtotal,
        impuesto,
    )?;
    let identidad = venta::identidad(
        db,
        a,
        &hoy,
        ruc,
        venta::Fiscal {
            ambiente,
            inicio: 1,
        },
        aitrol::fiscal::TipoDocumento::NotaCredito,
    )
    .map_err(error_comercial)?;
    let contenido = generar_xml(
        emisor,
        cabecera,
        &f,
        &identidad.clave_acceso,
        &hoy,
        motivo,
        &acreditadas,
        subtotal,
        total_nota,
    );
    firma::validar_xml(&estado.raiz_proyecto, "notaCredito", &contenido, false)?;
    let fiscal = json!({"clave_acceso":identidad.clave_acceso,"ambiente":ambiente.to_string(),"tipo_emision":"1","xml_generado":contenido,
        "nota_credito_aplicada":"0", "nota_credito_reponer":restituir, "nota_credito_operacion":operacion, "nota_credito_partidas":partidas,"nota_credito_reposiciones":reposiciones,
        "nota_credito_lineas":acreditadas.iter().map(|l|(l.origen.id,l.cantidad,l.base,l.iva)).collect::<Vec<_>>()});
    let marca = marca(db);
    let nota = insertar_id(db,&format!("INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_cliente,tercero,fecha,id_documento_origen,subtotal,impuesto,total,observacion,datos_factura,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?,'ventas','notas-credito',?,0,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"), mysql::Params::Positional(vec![
            a.empresa.into(),a.sucursal.into(),identidad.numero.into(),f.cliente.into(),f.tercero.into(),hoy.into(),id.into(),subtotal.into(),impuesto.into(),total_nota.into(),motivo.into(),fiscal.to_string().into(),usuario.into()]))?;
    crate::modulos::proyectos::comercial::heredar(db,a.empresa,nota).map_err(error_comercial)?;
    for l in acreditadas {
        db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,id_producto,id_bodega,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
            (a.empresa,nota,l.origen.producto,l.origen.bodega,&l.origen.descripcion,l.cantidad,l.origen.precio,l.origen.tasa,l.base,l.iva,l.base+l.iva))?;
    }
    Ok(nota)
}

fn importe_xml(nodo: &xml::Nodo<'_>, campo: &str, escala: u32) -> Option<u64> {
    compra::numero(Some(&Value::String(nodo.valor(campo).to_owned())), escala)
}

fn plan_contable(
    db: &mut Conexion,
    a: &Ambito,
    id: u64,
    f: &Factura,
    lineas: &[Acreditada<'_>],
    restituir: bool,
    hoy: &str,
    base: u64,
    iva: u64,
) -> Result<(Vec<Partida>, Vec<Reposicion>), Error> {
    let anteriores: Vec<Partida> = db.exec("SELECT l.id_cuenta,l.debe,l.haber FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id
        WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=?
        AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id) ORDER BY l.id", (a.empresa,id))?;
    let mut partidas = Vec::new();
    let mut filas = anteriores.iter();
    let sin_asiento = Error::Conflicto(
        "La nota requiere un asiento de venta registrado y conciliado con los importes originales.",
    );
    for (original, monto, debito) in [
        (f.total, base + iva, true),
        (f.subtotal, base, false),
        (f.impuesto, iva, false),
    ] {
        if original == 0 {
            continue;
        }
        let &(cuenta, d, h) = filas.next().ok_or(Error::Conflicto(
            "Contabiliza la factura antes de emitir la nota de crédito.",
        ))?;
        if (d, h) != if debito { (original, 0) } else { (0, original) } {
            return Err(sin_asiento);
        }
        if monto != 0 {
            partidas.push(if debito {
                (cuenta, 0, monto)
            } else {
                (cuenta, monto, 0)
            });
        }
    }
    let mut reposiciones = Vec::new();
    if restituir {
        let reglas = venta::reglas_venta(db, a.empresa, hoy).map_err(error_comercial)?;
        let costos = filas.as_slice();
        for (indice, l) in lineas.iter().enumerate() {
            let (operacion, producto, bodega) = match (l.origen.operacion, l.origen.producto, l.origen.bodega) {
                (Some(operacion), Some(producto), Some(bodega)) => (operacion, producto, bodega),
                (None, _, None) => continue,
                _ => return Err(Error::Conflicto("La mercadería de la factura no tiene vinculada su salida de inventario. Revisa la trazabilidad antes de devolverla.")),
            };
            let (unitario, cuentas): (u64,Option<String>) = db.exec_first("SELECT m.costo_unitario,COALESCE(t.cuentas,p.cuentas) FROM inv_operaciones m
                JOIN inv_productos p ON p.id_empresa=m.id_empresa AND p.id=m.id_producto
                LEFT JOIN inv_categorias c ON c.id_empresa=p.id_empresa AND c.id=p.id_categoria
                LEFT JOIN inv_plantillas_contables t ON t.id_empresa=c.id_empresa AND t.id=c.id_plantilla_contable AND t.activo
                WHERE m.id_empresa=? AND m.id=? AND m.id_producto=? AND m.id_bodega=? AND m.tipo='salida'",(a.empresa,operacion,producto,bodega))?.ok_or(Error::Base)?;
            let monto = movimientos::valor(l.cantidad_previa + l.cantidad, unitario)
                - movimientos::valor(l.cantidad_previa, unitario);
            if monto > 0 {
                let cuentas: Value = serde_json::from_str(cuentas.as_deref().unwrap_or("null"))
                    .map_err(|_| Error::Base)?;
                let (costo, inventario) =
                    venta::cuentas_costo(&cuentas, &reglas).map_err(error_comercial)?;
                if !costos.chunks_exact(2).any(|par| {
                    par[0].0 == costo
                        && par[0].1 > 0
                        && par[1].0 == inventario
                        && par[1].2 == par[0].1
                }) {
                    return Err(Error::Conflicto(
                        "Las cuentas de inventario deben corresponder al asiento original de la venta.",
                    ));
                }
                partidas.extend([(inventario, monto, 0), (costo, 0, monto)]);
            }
            reposiciones.push((producto, bodega, indice, l.cantidad, unitario));
        }
    }
    Ok((partidas, reposiciones))
}

pub(super) fn campos(xml: &mut String, campos: &[(&str, &str)]) {
    for (nombre, valor) in campos {
        if !valor.is_empty() {
            write!(xml, "<{nombre}>{}</{nombre}>", e(valor)).unwrap();
        }
    }
}

pub(super) fn ejemplo_certificacion(emisor:&xml::Nodo<'_>,comprador:&xml::Nodo<'_>,numero:&str,fecha:&str,clave:&str,hoy:&str)->String {
    let factura=Factura{numero:numero.into(),fecha:fecha.into(),cliente:None,tercero:String::new(),subtotal:100,impuesto:15,total:115,autorizado:String::new()};
    let linea=Linea{id:0,descripcion:"AJUSTE DE CERTIFICACION".into(),cantidad:1000,precio:10000,tasa:1500,base:100,iva:15,producto:None,bodega:None,operacion:None};
    let acreditada=Acreditada{origen:&linea,cantidad:200,cantidad_previa:0,base:20,iva:3,codigo:"CERT01".into(),tarifa:"4".into()};
    generar_xml(emisor,comprador,&factura,clave,hoy,"PRUEBA DE CERTIFICACION",&[acreditada],20,23)
}

fn generar_xml(
    emisor: &xml::Nodo<'_>,
    comprador: &xml::Nodo<'_>,
    f: &Factura,
    clave: &str,
    hoy: &str,
    motivo: &str,
    lineas: &[Acreditada<'_>],
    subtotal: u64,
    total: u64,
) -> String {
    let fecha = |f: &str| format!("{}/{}/{}", &f[8..10], &f[5..7], &f[..4]);
    let mut xml = r#"<?xml version="1.0" encoding="UTF-8"?><notaCredito id="comprobante" version="1.1.0"><infoTributaria>"#.to_owned();
    campos(
        &mut xml,
        &[
            ("ambiente", &clave[23..24]),
            ("tipoEmision", "1"),
            ("razonSocial", emisor.valor("razonSocial")),
            ("nombreComercial", emisor.valor("nombreComercial")),
            ("ruc", emisor.valor("ruc")),
            ("claveAcceso", clave),
            ("codDoc", "04"),
            ("estab", &clave[24..27]),
            ("ptoEmi", &clave[27..30]),
            ("secuencial", &clave[30..39]),
            ("dirMatriz", emisor.valor("dirMatriz")),
            ("agenteRetencion", emisor.valor("agenteRetencion")),
            ("contribuyenteRimpe", emisor.valor("contribuyenteRimpe")),
        ],
    );
    xml.push_str("</infoTributaria><infoNotaCredito>");
    campos(
        &mut xml,
        &[
            ("fechaEmision", &fecha(hoy)),
            ("dirEstablecimiento", comprador.valor("dirEstablecimiento")),
            (
                "tipoIdentificacionComprador",
                comprador.valor("tipoIdentificacionComprador"),
            ),
            (
                "razonSocialComprador",
                comprador.valor("razonSocialComprador"),
            ),
            (
                "identificacionComprador",
                comprador.valor("identificacionComprador"),
            ),
            (
                "contribuyenteEspecial",
                comprador.valor("contribuyenteEspecial"),
            ),
            (
                "obligadoContabilidad",
                comprador.valor("obligadoContabilidad"),
            ),
            ("codDocModificado", "01"),
            ("numDocModificado", &f.numero),
            ("fechaEmisionDocSustento", &fecha(&f.fecha)),
            ("totalSinImpuestos", &decimal(subtotal, 2)),
            ("valorModificacion", &decimal(total, 2)),
            ("moneda", "DOLAR"),
        ],
    );
    xml.push_str("<totalConImpuestos>");
    let mut impuestos = BTreeMap::new();
    for linea in lineas {
        let v = impuestos.entry(&linea.tarifa).or_insert((0_u64, 0_u64));
        *v = (v.0 + linea.base, v.1 + linea.iva);
    }
    for (codigo, (base, iva)) in impuestos {
        xml.push_str("<totalImpuesto>");
        campos(
            &mut xml,
            &[
                ("codigo", "2"),
                ("codigoPorcentaje", codigo),
                ("baseImponible", &decimal(base, 2)),
                ("valor", &decimal(iva, 2)),
            ],
        );
        xml.push_str("</totalImpuesto>");
    }
    xml.push_str("</totalConImpuestos>");
    campos(&mut xml, &[("motivo", motivo)]);
    xml.push_str("</infoNotaCredito><detalles>");
    for linea in lineas {
        xml.push_str("<detalle>");
        let precio = repartir(linea.base, 10_000_000, linea.cantidad);
        campos(
            &mut xml,
            &[
                ("codigoInterno", &linea.codigo),
                ("descripcion", &linea.origen.descripcion),
                ("cantidad", &decimal(linea.cantidad, 3)),
                ("precioUnitario", &decimal(precio, 6)),
                ("descuento", "0.00"),
                ("precioTotalSinImpuesto", &decimal(linea.base, 2)),
            ],
        );
        xml.push_str("<impuestos><impuesto>");
        campos(
            &mut xml,
            &[
                ("codigo", "2"),
                ("codigoPorcentaje", &linea.tarifa),
                ("tarifa", &decimal(linea.origen.tasa, 2)),
                ("baseImponible", &decimal(linea.base, 2)),
                ("valor", &decimal(linea.iva, 2)),
            ],
        );
        xml.push_str("</impuesto></impuestos></detalle>");
    }
    xml.push_str("</detalles></notaCredito>");
    xml
}

pub(super) fn aplicar(db: &mut Conexion, s: &Sesion, nota: u64) -> Result<(), Error> {
    db.escritura(|db| {
        let a = Ambito {empresa:s.empresa,sucursal:s.sucursal()?,periodo:s.periodo(db)?};
        bloquear_contexto(db,&a).map_err(error_comercial)?;
        let fecha = db.sql("CAST(fecha AS CHAR)","CAST(fecha AS TEXT)");
        let (id,numero,fecha,total,fiscal): (u64,String,String,u64,Option<String>) = db.exec_first(format!("SELECT id_documento_origen,numero,{fecha},total,datos_factura FROM com_documentos
            WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='ventas' AND tipo='notas-credito' AND anulado_at IS NULL FOR UPDATE"), (a.empresa,a.sucursal,nota))?
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let mut fiscal: Value = serde_json::from_str(fiscal.as_deref().unwrap_or("null")).map_err(|_|Error::Base)?;
        if fiscal["nota_credito_aplicada"] != "0" { return Ok(()); }
        if !super::sri::estados(db,a.empresa,&[nota])?.get(&nota).is_some_and(|(estado,_)|estado=="AUTORIZADO") {
            return Err(Error::Conflicto("La nota debe estar autorizada y vigente en el SRI."));
        }
        let autorizado: String = db.exec_first("SELECT xml_autorizado FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND estado='AUTORIZADO' AND xml_autorizado IS NOT NULL ORDER BY id DESC LIMIT 1",(a.empresa,nota))?
            .ok_or(Error::Conflicto("Espera la autorización del SRI antes de aplicar la nota de crédito."))?;
        let f = factura(db,&a,id,true)?;
        let autorizado = xml::leer(&autorizado).map_err(|_| Error::Base)?;
        let nota_autorizada = xml::leer(autorizado.valor("comprobante")).map_err(|_| Error::Base)?;
        let info = nota_autorizada.hijo("infoNotaCredito").ok_or(Error::Base)?;
        if info.valor("numDocModificado") != f.numero || importe_xml(info,"valorModificacion",2)!=Some(total) {
            return Err(Error::Conflicto("El XML autorizado no coincide con la factura sustento y el importe de la nota."));
        }
        let partidas: Vec<Partida> = serde_json::from_value(fiscal["nota_credito_partidas"].clone()).map_err(|_|Error::Base)?;
        let mut reposiciones: Vec<Reposicion> = serde_json::from_value(fiscal["nota_credito_reposiciones"].clone()).map_err(|_|Error::Base)?;
        reposiciones.sort_unstable();
        let usuario = s.cuenta.usuario.id;
        let lineas_de_nota: Vec<u64> = if reposiciones.is_empty() { Vec::new() } else {
            db.exec("SELECT id FROM com_lineas WHERE id_empresa=? AND id_documento=? ORDER BY id",(a.empresa,nota))?
        };
        let lineas_origen:Vec<(u64,u64,u64,u64)>=serde_json::from_value(fiscal["nota_credito_lineas"].clone()).map_err(|_|Error::Base)?;
        for (producto,bodega,indice,cantidad,unitario) in reposiciones {
            let linea = lineas_de_nota.get(indice).ok_or(Error::Base)?;
            let id_linea=lineas_origen.get(indice).ok_or(Error::Base)?.0;
            let original:u64=db.exec_first("SELECT id_operacion FROM com_lineas WHERE id_empresa=? AND id_documento=? AND id=?",(a.empresa,id,id_linea))?.ok_or(Error::Base)?;
            let operacion = movimientos::reponer_original(db,movimientos::Movimiento {empresa:a.empresa,usuario,producto,bodega,cantidad,
                motivo:"Devolución con nota de crédito",referencia:&format!("notas-credito/{nota}")},unitario,Some(original)).map_err(error_comercial)?;
            db.exec_drop("UPDATE com_lineas SET id_operacion=? WHERE id_empresa=? AND id=?",(operacion,a.empresa,*linea))?;
        }
        publicar_asiento(db,a.empresa,usuario,nota,&fecha,&format!("Nota de crédito {numero} · factura {}",f.numero),partidas).map_err(error_comercial)?;
        fiscal["nota_credito_aplicada"] = json!("1");
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE com_documentos SET datos_factura=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(fiscal.to_string(),a.empresa,nota))?;
        let acreditado: u64 = reservadas(db,&a,id,true)?.values().map(|v|v.1+v.2).sum();
        if acreditado==f.total {
            let original: String = db.exec_first("SELECT datos_factura FROM com_documentos WHERE id_empresa=? AND id=?", (a.empresa,id))?.ok_or(Error::Base)?;
            let mut original: Value = serde_json::from_str(&original).map_err(|_|Error::Base)?;
            original["credito_total"] = json!("1");
            db.exec_drop(&format!("UPDATE com_documentos SET datos_factura=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(original.to_string(),a.empresa,id))?;
        }
        Ok(())
    })
}
