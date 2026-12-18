use super::*;
use crate::modulos::{
    clientes::{archivos, presentacion::adjunto_ficha},
    panel::imagenes,
};
use crate::vista_acceso::escapar as e;
use std::{
    fmt::Write,
    path::{Path as Ruta, PathBuf},
};

const DIRECTORIO: &str = "rrhh/empleados";
const FOTOS: &str = "rrhh/fotos";
const PERMISO: &str = "rrhh.empleados.index";
pub(super) const NIVELES: &[(&str, &str)] = &[
    ("primaria", "Educación básica"),
    ("secundaria", "Bachillerato"),
    ("tecnica", "Técnico"),
    ("tecnologica", "Tecnológico"),
    ("tercer_nivel", "Tercer nivel"),
    ("cuarto_nivel", "Cuarto nivel"),
    ("doctorado", "Doctorado"),
    ("otro", "Otro"),
];
const FORMACION: &[(&str, &str)] = &[
    ("titulo", "Títulos profesionales"),
    ("diploma", "Diplomas y certificados"),
    ("capacitacion", "Capacitaciones y cursos"),
];
const PERSONALES: &[(&str, &str)] = &[
    ("cedula", "Cédula de identidad"),
    ("pasaporte", "Pasaporte"),
    ("licencia", "Licencia de conducir"),
    ("ruc", "RUC"),
    ("otro", "Otros documentos personales"),
];

pub(super) type Adjunto = (&'static str, archivos::Archivo);

pub(super) fn archivo_foto(datos: &Value) -> Result<Option<archivos::Archivo>, Response> {
    datos
        .get("foto")
        .filter(|v| !v.is_null())
        .map(|v| archivos::archivo(v, true))
        .transpose()
}

pub(super) fn ruta_foto(raiz: &Ruta, foto: &str) -> Option<PathBuf> {
    imagenes::ruta_segura(raiz, FOTOS, foto)
}

pub(super) fn adjuntos(datos: &Value) -> Result<Vec<Adjunto>, Response> {
    let mut resultado = Vec::new();
    for (categoria, _) in FORMACION.iter().chain(PERSONALES) {
        let campo = format!("adjuntos_{categoria}");
        if let Some(entrada) = datos.get(&campo) {
            let lista = entrada.as_array().ok_or_else(|| {
                crate::nativo::error_json(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "adjuntos",
                    "Selecciona documentos PDF, JPG o PNG.",
                )
            })?;
            if resultado.len() + lista.len() > 5 {
                return Err(crate::nativo::error_json(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "adjuntos",
                    "Selecciona hasta cinco documentos por registro.",
                ));
            }
            for archivo in lista {
                resultado.push((*categoria, archivos::archivo(archivo, false)?));
            }
        }
    }
    Ok(resultado)
}

fn lista(fila: &Value) -> Result<Vec<Value>, Error> {
    match &fila["documentos"] {
        Value::Null => Ok(Vec::new()),
        Value::Array(lista) => Ok(lista.clone()),
        Value::String(datos) => serde_json::from_str::<Option<Vec<Value>>>(datos)
            .map(|lista| lista.unwrap_or_default())
            .map_err(|_| Error::Base),
        _ => Err(Error::Base),
    }
}

pub(super) fn guardar(
    db: &mut Conexion,
    a: Alcance,
    id: u64,
    raiz: &Ruta,
    adjuntos: Vec<Adjunto>,
    foto: Option<archivos::Archivo>,
    nuevos: &mut Vec<PathBuf>,
) -> Result<Option<String>, Error> {
    let fila = registro(db, a, seccion("empleados").unwrap(), id)?;
    let foto_anterior = if let Some(foto) = foto {
        let (_, ruta) = archivos::almacenar(raiz, FOTOS, foto, nuevos).map_err(|_| Error::Base)?;
        a.actualizar(db, "rh_empleados", id, &[("foto", ruta.into())])?;
        fila["foto"].as_str().map(str::to_owned)
    } else {
        None
    };
    if adjuntos.is_empty() {
        return Ok(foto_anterior);
    }
    let mut documentos = lista(&fila)?;
    let fecha = crate::modulos::panel::infraestructura::fecha(db)?.0;
    for (categoria, archivo) in adjuntos {
        let nombre = archivo.nombre.clone();
        let (id, ruta) =
            archivos::almacenar(raiz, DIRECTORIO, archivo, nuevos).map_err(|_| Error::Base)?;
        documentos.push(json!({"id":id,"categoria":categoria,"nombre":nombre,"ruta":ruta,"fecha":fecha,"cargado_por":a.usuario}));
    }
    a.actualizar(
        db,
        "rh_empleados",
        id,
        &[("documentos", json!(documentos).to_string().into())],
    )?;
    Ok(foto_anterior)
}

pub(super) async fn foto(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    let raiz = estado.archivos_privados.clone();
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        false,
        move |db, s| {
            let titular = registro(db, Alcance::de(&s)?, seccion("empleados").unwrap(), id)?;
            let ruta = titular["foto"].as_str().ok_or(NO_ENCONTRADO)?;
            let (tipo, bytes) = imagenes::leer(&raiz, FOTOS, ruta, false).ok_or(NO_ENCONTRADO)?;
            Ok((
                [
                    (header::CONTENT_TYPE, tipo),
                    (header::CACHE_CONTROL, "private, no-store"),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                ],
                bytes,
            )
                .into_response())
        },
    )
    .await
}

pub(super) fn foto_url(fila: &Value) -> Option<String> {
    fila["foto"]
        .as_str()
        .filter(|ruta| ruta.starts_with("rrhh/fotos/"))
        .map(|_| format!("/rrhh/empleados/{}/foto", numero(fila, "id")))
}

pub(super) fn foto_formulario(html: &mut String, fila: &Value) {
    let url = foto_url(fila);
    html.push_str(r#"<aside class="ficha-perfil-foto">"#);
    html.push_str(&adjunto_ficha(
        "foto",
        "Foto del empleado",
        "bi-person",
        url.as_deref(),
    ));
    html.push_str("</aside>");
}

pub(super) async fn descargar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, archivo)): Path<(u64, String)>,
) -> Response {
    if !archivos::uuid(&archivo) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let raiz = estado.archivos_privados.clone();
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "leer"),
        false,
        move |db, s| {
            let a = Alcance::de(&s)?;
            let titular = registro(db, a, seccion("empleados").unwrap(), id)?;
            let documentos = lista(&titular)?;
            let documento = documentos
                .iter()
                .find(|d| d["id"].as_str() == Some(&archivo))
                .ok_or(NO_ENCONTRADO)?;
            let ruta = documento["ruta"].as_str().ok_or(NO_ENCONTRADO)?;
            let (tipo, bytes) =
                imagenes::leer(&raiz, DIRECTORIO, ruta, true).ok_or(NO_ENCONTRADO)?;
            let nombre: String = documento["nombre"]
                .as_str()
                .unwrap_or("Documento")
                .bytes()
                .map(|b| format!("%{b:02X}"))
                .collect();
            let mut respuesta = (
                [
                    (header::CONTENT_TYPE, tipo),
                    (header::CACHE_CONTROL, "private, no-store"),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                ],
                bytes,
            )
                .into_response();
            if let Ok(valor) = format!("attachment; filename*=UTF-8''{nombre}").parse() {
                respuesta
                    .headers_mut()
                    .insert(header::CONTENT_DISPOSITION, valor);
            }
            Ok(respuesta)
        },
    )
    .await
}

pub(super) fn ubicacion(html: &mut String, ciudad: &str) {
    write!(html,r#"<div class="col-12" data-ubicacion data-url="/configuraciones/ubicaciones/opciones" data-ciudad="{}"><div class="row g-3"><div class="col-md-4"><label class="form-label" for="rrhh-pais">País</label><select class="form-select" id="rrhh-pais" data-ubicacion-pais disabled><option value="">Seleccionar</option></select></div><div class="col-md-4"><label class="form-label" for="rrhh-provincia">Provincia o estado</label><select class="form-select" id="rrhh-provincia" data-ubicacion-provincia disabled><option value="">Seleccionar</option></select></div><div class="col-md-4"><label class="form-label" for="rrhh-id_ciudad">Ciudad</label><select class="form-select" id="rrhh-id_ciudad" name="id_ciudad" data-ubicacion-ciudad disabled><option value="">Seleccionar</option></select></div></div><p class="form-text mb-0" role="status" data-ubicacion-estado></p></div>"#,e(ciudad)).unwrap();
}

pub(super) fn archivos_formulario(html: &mut String, grupo: &str, fila: &Value) {
    let categorias = if grupo == "formacion" {
        FORMACION
    } else {
        PERSONALES
    };
    let titulo = if grupo == "formacion" {
        "Evidencias de formación"
    } else {
        "Expediente personal"
    };
    let documentos = lista(fila).unwrap_or_default();
    let documentos: Vec<_> = documentos
        .iter()
        .filter(|d| {
            categorias
                .iter()
                .any(|(categoria, _)| d["categoria"] == *categoria)
        })
        .collect();
    let clase = if grupo == "formacion" {
        "mt-3 pt-3 border-top"
    } else {
        ""
    };
    let icono = if grupo == "formacion" {
        "bi-mortarboard"
    } else {
        "bi-file-earmark-person"
    };
    let guardados = if grupo == "formacion" {
        "Archivos de formación"
    } else {
        "Documentos personales"
    };
    write!(html,r#"<div class="{clase}"><h3 class="h6 mb-2">{titulo}</h3><p class="small text-body-secondary mb-3">Adjunta hasta cinco documentos por guardado entre Formación y Documentos. PDF, JPG o PNG de hasta 8 MB cada uno.</p><div class="row g-3 rrhh-adjuntos">"#).unwrap();
    for (categoria, etiqueta) in categorias {
        html.push_str(r#"<div class="col-md-6 col-xl-4">"#);
        html.push_str(&adjunto_ficha(
            &format!("adjuntos_{categoria}"),
            etiqueta,
            icono,
            None,
        ));
        html.push_str("</div>");
    }
    write!(html,r#"</div><h3 class="fs-6 fw-semibold mt-4">{guardados} <span class="badge rounded-pill text-bg-light">{}</span></h3><ul class="list-group list-group-flush">"#,documentos.len()).unwrap();
    if documentos.is_empty() {
        html.push_str(r#"<li class="list-group-item px-0 text-body-secondary">Todavía no hay archivos adjuntos.</li>"#);
    }
    for documento in documentos {
        enlace(html, numero(fila, "id"), documento);
    }
    html.push_str("</ul></div>");
}

fn enlace(html: &mut String, empleado: i64, documento: &Value) {
    let id = texto(documento, "id");
    if archivos::uuid(id) {
        let nombre = e(texto(documento, "nombre"));
        let categoria = FORMACION
            .iter()
            .chain(PERSONALES)
            .find(|(clave, _)| documento["categoria"] == *clave)
            .map(|(_, etiqueta)| *etiqueta)
            .unwrap_or("Documento");
        let fecha = e(texto(documento, "fecha"));
        let icono = if nombre.to_lowercase().ends_with(".pdf") {
            "bi-file-earmark-pdf"
        } else {
            "bi-file-earmark-image"
        };
        write!(html,r#"<li class="list-group-item px-0"><a class="ficha-archivo-guardado" href="/rrhh/empleados/{empleado}/documentos/{id}" title="Descargar {nombre}" aria-label="Descargar {nombre}"><i class="bi {icono}" aria-hidden="true"></i><span><strong class="d-block fw-semibold">{nombre}</strong><small class="text-body-secondary">{categoria} · {fecha}</small></span><i class="bi bi-download ms-auto" aria-hidden="true"></i></a></li>"#).unwrap();
    }
}

pub(super) fn archivos_detalle(html: &mut String, fila: &Value) {
    let documentos = lista(fila).unwrap_or_default();
    if documentos.is_empty() {
        return;
    }
    html.push_str(
        r#"<div class="mt-3 border-top pt-3"><h2 class="h6">Documentos del empleado</h2><ul class="list-group list-group-flush">"#,
    );
    for documento in &documentos {
        enlace(html, numero(fila, "id"), documento);
    }
    html.push_str("</ul></div>");
}
