use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

use axum::{
    Router,
    extract::{DefaultBodyLimit, Query, Request, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use serde_json::{Map, Value, json};

use super::{
    api::{self, Accion},
    opciones_cuentas, transaccion_empresa, validar_id,
};
use crate::{
    modulos::configuracion::{
        administracion::{self, Acceso, Error, Sesion, bandera, entero, opcional},
        persistencia::{Integracion, guardar_integracion, integracion},
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

pub const RUTA_INTEGRACION: &str = "/contabilidad/integraciones";
const RUTA_OPCIONES_INTEGRACION: &str = "/contabilidad/integraciones/opciones/cuentas";
const CLAVE: &str = "contabilidad.integraciones.index";
const TITULO: &str = "Contabilización automática";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_INTEGRACION, get(indice).put(guardar).post(guardar))
        .route(RUTA_OPCIONES_INTEGRACION, get(opciones))
        .route(
            "/api/v1/contabilidad/integraciones",
            get(indice_api).put(guardar_api),
        )
        .layer(DefaultBodyLimit::max(128 * 1024))
}

async fn indice_api(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    api::leer(estado, headers, CLAVE, move |db, empresa, _| {
        Ok(api::registro(presentar(integracion(db, empresa)?), None))
    })
    .await
}

async fn guardar_api(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let datos = match api::documento(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    api::ejecutar(
        estado,
        headers,
        CLAVE,
        Accion::Actualizar,
        move |db, contexto| {
            let datos = persistir(db, contexto.empresa, contexto.usuario, &datos)?;
            Ok(api::registro(presentar(datos), None))
        },
    )
    .await
}

fn presentar(datos: Integracion) -> Value {
    let mapa = |valores: Map<String, Value>| {
        if valores.is_empty() {
            json!([])
        } else {
            Value::Object(valores)
        }
    };
    json!({"activa": datos.activa, "fecha_inicio": datos.fecha,
        "reglas": mapa(datos.reglas), "tesoreria": mapa(datos.tesoreria)})
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE, "leer"),
        false,
        move |db, sesion| {
            let Integracion {
                activa,
                fecha,
                reglas,
                tesoreria,
            } = integracion(db, sesion.empresa)?;
            let datos =
                json!({"activa":activa,"fecha_inicio":fecha,"reglas":reglas,"tesoreria":tesoreria});
            pagina(
                db,
                &sesion,
                &datos,
                q.get("estado").is_some_and(|estado| estado == "guardado"),
                None,
            )
        },
    )
    .await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE, "actualizar"),
        false,
        move |db, sesion| opciones_cuentas(db, sesion.empresa, &q, true, true),
    )
    .await
}

async fn guardar(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    let formulario = request.method() == Method::POST;
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    if formulario && datos["_method"] != "PUT" {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE, "actualizar"),
        true,
        move |db, sesion| match persistir(db, sesion.empresa, sesion.cuenta.usuario.id, &datos) {
            Ok(_) => {
                Ok(Redirect::to("/contabilidad/integraciones?estado=guardado").into_response())
            }
            Err(Error::Campo(_, mensaje) | Error::CampoAnidado(_, mensaje)) if !sesion.json => {
                let mut respuesta = pagina(db, &sesion, &datos, false, Some(mensaje))?;
                *respuesta.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                Ok(respuesta)
            }
            Err(error) => Err(error),
        },
    )
    .await
}

fn mapa(valor: &Value, campo: &'static str) -> Result<Map<String, Value>, Error> {
    match valor {
        Value::Null => Ok(Map::new()),
        Value::Array(valores) if valores.is_empty() => Ok(Map::new()),
        Value::Object(valores) => Ok(valores.clone()),
        _ => Err(Error::Campo(campo, "Revisa las cuentas seleccionadas.")),
    }
}

fn cuenta(valor: &Value, campo: &'static str) -> Result<Option<u64>, Error> {
    if valor.is_null() || valor.as_str().is_some_and(|texto| texto.trim().is_empty()) {
        return Ok(None);
    }
    entero(valor)
        .and_then(validar_id)
        .map(Some)
        .ok_or(Error::Campo(campo, "Selecciona una cuenta válida."))
}

fn persistir(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    datos: &Value,
) -> Result<Integracion, Error> {
    let activa = bandera(&datos["activa"]).ok_or(Error::Campo(
        "activa",
        "Selecciona el tipo de contabilización.",
    ))?;
    let fecha = opcional(&datos["fecha_inicio"], "fecha_inicio", 10)?.map(str::to_owned);
    if activa && fecha.is_none() {
        return Err(Error::Campo(
            "fecha_inicio",
            "Indica desde cuándo se contabilizarán las operaciones.",
        ));
    }
    if fecha
        .as_ref()
        .is_some_and(|fecha| !aitrol::fiscal::fecha_iso_valida(fecha))
    {
        return Err(Error::Campo("fecha_inicio", "Ingresa una fecha válida."));
    }
    let reglas = mapa(&datos["reglas"], "reglas")?;
    let tesoreria = mapa(&datos["tesoreria"], "tesoreria")?;
    let catalogo = administracion::reglas_contables();
    if reglas.keys().any(|regla| !catalogo.contains_key(regla)) {
        return Err(Error::Campo(
            "reglas",
            "Selecciona reglas contables válidas.",
        ));
    }
    transaccion_empresa(db, empresa, |db| {
        let mut reglas_validas = Map::new();
        for (clave, valor) in reglas {
            if let Some(id) = cuenta(&valor, "reglas")
                .map_err(|error| error.con_ruta(format!("reglas.{clave}")))?
            {
                validar_cuenta(
                    db,
                    empresa,
                    id,
                    catalogo[&clave][1].as_str(),
                    false,
                    "reglas",
                )
                .map_err(|error| error.con_ruta(format!("reglas.{clave}")))?;
                reglas_validas.insert(clave, json!(id));
            }
        }
        let mut cuentas_usadas = HashSet::new();
        let mut tesoreria_valida = Map::new();
        // Las cuentas por cobrar a adquirentes se administran desde el POS y
        // deben conservarse cuando se editan las reglas generales de efectivo.
        let anterior=integracion(db,empresa)?;
        let adquirentes:HashSet<u64>=db.exec::<u64,_>("SELECT id FROM cb_cuentas WHERE id_empresa=? AND tipo='adquirente'",(empresa,))?.into_iter().collect();
        for adquirente in &adquirentes {
            if let Some(cuenta)=anterior.tesoreria.get(&adquirente.to_string()) {
                let id=entero(cuenta).ok_or(Error::Campo("tesoreria","Revisa la cuenta contable del adquirente POS."))?;
                if reglas_validas.values().any(|regla|entero(regla)==Some(id)) {
                    return Err(Error::Campo("reglas","La cuenta por cobrar al adquirente POS debe permanecer exclusiva para sus cobros y liquidaciones."));
                }
                cuentas_usadas.insert(id);
                tesoreria_valida.insert(adquirente.to_string(),cuenta.clone());
            }
        }
        for (clave, valor) in tesoreria {
            let caja = clave
                .parse::<u64>()
                .ok()
                .and_then(validar_id)
                .filter(|id| id.to_string() == clave)
                .ok_or(Error::Campo(
                    "tesoreria",
                    "Usa como clave el ID de la caja o banco.",
                ))?;
            let Some(id) = cuenta(&valor, "tesoreria")
                .map_err(|error| error.con_ruta(format!("tesoreria.{clave}")))?
            else {
                continue;
            };
            if adquirentes.contains(&caja) {
                if tesoreria_valida.get(&clave).and_then(entero)!=Some(id) {
                    return Err(Error::CampoAnidado(format!("tesoreria.{clave}"),"Gestiona la cuenta por cobrar del adquirente desde Punto de venta."));
                }
                continue;
            }
            if !cuentas_usadas.insert(id) {
                return Err(Error::Campo(
                    "tesoreria",
                    "Cada caja o banco debe tener una cuenta de efectivo diferente.",
                ));
            }
            if db
                .exec_first::<u64, _>(
                    "SELECT id FROM cb_cuentas WHERE id_empresa=? AND id=? AND moneda='USD' AND tipo IN ('caja','banco')",
                    (empresa, caja),
                )?
                .is_none()
            {
                return Err(Error::CampoAnidado(
                    format!("tesoreria.{clave}"),
                    "Selecciona una caja o banco en USD de tu empresa.",
                ));
            }
            validar_cuenta(db, empresa, id, Some("activo"), true, "tesoreria")
                .map_err(|error| error.con_ruta(format!("tesoreria.{clave}")))?;
            tesoreria_valida.insert(clave, json!(id));
        }
        let configuracion = Integracion {
            activa,
            fecha,
            reglas: reglas_validas,
            tesoreria: tesoreria_valida,
        };
        guardar_integracion(db, empresa, actor, configuracion.clone())?;
        Ok(configuracion)
    })
}

fn validar_cuenta(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
    clase: Option<&str>,
    efectivo: bool,
    campo: &'static str,
) -> Result<(), Error> {
    let cuenta: Option<(String, bool)> = db.exec_first(
        "SELECT clase,efectivo FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar",
        (empresa, id),
    )?;
    if cuenta
        .as_ref()
        .is_some_and(|(tipo, caja)| *caja == efectivo && clase.is_none_or(|clase| tipo == clase))
    {
        Ok(())
    } else {
        Err(Error::Campo(
            campo,
            "Selecciona una cuenta auxiliar activa de la clase indicada.",
        ))
    }
}

fn pagina(
    db: &mut Conexion,
    sesion: &Sesion,
    datos: &Value,
    guardado: bool,
    error: Option<&str>,
) -> Result<Response, Error> {
    let catalogo = administracion::reglas_contables();
    let cajas: Vec<(u64, String)> = db.exec(
        "SELECT id,CONCAT(codigo,' · ',nombre) FROM cb_cuentas
        WHERE id_empresa=? AND moneda='USD' AND tipo IN ('caja','banco') ORDER BY codigo,id",
        (sesion.empresa,),
    )?;
    let cuentas: HashMap<u64, String> = db
        .exec::<(u64, String), _>(
            "SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas
        WHERE id_empresa=? ORDER BY codigo,id",
            (sesion.empresa,),
        )?
        .into_iter()
        .collect();
    let editando = sesion.cuenta.permiso(CLAVE, "actualizar");
    let html = vista(datos, catalogo, &cajas, &cuentas, editando, guardado, error);
    sesion.pagina(db, TITULO, CLAVE, &html)
}

fn vista(
    datos: &Value,
    catalogo: &Map<String, Value>,
    cajas: &[(u64, String)],
    cuentas: &HashMap<u64, String>,
    editando: bool,
    guardado: bool,
    error: Option<&str>,
) -> String {
    let deshabilitado = if editando { "" } else { " disabled" };
    let estado = bandera(&datos["activa"]).unwrap_or(false);
    let manual = if estado { "" } else { " selected" };
    let automatica = if estado { " selected" } else { "" };
    let mut html = format!(
        r#"<h1 class="h4">{TITULO}</h1><form class="card" action="{RUTA_INTEGRACION}" method="post">
        <input type="hidden" name="_method" value="PUT"><fieldset{deshabilitado}><div class="card-body">"#
    );
    if guardado {
        html.push_str(
            r#"<p class="alert alert-success" role="status">Configuración contable guardada.</p>"#,
        );
    }
    if let Some(error) = error {
        write!(
            html,
            r#"<p class="alert alert-danger" role="alert">{}</p>"#,
            e(error)
        )
        .unwrap();
    }
    write!(html,r#"<div class="row g-3 mb-4"><label class="col-sm-6">Contabilización<select name="activa" class="form-select" required>
        <option value="0"{manual}>Manual</option><option value="1"{automatica}>Automática</option></select></label>
        <label class="col-sm-6">Fecha de inicio de la integración<input class="form-control" type="date" name="fecha_inicio" value="{}"></label></div>
        <p class="text-body-secondary">Cada operación automática requiere un período abierto y las cuentas correspondientes.</p>
        <h2 class="h6">Reglas contables</h2><div class="row g-3 mb-4">"#,
        e(datos["fecha_inicio"].as_str().unwrap_or_default())).unwrap();
    for (clave, regla) in catalogo {
        let clase = regla[1]
            .as_str()
            .map_or_else(String::new, |clase| format!("&amp;clase={}", e(clase)));
        let url = format!("{RUTA_OPCIONES_INTEGRACION}?efectivo=0{clase}");
        selector(
            &mut html,
            &format!("reglas[{clave}]"),
            regla[0].as_str().unwrap_or(clave),
            &url,
            entero(&datos["reglas"][clave]),
            cuentas,
        );
    }
    html.push_str(r#"</div><h2 class="h6">Cajas y bancos en USD</h2><div class="row g-3">"#);
    for (id, nombre) in cajas {
        let url = format!("{RUTA_OPCIONES_INTEGRACION}?efectivo=1&amp;clase=activo");
        selector(
            &mut html,
            &format!("tesoreria[{id}]"),
            nombre,
            &url,
            entero(&datos["tesoreria"][id.to_string()]),
            cuentas,
        );
    }
    if cajas.is_empty() {
        html.push_str(
            r#"<p class="text-body-secondary mb-0">Todavía no hay cajas o bancos en USD.</p>"#,
        );
    }
    html.push_str(r#"</div><p class="small text-body-secondary mt-3 mb-0">Las cuentas por cobrar a procesadores de tarjetas se gestionan en <a href="/ventas/punto-de-venta/adquirentes">Adquirentes POS</a>.</p></div></fieldset>"#);
    if editando {
        html.push_str(r#"<div class="card-footer text-end"><button class="btn btn-primary">Guardar reglas</button></div>"#);
    }
    html.push_str("</form>");
    html
}

fn selector(
    html: &mut String,
    nombre: &str,
    etiqueta: &str,
    url: &str,
    id: Option<u64>,
    cuentas: &HashMap<u64, String>,
) {
    write!(html,r#"<label class="col-sm-6 col-xl-4">{}<select class="form-select" name="{}" data-select2-min="0"
        data-select2-placeholder="Seleccionar cuenta" data-select2-url="{url}"><option value="">Seleccionar cuenta</option>"#,e(etiqueta),e(nombre)).unwrap();
    if let Some((id, texto)) = id.and_then(|id| cuentas.get(&id).map(|texto| (id, texto))) {
        write!(
            html,
            r#"<option value="{id}" selected>{}</option>"#,
            e(texto)
        )
        .unwrap();
    }
    html.push_str("</select></label>");
}

#[cfg(test)]
pub(super) mod pruebas {
    use super::*;

    pub(in crate::modulos::contabilidad) fn configuracion_web(
        db: &mut Conexion,
        pedir: &impl Fn(&str, &str, &str, &str, u16) -> String,
        empresa: u64,
        actor: u64,
        sesion: &str,
        efectivo: u64,
    ) {
        let sucursal = db
            .exec_first::<u64, _>(
                "SELECT id FROM erp_sucursales WHERE id_empresa=? LIMIT 1",
                (empresa,),
            )
            .unwrap()
            .unwrap();
        let caja = |db: &mut Conexion, codigo| {
            db.exec_first::<u64,_>(
            "INSERT INTO cb_cuentas (id_empresa,id_sucursal,codigo,nombre,tipo,moneda) VALUES (?,?,?,'Caja de prueba','caja','USD') RETURNING id",
            (empresa,sucursal,codigo)).unwrap().unwrap()
        };
        let caja_uno = caja(db, "TST1");
        let caja_dos = caja(db, "TST2");
        let clientes = db
            .exec_first::<u64, _>(
                "SELECT id FROM co_cuentas WHERE id_empresa=? AND codigo='AC.10.01'",
                (empresa,),
            )
            .unwrap()
            .unwrap();
        db.exec_drop("INSERT INTO co_integraciones (id_empresa,activa,reglas,tesoreria) VALUES (?,FALSE,'[]','[]')",(empresa,)).unwrap();
        let pantalla = pedir("GET", RUTA_INTEGRACION, sesion, "", 200);
        assert!(pantalla.contains("Cuentas por cobrar") && pantalla.contains("TST1"));
        let opciones = pedir(
            "GET",
            &format!("{RUTA_OPCIONES_INTEGRACION}?clase=activo&efectivo=1&q=Efectivo"),
            sesion,
            "",
            200,
        );
        assert!(opciones.contains("Efectivo manual") && !opciones.contains("Efectivo ficticio"));
        pedir("PUT", RUTA_INTEGRACION, sesion, "activa=1", 422);
        pedir(
            "PUT",
            RUTA_INTEGRACION,
            sesion,
            &format!("activa=0&reglas%5Bproveedores%5D={clientes}"),
            422,
        );
        pedir(
            "PUT",
            RUTA_INTEGRACION,
            sesion,
            &format!("activa=0&reglas%5Bclientes%5D={efectivo}"),
            422,
        );
        pedir(
            "PUT",
            RUTA_INTEGRACION,
            sesion,
            &format!(
                "activa=0&tesoreria%5B{caja_uno}%5D={efectivo}&tesoreria%5B{caja_dos}%5D={efectivo}"
            ),
            422,
        );
        pedir(
            "PUT",
            RUTA_INTEGRACION,
            sesion,
            &format!(
                "activa=1&fecha_inicio=2020-01-01&reglas%5Bclientes%5D={clientes}&tesoreria%5B{caja_uno}%5D={efectivo}"
            ),
            303,
        );
        let guardada = integracion(db, empresa).unwrap();
        assert!(guardada.activa);
        assert_eq!(guardada.fecha.as_deref(), Some("2020-01-01"));
        assert_eq!(guardada.reglas["clientes"], clientes);
        assert_eq!(guardada.tesoreria[&caja_uno.to_string()], efectivo);
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT id_usuario_modificacion FROM co_integraciones WHERE id_empresa=?",
                (empresa,)
            )
            .unwrap(),
            Some(actor)
        );
    }
}
