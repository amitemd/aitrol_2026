//! Contrato de los directorios con token y el mismo registro de personas que utiliza la web.
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use mysql::Params;
use serde_json::{Value, json};
use std::collections::HashMap;

use super::{
    clientes::{
        aplicacion,
        dominio::{COMPONENTES, DatosCliente, ErrorEscritura, PERFIL_PERSONA},
        infraestructura,
    },
    comercial::codificar_consulta,
    configuracion::administracion::{self, Error},
    contabilidad::api::{self, Accion},
    directorios::{self, Consulta as DirectorioConsulta, Directorio},
    proveedores,
};
use crate::{
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

#[derive(Clone, Copy)]
pub(super) enum Catalogo {
    Cliente,
    Proveedor,
}

impl Catalogo {
    fn ruta(self) -> &'static str {
        match self {
            Self::Cliente => "/clientes",
            Self::Proveedor => "/proveedores",
        }
    }
    fn permiso(self) -> &'static str {
        match self {
            Self::Cliente => "clientes.lista",
            Self::Proveedor => "proveedores.lista",
        }
    }
    fn lectura(self) -> &'static str {
        match self {
            Self::Cliente => "clientes:leer",
            Self::Proveedor => "proveedores:leer",
        }
    }
    fn escritura(self) -> &'static str {
        match self {
            Self::Cliente => "clientes:escribir",
            Self::Proveedor => "proveedores:escribir",
        }
    }
    fn directorio(self) -> Directorio {
        match self {
            Self::Cliente => Directorio::Clientes,
            Self::Proveedor => Directorio::Proveedores,
        }
    }
    fn es_proveedor(self) -> bool {
        matches!(self, Self::Proveedor)
    }
}

pub(super) fn rutas_clientes() -> Router<Estado> {
    Router::new()
        .route(
            "/api/v1/clientes",
            get(|e, h, q| listar(e, h, q, Catalogo::Cliente))
                .post(|e, r| crear(e, r, Catalogo::Cliente)),
        )
        .route(
            "/api/v1/clientes/{cliente}",
            get(|e, h, id| detalle(e, h, id, Catalogo::Cliente))
                .put(|e, id, r| editar(e, id, r, Catalogo::Cliente)),
        )
}

pub(super) fn rutas_proveedores() -> Router<Estado> {
    Router::new()
        .route(
            "/api/v1/proveedores",
            get(|e, h, q| listar(e, h, q, Catalogo::Proveedor))
                .post(|e, r| crear(e, r, Catalogo::Proveedor)),
        )
        .route(
            "/api/v1/proveedores/{proveedor}",
            get(|e, h, id| detalle(e, h, id, Catalogo::Proveedor))
                .put(|e, id, r| editar(e, id, r, Catalogo::Proveedor))
                .delete(eliminar),
        )
}

const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
fn id_valido(valor: &str) -> Result<u64, Error> {
    if valor.starts_with('0') || !valor.bytes().all(|b| b.is_ascii_digit()) {
        return Err(NO_ENCONTRADO);
    }
    valor
        .parse::<u64>()
        .ok()
        .filter(|n| (1..10u64.pow(18)).contains(n))
        .ok_or(NO_ENCONTRADO)
}

fn fichas(
    db: &mut Conexion,
    empresa: u64,
    catalogo: Catalogo,
    ids: &[u64],
) -> Result<Vec<Value>, Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let texto = db.sql("CHAR", "TEXT");
    let (tabla, identificacion, tipo, nombre, email, telefono, direccion) = if catalogo
        .es_proveedor()
    {
        (
            "erp_proveedores d LEFT JOIN personas p ON p.id=d.id_persona",
            "d.identificacion",
            "d.tipo_identificacion",
            "COALESCE(NULLIF(TRIM(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))),''),d.nombre)",
            "COALESCE(p.email,d.email)",
            "COALESCE(p.telefono,d.telefono)",
            "COALESCE(p.direccion,d.direccion)",
        )
    } else {
        (
            "erp_clientes d JOIN personas p ON p.id=d.id_persona",
            "p.identificacion",
            "CASE p.id_tipo_identificacion WHEN 1 THEN 'cedula' WHEN 2 THEN 'ruc' WHEN 3 THEN 'pasaporte' END",
            "TRIM(CONCAT(p.nombre,' ',COALESCE(p.apellido,'')))",
            "p.email",
            "p.telefono",
            "p.direccion",
        )
    };
    let mut campos = format!(
        "'id',d.id,'id_persona',d.id_persona,'tipo_identificacion',{tipo},'identificacion',{identificacion},'nombre',{nombre},'email',{email},'telefono',{telefono},'direccion',{direccion},'activo',d.activo,'nombres',p.nombre,'apellidos',p.apellido,'perfil',CAST(d.perfil AS {texto})"
    );
    for (campo, _, _) in COMPONENTES
        .into_iter()
        .chain(PERFIL_PERSONA)
        .filter(|(campo, _, _)| *campo != "direccion")
    {
        let sql = if campo == "fecha_nacimiento" {
            format!("CAST(p.{campo} AS {texto})")
        } else {
            format!("p.{campo}")
        };
        use std::fmt::Write;
        write!(campos, ",'{campo}',{sql}").unwrap();
    }
    campos.push_str(",'id_ciudad',p.id_ciudad");
    let marcas = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let argumentos = std::iter::once(empresa)
        .chain(ids.iter().copied())
        .map(mysql::Value::from)
        .collect();
    let filas:Vec<String>=db.exec(format!("SELECT {}{campos}{} FROM {tabla} WHERE d.id_empresa=? AND d.deleted_at IS NULL AND d.id IN ({marcas})",db.sql("JSON_OBJECT(","CAST(json_build_object("),db.sql(")",") AS TEXT)")),Params::Positional(argumentos))?;
    let mut por_id = HashMap::new();
    for texto in filas {
        let mut fila: Value = serde_json::from_str(&texto).map_err(|_| Error::Base)?;
        let perfil = match fila.as_object_mut().ok_or(Error::Base)?.remove("perfil") {
            Some(Value::String(texto)) => {
                serde_json::from_str::<Value>(&texto).map_err(|_| Error::Base)?
            }
            Some(perfil) => perfil,
            None => Value::Null,
        };
        fila["activo"] = json!(administracion::bandera(&fila["activo"]).ok_or(Error::Base)?);
        if fila["nombres"].is_null() && catalogo.es_proveedor() {
            fila["nombres"] = fila["nombre"].clone();
        }
        for campo in ["ciudad", "provincia"] {
            fila[campo] = perfil[campo].clone();
        }
        fila["contactos"] = json!(perfil["contactos"].as_array().cloned().unwrap_or_default());
        if !catalogo.es_proveedor() {
            fila["zona"] = perfil["zona"].clone();
            for campo in ["latitud", "longitud"] {
                fila[campo] = json!(
                    perfil[campo]
                        .as_f64()
                        .or_else(|| perfil[campo].as_str().and_then(|v| v.parse::<f64>().ok()))
                );
            }
        } else {
            for campo in COMPONENTES
                .into_iter()
                .chain(PERFIL_PERSONA)
                .map(|(campo, _, _)| campo)
                .chain(["id_ciudad"])
                .filter(|campo| *campo != "direccion")
            {
                if fila[campo].is_null() {
                    fila.as_object_mut().unwrap().remove(campo);
                }
            }
        }
        let id = fila["id"].as_u64().ok_or(Error::Base)?;
        por_id.insert(id, fila);
    }
    ids.iter()
        .map(|id| por_id.remove(id).ok_or(NO_ENCONTRADO))
        .collect()
}

pub(super) fn ficha(db: &mut Conexion, empresa: u64, catalogo: Catalogo, id: u64) -> Result<Value, Error> {
    fichas(db, empresa, catalogo, &[id])?
        .pop()
        .ok_or(NO_ENCONTRADO)
}

fn convertir_error(error: ErrorEscritura) -> Error {
    match error {
        ErrorEscritura::NoExiste => NO_ENCONTRADO,
        ErrorEscritura::Duplicado => Error::Campo(
            "identificacion",
            "Ya existe un registro con esta identificación.",
        ),
        ErrorEscritura::Ubicacion => Error::Campo("id_ciudad", "Selecciona una ciudad válida."),
        ErrorEscritura::Almacenamiento => Error::Base,
    }
}

fn texto_campo(v: &Value, campo: &'static str) -> Result<Option<String>, Error> {
    match &v[campo] {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.trim().to_owned())),
        _ => Err(Error::Campo(campo, "Ingresa un texto válido.")),
    }
}

fn validar(v: &Value, editar: bool, catalogo: Catalogo, hoy: &str) -> Result<DatosCliente, Error> {
    validar_con_campos(v, editar, catalogo, hoy).map(|(datos, _)| datos)
}

pub(super) fn validar_con_campos(v: &Value, editar: bool, catalogo: Catalogo, hoy: &str) -> Result<(DatosCliente, HashMap<String, String>), Error> {
    let mut campos = HashMap::new();
    for campo in [
        "tipo_identificacion",
        "identificacion",
        "nombre",
        "nombres",
        "apellidos",
        "email",
        "telefono",
        "direccion",
        "ciudad",
        "provincia",
    ]
    .into_iter()
    .chain(
        COMPONENTES
            .into_iter()
            .chain(PERFIL_PERSONA)
            .map(|(c, _, _)| c),
    ) {
        if let Some(valor) = texto_campo(v, campo)? {
            campos.insert(campo.to_owned(), valor);
        }
    }
    let valor_activo = if v.get("activo").is_none() && !editar {
        true
    } else {
        administracion::bandera(&v["activo"])
            .ok_or(Error::Campo("activo", "Indica si el registro está activo."))?
    };
    campos.insert("activo".into(), if valor_activo { "1" } else { "0" }.into());
    let vacio = |campo: &str| campos.get(campo).is_none_or(|v| v.is_empty());
    let nombre_simple = vacio("primer_nombre") && vacio("nombres");
    if nombre_simple {
        let nombre = campos
            .get("nombre")
            .cloned()
            .filter(|v| !v.is_empty())
            .ok_or(Error::Campo("nombre", "Ingresa el nombre."))?;
        campos.insert("nombres".into(), nombre);
        campos.remove("apellidos");
    }
    if let Some(id) = v.get("id_ciudad") {
        let id = if id.is_null() || id.as_str() == Some("") {
            String::new()
        } else {
            administracion::entero(id)
                .filter(|n| *n > 0 && *n <= i64::MAX as u64)
                .ok_or(Error::Campo("id_ciudad", "Selecciona una ciudad válida."))?
                .to_string()
        };
        campos.insert("id_ciudad".into(), id);
    }
    if campos
        .get("fecha_nacimiento")
        .is_some_and(|f| !f.is_empty() && f.as_str() > hoy)
    {
        return Err(Error::Campo(
            "fecha_nacimiento",
            "La fecha de nacimiento no puede ser futura.",
        ));
    }
    for campo in ["ciudad", "provincia"] {
        if campos.get(campo).is_some_and(|v| v.chars().count() > 100) {
            return Err(Error::Campo(campo, "El valor admite hasta 100 caracteres."));
        }
    }
    if !catalogo.es_proveedor() {
        if let Some(zona) = texto_campo(v, "zona")? {
            campos.insert("zona".into(), zona);
        }
        for campo in ["latitud", "longitud"] {
            if !v[campo].is_null() {
                let n = v[campo]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| v[campo].as_f64().map(|v| v.to_string()))
                    .ok_or(Error::Campo(campo, "Ingresa una coordenada válida."))?;
                campos.insert(campo.into(), n);
            }
        }
    }
    if let Some(contactos) = v.get("contactos").filter(|v| !v.is_null()) {
        let contactos = contactos
            .as_array()
            .filter(|a| a.len() <= 10)
            .ok_or(Error::Campo(
                "contactos",
                "Se admiten hasta diez contactos.",
            ))?;
        for (indice, contacto) in contactos.iter().enumerate() {
            let objeto = contacto
                .as_object()
                .ok_or(Error::Campo("contactos", "Revisa los contactos."))?;
            if objeto
                .keys()
                .any(|k| !matches!(k.as_str(), "nombre" | "cargo" | "email" | "telefono"))
            {
                return Err(Error::Campo("contactos", "Revisa los campos de contacto."));
            }
            for campo in ["nombre", "cargo", "email", "telefono"] {
                if let Some(valor) = texto_campo(contacto, campo)? {
                    campos.insert(format!("contactos[{indice}][{campo}]"), valor);
                }
            }
        }
    }
    let mut datos =
        aplicacion::validar(&campos).map_err(|(campo, mensaje)| Error::Campo(campo, mensaje))?;
    datos.nombre_simple = nombre_simple && !catalogo.es_proveedor();
    let componentes = campos.get("primer_nombre").is_some_and(|n| !n.is_empty());
    datos.persona.retain(|(campo, _)| {
        matches!(*campo, "nombre" | "apellido")
            || v.get(campo).is_some()
            || (componentes && COMPONENTES.iter().any(|c| c.0 == *campo))
    });
    let perfil = datos.perfil.as_object_mut().ok_or(Error::Base)?;
    for campo in ["zona", "latitud", "longitud"] {
        if catalogo.es_proveedor() || v.get(campo).is_none() {
            perfil.remove(campo);
        }
    }
    let contactos_presentes = if let Some(valor) = v.get("contactos_presentes") {
        administracion::bandera(valor).ok_or(Error::Campo(
            "contactos_presentes",
            "Indica si deseas actualizar los contactos.",
        ))?
    } else {
        false
    };
    if v.get("contactos").is_none() && !contactos_presentes {
        perfil.remove("contactos");
    }
    for campo in ["ciudad", "provincia"] {
        if v.get(campo).is_some() {
            perfil.insert(
                campo.into(),
                json!(campos.get(campo).filter(|s| !s.is_empty())),
            );
        }
    }
    Ok((datos, campos))
}

async fn listar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    catalogo: Catalogo,
) -> Response {
    api::ejecutar_con_alcance(estado,headers,catalogo.permiso(),Accion::Leer,catalogo.lectura(),move|db,c|{
        let numero=|campo:&'static str,defecto:u64,maximo:u64|q.get(campo).map(|n|n.parse::<u64>().ok().filter(|n|(1..=maximo).contains(n)).ok_or(Error::Campo(campo,"Ingresa un valor válido."))).transpose().map(|n|n.unwrap_or(defecto));
        let pagina=numero("page",1,1_000_000)?;let limite=numero("per_page",20,100)?;
        let buscar=q.get("q").map(|s|s.trim()).filter(|s|!s.is_empty());
        if buscar.is_some_and(|s|s.chars().count()>160){return Err(Error::Campo("q","Usa hasta 160 caracteres."));}
        let consulta=DirectorioConsulta{directorio:catalogo.directorio(),empresa:c.empresa,busqueda:buscar,pagina,por_pagina:limite};
        let (total,datos)=db.lectura::<_,Error>(|db|{let (total,ids)=directorios::paginar_en_consulta(db,&consulta)?;Ok((total,fichas(db,c.empresa,catalogo,&ids)?))})?;
        let filtros=q.iter().filter(|(k,_)|matches!(k.as_str(),"q"|"per_page")).map(|(k,v)|format!("{k}={}&",codificar_consulta(v))).collect::<String>();
        let mut salida=api::paginado(pagina,limite,total,&format!("{}/api/v1{}",c.origen,catalogo.ruta()),&filtros,datos);
        let objeto=salida.as_object_mut().ok_or(Error::Base)?;
        let data=objeto.remove("data").ok_or(Error::Base)?;
        let enlaces=json!({"first":objeto.remove("first_page_url"),"last":objeto.remove("last_page_url"),"prev":objeto.remove("prev_page_url"),"next":objeto.remove("next_page_url")});
        Ok(Json(json!({"data":data,"links":enlaces,"meta":salida})).into_response())
    }).await
}

async fn detalle(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(id): Path<String>,
    catalogo: Catalogo,
) -> Response {
    api::ejecutar_con_alcance(
        e,
        h,
        catalogo.permiso(),
        Accion::Leer,
        catalogo.lectura(),
        move |db, c| {
            Ok(api::registro(
                ficha(db, c.empresa, catalogo, id_valido(&id)?)?,
                None,
            ))
        },
    )
    .await
}

async fn crear(State(e): State<Estado>, r: Request, catalogo: Catalogo) -> Response {
    guardar(e, None, r, catalogo).await
}
async fn editar(
    State(e): State<Estado>,
    Path(id): Path<String>,
    r: Request,
    catalogo: Catalogo,
) -> Response {
    let Ok(id) = id_valido(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    guardar(e, Some(id), r, catalogo).await
}

async fn guardar(e: Estado, id: Option<u64>, r: Request, catalogo: Catalogo) -> Response {
    let h = r.headers().clone();
    let entrada = match api::documento(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let accion = if id.is_some() {
        Accion::Actualizar
    } else {
        Accion::Escribir
    };
    api::ejecutar_con_alcance(
        e,
        h,
        catalogo.permiso(),
        accion,
        catalogo.escritura(),
        move |db, c| {
            let (hoy, _) = super::panel::infraestructura::fecha(db)?;
            let datos = validar(&entrada, id.is_some(), catalogo, &hoy)?;
            let (id_guardado, ficha) = db.escritura::<_, Error>(|db| {
                let (id_guardado, _) = if catalogo.es_proveedor() {
                    proveedores::guardar(db, c.empresa, c.usuario, id, datos)
                } else {
                    infraestructura::guardar(db, c.empresa, c.usuario, id, datos)
                }
                .map_err(convertir_error)?;
                Ok((id_guardado, ficha(db, c.empresa, catalogo, id_guardado)?))
            })?;
            Ok(api::registro(
                ficha,
                id.is_none()
                    .then_some((c.origen, catalogo.ruta(), id_guardado)),
            ))
        },
    )
    .await
}

async fn eliminar(State(e): State<Estado>, h: HeaderMap, Path(id): Path<String>) -> Response {
    api::ejecutar_con_alcance(
        e,
        h,
        Catalogo::Proveedor.permiso(),
        Accion::Eliminar,
        "proveedores:eliminar",
        move |db, c| {
            infraestructura::eliminar(db, c.empresa, id_valido(&id)?, true)
                .map_err(convertir_error)?;
            Ok(StatusCode::NO_CONTENT.into_response())
        },
    )
    .await
}
