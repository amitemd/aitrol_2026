use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, OriginalUri, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, patch, post},
};
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};

use super::{
    configuracion::{
        administracion::{self, Acceso, Error, Sesion},
        persistencia::marca,
    },
    contabilidad::transaccion_empresa,
    empresas::insertar_id,
};
use crate::{
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

#[path = "rrhh_gestion.rs"]
mod gestion;
#[path = "rrhh_nomina.rs"]
mod nomina;
#[path = "rrhh_vistas.rs"]
mod vistas;
#[path = "rrhh_expediente.rs"]
mod expediente;
#[path = "rrhh_prestamos.rs"]
mod prestamos;
#[path = "rrhh_asientos.rs"]
mod asientos;
#[path = "rrhh_liquidaciones.rs"]
mod liquidaciones;

#[derive(Clone, Copy)]
struct Seccion {
    clave: &'static str,
    titulo: &'static str,
    icono: &'static str,
    alta: &'static str,
    ruta: &'static str,
    permiso: &'static str,
}

macro_rules! seccion {
    ($clave:literal, $titulo:literal, $icono:literal, $alta:literal) => {
        Seccion {
            clave: $clave,
            titulo: $titulo,
            icono: $icono,
            alta: $alta,
            ruta: concat!("/rrhh/", $clave),
            permiso: concat!("rrhh.", $clave, ".index"),
        }
    };
}

const SECCIONES: &[Seccion] = &[
    seccion!("panel", "Panel de RR. HH.", "bi-grid", ""),
    seccion!("empleados", "Empleados", "bi-people", "Nuevo empleado"),
    seccion!(
        "contratos",
        "Contratos",
        "bi-file-earmark-text",
        "Nuevo contrato"
    ),
    seccion!(
        "organizacion",
        "Organización y configuración",
        "bi-diagram-3",
        "Nuevo registro"
    ),
    seccion!(
        "asistencia",
        "Asistencia y horas extra",
        "bi-clock",
        "Nuevo registro"
    ),
    seccion!(
        "permisos",
        "Vacaciones y permisos",
        "bi-calendar-check",
        "Nuevo registro"
    ),
    seccion!(
        "saldos-vacaciones",
        "Saldos de vacaciones",
        "bi-calendar-plus",
        "Nuevo registro"
    ),
    seccion!(
        "conceptos",
        "Conceptos recurrentes de nómina",
        "bi-sliders",
        "Nuevo registro"
    ),
    seccion!(
        "novedades",
        "Novedades de nómina",
        "bi-list-check",
        "Nuevo registro"
    ),
    seccion!(
        "prestamos",
        "Préstamos y anticipos",
        "bi-wallet2",
        "Nuevo registro"
    ),
    seccion!(
        "decimos",
        "Décimos y beneficios",
        "bi-gift",
        "Nuevo registro"
    ),
    seccion!("nomina", "Nómina", "bi-calculator", "Preparar nómina"),
    seccion!("roles", "Roles de pago", "bi-receipt", ""),
    seccion!(
        "reclutamiento",
        "Reclutamiento",
        "bi-person-plus",
        "Nuevo registro"
    ),
    seccion!(
        "incorporacion",
        "Incorporación y salida",
        "bi-person-badge",
        "Nuevo registro"
    ),
    seccion!("desempeno", "Desempeño", "bi-bullseye", "Nuevo registro"),
    seccion!(
        "capacitacion",
        "Capacitación",
        "bi-mortarboard",
        "Nuevo registro"
    ),
    seccion!("reportes", "Reportes", "bi-bar-chart", ""),
];

const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);

fn seccion(clave: &str) -> Option<Seccion> {
    SECCIONES.iter().copied().find(|s| s.clave == clave)
}

pub(crate) fn ruta_menu(permiso: &str) -> Option<&'static str> {
    SECCIONES
        .iter()
        .find(|s| s.permiso == permiso)
        .map(|s| s.ruta)
}

pub(crate) fn icono_menu(permiso: &str) -> Option<&'static str> {
    SECCIONES
        .iter()
        .find(|s| s.permiso == permiso)
        .map(|s| s.icono)
}

pub(crate) fn rutas() -> Router<Estado> {
    Router::new()
        .merge(prestamos::rutas())
        .merge(liquidaciones::rutas())
        .route("/personas/formularios/empleados", post(buscar_personas))
        .route("/rrhh/panel", get(indice))
        .route("/rrhh/empleados", get(indice).post(crear).layer(DefaultBodyLimit::max(super::clientes::archivos::LIMITE_PETICION)))
        .route("/rrhh/empleados/crear", get(formulario_nuevo))
        .route(
            "/rrhh/empleados/{registro}",
            get(detalle).put(actualizar).post(actualizar).layer(DefaultBodyLimit::max(super::clientes::archivos::LIMITE_PETICION)),
        )
        .route("/rrhh/empleados/{registro}/editar", get(formulario_editar))
        .route("/rrhh/empleados/{registro}/documentos/{archivo}",get(expediente::descargar))
        .route("/rrhh/empleados/{registro}/foto",get(expediente::foto))
        .route("/rrhh/contratos", get(indice).post(crear))
        .route("/rrhh/contratos/crear", get(formulario_nuevo))
        .route(
            "/rrhh/contratos/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route("/rrhh/contratos/{registro}/editar", get(formulario_editar))
        .route("/rrhh/organizacion", get(indice).post(crear))
        .route("/rrhh/organizacion/crear", get(formulario_nuevo))
        .route(
            "/rrhh/organizacion/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route(
            "/rrhh/organizacion/{registro}/editar",
            get(formulario_editar),
        )
        .route("/rrhh/asistencia", get(indice).post(crear))
        .route("/rrhh/asistencia/crear", get(formulario_nuevo))
        .route(
            "/rrhh/asistencia/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route("/rrhh/asistencia/{registro}/editar", get(formulario_editar))
        .route(
            "/rrhh/asistencia/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/permisos", get(indice).post(crear))
        .route("/rrhh/permisos/crear", get(formulario_nuevo))
        .route(
            "/rrhh/permisos/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route("/rrhh/permisos/{registro}/editar", get(formulario_editar))
        .route(
            "/rrhh/permisos/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/saldos-vacaciones", get(indice).post(crear))
        .route("/rrhh/saldos-vacaciones/crear", get(formulario_nuevo))
        .route(
            "/rrhh/saldos-vacaciones/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route(
            "/rrhh/saldos-vacaciones/{registro}/editar",
            get(formulario_editar),
        )
        .route(
            "/rrhh/saldos-vacaciones/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/conceptos", get(indice).post(crear))
        .route("/rrhh/conceptos/crear", get(formulario_nuevo))
        .route(
            "/rrhh/conceptos/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route("/rrhh/conceptos/{registro}/editar", get(formulario_editar))
        .route(
            "/rrhh/conceptos/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/novedades", get(indice).post(crear))
        .route("/rrhh/novedades/crear", get(formulario_nuevo))
        .route(
            "/rrhh/novedades/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route("/rrhh/novedades/{registro}/editar", get(formulario_editar))
        .route(
            "/rrhh/novedades/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/prestamos", get(indice).post(crear))
        .route("/rrhh/prestamos/crear", get(formulario_nuevo))
        .route(
            "/rrhh/prestamos/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route("/rrhh/prestamos/{registro}/editar", get(formulario_editar))
        .route(
            "/rrhh/prestamos/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/decimos", get(indice).post(crear))
        .route("/rrhh/decimos/crear", get(formulario_nuevo))
        .route(
            "/rrhh/decimos/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route("/rrhh/decimos/{registro}/editar", get(formulario_editar))
        .route(
            "/rrhh/decimos/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/nomina", get(indice).post(crear))
        .route("/rrhh/nomina/crear", get(formulario_nuevo))
        .route("/rrhh/nomina/{registro}", get(detalle))
        .route(
            "/rrhh/nomina/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/roles", get(indice))
        .route("/rrhh/roles/{registro}", get(detalle))
        .route("/rrhh/reclutamiento", get(indice).post(crear))
        .route("/rrhh/reclutamiento/crear", get(formulario_nuevo))
        .route(
            "/rrhh/reclutamiento/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route(
            "/rrhh/reclutamiento/{registro}/editar",
            get(formulario_editar),
        )
        .route(
            "/rrhh/reclutamiento/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/incorporacion", get(indice).post(crear))
        .route("/rrhh/incorporacion/crear", get(formulario_nuevo))
        .route(
            "/rrhh/incorporacion/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route(
            "/rrhh/incorporacion/{registro}/editar",
            get(formulario_editar),
        )
        .route(
            "/rrhh/incorporacion/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/desempeno", get(indice).post(crear))
        .route("/rrhh/desempeno/crear", get(formulario_nuevo))
        .route(
            "/rrhh/desempeno/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route("/rrhh/desempeno/{registro}/editar", get(formulario_editar))
        .route(
            "/rrhh/desempeno/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/capacitacion", get(indice).post(crear))
        .route("/rrhh/capacitacion/crear", get(formulario_nuevo))
        .route(
            "/rrhh/capacitacion/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route(
            "/rrhh/capacitacion/{registro}/editar",
            get(formulario_editar),
        )
        .route(
            "/rrhh/capacitacion/{registro}/estado",
            patch(resolver).post(resolver),
        )
        .route("/rrhh/reportes", get(indice))
        .route("/rrhh/nomina/{registro}/exportar", get(exportar))
}

fn desde_uri(uri: &Uri) -> Seccion {
    seccion(uri.path().split('/').nth(2).unwrap_or_default()).expect("ruta de RR. HH. registrada")
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    let s = desde_uri(&uri);
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(s.permiso, "leer"),
        false,
        move |db, sesion| {
            let alcance = Alcance::de(&sesion)?;
            let html = if matches!(s.clave, "panel" | "reportes") {
                vistas::panel(db, alcance, s, &sesion)?
            } else {
                let q = filtros.get("q").map_or("", |q| q.trim());
                if q.chars().count() > 100 {
                    return Err(Error::Campo(
                        "q",
                        "La búsqueda admite hasta 100 caracteres.",
                    ));
                }
                let pagina = numero_pagina(&filtros);
                let (filas, total) = listado(db, alcance, s, q, pagina)?;
                vistas::listado(
                    s,
                    &sesion,
                    &filas,
                    total,
                    q,
                    pagina,
                    &super::panel::infraestructura::fecha(db)?.0,
                )
            };
            sesion.pagina(
                db,
                &format!("{} | Recursos humanos", s.titulo),
                s.permiso,
                &html,
            )
        },
    )
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Path(id): Path<u64>,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    let s = desde_uri(&uri);
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(s.permiso, "leer"),
        false,
        move |db, sesion| {
            let alcance = Alcance::de(&sesion)?;
            let fila = registro(db, alcance, s, id)?;
            let html = match s.clave {
                "nomina" => vistas::nomina(db, alcance, &sesion, &fila, numero_pagina(&filtros))?,
                "roles" => vistas::rol(&fila)?,
                _ => vistas::detalle(db, alcance, s, &fila)?,
            };
            sesion.pagina(db, s.titulo, s.permiso, &html)
        },
    )
    .await
}

async fn exportar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo("rrhh.nomina.index", "leer"),
        false,
        move |db, sesion| nomina::exportar(db, Alcance::de(&sesion)?, id),
    )
    .await
}

type VentanasPersonas = HashMap<u64, (Instant, u8)>;
static SOLICITUDES_PERSONAS: LazyLock<Mutex<VentanasPersonas>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

async fn buscar_personas(State(estado): State<Estado>, request: Request) -> Response {
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(
        estado, headers, Acceso::OperativoAlguno("rrhh.empleados.index", &["escribir", "actualizar"]), true,
        move |db, sesion| {
            {
                let ahora = Instant::now();
                let mut ventanas = SOLICITUDES_PERSONAS.lock().map_err(|_| Error::Base)?;
                ventanas.retain(|_, (inicio, _)| ahora.duration_since(*inicio) < Duration::from_secs(60));
                let (_, solicitudes) = ventanas.entry(sesion.cuenta.usuario.id).or_insert((ahora, 0));
                if *solicitudes >= 60 {
                    return Ok((StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "60")]).into_response());
                }
                *solicitudes += 1;
            }
            let q = gestion::requerido(&datos, "q", 30)?.to_ascii_uppercase();
            if q.len() < 3 || !q.as_bytes()[0].is_ascii_alphanumeric() ||
                !q.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                return Err(Error::Campo("q", "Ingresa una identificación válida."));
            }
            let exacta = if datos.get("exacta").is_some() {
                administracion::bandera(&datos["exacta"]).ok_or(Error::Campo("exacta", "La opción debe ser booleana."))?
            } else { false };
            let tipo = match datos["tipo"].as_str().unwrap_or_default() {
                "cedula" => 1,
                "ruc" => 2,
                "pasaporte" => 3,
                "" if !exacta && datos["tipo"].is_null() => 0,
                _ => return Err(Error::Campo("tipo", "Selecciona un tipo de identificación válido.")),
            };
            let (operador, termino) = if exacta { ("=", q) } else { ("LIKE", format!("{q}%")) };
            let filas: Vec<(String, u64, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>)> = db.exec(format!(
                "SELECT identificacion,id_tipo_identificacion,nombre,apellido,primer_nombre,segundo_nombre,primer_apellido,segundo_apellido FROM personas
                 WHERE identificacion {operador} ? AND id_tipo_identificacion IN (1,2,3)
                   AND (? = 0 OR id_tipo_identificacion = ?)
                 ORDER BY identificacion,id_tipo_identificacion LIMIT 8"
            ), (termino, tipo, tipo))?;
            let mut resultados = filas.into_iter().map(|(identificacion, catalogo, nombre, apellido, primer_nombre, segundo_nombre, primer_apellido, segundo_apellido)| {
                let tipo = match catalogo { 1 => "cedula", 2 => "ruc", _ => "pasaporte" };
                let nombre = format!("{} {}", nombre.unwrap_or_default(), apellido.unwrap_or_default());
                let mut resultado = json!({"identificacion": identificacion, "tipo_identificacion": tipo, "nombre": nombre.trim()});
                if exacta {
                    resultado["primer_nombre"] = json!(primer_nombre);
                    resultado["segundo_nombre"] = json!(segundo_nombre);
                    resultado["primer_apellido"] = json!(primer_apellido);
                    resultado["segundo_apellido"] = json!(segundo_apellido);
                }
                resultado
            });
            let data = if exacta { resultados.next().ok_or(NO_ENCONTRADO)? } else { Value::Array(resultados.collect()) };
            Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(json!({"data": data}))).into_response())
        },
    ).await
}

async fn formulario_nuevo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
) -> Response {
    formulario(estado, headers, desde_uri(&uri), None).await
}

async fn formulario_editar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Path(id): Path<u64>,
) -> Response {
    formulario(estado, headers, desde_uri(&uri), Some(id)).await
}

async fn formulario(estado: Estado, headers: HeaderMap, s: Seccion, id: Option<u64>) -> Response {
    let accion = if id.is_some() {
        "actualizar"
    } else {
        "escribir"
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(s.permiso, accion),
        false,
        move |db, sesion| {
            let alcance = Alcance::de(&sesion)?;
            let fila = id.map(|id| registro(db, alcance, s, id)).transpose()?;
            if let Some(fila) = &fila {
                gestion::verificar_edicion(s, fila)?;
            }
            let contenido = vistas::formulario(db, alcance, s, fila.as_ref())?;
            let titulo = if id.is_some() {
                "Editar registro"
            } else {
                "Nuevo registro"
            };
            sesion.pagina(
                db,
                &format!("{titulo} | Recursos humanos"),
                s.permiso,
                &contenido,
            )
        },
    )
    .await
}

async fn crear(
    State(estado): State<Estado>,
    OriginalUri(uri): OriginalUri,
    request: Request,
) -> Response {
    guardar(estado, desde_uri(&uri), None, request).await
}

async fn actualizar(
    State(estado): State<Estado>,
    OriginalUri(uri): OriginalUri,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    guardar(estado, desde_uri(&uri), Some(id), request).await
}

async fn guardar(estado: Estado, s: Seccion, id: Option<u64>, request: Request) -> Response {
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    let adjuntos=if s.clave=="empleados"{match expediente::adjuntos(&datos){Ok(adjuntos)=>adjuntos,Err(r)=>return r}}else{Vec::new()};
    let foto = if s.clave == "empleados" {
        match expediente::archivo_foto(&datos) {
            Ok(foto) => foto,
            Err(respuesta) => return respuesta,
        }
    } else {
        None
    };
    let raiz=estado.archivos_privados.clone();
    let accion = if id.is_some() {
        "actualizar"
    } else {
        "escribir"
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(s.permiso, accion),
        true,
        move |db, sesion| {
            let alcance = Alcance::de(&sesion)?;
            let mut nuevos=Vec::new();
            let resultado_guardado = transaccion_empresa(db, alcance.empresa, |db| {
                if s.clave == "nomina" {
                    let id = nomina::abrir(db, alcance, &datos)?;
                    return Ok((
                        format!("{}/{id}", s.ruta),
                        "Nómina preparada para revisión.",
                        None,
                    ));
                }
                let (mensaje,id) = gestion::guardar(db, alcance, s, id, &datos)?;
                let foto_anterior = if !adjuntos.is_empty() || foto.is_some() {
                    expediente::guardar(db, alcance, id, &raiz, adjuntos, foto, &mut nuevos)?
                } else {
                    None
                };
                Ok((s.ruta.to_owned(), mensaje, foto_anterior))
            });
            if resultado_guardado.is_err(){for ruta in nuevos{let _=std::fs::remove_file(ruta);}}
            let (destino, mensaje, foto_anterior) = resultado_guardado?;
            if let Some(ruta) = foto_anterior.and_then(|ruta| expediente::ruta_foto(&raiz, &ruta)) {
                let _ = std::fs::remove_file(ruta);
            }
            Ok(resultado(&sesion, &destino, mensaje, s.clave == "nomina"))
        },
    )
    .await
}

async fn resolver(
    State(estado): State<Estado>,
    OriginalUri(uri): OriginalUri,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let s = desde_uri(&uri);
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(s.permiso, "actualizar"),
        true,
        move |db, sesion| {
            let alcance = Alcance::de(&sesion)?;
            let (destino, mensaje) = transaccion_empresa(db, alcance.empresa, |db| {
                if s.clave == "nomina" {
                    asientos::procesar_nomina(db, alcance, &sesion, id, &datos)?;
                    return Ok((format!("{}/{id}", s.ruta), "Estado de nómina actualizado."));
                }
                gestion::resolver(db, alcance, s, id, &datos)?;
                Ok((s.ruta.to_owned(), "Registro resuelto."))
            })?;
            Ok(resultado(&sesion, &destino, mensaje, s.clave == "nomina"))
        },
    )
    .await
}

fn resultado(sesion: &Sesion, destino: &str, mensaje: &str, continuar: bool) -> Response {
    if sesion.json {
        let mut datos = json!({"message": mensaje});
        if continuar {
            datos["modalUrl"] = json!(destino);
            datos["actualizarListado"] = json!(true);
        }
        Json(datos).into_response()
    } else {
        Redirect::to(destino).into_response()
    }
}

fn numero_pagina(filtros: &HashMap<String, String>) -> u64 {
    filtros
        .get("page")
        .and_then(|p| p.parse().ok())
        .unwrap_or(1)
        .clamp(1, 1_000_000)
}

#[derive(Clone, Copy)]
struct Alcance {
    empresa: u64,
    sucursal: u64,
    usuario: u64,
}

impl Alcance {
    fn de(sesion: &Sesion) -> Result<Self, Error> {
        Ok(Self {
            empresa: sesion.empresa,
            sucursal: sesion.sucursal()?,
            usuario: sesion.cuenta.usuario.id,
        })
    }

    fn parametros(self) -> Vec<Sql> {
        vec![self.empresa.into(), self.sucursal.into()]
    }

    fn insertar(
        self,
        db: &mut Conexion,
        tabla: &str,
        campos: &[(&str, Sql)],
    ) -> Result<u64, Error> {
        let columnas = campos
            .iter()
            .map(|(campo, _)| *campo)
            .collect::<Vec<_>>()
            .join(", ");
        let signos = vec!["?"; campos.len()].join(", ");
        let marca = marca(db);
        let sql = format!("INSERT INTO {tabla} (id_empresa,id_sucursal,creado_por,created_at,updated_at,{columnas})
            VALUES (?,?,?,{marca},{marca},{signos})");
        let mut params = self.parametros();
        params.push(self.usuario.into());
        params.extend(campos.iter().map(|(_, valor)| valor.clone()));
        Ok(insertar_id(db, &sql, Params::Positional(params))?)
    }

    fn actualizar(
        self,
        db: &mut Conexion,
        tabla: &str,
        id: u64,
        campos: &[(&str, Sql)],
    ) -> Result<(), Error> {
        let asignaciones = campos
            .iter()
            .map(|(campo, _)| format!("{campo} = ?"))
            .collect::<Vec<_>>()
            .join(", ");
        let marca = marca(db);
        let mut params = campos
            .iter()
            .map(|(_, valor)| valor.clone())
            .collect::<Vec<_>>();
        params.extend(self.parametros());
        params.push(id.into());
        db.exec_drop(
            &format!(
                "UPDATE {tabla} SET {asignaciones}, updated_at = {marca}
            WHERE id_empresa = ? AND id_sucursal = ? AND id = ?"
            ),
            Params::Positional(params),
        )?;
        Ok(())
    }
}

fn registros(
    db: &mut Conexion,
    columnas: &str,
    consulta: &str,
    params: impl Into<Params>,
) -> Result<Vec<Value>, Error> {
    let sql = if db.sql("maria", "pg") == "pg" {
        format!("SELECT CAST(json_build_object({columnas}) AS TEXT) {consulta}")
    } else {
        format!("SELECT JSON_OBJECT({columnas}) {consulta}")
    };
    db.exec::<String, _>(sql, params)?
        .iter()
        .map(|fila| serde_json::from_str(fila).map_err(|_| Error::Base))
        .collect()
}

impl Seccion {
    fn tabla(self) -> &'static str {
        match self.clave {
            "empleados" => "rh_empleados",
            "contratos" => "rh_contratos",
            "nomina" => "rh_nominas",
            "roles" => "rh_roles",
            _ => "rh_procesos",
        }
    }

    fn consulta(self, alcance: Alcance) -> (String, &'static str, Vec<Sql>) {
        let mut params = alcance.parametros();
        let (join, columnas) = match self.clave {
            "empleados" => ("LEFT JOIN personas p ON p.id = r.id_persona",
                "'codigo',r.codigo,'nombre',r.nombre,'identificacion',r.identificacion,'correo',r.correo,'ingreso',r.ingreso,'salida',r.salida,
                'id_departamento',r.id_departamento,'id_cargo',r.id_cargo,'id_persona',r.id_persona,'id_tipo_identificacion',p.id_tipo_identificacion,
                'persona_nombre',p.nombre,'persona_apellido',p.apellido,'id_ciudad',r.id_ciudad,'direccion',r.direccion,'telefono',r.telefono,
                'primer_nombre',r.primer_nombre,'segundo_nombre',r.segundo_nombre,'primer_apellido',r.primer_apellido,'segundo_apellido',r.segundo_apellido,
                'persona_primer_nombre',p.primer_nombre,'persona_segundo_nombre',p.segundo_nombre,'persona_primer_apellido',p.primer_apellido,'persona_segundo_apellido',p.segundo_apellido,
                'correo_personal',r.correo_personal,'nivel_estudios',r.nivel_estudios,'profesion',r.profesion,'institucion_formacion',r.institucion_formacion,
                'formacion_adicional',r.formacion_adicional,'documentos',r.documentos,'foto',r.foto"),
            "contratos" => ("JOIN rh_empleados e ON e.id = r.id_empleado AND e.id_empresa = r.id_empresa AND e.id_sucursal = r.id_sucursal",
                "'id_empleado',r.id_empleado,'empleado',e.nombre,'tipo',r.tipo,'inicio',r.inicio,'fin',r.fin,'sueldo',r.sueldo,'horas_semanales',r.horas_semanales"),
            "nomina" => ("", "'periodo',r.periodo,'estado',r.estado,'referencia_pago',r.referencia_pago"),
            "roles" => ("JOIN rh_nominas n ON n.id = r.id_nomina AND n.id_empresa = r.id_empresa AND n.id_sucursal = r.id_sucursal",
                "'periodo',n.periodo,'estado',n.estado,'id_nomina',r.id_nomina,'empleado',r.empleado,'ingresos',r.ingresos,'descuentos',r.descuentos,'neto',r.neto,'lineas',r.lineas"),
            _ => ("LEFT JOIN rh_empleados e ON e.id = r.id_empleado AND e.id_empresa = r.id_empresa AND e.id_sucursal = r.id_sucursal",
                "'titulo',r.titulo,'tipo',r.tipo,'estado',r.estado,'inicio',r.inicio,'fin',r.fin,'importe',r.importe,'cantidad',r.cantidad,
                'detalle',r.detalle,'activo',r.activo,'id_empleado',r.id_empleado,'id_prestamo',r.id_prestamo,'empleado',e.nombre,
                'tasa_anual_pb',r.tasa_anual_pb,'interes_cuota',r.interes_cuota,'autorizacion_descuento',r.autorizacion_descuento,'id_nomina',r.id_nomina,'id_beneficio',r.id_beneficio"),
        };
        let mut sql = format!(
            "FROM {} r {join} WHERE r.id_empresa = ? AND r.id_sucursal = ?",
            self.tabla()
        );
        if self.tabla() == "rh_procesos" {
            sql.push_str(" AND r.seccion = ?");
            params.push(self.clave.into());
        }
        (sql, columnas, params)
    }
}

fn listado(
    db: &mut Conexion,
    alcance: Alcance,
    s: Seccion,
    q: &str,
    pagina: u64,
) -> Result<(Vec<Value>, u64), Error> {
    let (mut sql, columnas, mut params) = s.consulta(alcance);
    if !q.is_empty() {
        let periodo = if s.clave == "roles" {
            "n.periodo"
        } else {
            "r.periodo"
        };
        let periodo = format!("CAST({periodo} AS {})", db.sql("CHAR", "TEXT"));
        let importe = format!("CAST(r.importe / 100.0 AS {})", db.sql("CHAR", "TEXT"));
        let id = format!("CAST(r.id AS {})", db.sql("CHAR", "TEXT"));
        let busqueda: &[&str] = match s.clave {
            "prestamos" => &["r.titulo", "e.nombre", "e.identificacion", "r.estado", &importe, &id],
            "empleados" => &["r.nombre", "r.codigo"],
            "contratos" => &["e.nombre", "r.tipo"],
            "nomina" => &[&periodo],
            "roles" => &["r.empleado", &periodo],
            _ => &["r.titulo", "e.nombre"],
        };
        sql.push_str(" AND (");
        sql.push_str(
            &busqueda
                .iter()
                .map(|c| format!("LOWER({c}) LIKE LOWER(?)"))
                .collect::<Vec<_>>()
                .join(" OR "),
        );
        sql.push(')');
        params.extend(busqueda.iter().map(|_| Sql::from(format!("%{q}%"))));
    }
    let total = db
        .exec_first(
            format!("SELECT COUNT(*) {sql}"),
            Params::Positional(params.clone()),
        )?
        .unwrap_or(0);
    let columnas = if s.clave == "prestamos" {
        format!("{columnas},'descontado',(SELECT COALESCE(SUM(c.importe),0) FROM rh_procesos c
            WHERE c.id_empresa = r.id_empresa AND c.id_sucursal = r.id_sucursal AND c.seccion IN ('novedades','cobros')
              AND c.tipo='cuota' AND c.id_prestamo = r.id AND (c.id_nomina IS NOT NULL OR c.seccion='cobros')),
              'interes_pagado',(SELECT COALESCE(SUM(c.interes_cuota),0) FROM rh_procesos c
              WHERE c.id_empresa=r.id_empresa AND c.id_sucursal=r.id_sucursal AND c.seccion='novedades'
              AND c.tipo='cuota' AND c.id_prestamo=r.id AND c.id_nomina IS NOT NULL),
              'programado',(SELECT COALESCE(SUM(c.importe),0) FROM rh_procesos c
              WHERE c.id_empresa=r.id_empresa AND c.id_sucursal=r.id_sucursal AND c.seccion='novedades'
              AND c.tipo='cuota' AND c.id_prestamo=r.id AND c.estado IN ('pendiente','aprobado') AND c.id_nomina IS NULL),
              'asiento',(SELECT numero FROM co_asientos WHERE id_empresa=r.id_empresa AND origen='rrhh.prestamo' AND id_origen=r.id)")
    } else {
        columnas.to_owned()
    };
    sql.push_str(" ORDER BY r.id DESC LIMIT 25 OFFSET ?");
    params.push(((pagina - 1) * 25).into());
    Ok((
        registros(
            db,
            &format!("'id',r.id,{columnas}"),
            &sql,
            Params::Positional(params),
        )?,
        total,
    ))
}

fn registro(db: &mut Conexion, alcance: Alcance, s: Seccion, id: u64) -> Result<Value, Error> {
    let (sql, columnas, mut params) = s.consulta(alcance);
    params.push(id.into());
    registros(
        db,
        &format!("'id',r.id,{columnas}"),
        &format!("{sql} AND r.id = ?"),
        Params::Positional(params),
    )?
    .into_iter()
    .next()
    .ok_or(NO_ENCONTRADO)
}

fn texto<'a>(r: &'a Value, campo: &str) -> &'a str {
    r[campo].as_str().unwrap_or_default()
}

fn numero(r: &Value, campo: &str) -> i64 {
    r[campo]
        .as_i64()
        .or_else(|| r[campo].as_str()?.parse().ok())
        .unwrap_or(0)
}

fn activo(r: &Value) -> bool {
    administracion::bandera(&r["activo"]).unwrap_or(true)
}

fn importe(centavos: i64) -> String {
    let magnitud = centavos.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if centavos < 0 { "-" } else { "" },
        magnitud / 100,
        magnitud % 100
    )
}

#[cfg(test)]
#[path = "rrhh_pruebas.rs"]
pub(crate) mod pruebas;
