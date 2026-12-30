use std::sync::LazyLock;

use axum::{
    Form, Json,
    extract::{FromRequest, Request},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
};
use serde_json::{Map, Value, json};

use crate::{
    modulos::panel::{
        infraestructura::{self, Cuenta},
        presentacion,
    },
    nativo::{Estado, error_json, espera_json, host_valido, id_sesion, idioma, origen_valido},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar,
};

static CATALOGO: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("catalogos-acceso.json"))
        .expect("catálogo de menú y accesos válido")
});

pub(super) fn destinos() -> &'static Map<String, Value> {
    CATALOGO["destinos"].as_object().expect("destinos de menú")
}

pub(super) fn permiso_nombre(codigo: &str) -> &str {
    CATALOGO["permisos"][codigo].as_str().unwrap_or(codigo)
}

pub(in crate::modulos) fn reglas_contables() -> &'static Map<String, Value> {
    CATALOGO["reglas_contables"]
        .as_object()
        .expect("reglas de contabilización")
}

#[derive(Debug)]
pub(in crate::modulos) enum Error {
    Estado(StatusCode),
    Campo(&'static str, &'static str),
    CampoAnidado(String, &'static str),
    CampoDetallado(String, String),
    Conflicto(&'static str),
    Base,
}

impl From<mysql::Error> for Error {
    fn from(_: mysql::Error) -> Self {
        Self::Base
    }
}

impl Error {
    pub(in crate::modulos) fn con_ruta(self, ruta: String) -> Self {
        match self {
            Self::Campo(_, mensaje) => Self::CampoAnidado(ruta, mensaje),
            otro => otro,
        }
    }

    pub(super) fn respuesta(self, json: bool) -> Response {
        match self {
            Self::Estado(StatusCode::UNAUTHORIZED) if !json => Redirect::to("/login").into_response(),
            Self::Estado(estado) => estado.into_response(),
            Self::Campo(campo, mensaje) if json => error_json(StatusCode::UNPROCESSABLE_ENTITY, campo, mensaje),
            Self::CampoAnidado(campo, mensaje) if json => error_json(StatusCode::UNPROCESSABLE_ENTITY, &campo, mensaje),
            Self::CampoDetallado(campo, mensaje) if json => error_json(StatusCode::UNPROCESSABLE_ENTITY, &campo, &mensaje),
            Self::CampoDetallado(_, mensaje) => (StatusCode::UNPROCESSABLE_ENTITY, Html(escapar(&mensaje))).into_response(),
            Self::Conflicto(mensaje) if json => (StatusCode::CONFLICT, Json(json!({"message": mensaje}))).into_response(),
            Self::Conflicto(mensaje) => (StatusCode::CONFLICT, Html(escapar(mensaje))).into_response(),
            Self::Campo(_, mensaje) | Self::CampoAnidado(_, mensaje) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Html(format!(r#"<!doctype html><html lang="es"><meta charset="utf-8"><link rel="stylesheet" href="/adminlte/css/adminlte.min.css"><main class="container p-4"><p role="alert">{}</p><a href="/configuraciones/roles">Roles y permisos</a> · <a href="/configuraciones/menu">Administrar menú</a> · <a href="/configuraciones/usuarios">Usuarios</a></main>"#, escapar(mensaje))),
            ).into_response(),
            Self::Base => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::modulos) enum Acceso {
    Empresa,
    Global,
    Mantenimiento,
    Lectura(&'static str),
    Permiso(&'static str, &'static str),
    PermisoAlguno(&'static str, &'static [&'static str]),
    Operativo(&'static str, &'static str),
    OperativoAlguno(&'static str, &'static [&'static str]),
    Catalogo,
}

pub(in crate::modulos) struct Sesion {
    pub cuenta: Cuenta,
    pub empresa: u64,
    pub json: bool,
    idioma: &'static str,
    contexto: Option<(u64, u64, u16)>,
    sucursal_operativa: Option<u64>,
    solo_contenido: bool,
    piloto: super::formularios::Piloto,
    visita: Option<bool>,
    pub(super) inertia_formularios: bool,
    pub(in crate::modulos) inertia_inventarios: bool,
    pub(super) inertia_administracion: bool,
}

impl Sesion {
    pub(in crate::modulos) fn sucursal(&self) -> Result<u64, Error> {
        self.sucursal_operativa
            .ok_or(Error::Conflicto("Selecciona una sucursal para continuar."))
    }

    pub(in crate::modulos) fn sucursal_disponible(&self, db: &mut Conexion) -> Result<Option<u64>, Error> {
        seleccionar_sucursal(db, &self.cuenta, self.empresa, self.contexto)
    }

    pub(in crate::modulos) fn periodo(&self, db: &mut Conexion) -> Result<u16, Error> {
        let (_, anio) = infraestructura::fecha(db)?;
        Ok(self.periodo_con_anio(anio))
    }

    pub(super) fn periodo_con_anio(&self, anio: u16) -> u16 {
        self
            .contexto
            .filter(|(empresa, _, periodo)| {
                *empresa == self.empresa && (1900..=anio + 1).contains(periodo)
            })
            .map_or(anio, |(_, _, periodo)| periodo)
    }

    pub(in crate::modulos) fn usar_inertia(&self, menu: &str) -> bool {
        !self.solo_contenido && self.piloto.permite_modulo(menu, self.cuenta.usuario.id, self.empresa)
    }

    pub(in crate::modulos) fn recarga_listado(
        &self,
        menu: &str,
        ruta: &str,
        filtros: &std::collections::HashMap<String, String>,
    ) -> Option<Response> {
        self.visita
            .filter(|vigente| !*vigente || !self.usar_inertia(menu))
            .map(|_| super::listados::respuesta_listado(ruta, filtros, String::new(), false))
    }

    pub(in crate::modulos) fn listado(
        &self,
        db: &mut Conexion,
        titulo: &str,
        menu: &str,
        ruta: &str,
        filtros: &std::collections::HashMap<String, String>,
        mut contenido: String,
    ) -> Result<Response, Error> {
        let activo = self.usar_inertia(menu);
        if let Some(vigente) = self.visita {
            return Ok(super::listados::respuesta_listado(ruta, filtros, contenido, activo && vigente));
        }
        if activo {
            super::vista::montar_administracion(&mut contenido, "Listado", ruta);
        }
        let mut respuesta = self.pagina(db, titulo, menu, &contenido)?;
        super::listados::cabeceras_listado(&mut respuesta);
        Ok(respuesta)
    }

    pub(in crate::modulos) fn pagina(
        &self,
        db: &mut Conexion,
        titulo: &str,
        menu: &str,
        contenido: &str,
    ) -> Result<Response, Error> {
        if self.solo_contenido {
            return Ok(Html(contenido.to_owned()).into_response());
        }
        let (_, anio) = infraestructura::fecha(db)?;
        let contexto = self
            .contexto
            .filter(|(empresa, _, _)| *empresa == self.empresa)
            .map(|(_, sucursal, periodo)| (sucursal, periodo));
        let cabecera = self.cuenta.cabecera(db, contexto, anio)?;
        let mut pagina;
        let contenido = if self.usar_inertia(menu)
            && !contenido.contains("id=\"aitrol-directorio\"")
        {
            pagina = contenido.to_owned();
            super::vista::montar_administracion(&mut pagina, "Consulta", menu);
            &pagina
        } else {
            contenido
        };
        Ok(Html(presentacion::shell(
            &cabecera,
            self.idioma,
            titulo,
            menu,
            contenido,
        ))
        .into_response())
    }

    pub(super) fn resultado(&self, destino: &str, mensaje: &str, cambia_menu: bool) -> Response {
        if self.json {
            let mut datos = json!({"message":mensaje});
            if cambia_menu {
                datos["menuChanged"] = json!(true);
            }
            Json(datos).into_response()
        } else {
            Redirect::to(destino).into_response()
        }
    }
}

pub(in crate::modulos) async fn ejecutar(
    estado: Estado,
    headers: HeaderMap,
    acceso: Acceso,
    escritura: bool,
    operacion: impl FnOnce(&mut Conexion, Sesion) -> Result<Response, Error> + Send + 'static,
) -> Response {
    let json = espera_json(&headers);
    let formulario_clinico = escritura
        && headers.get("x-aitrol-formulario").is_some_and(|valor| valor == "clinico");
    if escritura && !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(usuario) = id_sesion(&estado, &headers) else {
        return Error::Estado(StatusCode::UNAUTHORIZED).respuesta(json || formulario_clinico);
    };
    let contexto = estado.contexto(&headers);
    let idioma = idioma(&estado, &headers);
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(estado.base)?;
        if matches!(acceso, Acceso::Mantenimiento) && !matches!(db, Conexion::Maria(_)) {
            db.exec_drop("SET lock_timeout = '2s'", ())?;
            db.exec_drop("SET statement_timeout = '3s'", ())?;
        }
        let cuenta =
            Cuenta::cargar(&mut db, usuario)?.ok_or(Error::Estado(StatusCode::UNAUTHORIZED))?;
        let Some(empresa) = cuenta.empresa else {
            return if json || formulario_clinico {
                Err(Error::Estado(StatusCode::FORBIDDEN))
            } else {
                Ok(crate::nativo::redireccion_web("/"))
            };
        };
        if estado.empresa_formularios.is_some_and(|id| id != empresa.id) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        if let Acceso::Lectura(opcion) | Acceso::Permiso(opcion, _) | Acceso::PermisoAlguno(opcion, _) | Acceso::Operativo(opcion, _) | Acceso::OperativoAlguno(opcion, _) = acceso {
            if empresa.configuracion_inicial_pendiente
                && !aitrol::accesos::permite_configuracion_inicial(opcion)
            {
                return if json || formulario_clinico {
                    Err(Error::Estado(StatusCode::CONFLICT))
                } else {
                    Ok(crate::nativo::redireccion_web("/"))
                };
            }
        }
        let mut sucursal_operativa = None;
        if matches!(acceso, Acceso::Operativo(..) | Acceso::OperativoAlguno(..)) {
            sucursal_operativa = seleccionar_sucursal(&mut db, &cuenta, empresa.id, contexto)?;
            if sucursal_operativa.is_none() {
                return if json {
                    Err(Error::Conflicto("Selecciona una sucursal para continuar."))
                } else {
                    Ok(crate::nativo::redireccion_web(
                        "/configuraciones/contexto-operativo",
                    ))
                };
            }
        }
        let autorizado = match acceso {
            Acceso::Empresa => cuenta.usuario.administrador,
            Acceso::Global | Acceso::Mantenimiento => cuenta.es_global(),
            Acceso::Lectura(opcion) => cuenta.permiso(opcion, "leer"),
            Acceso::Permiso(opcion, accion) => cuenta.permiso(opcion, accion),
            Acceso::PermisoAlguno(opcion, acciones) => acciones.iter().any(|accion| cuenta.permiso(opcion, accion)),
            Acceso::Operativo(opcion, accion) => cuenta.permiso(opcion, accion),
            Acceso::OperativoAlguno(opcion, acciones) => acciones.iter().any(|accion| cuenta.permiso(opcion, accion)),
            Acceso::Catalogo => true,
        };
        if !autorizado {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        operacion(
            &mut db,
            Sesion {
                inertia_inventarios: estado.empresa_formularios.is_none() && estado.piloto.permite_inventarios(cuenta.usuario.id, empresa.id),
                inertia_administracion: estado.empresa_formularios.is_none() && estado.piloto.permite_administracion(cuenta.usuario.id, empresa.id),
                inertia_formularios: estado.empresa_formularios.is_none() && estado.piloto.permite(cuenta.usuario.id, empresa.id),
                piloto: estado.piloto,
                visita: (!escritura && headers.contains_key("x-inertia")).then(|| {
                    headers.get("x-inertia-version").is_none_or(|v| v == super::vista::VERSION)
                }),
                cuenta,
                empresa: empresa.id,
                json,
                idioma,
                contexto,
                sucursal_operativa,
                solo_contenido: estado.empresa_formularios.is_some(),
            },
        )
    })
    .await;
    match resultado {
        Ok(Ok(respuesta)) if formulario_clinico && respuesta.status().is_redirection() => {
            match respuesta.headers().get(header::LOCATION).and_then(|url| url.to_str().ok()) {
                Some(destino) => Json(json!({"destino": destino})).into_response(),
                None => respuesta,
            }
        }
        Ok(Ok(respuesta)) => respuesta,
        Ok(Err(error)) => error.respuesta(json || formulario_clinico),
        Err(_) => Error::Base.respuesta(json || formulario_clinico),
    }
}

fn seleccionar_sucursal(
    db: &mut Conexion,
    cuenta: &Cuenta,
    empresa: u64,
    contexto: Option<(u64, u64, u16)>,
) -> Result<Option<u64>, Error> {
    let sucursales = cuenta.sucursales(db)?;
    let seleccion = contexto.filter(|(empresa_actual, sucursal, _)| {
        *empresa_actual == empresa && sucursales.iter().any(|opcion| opcion.id == *sucursal)
    });
    Ok(seleccion.map(|(_, id, _)| id).or_else(|| match sucursales.as_slice() {
        [unica] => Some(unica.id),
        _ => None,
    }))
}

pub(in crate::modulos) async fn datos(request: Request) -> Result<Value, Response> {
    let json = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|valor| valor.to_str().ok())
        .is_some_and(|valor| valor.split(';').next() == Some("application/json"));
    if json {
        let Json(datos) = Json::<Value>::from_request(request, &())
            .await
            .map_err(IntoResponse::into_response)?;
        return Ok(datos);
    }
    let Form(campos) = Form::<Vec<(String, String)>>::from_request(request, &())
        .await
        .map_err(IntoResponse::into_response)?;
    let mut datos = Map::new();
    for (campo, valor) in campos {
        if let Some(clave) = campo.strip_suffix("[]") {
            let lista = datos.entry(clave).or_insert_with(|| json!([]));
            let Some(lista) = lista.as_array_mut() else {
                return Err(StatusCode::BAD_REQUEST.into_response());
            };
            lista.push(json!(valor));
        } else if let Some((padre, hijo)) = campo
            .strip_suffix(']')
            .and_then(|campo| campo.split_once('['))
        {
            let mapa = datos.entry(padre).or_insert_with(|| json!({}));
            let Some(mapa) = mapa.as_object_mut() else {
                return Err(StatusCode::BAD_REQUEST.into_response());
            };
            mapa.insert(hijo.into(), json!(valor));
        } else {
            datos.insert(campo, json!(valor));
        }
    }
    Ok(Value::Object(datos))
}

pub(in crate::modulos) fn entero(valor: &Value) -> Option<u64> {
    valor.as_u64().or_else(|| valor.as_str()?.parse().ok())
}

pub(in crate::modulos) fn opcional<'a>(
    valor: &'a Value,
    campo: &'static str,
    maximo: usize,
) -> Result<Option<&'a str>, Error> {
    match valor {
        Value::Null => Ok(None),
        Value::String(texto) if texto.trim().is_empty() => Ok(None),
        Value::String(texto)
            if texto.trim().chars().count() <= maximo && !texto.chars().any(char::is_control) =>
        {
            Ok(Some(texto.trim()))
        }
        _ => Err(Error::Campo(
            campo,
            "Revisa la longitud y el formato del campo.",
        )),
    }
}

pub(in crate::modulos) fn bandera(valor: &Value) -> Option<bool> {
    valor.as_bool().or_else(|| match entero(valor) {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => None,
    })
}

#[cfg(test)]
pub(super) fn conexion_prueba_administrativa() -> Conexion {
    let perfil = std::path::PathBuf::from(std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
    let config = crate::nativo::leer_perfil(&perfil).unwrap();
    assert_eq!(config["DB_CONNECTION"], "pgsql");
    assert_eq!(config["DB_HOST"], "127.0.0.1");
    assert_eq!(config["DB_DATABASE"], "aitrol_pruebas");
    Conexion::abrir(crate::nativo::configurar_base(&config).unwrap()).unwrap()
}
