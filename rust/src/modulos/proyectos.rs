pub(super) mod comercial;
pub(super) mod costos;
mod datos;
mod facturacion;
mod materiales;
mod vista;

use crate::{
    modulos::{
        comercial::dominio::Ambito,
        configuracion::administracion::{self, Acceso, Error, Sesion},
        panel::infraestructura::fecha,
        selectores,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::json;
use std::collections::HashMap;

pub(super) const RUTA: &str = "/proyectos";
const MENU: &str = "proyectos.index";

pub(crate) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(indice).post(crear))
        .route("/proyectos/crear", get(formulario))
        .route("/proyectos/opciones/{catalogo}", get(opciones))
        .route("/proyectos/{id}", get(detalle).post(actualizar))
        .route("/proyectos/{id}/estado", post(estado_proyecto))
        .route("/proyectos/{id}/recursos", post(recurso))
        .route("/proyectos/{id}/presupuestos", post(presupuesto))
        .route(
            "/proyectos/{id}/presupuestos/{registro}",
            post(revisar_presupuesto),
        )
        .route("/proyectos/{id}/tareas", post(tarea))
        .route("/proyectos/{id}/tareas/{registro}", post(actualizar_tarea))
        .route(
            "/proyectos/{id}/tareas/{registro}/estado",
            post(estado_tarea),
        )
        .route("/proyectos/{id}/tiempos", post(tiempo))
        .route("/proyectos/{id}/tiempos/{registro}", post(revisar_tiempo))
        .route("/proyectos/{id}/facturar", post(facturar))
        .route(
            "/proyectos/{id}/facturacion/{registro}/liberar",
            post(liberar_factura),
        )
        .route("/proyectos/{id}/costos", post(registrar_costo))
        .route(
            "/proyectos/{id}/costos/{registro}/revertir",
            post(revertir_costo),
        )
        .route(
            "/proyectos/{id}/opciones-costos/{catalogo}",
            get(opciones_costos),
        )
        .route("/proyectos/{id}/materiales", post(registrar_material))
        .route(
            "/proyectos/{id}/materiales/{registro}/revertir",
            post(revertir_material),
        )
        .route(
            "/proyectos/{id}/opciones-materiales/productos",
            get(opciones_materiales),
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
    crate::modulos::configuracion::importaciones::identificador().ok_or(Error::Base)
}

fn resultado(
    s: &Sesion,
    proyecto: u64,
    registro: Option<u64>,
    nuevo: bool,
    mensaje: &str,
) -> Response {
    let url = format!("{RUTA}/{proyecto}");
    if s.json {
        (
            if nuevo {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(json!({"data":{"id":proyecto,"registro":registro,"url":url},"message":mensaje})),
        )
            .into_response()
    } else {
        Redirect::to(&url).into_response()
    }
}

async fn indice(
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
            let buscar = q.get("q").map_or("", |s| s.trim());
            if buscar.chars().count() > 120 {
                return Err(Error::Campo("q", "La búsqueda es demasiado extensa."));
            }
            let estado = q.get("estado").map_or("", String::as_str);
            if !matches!(estado, "" | "borrador" | "activo" | "cerrado" | "cancelado") {
                return Err(Error::Campo("estado", "Selecciona un estado válido."));
            }
            let pagina = q
                .get("page")
                .and_then(|p| p.parse::<u64>().ok())
                .unwrap_or(1)
                .clamp(1, 1000);
            let (total, filas) = datos::listado(
                db,
                &a,
                &selectores::patron(buscar),
                estado,
                (pagina - 1) * 50,
            )?;
            if s.json {
                return Ok(Json(json!({"data":filas,"total":total,"page":pagina})).into_response());
            }
            s.pagina(
                db,
                "Proyectos y rentabilidad",
                MENU,
                &vista::listado(
                    &filas,
                    total,
                    pagina,
                    buscar,
                    estado,
                    s.cuenta.permiso(MENU, "escribir"),
                ),
            )
        },
    )
    .await
}

async fn formulario(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "escribir"),
        false,
        move |db, s| {
            ambito(db, &s)?;
            let (hoy, _) = fecha(db)?;
            s.pagina(
                db,
                "Nuevo proyecto",
                MENU,
                &vista::formulario(&hoy, &clave()?),
            )
        },
    )
    .await
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap, req: Request) -> Response {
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
            let (id, nuevo) = datos::crear(db, &a, s.cuenta.usuario.id, &d)?;
            Ok(resultado(&s, id, None, nuevo, "Proyecto registrado."))
        },
    )
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"leer"),false,move|db,s|{
        let a=ambito(db,&s)?;let p=datos::proyecto(db,&a,id,false)?;let (hoy,_)=fecha(db)?;
        let r=datos::resumen(db,&a,&p,&hoy)?;let tareas=datos::tareas(db,&a,id)?;let recursos=datos::recursos(db,&a,id)?;
        let presupuestos=datos::presupuestos(db,&a,id)?;let tiempos=datos::tiempos(db,&a,id)?;let documentos=datos::documentos(db,&a,id)?;let eventos=datos::eventos(db,&a,id)?;
        let pendientes=facturacion::pendientes(db,&a,id)?;let facturas_horas=facturacion::historial(db,&a,id)?;let costos=costos::historial(db,&a,id)?;
        let materiales=materiales::historial(db,&a,id)?;
        if s.json{return Ok(Json(json!({"data":p.json(),"resumen":r.json(),"tareas":tareas,"recursos":recursos,"presupuestos":presupuestos,"tiempos":tiempos,"documentos":documentos,"eventos":eventos,"horas_por_facturar":pendientes,"facturacion_horas":facturas_horas,"costos_asignados":costos,"materiales":materiales})).into_response());}
        let bodegas=materiales::bodegas(db,&a)?;
        let tarifas=crate::modulos::comercial::venta::tarifas(db,a.empresa,&hoy).map_err(crate::modulos::comercial::compatibilidad_contable)?;
        let cliente=p.cliente.map(|id|db.exec_first::<String,_>("SELECT CONCAT(p.identificacion,' · ',p.nombre) FROM erp_clientes c JOIN personas p ON p.id=c.id_persona WHERE c.id_empresa=? AND c.id=?",(a.empresa,id))).transpose()?.flatten();
        let responsable=p.responsable.map(|id|db.exec_first::<String,_>("SELECT name FROM users WHERE id_empresa=? AND id=?",(a.empresa,id))).transpose()?.flatten();
        let centro:String=db.exec_first("SELECT CONCAT(codigo,' · ',nombre) FROM co_centros_costos WHERE id_empresa=? AND id=?",(a.empresa,p.centro))?.ok_or(Error::Base)?;
        let d=vista::Detalle{p:&p,r:&r,tareas:&tareas,recursos:&recursos,presupuestos:&presupuestos,tiempos:&tiempos,documentos:&documentos,eventos:&eventos,cliente:cliente.as_deref(),responsable:responsable.as_deref(),centro:&centro,hoy:&hoy,escribir:s.cuenta.permiso(MENU,"escribir"),actualizar:s.cuenta.permiso(MENU,"actualizar"),pendientes:&pendientes,facturas_horas:&facturas_horas,costos:&costos,tarifas:&tarifas,puede_facturar:s.cuenta.permiso("ventas.documentos.index","escribir"),puede_liberar:s.cuenta.permiso("ventas.documentos.index","actualizar"),puede_costos:s.cuenta.permiso("contabilidad.asientos.index","escribir")&&s.cuenta.permiso("contabilidad.asientos.index","leer"),puede_revertir_costos:s.cuenta.permiso("contabilidad.asientos.index","actualizar"),materiales:&materiales,bodegas:&bodegas,puede_materiales:s.cuenta.permiso("inventarios.movimientos.index","escribir")&&s.cuenta.permiso("contabilidad.asientos.index","escribir")&&s.cuenta.permiso("contabilidad.asientos.index","leer"),puede_revertir_materiales:s.cuenta.permiso("inventarios.movimientos.index","actualizar")&&s.cuenta.permiso("contabilidad.asientos.index","actualizar")};
        s.pagina(db,"Proyecto",MENU,&vista::detalle(d,&clave()?))
    }).await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(catalogo): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "leer"),
        false,
        move |db, s| {
            let a = ambito(db, &s)?;
            let Some((patron, salto, inicial)) = selectores::consulta(&q) else {
                return Err(Error::Campo("q", "Revisa los datos de búsqueda."));
            };
            Ok(selectores::respuesta_catalogo(
                datos::opciones(db, &a, &catalogo, &patron, salto)?,
                inicial,
            ))
        },
    )
    .await
}

async fn facturar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    req: Request,
) -> Response {
    let fiscal = estado.fiscal;
    let raiz = estado.raiz_proyecto.clone();
    let d = match administracion::datos(req).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(MENU,"actualizar"),true,move|db,s|{
        if !s.cuenta.permiso("ventas.documentos.index","escribir"){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let a=ambito(db,&s)?;let (registro,factura,nuevo)=facturacion::registrar(db,&a,s.cuenta.usuario.id,id,&d,fiscal,&raiz)?;
        if s.json{return Ok((if nuevo{StatusCode::CREATED}else{StatusCode::OK},Json(json!({"data":{"id":id,"registro":registro,"factura":factura,"url":format!("{RUTA}/{id}")},"message":"Factura de horas registrada y contabilizada."}))).into_response());}
        Ok(Redirect::to(&format!("{RUTA}/{id}")).into_response())
    }).await
}

async fn liberar_factura(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, registro)): Path<(u64, u64)>,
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
            if !s.cuenta.permiso("ventas.documentos.index", "actualizar") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            facturacion::liberar(db, &a, s.cuenta.usuario.id, id, registro, &d)?;
            Ok(resultado(
                &s,
                id,
                Some(registro),
                false,
                "Horas liberadas para facturación.",
            ))
        },
    )
    .await
}

async fn registrar_costo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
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
            if !s.cuenta.permiso("contabilidad.asientos.index", "escribir")
                || !s.cuenta.permiso("contabilidad.asientos.index", "leer")
            {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            let (registro, nuevo) = costos::registrar(db, &a, s.cuenta.usuario.id, id, &d)?;
            Ok(resultado(
                &s,
                id,
                Some(registro),
                nuevo,
                "Costo asignado y contabilizado.",
            ))
        },
    )
    .await
}

async fn revertir_costo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, registro)): Path<(u64, u64)>,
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
            if !s
                .cuenta
                .permiso("contabilidad.asientos.index", "actualizar")
            {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            costos::revertir(db, &a, s.cuenta.usuario.id, id, registro, &d)?;
            Ok(resultado(
                &s,
                id,
                Some(registro),
                false,
                "Asignación revertida.",
            ))
        },
    )
    .await
}

async fn opciones_costos(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, catalogo)): Path<(u64, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "actualizar"),
        false,
        move |db, s| {
            if !s.cuenta.permiso("contabilidad.asientos.index", "leer") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            let p = datos::proyecto(db, &a, id, false)?;
            let Some((patron, salto, inicial)) = selectores::consulta(&q) else {
                return Err(Error::Campo("q", "Revisa los datos de búsqueda."));
            };
            let filas = match catalogo.as_str() {
                "fuentes" => costos::fuentes(db, &a, &p, &patron, salto)?,
                "cuentas" => costos::cuentas(db, &a, &patron, salto)?,
                _ => return Err(datos::NO_ENCONTRADO),
            };
            Ok(selectores::respuesta_catalogo(filas, inicial))
        },
    )
    .await
}

async fn registrar_material(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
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
            if !s
                .cuenta
                .permiso("inventarios.movimientos.index", "escribir")
                || !s.cuenta.permiso("contabilidad.asientos.index", "escribir")
            {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            let (registro, nuevo) = materiales::registrar(db, &a, s.cuenta.usuario.id, id, &d)?;
            Ok(resultado(
                &s,
                id,
                Some(registro),
                nuevo,
                "Material consumido y contabilizado.",
            ))
        },
    )
    .await
}

async fn revertir_material(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, registro)): Path<(u64, u64)>,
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
            if !s
                .cuenta
                .permiso("inventarios.movimientos.index", "actualizar")
                || !s
                    .cuenta
                    .permiso("contabilidad.asientos.index", "actualizar")
            {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            materiales::revertir(db, &a, s.cuenta.usuario.id, id, registro, &d)?;
            Ok(resultado(
                &s,
                id,
                Some(registro),
                false,
                "Material devuelto y asiento revertido.",
            ))
        },
    )
    .await
}

async fn opciones_materiales(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(MENU, "actualizar"),
        false,
        move |db, s| {
            if !s
                .cuenta
                .permiso("inventarios.movimientos.index", "escribir")
            {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            datos::proyecto(db, &a, id, false)?;
            let Some((patron, salto, inicial)) = selectores::consulta(&q) else {
                return Err(Error::Campo("q", "Revisa los datos de búsqueda."));
            };
            Ok(selectores::respuesta_catalogo(
                materiales::productos(db, &a, &patron, salto)?,
                inicial,
            ))
        },
    )
    .await
}

// Los formularios comparten el control de sesión, permisos, ámbito y respuesta.
macro_rules! operacion {
    ($nombre:ident,$permiso:literal,$funcion:ident,$mensaje:literal,crear) => {
        async fn $nombre(
            State(estado): State<Estado>,
            headers: HeaderMap,
            Path(id): Path<u64>,
            req: Request,
        ) -> Response {
            let d = match administracion::datos(req).await {
                Ok(d) => d,
                Err(r) => return r,
            };
            administracion::ejecutar(
                estado,
                headers,
                Acceso::Operativo(MENU, $permiso),
                true,
                move |db, s| {
                    let a = ambito(db, &s)?;
                    let (registro, nuevo) = datos::$funcion(db, &a, s.cuenta.usuario.id, id, &d)?;
                    Ok(resultado(&s, id, Some(registro), nuevo, $mensaje))
                },
            )
            .await
        }
    };
    ($nombre:ident,$permiso:literal,$funcion:ident,$mensaje:literal,proyecto) => {
        async fn $nombre(
            State(estado): State<Estado>,
            headers: HeaderMap,
            Path(id): Path<u64>,
            req: Request,
        ) -> Response {
            let d = match administracion::datos(req).await {
                Ok(d) => d,
                Err(r) => return r,
            };
            administracion::ejecutar(
                estado,
                headers,
                Acceso::Operativo(MENU, $permiso),
                true,
                move |db, s| {
                    let a = ambito(db, &s)?;
                    datos::$funcion(db, &a, s.cuenta.usuario.id, id, &d)?;
                    Ok(resultado(&s, id, None, false, $mensaje))
                },
            )
            .await
        }
    };
    ($nombre:ident,$permiso:literal,$funcion:ident,$mensaje:literal,registro) => {
        async fn $nombre(
            State(estado): State<Estado>,
            headers: HeaderMap,
            Path((id, registro)): Path<(u64, u64)>,
            req: Request,
        ) -> Response {
            let d = match administracion::datos(req).await {
                Ok(d) => d,
                Err(r) => return r,
            };
            administracion::ejecutar(
                estado,
                headers,
                Acceso::Operativo(MENU, $permiso),
                true,
                move |db, s| {
                    let a = ambito(db, &s)?;
                    datos::$funcion(db, &a, s.cuenta.usuario.id, id, registro, &d)?;
                    Ok(resultado(&s, id, Some(registro), false, $mensaje))
                },
            )
            .await
        }
    };
}

operacion!(
    actualizar,
    "actualizar",
    actualizar,
    "Proyecto actualizado.",
    proyecto
);
operacion!(
    estado_proyecto,
    "actualizar",
    cambiar_estado,
    "Estado actualizado.",
    proyecto
);
operacion!(recurso, "actualizar", recurso, "Recurso registrado.", crear);
operacion!(
    presupuesto,
    "escribir",
    presupuesto,
    "Presupuesto registrado.",
    crear
);
operacion!(
    revisar_presupuesto,
    "actualizar",
    revisar_presupuesto,
    "Presupuesto revisado.",
    registro
);
operacion!(tarea, "escribir", crear_tarea, "Tarea registrada.", crear);
operacion!(
    actualizar_tarea,
    "actualizar",
    actualizar_tarea,
    "Tarea actualizada.",
    registro
);
operacion!(
    estado_tarea,
    "actualizar",
    estado_tarea,
    "Avance registrado.",
    registro
);
operacion!(
    tiempo,
    "escribir",
    registrar_tiempo,
    "Tiempo registrado.",
    crear
);
operacion!(
    revisar_tiempo,
    "actualizar",
    revisar_tiempo,
    "Tiempo revisado.",
    registro
);
