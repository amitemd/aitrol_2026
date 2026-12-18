use super::*;
use crate::modulos::{clientes::archivos, panel::imagenes};
use crate::vista_acceso::escapar as e;
use std::{
    fmt::Write,
    path::{Path as Ruta, PathBuf},
};

const DIRECTORIO: &str = "rrhh/empleados";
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
    nuevos: &mut Vec<PathBuf>,
) -> Result<(), Error> {
    let fila = registro(db, a, seccion("empleados").unwrap(), id)?;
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
    )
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
    write!(html,r#"<div class="mt-3 pt-3 border-top"><h3 class="h6 mb-2">{titulo}</h3><p class="small text-body-secondary">PDF, JPG o PNG de hasta 8 MB. Puedes añadir hasta cinco archivos por guardado.</p><div class="row g-3">"#).unwrap();
    for (categoria, etiqueta) in categorias {
        write!(html,r#"<div class="col-md-6"><label class="form-label" for="rrhh-adjuntos-{categoria}">{etiqueta}</label><input class="form-control" type="file" id="rrhh-adjuntos-{categoria}" name="adjuntos_{categoria}[]" accept=".pdf,.jpg,.jpeg,.png" data-adjunto-max="8388608" multiple>"#).unwrap();
        for documento in documentos.iter().filter(|d| d["categoria"] == *categoria) {
            enlace(html, numero(fila, "id"), documento);
        }
        html.push_str("</div>");
    }
    html.push_str("</div></div>");
}

fn enlace(html: &mut String, empleado: i64, documento: &Value) {
    let id = texto(documento, "id");
    if archivos::uuid(id) {
        write!(html,r#"<a class="small d-block mt-1 text-break" href="/rrhh/empleados/{empleado}/documentos/{id}"><i class="bi bi-file-earmark-arrow-down me-1" aria-hidden="true"></i>{}</a>"#,e(texto(documento,"nombre"))).unwrap();
    }
}

pub(super) fn archivos_detalle(html: &mut String, fila: &Value) {
    let documentos = lista(fila).unwrap_or_default();
    if documentos.is_empty() {
        return;
    }
    html.push_str(
        r#"<div class="mt-3 border-top pt-3"><h2 class="h6">Documentos del empleado</h2>"#,
    );
    for documento in &documentos {
        enlace(html, numero(fila, "id"), documento);
    }
    html.push_str("</div>");
}
