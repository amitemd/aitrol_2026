use std::{collections::HashSet, fmt::Write};

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Map, Value, json};

use super::{cifrado::CifradoClinico, consulta, persistencia::DatosClinicos, registro, valoracion};
use crate::{
    modulos::configuracion::{
        administracion::{self, Acceso, Error, Sesion},
        importaciones::identificador,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const PERMISO: &str = "ambulatorio.ficha";
const PARENTESCOS: &[&str] = &[
    "Padre",
    "Madre",
    "Hermano",
    "Hermana",
    "Hijo",
    "Hija",
    "Abuelo paterno",
    "Abuela paterna",
    "Abuelo materno",
    "Abuela materna",
    "Tío",
    "Tía",
    "Medio hermano",
    "Media hermana",
    "Primo/a",
    "Sobrino/a",
    "Nieto/a",
    "Otro familiar",
    "Hermano/a",
    "Hijo/a",
    "Tío/a",
];
const SITUACIONES: &[(&str, &str)] = &[
    ("actual", "La tiene actualmente"),
    ("pasada", "La tuvo"),
    ("desconocida", "Se desconoce"),
];

pub(super) fn rutas() -> Router<Estado> {
    Router::new().route(
        "/ambulatorio/turnos/{turno}/antecedentes/{categoria}",
        get(editar).post(guardar),
    )
}

fn categoria(clave: &str) -> Result<(&'static str, &'static str), Error> {
    registro::CATEGORIAS
        .iter()
        .copied()
        .find(|(codigo, _)| *codigo == clave)
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn autorizar(db: &mut Conexion, s: &Sesion, turno: u64) -> Result<(), Error> {
    if !s.cuenta.permiso("ambulatorio.index", "leer") || !s.cuenta.permiso(PERMISO, "escribir") {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    let (estado, profesional): (String, u64) = db
        .exec_first(
            "SELECT estado,id_profesional FROM amb_turnos WHERE id_empresa=? AND id=?",
            (s.empresa, turno),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    if (!s.cuenta.usuario.administrador && profesional != s.cuenta.usuario.id)
        || !registro::permitido("antecedentes", &estado)
    {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(())
}

fn actuales(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    turno: u64,
) -> Result<Vec<(u64, String, Value)>, Error> {
    DatosClinicos(db)
        .antecedentes(empresa, turno)?
        .into_iter()
        .map(|(id, categoria, contenido)| {
            Ok((
                id,
                categoria,
                cifrado.abrir(&contenido).map_err(|_| Error::Base)?,
            ))
        })
        .collect()
}

async fn editar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((turno, clave)): Path<(u64, String)>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),false,move|db,s|{
        let (clave,titulo)=categoria(&clave)?;
        autorizar(db,&s,turno)?;
        let cifrado=cifrado.as_deref().ok_or(Error::Base)?;
        let datos=actuales(db,cifrado,s.empresa,turno)?;
        let (revision,actual)=datos.iter().find(|(_,categoria,_)|categoria==clave).map_or((0,Value::Null),|(id,_,datos)|(*id,datos.clone()));
        let contenido=formulario(turno,clave,titulo,revision,&actual)?;
        let respuesta=if s.json{
            Json(json!({"formulario":contenido,"revision":revision,"actual":actual})).into_response()
        }else{
            let html=format!(r#"{}<section class="amb-panel"><header class="amb-panel-head"><h1>{titulo}</h1><a class="amb-btn" href="/ambulatorio/turnos/{turno}">Volver a la ficha</a></header>{contenido}</section></main></div>"#,super::vista::cabecera_agenda(&s.cuenta.nombre,s.cuenta.permiso("hospitalizacion.index","leer")));
            super::vista::documento(titulo,html).into_response()
        };
        Ok(([(header::CACHE_CONTROL,"private, no-store")],respuesta).into_response())
    }).await
}

fn formulario(
    turno: u64,
    clave: &str,
    titulo: &str,
    revision: u64,
    actual: &Value,
) -> Result<String, Error> {
    let id = identificador().ok_or(Error::Base)?;
    let mut html = format!(
        r#"<form class="amb-form" data-antecedente-categoria data-categoria="{clave}" method="post" action="/ambulatorio/turnos/{turno}/antecedentes/{clave}"><input type="hidden" name="revision" value="{revision}"><input type="hidden" name="clave" value="{id}"><h2>{titulo}</h2>"#
    );
    let seleccion = actual["amb_seleccion"].as_object();
    if let Some(catalogo) = valoracion::catalogo_antecedentes(clave) {
        for (grupo, opciones) in catalogo {
            write!(
                html,
                "<fieldset class=\"hosp-triaje-grupo\"><legend>{}</legend>",
                e(grupo)
            )
            .unwrap();
            for opcion in opciones.as_array().into_iter().flatten() {
                let nombre = opcion["nombre"].as_str().unwrap_or_default();
                let datos = seleccion
                    .and_then(|s| s.get(nombre))
                    .unwrap_or(&Value::Null);
                fila(
                    &mut html,
                    clave,
                    nombre,
                    false,
                    datos,
                    opcion["requiere_detalle"].as_bool() == Some(true),
                );
            }
            html.push_str("</fieldset>");
        }
    }
    if matches!(clave, "familiares" | "patologicos") {
        html.push_str(r#"<fieldset class="hosp-triaje-grupo"><legend>Otros diagnósticos CIE-10</legend><div data-antecedente-cie-lista>"#);
        if let Some(seleccion) = seleccion {
            for (codigo, datos) in seleccion
                .iter()
                .filter(|(_, datos)| datos["codigo"].is_string())
            {
                fila(&mut html, clave, codigo, true, datos, false);
            }
        }
        html.push_str(r#"</div><button type="button" class="amb-btn" data-antecedente-cie-agregar>Agregar diagnóstico por código</button><template data-antecedente-cie-plantilla>"#);
        fila(&mut html, clave, "", true, &Value::Null, false);
        html.push_str("</template></fieldset>");
    }
    write!(html,r#"<label>Observación<textarea name="amb_observacion" maxlength="4000" rows="4">{}</textarea></label><div data-antecedente-estado role="status"></div><button class="amb-btn amb-primary" type="submit">Guardar antecedentes</button></form>"#,e(actual["amb_observacion"].as_str().or_else(||actual["amb_detalle"].as_str()).unwrap_or_default())).unwrap();
    Ok(html)
}

fn fila(
    html: &mut String,
    categoria: &str,
    nombre: &str,
    codigo: bool,
    datos: &Value,
    obligatorio: bool,
) {
    let elegido = datos.is_object();
    html.push_str(r#"<div class="amb-record" data-antecedente-item>"#);
    if codigo {
        write!(html,r#"<label class="amb-checkbox"><input type="checkbox" data-antecedente-seleccion {}> Diagnóstico CIE-10</label><label>Código<input data-antecedente-codigo value="{}" maxlength="12" placeholder="Ej. E11"></label>"#,if elegido{"checked"}else{""},e(nombre)).unwrap();
    } else {
        write!(
            html,
            r#"<label class="amb-checkbox"><input type="checkbox" data-antecedente-seleccion value="{}" {}> {}</label>"#,
            e(nombre),
            if elegido { "checked" } else { "" },
            e(nombre)
        )
        .unwrap();
    }
    write!(html,r#"<div data-antecedente-campos {}><label>Detalle<input data-antecedente-detalle maxlength="250" {} value="{}"></label>"#,if elegido{""}else{"hidden"},if obligatorio{"data-detalle-requerido"}else{""},e(datos["detalle"].as_str().unwrap_or_default())).unwrap();
    if categoria == "patologicos" {
        write!(html,r#"<label class="amb-checkbox"><input type="checkbox" data-antecedente-paciente {}> Corresponde al paciente</label>"#,if datos["paciente"].as_bool()!=Some(false){"checked"}else{""}).unwrap();
    }
    if matches!(categoria, "familiares" | "patologicos") {
        html.push_str(r#"<div data-antecedente-familiares><label>Parentescos<select data-antecedente-parentescos multiple size="4">"#);
        for p in PARENTESCOS {
            let elegido = datos["parentescos"]
                .as_array()
                .is_some_and(|lista| lista.iter().any(|a| a.as_str() == Some(*p)));
            write!(
                html,
                r#"<option value="{}" {}>{}</option>"#,
                e(p),
                if elegido { "selected" } else { "" },
                e(p)
            )
            .unwrap();
        }
        html.push_str("</select></label>");
        for p in PARENTESCOS {
            let familiar = &datos["familiares"][*p];
            let elegido = datos["parentescos"]
                .as_array()
                .is_some_and(|lista| lista.iter().any(|a| a.as_str() == Some(*p)));
            write!(html,r#"<div class="hosp-form-grid" data-antecedente-familiar="{}" {}><strong>{}</strong><label>Referencia<input data-familiar-referencia maxlength="80" value="{}"></label><label>Situación<select data-familiar-situacion><option value="">Sin dato</option>"#,e(p),if elegido{""}else{"hidden"},e(p),e(familiar["referencia"].as_str().unwrap_or_default())).unwrap();
            for (codigo, titulo) in SITUACIONES {
                write!(
                    html,
                    r#"<option value="{codigo}" {}>{titulo}</option>"#,
                    if familiar["situacion"].as_str() == Some(*codigo) {
                        "selected"
                    } else {
                        ""
                    }
                )
                .unwrap();
            }
            write!(html,r#"</select></label><label>Edad al diagnóstico<input type="number" min="0" max="130" data-familiar-edad value="{}"></label><label>Nota<input data-familiar-nota maxlength="300" value="{}"></label></div>"#,familiar["edad_diagnostico"].as_u64().map(|n|n.to_string()).unwrap_or_default(),e(familiar["nota"].as_str().unwrap_or_default())).unwrap();
        }
        html.push_str("</div>");
    }
    html.push_str("</div></div>");
}

fn contenido(
    db: &mut Conexion,
    clave: &str,
    datos: &Value,
) -> Result<(Value, String, String), Error> {
    let error = || {
        Error::Campo(
            "amb_seleccion",
            "Revisa los diagnósticos, detalles y parentescos seleccionados.",
        )
    };
    let observacion = registro::texto(datos, "amb_observacion", 4000, false)
        .map_err(|_| {
            Error::Campo(
                "amb_observacion",
                "La observación admite hasta 4000 caracteres.",
            )
        })?
        .unwrap_or_default()
        .to_uppercase();
    let vacio = Vec::new();
    let items = if datos["amb_seleccion"].is_null() {
        &vacio
    } else {
        datos["amb_seleccion"]
            .as_array()
            .filter(|a| a.len() <= 80)
            .ok_or_else(error)?
    };
    let catalogo = valoracion::catalogo_antecedentes(clave);
    let pat = clave == "patologicos";
    let fam = clave == "familiares";
    let mut seleccion = Map::new();
    let mut lineas = Vec::new();
    for item in items {
        let objeto = item
            .as_object()
            .filter(|o| {
                o.keys().all(|k| {
                    matches!(
                        k.as_str(),
                        "nombre" | "codigo" | "detalle" | "paciente" | "parentescos" | "familiares"
                    )
                })
            })
            .ok_or_else(error)?;
        let (nombre, codigo, obligatorio) = if let Some(codigo) = item["codigo"].as_str() {
            if !(pat || fam) || objeto.contains_key("nombre") || codigo.len() > 12 {
                return Err(error());
            }
            let descripcion = consulta::describir(db, &[codigo])?
                .into_iter()
                .next()
                .ok_or_else(error)?
                .1;
            (descripcion, Some(codigo), false)
        } else {
            if !item["codigo"].is_null() {
                return Err(error());
            }
            let nombre = item["nombre"].as_str().ok_or_else(error)?;
            let opcion = catalogo
                .into_iter()
                .flat_map(|c| c.values())
                .flat_map(|v| v.as_array().into_iter().flatten())
                .find(|v| v["nombre"].as_str() == Some(nombre))
                .ok_or_else(error)?;
            (
                nombre.to_owned(),
                None,
                opcion["requiere_detalle"].as_bool() == Some(true),
            )
        };
        let detalle = registro::texto(item, "detalle", 250, obligatorio)
            .map_err(|_| error())?
            .unwrap_or_default()
            .to_uppercase();
        let parentescos = if item["parentescos"].is_null() {
            Vec::new()
        } else {
            item["parentescos"]
                .as_array()
                .ok_or_else(error)?
                .iter()
                .map(|p| {
                    p.as_str()
                        .filter(|p| PARENTESCOS.contains(p))
                        .ok_or_else(error)
                })
                .collect::<Result<Vec<_>, _>>()?
        };
        if parentescos.iter().collect::<HashSet<_>>().len() != parentescos.len()
            || (!pat && !fam && !parentescos.is_empty())
            || (!pat && objeto.contains_key("paciente"))
        {
            return Err(error());
        }
        let paciente = if pat {
            if item["paciente"].is_null() {
                true
            } else {
                administracion::bandera(&item["paciente"]).ok_or_else(error)?
            }
        } else {
            false
        };
        if (fam && parentescos.is_empty()) || (pat && paciente != parentescos.is_empty()) {
            return Err(error());
        }
        let mut familiares = Map::new();
        let mut registrados = HashSet::new();
        if !item["familiares"].is_null() {
            if !pat && !fam {
                return Err(error());
            }
            for familiar in item["familiares"]
                .as_array()
                .filter(|a| a.len() <= PARENTESCOS.len())
                .ok_or_else(error)?
            {
                familiar
                    .as_object()
                    .filter(|c| {
                        c.keys().all(|k| {
                            matches!(
                                k.as_str(),
                                "parentesco"
                                    | "referencia"
                                    | "situacion"
                                    | "edad_diagnostico"
                                    | "nota"
                            )
                        })
                    })
                    .ok_or_else(error)?;
                let p = familiar["parentesco"]
                    .as_str()
                    .filter(|p| parentescos.contains(p) && registrados.insert(*p))
                    .ok_or_else(error)?;
                let mut ficha = Map::new();
                for (campo, max) in [("referencia", 80), ("nota", 300)] {
                    if let Some(texto) =
                        registro::texto(familiar, campo, max, false).map_err(|_| error())?
                    {
                        ficha.insert(campo.into(), json!(texto.to_uppercase()));
                    }
                }
                if let Some(situacion) = familiar["situacion"].as_str().filter(|s| !s.is_empty()) {
                    if !SITUACIONES.iter().any(|(c, _)| *c == situacion) {
                        return Err(error());
                    }
                    ficha.insert("situacion".into(), json!(situacion));
                }
                if !familiar["edad_diagnostico"].is_null() {
                    let edad = administracion::entero(&familiar["edad_diagnostico"])
                        .filter(|e| *e <= 130)
                        .ok_or_else(error)?;
                    ficha.insert("edad_diagnostico".into(), json!(edad));
                }
                if !ficha.is_empty() {
                    familiares.insert(p.into(), Value::Object(ficha));
                }
            }
        }
        let llave = codigo.unwrap_or(&nombre);
        if seleccion.contains_key(llave) {
            return Err(error());
        }
        let mut valor = json!({"detalle":detalle,"parentescos":parentescos});
        if let Some(codigo) = codigo {
            valor["codigo"] = json!(codigo);
            valor["nombre"] = json!(nombre);
        }
        if pat && !paciente {
            valor["paciente"] = json!(false);
        }
        let mut linea = nombre.to_uppercase();
        if let Some(codigo) = codigo {
            linea = format!("{codigo} · {linea}");
        }
        if pat && !paciente {
            linea.push_str(" · ANTECEDENTE FAMILIAR");
        }
        if !parentescos.is_empty() {
            linea.push_str(&format!(" · {}", parentescos.join(", ").to_uppercase()));
        }
        if !detalle.is_empty() {
            linea.push_str(&format!(" · {detalle}"));
        }
        lineas.push(linea);
        for (p, ficha) in &familiares {
            let mut resumen = vec![p.to_uppercase()];
            for campo in ["referencia", "situacion", "nota"] {
                if let Some(texto) = ficha[campo].as_str() {
                    resumen.push(if campo == "situacion" {
                        SITUACIONES
                            .iter()
                            .find(|(c, _)| *c == texto)
                            .unwrap()
                            .1
                            .to_uppercase()
                    } else {
                        texto.to_owned()
                    });
                }
            }
            if let Some(edad) = ficha["edad_diagnostico"].as_u64() {
                resumen.push(format!("DIAGNÓSTICO A LOS {edad} AÑOS"));
            }
            if resumen.len() > 1 {
                lineas.push(resumen.join(" · "));
            }
        }
        if !familiares.is_empty() {
            valor["familiares"] = Value::Object(familiares);
        }
        seleccion.insert(llave.to_owned(), valor);
    }
    if !observacion.is_empty() {
        lineas.push(observacion.clone());
    }
    let detalle = lineas.join("\n");
    let seleccion = if seleccion.is_empty() {
        json!([])
    } else {
        Value::Object(seleccion)
    };
    Ok((seleccion, detalle, observacion))
}

async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((turno, clave)): Path<(u64, String)>,
    solicitud: Request,
) -> Response {
    let datos = match administracion::datos(solicitud).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado,headers,Acceso::Lectura(PERMISO),true,move|db,s|{
        let (clave,_)=categoria(&clave)?;
        autorizar(db,&s,turno)?;
        let cifrado=cifrado.as_deref().ok_or(Error::Base)?;
        let (seleccion,detalle,observacion)=contenido(db,clave,&datos)?;
        let solicitud=registro::Solicitud::leer(json!({"tipo_registro":"antecedentes","categoria":clave,"revision":datos["revision"],"clave":datos["clave"],"amb_detalle":observacion}))
            .map_err(error_clinico)?.con_seleccion(seleccion,detalle);
        registro::guardar(db,cifrado,s.empresa,turno,s.cuenta.usuario.id,s.cuenta.usuario.administrador,false,solicitud).map_err(error_clinico)?;
        let actuales=actuales(db,cifrado,s.empresa,turno)?;
        let actuales=actuales.into_iter().map(|(_,clave,datos)|(clave,datos)).collect::<Vec<_>>();
        let mut html=String::new();
        super::ficha::antecedentes_paciente(&mut html,turno,&actuales,true);
        Ok(([(header::CACHE_CONTROL,"private, no-store")],Json(json!({"antecedentes":html,"destino":format!("/ambulatorio/turnos/{turno}?panel=antecedentes#panel-clinico")}))).into_response())
    }).await
}

fn error_clinico(error: consulta::Error) -> Error {
    match error {
        consulta::Error::Campo(campo, mensaje) => Error::Campo(campo, mensaje),
        consulta::Error::NoEncontrado => Error::Estado(StatusCode::NOT_FOUND),
        consulta::Error::Responsable => Error::Estado(StatusCode::FORBIDDEN),
        _ => Error::Base,
    }
}
