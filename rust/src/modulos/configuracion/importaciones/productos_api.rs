use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    body::{Bytes, to_bytes},
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use super::{Clase, aviso, datos, encolar_archivo, encolar_confirmacion, uuid_valido};
use crate::{
    modulos::{
        configuracion::administracion::{Error, bandera, entero},
        contabilidad::api::{self, Accion},
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

const RUTA: &str = "/api/v1/inventarios/productos/importaciones";
const PERMISO: &str = "inventarios.productos.importaciones";
const LECTURA: &str = "inventarios:leer";
const ESCRITURA: &str = "inventarios:escribir";
const META_MULTIPARTE: usize = 16 * 1024;
static ESCRITURAS: LazyLock<Mutex<HashMap<u64, (Instant, u8)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, post(subir))
        .route(
            "/api/v1/inventarios/productos/importaciones/{id}",
            get(consultar),
        )
        .route(
            "/api/v1/inventarios/productos/importaciones/{id}/confirmar",
            post(confirmar).layer(DefaultBodyLimit::max(128 * 1024)),
        )
}

fn admitir_escritura(usuario: u64) -> Result<(), Response> {
    let Ok(mut escrituras) = ESCRITURAS.lock() else {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    let ahora = Instant::now();
    let ventana = Duration::from_secs(60);
    escrituras.retain(|_, (inicio, _)| ahora.duration_since(*inicio) < ventana);
    let (inicio, usos) = escrituras.entry(usuario).or_insert((ahora, 0));
    if *usos == 6 {
        return Err((StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, ventana.saturating_sub(ahora.duration_since(*inicio)).as_secs().max(1).to_string())],
            Json(json!({"message":"Hay demasiadas solicitudes. Vuelve a intentar en unos segundos."}))).into_response());
    }
    *usos += 1;
    Ok(())
}

fn respuesta_aceptada(origen: &str, id: &str) -> Response {
    let url = format!("{origen}{RUTA}/{id}");
    (
        StatusCode::ACCEPTED,
        [(header::LOCATION, url.clone())],
        Json(json!({
            "data": {"id": id, "estado":"pendiente", "url_estado":url}
        })),
    )
        .into_response()
}

fn texto_de_parte<'a>(valor: &'a str, clave: &str) -> Option<&'a str> {
    let valor = valor.trim().strip_prefix(clave)?.strip_prefix('=')?.trim();
    if let Some(sin_comillas) = valor.strip_prefix('"') {
        sin_comillas.strip_suffix('"')
    } else {
        Some(valor)
    }
}

fn parte_archivo(tipo: &str, cuerpo: Bytes) -> Option<(String, Bytes)> {
    let mut archivo=None;
    recorrer_formulario(tipo,&cuerpo,|campo,nombre,bytes|{
        if campo=="archivo" {
            if archivo.is_some(){return None;}
            archivo=Some((nombre?.to_owned(),bytes));
        }
        Some(())
    })?;
    archivo
}

pub(in crate::modulos) fn documento_multipart(tipo:&str,cuerpo:Bytes)->Option<serde_json::Value>{
    use base64::{Engine,engine::general_purpose::STANDARD};
    let mut documento=serde_json::Map::new();
    recorrer_formulario(tipo,&cuerpo,|campo,nombre,bytes|{
        let valor=match nombre {
            Some(nombre)=>json!({"nombre":nombre,"base64":STANDARD.encode(&bytes)}),
            None=>json!(std::str::from_utf8(&bytes).ok()?),
        };
        if documento.insert(campo.to_owned(),valor).is_some(){return None;}
        Some(())
    })?;
    Some(serde_json::Value::Object(documento))
}

fn recorrer_formulario(tipo:&str,cuerpo:&Bytes,mut procesar:impl FnMut(&str,Option<&str>,Bytes)->Option<()>)->Option<()> {
    let mut tipo = tipo.split(';');
    if !tipo
        .next()?
        .trim()
        .eq_ignore_ascii_case("multipart/form-data")
    {
        return None;
    }
    let borde = tipo.find_map(|param| texto_de_parte(param, "boundary"))?;
    if !(1..=70).contains(&borde.len())
        || !borde
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"'()+_,-./:=? ".contains(&c))
    {
        return None;
    }
    let separador = format!("--{borde}");
    let primero = format!("{separador}\r\n");
    let mut inicio = cuerpo
        .strip_prefix(primero.as_bytes())
        .map(|_| primero.len())?;
    let siguiente = format!("\r\n{separador}");
    loop {
        let encabezado = &cuerpo[inicio..];
        let fin = encabezado
            .iter()
            .take(8192)
            .copied()
            .collect::<Vec<_>>()
            .windows(4)
            .position(|p| p == b"\r\n\r\n")?;
        let encabezado = std::str::from_utf8(&encabezado[..fin]).ok()?;
        let disposicion = encabezado.split("\r\n").find_map(|linea| {
            let (nombre, valor) = linea.split_once(':')?;
            nombre
                .eq_ignore_ascii_case("content-disposition")
                .then_some(valor.trim())
        })?;
        let mut parametros = disposicion.split(';');
        if !parametros.next()?.trim().eq_ignore_ascii_case("form-data") {
            return None;
        }
        let parametros: Vec<_> = parametros.collect();
        let dato = inicio + fin + 4;
        let (posicion, termina) = cuerpo[dato..]
            .windows(siguiente.len() + 2)
            .enumerate()
            .find_map(|(i, parte)| {
                let resto = parte.strip_prefix(siguiente.as_bytes())?;
                match resto {
                    b"--" => Some((dato + i, true)),
                    b"\r\n" => Some((dato + i, false)),
                    _ => None,
                }
            })?;
        let campo=parametros.iter().find_map(|p|texto_de_parte(p,"name"))?;
        if campo.is_empty()||campo.chars().count()>160||campo.chars().any(char::is_control){return None;}
        let nombre = if let Some(nombre)=parametros
                .iter()
                .find_map(|p| texto_de_parte(p, "filename")) {
            let nombre = nombre.rsplit(['/', '\\']).next()?;
            if nombre.is_empty()
                || nombre.chars().count() > 255
                || nombre.chars().any(char::is_control)
            {
                return None;
            }
            Some(nombre)
        }else{None};
        procesar(campo,nombre,cuerpo.slice(dato..posicion))?;
        if termina {
            let resto = &cuerpo[posicion + siguiente.len() + 2..];
            return (resto.is_empty() || resto == b"\r\n").then_some(());
        }
        inicio = posicion + siguiente.len() + 2;
    }
}

async fn subir(State(estado): State<Estado>, request: Request) -> Response {
    let headers = request.headers().clone();
    let tipo = headers
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let archivo = headers
        .get("x-aitrol-archivo")
        .and_then(|h| h.to_str().ok())
        .and_then(super::decodificar_nombre);
    let limite = Clase::Productos.limite();
    let Ok(bytes) = to_bytes(request.into_body(), limite + META_MULTIPARTE).await else {
        return aviso(
            StatusCode::PAYLOAD_TOO_LARGE,
            "El archivo debe pesar hasta 4 MB.",
        );
    };
    let base = estado.base.clone();
    let raiz = estado.archivos_privados.clone();
    api::ejecutar_con_alcance(
        estado,
        headers,
        PERMISO,
        Accion::Administrar,
        ESCRITURA,
        move |_, c| {
            if let Err(respuesta) = admitir_escritura(c.usuario) {
                return Ok(respuesta);
            }
            let (nombre, bytes) = if let Some(archivo) = archivo {
                (archivo, bytes)
            } else {
                parte_archivo(&tipo, bytes).ok_or(Error::Campo(
                    "archivo",
                    "Selecciona un archivo Excel .xlsx o CSV .csv.",
                ))?
            };
            let formato = nombre.to_ascii_lowercase();
            let excel = formato.ends_with(".xlsx");
            if !(excel || formato.ends_with(".csv")) || bytes.is_empty() {
                return Err(Error::Campo(
                    "archivo",
                    "Selecciona un archivo Excel .xlsx o CSV .csv.",
                ));
            }
            if bytes.len() > limite {
                return Err(Error::Campo("archivo", "El archivo debe pesar hasta 4 MB."));
            }
            let (id, recepcion) = encolar_archivo(
                base,
                raiz,
                Clase::Productos,
                c.empresa,
                c.usuario,
                nombre,
                excel,
                bytes,
            )
            .map_err(Error::Estado)?;
            if recepcion.blocking_recv() != Ok(true) {
                return Err(Error::Base);
            }
            Ok(respuesta_aceptada(c.origen, &id))
        },
    )
    .await
}

fn ficha(db: &mut Conexion, empresa: u64, id: &str, origen: &str) -> Result<Response, Error> {
    let texto = db.sql("CHAR", "TEXT");
    let marca = db.sql("JSON_OBJECT", "json_build_object");
    let fila: String = db.exec_first(format!("SELECT CAST({marca}(
        'id',id,'archivo',archivo,'estado',estado,'total',total,'procesadas',procesadas,'importadas',importadas,
        'existentes',existentes,'omitidas',omitidas,'procesadas_inicio',procesadas_inicio,'inicio_progreso',inicio_progreso,
        'updated_at',updated_at,'created_at',created_at,'error',error,'ingresos_iniciales',ingresos_iniciales,
        'preparacion',CAST(preparacion AS {texto})) AS {texto})
        FROM inv_importaciones WHERE id_empresa=? AND id=?"), (empresa, id))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let mut vista: Value = serde_json::from_str(&fila).map_err(|_| Error::Base)?;
    let mut preparacion = vista["preparacion"]
        .as_str()
        .and_then(|p| serde_json::from_str::<Value>(p).ok());
    if vista["estado"] == "por_confirmar" {
        let categorias = preparacion.as_ref().map(|p| datos::revision(db, empresa, p))
            .transpose()?.map(|r| r.categorias.into_iter().map(|cat| json!({
                "id":cat.id,"nombre":cat.nombre,"activa":cat.activa,"requiere_inventario":cat.requiere_inventario,
                "plantilla":cat.plantilla,"lista":cat.lista
            })).collect::<Vec<_>>()).unwrap_or_default();
        vista["categorias"] = json!(categorias);
        vista["url_confirmacion"] = json!(format!("{origen}{RUTA}/{id}/confirmar"));
    }
    if let Some(campos) = preparacion.as_mut().and_then(Value::as_object_mut) {
        campos.retain(|clave, _| !clave.starts_with("rust_"));
    }
    vista["preparacion"] = json!(preparacion);
    Ok(api::registro(vista, None))
}

async fn consultar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    api::ejecutar_con_alcance(
        estado,
        headers,
        PERMISO,
        Accion::Administrar,
        LECTURA,
        move |db, c| {
            if !uuid_valido(&id) {
                return Err(Error::Estado(StatusCode::NOT_FOUND));
            }
            ficha(db, c.empresa, &id, c.origen)
        },
    )
    .await
}

fn campos_confirmacion(entrada: &Value) -> Result<HashMap<String, String>, Error> {
    let mut campos = HashMap::new();
    if let Some(revalidar) = entrada.get("revalidar") {
        let revalidar = bandera(revalidar).ok_or(Error::Campo(
            "revalidar",
            "Indica si se debe volver a validar.",
        ))?;
        campos.insert("revalidar".into(), u8::from(revalidar).to_string());
    }
    let validar_id = |valor: &Value, clave| {
        entero(valor)
            .filter(|id| (1..=i64::MAX as u64).contains(id))
            .ok_or(Error::Campo(clave, "Selecciona un registro válido."))
    };
    for clave in ["id_bodega_apertura", "id_cuenta_apertura"] {
        if let Some(valor) = entrada.get(clave).filter(|v| !v.is_null()) {
            campos.insert(clave.into(), validar_id(valor, clave)?.to_string());
        }
    }
    if let Some(plantillas) = entrada.get("plantillas") {
        let plantillas = plantillas
            .as_object()
            .filter(|p| p.len() <= 500)
            .ok_or(Error::Campo(
                "plantillas",
                "Revisa las plantillas contables.",
            ))?;
        for (categoria, plantilla) in plantillas {
            let id = categoria
                .parse::<u64>()
                .ok()
                .filter(|id| (1..=i64::MAX as u64).contains(id))
                .ok_or(Error::Campo(
                    "plantillas",
                    "Selecciona una categoría válida.",
                ))?;
            if !plantilla.is_null() {
                campos.insert(
                    format!("plantillas[{id}]"),
                    validar_id(plantilla, "plantillas")?.to_string(),
                );
            }
        }
    }
    Ok(campos)
}

async fn confirmar(State(estado): State<Estado>, Path(id): Path<String>, req: Request) -> Response {
    let headers = req.headers().clone();
    let entrada = match api::documento(req).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let base = estado.base.clone();
    let raiz = estado.archivos_privados.clone();
    api::ejecutar_con_alcance(
        estado,
        headers,
        PERMISO,
        Accion::Administrar,
        ESCRITURA,
        move |db, c| {
            if !uuid_valido(&id)
                || db
                    .exec_first::<String, _>(
                        "SELECT estado FROM inv_importaciones WHERE id_empresa=? AND id=?",
                        (c.empresa, &id),
                    )?
                    .is_none()
            {
                return Err(Error::Estado(StatusCode::NOT_FOUND));
            }
            if let Err(respuesta) = admitir_escritura(c.usuario) {
                return Ok(respuesta);
            }
            let campos = campos_confirmacion(&entrada)?;
            let recepcion =
                encolar_confirmacion(base, raiz, c.usuario, id.clone(), campos).map_err(Error::Estado)?;
            match recepcion.blocking_recv() {
                Ok(Ok(StatusCode::SEE_OTHER)) => Ok(respuesta_aceptada(c.origen, &id)),
                Ok(Ok(StatusCode::OK)) => ficha(db, c.empresa, &id, c.origen),
                Ok(Ok(StatusCode::CONFLICT)) => Err(Error::Conflicto(
                    "La importación ya no está pendiente de confirmación.",
                )),
                Ok(Ok(otro)) => Err(Error::Estado(otro)),
                Ok(Err(mensaje)) => Err(Error::Campo("importacion", mensaje)),
                Err(_) => Err(Error::Base),
            }
        },
    )
    .await
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn extrae_el_archivo_multipart_sin_alterar_sus_bytes() {
        let csv = b"codigo,nombre\r\nA-1,Producto\r\n--borde-falso";
        let contenido = [
            &b"--borde\r\nContent-Disposition: form-data; name=\"archivo\"; filename=\"productos.csv\"\r\nContent-Type: text/csv\r\n\r\n"[..],
            csv, b"\r\n--borde--\r\n",
        ].concat();
        let (nombre, bytes) = parte_archivo(
            "multipart/form-data; boundary=\"borde\"",
            Bytes::from(contenido),
        )
        .unwrap();
        assert_eq!(nombre, "productos.csv");
        assert_eq!(bytes.as_ref(), csv);
        assert!(
            parte_archivo(
                "multipart/form-data; boundary=borde",
                Bytes::from_static(b"--borde\r\n")
            )
            .is_none()
        );
    }
}
