use std::collections::HashMap;

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};

use crate::{
    nativo::{self, Estado},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{Error, atender, origen, vista};

pub(super) const RUTA: &str = "/registro/planes/banco";
const SELECT: &str = "SELECT id,nombre,titular,tipo,numero,habilitado FROM saas_bancos_receptores";

pub(super) struct Banco {
    pub id: u64,
    pub nombre: String,
    pub titular: String,
    pub tipo: String,
    pub numero: String,
    pub habilitado: bool,
}

type Fila = (u64, String, String, String, String, bool);

impl From<Fila> for Banco {
    fn from((id, nombre, titular, tipo, numero, habilitado): Fila) -> Self {
        Self {
            id,
            nombre,
            titular,
            tipo,
            numero,
            habilitado,
        }
    }
}

fn configurado(db: &mut Conexion) -> mysql::Result<Option<Banco>> {
    if matches!(db, Conexion::Maria(_)) {
        return Ok(None);
    }
    Ok(db
        .exec_first::<Fila, _>(format!("{SELECT} ORDER BY id DESC LIMIT 1"), ())?
        .map(Banco::from))
}

pub(super) fn vigente(db: &mut Conexion) -> mysql::Result<Option<Banco>> {
    Ok(configurado(db)?.filter(|banco| banco.habilitado))
}

pub(super) fn publicado(db: &mut Conexion, id: u64) -> mysql::Result<bool> {
    if matches!(db, Conexion::Maria(_)) {
        return Ok(false);
    }
    Ok(db
        .exec_first::<bool, _>(
            "SELECT EXISTS(SELECT 1 FROM saas_bancos_receptores WHERE id=? AND habilitado)",
            (id,),
        )?
        .unwrap_or(false))
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new().route(RUTA, get(configuracion).post(guardar))
}

pub(super) async fn configuracion(State(estado): State<Estado>, h: HeaderMap) -> Response {
    atender(estado, h, false, |db, c, _, _| {
        if !c.global {
            return Err(Error::Prohibido);
        }
        Ok(formulario(configurado(db)?.as_ref()))
    })
    .await
}

pub(super) async fn guardar(State(estado): State<Estado>, h: HeaderMap, req: Request) -> Response {
    if let Err(r) = origen(&estado, &h) {
        return r;
    }
    let datos = match nativo::datos_web(req).await {
        Ok(datos) => datos,
        Err(r) => return r,
    };
    atender(estado, h, false, move |db, c, _, _| {
        if !c.global || matches!(db, Conexion::Maria(_)) {
            return Err(Error::Prohibido);
        }
        guardar_en(db, c.id, &datos)?;
        Ok(Redirect::to("/registro/planes").into_response())
    })
    .await
}

fn guardar_en(
    db: &mut Conexion,
    usuario: u64,
    datos: &HashMap<String, String>,
) -> Result<(), Error> {
    let campo = |clave: &str| datos.get(clave).map_or("", |s| s.trim());
    let id = campo("revision")
        .parse::<u64>()
        .map_err(|_| Error::Campo("Vuelve a abrir la configuración de la cuenta receptora."))?;
    let (nombre, titular, tipo, numero) = (
        campo("nombre"),
        campo("titular"),
        campo("tipo"),
        campo("numero"),
    );
    for texto in [nombre, titular] {
        if texto.is_empty() || texto.chars().count() > 120 || texto.chars().any(char::is_control) {
            return Err(Error::Campo(
                "Indica el banco y el titular con hasta 120 caracteres cada uno.",
            ));
        }
    }
    if !matches!(tipo, "Ahorros" | "Corriente") {
        return Err(Error::Campo("Selecciona el tipo de cuenta."));
    }
    if !(4..=32).contains(&numero.len()) || !numero.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Campo(
            "Ingresa un número de cuenta de 4 a 32 dígitos.",
        ));
    }
    let habilitado = campo("habilitado") == "1";
    db.escritura(|db| {
        db.exec_drop("LOCK TABLE saas_bancos_receptores IN SHARE ROW EXCLUSIVE MODE", ())?;
        let anterior = configurado(db)?;
        if anterior.as_ref().map_or(0, |banco| banco.id) != id {
            return Err(Error::Campo("La cuenta receptora cambió. Vuelve a abrir la configuración para actualizarla."));
        }
        if anterior.as_ref().is_some_and(|banco| {
            banco.nombre == nombre && banco.titular == titular && banco.tipo == tipo
                && banco.numero == numero && banco.habilitado == habilitado
        }) {
            return Ok(());
        }
        db.exec_drop(
            "INSERT INTO saas_bancos_receptores(nombre,titular,tipo,numero,habilitado,actualizado_por) VALUES (?,?,?,?,?,?)",
            (nombre, titular, tipo, numero, habilitado, usuario),
        )?;
        Ok(())
    })
}

fn formulario(banco: Option<&Banco>) -> Response {
    let nombre = banco.map_or("", |b| b.nombre.as_str());
    let titular = banco.map_or("", |b| b.titular.as_str());
    let numero = banco.map_or("", |b| b.numero.as_str());
    let tipo = banco.map_or("Ahorros", |b| b.tipo.as_str());
    let contenido = format!(
        r#"<div class="d-flex flex-wrap gap-2 align-items-center justify-content-between mb-3"><h1 class="h3 mb-0">Cuenta receptora</h1><a class="btn btn-outline-secondary" href="/registro/planes">Volver a planes</a></div>
        <form class="card" method="post" action="{RUTA}"><div class="card-body"><input type="hidden" name="revision" value="{}">
        <div class="row g-3">
            <div class="col-md-6"><label class="form-label" for="banco-nombre">Banco</label><input class="form-control" id="banco-nombre" name="nombre" maxlength="120" value="{}" required></div>
            <div class="col-md-6"><label class="form-label" for="banco-titular">Titular de la cuenta</label><input class="form-control" id="banco-titular" name="titular" maxlength="120" value="{}" required></div>
            <fieldset class="col-md-6"><legend class="form-label float-none fs-6">Tipo de cuenta</legend>
                <label class="form-check form-check-inline"><input class="form-check-input" type="radio" name="tipo" value="Ahorros" {} required> Ahorros</label>
                <label class="form-check form-check-inline"><input class="form-check-input" type="radio" name="tipo" value="Corriente" {} required> Corriente</label></fieldset>
            <div class="col-md-6"><label class="form-label" for="banco-numero">Número de cuenta</label><input class="form-control" id="banco-numero" name="numero" maxlength="32" pattern="[0-9]{{4,32}}" inputmode="numeric" autocomplete="off" value="{}" required></div>
        </div>
        <div class="form-check form-switch mt-3"><input class="form-check-input" id="banco-habilitado" type="checkbox" name="habilitado" value="1" {}><label class="form-check-label" for="banco-habilitado">Disponible para nuevas transferencias</label></div>
        <p class="form-text mb-0">Las transferencias en curso conservan la cuenta que se mostró al cliente.</p>
        </div><div class="card-footer text-end"><button class="btn btn-primary">Guardar cuenta</button></div></form>"#,
        banco.map_or(0, |b| b.id),
        e(nombre),
        e(titular),
        marcado(tipo == "Ahorros"),
        marcado(tipo == "Corriente"),
        e(numero),
        marcado(banco.is_none_or(|b| b.habilitado))
    );
    let mut respuesta = vista::pagina("Cuenta receptora", &contenido).into_response();
    respuesta.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    respuesta
}

fn marcado(valor: bool) -> &'static str {
    if valor { "checked" } else { "" }
}
