use std::{
    collections::HashMap,
    fmt::Write,
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path as ArchivoPath, PathBuf},
};

use axum::{
    Router,
    body::Body,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get,post},
};
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};

use crate::{
    modulos::{
        clientes::presentacion::menu_contextual,
        comercial::{codificar_consulta, paginacion_tabla},
        empresas::insertar_id,
        panel::{
            imagenes,
            infraestructura::{self, Cuenta},
        },
    },
    nativo::{Estado, host_valido, id_sesion, origen_valido},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::administracion::{self, Acceso, Error, Sesion, bandera, entero, opcional};

pub const RUTA_USUARIOS: &str = "/configuraciones/usuarios";
use RUTA_USUARIOS as RUTA;
const CLAVE: &str = "configuracion.usuarios.index";
const POR_PAGINA: u64 = 20;
const LIMITE_FOTO: usize = 10 * 1024 * 1024;
const CARPETA_FOTOS: &str = "usuarios/fotos";
const PERFILES: &[(&str, &str, &str, usize)] = &[
    ("primer_nombre", "primer_nombre", "Primer nombre", 80),
    ("segundo_nombre", "segundo_nombre", "Segundo nombre", 80),
    ("primer_apellido", "primer_apellido", "Primer apellido", 50),
    (
        "segundo_apellido",
        "segundo_apellido",
        "Segundo apellido",
        50,
    ),
    ("email_contacto", "email", "Correo de contacto", 255),
    ("telefono", "telefono", "Teléfono", 100),
    ("celular", "celular", "Celular", 100),
    ("direccion", "direccion", "Dirección", 255),
    ("urbanizacion", "urbanizacion", "Urbanización", 100),
    ("etapa", "etapa", "Etapa", 100),
    ("manzana", "manzana", "Manzana", 100),
    ("villa", "villa", "Villa", 100),
    ("referencia", "referencia", "Referencia", 1000),
    ("observacion", "observacion", "Observación", 3000),
    (
        "fecha_nacimiento",
        "fecha_nacimiento",
        "Fecha de nacimiento",
        10,
    ),
];

fn tipo_solicitado(datos: &Value) -> Result<Option<bool>, Error> {
    match datos.get("tipo_usuario") {
        None => Ok(None),
        Some(valor) => match valor.as_str() {
            Some("usuario") => Ok(Some(false)),
            Some("administrador") => Ok(Some(true)),
            _ => Err(Error::Campo("tipo_usuario", "Selecciona Usuario o Administrador.")),
        },
    }
}
const TIPOS: &[(&str, u64, &str)] = &[
    ("cedula", 1, "Cédula"),
    ("ruc", 2, "RUC"),
    ("pasaporte", 3, "Pasaporte"),
];

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_USUARIOS, get(indice).post(nuevo))
        .route("/configuraciones/usuarios/crear", get(crear))
        .route(
            "/configuraciones/usuarios/{usuario}",
            get(detalle).put(modificar).post(modificar),
        )
        .route("/configuraciones/usuarios/{usuario}/editar", get(editar))
        .route("/configuraciones/usuarios/{usuario}/foto", get(foto))
        .route("/configuraciones/usuarios/{usuario}/invitacion",post(invitacion_web))
        .route("/api/v1/usuarios",get(indice_api).post(crear_api))
        .route("/api/v1/usuarios/{usuario}",get(detalle_api).put(actualizar_api))
        .route("/api/v1/usuarios/{usuario}/invitacion",post(invitacion_api))
        .layer(DefaultBodyLimit::max(LIMITE_FOTO.div_ceil(3) * 4 + 64 * 1024))
}

struct Usuario {
    id: u64,
    nombre: String,
    correo: String,
    administrador: bool,
    global: bool,
    activo: bool,
    pendiente: bool,
    foto: Option<String>,
    persona: Option<u64>,
}

type FilaUsuario = (
    u64,
    String,
    String,
    bool,
    bool,
    bool,
    bool,
    Option<String>,
    Option<u64>,
);
const COLUMNAS: &str =
    "id, name, email, is_admin, is_admin_global, activo, debe_cambiar_clave, foto, id_persona";

impl From<FilaUsuario> for Usuario {
    fn from(
        (id, nombre, correo, administrador, global, activo, pendiente, foto, persona): FilaUsuario,
    ) -> Self {
        Self {
            id,
            nombre,
            correo,
            administrador,
            global,
            activo,
            pendiente,
            foto,
            persona,
        }
    }
}

fn usuario(db: &mut Conexion, empresa: u64, id: u64, bloqueo: bool) -> Result<Usuario, Error> {
    let bloqueo = if bloqueo { " FOR UPDATE" } else { "" };
    db.exec_first::<FilaUsuario, _>(
        format!("SELECT {COLUMNAS} FROM users WHERE id_empresa = ? AND id = ?{bloqueo}"),
        (empresa, id),
    )?
    .map(Usuario::from)
    .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn perfil(db: &mut Conexion, id: Option<u64>) -> Result<Value, Error> {
    let Some(id) = id else {
        return Ok(json!({}));
    };
    let campos = PERFILES
        .iter()
        .map(|(campo, columna, _, _)| format!("'{campo}', {columna}"))
        .collect::<Vec<_>>()
        .join(", ");
    let funcion = db.sql("JSON_OBJECT", "json_build_object");
    let datos: Option<String> = db.exec_first(
        format!("SELECT {funcion}('nombres', nombre, 'apellidos', apellido, 'identificacion', identificacion,
            'id_tipo_identificacion', id_tipo_identificacion, 'id_ciudad', id_ciudad, {campos}) FROM personas WHERE id = ?"), (id,),
    )?;
    datos.map_or(Ok(json!({})), |datos| {
        serde_json::from_str(&datos).map_err(|_| Error::Base)
    })
}

use crate::modulos::contabilidad::api::{self, Accion};

fn usuario_json(db:&mut Conexion, cuenta:&Usuario)->Result<Value,Error>{
    let perfil=perfil(db,cuenta.persona)?;
    let mut datos=json!({"id":cuenta.id,"id_persona":cuenta.persona,"name":cuenta.nombre,"email":cuenta.correo,
        "is_admin":cuenta.administrador,"activo":cuenta.activo,"nombres":perfil["nombres"],"apellidos":perfil["apellidos"],"id_ciudad":perfil["id_ciudad"],
        "identificacion":perfil["identificacion"],"id_tipo_identificacion":perfil["id_tipo_identificacion"]});
    for (campo,_,_,_) in PERFILES {datos[*campo]=perfil[*campo].clone();}
    Ok(datos)
}

fn buscar_usuarios(db:&mut Conexion,empresa:u64,filtros:&HashMap<String,String>)->Result<(u64,Vec<FilaUsuario>,u64,String),Error>{
    let busqueda=filtros.get("q").map_or("",String::as_str).trim();
    if busqueda.chars().count()>160{return Err(Error::Campo("q","Escribe hasta 160 caracteres."));}
    let pagina=filtros.get("page").map_or(Some(1),|v|v.parse::<u64>().ok()).filter(|p|(1..=1_000_000).contains(p)).ok_or(Error::Campo("page","La página no es válida."))?;
    let patron=format!("%{}%",busqueda.to_lowercase().replace('!',"!!").replace('%',"!%").replace('_',"!_"));
    let origen="FROM users WHERE id_empresa = ? AND (LOWER(name) LIKE ? ESCAPE '!' OR LOWER(email) LIKE ? ESCAPE '!')";
    let (total,filas)=db.lectura::<_,Error>(|db|{
        let total=db.exec_first::<u64,_>(format!("SELECT COUNT(*) {origen}"),(empresa,&patron,&patron))?.unwrap_or(0);
        let filas=db.exec::<FilaUsuario,_>(format!("SELECT {COLUMNAS} {origen} ORDER BY name,id LIMIT ? OFFSET ?"),(empresa,&patron,&patron,POR_PAGINA,(pagina-1)*POR_PAGINA))?;
        Ok((total,filas))
    })?;
    Ok((total,filas,pagina,busqueda.into()))
}

async fn indice_api(State(estado):State<Estado>,headers:HeaderMap,Query(filtros):Query<HashMap<String,String>>)->Response{
    api::ejecutar_con_alcance(estado,headers,CLAVE,Accion::Administrar,"usuarios:leer",move|db,c|{
        let (total,filas,pagina,busqueda)=buscar_usuarios(db,c.empresa,&filtros)?;
        let datos=filas.into_iter().map(|fila|usuario_json(db,&Usuario::from(fila))).collect::<Result<Vec<_>,_>>()?;
        let filtros=if busqueda.is_empty(){String::new()}else{format!("q={}&",codificar_consulta(&busqueda))};
        Ok(axum::Json(api::paginado(pagina,POR_PAGINA,total,&format!("{}/api/v1/usuarios",c.origen),&filtros,datos)).into_response())
    }).await
}

async fn detalle_api(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>)->Response{
    api::ejecutar_con_alcance(estado,headers,CLAVE,Accion::Administrar,"usuarios:leer",move|db,c|{
        let cuenta=usuario(db,c.empresa,id,false)?;
        Ok(api::registro(usuario_json(db,&cuenta)?,None))
    }).await
}

async fn crear_api(State(estado):State<Estado>,headers:HeaderMap,request:Request)->Response{
    guardar_api(estado,headers,None,request).await
}

async fn actualizar_api(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>,request:Request)->Response{
    guardar_api(estado,headers,Some(id),request).await
}

async fn guardar_api(estado:Estado,headers:HeaderMap,id:Option<u64>,request:Request)->Response{
    let mut datos=match api::documento(request).await{Ok(v)=>v,Err(r)=>return r};
    let campos=datos.as_object_mut().expect("objeto validado");
    for campo in ["foto","activo","id_especialidad_ambulatoria","is_admin","is_admin_global","tipo_usuario"]{campos.remove(campo);}
    // Las cuentas creadas por integración pueden recibir un código de recuperación sin exponer una contraseña temporal.
    if id.is_none() && datos["password"].is_null(){
        let Ok(clave)=crate::credenciales::secreto_recuperacion()else{return StatusCode::SERVICE_UNAVAILABLE.into_response();};
        datos["password"]=json!(clave);datos["password_confirmation"]=datos["password"].clone();
    }
    let archivos=estado.archivos_privados.clone();let correo=estado.correo.clone();
    api::ejecutar_con_alcance(estado,headers,CLAVE,Accion::Administrar,"usuarios:escribir",move|db,c|{
        if let Some(id)=id {if usuario(db,c.empresa,id,false)?.administrador{return Err(Error::Estado(StatusCode::FORBIDDEN));}}
        let (registro,_)=persistir(db,c.cuenta,c.empresa,id,&datos,&archivos,true)?;
        let cuenta=usuario(db,c.empresa,registro,false)?;
        let mut mensaje=if id.is_none(){"Usuario creado.".to_owned()}else{"Usuario actualizado.".to_owned()};
        if id.is_none(){
            mensaje.push(' ');
            mensaje.push_str(correo.invitar(db,&cuenta.correo,c.origen).unwrap_or("La invitación quedó pendiente. Puedes reenviarla desde la lista de usuarios."));
        }
        let respuesta=axum::Json(json!({"data":usuario_json(db,&cuenta)?,"message":mensaje}));
        Ok(if id.is_none(){(StatusCode::CREATED,[(header::LOCATION,format!("{}/api/v1/usuarios/{registro}",c.origen))],respuesta).into_response()}else{respuesta.into_response()})
    }).await
}

fn reenviar(db:&mut Conexion,empresa:u64,id:u64,correo:&crate::correo::Configuracion,origen:&str)->Result<&'static str,Error>{
    let cuenta=usuario(db,empresa,id,false)?;
    if cuenta.administrador||!cuenta.pendiente{return Err(Error::Conflicto("La cuenta no tiene una invitación pendiente."));}
    if !cuenta.activo{return Ok("Activa la cuenta antes de enviar la invitación.");}
    Ok(correo.invitar(db,&cuenta.correo,origen)?)
}

async fn invitacion_web(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>)->Response{
    let correo=estado.correo.clone();let origen=estado.origen_publico().to_owned();
    administracion::ejecutar(estado,headers,Acceso::Empresa,true,move|db,s|{
        let mensaje=reenviar(db,s.empresa,id,&correo,&origen)?;
        Ok(s.resultado(RUTA,mensaje,false))
    }).await
}

async fn invitacion_api(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>)->Response{
    let correo=estado.correo.clone();
    api::ejecutar_con_alcance(estado,headers,CLAVE,Accion::Administrar,"usuarios:escribir",move|db,c|{
        Ok(axum::Json(json!({"message":reenviar(db,c.empresa,id,&correo,c.origen)?})).into_response())
    }).await
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Empresa,
        false,
        move |db, sesion| {
            let (total,filas,pagina,busqueda)=buscar_usuarios(db,sesion.empresa,&filtros)?;
            let mut html = lista(
                &filas,
                &busqueda,
                pagina,
                total,
                sesion.cuenta.es_global(),
                filtros
                    .get("estado")
                    .is_some_and(|estado| estado == "guardado"),
            );
            if sesion.inertia_administracion {
                super::vista::montar_directorio(&mut html, RUTA_USUARIOS);
            }
            sesion.pagina(db, "Usuarios", CLAVE, &html)
        },
    )
    .await
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Empresa, false, |db, sesion| {
        mostrar_formulario(db, &sesion, None, None, None)
    })
    .await
}

async fn editar(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Empresa,
        false,
        move |db, sesion| mostrar_formulario(db, &sesion, Some(id), None, None),
    )
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Empresa, false, move |db, sesion| {
        let cuenta = usuario(db, sesion.empresa, id, false)?;
        let perfil = perfil(db, cuenta.persona)?;
        let mut html = String::from(r#"<div class="app-content py-3"><div class="container-fluid"><section class="card" data-ajax-form>
            <h1 class="card-header fs-5">Detalle de usuario</h1><div class="card-body">
            <div class="row gx-3 flex-nowrap align-items-start"><div class="col"><dl class="row mb-0">"#);
        for (etiqueta, valor) in [
            ("Nombre", cuenta.nombre.as_str()), ("Correo electrónico", cuenta.correo.as_str()),
            ("Tipo de cuenta", tipo_cuenta(&cuenta)), ("Estado", estado_cuenta(&cuenta)),
            ("Identificación", perfil["identificacion"].as_str().unwrap_or("—")),
            ("Teléfono", perfil["telefono"].as_str().unwrap_or("—")),
        ] {
            write!(html, r#"<dt class="col-sm-5">{etiqueta}</dt><dd class="col-sm-7 text-break">{}</dd>"#, e(valor)).unwrap();
        }
        html.push_str("</dl></div>");
        if cuenta.foto.is_some() {
            write!(html, r#"<div class="col-auto"><img width="144" height="144" class="d-block ficha-detalle-foto" src="{RUTA}/{id}/foto" alt="Foto del usuario"></div>"#).unwrap();
        }
        html.push_str("</div></div><div class=\"card-footer d-flex flex-wrap justify-content-end gap-2\">");
        if cuenta.pendiente && !cuenta.administrador && cuenta.activo {
            write!(html,r#"<form method="post" action="{RUTA}/{id}/invitacion" data-ajax-form data-ajax-urlencoded data-ajax-action data-ajax-destino="{RUTA}"><button class="btn btn-outline-primary"><i class="bi bi-envelope"></i> Reenviar invitación</button></form>"#).unwrap();
        }
        write!(html, r#"
            <a class="btn btn-outline-secondary" href="{RUTA}" data-ajax-close>Cerrar</a>
            <a class="btn btn-outline-primary" href="{RUTA}/{id}/editar" data-ajax-open="Editar usuario" data-ajax-modal-page>Editar</a>
            </div></section></div></div>"#).unwrap();
        sesion.pagina(db, "Detalle de usuario", CLAVE, &html)
    }).await
}

async fn foto(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(actor) = id_sesion(&estado, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let resultado = tokio::task::spawn_blocking(move || {
        let mut db = Conexion::abrir(estado.base)?;
        let cuenta =
            Cuenta::cargar(&mut db, actor)?.ok_or(Error::Estado(StatusCode::UNAUTHORIZED))?;
        let empresa = cuenta
            .empresa
            .ok_or(Error::Estado(StatusCode::FORBIDDEN))?
            .id;
        let ruta = usuario(&mut db, empresa, id, false)?.foto;
        if id != actor && !cuenta.usuario.administrador {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        ruta.and_then(|ruta| {
            imagenes::leer(&estado.archivos_privados, CARPETA_FOTOS, &ruta, false)
        })
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
    })
    .await;
    match resultado {
        Ok(Ok((tipo, bytes))) => (
            [
                (header::CONTENT_TYPE, tipo),
                (header::CACHE_CONTROL, "private, no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            Body::from(bytes),
        )
            .into_response(),
        Ok(Err(error)) => error.respuesta(true),
        Err(_) => Error::Base.respuesta(true),
    }
}

async fn nuevo(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    guardar(estado, headers, None, request).await
}

async fn modificar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    guardar(estado, headers, Some(id), request).await
}

async fn guardar(
    estado: Estado,
    headers: HeaderMap,
    id: Option<u64>,
    request: Request,
) -> Response {
    if !host_valido(&estado, &headers) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if !origen_valido(&estado, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if id_sesion(&estado, &headers).is_none() {
        return Error::Estado(StatusCode::UNAUTHORIZED).respuesta(crate::nativo::espera_json(&headers));
    }
    let formulario = id.is_some() && request.method() == Method::POST;
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    if formulario && datos["_method"].as_str() != Some("PUT") {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let archivos = estado.archivos_privados.clone();
    administracion::ejecutar(estado, headers, Acceso::Empresa, true, move |db, sesion| {
        match persistir(db, &sesion.cuenta, sesion.empresa, id, &datos, &archivos, false) {
            Ok((usuario_id, foto_nueva)) if sesion.json => {
                let mensaje = if id.is_none() {
                    "Usuario creado."
                } else {
                    "Usuario actualizado."
                };
                let codigo = if id.is_none() {
                    StatusCode::CREATED
                } else {
                    StatusCode::OK
                };
                let cuenta = usuario(db, sesion.empresa, usuario_id, false)?;
                let perfil = perfil(db, cuenta.persona)?;
                let mut resultado = json!({"id":cuenta.id,"id_persona":cuenta.persona,"name":cuenta.nombre,
                    "email":cuenta.correo,"is_admin":cuenta.administrador,"activo":cuenta.activo,
                    "nombres":perfil["nombres"],"apellidos":perfil["apellidos"],"id_ciudad":perfil["id_ciudad"]});
                for (campo, _, _, _) in PERFILES {
                    resultado[*campo] = perfil[*campo].clone();
                }
                let mut respuesta = json!({"data":resultado,"message":mensaje});
                if let Some(foto_nueva) = foto_nueva.filter(|_| usuario_id == sesion.cuenta.usuario.id) {
                    let version = foto_nueva.rsplit('/').next().unwrap_or_default();
                    respuesta["avatarActualizado"] = json!(format!("/cuenta/foto?v={version}"));
                }
                Ok((
                    codigo,
                    [(header::CACHE_CONTROL, "no-store")],
                    axum::Json(respuesta),
                )
                    .into_response())
            }
            Ok(_) => Ok(sesion.resultado(
                "/configuraciones/usuarios?estado=guardado",
                "Usuario guardado.",
                false,
            )),
            Err(Error::Campo(_, mensaje)) if !sesion.json => {
                let mut respuesta =
                    mostrar_formulario(db, &sesion, id, Some(&datos), Some(mensaje))?;
                *respuesta.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                Ok(respuesta)
            }
            Err(error) => Err(error),
        }
    })
    .await
}

pub(super) fn correo(valor: &str) -> bool {
    valor.rsplit_once('@').is_some_and(|(local, dominio)| {
        !local.is_empty()
            && !local.contains('@')
            && dominio.contains('.')
            && local
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^`{|}~_".contains(&c))
            && dominio.split('.').all(|tramo| {
                !tramo.is_empty()
                    && !tramo.starts_with('-')
                    && !tramo.ends_with('-')
                    && tramo
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
    })
}

fn documento(datos: &Value) -> Result<Option<(u64, String)>, Error> {
    let Some(numero) = opcional(&datos["identificacion"], "identificacion", 30)? else {
        return Ok(None);
    };
    let tipo = datos["tipo_identificacion"].as_str().unwrap_or_default();
    let (_, codigo, _) = TIPOS
        .iter()
        .find(|(valor, _, _)| *valor == tipo)
        .ok_or(Error::Campo(
            "tipo_identificacion",
            "Selecciona el tipo de identificación.",
        ))?;
    if !crate::identificacion::formato_valido(tipo, numero).unwrap_or(false) {
        return Err(Error::Campo(
            "identificacion",
            "La identificación no tiene el formato del tipo seleccionado.",
        ));
    }
    Ok(Some((*codigo, numero.to_ascii_uppercase())))
}

fn valores_perfil<'a>(
    db: &mut Conexion,
    datos: &'a Value,
) -> Result<HashMap<&'static str, Option<&'a str>>, Error> {
    let mut perfil = HashMap::new();
    for &(campo, columna, _, maximo) in PERFILES {
        if let Some(valor) = datos.get(campo) {
            let texto = match valor.as_str().map(str::trim) {
                Some(texto)
                    if ["observacion", "referencia"].contains(&campo)
                        && !texto.is_empty()
                        && texto.chars().count() <= maximo
                        && !texto.contains('\0') =>
                {
                    Some(texto)
                }
                _ => opcional(valor, campo, maximo)?,
            };
            if campo == "email_contacto" && texto.is_some_and(|texto| !correo(texto)) {
                return Err(Error::Campo(campo, "Ingresa un correo de contacto válido."));
            }
            if let Some(texto) = texto.filter(|_| campo == "fecha_nacimiento") {
                let (hoy, _) = infraestructura::fecha(db)?;
                if !aitrol::fiscal::fecha_iso_valida(texto) || texto > hoy.as_str() {
                    return Err(Error::Campo(campo, "La fecha de nacimiento no es válida."));
                }
            }
            perfil.insert(columna, texto);
        }
    }
    Ok(perfil)
}

fn persistir(
    db: &mut Conexion,
    cuenta_actor: &Cuenta,
    empresa: u64,
    id: Option<u64>,
    datos: &Value,
    archivos: &ArchivoPath,
    solo_operativas: bool,
) -> Result<(u64, Option<String>), Error> {
    let mut entrada = datos.clone();
    if id.is_none() { crate::modulos::personas::completar_usuario(db,&mut entrada)?; }
    let datos = &entrada;
    let tipo = if solo_operativas { None } else { tipo_solicitado(datos)? };
    let foto = super::empresas::archivo(datos, "foto", LIMITE_FOTO)?
        .map(|(_, bytes)| preparar_foto(bytes)).transpose()?;
    let correo_cuenta = opcional(&datos["email"], "email", 255)?
        .filter(|texto| correo(texto))
        .ok_or(Error::Campo(
            "email",
            "Ingresa un correo electrónico válido.",
        ))?
        .to_lowercase();
    let mut perfil = valores_perfil(db, datos)?;
    let componentes = [
        "primer_nombre",
        "segundo_nombre",
        "primer_apellido",
        "segundo_apellido",
    ]
    .map(|campo| perfil.get(campo).copied().flatten());
    let nombres = if let Some(primero) = componentes[0] {
        [Some(primero), componentes[1]]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        if componentes[1..].iter().any(Option::is_some) {
            return Err(Error::Campo("primer_nombre", "Ingresa el primer nombre."));
        }
        opcional(&datos["nombres"], "nombres", 255)?
            .or(opcional(&datos["name"], "name", 255)?)
            .ok_or(Error::Campo("primer_nombre", "Ingresa el primer nombre."))?
            .into()
    };
    let apellidos = if componentes[0].is_some() {
        let texto = componentes[2..]
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        (!texto.is_empty()).then_some(texto)
    } else {
        opcional(&datos["apellidos"], "apellidos", 100)?.map(str::to_owned)
    };
    let nombre = [Some(nombres.as_str()), apellidos.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    if nombre.chars().count() > 255
        || apellidos
            .as_ref()
            .is_some_and(|valor| valor.chars().count() > 100)
    {
        return Err(Error::Campo(
            "nombres",
            "Revisa la longitud del nombre completo y de los apellidos.",
        ));
    }
    let documento = documento(datos)?;
    let activo = datos
        .get("activo")
        .map(|valor| bandera(valor).ok_or(Error::Campo("activo", "Selecciona un estado válido.")))
        .transpose()?;
    let ciudad = datos
        .get("id_ciudad")
        .map(|valor| {
            if valor.is_null() || valor.as_str() == Some("") {
                return Ok(None);
            }
            entero(valor)
                .filter(|id| *id > 0 && *id <= i64::MAX as u64)
                .map(Some)
                .ok_or(Error::Campo("id_ciudad", "Selecciona una ciudad válida."))
        })
        .transpose()?;
    let hash = if id.is_none() {
        let clave = datos["password"].as_str().unwrap_or_default();
        if !(12..=72).contains(&clave.len())
            || clave.contains('\0')
            || datos["password_confirmation"].as_str() != Some(clave)
        {
            return Err(Error::Campo(
                "password",
                "Usa una clave temporal de 12 a 72 bytes y repítela para confirmar.",
            ));
        }
        Some(
            bcrypt::hash_with_result(clave, 12)
                .map_err(|_| Error::Base)?
                .format_for_version(bcrypt::Version::TwoY),
        )
    } else {
        None
    };
    let actor = cuenta_actor.usuario.id;
    let mut foto_guardada = None;
    let resultado = db.escritura(|db| {
        db.exec_first::<u64, _>("SELECT id FROM erp_empresas WHERE id = ? FOR UPDATE", (empresa,))?
            .ok_or(Error::Estado(StatusCode::FORBIDDEN))?;
        let anterior = id.map(|id| usuario(db, empresa, id, true)).transpose()?;
        if solo_operativas && anterior.as_ref().is_some_and(|cuenta|cuenta.administrador){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let titular = match &anterior {
            Some(cuenta) => crate::modulos::saas::datos::es_titular_empresa(db, empresa, cuenta.id)?,
            None => false,
        };
        let era_administrador = anterior.as_ref().is_some_and(|cuenta| cuenta.administrador);
        let administrador = tipo.unwrap_or(era_administrador);
        if let Some(cuenta) = anterior.as_ref().filter(|_| administrador != era_administrador)
            && tipo_protegido(cuenta, actor, titular)
        {
            return Err(Error::Campo("tipo_usuario", "El tipo de esta cuenta está protegido."));
        }
        let cambio_correo = anterior.as_ref().is_some_and(|cuenta| cuenta.correo != correo_cuenta);
        let global_protegido = anterior.as_ref().is_some_and(|cuenta| cuenta.global) && !cuenta_actor.es_global();
        let correo_protegido = global_protegido || (titular && id != Some(actor) && !cuenta_actor.es_global());
        let activo = activo.unwrap_or_else(|| anterior.as_ref().is_none_or(|cuenta| cuenta.activo));
        if activo && anterior.as_ref().is_none_or(|cuenta| !cuenta.activo)
            && !crate::modulos::saas::prueba::puede_habilitar_usuario(db, empresa)?
        {
            return Err(Error::Campo("activo", crate::modulos::saas::prueba::CUPO_USUARIOS));
        }
        if correo_protegido && cambio_correo { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        if anterior.as_ref().is_some_and(|cuenta| cuenta.activo != activo) && (id == Some(actor) || global_protegido || titular) {
            return Err(Error::Campo("activo", "No puedes cambiar el estado de esta cuenta."));
        }
        if db.exec_first::<u64, _>("SELECT id FROM users WHERE LOWER(email) = ? AND id <> ?", (&correo_cuenta, id.unwrap_or(0)))?.is_some() {
            return Err(Error::Campo("email", "Ya existe una cuenta con ese correo."));
        }
        if let Some(Some(ciudad)) = ciudad {
            if db.exec_first::<u64, _>("SELECT id FROM ciudades WHERE id = ?", (ciudad,))?.is_none() {
                return Err(Error::Campo("id_ciudad", "Selecciona una ciudad válida."));
            }
        }
        let persona_anterior = anterior.as_ref().and_then(|cuenta| cuenta.persona);
        let mut persona = persona_anterior;
        if let Some((tipo, numero)) = &documento {
            if let Some(persona_id) = persona {
                let documento_anterior: Option<(Option<u64>, Option<String>)> = db.exec_first(
                    "SELECT id_tipo_identificacion, identificacion FROM personas WHERE id = ? FOR UPDATE", (persona_id,),
                )?;
                if let Some((tipo_anterior, Some(numero_anterior))) = documento_anterior {
                    if tipo_anterior != Some(*tipo) || !numero_anterior.eq_ignore_ascii_case(numero) {
                        return Err(Error::Campo("identificacion", "La cuenta ya está vinculada a una identificación."));
                    }
                }
            }
            let existente: Option<u64> = db.exec_first(
                "SELECT id FROM personas WHERE id_tipo_identificacion = ? AND identificacion = ? FOR UPDATE", (tipo, numero),
            )?;
            persona = existente.or(persona);
            if let Some(persona) = persona {
                if db.exec_first::<u64, _>("SELECT id FROM users WHERE id_empresa = ? AND id_persona = ? AND id <> ?", (empresa, persona, id.unwrap_or(0)))?.is_some() {
                    return Err(Error::Campo("identificacion", "Esta persona ya tiene una cuenta en la empresa."));
                }
            }
        }
        let vincula_existente = persona.is_some() && persona != persona_anterior;
        let persona_id = if let Some(persona) = persona {
            if !vincula_existente {
                let doc = documento.as_ref().map(|(tipo, numero)| (*tipo, numero.as_str()));
                db.exec_drop("UPDATE personas SET nombre = ?, apellido = ?, id_tipo_identificacion = COALESCE(?, id_tipo_identificacion),
                    identificacion = COALESCE(identificacion, ?), id_usuario_modificacion = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
                    (&nombres, &apellidos, doc.map(|d| d.0), doc.map(|d| d.1), actor, persona))?;
            }
            persona
        } else {
            let (tipo, numero) = documento.as_ref().map_or((None, None), |(tipo, numero)| (Some(*tipo), Some(numero.as_str())));
            insertar_id(db, "INSERT INTO personas (nombre, apellido, id_tipo_identificacion, identificacion, email,
                id_usuario_creacion, id_usuario_modificacion, created_at, updated_at)
                VALUES (?, ?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
                (&nombres, &apellidos, tipo, numero, &correo_cuenta, actor, actor))?
        };
        if vincula_existente {
            perfil.retain(|_, valor| valor.is_some());
        }
        for (columna, texto) in perfil {
            let asignacion = if columna == "fecha_nacimiento" { "CAST(? AS DATE)" } else { "?" };
            db.exec_drop(&format!("UPDATE personas SET {columna} = {asignacion}, id_usuario_modificacion = ?,
                updated_at = CURRENT_TIMESTAMP WHERE id = ?"), Params::Positional(vec![Sql::from(texto), actor.into(), persona_id.into()]))?;
        }
        if let Some(ciudad) = ciudad.filter(|ciudad| !vincula_existente || ciudad.is_some()) {
            db.exec_drop("UPDATE personas SET id_ciudad = ?, id_usuario_modificacion = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?", (ciudad, actor, persona_id))?;
        }
        let (usuario_id, foto_anterior) = if let Some(anterior) = anterior {
            db.exec_drop("UPDATE users SET name = ?, email = ?, activo = ?, id_persona = ?, is_admin = ?,
                email_verified_at = CASE WHEN ? THEN NULL ELSE email_verified_at END,
                remember_token = CASE WHEN ? THEN NULL ELSE remember_token END, updated_at = CURRENT_TIMESTAMP
                WHERE id_empresa = ? AND id = ?", (&nombre, &correo_cuenta, activo, persona_id, administrador, cambio_correo, cambio_correo || !activo, empresa, anterior.id))?;
            if cambio_correo {
                db.exec_drop("DELETE FROM password_reset_tokens WHERE email = ?", (&anterior.correo,))?;
            }
            if !activo && anterior.activo {
                db.exec_drop("DELETE FROM personal_access_tokens WHERE id_empresa = ? AND tokenable_id = ? AND tokenable_type = ?", (empresa, anterior.id, "App\\Models\\User"))?;
            }
            (anterior.id, anterior.foto)
        } else {
            let usuario_id = insertar_id(db, "INSERT INTO users (id_empresa, id_persona, name, email, password, is_admin, is_admin_global, activo,
                debe_cambiar_clave, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, FALSE, ?, TRUE, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
                (empresa, persona_id, &nombre, &correo_cuenta, hash, administrador, activo))?;
            (usuario_id, None)
        };
        if let Some((extension, bytes)) = &foto {
            let guardada = guardar_foto(archivos, extension, bytes)?;
            foto_guardada = Some(guardada);
            let ruta = &foto_guardada.as_ref().expect("se guardó la foto").0;
            db.exec_drop("UPDATE users SET foto = ? WHERE id_empresa = ? AND id = ?", (ruta, empresa, usuario_id))?;
        }
        Ok((usuario_id, foto_anterior))
    });
    match (resultado, foto_guardada) {
        (Ok((id, anterior)), Some((ruta, _))) => {
            if let Some(anterior) = anterior.and_then(|ruta| imagenes::ruta_segura(archivos, CARPETA_FOTOS, &ruta)) {
                let _ = fs::remove_file(anterior);
            }
            Ok((id, Some(ruta)))
        }
        (Ok((id, _)), None) => Ok((id, None)),
        (Err(error), guardada) => {
            if let Some((_, path)) = guardada {
                let _ = fs::remove_file(path);
            }
            Err(error)
        }
    }
}

fn preparar_foto(bytes: Vec<u8>) -> Result<(&'static str, Vec<u8>), Error> {
    let extension = match super::empresas::formato_imagen(&bytes).map(|(tipo, _, _)| tipo) {
        Some("image/png") => "png",
        Some("image/jpeg") => "jpg",
        Some("image/webp") => "webp",
        _ => return Err(Error::Campo("foto", "Selecciona una imagen válida en formato JPG, PNG o WebP.")),
    };
    Ok((extension, bytes))
}

fn guardar_foto(archivos: &ArchivoPath, extension: &str, bytes: &[u8]) -> Result<(String, PathBuf), Error> {
    let error = |_| Error::Conflicto("No se pudo guardar la foto en el almacenamiento privado.");
    fs::create_dir_all(archivos).map_err(error)?;
    let raiz = archivos.canonicalize().map_err(error)?;
    let carpeta = raiz.join(CARPETA_FOTOS);
    fs::create_dir_all(&carpeta).map_err(error)?;
    if carpeta.canonicalize().map_err(error)? != carpeta {
        return Err(Error::Conflicto("El directorio de fotos de usuario no está disponible."));
    }
    let mut aleatorio = [0u8; 24];
    getrandom::fill(&mut aleatorio).map_err(|_| Error::Base)?;
    let nombre = aleatorio.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let nombre = format!("{nombre}.{extension}");
    let destino = carpeta.join(&nombre);
    let mut salida = OpenOptions::new().create_new(true).write(true).open(&destino).map_err(error)?;
    if let Err(fallo) = salida.write_all(bytes).and_then(|()| salida.sync_all()) {
        drop(salida);
        let _ = fs::remove_file(&destino);
        return Err(error(fallo));
    }
    Ok((format!("{CARPETA_FOTOS}/{nombre}"), destino))
}

fn tipo_cuenta(cuenta: &Usuario) -> &'static str {
    if cuenta.global {
        "Superadministrador"
    } else if cuenta.administrador {
        "Administrador"
    } else {
        "Usuario"
    }
}

fn tipo_protegido(cuenta: &Usuario, actor: u64, titular: bool) -> bool {
    cuenta.id == actor || cuenta.global || titular
}

fn completar_componentes(valores: &mut Value) {
    for (agregado, primero, segundo) in [
        ("nombres", "primer_nombre", "segundo_nombre"),
        ("apellidos", "primer_apellido", "segundo_apellido"),
    ] {
        if valores[primero].as_str().is_some_and(|texto| !texto.trim().is_empty())
            || valores[segundo].as_str().is_some_and(|texto| !texto.trim().is_empty())
        {
            continue;
        }
        let Some(texto) = valores[agregado].as_str().map(str::trim).filter(|t| !t.is_empty()) else { continue };
        let (inicio, resto) = texto.split_once(char::is_whitespace).unwrap_or((texto, ""));
        let (inicio, resto) = (inicio.to_owned(), resto.trim().to_owned());
        valores[primero] = json!(inicio);
        valores[segundo] = json!(resto);
    }
}

fn estado_cuenta(cuenta: &Usuario) -> &'static str {
    match (cuenta.activo, cuenta.pendiente) {
        (false, _) => "Inactivo",
        (true, true) => "Cambio de clave pendiente",
        (true, false) => "Activo",
    }
}

fn lista(
    filas: &[FilaUsuario],
    busqueda: &str,
    pagina: u64,
    total: u64,
    importar: bool,
    guardado: bool,
) -> String {
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera">
        <div class="container-fluid d-flex flex-nowrap flex-md-wrap align-items-center justify-content-between gap-2 gap-md-3">
        <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo">
        <span class="clientes-icono" aria-hidden="true"><i class="bi bi-person-gear"></i></span>
        <div><h1 class="mb-0 fs-3 fw-semibold">Usuarios</h1><p class="mb-0 text-body-secondary">Configuración</p></div></div>
        <a class="btn btn-primary listado-cabecera-alta" href="{RUTA}/crear" data-ajax-open="Nuevo usuario" aria-label="Nuevo usuario">
            <i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nuevo usuario</span></a>
        </div></div><div class="app-content"><div class="container-fluid">"#
    );
    if importar {
        write!(html,r#"<div class="d-flex justify-content-end mb-3"><a class="btn btn-outline-primary" href="{}">
            <i class="bi bi-file-earmark-arrow-up me-1" aria-hidden="true"></i> Importar personas</a></div>"#,
            super::importaciones::PERSONAS).unwrap();
    }
    if guardado {
        html.push_str(r#"<p class="alert alert-success" role="status">Usuario guardado.</p>"#);
    }
    write!(html,r#"<section class="card clientes-directorio" data-ajax-list><div class="card-header bg-body p-3">
        <form method="get" action="{RUTA}" data-ajax-search role="search" class="d-flex flex-wrap gap-2">
        <label class="visually-hidden" for="q">Buscar en el listado</label>
        <div class="input-group clientes-busqueda"><span class="input-group-text bg-body-tertiary"><i class="bi bi-search" aria-hidden="true"></i></span>
        <input type="search" id="q" class="form-control" placeholder="Nombre o correo electrónico" name="q" maxlength="160" value="{}">
        <button class="btn btn-outline-primary">Buscar</button></div>"#,e(busqueda)).unwrap();
    if !busqueda.is_empty() {
        write!(
            html,
            r#"<a href="{RUTA}" class="btn btn-outline-secondary" data-ajax-list-link>Limpiar</a>"#
        )
        .unwrap();
    }
    write!(html,r#"</form></div><div class="small text-body-secondary px-3 py-2 border-bottom">{total} cuentas registradas</div>
        <div class="table-responsive"><table class="table align-middle table-hover mb-0">
        <thead class="clientes-tabla-cabecera"><tr><th scope="col">Nombre</th><th scope="col">Correo electrónico</th>
        <th scope="col">Tipo de cuenta</th><th scope="col">Estado</th><th scope="col"><span class="visually-hidden">Acciones</span></th></tr></thead><tbody>"#).unwrap();
    for cuenta in filas.iter().cloned().map(Usuario::from) {
        let id = cuenta.id;
        let clase = match (cuenta.activo, cuenta.pendiente) {
            (true, true) => "text-warning-emphasis bg-warning-subtle",
            (true, false) => "text-success-emphasis bg-success-subtle",
            _ => "text-secondary-emphasis bg-secondary-subtle",
        };
        let mut acciones = format!(
            r#"<a href="{RUTA}/{id}/editar" class="dropdown-item d-flex gap-2 align-items-center" data-ajax-open="Editar usuario">
            <i class="bi bi-pencil" aria-hidden="true"></i>Editar</a>"#
        );
        if !cuenta.administrador {
            write!(acciones,r#"<hr class="dropdown-divider my-1"><a href="{RUTA}/{id}/permisos" class="dropdown-item d-flex gap-2 align-items-center">
                <i class="bi bi-shield-lock" aria-hidden="true"></i>Permisos</a>"#).unwrap();
        }
        let menu = menu_contextual(&format!("acciones-usuario-{id}"), &acciones);
        write!(html,r#"<tr><th scope="row">{}</th><td>{}</td>
            <td><span class="badge rounded-pill text-bg-light">{}</span></td><td><span class="badge rounded-pill {clase}">{}</span></td>
            <td class="text-end"><div class="d-inline-flex gap-1 align-items-center"><a href="{RUTA}/{id}"
            class="btn btn-sm btn-outline-secondary accion-fila-icono" data-ajax-open="Detalle de usuario" title="Ver detalle" aria-label="Detalle de usuario">
            <i class="bi bi-eye" aria-hidden="true"></i></a>{menu}</div></td></tr>"#,
            e(&cuenta.nombre),e(&cuenta.correo),tipo_cuenta(&cuenta),estado_cuenta(&cuenta)).unwrap();
    }
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="5" class="text-center text-body-secondary p-4">No hay usuarios registrados.</td></tr>"#);
    }
    html.push_str("</tbody></table></div>");
    let buscar = codificar_consulta(busqueda);
    let paginas = paginacion_tabla(pagina, total, POR_PAGINA, filas.len(), |p| {
        format!("{RUTA}?q={buscar}&amp;page={p}")
    });
    write!(
        html,
        r#"<div class="card-footer">{paginas}</div></section></div></div>"#
    )
    .unwrap();
    html
}

fn mostrar_formulario(
    db: &mut Conexion,
    sesion: &Sesion,
    id: Option<u64>,
    entrada: Option<&Value>,
    error: Option<&str>,
) -> Result<Response, Error> {
    let cuenta = id
        .map(|id| usuario(db, sesion.empresa, id, false))
        .transpose()?;
    let mut valores = perfil(db, cuenta.as_ref().and_then(|cuenta| cuenta.persona))?;
    let identificacion_vinculada = valores["identificacion"].as_str().map(str::to_owned);
    let mut tipo_fijo = None;
    let mut titular = false;
    if let Some(cuenta) = &cuenta {
        if valores["nombres"].is_null() {
            valores["nombres"] = json!(cuenta.nombre);
        }
        valores["email"] = json!(cuenta.correo);
        valores["activo"] = json!(cuenta.activo);
        valores["tipo_usuario"] = json!(if cuenta.administrador { "administrador" } else { "usuario" });
        titular = crate::modulos::saas::datos::es_titular_empresa(db, sesion.empresa, cuenta.id)?;
        if tipo_protegido(cuenta, sesion.cuenta.usuario.id, titular) {
            tipo_fijo = Some(tipo_cuenta(cuenta));
        }
        if cuenta.foto.is_some() {
            valores["foto_url"] = json!(format!("{RUTA}/{}/foto", cuenta.id));
        }
        if let Some((tipo, _, _)) = TIPOS
            .iter()
            .find(|(_, id, _)| valores["id_tipo_identificacion"].as_u64() == Some(*id))
        {
            valores["tipo_identificacion"] = json!(tipo);
        }
    }
    completar_componentes(&mut valores);
    if let Some(datos) = entrada.and_then(Value::as_object) {
        for (campo, valor) in datos {
            if !campo.starts_with("password") && !matches!(campo.as_str(), "foto" | "foto_url") {
                valores[campo] = valor.clone();
            }
        }
    }
    let titulo = if id.is_some() {
        "Editar usuario"
    } else {
        "Nuevo usuario"
    };
    let permite_estado = cuenta.as_ref().is_none_or(|cuenta| {
        !titular && cuenta.id != sesion.cuenta.usuario.id && (!cuenta.global || sesion.cuenta.es_global())
    });
    if !permite_estado && let Some(cuenta) = &cuenta {
        valores["activo"] = json!(cuenta.activo);
    }
    let correo_protegido = cuenta.as_ref().is_some_and(|cuenta| !sesion.cuenta.es_global()
        && (cuenta.global || (titular && cuenta.id != sesion.cuenta.usuario.id)));
    if correo_protegido && let Some(cuenta) = &cuenta {
        valores["email"] = json!(cuenta.correo);
    }
    valores["correo_protegido"] = json!(correo_protegido);
    let mut html = formulario_html(
        id,
        &valores,
        identificacion_vinculada.as_deref(),
        permite_estado,
        tipo_fijo,
        error,
        titulo,
    );
    if sesion.inertia_administracion {
        super::vista::montar_administracion(&mut html, "Ficha", RUTA);
    }
    sesion.pagina(db, titulo, CLAVE, &html)
}

fn formulario_html(
    id: Option<u64>,
    valores: &Value,
    identificacion_vinculada: Option<&str>,
    permite_estado: bool,
    tipo_fijo: Option<&str>,
    error: Option<&str>,
    titulo: &str,
) -> String {
    let valor = |campo: &str| valores[campo].as_str().unwrap_or_default();
    let accion = id.map_or_else(|| RUTA.to_string(), |id| format!("{RUTA}/{id}"));
    let mut html = format!(
        r#"<div class="app-content-header"><div class="container-fluid"><a href="{RUTA}" class="small text-decoration-none">Usuarios</a>
        <h1 class="fs-3 mb-0">{titulo}</h1></div></div>
        <div class="app-content"><div class="container-fluid"><div class="row"><div class="col-xl-9 col-lg-11">
        <form class="card shadow-sm" method="post" action="{accion}" data-ajax-form data-ajax-action
        enctype="multipart/form-data" data-ajax-archivos-json data-usuario-form
        data-ajax-destino="{RUTA}?estado=guardado"><div class="card-body">"#
    );
    if id.is_some() {
        html.push_str(r#"<input type="hidden" name="_method" value="PUT">"#);
    }
    if let Some(error) = error {
        write!(
            html,
            r#"<p class="alert alert-danger" role="alert">{}</p>"#,
            e(error)
        )
        .unwrap();
    }
    html.push_str(r#"<div class="nav nav-pills ficha-tabs usuario-tabs" role="tablist" aria-label="Ficha del usuario" hidden>
        <button type="button" class="nav-link" role="tab" id="usuario-tab-generales" aria-controls="usuario-generales" data-usuario-tab="generales">
            <i class="bi bi-person-vcard" aria-hidden="true"></i> Datos generales</button>
        <button type="button" class="nav-link" role="tab" id="usuario-tab-ubicacion" aria-controls="usuario-ubicacion" data-usuario-tab="ubicacion">
            <i class="bi bi-geo-alt" aria-hidden="true"></i> Ubicación</button></div>
        <section id="usuario-generales" role="tabpanel" aria-labelledby="usuario-tab-generales" class="ficha-bloque" data-usuario-panel="generales">
        <h2 class="h6 mb-3"><i class="bi bi-person-vcard me-1" aria-hidden="true"></i> Identificación y acceso</h2>"#);
    let correo_protegido = if valores["correo_protegido"].as_bool() == Some(true) { " readonly" } else { "" };
    write!(html, r#"<div class="ficha-perfil"><div class="row g-3">
        <div class="col-md-6"><label for="email" class="form-label fw-semibold">Correo electrónico</label>
        <input id="email" class="form-control" type="email" name="email" maxlength="255" autocomplete="off" aria-describedby="correo-ingreso" required value="{}"{correo_protegido}>
        <div id="correo-ingreso" class="form-text">Este correo se usa para iniciar sesión y recuperar la contraseña.</div></div>"#,
        e(valor("email"))).unwrap();
    if let Some(tipo) = tipo_fijo {
        write!(html, r#"<label class="col-md-6">Tipo de usuario<input class="form-control" value="{}" readonly></label>"#, e(tipo)).unwrap();
    } else {
        let admin = valor("tipo_usuario") == "administrador";
        write!(html, r#"<label class="col-md-6">Tipo de usuario<select class="form-select" name="tipo_usuario"><option value="usuario"{}>Usuario</option><option value="administrador"{}>Administrador</option></select></label>"#,
            if admin { "" } else { " selected" }, if admin { " selected" } else { "" }).unwrap();
    }
    if id.is_none() {
        html.push_str(r#"<label class="col-md-6">Clave temporal<input class="form-control" type="password" autocomplete="new-password" name="password" minlength="12" maxlength="72" required></label>
            <label class="col-md-6">Confirmar clave temporal<input class="form-control" type="password" autocomplete="new-password" name="password_confirmation" minlength="12" maxlength="72" required></label>"#);
    }
    if let Some(identificacion) = identificacion_vinculada {
        write!(html, r#"<label class="col-md-6">Identificación vinculada<input class="form-control" value="{}" readonly></label>"#, e(identificacion)).unwrap();
    } else {
        html.push_str(r#"<label class="col-md-6">Tipo de identificación<select class="form-select" name="tipo_identificacion" data-select2-nativo><option value="">Seleccionar</option>"#);
        for (tipo, _, etiqueta) in TIPOS {
            let seleccionado = if valor("tipo_identificacion") == *tipo {
                " selected"
            } else {
                ""
            };
            write!(
                html,
                r#"<option value="{tipo}"{seleccionado}>{etiqueta}</option>"#
            )
            .unwrap();
        }
        write!(html, r#"</select></label><div class="col-md-6"><label class="form-label" for="usuario-identificacion">Identificación</label>
            <div data-selector-persona="/personas/formularios/usuarios" data-persona-registro="{}"><input class="form-control" id="usuario-identificacion" name="identificacion" maxlength="30" value="{}" autocomplete="off" data-identificacion-persona>
            <div class="list-group mt-1" data-persona-resultados hidden></div><p class="form-text mb-0" data-persona-estado role="status" hidden></p></div></div>"#, id.unwrap_or(0),e(valor("identificacion"))).unwrap();
    }
    let es_direccion = |campo: &str| {
        matches!(
            campo,
            "direccion" | "urbanizacion" | "etapa" | "manzana" | "villa" | "referencia"
        )
    };
    campos_perfil(&mut html, valores, |campo| !es_direccion(campo));
    html.push_str("</div>");
    foto_formulario(&mut html, valores["foto_url"].as_str());
    let ciudad = entero(&valores["id_ciudad"])
        .map(|id| id.to_string())
        .unwrap_or_default();
    let ubicaciones = super::ubicaciones::OPCIONES_UBICACIONES;
    write!(html, r#"</div></section>
        <section id="usuario-ubicacion" role="tabpanel" aria-labelledby="usuario-tab-ubicacion" class="ficha-bloque" data-usuario-panel="ubicacion">
        <h2 class="h6 mb-3"><i class="bi bi-geo-alt me-1" aria-hidden="true"></i> Ubicación</h2>
        <div class="row g-3"><div class="col-12" data-ubicacion data-url="{ubicaciones}" data-ciudad="{ciudad}"><div class="row g-3">
        <label class="col-md-4">País<select class="form-select" data-ubicacion-pais><option value="">Seleccionar</option></select></label>
        <label class="col-md-4">Provincia o estado<select class="form-select" data-ubicacion-provincia disabled><option value="">Seleccionar</option></select></label>
        <label class="col-md-4">Ciudad<select class="form-select" name="id_ciudad" data-ubicacion-ciudad disabled><option value="">Seleccionar</option></select></label>
        </div><p class="form-text mb-0" data-ubicacion-estado role="status"></p></div>"#).unwrap();
    campos_perfil(&mut html, valores, es_direccion);
    html.push_str(r#"</div></section></div><div class="card-footer ficha-acciones d-flex flex-wrap gap-2 align-items-center">"#);
    let seleccionado = if bandera(&valores["activo"]).unwrap_or(true) { " checked" } else { "" };
    let (valor_inactivo, estado) = if permite_estado {
        (r#"<input type="hidden" name="activo" value="0">"#, r#" name="activo" value="1""#)
    } else {
        ("", r#" disabled title="El estado de esta cuenta está protegido""#)
    };
    write!(html,r#"<label class="form-check form-switch ficha-estado">{valor_inactivo}
        <input class="form-check-input" type="checkbox" role="switch" aria-label="Activo"{estado}{seleccionado}>
        <span class="ficha-estado-activo" aria-hidden="true">Activo</span><span class="ficha-estado-inactivo" aria-hidden="true">Inactivo</span></label>"#).unwrap();
    write!(html, r#"<div class="ms-auto d-flex gap-2"><a class="btn btn-outline-secondary" href="{RUTA}" data-ajax-close>Cancelar</a>
        <button class="btn btn-primary"><i class="bi bi-check2 me-1" aria-hidden="true"></i>{}</button>
        </div></div></form></div></div></div></div>"#,if id.is_some() {"Guardar cambios"} else {"Crear usuario"}).unwrap();
    html
}

fn foto_formulario(html: &mut String, url: Option<&str>) {
    let fuente = url.map_or_else(|| "hidden".into(), |url| format!(r#"src="{}""#, e(url)));
    let accion = if url.is_some() { "Cambiar fotografía" } else { "Seleccionar imagen" };
    write!(html, r#"<aside class="ficha-perfil-foto"><div class="ficha-adjunto ficha-adjunto-foto" data-ficha-adjunto>
        <div class="ficha-adjunto-encabezado"><strong id="foto-titulo">Foto del usuario</strong></div>
        <div class="ficha-foto" aria-hidden="true"><i class="bi bi-person"></i><img data-adjunto-vista {fuente} alt=""></div>
        <label class="ficha-adjunto-selector"><input type="file" id="foto" name="foto" class="visually-hidden"
            accept="image/jpeg,image/png,image/webp" data-adjunto-max="{LIMITE_FOTO}" aria-labelledby="foto-titulo foto-accion" aria-describedby="foto-ayuda">
        <span class="ficha-adjunto-accion" id="foto-accion"><i class="bi bi-camera" aria-hidden="true"></i>{accion}</span></label>
        <small id="foto-ayuda" class="ficha-adjunto-ayuda">JPG, PNG o WebP · máximo 10 MB</small>
        <div class="ficha-adjunto-seleccion" data-adjunto-seleccion hidden><ul class="list-unstyled mb-0" data-adjunto-lista aria-live="polite"></ul>
            <button type="button" class="btn btn-sm btn-outline-secondary" data-adjunto-limpiar>Quitar selección</button></div></div></aside>"#).unwrap();
}

fn campos_perfil(html: &mut String, valores: &Value, incluir: impl Fn(&str) -> bool) {
    for (campo, _, etiqueta, maximo) in PERFILES.iter().filter(|(campo, _, _, _)| incluir(campo)) {
        let texto = e(valores[*campo].as_str().unwrap_or_default());
        if ["observacion", "referencia"].contains(campo) {
            write!(html, r#"<label class="col-md-6">{etiqueta}<textarea class="form-control" name="{campo}" maxlength="{maximo}">{texto}</textarea></label>"#).unwrap();
        } else {
            let tipo = match *campo {
                "fecha_nacimiento" => "date",
                "email_contacto" => "email",
                _ => "text",
            };
            let requerido = if *campo == "primer_nombre" { " required" } else { "" };
            write!(html, r#"<label class="col-md-6">{etiqueta}<input class="form-control" type="{tipo}" name="{campo}" maxlength="{maximo}" value="{texto}"{requerido}></label>"#).unwrap();
        }
    }
}

#[cfg(test)]
mod pruebas_vista {
    use super::*;

    #[test]
    fn alta_y_edicion_se_abren_desde_la_tabla_en_la_ficha_modal() {
        let fila = (
            42,
            "Persona de prueba".into(),
            "usuario@example.test".into(),
            false,
            false,
            true,
            false,
            None,
            None,
        );
        let listado = lista(&[fila], "prueba", 1, 23, false, false);
        assert!(listado.contains("data-ajax-list") && listado.contains("23 cuentas registradas"));
        assert!(listado.contains(r#"/usuarios/crear" data-ajax-open="Nuevo usuario""#));
        assert!(listado.contains(r#"/usuarios/42/editar" class="dropdown-item d-flex gap-2 align-items-center" data-ajax-open="Editar usuario""#));
        let busqueda_codificada = super::codificar_consulta("prueba");
        assert!(listado.contains(&format!("?q={busqueda_codificada}&amp;page=2")));
        let nuevo = formulario_html(None, &json!({}), None, true, None, None, "Nuevo usuario");
        assert!(nuevo.contains("data-ajax-form") && nuevo.contains("data-ajax-archivos-json"));
        assert!(nuevo.contains(r#"type="file" id="foto" name="foto""#));
        assert!(
            nuevo.contains(r#"name="password_confirmation""#) && nuevo.contains("data-ajax-close")
        );
        assert!(nuevo.contains(r#"type="hidden" name="activo" value="0""#));
        assert!(nuevo.contains(r#"name="activo" value="1" checked"#));
        assert!(nuevo.contains(r#"name="tipo_usuario""#));
        assert!(nuevo.contains(r#"value="administrador""#));
        assert!(!nuevo.contains("Superadministrador"));
        assert!(!nuevo.contains("Nombres registrados") && !nuevo.contains("Apellidos registrados"));
        let editar = formulario_html(
            Some(42),
            &json!({"id_ciudad":7,"email":"usuario@example.test"}),
            Some("123"),
            false,
            Some("Administrador"),
            None,
            "Editar usuario",
        );
        assert!(editar.contains(r#"name="_method" value="PUT""#));
        assert!(
            editar.contains(r#"data-usuario-panel="ubicacion""#)
                && editar.contains(r#"data-ciudad="7""#)
        );
        assert!(!editar.contains(r#"name="password""#) && !editar.contains(r#"name="activo""#));
        assert!(editar.contains(r#"role="switch" aria-label="Activo" disabled"#));
        assert!(editar.contains(r#"value="Administrador" readonly"#));
        assert!(!editar.contains(r#"name="tipo_usuario""#));
    }

    #[test]
    fn la_ficha_recupera_los_componentes_de_nombres_anteriores() {
        let mut perfil = json!({"nombres":"Ana María", "apellidos":"De León Paz", "primer_apellido":"De León", "segundo_apellido":"Paz"});
        completar_componentes(&mut perfil);
        assert_eq!(perfil["primer_nombre"], "Ana");
        assert_eq!(perfil["segundo_nombre"], "María");
        assert_eq!(perfil["primer_apellido"], "De León");
        assert_eq!(perfil["segundo_apellido"], "Paz");
    }

    #[test]
    #[ignore = "requiere una base PostgreSQL local descartable"]
    fn el_titular_conserva_el_tipo_y_la_clave_y_asigna_tipos_de_su_empresa() {
        let perfil = PathBuf::from(std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
        let config = crate::nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(config["DB_HOST"], "127.0.0.1");
        assert_eq!(config["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(crate::nativo::configurar_base(&config).unwrap()).unwrap();
        let (titular, _, _, _) = crate::modulos::rrhh::pruebas::datos(&mut db);
        let actor = Cuenta::cargar(&mut db, titular).unwrap().unwrap();
        let empresa = actor.empresa.as_ref().unwrap().id;
        db.exec_drop("INSERT INTO saas_cuentas (id_usuario,correo_verificado,verificado_at) VALUES (?,?,CURRENT_TIMESTAMP)", (titular, &actor.correo)).unwrap();
        db.exec_drop("INSERT INTO saas_empresas (id_cuenta,id_empresa,id_usuario_empresa,vence_el) VALUES (?,?,?,CURRENT_DATE + 30)", (titular, empresa, titular)).unwrap();
        let archivos = ArchivoPath::new(".");
        let mut datos = json!({"email":actor.correo,"primer_nombre":"Ana","segundo_nombre":"María","primer_apellido":"De León","segundo_apellido":"Paz"});
        let credenciales = |db: &mut Conexion, id| db.exec_first::<(String, bool, bool, bool), _>(
            "SELECT password,is_admin,is_admin_global,debe_cambiar_clave FROM users WHERE id=?", (id,),
        ).unwrap().unwrap();
        let antes = credenciales(&mut db, titular);
        persistir(&mut db, &actor, empresa, Some(titular), &datos, archivos, false).unwrap();
        assert_eq!(credenciales(&mut db, titular), antes);
        assert_eq!(usuario(&mut db, empresa, titular, false).unwrap().nombre, "Ana María De León Paz");

        datos["email"] = json!(format!("admin-adicional-{empresa}@example.invalid"));
        datos["password"] = json!("temporal-sintetica-de-prueba");
        datos["password_confirmation"] = datos["password"].clone();
        datos["tipo_usuario"] = json!("superadministrador");
        assert!(matches!(persistir(&mut db, &actor, empresa, None, &datos, archivos, false), Err(Error::Campo("tipo_usuario", _))));
        datos["tipo_usuario"] = json!("administrador");
        let (adicional, _) = persistir(&mut db, &actor, empresa, None, &datos, archivos, false).unwrap();
        let (_, admin, global, pendiente) = credenciales(&mut db, adicional);
        assert!(admin && !global && pendiente);
        datos["tipo_usuario"] = json!("usuario");
        persistir(&mut db, &actor, empresa, Some(adicional), &datos, archivos, false).unwrap();
        assert!(!credenciales(&mut db, adicional).1);
        let otro_admin = Cuenta::cargar(&mut db, titular).unwrap().unwrap();
        datos["tipo_usuario"] = json!("administrador");
        persistir(&mut db, &otro_admin, empresa, Some(adicional), &datos, archivos, false).unwrap();
        db.exec_drop("UPDATE users SET debe_cambiar_clave=FALSE WHERE id=?", (adicional,)).unwrap();
        let otro_admin = Cuenta::cargar(&mut db, adicional).unwrap().unwrap();
        datos["email"] = json!(actor.correo);
        datos["tipo_usuario"] = json!("usuario");
        assert!(matches!(persistir(&mut db, &otro_admin, empresa, Some(titular), &datos, archivos, false), Err(Error::Campo("tipo_usuario", _))));
        assert_eq!(credenciales(&mut db, titular), antes);
    }
}
