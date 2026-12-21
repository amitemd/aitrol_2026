mod capacidad;
mod datos;
mod plan;
pub(in crate::modulos) mod parcial;
pub(in crate::modulos) use datos::cuenta_inventario;
mod vista;

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            importaciones::identificador,
        },
        panel::infraestructura::fecha,
        selectores,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

use super::dominio::Ambito;
pub(in crate::modulos) const RUTA: &str = "/inventarios/fabricacion";
const MENU: &str = "inventarios.fabricacion.index";
const MOVIMIENTOS: &str = "inventarios.movimientos.index";
const CONTABILIDAD: &str = "contabilidad.asientos.index";

pub(in crate::modulos) fn rutas() -> Router<Estado> {
    Router::new()
        .merge(capacidad::rutas())
        .merge(parcial::rutas())
        .route(RUTA, get(indice))
        .route(
            "/inventarios/fabricacion/recetas",
            get(recetas).post(crear_receta),
        )
        .route(
            "/inventarios/fabricacion/recetas/crear",
            get(formulario_receta),
        )
        .route("/inventarios/fabricacion/recetas/{id}", get(ver_receta))
        .route("/inventarios/fabricacion/ordenes", post(crear_orden))
        .route(
            "/inventarios/fabricacion/ordenes/crear",
            get(formulario_orden),
        )
        .route("/inventarios/fabricacion/ordenes/{id}", get(ver_orden))
        .route(
            "/inventarios/fabricacion/ordenes/{id}/{accion}",
            post(operar),
        )
        .route("/inventarios/fabricacion/mrp", get(mrp))
        .route(
            "/inventarios/fabricacion/opciones/{catalogo}",
            get(opciones),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
}

fn ambito(db: &mut Conexion, s: &Sesion) -> Result<Ambito, Error> {
    Ok(Ambito {
        empresa: s.empresa,
        sucursal: s.sucursal()?,
        periodo: s.periodo(db)?,
    })
}

fn clave() -> Result<String, Error> {
    identificador().ok_or(Error::Base)
}

fn puede_contabilizar(s: &Sesion) -> bool {
    s.cuenta.permiso(MENU, "actualizar")
        && s.cuenta.permiso(MOVIMIENTOS, "escribir")
        && s.cuenta.permiso(CONTABILIDAD, "escribir")
}

fn respuesta(s: &Sesion, ruta: &str, id: u64, nuevo: bool, mensaje: &str) -> Response {
    if s.json {
        (
            if nuevo {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(json!({"data":{"id":id,"url":ruta},"message":mensaje})),
        )
            .into_response()
    } else {
        Redirect::to(ruta).into_response()
    }
}

fn visible(s: &Sesion, accion: &str) -> bool {
    s.cuenta.permiso(MENU, accion)
}

fn filtro(q: &HashMap<String, String>) -> Result<(&str, u64), Error> {
    let busqueda = q.get("q").map_or("", |t| t.trim());
    let pagina = q
        .get("page")
        .map_or(Some(1), |p| p.parse::<u64>().ok())
        .filter(|p| (1..=1_000_000).contains(p))
        .ok_or(Error::Campo("page", "La página no es válida."))?;
    if busqueda.chars().count() > 120 {
        return Err(Error::Campo(
            "q",
            "La búsqueda admite hasta 120 caracteres.",
        ));
    }
    Ok((busqueda, pagina))
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"leer"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let (busqueda,pagina)=filtro(&q)?;
        let estado=q.get("estado").map_or("",String::as_str);
        if !matches!(estado,""|"planificada"|"completada"|"cancelada"|"revertida"){return Err(Error::Campo("estado","Selecciona un estado válido."));}
        let patron=selectores::patron(busqueda);let texto=db.sql("CHAR","TEXT");
        let consulta=format!("FROM inv_fabricacion_ordenes o JOIN inv_fabricacion_recetas r ON r.id_empresa=o.id_empresa AND r.id=o.id_receta JOIN inv_productos p ON p.id_empresa=r.id_empresa AND p.id=r.id_producto JOIN inv_bodegas b ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega WHERE o.id_empresa=? AND o.id_sucursal=? AND (?='' OR o.estado=?) AND (LOWER(p.nombre) LIKE ? ESCAPE '!' OR LOWER(p.codigo) LIKE ? ESCAPE '!' OR CAST(o.id AS {texto}) LIKE ? ESCAPE '!')");
        let total:u64=db.exec_first(format!("SELECT COUNT(*) {consulta}"),(a.empresa,a.sucursal,estado,estado,&patron,&patron,&patron))?.unwrap_or(0);
        let pagina=pagina.min(total.div_ceil(25).max(1));
        let filas:Vec<vista::FilaOrden>=db.exec(format!("SELECT o.id,CONCAT(p.codigo,' · ',p.nombre),b.nombre,CAST(o.fecha_prevista AS {texto}),o.cantidad,o.estado,o.cantidad_producida,o.costo_total {consulta} ORDER BY o.id DESC LIMIT 25 OFFSET ?"),(a.empresa,a.sucursal,estado,estado,&patron,&patron,&patron,(pagina-1)*25))?;
        let abiertas:u64=db.exec_first("SELECT COUNT(*) FROM inv_fabricacion_ordenes WHERE id_empresa=? AND id_sucursal=? AND estado='planificada'",(a.empresa,a.sucursal))?.unwrap_or(0);
        let vigentes:u64=db.exec_first("SELECT COUNT(*) FROM inv_fabricacion_recetas WHERE id_empresa=? AND activa",(a.empresa,))?.unwrap_or(0);
        if s.json{return Ok(Json(json!({"data":filas,"total":total,"planificadas":abiertas,"recetas_vigentes":vigentes})).into_response());}
        s.pagina(db,"Fabricación y MRP",MENU,&vista::ordenes(&filas,busqueda,estado,pagina,total,abiertas,vigentes,visible(&s,"escribir")))
    }).await
}

async fn recetas(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"leer"),false,move|db,s|{
        let (busqueda,pagina)=filtro(&q)?;let patron=selectores::patron(busqueda);
        let consulta="FROM inv_fabricacion_recetas r JOIN inv_productos p ON p.id_empresa=r.id_empresa AND p.id=r.id_producto WHERE r.id_empresa=? AND (LOWER(r.nombre) LIKE ? ESCAPE '!' OR LOWER(p.codigo) LIKE ? ESCAPE '!' OR LOWER(p.nombre) LIKE ? ESCAPE '!')";
        let total:u64=db.exec_first(format!("SELECT COUNT(*) {consulta}"),(s.empresa,&patron,&patron,&patron))?.unwrap_or(0);
        let pagina=pagina.min(total.div_ceil(25).max(1));
        let filas:Vec<datos::Receta>=db.exec(format!("SELECT r.id,r.id_producto,CONCAT(p.codigo,' · ',p.nombre),r.nombre,r.version,r.rendimiento,r.activa {consulta} ORDER BY r.activa DESC,r.id DESC LIMIT 25 OFFSET ?"),(s.empresa,&patron,&patron,&patron,(pagina-1)*25))?;
        if s.json{return Ok(Json(json!({"data":filas,"total":total})).into_response());}
        s.pagina(db,"Listas de materiales",MENU,&vista::recetas(&filas,busqueda,pagina,total,visible(&s,"escribir")))
    }).await
}

async fn formulario_receta(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "escribir"),
        false,
        move |db, s| {
            let previa = if let Some(origen) = q.get("origen") {
                let id = origen
                    .parse::<u64>()
                    .map_err(|_| Error::Campo("origen", "Selecciona una receta válida."))?;
                Some((
                    datos::receta(db, s.empresa, id)?,
                    datos::componentes(db, s.empresa, id)?,
                    capacidad::pasos(db, s.empresa, id)?,
                ))
            } else {
                None
            };
            s.pagina(
                db,
                "Nueva lista de materiales",
                MENU,
                &vista::formulario_receta(previa.as_ref(), &clave()?),
            )
        },
    )
    .await
}

async fn crear_receta(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "escribir"),
        true,
        move |db, s| {
            let a = ambito(db, &s)?;
            let id = datos::crear_receta(db, &a, s.cuenta.usuario.id, &d)?;
            Ok(respuesta(
                &s,
                &format!("{RUTA}/recetas/{id}"),
                id,
                true,
                "Versión de la lista de materiales registrada.",
            ))
        },
    )
    .await
}

async fn ver_receta(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "leer"),
        false,
        move |db, s| {
            let receta = datos::receta(db, s.empresa, id)?;
            let materiales = datos::componentes(db, s.empresa, id)?;
            let pasos = capacidad::pasos(db, s.empresa, id)?;
            if s.json {
                return Ok(Json(
                    json!({"data":receta,"componentes":materiales,"operaciones":pasos}),
                )
                .into_response());
            }
            s.pagina(
                db,
                "Lista de materiales",
                MENU,
                &vista::receta(&receta, &materiales, &pasos, visible(&s, "escribir")),
            )
        },
    )
    .await
}

async fn formulario_orden(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"escribir"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let receta=if let Some(r)=q.get("receta"){Some(datos::receta(db,a.empresa,r.parse::<u64>().map_err(|_|Error::Campo("receta","Selecciona una receta válida."))?)?)}else{None};
        let (hoy,_)=fecha(db)?;
        let bodegas:Vec<(u64,String)>=db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND activo ORDER BY es_principal DESC,nombre,id",(a.empresa,a.sucursal))?;
        let cuenta:Option<(u64,String)>=db.exec_first("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND codigo='1.01.03.03' AND activo AND auxiliar AND clase='activo' AND NOT efectivo",(a.empresa,))?;
        let cantidad=q.get("cantidad").and_then(|c|super::compra::numero(Some(&Value::String(c.clone())),3)).filter(|c|*c>0&&*c<=1_000_000_000).unwrap_or(1000);
        let destino=q.get("destino").and_then(|b|b.parse::<u64>().ok()).filter(|id|bodegas.iter().any(|(b,_)|b==id));
        let prevista=q.get("fecha").filter(|f|aitrol::fiscal::fecha_iso_valida(f)&&f.as_str()>=hoy.as_str()).map_or(hoy.as_str(),String::as_str);
        s.pagina(db,"Nueva orden de fabricación",MENU,&vista::formulario_orden(receta.as_ref(),&bodegas,cuenta.as_ref(),&hoy,prevista,cantidad,destino,&clave()?))
    }).await
}

async fn crear_orden(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "escribir"),
        true,
        move |db, s| {
            let a = ambito(db, &s)?;
            let id = datos::crear_orden(db, &a, s.cuenta.usuario.id, &d)?;
            Ok(respuesta(
                &s,
                &format!("{RUTA}/ordenes/{id}"),
                id,
                true,
                "Orden de fabricación planificada.",
            ))
        },
    )
    .await
}

async fn ver_orden(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"leer"),false,move|db,s|{
        let a=ambito(db,&s)?;let orden=datos::orden(db,&a,id,false)?;
        let consumos=datos::consumos(db,&a,id)?;let controles=datos::controles(db,&a,id)?;
        let programa=capacidad::detalle_orden(db,&a,id)?;
        let parcial=parcial::resumen(db,&a,id)?;
        let bodega=|db:&mut Conexion,id|->Result<String,Error>{db.exec_first("SELECT CONCAT(codigo,' · ',nombre) FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=? AND id=?",(a.empresa,a.sucursal,id))?.ok_or(datos::NO_ENCONTRADO)};
        let origen=bodega(db,orden.bodega)?;let destino=bodega(db,orden.destino)?;
        let cuenta:String=db.exec_first("SELECT CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND id=?",(a.empresa,orden.cuenta_proceso))?.ok_or(datos::NO_ENCONTRADO)?;
        let existencias:Vec<(u64,u64)>=db.exec("SELECT id_producto,cantidad FROM inv_existencias WHERE id_empresa=? AND id_bodega=?",(a.empresa,orden.bodega))?;
        if s.json{return Ok(Json(json!({"data":{"id":orden.id,"estado":orden.estado,"cantidad":orden.cantidad,"cantidad_producida":orden.producida,"costo":orden.costo,"costo_merma":orden.costo_merma,"id_asiento":orden.asiento,"id_asiento_reversa":orden.reversa},"componentes":consumos,"calidad":controles,"operaciones":programa.operaciones,"reservas":programa.reservas,"ejecucion":programa.ejecucion,"eventos_operacion":programa.eventos,"reprogramaciones":programa.cambios,"reservas_historicas":programa.tramos_historicos,"parciales":parcial.json()})).into_response());}
        s.pagina(db,"Orden de fabricación",MENU,&vista::orden(&orden,&consumos,&controles,&programa,&parcial,&existencias,&origen,&destino,&cuenta,visible(&s,"actualizar"),puede_contabilizar(&s),&clave()?))
    }).await
}

async fn operar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, accion)): Path<(u64, String)>,
    req: Request,
) -> Response {
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "actualizar"),
        true,
        move |db, s| {
            let a = ambito(db, &s)?;
            let usuario = s.cuenta.usuario.id;
            if matches!(accion.as_str(), "completar" | "revertir") && !puede_contabilizar(&s) {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let mensaje = match accion.as_str() {
                "calidad" => {
                    datos::controlar(db, &a, usuario, id, &d)?;
                    "Inspección de calidad registrada."
                }
                "completar" => {
                    datos::completar(db, &a, usuario, id, &d)?;
                    "Producción completada, inventario y asiento contable registrados."
                }
                "cancelar" => {
                    datos::cancelar(db, &a, usuario, id, &d)?;
                    "Orden de fabricación cancelada."
                }
                "reprogramar" => {
                    capacidad::reprogramacion::reprogramar(db, &a, usuario, id, &d)?;
                    "Orden de fabricación reprogramada."
                }
                "revertir" => {
                    datos::revertir(db, &a, usuario, id, &d)?;
                    "Producción y asiento revertidos."
                }
                _ => return Err(datos::NO_ENCONTRADO),
            };
            Ok(respuesta(
                &s,
                &format!("{RUTA}/ordenes/{id}"),
                id,
                false,
                mensaje,
            ))
        },
    )
    .await
}

async fn mrp(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "leer"),
        false,
        move |db, s| {
            let a = ambito(db, &s)?;
            let (hoy, anio) = fecha(db)?;
            let hasta = q
                .get("hasta")
                .cloned()
                .unwrap_or_else(|| format!("{}-12-31", anio + 1));
            if !aitrol::fiscal::fecha_iso_valida(&hasta) {
                return Err(Error::Campo(
                    "hasta",
                    "Selecciona una fecha de planificación válida.",
                ));
            }
            let (filas, plan) = db.lectura(|db| {
                Ok::<_, Error>((datos::necesidades(db, &a, &hasta)?, plan::calcular(db, &a, &hasta)?))
            })?;
            if s.json {
                return Ok(Json(json!({"data":filas,"hasta":hasta,"plan_multinivel":plan.iter().map(plan::Fila::json).collect::<Vec<_>>()})).into_response());
            }
            s.pagina(
                db,
                "Planificación de materiales",
                MENU,
                &vista::mrp(&plan, &hoy, &hasta, visible(&s, "escribir"), s.cuenta.permiso("compras.ordenes-compra.index", "escribir")),
            )
        },
    )
    .await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"leer"),false,move|db,s|{
        let Some((patron,salto,inicial))=selectores::consulta(&q) else{return Err(Error::Campo("q","Revisa los datos de búsqueda."));};
        let filas:Vec<(u64,String)>=match catalogo.as_str(){
            "productos"=>db.exec("SELECT id,CONCAT(codigo,' · ',nombre,' · ',unidad) FROM inv_productos WHERE id_empresa=? AND activo AND tipo_producto='producto' AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",(s.empresa,&patron,&patron,salto))?,
            "recetas"=>db.exec("SELECT r.id,CONCAT(p.codigo,' · ',p.nombre,' · ',r.nombre,' v',r.version) FROM inv_fabricacion_recetas r JOIN inv_productos p ON p.id_empresa=r.id_empresa AND p.id=r.id_producto WHERE r.id_empresa=? AND r.activa AND p.activo AND (LOWER(r.nombre) LIKE ? ESCAPE '!' OR LOWER(p.nombre) LIKE ? ESCAPE '!' OR LOWER(p.codigo) LIKE ? ESCAPE '!') ORDER BY p.nombre,r.id LIMIT 21 OFFSET ?",(s.empresa,&patron,&patron,&patron,salto))?,
            "centros-trabajo"=>db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM inv_fabricacion_centros WHERE id_empresa=? AND activo AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",(s.empresa,&patron,&patron,salto))?,
            "cuentas-proceso"|"cuentas-merma"=>db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND activo AND auxiliar AND NOT efectivo AND clase=? AND (LOWER(nombre) LIKE ? ESCAPE '!' OR LOWER(codigo) LIKE ? ESCAPE '!') ORDER BY codigo,id LIMIT 21 OFFSET ?",(s.empresa,if catalogo=="cuentas-proceso"{"activo"}else{"gasto"},&patron,&patron,salto))?,
            _=>return Err(datos::NO_ENCONTRADO),
        };
        Ok(selectores::respuesta_catalogo(filas,inicial))
    }).await
}
