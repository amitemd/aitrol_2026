use std::{collections::HashMap, fmt::Write};

use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use mysql::{Params, Value};
use serde_json::{Value as Datos, json};

use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        panel::infraestructura::{Cuenta, fecha},
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar,
};

use super::hospital::{FICHA, RECEPCION, exigir, id_valido, texto, texto_mayusculo};

const CAMPOS: [(&str, &str); 8] = [
    (
        "identificación",
        "p.id_tipo_identificacion IS NULL OR NULLIF(TRIM(p.identificacion), '') IS NULL",
    ),
    ("nombres", "NULLIF(TRIM(p.nombre), '') IS NULL"),
    (
        "apellidos",
        "COALESCE(NULLIF(TRIM(p.apellido), ''), NULLIF(TRIM(p.primer_apellido), ''), NULLIF(TRIM(p.segundo_apellido), '')) IS NULL",
    ),
    (
        "fecha de nacimiento",
        "p.fecha_nacimiento IS NULL OR p.fecha_nacimiento > CURRENT_DATE",
    ),
    (
        "teléfono o celular",
        "COALESCE(NULLIF(TRIM(p.telefono), ''), NULLIF(TRIM(p.celular), '')) IS NULL",
    ),
    ("correo electrónico", "NULLIF(TRIM(p.email), '') IS NULL"),
    ("dirección", "NULLIF(TRIM(p.direccion), '') IS NULL"),
    ("ciudad", "p.id_ciudad IS NULL"),
];

// La identificación se comprueba al admitir al paciente en el directorio compartido.
const EDITABLES: [(u8, &str, &str, &str, &str, usize); 8] = [
    (1, "hosp_nombre", "nombre", "Nombres", "text", 100),
    (2, "hosp_apellido", "apellido", "Apellidos", "text", 100),
    (
        3,
        "hosp_nacimiento",
        "fecha_nacimiento",
        "Fecha de nacimiento",
        "date",
        10,
    ),
    (4, "hosp_telefono", "telefono", "Teléfono", "tel", 100),
    (4, "hosp_celular", "celular", "Celular", "tel", 100),
    (5, "hosp_email", "email", "Correo electrónico", "email", 500),
    (6, "hosp_direccion", "direccion", "Dirección", "text", 255),
    (7, "hosp_ciudad", "id_ciudad", "Ciudad", "select", 0),
];

pub(super) fn entradas(db: &mut Conexion, mascara: u8) -> mysql::Result<String> {
    let mut html = String::new();
    for (indice, entrada, _, etiqueta, tipo, limite) in EDITABLES {
        if mascara & (1 << indice) == 0 {
            continue;
        }
        write!(html, r#"<label data-filiacion-campo="{indice}">{etiqueta}"#).unwrap();
        if tipo == "select" {
            write!(
                html,
                r#"<select name="{entrada}"><option value="">Selecciona una ciudad</option>"#
            )
            .unwrap();
            let ciudades: Vec<(u64, String)> = db.exec("SELECT c.id, CONCAT_WS(' · ',c.nombre,p.nombre)
                FROM ciudades c JOIN provincias p ON p.id=c.id_provincia ORDER BY c.nombre,p.nombre,c.id", ())?;
            for (id, nombre) in ciudades {
                write!(
                    html,
                    r#"<option value="{id}">{}</option>"#,
                    escapar(&nombre)
                )
                .unwrap();
            }
            html.push_str("</select>");
        } else {
            write!(
                html,
                r#"<input type="{tipo}" name="{entrada}" maxlength="{limite}" autocomplete="off">"#
            )
            .unwrap();
        }
        html.push_str("</label>");
    }
    Ok(html)
}

pub(super) fn completar(
    db: &mut Conexion,
    persona: u64,
    actor: u64,
    datos: &Datos,
) -> Result<(u8, bool), Error> {
    let consulta = format!(
        "SELECT {} FROM personas p WHERE p.id=? FOR UPDATE",
        faltantes_sql()
    );
    let actual = db
        .exec_first::<u64, _>(&consulta, (persona,))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))? as u8;
    let mut asignaciones = Vec::new();
    let mut parametros = Vec::new();
    for (indice, entrada, columna, _, tipo, limite) in EDITABLES {
        if actual & (1 << indice) == 0 {
            continue;
        }
        let valor = match tipo {
            "select" => match id_valido(&datos[entrada], entrada)? {
                Some(id)
                    if db
                        .exec_first::<u64, _>("SELECT id FROM ciudades WHERE id=?", (id,))?
                        .is_some() =>
                {
                    id.into()
                }
                Some(_) => {
                    return Err(Error::Campo(entrada, "Selecciona una ciudad del catálogo."));
                }
                None => continue,
            },
            "date" => {
                let Some(valor) = texto(datos, entrada, limite)? else {
                    continue;
                };
                if !aitrol::fiscal::fecha_iso_valida(valor)
                    || valor < "1000-01-01"
                    || valor > fecha(db)?.0.as_str()
                {
                    return Err(Error::Campo(
                        entrada,
                        "Ingresa una fecha de nacimiento válida.",
                    ));
                }
                valor.into()
            }
            "email" => {
                let Some(valor) = texto(datos, entrada, limite)? else {
                    continue;
                };
                if !super::aplicacion::correo_valido(valor) {
                    return Err(Error::Campo(entrada, "Revisa el correo electrónico."));
                }
                valor.into()
            }
            _ if indice == 1 || indice == 2 => {
                let Some(valor) = texto_mayusculo(datos, entrada, limite)? else {
                    continue;
                };
                valor.into()
            }
            _ => {
                let Some(valor) = texto(datos, entrada, limite)? else {
                    continue;
                };
                valor.into()
            }
        };
        let expresion = if tipo == "date" {
            "CAST(? AS DATE)"
        } else {
            "?"
        };
        asignaciones.push(format!("{columna}={expresion}"));
        parametros.push(valor);
    }
    if asignaciones.is_empty() {
        return Ok((actual, false));
    }
    let actualizado = marca(db);
    parametros.extend([actor.into(), persona.into()]);
    db.exec_drop(
        &format!(
            "UPDATE personas SET {},id_usuario_modificacion=?,updated_at={actualizado} WHERE id=?",
            asignaciones.join(",")
        ),
        Params::Positional(parametros),
    )?;
    let faltantes = db
        .exec_first::<u64, _>(&consulta, (persona,))?
        .ok_or(Error::Base)? as u8;
    Ok((faltantes, true))
}

pub(super) fn puede_turno(cuenta: &Cuenta, profesional: u64, estado: &str) -> bool {
    (cuenta.usuario.administrador || cuenta.usuario.id == profesional)
        && matches!(estado, "espera" | "atencion" | "atendido")
        && (cuenta.permiso("ambulatorio.ficha", "escribir")
            || cuenta.permiso("ambulatorio.ficha", "actualizar"))
}

fn puede_estancia(sesion: &Sesion, unidad: &str, activa: bool) -> bool {
    let servicio = super::servicios::permiso(if unidad == "quirofano" {
        "cirugia"
    } else {
        unidad
    });
    activa
        && sesion.cuenta.permiso(FICHA, "leer")
        && ((sesion.cuenta.permiso(RECEPCION, "leer")
            && sesion.cuenta.permiso(RECEPCION, "escribir"))
            || (sesion.cuenta.permiso(&servicio, "leer")
                && sesion.cuenta.permiso(&servicio, "actualizar")))
}

pub(super) fn aviso_estancia(
    db: &mut Conexion,
    sesion: &Sesion,
    id: u64,
    unidad: &str,
    activa: bool,
) -> mysql::Result<String> {
    let faltantes = de_estancia(db, sesion.empresa, id)?;
    let edicion = puede_estancia(sesion, unidad, activa)
        .then(|| format!("/hospital/estancias/{id}/datos-personales"));
    aviso_con_edicion(db, faltantes, edicion.as_deref())
}

pub(super) fn aviso_con_edicion(
    db: &mut Conexion,
    faltantes: Option<u8>,
    ruta: Option<&str>,
) -> mysql::Result<String> {
    let estado = aviso(faltantes, false);
    let (Some(mascara), Some(ruta)) = (faltantes.filter(|valor| valor & !1 != 0), ruta) else {
        return Ok(estado);
    };
    let campos = entradas(db, mascara)?;
    Ok(format!(
        r#"<section class="amb-filiacion-caso" data-filiacion-caso>{estado}
        <details data-filiacion-editor><summary>Completar datos personales</summary>
        <form class="amb-form" method="post" action="{ruta}" data-filiacion-guardar>
            <div class="amb-filiacion-formulario">{campos}</div>
            <button class="amb-btn amb-small" type="submit">Guardar datos personales</button>
        </form></details><p role="status" data-filiacion-mensaje hidden></p></section>"#
    ))
}

pub(super) async fn guardar_estancia(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(estado,headers,Acceso::Lectura(FICHA),true,move |db,sesion| {
        exigir(&sesion,FICHA,"leer")?;
        let (faltantes, cambio) = transaccion_empresa(db,sesion.empresa,|db| {
            let (persona,unidad,activa): (u64,String,bool) = db.exec_first(
                "SELECT id_persona,unidad,egreso_at IS NULL FROM hosp_estancias WHERE id_empresa=? AND id=? FOR UPDATE",
                (sesion.empresa,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if !puede_estancia(&sesion,&unidad,activa) { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
            completar(db,persona,sesion.cuenta.usuario.id,&datos)
        })?;
        Ok(responder(&sesion,&format!("/hospital/estancias/{id}"),faltantes,cambio))
    }).await
}

pub(super) async fn guardar_turno(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(respuesta) => return respuesta,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura("ambulatorio.ficha"),
        true,
        move |db, sesion| {
            if !sesion.cuenta.permiso("ambulatorio.index", "leer") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let (faltantes, cambio) = transaccion_empresa(db, sesion.empresa, |db| {
                let (persona, profesional, estado): (u64, u64, String) = db
                    .exec_first(
                        "SELECT a.id_persona,t.id_profesional,t.estado FROM amb_turnos t
                 JOIN amb_pacientes a ON a.id=t.id_paciente AND a.id_empresa=t.id_empresa
                 WHERE t.id_empresa=? AND t.id=? FOR UPDATE",
                        (sesion.empresa, id),
                    )?
                    .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
                if !puede_turno(&sesion.cuenta, profesional, &estado) {
                    return Err(Error::Estado(StatusCode::FORBIDDEN));
                }
                completar(db, persona, sesion.cuenta.usuario.id, &datos)
            })?;
            Ok(responder(
                &sesion,
                &format!("/ambulatorio/turnos/{id}"),
                faltantes,
                cambio,
            ))
        },
    )
    .await
}

pub(super) async fn actualizar_contacto(State(estado):State<Estado>,headers:HeaderMap,Path(id):Path<u64>,request:Request)->Response{
    let datos=match administracion::datos(request).await{Ok(d)=>d,Err(r)=>return r};
    administracion::ejecutar(estado,headers,Acceso::Permiso("ambulatorio.ficha","escribir"),true,move|db,sesion|{
        if !sesion.cuenta.permiso("ambulatorio.index","leer")||!sesion.cuenta.permiso("ambulatorio.ficha","leer"){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let mut valores=Vec::new();
        for (campo,maximo) in [("telefono",30),("celular",30),("email",254),("direccion",255),("referencia",255)] {
            if datos.get(campo).is_none(){return Err(Error::Campo(campo,"Envía el dato de contacto, incluso si está vacío."));}
            let valor=texto(&datos,campo,maximo)?;
            if campo=="email"&&valor.is_some_and(|v|!super::aplicacion::correo_valido(v)){return Err(Error::Campo("email","Revisa el correo electrónico."));}
            valores.push(valor.map(str::to_owned).into());
        }
        transaccion_empresa(db,sesion.empresa,|db|{
            let (persona,profesional):(u64,u64)=db.exec_first("SELECT a.id_persona,t.id_profesional FROM amb_turnos t JOIN amb_pacientes a ON a.id=t.id_paciente AND a.id_empresa=t.id_empresa WHERE t.id_empresa=? AND t.id=? FOR UPDATE",(sesion.empresa,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            if !sesion.cuenta.usuario.administrador&&sesion.cuenta.usuario.id!=profesional{return Err(Error::Estado(StatusCode::FORBIDDEN));}
            db.exec_first::<u64,_>("SELECT id FROM personas WHERE id=? FOR UPDATE",(persona,))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            valores.extend([sesion.cuenta.usuario.id.into(),persona.into()]);
            let actualizado=marca(db);
            db.exec_drop(&format!("UPDATE personas SET telefono=?,celular=?,email=?,direccion=?,referencia=?,id_usuario_modificacion=?,updated_at={actualizado} WHERE id=?"),Params::Positional(valores))?;
            Ok(())
        })?;
        Ok(if sesion.json {Json(json!({"message":"Contacto del paciente actualizado."})).into_response()}else{Redirect::to(&format!("/ambulatorio/turnos/{id}?contacto=1")).into_response()})
    }).await
}

fn responder(sesion: &Sesion, ruta: &str, mascara: u8, cambio: bool) -> Response {
    if sesion.json {
        ([(header::CACHE_CONTROL,"private, no-store")], Json(json!({
            "message": if cambio {"Datos personales guardados."} else {"La ficha ya contiene los datos enviados o faltan datos por ingresar."},
            "mascara": mascara, "faltantes": campos_faltantes(mascara),
        }))).into_response()
    } else {
        Redirect::to(ruta).into_response()
    }
}

/// Se consulta sobre el alias de Personas de las listas y fichas clínicas.
pub(super) fn faltantes_sql() -> String {
    CAMPOS
        .iter()
        .enumerate()
        .map(|(indice, (_, condicion))| {
            format!("CASE WHEN {condicion} THEN {} ELSE 0 END", 1 << indice)
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

pub(super) fn de_estancia(db: &mut Conexion, empresa: u64, id: u64) -> mysql::Result<Option<u8>> {
    db.exec_first::<u64, _>(
        format!(
            "SELECT {} FROM hosp_estancias e JOIN personas p ON p.id=e.id_persona
        WHERE e.id_empresa=? AND e.id=?",
            faltantes_sql()
        ),
        (empresa, id),
    )
    .map(|fila| fila.map(|faltantes| faltantes as u8))
}

pub(super) fn de_turnos(
    db: &mut Conexion,
    empresa: u64,
    turnos: impl IntoIterator<Item = u64>,
) -> mysql::Result<HashMap<u64, u8>> {
    let mut parametros: Vec<Value> = vec![empresa.into()];
    parametros.extend(turnos.into_iter().map(Value::from));
    if parametros.len() == 1 {
        return Ok(HashMap::new());
    }
    let marcas = vec!["?"; parametros.len() - 1].join(",");
    let filas: Vec<(u64, u8)> = db.exec(
        format!(
            "SELECT t.id,{} FROM amb_turnos t
        JOIN amb_pacientes a ON a.id=t.id_paciente AND a.id_empresa=t.id_empresa
        JOIN personas p ON p.id=a.id_persona WHERE t.id_empresa=? AND t.id IN ({marcas})",
            faltantes_sql()
        ),
        Params::Positional(parametros),
    )?;
    Ok(filas.into_iter().collect())
}

pub(super) fn de_turno(db: &mut Conexion, empresa: u64, turno: u64) -> mysql::Result<Option<u8>> {
    Ok(de_turnos(db, empresa, [turno])?.remove(&turno))
}

pub(super) fn campos_faltantes(faltantes: u8) -> Vec<&'static str> {
    CAMPOS
        .iter()
        .enumerate()
        .filter_map(|(indice, (nombre, _))| ((faltantes & (1 << indice)) != 0).then_some(*nombre))
        .collect()
}

pub(super) fn aviso(faltantes: Option<u8>, compacto: bool) -> String {
    let Some(faltantes) = faltantes else {
        return String::new();
    };
    let icono = super::vista::icono(if faltantes == 0 {
        "check-circle"
    } else {
        "exclamation-circle"
    });
    if faltantes == 0 {
        return format!(
            r#"<span class="amb-filiacion-estado amb-filiacion-estado--completa">{icono} Datos personales completos</span>"#
        );
    }
    let campos = campos_faltantes(faltantes);
    let detalle = campos.join(", ");
    if compacto {
        let titulo = if campos.len() == 1 {
            "Falta 1 dato personal".to_owned()
        } else {
            format!("Faltan {} datos personales", campos.len())
        };
        return format!(
            r#"<details class="amb-filiacion-estado"><summary>{icono} {titulo}</summary><p>{detalle}</p></details>"#
        );
    }
    format!(
        r#"<aside class="amb-filiacion-estado" aria-label="Datos personales incompletos">{icono}
        <div><strong>Datos personales incompletos</strong><p>Pendiente de registrar o revisar: {detalle}.</p></div></aside>"#
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_aviso_distingue_ficha_completa_incompleta_y_estado_no_disponible() {
        assert!(aviso(None, false).is_empty());
        assert!(aviso(Some(0), true).contains("Datos personales completos"));
        let solo_fecha = aviso(Some(1 << 3), true);
        assert!(solo_fecha.contains("Falta 1 dato") && solo_fecha.contains("fecha de nacimiento"));
        assert!(!solo_fecha.contains("dirección"));
        let varios = aviso(Some((1 << 4) | (1 << 7)), false);
        assert!(
            varios.contains("Datos personales incompletos")
                && varios.contains("teléfono o celular, ciudad")
        );
    }
}
