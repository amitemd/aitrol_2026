//! Selección y vinculación de terceros durante el registro de comprobantes.
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::{
    modulos::{
        clientes::{
            dominio::{DatosCliente, ErrorEscritura},
            infraestructura::{self, ErrorVinculo},
        },
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            persistencia::marca,
        },
        contabilidad::api::{self, Accion},
        directorios_api::{self, Catalogo},
        panel::infraestructura::fecha,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

const VENTAS: &str = "ventas.documentos.index";
const COMPRAS: &str = "compras.documentos.index";
const CLIENTES: &str = "clientes.lista";
const PROVEEDORES: &str = "proveedores.lista";
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
type Filtros = HashMap<String, String>;
#[derive(Clone, Copy, PartialEq, Eq)]
enum FormatoBusqueda {
    Web,
    Api,
    Saldo,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Vinculacion {
    SoloEmpresa,
    PersonaExistente,
    PermiteAlta,
}

fn vinculacion(s: &Sesion, proveedor: bool) -> Vinculacion {
    if s.cuenta.permiso(if proveedor { PROVEEDORES } else { CLIENTES }, "escribir") {
        Vinculacion::PermiteAlta
    } else if s.cuenta.puede_vincular_persona(proveedor) {
        Vinculacion::PersonaExistente
    } else {
        Vinculacion::SoloEmpresa
    }
}

type Ventanas = HashMap<(&'static str, u64), (Instant, u8)>;
static LIMITES: LazyLock<Mutex<Ventanas>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub(super) fn limitar(opcion: &'static str, usuario: u64, maximo: u8) -> Result<(), Error> {
    let ahora = Instant::now();
    let mut limites = LIMITES.lock().map_err(|_| Error::Base)?;
    limites.retain(|_, (inicio, _)| ahora.duration_since(*inicio) < Duration::from_secs(60));
    let llave = (opcion, usuario);
    if limites.len() >= 4096 && !limites.contains_key(&llave) {
        return Err(Error::Estado(StatusCode::TOO_MANY_REQUESTS));
    }
    let (_, usos) = limites.entry(llave).or_insert((ahora, 0));
    if *usos >= maximo {
        return Err(Error::Estado(StatusCode::TOO_MANY_REQUESTS));
    }
    *usos += 1;
    Ok(())
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/ventas/documentos/clientes/buscar", get(buscar_cliente))
        .route(
            "/ventas/documentos/clientes/vincular-persona",
            post(vincular_cliente),
        )
        .route(
            "/ventas/documentos/cliente/{cliente}/contacto",
            get(contacto).patch(actualizar_contacto),
        )
        .route(
            "/compras/documentos/proveedores/buscar",
            get(buscar_proveedor),
        )
        .route(
            "/compras/documentos/proveedores/vincular-persona",
            post(vincular_proveedor),
        )
        .route(
            "/api/v1/ventas/documentos/clientes/buscar",
            get(buscar_cliente_api),
        )
        .route(
            "/api/v1/ventas/documentos/clientes/vincular",
            post(vincular_cliente_api),
        )
        .route(
            "/comercial/terceros/{contexto}",
            get(buscar_contexto).post(vincular_contexto),
        )
}

// Cada formulario conserva los permisos de escritura de su propio módulo.
fn contexto(clave: &str) -> Option<(&'static str, bool)> {
    Some(match clave {
        "liquidacion" => (super::liquidacion::PERMISO, true),
        "orden-compra" | "importacion" => ("compras.ordenes-compra.index", true),
        "cotizacion" => ("ventas.cotizaciones.index", false),
        "pos" => (VENTAS, false),
        "ventas" => ("inventarios.wms.index", false),
        "crm" => ("clientes.crm", false),
        "reposicion" => ("inventarios.productos.index", true),
        _ => return None,
    })
}

pub(in crate::modulos) fn ruta_selector_tercero(clave: &str) -> Option<&'static str> {
    let (permiso, _) = contexto(clave)?;
    crate::modulos::panel::ruta_nativa(permiso)
}

fn validar_contexto(clave: &str, s: &Sesion) -> Result<(), Error> {
    match clave {
        "reposicion" if !s.cuenta.permiso("inventarios.reportes.index", "leer") => Err(Error::Estado(StatusCode::FORBIDDEN)),
        "ventas" if !s.cuenta.permiso(VENTAS, "escribir") => Err(Error::Estado(StatusCode::FORBIDDEN)),
        _ => Ok(()),
    }
}

pub(super) fn buscar_documento(
    db: &mut Conexion,
    s: &Sesion,
    q: &Filtros,
    proveedor: bool,
) -> Result<Response, Error> {
    limitar("buscar-tercero-documento", s.cuenta.usuario.id, 60)?;
    buscar(db, s.empresa, q, proveedor, vinculacion(s, proveedor), false, FormatoBusqueda::Web)
}

fn acceso_contexto(clave: &str, permiso: &'static str) -> Acceso {
    match clave {
        "crm" => Acceso::OperativoAlguno(permiso, &["escribir", "actualizar"]),
        "reposicion" => Acceso::Operativo(permiso, "actualizar"),
        _ => Acceso::Operativo(permiso, "escribir"),
    }
}

async fn buscar_contexto(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(clave): Path<String>,
    Query(q): Query<Filtros>,
) -> Response {
    let Some((permiso, proveedor)) = contexto(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(
        e,
        h,
        acceso_contexto(&clave, permiso),
        false,
        move |db, s| {
            validar_contexto(&clave, &s)?;
            buscar_documento(db, &s, &q, proveedor)
        },
    )
    .await
}

async fn vincular_contexto(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(clave): Path<String>,
    r: Request,
) -> Response {
    let Some((permiso, proveedor)) = contexto(&clave) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let datos = match administracion::datos(r).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        e,
        h,
        acceso_contexto(&clave, permiso),
        true,
        move |db, s| {
            validar_contexto(&clave, &s)?;
            vincular_documento(db, &s, &datos, proveedor)
        },
    )
    .await
}

fn privado(valor: Value) -> Response {
    ([(header::CACHE_CONTROL, "private, no-store")], Json(valor)).into_response()
}

pub(in crate::modulos) fn buscar_saldo(
    db: &mut Conexion,
    s: &Sesion,
    filtros: &Filtros,
    proveedor: bool,
) -> Result<Response, Error> {
    limitar("buscar-tercero-documento", s.cuenta.usuario.id, 60)?;
    buscar(
        db,
        s.empresa,
        filtros,
        proveedor,
        vinculacion(s, proveedor),
        false,
        FormatoBusqueda::Saldo,
    )
}

pub(in crate::modulos) fn vincular_documento(
    db: &mut Conexion,
    s: &Sesion,
    datos: &Value,
    proveedor: bool,
) -> Result<Response, Error> {
    if !s.cuenta.puede_vincular_persona(proveedor) {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    limitar("vincular-tercero-documento", s.cuenta.usuario.id, 20)?;
    if proveedor {
        asociar_proveedor(db, s, datos)
    } else {
        asociar_cliente(db, s, datos)
    }
}

fn buscar(
    db: &mut Conexion,
    empresa: u64,
    filtros: &Filtros,
    proveedor: bool,
    vinculo: Vinculacion,
    puede_editar: bool,
    formato: FormatoBusqueda,
) -> Result<Response, Error> {
    let api = formato == FormatoBusqueda::Api;
    let termino = filtros.get("q").map_or("", |q| q.trim());
    if termino.chars().count() > 120 {
        return Err(Error::Campo(
            "q",
            "La búsqueda admite hasta 120 caracteres.",
        ));
    }
    let pagina = filtros
        .get("page")
        .filter(|p| !p.is_empty())
        .map_or(Ok(1), |p| {
            p.parse::<u64>()
                .ok()
                .filter(|p| (1..=100_000).contains(p))
                .ok_or(Error::Campo("page", "Selecciona una página válida."))
        })?;
    let salida = |resultados, mas| privado(json!({"results":resultados,"pagination":{"more":mas}}));
    if termino.contains(['%', '_', '\\']) {
        return Ok(salida(Vec::<Value>::new(), false));
    }
    let patron = format!("%{termino}%");
    let prefijo = format!("{termino}%");
    let identificacion_completa = formato == FormatoBusqueda::Saldo
        && matches!(termino.len(), 10 | 13)
        && termino.bytes().all(|caracter| caracter.is_ascii_digit());
    let patron_proveedor = if identificacion_completa {
        termino
    } else if formato == FormatoBusqueda::Saldo {
        &patron
    } else {
        &prefijo
    };
    let patron_cliente = if identificacion_completa { termino } else { &patron };
    let patron_persona = if identificacion_completa { termino } else { &prefijo };
    let offset = (pagina - 1) * 20;
    let filas: Vec<(u64, String, String, bool)> = if proveedor {
        db.exec(
            "SELECT id,identificacion,nombre,activo FROM erp_proveedores
            WHERE id_empresa=? AND deleted_at IS NULL AND (activo OR ? <> '')
            AND (LOWER(identificacion) LIKE LOWER(?) OR (NOT ? AND LOWER(nombre) LIKE LOWER(?)))
            ORDER BY activo DESC,nombre,id LIMIT 21 OFFSET ?",
            (empresa, termino, patron_proveedor, identificacion_completa, &patron, offset),
        )?
    } else {
        db.exec("SELECT c.id,p.identificacion,TRIM(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))),c.activo
            FROM erp_clientes c JOIN personas p ON p.id=c.id_persona
            WHERE c.id_empresa=? AND c.deleted_at IS NULL AND p.identificacion IS NOT NULL AND (c.activo OR ? <> '')
            AND (LOWER(p.identificacion) LIKE LOWER(?) OR (NOT ? AND LOWER(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,''))) LIKE LOWER(?)))
            ORDER BY c.activo DESC,p.nombre,p.apellido,c.id LIMIT 21 OFFSET ?", (empresa, if api {""} else {termino}, patron_cliente, identificacion_completa, &patron, offset))?
    };
    if !filas.is_empty() || pagina > 1 || termino.chars().count() < 3 || vinculo == Vinculacion::SoloEmpresa {
        let mas = filas.len() > 20;
        let resultados = filas.into_iter().take(20).map(|(id, identificacion, nombre, activo)| {
            let valor = if formato == FormatoBusqueda::Saldo { json!(identificacion) } else { json!(id) };
            let mut fila = json!({"id":valor,"text":format!("{identificacion} · {nombre}{}",if activo { "" } else { " (Inactivo)" })});
            if proveedor || !activo {
                fila["activo"] = json!(activo);
                fila["disabled"] = json!(!activo && !puede_editar);
            }
            fila
        }).collect::<Vec<_>>();
        return Ok(salida(resultados, mas));
    }
    let personas: Vec<(u64, String, String, u64)> = db.exec(
        "SELECT id,identificacion,TRIM(CONCAT(COALESCE(nombre,''),' ',COALESCE(apellido,''))),id_tipo_identificacion
         FROM personas WHERE id_tipo_identificacion IN (1,2,3) AND identificacion IS NOT NULL
         AND (LOWER(identificacion) LIKE LOWER(?) OR (NOT ? AND (LOWER(apellido) LIKE LOWER(?)
              OR LOWER(CONCAT(COALESCE(nombre,''),' ',COALESCE(apellido,''))) LIKE LOWER(?))))
         ORDER BY CASE WHEN identificacion=? THEN 0 ELSE 1 END,nombre,apellido,id LIMIT 20", (patron_persona, identificacion_completa, &patron, &patron, termino))?;
    let etiqueta = if api {
        "Registrar como cliente"
    } else {
        "Personas"
    };
    let mut resultados = personas.into_iter().map(|(id, identificacion, nombre, tipo)| json!({
        "id":format!("persona:{id}"),"origen":"persona","text":format!("{identificacion} · {nombre} ({etiqueta})"),
        "nombre":nombre,"identificacion":identificacion,"tipo_identificacion":tipo_identificacion(tipo)
    })).collect::<Vec<_>>();
    if resultados.is_empty() && vinculo == Vinculacion::PermiteAlta {
        let registro = if proveedor { "proveedor" } else { "cliente" };
        resultados.push(json!({"id":"nuevo","origen":"nuevo","text":format!("No encontramos coincidencias. Registrar {registro}"),"termino":termino}));
    }
    Ok(salida(resultados, false))
}

fn tipo_identificacion(tipo: u64) -> &'static str {
    match tipo {
        1 => "cedula",
        2 => "ruc",
        _ => "pasaporte",
    }
}

async fn buscar_cliente(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(q): Query<Filtros>,
) -> Response {
    administracion::ejecutar(
        e,
        h,
        Acceso::Operativo(VENTAS, "escribir"),
        false,
        move |db, s| {
            limitar("buscar-cliente", s.cuenta.usuario.id, 60)?;
            buscar(
                db,
                s.empresa,
                &q,
                false,
                vinculacion(&s, false),
                false,
                FormatoBusqueda::Web,
            )
        },
    )
    .await
}

async fn buscar_proveedor(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(q): Query<Filtros>,
) -> Response {
    administracion::ejecutar(
        e,
        h,
        Acceso::Operativo(COMPRAS, "escribir"),
        false,
        move |db, s| {
            limitar("buscar-proveedor", s.cuenta.usuario.id, 60)?;
            buscar(
                db,
                s.empresa,
                &q,
                true,
                vinculacion(&s, true),
                s.cuenta.permiso(PROVEEDORES, "actualizar"),
                FormatoBusqueda::Web,
            )
        },
    )
    .await
}

async fn buscar_cliente_api(
    State(e): State<Estado>,
    h: HeaderMap,
    Query(q): Query<Filtros>,
) -> Response {
    api::ejecutar_con_alcance(
        e,
        h,
        VENTAS,
        Accion::Escribir,
        "ventas:escribir",
        move |db, c| {
            buscar(
                db,
                c.empresa,
                &q,
                false,
                if c.cuenta.permiso(CLIENTES, "escribir") && c.tiene_alcance("clientes:escribir") {
                    Vinculacion::PersonaExistente
                } else {
                    Vinculacion::SoloEmpresa
                },
                false,
                FormatoBusqueda::Api,
            )
        },
    )
    .await
}

fn persona(
    db: &mut Conexion,
    datos: &Value,
    bloquear: bool,
) -> Result<(u64, u64, String, String), Error> {
    let id = administracion::entero(&datos["persona"])
        .filter(|id| *id > 0 && *id <= i64::MAX as u64)
        .ok_or(Error::Campo("persona", "Selecciona una persona válida."))?;
    let sql = format!("SELECT id,id_tipo_identificacion,identificacion,TRIM(CONCAT(COALESCE(nombre,''),' ',COALESCE(apellido,'')))
        FROM personas WHERE id=? AND id_tipo_identificacion IN (1,2,3) AND identificacion IS NOT NULL{}", if bloquear { " FOR UPDATE" } else { "" });
    let fila: (u64, u64, String, String) = db.exec_first(sql, (id,))?.ok_or(Error::Campo(
        "persona",
        "Selecciona una persona con nombre e identificación registrados.",
    ))?;
    if fila.3.is_empty()
        || !crate::identificacion::formato_valido(tipo_identificacion(fila.1), &fila.2)
            .unwrap_or(false)
    {
        return Err(Error::Campo(
            "persona",
            "La persona debe tener un nombre y una identificación válidos.",
        ));
    }
    Ok(fila)
}

fn vinculo_cliente(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    campos: &Filtros,
    validado: Option<DatosCliente>,
) -> Result<Response, Error> {
    let (id, _) = infraestructura::vincular_para_factura(db, empresa, usuario, campos, validado)
        .map_err(|error| match error {
            ErrorVinculo::Campo(c, m) => Error::Campo(c, m),
            ErrorVinculo::Escritura(ErrorEscritura::Duplicado) => {
                Error::Conflicto("Esta persona ya tiene una ficha de cliente inactiva o eliminada.")
            }
            ErrorVinculo::Escritura(ErrorEscritura::Ubicacion) => {
                Error::Campo("id_ciudad", "Selecciona una ciudad válida.")
            }
            _ => Error::Base,
        })?;
    Ok(privado(
        json!({"data":directorios_api::ficha(db,empresa,Catalogo::Cliente,id)?}),
    ))
}

async fn vincular_cliente(State(e): State<Estado>, h: HeaderMap, r: Request) -> Response {
    let datos = match administracion::datos(r).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        e,
        h,
        Acceso::Operativo(VENTAS, "escribir"),
        true,
        move |db, s| {
            if !s.cuenta.puede_vincular_persona(false) {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            limitar("vincular-cliente", s.cuenta.usuario.id, 20)?;
            asociar_cliente(db, &s, &datos)
        },
    )
    .await
}

fn asociar_cliente(db: &mut Conexion, s: &Sesion, datos: &Value) -> Result<Response, Error> {
    let (_, tipo, identificacion, nombre) = persona(db, datos, false)?;
    let campos = HashMap::from([
        (
            "tipo_identificacion".into(),
            tipo_identificacion(tipo).into(),
        ),
        ("identificacion".into(), identificacion),
        ("nombres".into(), nombre.chars().take(160).collect()),
    ]);
    vinculo_cliente(db, s.empresa, s.cuenta.usuario.id, &campos, None)
}

async fn vincular_cliente_api(State(e): State<Estado>, h: HeaderMap, r: Request) -> Response {
    let datos = match api::documento(r).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    api::ejecutar_con_requisitos(
        e,
        h,
        VENTAS,
        Accion::Escribir,
        vec!["ventas:escribir", "clientes:escribir"],
        vec![(CLIENTES, Accion::Escribir)],
        move |db, c| {
            let (hoy, _) = fecha(db)?;
            let (validado, campos) =
                directorios_api::validar_con_campos(&datos, false, Catalogo::Cliente, &hoy)?;
            vinculo_cliente(db, c.empresa, c.usuario, &campos, Some(validado))
        },
    )
    .await
}

async fn vincular_proveedor(State(e): State<Estado>, h: HeaderMap, r: Request) -> Response {
    let datos = match administracion::datos(r).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(
        e,
        h,
        Acceso::Operativo(COMPRAS, "escribir"),
        true,
        move |db, s| {
            if !s.cuenta.puede_vincular_persona(true) {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            limitar("vincular-proveedor", s.cuenta.usuario.id, 20)?;
            asociar_proveedor(db, &s, &datos)
        },
    )
    .await
}

fn asociar_proveedor(db: &mut Conexion, s: &Sesion, datos: &Value) -> Result<Response, Error> {
    if !datos["importacion_compra"].is_null() && datos["importacion_compra"].as_str() != Some("") {
        return Err(Error::Campo(
            "importacion_compra",
            "Vuelve a cargar el comprobante XML en el formulario de compras.",
        ));
    }
    let id = db.escritura::<_,Error>(|tx| {
            let (persona,tipo,identificacion,nombre) = persona(tx,datos,true)?;
            let tipo = tipo_identificacion(tipo);
            let existente: Option<(u64,bool)> = tx.exec_first("SELECT id,activo AND deleted_at IS NULL FROM erp_proveedores
                WHERE id_empresa=? AND tipo_identificacion=? AND identificacion=? FOR UPDATE",(s.empresa,tipo,&identificacion))?;
            if let Some((id,activo)) = existente {
                return if activo { Ok(id) } else { Err(Error::Conflicto("Esta persona ya tiene una ficha de proveedor inactiva o eliminada.")) };
            }
            let nombre: String = nombre.chars().take(160).collect();
            let marca = marca(tx);
            crate::modulos::empresas::insertar_id(tx,&format!("INSERT INTO erp_proveedores
                (id_empresa,id_persona,tipo_identificacion,identificacion,nombre,email,telefono,direccion,activo,id_usuario_creacion,created_at,updated_at)
                SELECT ?,id,?,?,?,CASE WHEN CHAR_LENGTH(email)<=254 THEN email END,CASE WHEN CHAR_LENGTH(telefono)<=30 THEN telefono END,
                direccion,TRUE,?,{marca},{marca} FROM personas WHERE id=?"),
                (s.empresa,tipo,identificacion,nombre,s.cuenta.usuario.id,persona)).map_err(Error::from)
        })?;
    Ok(privado(
        json!({"data":directorios_api::ficha(db,s.empresa,Catalogo::Proveedor,id)?}),
    ))
}

async fn contacto(State(e): State<Estado>, h: HeaderMap, Path(cliente): Path<String>) -> Response {
    administracion::ejecutar(e,h,Acceso::Operativo(VENTAS,"escribir"),false,move|db,s|{
        let cliente = super::http::id_documento(&cliente).ok_or(NO_ENCONTRADO)?;
        let (direccion,telefono,email): (Option<String>,Option<String>,Option<String>) = db.exec_first(
            "SELECT p.direccion,p.telefono,p.email FROM erp_clientes c JOIN personas p ON p.id=c.id_persona
             WHERE c.id_empresa=? AND c.id=? AND c.activo AND c.deleted_at IS NULL",(s.empresa,cliente))?.ok_or(NO_ENCONTRADO)?;
        Ok(privado(json!({"direccion":direccion,"telefono":telefono,"email":email})))
    }).await
}

async fn actualizar_contacto(
    State(e): State<Estado>,
    h: HeaderMap,
    Path(cliente): Path<String>,
    r: Request,
) -> Response {
    let datos = match administracion::datos(r).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    administracion::ejecutar(e,h,Acceso::Operativo(VENTAS,"escribir"),true,move|db,s|{
        if !s.cuenta.permiso(CLIENTES,"actualizar") { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        let cliente = super::http::id_documento(&cliente).ok_or(NO_ENCONTRADO)?;
        let mut campos = Vec::new();
        for (campo,maximo) in [("direccion",255),("telefono",30),("email",254)] {
            let valor = datos.get(campo).ok_or(Error::Campo(campo,"Envía este campo, aunque esté vacío."))?;
            let valor = administracion::opcional(valor,campo,maximo)?;
            campos.push((campo,valor.map(str::to_owned)));
        }
        if campos[2].1.as_deref().is_some_and(|email| !email.split_once('@').is_some_and(|(local,dominio)|
            !local.is_empty() && dominio.contains('.') && !dominio.contains('@') && !email.chars().any(char::is_whitespace))) {
            return Err(Error::Campo("email","Escribe un correo electrónico válido."));
        }
        db.escritura::<_,Error>(|tx| {
            let persona: u64 = tx.exec_first("SELECT id_persona FROM erp_clientes WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL FOR UPDATE",
                (s.empresa,cliente))?.ok_or(NO_ENCONTRADO)?;
            infraestructura::actualizar_persona(tx,persona,s.cuenta.usuario.id,campos)?;
            let marca = marca(tx);
            tx.exec_drop(&format!("UPDATE erp_clientes SET id_usuario_modificacion=?,updated_at={marca} WHERE id_empresa=? AND id=?"),
                (s.cuenta.usuario.id,s.empresa,cliente))?;
            Ok(())
        })?;
        Ok(privado(json!({"message":"Datos de contacto actualizados."})))
    }).await
}
