//! Emisión de cargos posteriores a una venta y registro de notas recibidas del proveedor.
use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use super::{compra, dominio::Ambito, nota_credito::campos, sri, venta, xml, xml_compra::decimal};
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
    vista_acceso::escapar as e,
};

const VENTA: &str = "ventas.notas-debito.index";
const COMPRA: &str = "compras.notas-debito.index";
const INVALIDA: Error = Error::Conflicto(
    "El comprobante autorizado no coincide con el documento de sustento y sus participantes.",
);

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/ventas/notas-debito/crear",
            get(|s, h, q| formulario(s, h, q, true)),
        )
        .route(
            "/compras/notas-debito/crear",
            get(|s, h, q| formulario(s, h, q, false)),
        )
        .route("/ventas/notas-debito/opciones/{catalogo}", get(|s,h,p,q| opciones(s,h,p,q,true)))
        .route("/compras/notas-debito/opciones/{catalogo}", get(|s,h,p,q| opciones(s,h,p,q,false)))
        .route(
            "/ventas/notas-debito",
            post(|s, h, r| guardar(s, h, r, true)),
        )
        .route(
            "/compras/notas-debito",
            post(|s, h, r| guardar(s, h, r, false)),
        )
        .route("/compras/notas-debito/{id}/xml", get(descargar_recibida))
}

async fn descargar_recibida(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(COMPRA,"leer"),false,move|db,s|{
        let xml:String=db.exec_first("SELECT c.xml_autorizado FROM com_sri_consultas c JOIN com_documentos d ON d.id_empresa=c.id_empresa AND d.id=c.id_documento WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=? AND d.modulo='compras' AND d.tipo='notas-debito' AND c.estado='AUTORIZADO' AND c.xml_autorizado IS NOT NULL ORDER BY c.id DESC LIMIT 1",(s.empresa,s.sucursal()?,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        Ok(([(header::CONTENT_TYPE,"application/xml"),(header::CACHE_CONTROL,"private, no-store"),(header::CONTENT_DISPOSITION,"attachment; filename=nota-debito-autorizada.xml")],xml).into_response())
    }).await
}

fn ambito(db: &mut Conexion, s: &Sesion, emitida: bool) -> Result<Ambito, Error> {
    let permiso = if emitida {
        "ventas.documentos.index"
    } else {
        "compras.documentos.index"
    };
    if !s.cuenta.permiso(permiso, "leer")
        || (emitida && !s.cuenta.permiso(super::electronicos::PERMISO, "leer"))
    {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(Ambito {
        empresa: s.empresa,
        sucursal: s.sucursal()?,
        periodo: s.periodo(db)?,
    })
}

fn error(e: compra::Error) -> Error {
    super::recepcion::compatibilidad(e)
}

type Partida = (u64, u64, u64);
type Origen = (String, String, u64, String, u64, u64);

fn origen(db: &mut Conexion, a: &Ambito, id: u64, emitida: bool) -> Result<Origen, Error> {
    let texto = db.sql("CHAR", "TEXT");
    let (modulo, tercero) = if emitida {
        ("ventas", "id_cliente")
    } else {
        ("compras", "id_proveedor")
    };
    db.exec_first(format!("SELECT numero,CAST(fecha AS {texto}),{tercero},tercero,subtotal,total FROM com_documentos d WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo=? AND tipo='documentos' AND {tercero} IS NOT NULL AND anulado_at IS NULL AND (d.modulo='compras' OR EXISTS(SELECT 1 FROM com_sri_consultas c WHERE c.id_empresa=d.id_empresa AND c.id_documento=d.id AND c.estado='AUTORIZADO' AND c.xml_autorizado IS NOT NULL))"),(a.empresa,a.sucursal,id,modulo))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

async fn opciones(
    State(estado):State<Estado>,headers:HeaderMap,Path(catalogo):Path<String>,
    Query(q):Query<HashMap<String,String>>,emitida:bool,
)->Response {
    let permiso=if emitida{VENTA}else{COMPRA};
    administracion::ejecutar(estado,headers,Acceso::Operativo(permiso,"escribir"),false,move|db,s|{
        if catalogo!="origenes"{return Err(Error::Estado(StatusCode::NOT_FOUND));}
        let a=ambito(db,&s,emitida)?;
        let Some((patron,salto,inicial))=crate::modulos::selectores::consulta(&q)else{
            return Err(Error::Campo("q","Revisa los parámetros de búsqueda."));
        };
        let modulo=if emitida{"ventas"}else{"compras"};
        let filas:Vec<(u64,String)>=db.exec("SELECT d.id,CONCAT(d.numero,' · ',d.tercero) FROM com_documentos d
            WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo=? AND d.tipo='documentos' AND d.anulado_at IS NULL
            AND ((d.modulo='compras' AND d.id_proveedor IS NOT NULL) OR (d.modulo='ventas' AND d.id_cliente IS NOT NULL
                AND EXISTS(SELECT 1 FROM com_sri_consultas c WHERE c.id_empresa=d.id_empresa AND c.id_documento=d.id AND c.estado='AUTORIZADO' AND c.xml_autorizado IS NOT NULL)))
            AND (LOWER(d.numero) LIKE ? ESCAPE '!' OR LOWER(d.tercero) LIKE ? ESCAPE '!') ORDER BY d.fecha DESC,d.id DESC LIMIT 21 OFFSET ?",
            (a.empresa,a.sucursal,modulo,&patron,&patron,salto))?;
        Ok(crate::modulos::selectores::respuesta_catalogo(filas,inicial))
    }).await
}

async fn formulario(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    emitida: bool,
) -> Response {
    let permiso = if emitida { VENTA } else { COMPRA };
    administracion::ejecutar(estado,headers,Acceso::Operativo(permiso,"escribir"),false,move|db,s|{
        let a=ambito(db,&s,emitida)?;let (hoy,_)=fecha(db)?;
        let modulo=if emitida{"ventas"}else{"compras"};let ruta=format!("/{modulo}/notas-debito");
        let operacion=super::cobro::clave_nueva().map_err(error)?;
        let buscar=q.get("q").map_or("",String::as_str).trim();
        if buscar.chars().count()>100{return Err(Error::Campo("q","La búsqueda admite 100 caracteres."));}
        let patron=format!("%{}%",buscar.to_lowercase());
        let filas:Vec<(u64,String,String)>=db.exec("SELECT d.id,d.numero,d.tercero FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo=? AND d.tipo='documentos' AND d.anulado_at IS NULL AND ((d.modulo='compras' AND d.id_proveedor IS NOT NULL) OR (d.modulo='ventas' AND d.id_cliente IS NOT NULL AND EXISTS(SELECT 1 FROM com_sri_consultas c WHERE c.id_empresa=d.id_empresa AND c.id_documento=d.id AND c.estado='AUTORIZADO' AND c.xml_autorizado IS NOT NULL))) AND (LOWER(d.numero) LIKE ? OR LOWER(d.tercero) LIKE ?) ORDER BY d.fecha DESC,d.id DESC LIMIT 100",(a.empresa,a.sucursal,modulo,&patron,&patron))?;
        let elegido=q.get("origen").and_then(|id|id.parse::<u64>().ok());
        let mut opciones=String::new();
        if let Some(id)=elegido{let(n,_,_,t,_,_)=origen(db,&a,id,emitida)?;write!(opciones,r#"<option value="{id}" selected>{} · {}</option>"#,e(&n),e(&t)).unwrap();}
        for (id,n,t) in filas {if Some(id)!=elegido{write!(opciones,r#"<option value="{id}">{} · {}</option>"#,e(&n),e(&t)).unwrap();}}
        let titulo=if emitida{"Nueva nota de débito de cliente"}else{"Registrar nota de débito de proveedor"};
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{ruta}" data-workspace-link="{permiso}" data-workspace-label="Notas de débito" data-workspace-forward><i class="bi bi-arrow-left"></i> Notas de débito</a><h1>{titulo}</h1><p>Período {} · USD</p></div></header><form method="get" action="{ruta}/crear" class="factura-seccion mb-3"><label for="nd-buscar" class="form-label">Buscar factura de sustento</label><div class="input-group"><input class="form-control" id="nd-buscar" name="q" maxlength="100" value="{}"><button class="btn btn-outline-primary">Buscar</button></div></form><form class="factura-distribucion" method="post" action="{ruta}" data-nota-debito><input type="hidden" name="clave_operacion" value="{operacion}"><div class="factura-cuerpo"><section class="factura-seccion"><h2>Comprobante de sustento</h2><label class="form-label" for="nd-origen">Factura vigente</label><select class="form-select" id="nd-origen" name="id_documento_origen" required data-select2-url="{ruta}/opciones/origenes" data-select2-min="0" data-select2-placeholder="Buscar número o tercero"><option value="">Selecciona factura</option>{opciones}</select></section>"#,a.periodo,e(buscar));
        if emitida {
            let mut opciones=String::new();for (codigo,tasa) in venta::tarifas(db,a.empresa,&hoy).map_err(error)? {write!(opciones,r#"<option value="{codigo}" data-tasa="{tasa}">{codigo} · IVA {tasa}%</option>"#).unwrap();}
            write!(html,r#"<section class="factura-seccion"><h2>Cargo adicional</h2><p class="small text-body-secondary">Intereses o gastos posteriores sustentados por la factura original.</p><div class="row g-3"><label class="col-12">Motivo<input class="form-control mt-1" name="motivo" maxlength="250" required></label><label class="col-md-6">Importe sin impuestos<input class="form-control mt-1" name="importe" type="number" min="0.01" max="99999999.99" step="0.01" required></label><label class="col-md-6">Tarifa de IVA<select class="form-select mt-1" name="codigo_iva" required>{opciones}</select></label></div></section>"#).unwrap();
        }else{html.push_str(r#"<section class="factura-seccion"><h2>Documento electrónico recibido</h2><label class="form-label" for="nd-clave">Clave de acceso SRI de la nota de débito</label><input class="form-control font-monospace" id="nd-clave" name="clave_acceso" maxlength="49" pattern="[0-9]{49}" inputmode="numeric" required><p class="small text-body-secondary mt-2">Se consultará la autorización del proveedor y se registrarán los importes del XML original.</p></section>"#);}
        let resumen=if emitida{r#"<dl class="factura-totales"><div><dt>Subtotal sin impuestos</dt><dd data-nd-base>$0,00</dd></div><div><dt>IVA</dt><dd data-nd-iva>$0,00</dd></div><div class="factura-total"><dt>Total</dt><dd data-nd-total>$0,00</dd></div></dl><p class="small text-body-secondary">La nota se aplica a cartera y contabilidad después de su autorización SRI.</p>"#}else{"<p>La nota debe estar autorizada y corresponder al proveedor y factura seleccionados.</p>"};
        write!(html,r#"</div><aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-calculator"></i> Resumen de nota</h2>{resumen}<button type="submit" class="btn btn-primary w-100">{}</button></section></aside></form></div></main>"#,if emitida{"Generar nota de débito"}else{"Consultar y registrar"}).unwrap();
        s.pagina(db,titulo,permiso,&html)
    }).await
}

fn importe(nodo: &xml::Nodo<'_>, campo: &str) -> Option<u64> {
    compra::numero(Some(&json!(nodo.valor(campo))), 2)
}
fn fecha_xml(f: &str) -> String {
    format!("{}/{}/{}", &f[8..10], &f[5..7], &f[..4])
}

fn partidas(
    db: &mut Conexion,
    a: &Ambito,
    fecha: &str,
    base: u64,
    iva: u64,
    emitida: bool,
) -> Result<Vec<Partida>, Error> {
    let reglas = if emitida {
        venta::reglas_venta(db, a.empresa, fecha)
    } else {
        compra::reglas_contables(db, a.empresa, fecha)
    }
    .map_err(error)?;
    let claves = if emitida {
        [
            ("clientes", base + iva, false),
            ("ventas", base, true),
            ("impuesto_ventas", iva, true),
        ]
    } else {
        [
            ("proveedores", base + iva, true),
            ("compras", base, false),
            ("impuesto_compras", iva, false),
        ]
    };
    let mut resultado = Vec::new();
    for (clave, importe, haber) in claves {
        resultado.extend(compra::partida(&reglas, clave, importe, haber).map_err(error)?);
    }
    Ok(resultado)
}

fn abierta(db: &mut Conexion, a: &Ambito, fecha: &str) -> Result<(), Error> {
    if db.exec_first::<u64,_>("SELECT id FROM co_periodos WHERE id_empresa=? AND cerrado_at IS NULL AND desde<=? AND hasta>=? LIMIT 1",(a.empresa,fecha,fecha))?.is_none(){return Err(Error::Conflicto("Abre el período contable para registrar la nota de débito."));}
    Ok(())
}

fn emitir(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    datos: &Value,
    estado: &Estado,
) -> Result<u64, Error> {
    compra::bloquear_contexto(db, a).map_err(error)?;
    let (numero, sustento, cliente, tercero, base_original, total_original) =
        origen(db, a, id, true)?;
    let credito = db.sql(
        "JSON_UNQUOTE(JSON_EXTRACT(datos_factura,'$.credito_total'))",
        "datos_factura->>'credito_total'",
    );
    let acreditada: Option<String> = db.exec_first(
        format!("SELECT COALESCE({credito},'0') FROM com_documentos WHERE id_empresa=? AND id=?"),
        (a.empresa, id),
    )?;
    if acreditada.as_deref() == Some("1") {
        return Err(Error::Conflicto(
            "La factura fue acreditada en su totalidad.",
        ));
    }
    let operacion = datos["clave_operacion"]
        .as_str()
        .filter(|s| crate::modulos::configuracion::importaciones::uuid_valido(s))
        .ok_or(Error::Campo(
            "clave_operacion",
            "Abre nuevamente el formulario.",
        ))?;
    let campo = db.sql(
        "JSON_UNQUOTE(JSON_EXTRACT(datos_factura,'$.nota_debito_operacion'))",
        "datos_factura->>'nota_debito_operacion'",
    );
    if let Some(nota)=db.exec_first(format!("SELECT id FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo='ventas' AND tipo='notas-debito' AND id_documento_origen=? AND {campo}=?"),(a.empresa,a.sucursal,id,operacion))?{return Ok(nota);}
    let (hoy, anio) = fecha(db)?;
    if anio != a.periodo || hoy < sustento {
        return Err(Error::Conflicto(
            "Emite la nota en el ejercicio actual y después de la factura.",
        ));
    }
    abierta(db, a, &hoy)?;
    let motivo = administracion::opcional(&datos["motivo"], "motivo", 250)?.ok_or(Error::Campo(
        "motivo",
        "Indica el motivo del cargo adicional.",
    ))?;
    let base = compra::numero(datos.get("importe"), 2)
        .filter(|n| (1..=9_999_999_999).contains(n))
        .ok_or(Error::Campo("importe", "Ingresa un importe válido."))?;
    let codigo = administracion::entero(&datos["codigo_iva"])
        .ok_or(Error::Campo("codigo_iva", "Selecciona una tarifa de IVA."))?;
    let tasa = *venta::tarifas(db, a.empresa, &hoy)
        .map_err(error)?
        .get(&codigo)
        .ok_or(Error::Campo("codigo_iva", "La tarifa no está vigente."))?;
    let iva = (base * tasa + 50) / 100;
    let total = base + iva;
    if !super::sri::estados(db,a.empresa,&[id])?.get(&id).is_some_and(|(estado,_)|estado=="AUTORIZADO") {
        return Err(INVALIDA);
    }
    let autorizado:String=db.exec_first("SELECT xml_autorizado FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND estado='AUTORIZADO' AND xml_autorizado IS NOT NULL ORDER BY id DESC LIMIT 1",(a.empresa,id))?.ok_or(INVALIDA)?;
    let autorizacion = xml::leer(&autorizado).map_err(|_| INVALIDA)?;
    let factura = xml::leer(autorizacion.valor("comprobante")).map_err(|_| INVALIDA)?;
    let cab = factura.hijo("infoFactura").ok_or(INVALIDA)?;
    let em = factura.hijo("infoTributaria").ok_or(INVALIDA)?;
    let clave_origen = em.valor("claveAcceso");
    let ruc: String = db
        .exec_first("SELECT ruc FROM erp_empresas WHERE id=?", (a.empresa,))?
        .ok_or(INVALIDA)?;
    let ambiente = ambiente_sri(db, a.empresa, estado.fiscal.ambiente)?;
    if factura.nombre() != "factura"
        || autorizacion.valor("estado") != "AUTORIZADO"
        || autorizacion.valor("numeroAutorizacion") != clave_origen
        || aitrol::fiscal::numero_de_compra(clave_origen).as_deref() != Some(&numero)
        || clave_origen.as_bytes().get(23) != Some(&(b'0' + ambiente))
        || em.valor("ruc") != ruc
        || importe(cab, "totalSinImpuestos") != Some(base_original)
        || importe(cab, "importeTotal") != Some(total_original)
        || cab.valor("tipoIdentificacionComprador") == "07"
        || factura.hijo("tipoNegociable").is_some()
    {
        return Err(INVALIDA);
    }
    let identidad = venta::identidad(
        db,
        a,
        &hoy,
        &ruc,
        venta::Fiscal {
            ambiente,
            inicio: 1,
        },
        aitrol::fiscal::TipoDocumento::NotaDebito,
    )
    .map_err(error)?;
    let contenido = generar(
        em,
        cab,
        &identidad.clave_acceso,
        &hoy,
        &numero,
        &sustento,
        motivo,
        codigo,
        tasa,
        base,
        iva,
    );
    firma::validar_xml(&estado.raiz_proyecto, "notaDebito", &contenido, false)?;
    let plan = partidas(db, a, &hoy, base, iva, true)?;
    let fiscal = json!({"clave_acceso":identidad.clave_acceso,"ambiente":ambiente.to_string(),"tipo_emision":"1","xml_generado":contenido,"nota_debito_aplicada":"0","nota_debito_operacion":operacion,"nota_debito_partidas":plan});
    let marca = marca(db);
    let nota = insertar_id(
        db,
        &format!(
            "INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_cliente,tercero,fecha,id_documento_origen,subtotal,impuesto,total,observacion,datos_factura,id_usuario_creacion,created_at,updated_at) VALUES (?,?,'ventas','notas-debito',?,0,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"
        ),
        mysql::Params::Positional(vec![
            a.empresa.into(),
            a.sucursal.into(),
            identidad.numero.into(),
            cliente.into(),
            tercero.into(),
            hoy.into(),
            id.into(),
            base.into(),
            iva.into(),
            total.into(),
            motivo.into(),
            fiscal.to_string().into(),
            usuario.into(),
        ]),
    )?;
    crate::modulos::proyectos::comercial::heredar(db,a.empresa,nota).map_err(error)?;
    db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,1000,?,?,?,?,?)",(a.empresa,nota,motivo,base*100,tasa*100,base,iva,total))?;
    Ok(nota)
}

pub(super) fn generar(
    em: &xml::Nodo<'_>,
    cab: &xml::Nodo<'_>,
    clave: &str,
    hoy: &str,
    numero: &str,
    sustento: &str,
    motivo: &str,
    codigo: u64,
    tasa: u64,
    base: u64,
    iva: u64,
) -> String {
    let mut xml=r#"<?xml version="1.0" encoding="UTF-8"?><notaDebito id="comprobante" version="1.0.0"><infoTributaria>"#.to_owned();
    campos(
        &mut xml,
        &[
            ("ambiente", &clave[23..24]),
            ("tipoEmision", "1"),
            ("razonSocial", em.valor("razonSocial")),
            ("nombreComercial", em.valor("nombreComercial")),
            ("ruc", em.valor("ruc")),
            ("claveAcceso", clave),
            ("codDoc", "05"),
            ("estab", &clave[24..27]),
            ("ptoEmi", &clave[27..30]),
            ("secuencial", &clave[30..39]),
            ("dirMatriz", em.valor("dirMatriz")),
            ("agenteRetencion", em.valor("agenteRetencion")),
            ("contribuyenteRimpe", em.valor("contribuyenteRimpe")),
        ],
    );
    xml.push_str("</infoTributaria><infoNotaDebito>");
    campos(
        &mut xml,
        &[
            ("fechaEmision", &fecha_xml(hoy)),
            ("dirEstablecimiento", cab.valor("dirEstablecimiento")),
            (
                "tipoIdentificacionComprador",
                cab.valor("tipoIdentificacionComprador"),
            ),
            ("razonSocialComprador", cab.valor("razonSocialComprador")),
            (
                "identificacionComprador",
                cab.valor("identificacionComprador"),
            ),
            ("contribuyenteEspecial", cab.valor("contribuyenteEspecial")),
            ("obligadoContabilidad", cab.valor("obligadoContabilidad")),
            ("codDocModificado", "01"),
            ("numDocModificado", numero),
            ("fechaEmisionDocSustento", &fecha_xml(sustento)),
            ("totalSinImpuestos", &decimal(base, 2)),
        ],
    );
    xml.push_str("<impuestos><impuesto>");
    campos(
        &mut xml,
        &[
            ("codigo", "2"),
            ("codigoPorcentaje", &codigo.to_string()),
            ("tarifa", &decimal(tasa * 100, 2)),
            ("baseImponible", &decimal(base, 2)),
            ("valor", &decimal(iva, 2)),
        ],
    );
    xml.push_str("</impuesto></impuestos>");
    campos(&mut xml, &[("valorTotal", &decimal(base + iva, 2))]);
    xml.push_str("</infoNotaDebito><motivos><motivo>");
    campos(&mut xml, &[("razon", motivo), ("valor", &decimal(base, 2))]);
    xml.push_str("</motivo></motivos></notaDebito>");
    xml
}

fn clave_recibida(db: &mut Conexion, a: &Ambito, id: u64, datos: &Value) -> Result<String, Error> {
    let (_, _, proveedor, _, _, _) = origen(db, a, id, false)?;
    let ruc: String = db
        .exec_first(
            "SELECT identificacion FROM erp_proveedores WHERE id_empresa=? AND id=?",
            (a.empresa, proveedor),
        )?
        .ok_or(INVALIDA)?;
    let clave = datos["clave_acceso"]
        .as_str()
        .and_then(aitrol::fiscal::clave_de_acceso)
        .filter(|c| {
            &c[8..10] == "05"
                && c[10..23] == ruc
                && matches!(c.as_bytes()[23], b'1' | b'2')
                && aitrol::fiscal::verificador(&c[..48])
                    .is_some_and(|n| n + b'0' == c.as_bytes()[48])
        })
        .ok_or(Error::Campo(
            "clave_acceso",
            "La clave de la nota debe ser válida y del proveedor de la factura.",
        ))?;
    Ok(clave.to_owned())
}

fn recibir(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    clave: &str,
    resultado: sri::Resultado,
    estado: &Estado,
) -> Result<u64, Error> {
    compra::bloquear_contexto(db, a).map_err(error)?;
    if super::importaciones_compra_datos::documento_vinculado(db,a.empresa,id)? {
        return Err(Error::Conflicto("Retira el gasto del expediente de importación antes de aplicar una nota de débito."));
    }
    let (numero, sustento, proveedor, tercero, _, _) = origen(db, a, id, false)?;
    if clave_recibida(db, a, id, &json!({"clave_acceso":clave}))? != clave {
        return Err(INVALIDA);
    }
    let nota_numero = format!("{}-{}-{}", &clave[24..27], &clave[27..30], &clave[30..39]);
    let campo = db.sql(
        "JSON_UNQUOTE(JSON_EXTRACT(datos_factura,'$.clave_acceso'))",
        "datos_factura->>'clave_acceso'",
    );
    let previa:Option<(u64,u64,Option<String>)>=db.exec_first(format!("SELECT id,id_documento_origen,{campo} FROM com_documentos WHERE id_empresa=? AND modulo='compras' AND tipo='notas-debito' AND emisor=? AND numero=?"),(a.empresa,proveedor,&nota_numero))?;
    if let Some((nota, origen, anterior)) = previa {
        return if origen == id && anterior.as_deref() == Some(clave) {
            Ok(nota)
        } else {
            Err(Error::Conflicto(
                "La nota ya se encuentra registrada en otra factura.",
            ))
        };
    }
    let autorizado = resultado
        .xml
        .as_ref()
        .filter(|_| resultado.estado == "AUTORIZADO")
        .ok_or(Error::Conflicto(
            "El SRI aún no devuelve una autorización válida para esta nota.",
        ))?;
    let autorizacion = xml::leer(autorizado).map_err(|_| INVALIDA)?;
    let comprobante = autorizacion.valor("comprobante");
    let nota_xml = xml::leer(comprobante).map_err(|_| INVALIDA)?;
    let em = nota_xml.hijo("infoTributaria").ok_or(INVALIDA)?;
    let info = nota_xml.hijo("infoNotaDebito").ok_or(INVALIDA)?;
    let ruc: String = db
        .exec_first("SELECT ruc FROM erp_empresas WHERE id=?", (a.empresa,))?
        .ok_or(INVALIDA)?;
    let fecha_nota = format!("{}-{}-{}", &clave[4..8], &clave[2..4], &clave[..2]);
    let (hoy, _) = fecha(db)?;
    if !aitrol::fiscal::fecha_iso_valida(&fecha_nota)
        || !fecha_nota.starts_with(&a.periodo.to_string())
        || fecha_nota < sustento
        || fecha_nota > hoy
        || nota_xml.nombre() != "notaDebito"
        || autorizacion.valor("estado") != "AUTORIZADO"
        || autorizacion.valor("numeroAutorizacion") != clave
        || em.valor("claveAcceso") != clave
        || em.valor("codDoc") != "05"
        || em.valor("ruc") != &clave[10..23]
        || info.valor("identificacionComprador") != ruc
        || info.valor("codDocModificado") != "01"
        || info.valor("numDocModificado") != numero
        || info.valor("fechaEmisionDocSustento") != fecha_xml(&sustento)
        || info.valor("fechaEmision") != fecha_xml(&fecha_nota)
    {
        return Err(INVALIDA);
    }
    firma::validar_xml(&estado.raiz_proyecto, "notaDebito", comprobante, true)?;
    let base = importe(info, "totalSinImpuestos")
        .filter(|n| (1..=9_999_999_999).contains(n))
        .ok_or(INVALIDA)?;
    let total = importe(info, "valorTotal").ok_or(INVALIDA)?;
    let iva = total.checked_sub(base).ok_or(INVALIDA)?;
    let impuestos = info.hijo("impuestos").ok_or(INVALIDA)?;
    let mut suma_base = 0_u64;
    let mut suma_iva = 0_u64;
    let mut detalle = Vec::new();
    for impuesto in &impuestos.hijos {
        if impuesto.valor("codigo") != "2" {
            return Err(Error::Conflicto(
                "Esta nota contiene tributos distintos del IVA que requieren revisión.",
            ));
        }
        let b = importe(impuesto, "baseImponible").ok_or(INVALIDA)?;
        let v = importe(impuesto, "valor").ok_or(INVALIDA)?;
        let tasa = importe(impuesto, "tarifa")
            .filter(|n| *n <= 10000)
            .ok_or(INVALIDA)?;
        suma_base = suma_base.checked_add(b).ok_or(INVALIDA)?;
        suma_iva = suma_iva.checked_add(v).ok_or(INVALIDA)?;
        detalle.push((b, v, tasa));
    }
    let motivos = nota_xml.hijo("motivos").ok_or(INVALIDA)?;
    let mut suma_motivos = 0_u64;
    let mut razones = Vec::new();
    for motivo in &motivos.hijos {
        suma_motivos = suma_motivos
            .checked_add(importe(motivo, "valor").ok_or(INVALIDA)?)
            .ok_or(INVALIDA)?;
        razones.push(motivo.valor("razon"));
    }
    if suma_base != base
        || suma_iva != iva
        || suma_motivos != base
        || detalle.is_empty()
        || razones.is_empty()
    {
        return Err(INVALIDA);
    }
    abierta(db, a, &fecha_nota)?;
    let plan = partidas(db, a, &fecha_nota, base, iva, false)?;
    let descripcion = razones.join(" · ");
    let observacion: String = descripcion.chars().take(500).collect();
    let linea: String = descripcion.chars().take(255).collect();
    let fiscal = json!({"clave_acceso":clave,"ambiente":&clave[23..24],"tipo_emision":"1","xml_generado":comprobante,"nota_debito_aplicada":"1","origen":"sri"});
    let marca = marca(db);
    let nota = insertar_id(
        db,
        &format!(
            "INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,emisor,id_proveedor,tercero,fecha,id_documento_origen,subtotal,impuesto,total,observacion,datos_factura,id_usuario_creacion,created_at,updated_at) VALUES (?,?,'compras','notas-debito',?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"
        ),
        mysql::Params::Positional(vec![
            a.empresa.into(),
            a.sucursal.into(),
            nota_numero.clone().into(),
            proveedor.into(),
            proveedor.into(),
            tercero.into(),
            fecha_nota.clone().into(),
            id.into(),
            base.into(),
            iva.into(),
            total.into(),
            observacion.into(),
            fiscal.to_string().into(),
            usuario.into(),
        ]),
    )?;
    for (base, iva, tasa) in detalle {
        db.exec_drop("INSERT INTO com_lineas (id_empresa,id_documento,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,1000,?,?,?,?,?)",(a.empresa,nota,&linea,base*100,tasa,base,iva,base+iva))?;
    }
    compra::publicar_asiento(
        db,
        a.empresa,
        usuario,
        nota,
        &fecha_nota,
        &format!("Nota de débito recibida {nota_numero}"),
        plan,
    )
    .map_err(error)?;
    let mensajes = json!(resultado.mensajes).to_string();
    let respuestas = Value::Array(
        resultado
            .intercambios
            .iter()
            .map(sri::Intercambio::json)
            .collect(),
    )
    .to_string();
    db.exec_drop(&format!("INSERT INTO com_sri_consultas (id_empresa,id_documento,id_usuario,estado,mensajes,respuestas_sri,xml_autorizado,created_at) VALUES (?,?,?,'AUTORIZADO',?,?,?,{marca})"),(a.empresa,nota,usuario,mensajes,respuestas,autorizado))?;
    Ok(nota)
}

async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
    emitida: bool,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let permiso = if emitida { VENTA } else { COMPRA };
    let config = estado.clone();
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(permiso, "escribir"),
        true,
        move |db, s| {
            let a = ambito(db, &s, emitida)?;
            let id = administracion::entero(&datos["id_documento_origen"]).ok_or(Error::Campo(
                "id_documento_origen",
                "Selecciona la factura de sustento.",
            ))?;
            let nota = registrar(db,&a,s.cuenta.usuario.id,id,&datos,&config,emitida)?;
            let destino = if emitida {
                format!("/tributario/comprobantes-electronicos/notas-debito/{nota}")
            } else {
                format!("/compras/notas-debito/{nota}")
            };
            Ok(if s.json {
                (
                    StatusCode::CREATED,
                    Json(json!({"data":{"id":nota,"url":destino}})),
                )
                    .into_response()
            } else {
                Redirect::to(&destino).into_response()
            })
        },
    )
    .await
}

pub(super) fn registrar(db:&mut Conexion,a:&Ambito,usuario:u64,id:u64,datos:&Value,config:&Estado,emitida:bool)->Result<u64,Error> {
    if emitida {
        let (hoy,_)=fecha(db)?;
        if datos["fecha"].as_str().is_some_and(|fecha|fecha!=hoy) {
            return Err(Error::Campo("fecha","La nota electrónica se emite con la fecha actual."));
        }
        return db.escritura(|db| emitir(db,a,usuario,id,datos,config));
    }
    let clave=clave_recibida(db,a,id,datos)?;
    if clave.as_bytes()[23]!=b'0'+ambiente_sri(db,a.empresa,config.fiscal.ambiente)? {
        return Err(Error::Campo("clave_acceso","La nota corresponde a otro ambiente del SRI."));
    }
    let consulta=sri::consultar(&clave,"notaDebito",#[cfg(test)] config.sri_simulado.as_deref());
    db.escritura(|db|recibir(db,a,usuario,id,&clave,consulta,config))
}

pub(in crate::modulos) fn aplicada_sql(db: &Conexion, alias: &str) -> String {
    let (inicio, fin) = (
        db.sql("JSON_UNQUOTE(JSON_EXTRACT(", "("),
        db.sql(",'$.nota_debito_aplicada'))", "->>'nota_debito_aplicada')"),
    );
    format!("COALESCE({inicio}{alias}.datos_factura{fin},'1')='1'")
}

pub(super) fn aplicar(db: &mut Conexion, s: &Sesion, nota: u64) -> Result<(), Error> {
    db.escritura(|db|{
        let a=Ambito{empresa:s.empresa,sucursal:s.sucursal()?,periodo:s.periodo(db)?};compra::bloquear_contexto(db,&a).map_err(error)?;
        let texto=db.sql("CHAR","TEXT");let(id,numero,fecha,total,fiscal):(u64,String,String,u64,String)=db.exec_first(format!("SELECT id_documento_origen,numero,CAST(fecha AS {texto}),total,datos_factura FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='ventas' AND tipo='notas-debito' AND anulado_at IS NULL FOR UPDATE"),(a.empresa,a.sucursal,nota))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let mut fiscal:Value=serde_json::from_str(&fiscal).map_err(|_|Error::Base)?;if fiscal["nota_debito_aplicada"]!="0"{return Ok(());}
        if !super::sri::estados(db,a.empresa,&[nota])?.get(&nota).is_some_and(|(estado,_)|estado=="AUTORIZADO") {
            return Err(Error::Conflicto("La nota debe estar autorizada y vigente en el SRI."));
        }
        let autorizado:String=db.exec_first("SELECT xml_autorizado FROM com_sri_consultas WHERE id_empresa=? AND id_documento=? AND estado='AUTORIZADO' AND xml_autorizado IS NOT NULL ORDER BY id DESC LIMIT 1",(a.empresa,nota))?.ok_or(Error::Conflicto("Espera la autorización del SRI."))?;
        let (sustento,_,_,_,_,_)=origen(db,&a,id,true)?;let autorizacion=xml::leer(&autorizado).map_err(|_|INVALIDA)?;let nodo=xml::leer(autorizacion.valor("comprobante")).map_err(|_|INVALIDA)?;let info=nodo.hijo("infoNotaDebito").ok_or(INVALIDA)?;
        if info.valor("numDocModificado")!=sustento||importe(info,"valorTotal")!=Some(total)||nodo.hijo("infoTributaria").ok_or(INVALIDA)?.valor("claveAcceso")!=fiscal["clave_acceso"].as_str().ok_or(INVALIDA)?{return Err(INVALIDA);}
        let plan:Vec<Partida>=serde_json::from_value(fiscal["nota_debito_partidas"].clone()).map_err(|_|Error::Base)?;
        compra::publicar_asiento(db,a.empresa,s.cuenta.usuario.id,nota,&fecha,&format!("Nota de débito {numero} · factura {sustento}"),plan).map_err(error)?;
        fiscal["nota_debito_aplicada"]=json!("1");let marca=marca(db);db.exec_drop(&format!("UPDATE com_documentos SET datos_factura=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(fiscal.to_string(),a.empresa,nota))?;Ok(())
    })
}
