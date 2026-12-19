//! Papeles internos consolidados por empresa. No se transmiten al SRI.
use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error, Sesion},
        panel::infraestructura::{Cuenta,fecha},
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use serde_json::{Value, json};
use std::collections::HashMap;
mod archivos;
mod datos;
mod vista;
mod api_http;

struct ContextoTributario<'a> {
    empresa:u64,
    cuenta:&'a Cuenta,
}

impl<'a> From<&'a Sesion> for ContextoTributario<'a> {
    fn from(s:&'a Sesion)->Self{Self{empresa:s.empresa,cuenta:&s.cuenta}}
}

#[derive(Clone, Copy)]
struct Seccion {
    clave: &'static str,
    titulo: &'static str,
    icono: &'static str,
    ruta: &'static str,
    permiso: &'static str,
}
macro_rules! seccion {
    ($clave:literal,$nombre:literal,$icono:literal) => {
        Seccion {
            clave: $clave,
            titulo: $nombre,
            icono: $icono,
            ruta: concat!("/tributario/", $clave),
            permiso: concat!("tributario.", $clave, ".index"),
        }
    };
}
const FORMATOS: [Seccion; 4] = [
    seccion!("formulario-103", "Formulario 103", "bi-file-earmark-text"),
    seccion!("formulario-104", "Formulario 104", "bi-file-earmark-ruled"),
    seccion!("formulario-107", "Formulario 107", "bi-person-vcard"),
    seccion!("ats", "ATS", "bi-file-earmark-spreadsheet"),
];
const DECLARACIONES: Seccion = seccion!("declaraciones", "Declaraciones", "bi-journal-check");
const DOCUMENTOS: Seccion = seccion!("documentos", "Gestión documental", "bi-folder2-open");
const PROCESOS: Seccion = seccion!("procesos", "Procesos electrónicos", "bi-arrow-repeat");
const NOMINA: Seccion = Seccion {
    clave: "nomina",
    titulo: "Nómina anual",
    ruta: "/tributario/formulario-107/nomina",
    ..FORMATOS[2]
};
fn secciones() -> impl Iterator<Item = Seccion> {
    FORMATOS
        .into_iter()
        .chain([DECLARACIONES, DOCUMENTOS, PROCESOS])
}
pub(crate) fn ruta_menu(permiso: &str) -> Option<&'static str> {
    secciones().find(|s| s.permiso == permiso).map(|s| s.ruta)
}
impl Seccion {
    fn formato(self) -> bool {
        FORMATOS.iter().any(|s| s.clave == self.clave)
    }
}
type Filtros = HashMap<String, String>;
pub(crate) fn rutas() -> Router<Estado> {
    let mut router = Router::new();
    for seccion in secciones().chain([NOMINA]) {
        let ruta = seccion.ruta;
        let mut index = get(move |State(e), h: HeaderMap, Query(q): Query<Filtros>| {
            mostrar(e, h, seccion, None, "lista", q)
        });
        if seccion.formato() || matches!(seccion.clave, "nomina" | "documentos") {
            index = index.post(move |State(e), h: HeaderMap, r: Request| {
                guardar(e, h, seccion, None, "crear", r)
            });
            router = router.route(
                &format!("{ruta}/crear"),
                get(move |State(e), h: HeaderMap, Query(q): Query<Filtros>| {
                    mostrar(e, h, seccion, None, "crear", q)
                }),
            );
        }
        if seccion.clave == "documentos" {
            index = index.layer(DefaultBodyLimit::max(15 * 1024 * 1024));
        }
        router = router.route(ruta, index);
        if seccion.formato() || seccion.clave == "declaraciones" {
            router = router
                .route(
                    &format!("{ruta}/{{id}}"),
                    get(move |State(e), h: HeaderMap, Path(id): Path<u64>| {
                        mostrar(e, h, seccion, Some(id), "detalle", Filtros::new())
                    }),
                )
                .route(
                    &format!("{ruta}/{{id}}/exportar"),
                    get(move |State(e), h: HeaderMap, Path(id): Path<u64>| {
                        mostrar(e, h, seccion, Some(id), "exportar", Filtros::new())
                    }),
                );
            for accion in ["revisar", "reabrir", "registrar-entrega"] {
                router = router.route(
                    &format!("{ruta}/{{id}}/{accion}"),
                    get(move |State(e), h: HeaderMap, Path(id): Path<u64>| {
                        mostrar(e, h, seccion, Some(id), accion, Filtros::new())
                    })
                    .post(
                        move |State(e), h: HeaderMap, Path(id): Path<u64>, r: Request| {
                            guardar(e, h, seccion, Some(id), accion, r)
                        },
                    ),
                );
            }
        }
    }
    router.route(
        "/tributario/documentos/{id}/descargar",
        get(archivos::descargar),
    ).route("/tributario/documentos/opciones/declaraciones",get(api_http::opciones_web))
    .merge(api_http::rutas())
}

async fn mostrar(
    estado: Estado,
    headers: HeaderMap,
    seccion: Seccion,
    id: Option<u64>,
    accion: &'static str,
    q: Filtros,
) -> Response {
    let permiso = match accion {
        "crear" => "escribir",
        "lista" | "detalle" | "exportar" => "leer",
        _ => "actualizar",
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso(seccion.permiso, permiso),
        false,
        move |db, s| {
            let anio = s.periodo(db)?;
            if !s.cuenta.permiso(seccion.permiso, "leer") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let html = if let Some(id) = id {
                let papel = datos::obtener(db, &ContextoTributario::from(&s), Some(anio), seccion, id)?;
                match accion {
                    "exportar" => return vista::exportar(&papel),
                    "detalle" => vista::detalle(db, &s, seccion, &papel)?,
                    _ => vista::transicion(&s, seccion, &papel, accion)?,
                }
            } else if accion == "crear" {
                vista::crear(db, &s, anio, seccion, &q)?
            } else {
                vista::listado(db, &s, anio, seccion, &q)?
            };
            s.pagina(db, seccion.titulo, seccion.permiso, &html)
        },
    )
    .await
}

async fn guardar(
    estado: Estado,
    headers: HeaderMap,
    seccion: Seccion,
    id: Option<u64>,
    accion: &'static str,
    r: Request,
) -> Response {
    let entrada = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let permiso = if id.is_some() {
        "actualizar"
    } else {
        "escribir"
    };
    let raiz = estado.archivos_privados.clone();
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso(seccion.permiso, permiso),
        true,
        move |db, s| {
            if !s.cuenta.permiso(seccion.permiso, "leer") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let anio = s.periodo(db)?;
            let hoy = fecha(db)?.0;
            if administracion::entero(&entrada["ejercicio"]) != Some(u64::from(anio))
                || administracion::entero(&entrada["empresa"]) != Some(s.empresa)
            {
                return Err(Error::Conflicto(
                    "Cambió el contexto. Vuelve a abrir el formulario.",
                ));
            }
            let mut pendiente = None;
            let contexto=ContextoTributario::from(&s);
            let resultado = db.escritura(|db| -> Result<_, Error> {
                // Serializa preparación, revisión y registro de períodos que pudieran solaparse.
                db.exec_first::<u64, _>(
                    "SELECT id FROM erp_empresas WHERE id=? FOR UPDATE",
                    (s.empresa,),
                )?
                .ok_or(Error::Base)?;
                if let Some(id) = id {
                    let p = datos::obtener(db, &contexto, Some(anio), seccion, id)?;
                    datos::transicion(db, &contexto, &p, accion, &entrada, &hoy, &raiz)?;
                    return Ok((format!("{}/{id}", seccion.ruta), "Estado actualizado."));
                }
                match seccion.clave {
                    "nomina" => {
                        datos::nomina(db, &contexto, anio, &entrada, &hoy)?;
                        Ok((seccion.ruta.into(), "Nómina guardada."))
                    }
                    "documentos" => {
                        archivos::adjuntar(db, &contexto, Some(anio), &entrada, &raiz, &mut pendiente)?;
                        Ok((seccion.ruta.into(), "Respaldo guardado."))
                    }
                    _ => {
                        let id = datos::preparar(db, &contexto, anio, seccion, &entrada, &hoy)?;
                        Ok((
                            format!("{}/{id}", seccion.ruta),
                            "Papel de trabajo preparado.",
                        ))
                    }
                }
            });
            if resultado.is_err()
                && let Some(path) = pendiente
            {
                let _ = std::fs::remove_file(path);
            }
            let (url, mensaje) = resultado?;
            Ok(if s.json {
                Json(json!({"message":mensaje,"url":url})).into_response()
            } else {
                Redirect::to(&url).into_response()
            })
        },
    )
    .await
}

fn texto<'a>(v: &'a Value, campo: &'static str, max: usize) -> Result<&'a str, Error> {
    v[campo]
        .as_str()
        .map(str::trim)
        .filter(|x| !x.is_empty() && x.chars().count() <= max && !x.contains('\0'))
        .ok_or(Error::Campo(campo, "Revisa este campo."))
}

#[test]
fn rutas_tributarias_sin_conflictos() {
    let _ = rutas().merge(crate::modulos::comercial::http::rutas());
    assert_eq!(secciones().count(), 7);
}
