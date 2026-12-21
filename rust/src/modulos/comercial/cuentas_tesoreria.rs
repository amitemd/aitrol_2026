use std::{collections::HashMap, fmt::Write};

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::{
    super::{compra, dominio::Ambito, http::id_documento},
    listados::ambito,
};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, bandera, entero, opcional},
            importaciones::archivo::csv,
            persistencia::marca,
        },
        empresas::insertar_id,
        panel::infraestructura::fecha,
        selectores,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const CUENTAS: &str = "/caja-bancos/cuentas";
const CIERRES: &str = "/caja-bancos/cierres";
const EXTRACTOS: &str = "/caja-bancos/extractos";
const PERMISO_CUENTAS: &str = "caja-bancos.cuentas.index";
const PERMISO_CIERRES: &str = "caja-bancos.cierres.index";
const PERMISO_EXTRACTOS: &str = "caja-bancos.extractos.index";
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
const LIMITE_CSV: usize = 2 * 1024 * 1024;
const MONEDAS: &[&str] = &["USD", "EUR", "GBP"];
pub(super) const SALDO_MAXIMO: u64 = 100_000_000_000;
pub(super) const TARJETA_CREDITO: &str = "tarjeta_credito";
pub(super) const TARJETA_DEBITO: &str = "tarjeta_debito";

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/caja-bancos/cuentas/crear", get(formulario_cuenta_nueva))
        .route(
            "/caja-bancos/cuentas/{registro}/editar",
            get(formulario_editar),
        )
        .route(
            "/caja-bancos/cuentas/opciones/{tipo}",
            get(opciones_cuentas),
        )
        .route("/caja-bancos/cierres/crear", get(formulario_abrir))
        .route(
            "/caja-bancos/cierres/opciones/{tipo}",
            get(opciones_cierres),
        )
        .route(
            "/caja-bancos/cierres/{registro}/cerrar",
            get(formulario_cerrar).post(cerrar_caja),
        )
        .route("/caja-bancos/extractos/crear", get(formulario_extracto))
        .route(
            "/caja-bancos/extractos/opciones/{tipo}",
            get(opciones_extractos),
        )
}

pub(super) async fn crear(
    State(estado): State<Estado>,
    Path(seccion): Path<String>,
    request: Request,
) -> Response {
    match seccion.as_str() {
        "cuentas" => crear_cuenta(estado, request).await,
        "cierres" => abrir_caja(estado, request).await,
        "extractos" => importar_extracto(estado, request).await,
        _ => super::operaciones::crear(estado, &seccion, request).await,
    }
}

pub(super) async fn actualizar(
    State(estado): State<Estado>,
    Path((seccion, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    if seccion != "cuentas" {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    editar_cuenta(estado, id, request).await
}

pub(super) const LIMITE_FORMULARIO: usize = 3 * 1024 * 1024;

pub(super) struct Cuenta {
    pub(super) codigo: String,
    nombre: String,
    pub(super) tipo: String,
    pub(super) moneda: String,
    banco: Option<String>,
    digitos: Option<String>,
    pub(super) saldo: u64,
    pub(super) activo: bool,
    pub(super) id_cuenta_bancaria: Option<u64>,
    pub(super) id_cuenta_pasivo: Option<u64>,
    pub(super) limite_credito: Option<u64>,
}

pub(super) fn cuenta(db: &mut Conexion, contexto: &Ambito, id: u64, bloquear: bool) -> Result<Cuenta, Error> {
    let bloqueo = if bloquear { "FOR UPDATE" } else { "" };
    db.exec_first(
        format!(
            "SELECT codigo,nombre,tipo,moneda,banco,ultimos_digitos,saldo,activo,
            id_cuenta_bancaria,id_cuenta_pasivo,limite_credito
            FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND id=? {bloqueo}"
        ),
        (contexto.empresa, contexto.sucursal, id),
    )?
    .map(
        |(codigo, nombre, tipo, moneda, banco, digitos, saldo, activo, id_cuenta_bancaria, id_cuenta_pasivo, limite_credito)| Cuenta {
            codigo,
            nombre,
            tipo,
            moneda,
            banco,
            digitos,
            saldo,
            activo,
            id_cuenta_bancaria,
            id_cuenta_pasivo,
            limite_credito,
        },
    )
    .ok_or(NO_ENCONTRADO)
}

pub(super) fn requerido<'a>(datos: &'a Value, campo: &'static str, maximo: usize) -> Result<&'a str, Error> {
    opcional(&datos[campo], campo, maximo)?.ok_or(Error::Campo(campo, "Completa este campo."))
}

pub(super) fn id_cuenta(datos: &Value) -> Result<u64, Error> {
    entero(&datos["id_cuenta"])
        .filter(|id| (1..=i64::MAX as u64).contains(id))
        .ok_or(Error::Campo(
            "id_cuenta",
            "Selecciona una cuenta de la sucursal activa.",
        ))
}

pub(super) fn bloquear_empresa(db: &mut Conexion, contexto: &Ambito) -> Result<(), Error> {
    db.exec_first::<u64, _>(
        "SELECT id FROM erp_empresas WHERE id=? AND deleted_at IS NULL FOR UPDATE",
        (contexto.empresa,),
    )?
    .ok_or(NO_ENCONTRADO)?;
    Ok(())
}

pub(super) fn dinero(datos: &Value, campo: &'static str, minimo: u64) -> Result<u64, Error> {
    let objeto = datos
        .as_object()
        .ok_or(Error::Campo(campo, "Indica un importe válido."))?;
    compra::importe(objeto, campo, 2, minimo, SALDO_MAXIMO, false)
        .ok()
        .flatten()
        .ok_or(Error::Campo(
            campo,
            "Indica un importe válido con hasta dos decimales.",
        ))
}

pub(super) fn guardar_cuenta(
    db: &mut Conexion,
    contexto: &Ambito,
    usuario: u64,
    id: Option<u64>,
    datos: &Value,
) -> Result<u64, Error> {
    let codigo = requerido(datos, "codigo", 40)?.to_uppercase();
    if codigo.chars().count() > 40 {
        return Err(Error::Campo(
            "codigo",
            "Usa hasta 40 caracteres en mayúsculas.",
        ));
    }
    let nombre = requerido(datos, "nombre", 160)?;
    let activo = if id.is_none() && datos.get("activo").is_none() {
        true
    } else {
        bandera(&datos["activo"])
            .ok_or(Error::Campo("activo", "Indica si la cuenta está activa."))?
    };
    let marca = marca(db);
    db.escritura(|db| {
        bloquear_empresa(db, contexto)?;
        let anterior = id.map(|id| cuenta(db, contexto, id, true)).transpose()?;
        if anterior.as_ref().is_some_and(|cuenta|cuenta.tipo=="adquirente") {
            return Err(Error::Conflicto("Gestiona esta cuenta desde Adquirentes POS."));
        }
        let duplicada: Option<u64> = db.exec_first(
            "SELECT id FROM cb_cuentas WHERE id_empresa=? AND codigo=?",
            (contexto.empresa, &codigo),
        )?;
        if duplicada.is_some() && duplicada != id {
            return Err(Error::Conflicto("El código de cuenta ya existe en tu empresa."));
        }
        let (tipo, moneda) = match &anterior {
            Some(cuenta) => (cuenta.tipo.as_str(), cuenta.moneda.as_str()),
            None => (
                datos["tipo"].as_str().filter(|t| matches!(*t, "caja" | "banco" | TARJETA_CREDITO | TARJETA_DEBITO))
                    .ok_or(Error::Campo("tipo", "Selecciona caja, banco o tarjeta."))?,
                datos["moneda"].as_str().filter(|m| MONEDAS.contains(m))
                    .ok_or(Error::Campo("moneda", "Elige USD, EUR o GBP."))?,
            ),
        };
        let tarjeta = matches!(tipo, TARJETA_CREDITO | TARJETA_DEBITO);
        let id_banco = if tipo == TARJETA_DEBITO {
            let id = anterior.as_ref().and_then(|c| c.id_cuenta_bancaria)
                .or_else(|| entero(&datos["id_cuenta_bancaria"]).filter(|id| *id>0 && *id<=i64::MAX as u64))
                .ok_or(Error::Campo("id_cuenta_bancaria","Selecciona la cuenta bancaria de la tarjeta."))?;
            let vinculada = cuenta(db,contexto,id,true).map_err(|error| match error {
                Error::Estado(StatusCode::NOT_FOUND) => Error::Campo("id_cuenta_bancaria","Selecciona un banco de esta sucursal."),
                otro => otro,
            })?;
            if vinculada.tipo!="banco" || vinculada.moneda!=moneda || (activo && !vinculada.activo) {
                return Err(Error::Campo("id_cuenta_bancaria","Selecciona un banco activo de la misma sucursal y moneda."));
            }
            Some((id,vinculada))
        } else {None};
        let (banco, digitos) = if tipo == "banco" || tarjeta {
            let digitos = opcional(&datos["ultimos_digitos"], "ultimos_digitos", 4)?;
            if digitos.is_some_and(|s| s.len() != 4 || !s.bytes().all(|b| b.is_ascii_digit())) {
                return Err(Error::Campo("ultimos_digitos", "Escribe cuatro dígitos."));
            }
            if tarjeta && digitos.is_none() {
                return Err(Error::Campo("ultimos_digitos","Ingresa los últimos cuatro dígitos de la tarjeta."));
            }
            let banco=if let Some((_,vinculada))=&id_banco {
                vinculada.banco.as_deref().unwrap_or(&vinculada.nombre)
            } else {requerido(datos,"banco",120)?};
            (Some(banco), digitos)
        } else {
            (None, None)
        };
        let (pasivo,limite)=if tipo==TARJETA_CREDITO {
            if moneda!="USD"{return Err(Error::Campo("moneda","Las tarjetas de crédito se contabilizan actualmente en USD."));}
            let pasivo=anterior.as_ref().and_then(|c|c.id_cuenta_pasivo)
                .or_else(||entero(&datos["id_cuenta_pasivo"]).filter(|id|*id>0 && *id<=i64::MAX as u64))
                .ok_or(Error::Campo("id_cuenta_pasivo","Selecciona la cuenta de pasivo de la tarjeta."))?;
            if db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar AND clase='pasivo' AND NOT efectivo FOR UPDATE",(contexto.empresa,pasivo))?.is_none(){
                return Err(Error::Campo("id_cuenta_pasivo","Selecciona una cuenta auxiliar activa de pasivo de tu empresa."));
            }
            if id.is_none() {
                if db.exec_first::<u64,_>("SELECT id FROM cb_cuentas WHERE id_empresa=? AND id_cuenta_pasivo=?",(contexto.empresa,pasivo))?.is_some() {
                    return Err(Error::Campo("id_cuenta_pasivo","La cuenta contable ya está vinculada a otra tarjeta."));
                }
                let (debe,haber):(u64,u64)=db.exec_first("SELECT COALESCE(SUM(l.debe),0),COALESCE(SUM(l.haber),0) FROM co_lineas l WHERE l.id_empresa=? AND l.id_cuenta=?",(contexto.empresa,pasivo))?.unwrap_or((0,0));
                if debe!=haber {return Err(Error::Campo("id_cuenta_pasivo","Selecciona una cuenta de pasivo con saldo inicial en cero."));}
            }
            let limite=match datos.get("limite_credito") {
                None=>anterior.as_ref().and_then(|c|c.limite_credito),
                Some(v) if v.is_null() || v.as_str().is_some_and(|s|s.trim().is_empty())=>None,
                _=>Some(dinero(datos,"limite_credito",1)?),
            };
            if limite.is_some_and(|l|anterior.as_ref().is_some_and(|c|c.saldo>l)){
                return Err(Error::Campo("limite_credito","El límite no puede ser inferior a la deuda registrada."));
            }
            (Some(pasivo),limite)
        }else{(None,None)};
        if let Some(id) = id {
            if !activo && (anterior.as_ref().is_some_and(|c| c.saldo > 0) || apertura(db, contexto, id)?.is_some()) {
                return Err(Error::Conflicto("Para desactivar la cuenta, deja el saldo o la deuda en cero y cierra la caja si corresponde."));
            }
            if !activo && tipo=="banco" && db.exec_first::<u64,_>("SELECT id FROM cb_cuentas WHERE id_empresa=? AND id_cuenta_bancaria=? AND activo LIMIT 1",(contexto.empresa,id))?.is_some(){
                return Err(Error::Conflicto("Desactiva las tarjetas y adquirentes vinculados antes de desactivar el banco."));
            }
            db.exec_drop(&format!("UPDATE cb_cuentas SET codigo=?,nombre=?,activo=?,banco=?,
                ultimos_digitos=?,limite_credito=?,id_usuario_modificacion=?,updated_at={marca}
                WHERE id_empresa=? AND id_sucursal=? AND id=?"),
                (&codigo,nombre,activo,banco,digitos,limite,usuario,contexto.empresa,contexto.sucursal,id))
                .map_err(error_cuenta)?;
            Ok(id)
        } else {
            insertar_id(db,&format!("INSERT INTO cb_cuentas
                (codigo,nombre,tipo,moneda,banco,ultimos_digitos,activo,id_empresa,id_sucursal,id_usuario_creacion,id_cuenta_bancaria,id_cuenta_pasivo,limite_credito,created_at,updated_at)
                VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),
                mysql::Params::Positional(vec![codigo.as_str().into(),nombre.into(),tipo.into(),moneda.into(),banco.into(),digitos.into(),activo.into(),contexto.empresa.into(),contexto.sucursal.into(),usuario.into(),id_banco.as_ref().map(|(id,_)|*id).into(),pasivo.into(),limite.into()]))
                .map_err(error_cuenta)
        }
    })
}

fn error_cuenta(error: mysql::Error) -> Error {
    match error {
        mysql::Error::MySqlError(error) if error.code == 1062 || error.state == "23505" => {
            Error::Conflicto("El código de cuenta ya existe en tu empresa.")
        }
        otro => otro.into(),
    }
}

fn apertura(db: &mut Conexion, contexto: &Ambito, id: u64) -> Result<Option<u64>, Error> {
    Ok(db.exec_first(
        "SELECT id FROM cb_cierres WHERE id_empresa=? AND id_cuenta=? AND cerrado_at IS NULL
        ORDER BY id DESC LIMIT 1",
        (contexto.empresa, id),
    )?)
}

pub(super) fn abrir(db: &mut Conexion, contexto: &Ambito, id: u64, usuario: u64) -> Result<u64, Error> {
    let marca = marca(db);
    db.escritura(|db| {
        bloquear_empresa(db, contexto)?;
        let cuenta = cuenta(db, contexto, id, true)?;
        if cuenta.tipo != "caja" || !cuenta.activo {
            return Err(Error::Campo("id_cuenta", "Selecciona una caja activa."));
        }
        if apertura(db, contexto, id)?.is_some() {
            return Err(Error::Conflicto("Esta caja ya tiene una apertura vigente."));
        }
        Ok(insertar_id(
            db,
            &format!(
                "INSERT INTO cb_cierres
            (id_empresa,id_cuenta,saldo_apertura,id_usuario_creacion,created_at,updated_at)
            VALUES (?,?,?,?,{marca},{marca})"
            ),
            (contexto.empresa, id, cuenta.saldo, usuario),
        )?)
    })
}

fn cierre(db: &mut Conexion, contexto: &Ambito, id: u64) -> Result<(u64, bool), Error> {
    db.exec_first(
        "SELECT r.id_cuenta,r.cerrado_at IS NOT NULL FROM cb_cierres r
        JOIN cb_cuentas c ON c.id_empresa=r.id_empresa AND c.id=r.id_cuenta
        WHERE r.id_empresa=? AND c.id_sucursal=? AND r.id=?",
        (contexto.empresa, contexto.sucursal, id),
    )?
    .ok_or(NO_ENCONTRADO)
}

pub(super) fn cerrar(
    db: &mut Conexion,
    contexto: &Ambito,
    id: u64,
    usuario: u64,
    datos: &Value,
) -> Result<u64, Error> {
    let contado = dinero(datos, "efectivo_contado", 0)?;
    let observacion = opcional(&datos["observacion"], "observacion", 500)?;
    let marca = marca(db);
    db.escritura(|db| {
        bloquear_empresa(db, contexto)?;
        let (id_cuenta, _) = cierre(db, contexto, id)?;
        let cuenta = cuenta(db, contexto, id_cuenta, true)?;
        let cerrado: bool = db
            .exec_first(
                "SELECT cerrado_at IS NOT NULL FROM cb_cierres
            WHERE id_empresa=? AND id_cuenta=? AND id=? FOR UPDATE",
                (contexto.empresa, id_cuenta, id),
            )?
            .ok_or(NO_ENCONTRADO)?;
        if cerrado {
            return Err(Error::Conflicto("La caja ya está cerrada."));
        }
        let diferencia = i64::try_from(contado).map_err(|_| Error::Base)?
            - i64::try_from(cuenta.saldo).map_err(|_| Error::Base)?;
        if diferencia != 0 && observacion.is_none() {
            return Err(Error::Campo(
                "observacion",
                "Explica la diferencia entre el efectivo contado y el saldo del sistema.",
            ));
        }
        db.exec_drop(
            &format!(
                "UPDATE cb_cierres SET saldo_cierre=?,efectivo_contado=?,diferencia=?,
            observacion=?,id_usuario_modificacion=?,cerrado_at={marca},updated_at={marca}
            WHERE id_empresa=? AND id_cuenta=? AND id=?"
            ),
            (
                cuenta.saldo,
                contado,
                diferencia,
                observacion,
                usuario,
                contexto.empresa,
                id_cuenta,
                id,
            ),
        )?;
        Ok(id)
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Linea {
    fecha: String,
    referencia: String,
    descripcion: String,
    importe: i64,
}

fn leer_csv(archivo: &Value) -> Result<Vec<Value>, Error> {
    let invalido = Error::Campo("archivo", "Selecciona un archivo CSV UTF-8 de hasta 2 MB.");
    let Some(base64) = archivo["base64"]
        .as_str()
        .filter(|b| b.len() <= LIMITE_CSV.div_ceil(3) * 4)
    else {
        return Err(invalido);
    };
    if !archivo["nombre"]
        .as_str()
        .is_some_and(|n| n.to_ascii_lowercase().ends_with(".csv"))
    {
        return Err(invalido);
    }
    let bytes = STANDARD
        .decode(base64)
        .ok()
        .filter(|b| !b.is_empty() && b.len() <= LIMITE_CSV)
        .ok_or(invalido)?;
    let separador = if bytes
        .split(|b| matches!(*b, b'\r' | b'\n'))
        .next()
        .is_some_and(|c| c.contains(&b';'))
    {
        ';'
    } else {
        ','
    };
    let filas = csv(&bytes, separador).map_err(|mensaje| Error::Campo("archivo", mensaje))?;
    let mut filas = filas.into_iter();
    const CAMPOS: [&str; 4] = ["fecha", "referencia", "descripcion", "importe"];
    if !filas.next().is_some_and(|c| {
        c.iter()
            .map(|v| v.trim().to_ascii_lowercase())
            .eq(CAMPOS.map(str::to_owned))
    }) {
        return Err(Error::Campo(
            "archivo",
            "La cabecera debe ser fecha,referencia,descripcion,importe, en ese orden.",
        ));
    }
    filas
        .filter(|f| !(f.len() == 1 && f[0].trim().is_empty()))
        .map(|f| {
            if f.len() != 4 {
                return Err(Error::Campo(
                    "archivo",
                    "El CSV debe tener cuatro columnas por fila.",
                ));
            }
            Ok(Value::Object(
                CAMPOS
                    .into_iter()
                    .zip(f)
                    .map(|(k, v)| (k.into(), json!(v.trim())))
                    .collect(),
            ))
        })
        .collect()
}

fn lineas(datos: &Value, hoy: &str) -> Result<Vec<Linea>, Error> {
    let csv;
    let filas = if !datos["archivo"].is_null() {
        csv = leer_csv(&datos["archivo"])?;
        &csv
    } else {
        datos["lineas"]
            .as_array()
            .ok_or(Error::Campo("lineas", "Incluye las líneas del extracto."))?
    };
    if !(1..=1000).contains(&filas.len()) {
        return Err(Error::Campo(
            "lineas",
            "Incluye entre 1 y 1.000 movimientos.",
        ));
    }
    filas
        .iter()
        .enumerate()
        .map(|(indice, fila)| {
            let clave = format!("lineas.{indice}");
            let validar = || {
                let fecha = requerido(fila, "fecha", 10)?;
                if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha > hoy {
                    return Err(Error::Campo("fecha", "Indica una fecha válida hasta hoy."));
                }
                let referencia = requerido(fila, "referencia", 120)?.to_uppercase();
                if referencia.chars().count() > 120 {
                    return Err(Error::Campo(
                        "referencia",
                        "Usa hasta 120 caracteres en mayúsculas.",
                    ));
                }
                let descripcion = fila["descripcion"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.chars().count() <= 250 && !s.contains('\0'))
                    .ok_or(Error::Campo(
                        "descripcion",
                        "Indica una descripción de hasta 250 caracteres.",
                    ))?;
                let original = &fila["importe"];
                let literal = original
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| original.to_string());
                let (signo, literal) = literal
                    .strip_prefix('-')
                    .map_or((1, literal.as_str()), |s| (-1, s));
                let importe = dinero(&json!({"importe":literal}), "importe", 1)? as i64 * signo;
                Ok(Linea {
                    fecha: fecha.into(),
                    referencia,
                    descripcion: descripcion.into(),
                    importe,
                })
            };
            validar().map_err(|error| match error {
                Error::Campo(campo, mensaje) => {
                    Error::CampoAnidado(format!("{clave}.{campo}"), mensaje)
                }
                otro => otro,
            })
        })
        .collect()
}

pub(super) fn importar(
    db: &mut Conexion,
    contexto: &Ambito,
    usuario: u64,
    datos: &Value,
) -> Result<u64, Error> {
    let id_cuenta = id_cuenta(datos)?;
    let nombre = requerido(datos, "nombre", 160)?;
    let (hoy, _) = fecha(db)?;
    let lineas = lineas(datos, &hoy)?;
    let marca = marca(db);
    db.escritura(|db| {
        bloquear_empresa(db, contexto)?;
        let cuenta = cuenta(db,contexto,id_cuenta,true)?;
        if cuenta.tipo != "banco" || !cuenta.activo {
            return Err(Error::Campo("id_cuenta", "Selecciona una cuenta bancaria activa."));
        }
        let extracto = insertar_id(db,&format!("INSERT INTO cb_extractos
            (id_empresa,id_cuenta,nombre,importadas,omitidas,id_usuario_creacion,created_at,updated_at)
            VALUES (?,?,?,0,0,?,{marca},{marca})"), (contexto.empresa,id_cuenta,nombre,usuario))?;
        let fecha_sql = db.sql("CAST(fecha AS CHAR)","CAST(fecha AS TEXT)");
        let mut omitidas = 0u32;
        let mut importadas = 0u32;
        for linea in lineas {
            let existente: Option<(String,String,i64)> = db.exec_first(format!("SELECT {fecha_sql},descripcion,importe
                FROM cb_lineas_extracto WHERE id_empresa=? AND id_cuenta=? AND referencia=?"),
                (contexto.empresa,id_cuenta,&linea.referencia))?;
            if let Some((fecha,descripcion,importe)) = existente {
                if (fecha,descripcion,importe) != (linea.fecha,linea.descripcion,linea.importe) {
                    return Err(Error::Conflicto("Una referencia del extracto ya existe con otros datos."));
                }
                omitidas += 1;
                continue;
            }
            db.exec_drop(&format!("INSERT INTO cb_lineas_extracto
                (id_empresa,id_cuenta,id_extracto,fecha,referencia,descripcion,importe,id_usuario_creacion,created_at,updated_at)
                VALUES (?,?,?,?,?,?,?,?,{marca},{marca})"),
                (contexto.empresa,id_cuenta,extracto,linea.fecha,linea.referencia,linea.descripcion,linea.importe,usuario))?;
            importadas += 1;
        }
        db.exec_drop(&format!("UPDATE cb_extractos SET importadas=?,omitidas=?,id_usuario_modificacion=?,
            updated_at={marca} WHERE id_empresa=? AND id_cuenta=? AND id=?"),
            (importadas,omitidas,usuario,contexto.empresa,id_cuenta,extracto))?;
        Ok(extracto)
    })
}

fn respuesta(json: bool, ruta: &str, id: u64, nuevo: bool) -> Response {
    if json {
        let (estado, mensaje) = if nuevo {
            (StatusCode::CREATED, "Registro guardado.")
        } else {
            (StatusCode::OK, "Cambio registrado.")
        };
        (estado, Json(json!({"message":mensaje,"data":{"id":id}}))).into_response()
    } else {
        Redirect::to(ruta).into_response()
    }
}

type Guardar = fn(&mut Conexion, &Ambito, u64, &Value) -> Result<u64, Error>;

async fn alta(
    estado: Estado,
    request: Request,
    ruta: &'static str,
    permiso: &'static str,
    guardar: Guardar,
) -> Response {
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(permiso, "escribir"),
        true,
        move |db, sesion| {
            let contexto = ambito(db, &sesion)?;
            let id = guardar(db, &contexto, sesion.cuenta.usuario.id, &datos)?;
            Ok(respuesta(sesion.json, ruta, id, true))
        },
    )
    .await
}

async fn crear_cuenta(estado: Estado, request: Request) -> Response {
    alta(
        estado,
        request,
        CUENTAS,
        PERMISO_CUENTAS,
        |db, contexto, usuario, datos| guardar_cuenta(db, contexto, usuario, None, datos),
    )
    .await
}

async fn abrir_caja(estado: Estado, request: Request) -> Response {
    alta(
        estado,
        request,
        CIERRES,
        PERMISO_CIERRES,
        |db, contexto, usuario, datos| abrir(db, contexto, id_cuenta(datos)?, usuario),
    )
    .await
}

async fn importar_extracto(estado: Estado, request: Request) -> Response {
    alta(estado, request, EXTRACTOS, PERMISO_EXTRACTOS, importar).await
}

async fn editar_cuenta(estado: Estado, id: String, request: Request) -> Response {
    let Some(id) = id_documento(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers = request.headers().clone();
    let metodo = request.method().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    if metodo != Method::PUT && datos["_method"].as_str() != Some("PUT") {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO_CUENTAS, "actualizar"),
        true,
        move |db, sesion| {
            let contexto = ambito(db, &sesion)?;
            guardar_cuenta(db, &contexto, sesion.cuenta.usuario.id, Some(id), &datos)?;
            Ok(respuesta(sesion.json, CUENTAS, id, false))
        },
    )
    .await
}

async fn cerrar_caja(
    State(estado): State<Estado>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let Some(id) = id_documento(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers = request.headers().clone();
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO_CIERRES, "actualizar"),
        true,
        move |db, sesion| {
            let contexto = ambito(db, &sesion)?;
            cerrar(db, &contexto, id, sesion.cuenta.usuario.id, &datos)?;
            Ok(respuesta(sesion.json, CIERRES, id, false))
        },
    )
    .await
}

async fn opciones_cuentas(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(tipo): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    opciones(estado, headers, tipo, query, PERMISO_CUENTAS).await
}

async fn opciones_cierres(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(tipo): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    opciones(estado, headers, tipo, query, PERMISO_CIERRES).await
}

async fn opciones_extractos(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(tipo): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    opciones(estado, headers, tipo, query, PERMISO_EXTRACTOS).await
}

pub(super) async fn opciones(
    estado: Estado,
    headers: HeaderMap,
    tipo: String,
    query: HashMap<String, String>,
    permiso: &'static str,
) -> Response {
    if !matches!(tipo.as_str(), "caja" | "banco" | "todas" | "pagos" | "destinos" | "pasivos") {
        return StatusCode::NOT_FOUND.into_response();
    }
    administracion::ejecutar(estado,headers,Acceso::Operativo(permiso,"escribir"),false,move |db,sesion| {
        let moneda = query.get("moneda").map(String::as_str).unwrap_or_default();
        if !moneda.is_empty() && !MONEDAS.contains(&moneda) {
            return Err(Error::Campo("moneda","Elige USD, EUR o GBP."));
        }
        let Some((patron,inicio,inicial)) = selectores::consulta(&query) else {
            return Ok(selectores::respuesta(Vec::<(u64,String)>::new()));
        };
        if tipo=="pasivos" {
            if permiso!=PERMISO_CUENTAS{return Err(Error::Estado(StatusCode::FORBIDDEN));}
            let filas:Vec<(u64,String)>=db.exec("SELECT c.id,CONCAT(c.codigo,' · ',c.nombre) FROM co_cuentas c
                WHERE c.id_empresa=? AND c.activo AND c.auxiliar AND c.clase='pasivo' AND NOT c.efectivo
                AND NOT EXISTS(SELECT 1 FROM cb_cuentas t WHERE t.id_empresa=c.id_empresa AND t.id_cuenta_pasivo=c.id)
                AND (LOWER(c.codigo) LIKE ? ESCAPE '!' OR LOWER(c.nombre) LIKE ? ESCAPE '!')
                ORDER BY c.codigo,c.id LIMIT 21 OFFSET ?",(sesion.empresa,&patron,&patron,inicio))?;
            return Ok(selectores::respuesta_catalogo(filas,inicial));
        }
        let filtro_tipo=match tipo.as_str(){
            "todas"=>"c.tipo IN ('caja','banco')",
            "pagos" if query.get("tipo").is_some_and(|t|t=="ingreso")=>"c.tipo IN ('caja','banco')",
            "pagos"=>"c.tipo IN ('caja','banco','tarjeta_credito','tarjeta_debito')",
            "destinos"=>"c.tipo IN ('caja','banco','tarjeta_credito')",
            "caja"=>"c.tipo='caja'",
            "banco"=>"c.tipo='banco'",
            _=>unreachable!(),
        };
        let filas: Vec<(u64,String)> = db.exec(format!("SELECT c.id,CONCAT(c.codigo,' · ',c.nombre,' (',c.moneda,')',
            CASE c.tipo WHEN 'tarjeta_credito' THEN ' · Crédito' WHEN 'tarjeta_debito' THEN ' · Débito' ELSE '' END)
            FROM cb_cuentas c WHERE c.id_empresa=? AND c.id_sucursal=? AND c.activo
            AND {filtro_tipo} AND (c.moneda=? OR ?='')
            AND (c.tipo<>'tarjeta_debito' OR EXISTS(SELECT 1 FROM cb_cuentas b WHERE b.id_empresa=c.id_empresa AND b.id_sucursal=c.id_sucursal AND b.id=c.id_cuenta_bancaria AND b.tipo='banco' AND b.activo AND b.moneda=c.moneda))
            AND (LOWER(c.codigo) LIKE ? ESCAPE '!' OR LOWER(c.nombre) LIKE ? ESCAPE '!' OR LOWER(c.banco) LIKE ? ESCAPE '!')
            ORDER BY c.nombre,c.id LIMIT 21 OFFSET ?"),
            (sesion.empresa,sesion.sucursal()?,moneda,moneda,&patron,&patron,&patron,inicio))?;
        Ok(selectores::respuesta_catalogo(filas,inicial))
    }).await
}

pub(super) fn formulario(
    titulo: &str,
    ruta: &str,
    accion: &str,
    campos: &str,
    boton: &str,
    estado: Option<bool>,
) -> String {
    let atributos = if ruta == EXTRACTOS {
        "enctype=\"multipart/form-data\" data-ajax-archivos-json"
    } else {
        "data-ajax-urlencoded"
    };
    let color_boton = if accion.ends_with("/revertir") { "danger" } else { "primary" };
    let interruptor = estado.map_or_else(String::new, |activo| format!(
        r#"<label class="form-check form-switch ficha-estado"><input type="hidden" name="activo" value="0">
        <input type="checkbox" name="activo" value="1" class="form-check-input" role="switch" aria-label="Activo"{}>
        <span class="ficha-estado-activo" aria-hidden="true">Activo</span>
        <span class="ficha-estado-inactivo" aria-hidden="true">Inactivo</span></label>"#,
        if activo {" checked"} else {""}
    ));
    format!(
        r#"<div class="app-content py-3"><div class="container-fluid">
        <form method="post" action="{accion}" class="card ficha-caja-bancos" data-ajax-form data-ajax-action data-ajax-destino="{ruta}" {atributos}>
        <h1 class="card-header fs-5">{titulo}</h1><div class="card-body row g-3">{campos}</div>
        <div class="card-footer d-flex gap-2 flex-wrap align-items-center">{interruptor}
        <div class="ms-auto d-flex gap-2"><a class="btn btn-outline-secondary"
        href="{ruta}" data-ajax-close>Cancelar</a><button class="btn btn-{color_boton}">{boton}</button></div></div>
        </form></div></div>"#
    )
}

fn campos_cuenta(cuenta: Option<&Cuenta>, vinculada: Option<&str>) -> String {
    let dato = |f: fn(&Cuenta) -> &str| cuenta.map_or("", f);
    let mut html = format!(
        r#"<div class="col-sm-4"><label for="cb-codigo" class="form-label">Código</label>
        <input id="cb-codigo" name="codigo" maxlength="40" value="{}" class="form-control" required autofocus></div>
        <div class="col-sm-8"><label for="cb-nombre" class="form-label">Nombre de la cuenta</label>
        <input id="cb-nombre" name="nombre" maxlength="160" value="{}" class="form-control" required></div>"#,
        e(dato(|c| &c.codigo)),
        e(dato(|c| &c.nombre))
    );
    if let Some(cuenta) = cuenta {
        write!(
            html,
            r#"<input type="hidden" name="_method" value="PUT"><div class="col-12 text-body-secondary">{} · {}</div>"#,
            super::listados::nombre_tipo(&cuenta.tipo),
            e(&cuenta.moneda)
        )
        .unwrap();
    } else {
        html.push_str(
            r#"<div class="col-sm-6"><label for="cb-tipo" class="form-label">Tipo de cuenta</label>
            <select class="form-select" id="cb-tipo" name="tipo" data-cb-tipo data-select2-notificar required>
            <option value="caja">Caja</option><option value="banco">Banco</option>
            <option value="tarjeta_credito">Tarjeta de crédito</option><option value="tarjeta_debito">Tarjeta de débito</option></select></div>
            <div class="col-sm-6"><label for="cb-moneda" class="form-label">Moneda</label>
            <select class="form-select" id="cb-moneda" name="moneda" data-select2-notificar required>
            <option value="USD">USD · Dólar estadounidense</option><option value="EUR">EUR · Euro</option>
            <option value="GBP">GBP · Libra esterlina</option></select></div>"#,
        );
    }
    if cuenta.is_none_or(|c| matches!(c.tipo.as_str(),"banco"|TARJETA_CREDITO)) {
        let atributos=if cuenta.is_none(){r#" data-cb-tipos="banco tarjeta_credito" hidden"#}else{""};
        write!(html,r#"<div class="col-sm-8"{atributos}><label for="cb-banco" class="form-label">Institución financiera</label>
            <input id="cb-banco" name="banco" maxlength="120" value="{}" class="form-control" data-cb-requerido{}>
            </div>"#,e(dato(|c|c.banco.as_deref().unwrap_or(""))),if cuenta.is_some(){" required"}else{" disabled"}).unwrap();
    }
    if cuenta.is_none_or(|c| c.tipo!="caja") {
        let atributos=if cuenta.is_none(){r#" data-cb-tipos="banco tarjeta_credito tarjeta_debito" hidden"#}else{""};
        write!(html,r#"<div class="col-sm-4"{atributos}><label for="cb-digitos" class="form-label">Últimos cuatro dígitos</label>
            <input id="cb-digitos" name="ultimos_digitos" inputmode="numeric" maxlength="4" pattern="[0-9]{{4}}"
            value="{}" class="form-control"{}></div>"#,e(dato(|c|c.digitos.as_deref().unwrap_or(""))),match cuenta {None=>" disabled",Some(c) if c.tipo!="banco"=>" required",_=>""}).unwrap();
    }
    if cuenta.is_none() {
        html.push_str(r#"<div class="col-12" data-cb-tipos="tarjeta_debito" hidden>
          <label class="form-label" for="cb-banco-vinculado">Cuenta bancaria vinculada</label>
          <select id="cb-banco-vinculado" name="id_cuenta_bancaria" class="form-select" data-select2-url="/caja-bancos/cuentas/opciones/banco" data-select2-filtro="moneda" data-select2-min="0" data-select2-placeholder="Buscar cuenta bancaria" data-cb-requerido disabled><option value=""></option></select>
          <div class="form-text">Los consumos descuentan el saldo de esta cuenta bancaria.</div></div>
          <div class="col-12" data-cb-tipos="tarjeta_credito" hidden>
          <label class="form-label" for="cb-pasivo">Cuenta contable de la deuda</label>
          <select id="cb-pasivo" name="id_cuenta_pasivo" class="form-select" data-select2-url="/caja-bancos/cuentas/opciones/pasivos" data-select2-min="0" data-select2-placeholder="Buscar cuenta auxiliar de pasivo" data-cb-requerido disabled><option value=""></option></select>
          <div class="form-text">Selecciona una cuenta de pasivo dedicada a esta tarjeta, con saldo inicial en cero.</div></div>"#);
    } else if let Some(etiqueta)=vinculada {
        write!(html,r#"<div class="col-12"><span class="form-label d-block">{}</span><div class="border rounded bg-body-tertiary p-2">{}</div></div>"#,if cuenta.is_some_and(|c|c.tipo==TARJETA_DEBITO){"Cuenta bancaria vinculada"}else{"Cuenta contable de la deuda"},e(etiqueta)).unwrap();
    }
    if cuenta.is_none_or(|c|c.tipo==TARJETA_CREDITO) {
        let atributos=if cuenta.is_none(){r#" data-cb-tipos="tarjeta_credito" hidden"#}else{""};
        let valor=cuenta.and_then(|c|c.limite_credito).map_or(String::new(),|c|super::super::xml_compra::decimal(c,2));
        write!(html,r#"<div class="col-sm-6"{atributos}><label class="form-label" for="cb-limite">Cupo de crédito (opcional)</label><input id="cb-limite" name="limite_credito" type="number" min="0.01" max="1000000000" step="0.01" class="form-control" value="{valor}"{}><div class="form-text">Importe aprobado por la entidad financiera.</div></div>"#,if cuenta.is_none(){" disabled"}else{""}).unwrap();
    }
    html
}

async fn formulario_cuenta_nueva(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO_CUENTAS, "escribir"),
        false,
        move |db, sesion| {
            let html = formulario(
                "Nueva cuenta",
                CUENTAS,
                CUENTAS,
                &campos_cuenta(None,None),
                "Guardar",
                Some(true),
            );
            sesion.pagina(db, "Nueva cuenta", PERMISO_CUENTAS, &html)
        },
    )
    .await
}

async fn formulario_editar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let Some(id) = id_documento(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO_CUENTAS, "actualizar"),
        false,
        move |db, sesion| {
            let contexto = ambito(db, &sesion)?;
            let cuenta = cuenta(db, &contexto, id, false)?;
            let vinculada:Option<String>=if let Some(banco)=cuenta.id_cuenta_bancaria {
                db.exec_first("SELECT CONCAT(codigo,' · ',nombre) FROM cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND id=?",(contexto.empresa,contexto.sucursal,banco))?
            } else if let Some(pasivo)=cuenta.id_cuenta_pasivo {
                db.exec_first("SELECT CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND id=?",(contexto.empresa,pasivo))?
            } else {None};
            let html = formulario(
                "Editar cuenta",
                CUENTAS,
                &format!("{CUENTAS}/{id}"),
                &campos_cuenta(Some(&cuenta),vinculada.as_deref()),
                "Confirmar",
                Some(cuenta.activo),
            );
            sesion.pagina(db, "Editar cuenta", PERMISO_CUENTAS, &html)
        },
    )
    .await
}

pub(super) fn selector_cuenta(ruta: &str, tipo: &str, titulo: &str) -> String {
    selector(ruta,tipo,titulo,"id_cuenta")
}

pub(super) fn selector(ruta: &str, tipo: &str, titulo: &str, campo: &str) -> String {
    format!(
        r#"<div class="col-sm-6"><label for="cb-{campo}" class="form-label">{titulo}</label>
        <select class="form-select" id="cb-{campo}" name="{campo}" required data-select2-url="{ruta}/opciones/{tipo}"
        data-select2-min="0"><option value="">Seleccionar</option></select></div>"#
    )
}

async fn formulario_abrir(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO_CIERRES, "escribir"),
        false,
        move |db, sesion| {
            let html = formulario(
                "Abrir caja",
                CIERRES,
                CIERRES,
                &selector_cuenta(CIERRES, "caja", "Cuenta"),
                "Guardar",
                None,
            );
            sesion.pagina(db, "Abrir caja", PERMISO_CIERRES, &html)
        },
    )
    .await
}

async fn formulario_cerrar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let Some(id) = id_documento(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO_CIERRES,"actualizar"),false,move |db,sesion| {
        let contexto = ambito(db,&sesion)?;
        let (id_cuenta,cerrado) = cierre(db,&contexto,id)?;
        if cerrado {
            return Err(Error::Conflicto("La caja ya está cerrada."));
        }
        let cuenta = cuenta(db,&contexto,id_cuenta,false)?;
        let campos = format!(r#"<p class="mb-0"><strong>{}</strong> · Saldo en libros {} {}</p>
            <div class="col-sm-6"><label for="cb-contado" class="form-label">Efectivo contado</label>
            <input class="form-control" id="cb-contado" name="efectivo_contado" type="number"
            min="0" max="1000000000" step="0.01" required></div><div class="col-12">
            <label for="cb-observacion" class="form-label">Observación</label>
            <textarea class="form-control" id="cb-observacion" name="observacion" maxlength="500" rows="3"></textarea>
            <div class="form-text">Obligatoria si hay una diferencia. El cierre conserva el saldo del libro.</div></div>"#,
            e(&cuenta.nombre),super::importe_signado(cuenta.saldo as i64),e(&cuenta.moneda));
        let html = formulario("Cerrar caja",CIERRES,&format!("{CIERRES}/{id}/cerrar"),&campos,"Confirmar",None);
        sesion.pagina(db,"Cerrar caja",PERMISO_CIERRES,&html)
    }).await
}

async fn formulario_extracto(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO_EXTRACTOS,"escribir"),false,move |db,sesion| {
        let mut campos = selector_cuenta(EXTRACTOS,"banco","Cuenta");
        campos.push_str(r#"<div class="col-sm-6"><label for="cb-extracto-nombre" class="form-label">Nombre del extracto</label>
            <input id="cb-extracto-nombre" name="nombre" class="form-control" maxlength="160" required></div>
            <div class="col-12"><div class="ficha-adjunto" data-ficha-adjunto>
            <label class="ficha-adjunto-selector"><input id="archivo" type="file" name="archivo" class="visually-hidden" accept=".csv,text/csv"
            data-adjunto-max="2097152" aria-labelledby="archivo-titulo archivo-accion" aria-describedby="archivo-ayuda" required>
            <span class="clientes-icono" aria-hidden="true"><i class="bi bi-file-earmark-spreadsheet"></i></span>
            <span class="ficha-adjunto-texto"><strong id="archivo-titulo">Extracto CSV</strong>
            <small id="archivo-ayuda">Columnas: fecha,referencia,descripcion,importe. Usa AAAA-MM-DD y punto decimal. Los egresos van con signo negativo. Hasta 1.000 líneas.</small></span>
            <span class="ficha-adjunto-accion" id="archivo-accion"><i class="bi bi-upload" aria-hidden="true"></i>Seleccionar CSV</span></label>
            <div class="ficha-adjunto-seleccion" data-adjunto-seleccion hidden>
            <ul class="list-unstyled mb-0" data-adjunto-lista aria-live="polite"></ul>
            <button type="button" class="btn btn-sm btn-outline-secondary" data-adjunto-limpiar>Quitar selección</button>
            </div></div></div>"#);
        let html = formulario("Importar extracto",EXTRACTOS,EXTRACTOS,&campos,"Importar extracto",None);
        sesion.pagina(db,"Importar extracto",PERMISO_EXTRACTOS,&html)
    }).await
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn integra_rutas_de_escritura_con_los_listados_comerciales() {
        let _rutas = super::super::super::http::rutas();
    }

    #[test]
    fn extracto_respeta_importes_referencias_y_formatos_csv() {
        for separador in [',', ';'] {
            let csv = format!(
                "\u{feff}fecha{separador}referencia{separador}descripcion{separador}importe\r\n2026-12-01{separador}a-001{separador}\"Pago{separador} cliente\"{separador}-17.58\r\n"
            );
            let datos = json!({"archivo":{"nombre":"Banco.CSV","base64":STANDARD.encode(csv)}});
            let registros = lineas(&datos, "2026-12-06").unwrap();
            assert_eq!(
                registros[0],
                Linea {
                    fecha: "2026-12-01".into(),
                    referencia: "A-001".into(),
                    descripcion: format!("Pago{separador} cliente"),
                    importe: -1758,
                }
            );
        }
        for importe in ["0", "0.001", "1000000000.01"] {
            let datos = json!({"lineas":[{"fecha":"2026-12-01","referencia":"A","descripcion":"Pago","importe":importe}]});
            assert!(
                matches!(lineas(&datos,"2026-12-06"), Err(Error::CampoAnidado(campo,_)) if campo=="lineas.0.importe")
            );
        }
    }
}
