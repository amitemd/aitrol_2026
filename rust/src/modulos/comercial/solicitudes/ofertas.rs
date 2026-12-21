//! Comparación y adjudicación de ofertas de proveedores sobre solicitudes presupuestadas.
use super::super::{compra, recepcion::compatibilidad};
use super::*;
use crate::{
    modulos::{
        configuracion::persistencia::marca, contabilidad::transaccion_empresa,
        empresas::insertar_id, panel::infraestructura::existe,
    },
    persistencia::Consulta,
};

const WEB: &str = "/compras/solicitudes/{id}/ofertas";
const API: &str = "/api/v1/compras/solicitudes/{id}/ofertas";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(WEB, get(pagina_ofertas).post(registrar_web))
        .route(
            "/compras/solicitudes/{id}/ofertas/{oferta}/adjudicar",
            post(adjudicar_web),
        )
        .route(API, get(api_listar).post(api_registrar))
        .route(
            "/api/v1/compras/solicitudes/{id}/ofertas/{oferta}/adjudicar",
            post(api_adjudicar),
        )
}

pub(super) fn disponible(db: &mut Conexion) -> Result<bool, Error> {
    Ok(existe(db, "com_adjudicaciones_compra", None)?)
}

fn exigir_esquema(db: &mut Conexion) -> Result<(), Error> {
    if !disponible(db)? {
        return Err(Error::Conflicto(
            "El esquema de cotizaciones de proveedores requiere actualización.",
        ));
    }
    Ok(())
}

pub(super) fn hay_ofertas(db: &mut Conexion, a: Ambito, id: u64) -> Result<bool, Error> {
    if !disponible(db)? {
        return Ok(false);
    }
    Ok(db.exec_first::<u64,_>("SELECT id FROM com_ofertas_compra WHERE id_empresa=? AND id_sucursal=? AND id_solicitud=? LIMIT 1",(a.empresa,a.sucursal,id))?.is_some())
}

pub(super) struct Adjudicacion {
    pub proveedor: u64,
    pub nombre: String,
    pub(super) inicio: String,
    pub(super) fin: String,
}

pub(super) fn adjudicacion(
    db: &mut Conexion,
    a: Ambito,
    id: u64,
) -> Result<Option<Adjudicacion>, Error> {
    if !disponible(db)? {
        return Ok(None);
    }
    let texto = db.sql("CHAR", "TEXT");
    Ok(db.exec_first::<(u64,String,String,String),_>(format!("SELECT o.id_proveedor,o.proveedor,CAST(o.fecha AS {texto}),CAST(o.vigente_hasta AS {texto}) FROM com_adjudicaciones_compra j JOIN com_ofertas_compra o ON o.id_empresa=j.id_empresa AND o.id_solicitud=j.id_solicitud AND o.id=j.id_oferta WHERE j.id_empresa=? AND j.id_sucursal=? AND j.id_solicitud=?"),(a.empresa,a.sucursal,id))?
        .map(|(proveedor,nombre,inicio,fin)|Adjudicacion{proveedor,nombre,inicio,fin}))
}

pub(super) fn verificar_conversion(
    db: &mut Conexion,
    a: Ambito,
    id: u64,
    proveedor: u64,
    fecha: &str,
) -> Result<(), Error> {
    if let Some(j) = adjudicacion(db, a, id)? {
        if proveedor != j.proveedor {
            return Err(Error::Campo(
                "id_tercero",
                "La orden debe emitirse al proveedor adjudicado.",
            ));
        }
        if fecha < j.inicio.as_str() || fecha > j.fin.as_str() {
            return Err(Error::Campo(
                "fecha",
                "La orden debe emitirse dentro de la vigencia de la oferta adjudicada.",
            ));
        }
    }
    Ok(())
}

type Partida = (u64, Option<u64>, String, u64, u64);
fn partidas(db: &mut Conexion, a: Ambito, id: u64) -> Result<Vec<Partida>, Error> {
    Ok(db.exec("SELECT id,id_producto,descripcion,cantidad,tasa FROM com_lineas_solicitud_compra WHERE id_empresa=? AND id_solicitud=? ORDER BY id",(a.empresa,id))?)
}

struct Oferta {
    id: u64,
    proveedor: u64,
    nombre: String,
    referencia: String,
    fecha: String,
    vigente: String,
    plazo: u64,
    condiciones: Option<String>,
    subtotal: u64,
    impuesto: u64,
    total: u64,
    responsable: String,
}
type FilaOferta = (
    u64,
    u64,
    String,
    String,
    String,
    String,
    u64,
    Option<String>,
    u64,
    u64,
    u64,
    String,
);
impl From<FilaOferta> for Oferta {
    fn from(
        (
            id,
            proveedor,
            nombre,
            referencia,
            fecha,
            vigente,
            plazo,
            condiciones,
            subtotal,
            impuesto,
            total,
            responsable,
        ): FilaOferta,
    ) -> Self {
        Self {
            id,
            proveedor,
            nombre,
            referencia,
            fecha,
            vigente,
            plazo,
            condiciones,
            subtotal,
            impuesto,
            total,
            responsable,
        }
    }
}
impl Oferta {
    fn vigente(&self, hoy: &str) -> bool {
        self.fecha.as_str() <= hoy && hoy <= self.vigente.as_str()
    }
    fn presentar(&self, hoy: &str) -> Value {
        json!({"id":self.id,"id_proveedor":self.proveedor,"proveedor":self.nombre,"referencia":self.referencia,"fecha":self.fecha,"vigente_hasta":self.vigente,"vigente":self.vigente(hoy),"plazo_dias":self.plazo,"condiciones":self.condiciones,"subtotal":datos::decimal(self.subtotal,2),"impuesto":datos::decimal(self.impuesto,2),"total":datos::decimal(self.total,2),"responsable":self.responsable})
    }
}

fn listar(db: &mut Conexion, a: Ambito, id: u64) -> Result<Vec<Oferta>, Error> {
    let texto = db.sql("CHAR", "TEXT");
    Ok(db.exec::<FilaOferta,_>(format!("SELECT id,id_proveedor,proveedor,referencia,CAST(fecha AS {texto}),CAST(vigente_hasta AS {texto}),plazo_dias,condiciones,subtotal,impuesto,total,responsable FROM com_ofertas_compra WHERE id_empresa=? AND id_sucursal=? AND id_solicitud=? ORDER BY total,plazo_dias,id"),(a.empresa,a.sucursal,id))?.into_iter().map(Oferta::from).collect())
}

fn crear(
    db: &mut Conexion,
    a: Ambito,
    actor: Actor<'_>,
    id: u64,
    entrada: &Value,
) -> Result<u64, Error> {
    exigir_esquema(db)?;
    let proveedor = administracion::entero(&entrada["id_proveedor"])
        .filter(|i| *i > 0)
        .ok_or(Error::Campo("id_proveedor", "Selecciona un proveedor."))?;
    let referencia = datos::requerido(entrada, "referencia", 60)?.to_uppercase();
    if referencia.chars().count() > 60 {
        return Err(Error::Campo("referencia", "Usa hasta 60 caracteres."));
    }
    let fecha_oferta = datos::requerido(entrada, "fecha", 10)?;
    let vigente = datos::requerido(entrada, "vigente_hasta", 10)?;
    if !aitrol::fiscal::fecha_iso_valida(fecha_oferta)
        || !aitrol::fiscal::fecha_iso_valida(vigente)
        || fecha_oferta > vigente
    {
        return Err(Error::Campo(
            "vigente_hasta",
            "Revisa las fechas de la oferta.",
        ));
    }
    let plazo = administracion::entero(&entrada["plazo_dias"])
        .filter(|d| *d <= 3650)
        .ok_or(Error::Campo(
            "plazo_dias",
            "Indica el plazo de entrega en días, entre 0 y 3650.",
        ))?;
    let condiciones = administracion::opcional(&entrada["condiciones"], "condiciones", 500)?;
    let precios = entrada["precios"].as_object().ok_or(Error::Campo(
        "precios",
        "Completa el precio de cada partida solicitada.",
    ))?;
    transaccion_empresa(db, a.empresa, |db| {
        let s = datos::solicitud(db, a, id)?;
        let (hoy, _) = super::fecha(db)?;
        if s.estado != "pendiente" {
            return Err(Error::Conflicto("La solicitud ya fue revisada."));
        }
        if fecha_oferta < s.fecha.as_str() || fecha_oferta > hoy.as_str() {
            return Err(Error::Campo(
                "fecha",
                "La oferta debe estar fechada entre la solicitud y hoy.",
            ));
        }
        let nombre:String=db.exec_first("SELECT nombre FROM erp_proveedores WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL",(a.empresa,proveedor))?.ok_or(Error::Campo("id_proveedor","Selecciona un proveedor activo de tu empresa."))?;
        if db.exec_first::<u64,_>("SELECT id FROM com_ofertas_compra WHERE id_empresa=? AND id_solicitud=? AND id_proveedor=? AND referencia=?",(a.empresa,id,proveedor,&referencia))?.is_some(){return Err(Error::Conflicto("Ya existe una oferta de ese proveedor con esta referencia."));}
        let partidas = partidas(db, a, id)?;
        if partidas.is_empty() || precios.len() != partidas.len() {
            return Err(Error::Campo(
                "precios",
                "Debes cotizar todas las partidas de la solicitud.",
            ));
        }
        let lineas:Vec<Value>=partidas.iter().map(|(linea,producto,descripcion,cantidad,tasa)| {
            Ok(json!({"id_producto":producto,"descripcion":descripcion,"cantidad":datos::decimal(*cantidad,3),"tasa":datos::decimal(*tasa,2),"precio":precios.get(&linea.to_string()).ok_or(Error::Campo("precios","Falta el precio de una partida."))?}))
        }).collect::<Result<_,Error>>()?;
        let carga = json!({"lineas":lineas});
        let lineas = compra::preparar_lineas_solicitud(db, a.empresa, carga.as_object().unwrap())
            .map_err(compatibilidad)?;
        let subtotal: u64 = lineas.iter().map(|l| l.subtotal).sum();
        let impuesto: u64 = lineas.iter().map(|l| l.impuesto).sum();
        let marca = marca(db);
        let oferta = insertar_id(
            db,
            &format!(
                "INSERT INTO com_ofertas_compra(id_empresa,id_sucursal,id_solicitud,id_proveedor,referencia,proveedor,fecha,vigente_hasta,plazo_dias,condiciones,subtotal,impuesto,total,id_usuario,responsable,created_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,{marca})"
            ),
            mysql::Params::Positional(vec![
                a.empresa.into(),
                a.sucursal.into(),
                id.into(),
                proveedor.into(),
                referencia.into(),
                nombre.into(),
                fecha_oferta.into(),
                vigente.into(),
                plazo.into(),
                condiciones.into(),
                subtotal.into(),
                impuesto.into(),
                (subtotal + impuesto).into(),
                actor.id.into(),
                actor.nombre.into(),
            ]),
        )?;
        for (partida, linea) in partidas.iter().zip(lineas) {
            db.exec_drop("INSERT INTO com_lineas_oferta_compra(id_empresa,id_solicitud,id_oferta,id_linea_solicitud,precio,subtotal,impuesto,total) VALUES (?,?,?,?,?,?,?,?)",(a.empresa,id,oferta,partida.0,linea.precio,linea.subtotal,linea.impuesto,linea.subtotal+linea.impuesto))?;
        }
        Ok(oferta)
    })
}

fn adjudicar(
    db: &mut Conexion,
    a: Ambito,
    actor: Actor<'_>,
    id: u64,
    oferta: u64,
    entrada: &Value,
) -> Result<(), Error> {
    exigir_esquema(db)?;
    if !actor.revisor {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    let motivo = datos::requerido(entrada, "motivo", 500)?;
    transaccion_empresa(db, a.empresa, |db| {
        let s = datos::solicitud(db, a, id)?;
        if s.estado != "pendiente" {
            return Err(Error::Conflicto("La solicitud ya fue revisada."));
        }
        if s.autor == Some(actor.id) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        let (hoy, _) = super::fecha(db)?;
        let o = listar(db, a, id)?
            .into_iter()
            .find(|o| o.id == oferta)
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if !o.vigente(&hoy) {
            return Err(Error::Campo(
                "oferta",
                "La oferta está fuera de su vigencia.",
            ));
        }
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM com_ofertas_compra WHERE id_empresa=? AND id=? AND id_usuario=?",
                (a.empresa, oferta, actor.id),
            )?
            .is_some()
        {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        if db.exec_first::<u64,_>("SELECT id FROM erp_proveedores WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL",(a.empresa,o.proveedor))?.is_none(){return Err(Error::Campo("oferta","El proveedor ya no está activo."));}
        let p = datos::presupuesto(db, a, s.presupuesto)?;
        datos::verificar_presupuesto(&p, &s.fecha)?;
        if o.total > p.disponible()? {
            return Err(Error::Campo(
                "presupuesto",
                "El presupuesto disponible no cubre la oferta.",
            ));
        }
        let lineas:Vec<(u64,u64,u64,u64,u64)>=db.exec("SELECT id_linea_solicitud,precio,subtotal,impuesto,total FROM com_lineas_oferta_compra WHERE id_empresa=? AND id_solicitud=? AND id_oferta=? ORDER BY id_linea_solicitud",(a.empresa,id,oferta))?;
        if lineas.len() != partidas(db, a, id)?.len() {
            return Err(Error::Conflicto("La oferta no cubre todas las partidas."));
        }
        for (linea, precio, subtotal, iva, total) in lineas {
            db.exec_drop("UPDATE com_lineas_solicitud_compra SET precio=?,subtotal=?,impuesto=?,total=? WHERE id_empresa=? AND id_solicitud=? AND id=?",(precio,subtotal,iva,total,a.empresa,id,linea))?;
        }
        let marca = marca(db);
        db.exec_drop(&format!("INSERT INTO com_adjudicaciones_compra(id_empresa,id_sucursal,id_solicitud,id_oferta,total_estimado,id_usuario,responsable,motivo,created_at) VALUES (?,?,?,?,?,?,?,?,{marca})"),(a.empresa,a.sucursal,id,oferta,s.total,actor.id,actor.nombre,motivo))?;
        db.exec_drop("UPDATE com_solicitudes_compra SET subtotal=?,impuesto=?,total=? WHERE id_empresa=? AND id_sucursal=? AND id=?",(o.subtotal,o.impuesto,o.total,a.empresa,a.sucursal,id))?;
        datos::transicionar(db, a, actor, &s, "reservada", Some(motivo))?;
        Ok(())
    })
}

fn presentar(db: &mut Conexion, a: Ambito, id: u64) -> Result<Value, Error> {
    exigir_esquema(db)?;
    db.lectura(|db| {
        let s=datos::solicitud(db,a,id)?;
        let (hoy,_)=super::fecha(db)?;
        let partidas:Vec<_>=partidas(db,a,id)?.into_iter().map(|(id,_,descripcion,cantidad,tasa)|json!({"id":id,"descripcion":descripcion,"cantidad":datos::decimal(cantidad,3),"tasa":datos::decimal(tasa,2)})).collect();
        let ofertas= listar(db,a,id)?;
        let importes:Vec<(u64,u64,u64,u64,u64,u64)>=db.exec("SELECT id_oferta,id_linea_solicitud,precio,subtotal,impuesto,total FROM com_lineas_oferta_compra WHERE id_empresa=? AND id_solicitud=? ORDER BY id_linea_solicitud",(a.empresa,id))?;
        let ofertas:Vec<_>=ofertas.into_iter().map(|o| {let mut v=o.presentar(&hoy);v["lineas"]=json!(importes.iter().filter(|r|r.0==o.id).map(|(_,id,precio,base,iva,total)|json!({"id_linea":id,"precio":datos::decimal(*precio,4),"subtotal":datos::decimal(*base,2),"impuesto":datos::decimal(*iva,2),"total":datos::decimal(*total,2)})).collect::<Vec<_>>());v}).collect();
        let adjudicada=db.exec_first::<(u64,u64,String,String),_>("SELECT id_oferta,total_estimado,responsable,motivo FROM com_adjudicaciones_compra WHERE id_empresa=? AND id_sucursal=? AND id_solicitud=?",(a.empresa,a.sucursal,id))?.map(|(id,total,responsable,motivo)|json!({"id_oferta":id,"total_estimado":datos::decimal(total,2),"responsable":responsable,"motivo":motivo}));
        Ok(json!({"solicitud":s.presentar(),"partidas":partidas,"ofertas":ofertas,"adjudicacion":adjudicada,"hoy":hoy}))
    })
}

fn html(id: u64, v: &Value, escribir: bool, revisar: bool) -> String {
    let ruta = format!("{SOLICITUDES}/{id}/ofertas");
    let texto = |v: &Value, c: &str| e(v[c].as_str().unwrap_or(""));
    let pendiente = v["solicitud"]["estado"] == "pendiente";
    let mut html = format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><div class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{SOLICITUDES}/{id}"><i class="bi bi-arrow-left" aria-hidden="true"></i> Solicitud SOL-{id}</a><h1>Cotizaciones de proveedores</h1><p>Comparación de ofertas · SOL-{id}</p></div></header>"#
    );
    if let Some(ganadora) = v["adjudicacion"]["id_oferta"].as_u64() {
        write!(html,r#"<div class="alert alert-success">Oferta adjudicada #{ganadora} por {}. Motivo: {}. Total estimado original USD {}.</div>"#,texto(&v["adjudicacion"],"responsable"),texto(&v["adjudicacion"],"motivo"),texto(&v["adjudicacion"],"total_estimado")).unwrap();
    }
    html.push_str(r#"<section class="factura-seccion mb-3"><h2><i class="bi bi-bar-chart-line" aria-hidden="true"></i> Comparar ofertas</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Proveedor y referencia</th><th>Vigencia</th><th>Plazo de entrega</th><th class="text-end">Total USD</th><th>Decisión</th></tr></thead><tbody>"#);
    if let Some(filas) = v["ofertas"].as_array() {
        for o in filas {
            let oferta = o["id"].as_u64().unwrap();
            let vigente = o["vigente"].as_bool().unwrap_or(false);
            write!(html,r#"<tr><th scope="row">{}<small class="d-block fw-normal">{}</small><small class="d-block fw-normal text-body-secondary">{}</small></th><td>{} · {}</td><td>{} días</td><td class="text-end">{}</td><td>"#,texto(o,"proveedor"),texto(o,"referencia"),texto(o,"condiciones"),texto(o,"vigente_hasta"),if vigente{"Vigente"}else{"Fuera de vigencia"},o["plazo_dias"],texto(o,"total")).unwrap();
            if pendiente && revisar && vigente {
                write!(html,r#"<form method="post" action="{ruta}/{oferta}/adjudicar"><label class="form-label" for="motivo-{oferta}">Motivo</label><input id="motivo-{oferta}" name="motivo" maxlength="500" required class="form-control form-control-sm mb-2"><button class="btn btn-sm btn-primary">Adjudicar y reservar</button></form>"#).unwrap();
            }
            html.push_str("</td></tr>");
        }
        if filas.is_empty() {
            html.push_str(r#"<tr><td colspan="5" class="text-center text-body-secondary">Sin ofertas registradas.</td></tr>"#);
        }
    }
    html.push_str("</tbody></table></div></section>");
    if pendiente && escribir {
        write!(html,r#"<form class="factura-distribucion" method="post" action="{ruta}"><div class="factura-cuerpo"><section class="factura-seccion"><h2>Registrar oferta</h2><div class="row g-3"><div class="col-md-8"><label for="oferta-proveedor" class="form-label">Proveedor</label><select id="oferta-proveedor" name="id_proveedor" class="form-select" data-select2-url="/comercial/terceros/orden-compra" data-tercero-vincular="proveedor" data-select2-min="0" data-select2-placeholder="Buscar proveedor" required><option></option></select></div><div class="col-md-4"><label for="oferta-referencia" class="form-label">Referencia de oferta</label><input id="oferta-referencia" name="referencia" required maxlength="60" class="form-control"></div><div class="col-sm-4"><label for="oferta-fecha" class="form-label">Fecha</label><input id="oferta-fecha" name="fecha" type="date" required value="{}" class="form-control"></div><div class="col-sm-4"><label for="oferta-vigencia" class="form-label">Válida hasta</label><input id="oferta-vigencia" name="vigente_hasta" type="date" required class="form-control"></div><div class="col-sm-4"><label for="oferta-plazo" class="form-label">Entrega (días)</label><input id="oferta-plazo" name="plazo_dias" type="number" min="0" max="3650" required class="form-control"></div><div class="col-12"><label for="oferta-condiciones" class="form-label">Condiciones comerciales</label><textarea id="oferta-condiciones" name="condiciones" maxlength="500" class="form-control"></textarea></div></div></section><section class="factura-seccion factura-detalle"><h2>Precio de cada partida</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Producto o servicio</th><th>Cantidad</th><th>IVA %</th><th>Precio unitario USD</th></tr></thead><tbody>"#,texto(v,"hoy")).unwrap();
        for p in v["partidas"].as_array().into_iter().flatten() {
            let id = p["id"].as_u64().unwrap();
            write!(html,r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td><input aria-label="Precio partida {id}" class="form-control" name="precios[{id}]" type="number" min="0.0001" max="100000" step="0.0001" required></td></tr>"#,texto(p,"descripcion"),texto(p,"cantidad"),texto(p,"tasa")).unwrap();
        }
        write!(html,r#"</tbody></table></div></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-calculator" aria-hidden="true"></i> Referencia presupuestaria</h2><p>Estimación solicitada: <strong>USD {}</strong></p><p class="small text-body-secondary">Los importes se calculan al registrar la oferta. La adjudicación reserva el total seleccionado.</p><button class="btn btn-primary w-100" type="submit">Registrar oferta</button></section></aside></form>"#,texto(&v["solicitud"],"total")).unwrap();
    }
    html.push_str("</div></div>");
    html
}

async fn pagina_ofertas(State(e): State<Estado>, h: HeaderMap, Path(id): Path<String>) -> Response {
    administracion::ejecutar(
        e,
        h,
        Acceso::Operativo(ORDEN, "leer"),
        false,
        move |db, s| {
            let id = id_ruta(&id)?;
            let v = presentar(db, ambito(&s)?, id)?;
            let revisar = s.cuenta.permiso(APROBACION, "actualizar")
                && v["solicitud"]["id_usuario_creacion"].as_u64() != Some(s.cuenta.usuario.id);
            s.pagina(
                db,
                "Cotizaciones de proveedores",
                ORDEN,
                &html(id, &v, s.cuenta.permiso(ORDEN, "escribir"), revisar),
            )
        },
    )
    .await
}

async fn registrar_web(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    r: Request,
) -> Response {
    let entrada = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        e,
        h,
        Acceso::Operativo(ORDEN, "escribir"),
        true,
        move |db, s| {
            if !s.cuenta.permiso(ORDEN, "leer") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let id = id_ruta(&id)?;
            crear(db, ambito(&s)?, actor(&s), id, &entrada)?;
            Ok(Redirect::to(&format!("{SOLICITUDES}/{id}/ofertas")).into_response())
        },
    )
    .await
}

async fn adjudicar_web(
    State(e): State<Estado>,
    h: HeaderMap,
    Path((id, o)): Path<(String, String)>,
    r: Request,
) -> Response {
    let entrada = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        e,
        h,
        Acceso::Operativo(ORDEN, "leer"),
        true,
        move |db, s| {
            let id = id_ruta(&id)?;
            adjudicar(db, ambito(&s)?, actor(&s), id, id_ruta(&o)?, &entrada)?;
            Ok(Redirect::to(&format!("{SOLICITUDES}/{id}")).into_response())
        },
    )
    .await
}

async fn api_listar(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(f): Query<Filtros>,
) -> Response {
    api::ejecutar_con_alcance(e, h, ORDEN, Accion::Leer, "compras:leer", move |db, c| {
        let a = ambito_api(db, &c, &json!(f))?;
        Ok(Json(json!({"data":presentar(db,a,id_ruta(&id)?)?})).into_response())
    })
    .await
}

async fn api_registrar(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(f): Query<Filtros>,
    r: Request,
) -> Response {
    let entrada = match api::documento(r).await {
        Ok(v) => contexto_api(v, &f),
        Err(r) => return r,
    };
    api::ejecutar_con_requisitos(
        e,
        h,
        ORDEN,
        Accion::Leer,
        vec!["compras:leer", "compras:escribir"],
        vec![(ORDEN, Accion::Escribir)],
        move |db, c| {
            let a = ambito_api(db, &c, &entrada)?;
            let id = id_ruta(&id)?;
            let oferta = crear(db, a, actor_api(&c), id, &entrada)?;
            Ok((
                StatusCode::CREATED,
                Json(json!({"id_oferta":oferta,"data":presentar(db,a,id)?})),
            )
                .into_response())
        },
    )
    .await
}

async fn api_adjudicar(
    State(e): State<Estado>,
    h: HeaderMap,
    Path((id, o)): Path<(String, String)>,
    Query(f): Query<Filtros>,
    r: Request,
) -> Response {
    let entrada = match api::documento(r).await {
        Ok(v) => contexto_api(v, &f),
        Err(r) => return r,
    };
    api::ejecutar_con_requisitos(
        e,
        h,
        ORDEN,
        Accion::Leer,
        vec!["compras:leer", "compras:aprobar"],
        vec![(APROBACION, Accion::Actualizar)],
        move |db, c| {
            let a = ambito_api(db, &c, &entrada)?;
            let id = id_ruta(&id)?;
            adjudicar(db, a, actor_api(&c), id, id_ruta(&o)?, &entrada)?;
            Ok(Json(json!({"data":presentar(db,a,id)?})).into_response())
        },
    )
    .await
}
