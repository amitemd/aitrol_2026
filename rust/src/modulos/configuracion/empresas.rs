use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};

use serde_json::Value;
use std::collections::HashMap;

use super::administracion::{self, Acceso, Error};
use crate::{
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

pub(crate) mod firma;
mod fiscal;
mod vista;
pub(crate) use fiscal::RUTA as RUTA_FISCAL;

pub const RUTA_EMPRESAS: &str = "/configuraciones/empresas";
const RUTA_LOGO: &str = "/configuraciones/empresas/logo";
const MENU: &str = "configuracion.empresas.index";
const LIMITE_LOGO: usize = 1024 * 1024;

pub fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_EMPRESAS, get(indice))
        .route(
            "/configuraciones/empresas/{id}",
            get(detalle)
                .put(guardar)
                .post(guardar)
                .layer(DefaultBodyLimit::max(2 * 1024 * 1024 + 8192)),
        )
        .route("/configuraciones/empresas/{id}/editar", get(editar))
        .route("/configuraciones/empresas/{id}/logo", get(ver_logo))
        .route(
            RUTA_LOGO,
            post(guardar_logo).layer(DefaultBodyLimit::max(LIMITE_LOGO)),
        )
        .merge(fiscal::rutas())
}

struct Empresa {
    id: u64,
    razon: String,
    comercial: Option<String>,
    ruc: String,
    correo: Option<String>,
    telefono: Option<String>,
    direccion: Option<String>,
    activa: bool,
    tiene_logo: bool,
    vencimiento: Option<String>,
    firma_vigente: bool,
    ambiente_sri: Option<u8>,
}

fn empresa(db: &mut Conexion, id: u64) -> Result<Empresa, Error> {
    let fecha = db.sql(
        "DATE_FORMAT(DATE_SUB(i.firma_vence, INTERVAL 5 HOUR), '%d/%m/%Y')",
        "TO_CHAR(i.firma_vence - INTERVAL '5 hours', 'DD/MM/YYYY')",
    );
    let ahora = super::persistencia::marca(db);
    let fila = db.exec_first(
        format!("SELECT e.id, e.razon_social, e.nombre_comercial, e.ruc, e.email,
            e.telefono, e.direccion, e.activo, COALESCE(i.logo_mime IN ('image/png','image/jpeg','image/webp') AND i.logo <> '', FALSE),
            {fecha}, COALESCE(i.firma_vence > {ahora}, FALSE), e.ambiente_sri
            FROM erp_empresas e LEFT JOIN erp_identidad_empresas i ON e.id=i.id_empresa
            WHERE e.id=? AND e.deleted_at IS NULL LIMIT 1"),
        (id,),
    )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let (
        id,
        razon,
        comercial,
        ruc,
        correo,
        telefono,
        direccion,
        activa,
        tiene_logo,
        vencimiento,
        firma_vigente,
        ambiente_sri,
    ) = fila;
    Ok(Empresa {
        id,
        razon,
        comercial,
        ruc,
        correo,
        telefono,
        direccion,
        activa,
        tiene_logo,
        vencimiento,
        firma_vigente,
        ambiente_sri,
    })
}

pub(in crate::modulos) fn ambiente_sri(
    db: &mut Conexion,
    empresa: u64,
    predeterminado: u8,
) -> mysql::Result<u8> {
    let configurado: Option<u64> = db.exec_first(
        "SELECT COALESCE(ambiente_sri, ?) FROM erp_empresas WHERE id=?",
        (predeterminado, empresa),
    )?;
    Ok(u8::try_from(configurado.unwrap_or(u64::from(predeterminado))).unwrap_or_default())
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura("empresas"),
        false,
        move |db, sesion| {
            let q = filtros.get("q").map_or("", |valor| valor.trim());
            if q.chars().count() > 160 {
                return Err(Error::Campo(
                    "q",
                    "La búsqueda admite hasta 160 caracteres.",
                ));
            }
            let registro = empresa(db, sesion.empresa)?;
            let coincide = if q.is_empty() {
                true
            } else {
                let patron = format!("%{q}%");
                db.exec_first::<u64, _>(
                    "SELECT id FROM erp_empresas WHERE id=? AND (LOWER(razon_social) LIKE LOWER(?)
                 OR LOWER(nombre_comercial) LIKE LOWER(?) OR ruc LIKE ?)",
                    (sesion.empresa, &patron, &patron, &patron),
                )?
                .is_some()
            };
            let pagina = filtros
                .get("page")
                .and_then(|valor| valor.parse::<u64>().ok())
                .unwrap_or(1);
            let mut html = vista::listado(
                    (coincide && pagina <= 1).then_some(&registro),
                    usize::from(coincide),
                    q,
                    sesion.cuenta.permiso("empresas", "actualizar"),
                    filtros
                        .get("estado")
                        .is_some_and(|valor| valor == "guardado"),
                );
            if sesion.inertia_administracion {
                super::vista::montar_directorio(&mut html, RUTA_EMPRESAS);
            }
            sesion.pagina(db, "Empresas", MENU, &html)
        },
    )
    .await
}

fn verificar_empresa(activa: u64, id: u64) -> Result<(), Error> {
    if id != activa {
        return Err(Error::Estado(StatusCode::NOT_FOUND));
    }
    Ok(())
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura("empresas"),
        false,
        move |db, sesion| {
            verificar_empresa(sesion.empresa, id)?;
            let registro = empresa(db, id)?;
            sesion.pagina(db, "Detalle de empresa", MENU, &vista::detalle(&registro))
        },
    )
    .await
}

async fn editar(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    let ambiente_del_servidor = estado.fiscal.ambiente;
    let envio_produccion = estado.sri_envio_produccion;
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Permiso("empresas", "actualizar"),
        false,
        move |db, sesion| {
            verificar_empresa(sesion.empresa, id)?;
            let registro = empresa(db, id)?;
            let mut html = vista::editar(
                &registro,
                sesion.cuenta.usuario.administrador,
                sesion.cuenta.permiso("contabilidad.periodos.index", "leer"),
                ambiente_del_servidor,
                envio_produccion,
            );
            if sesion.inertia_administracion {
                super::vista::montar_administracion(&mut html, "Ficha", RUTA_EMPRESAS);
            }
            sesion.pagina(db, "Editar empresa", MENU, &html)
        },
    )
    .await
}

async fn ver_logo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura("empresas"),
        false,
        move |db, sesion| {
            verificar_empresa(sesion.empresa, id)?;
            let (mime, logo): (String, String) = db
                .exec_first(
                    "SELECT logo_mime, logo FROM erp_identidad_empresas WHERE id_empresa=?
             AND logo IS NOT NULL AND logo_mime IN ('image/jpeg','image/png','image/webp') LIMIT 1",
                    (id,),
                )?
                .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let bytes = STANDARD
                .decode(logo)
                .ok()
                .filter(|bytes| !bytes.is_empty())
                .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            Ok((
                [
                    (header::CONTENT_TYPE, mime.as_str()),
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

fn bloquear_empresa(db: &mut Conexion, id: u64) -> Result<(), Error> {
    db.exec_first::<u64, _>(
        "SELECT id FROM erp_empresas WHERE id=? AND deleted_at IS NULL FOR UPDATE",
        (id,),
    )?
    .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    Ok(())
}

fn requerido<'a>(datos: &'a Value, campo: &'static str, limite: usize) -> Result<&'a str, Error> {
    administracion::opcional(&datos[campo], campo, limite)?
        .ok_or(Error::Campo(campo, "Este campo es obligatorio."))
}

async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let post = request.method() == Method::POST;
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    if post && datos["_method"].as_str() != Some("PUT") {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let cifrado = estado.cifrado_clinico.clone();
    let proyecto = estado.raiz_proyecto.clone();
    administracion::ejecutar(estado, headers, Acceso::Permiso("empresas", "actualizar"), true, move |db, sesion| {
        verificar_empresa(sesion.empresa, id)?;
        let ruc = requerido(&datos, "ruc", 13)?;
        if ruc.len() != 13 || !ruc.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Error::Campo("ruc", "El RUC debe contener 13 dígitos."));
        }
        let razon = requerido(&datos, "razon_social", 160)?;
        let comercial = administracion::opcional(&datos["nombre_comercial"], "nombre_comercial", 160)?;
        let correo = administracion::opcional(&datos["email"], "email", 254)?;
        if correo.is_some_and(|correo| !super::usuarios::correo(correo)) {
            return Err(Error::Campo("email", "Ingresa un correo electrónico válido."));
        }
        let telefono = administracion::opcional(&datos["telefono"], "telefono", 30)?;
        let direccion = administracion::opcional(&datos["direccion"], "direccion", 255)?;
        let activa = bandera(&datos, false)?;
        let ambiente = datos.get("ambiente_sri").map(validar_ambiente_sri).transpose()?;
        let logo = archivo(&datos, "logo", LIMITE_LOGO)?
            .map(|(_, bytes)| preparar_logo(&bytes)).transpose()?;
        let firma = archivo(&datos, "firma", 512 * 1024)?
            .map(|(nombre, bytes)| firma::preparar(&proyecto, nombre, bytes, &datos, cifrado.as_deref())).transpose()?;
        let fecha = super::persistencia::marca(db);
        db.escritura(|db| {
            bloquear_empresa(db, id)?;
            let bloqueo = db.sql("", "SELECT 1 FROM pg_advisory_xact_lock(hashtext('aitrol:empresas:ruc'), hashtext(?))");
            if !bloqueo.is_empty() {
                db.exec_drop(bloqueo, (ruc,))?;
            }
            let duplicado = Error::Campo("ruc", "Ya existe una empresa con ese RUC.");
            if db.exec_first::<u64, _>("SELECT id FROM erp_empresas WHERE ruc=? AND id<>? LIMIT 1", (ruc,id))?.is_some() {
                return Err(duplicado);
            }
            let resultado = db.exec_drop(&format!("UPDATE erp_empresas SET ruc=?, razon_social=?, nombre_comercial=?,
                email=?, telefono=?, direccion=?, activo=COALESCE(?,activo), updated_at={fecha} WHERE id=?"),
                (ruc, razon, comercial, correo, telefono, direccion, activa, id));
            match resultado {
                Err(mysql::Error::MySqlError(error)) if error.code == 1062 => return Err(duplicado),
                Err(error) => return Err(error.into()),
                Ok(()) => {}
            }
            if let Some(ambiente) = ambiente {
                db.exec_drop("UPDATE erp_empresas SET ambiente_sri=? WHERE id=?", (ambiente,id))?;
            }
            if logo.is_some() || firma.is_some() {
                guardar_identidad(db, id, logo, firma)?;
            }
            Ok::<_, Error>(())
        })?;
        Ok(sesion.resultado("/configuraciones/empresas?estado=guardado", "Empresa actualizada.", false))
    }).await
}

fn validar_ambiente_sri(campo: &Value) -> Result<Option<u8>, Error> {
    if campo.as_str() == Some("") {
        return Ok(None);
    }
    match campo.as_u64().or_else(|| campo.as_str()?.parse().ok()) {
        Some(1) => Ok(Some(1)),
        Some(2) => Ok(Some(2)),
        _ => Err(Error::Campo("ambiente_sri", "Selecciona Pruebas, Producción o la configuración del servidor.")),
    }
}

fn bandera(datos: &Value, obligatoria: bool) -> Result<Option<bool>, Error> {
    match datos.get("activo") {
        None if !obligatoria => Ok(None),
        Some(valor) => administracion::bandera(valor).map(Some).ok_or(Error::Campo(
            "activo",
            "El estado debe ser activo o inactivo.",
        )),
        None => Err(Error::Campo("activo", "Selecciona el estado.")),
    }
}

pub(super) fn archivo<'a>(
    datos: &'a Value,
    campo: &'static str,
    limite: usize,
) -> Result<Option<(&'a str, Vec<u8>)>, Error> {
    let Some(datos) = datos.get(campo).filter(|dato| !dato.is_null()) else {
        return Ok(None);
    };
    let error = || {
        Error::Campo(
            campo,
            "El archivo es inválido o supera el tamaño permitido.",
        )
    };
    let nombre = datos["nombre"].as_str().ok_or_else(error)?;
    let codificado = datos["base64"]
        .as_str()
        .filter(|texto| texto.len() <= limite.div_ceil(3) * 4)
        .ok_or_else(error)?;
    let bytes = STANDARD
        .decode(codificado)
        .ok()
        .filter(|bytes| !bytes.is_empty() && bytes.len() <= limite)
        .ok_or_else(error)?;
    Ok(Some((nombre, bytes)))
}

async fn guardar_logo(State(estado): State<Estado>, headers: HeaderMap, bytes: Bytes) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura("empresas"),
        true,
        move |db, sesion| {
            if !sesion.cuenta.permiso("empresas", "actualizar") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let logo = preparar_logo(&bytes)?;
            db.escritura(|db| {
                bloquear_empresa(db, sesion.empresa)?;
                guardar_identidad(db, sesion.empresa, Some(logo), None)
            })?;
            Ok(sesion.resultado(RUTA_EMPRESAS, "Logo guardado.", false))
        },
    )
    .await
}

fn preparar_logo(bytes: &[u8]) -> Result<(&'static str, String), Error> {
    let mime = validar_logo(bytes).ok_or(Error::Campo(
        "logo",
        "Selecciona una imagen PNG, JPEG o WebP de hasta 2048 × 2048 píxeles.",
    ))?;
    Ok((mime, STANDARD.encode(bytes)))
}

fn guardar_identidad(
    db: &mut Conexion,
    id: u64,
    logo: Option<(&'static str, String)>,
    firma: Option<firma::Firma>,
) -> Result<(), Error> {
    let existe = db
        .exec_first::<u64, _>(
            "SELECT id_empresa FROM erp_identidad_empresas WHERE id_empresa=? FOR UPDATE",
            (id,),
        )?
        .is_some();
    let fecha = super::persistencia::marca(db);
    if !existe {
        db.exec_drop(
            "INSERT INTO erp_identidad_empresas (id_empresa) VALUES (?)",
            (id,),
        )?;
    }
    if let Some((mime, logo)) = logo {
        db.exec_drop(&format!("UPDATE erp_identidad_empresas SET logo=?, logo_mime=?, updated_at={fecha} WHERE id_empresa=?"),
            (logo, mime, id))?;
    }
    if let Some(firma) = firma {
        let vence = db.sql(
            "TIMESTAMPADD(SECOND, ?, '1970-01-01 00:00:00')",
            "(to_timestamp(CAST(? AS double precision)) AT TIME ZONE 'UTC')",
        );
        db.exec_drop(&format!("UPDATE erp_identidad_empresas SET certificado_cifrado=?, firma_vence={vence}, updated_at={fecha} WHERE id_empresa=?"),
            (firma.cifrada, firma.vence, id))?;
    }
    Ok(())
}

pub(crate) fn url_logo(mime: Option<&str>, logo: Option<&str>) -> Option<String> {
    let (mime, logo) = (mime?, logo?);
    if !matches!(mime, "image/jpeg" | "image/png" | "image/webp") || logo.is_empty() {
        return None;
    }
    Some(format!("data:{mime};base64,{logo}"))
}

fn validar_logo(bytes: &[u8]) -> Option<&'static str> {
    let (mime, ancho, alto) = formato_imagen(bytes)?;
    (ancho <= 2048 && alto <= 2048).then_some(mime)
}

pub(in crate::modulos) fn formato_imagen(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    let (mime, ancho, alto) = match bytes {
        [
            137,
            80,
            78,
            71,
            13,
            10,
            26,
            10,
            0,
            0,
            0,
            13,
            b'I',
            b'H',
            b'D',
            b'R',
            ..,
        ] => (
            "image/png",
            u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?),
            u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?),
        ),
        [0xff, 0xd8, 0xff, ..] => {
            let (ancho, alto) = dimensiones_jpeg(&bytes[2..])?;
            ("image/jpeg", ancho, alto)
        }
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => {
            let (ancho, alto) = dimensiones_webp(&bytes[12..])?;
            ("image/webp", ancho, alto)
        }
        _ => return None,
    };
    (ancho > 0 && alto > 0).then_some((mime, ancho, alto))
}

fn dimensiones_jpeg(mut segmentos: &[u8]) -> Option<(u32, u32)> {
    while let [0xff, ..] = segmentos {
        let inicio = segmentos.iter().position(|&byte| byte != 0xff)?;
        let marcador = segmentos[inicio];
        if matches!(marcador, 0xda | 0xd9) {
            return None;
        }
        segmentos = &segmentos[inicio + 1..];
        let longitud = usize::from(u16::from_be_bytes(segmentos.get(..2)?.try_into().ok()?));
        if longitud < 2 {
            return None;
        }
        let segmento = segmentos.get(..longitud)?;
        if matches!(marcador, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            let alto = u16::from_be_bytes(segmento.get(3..5)?.try_into().ok()?);
            let ancho = u16::from_be_bytes(segmento.get(5..7)?.try_into().ok()?);
            return Some((ancho.into(), alto.into()));
        }
        segmentos = &segmentos[longitud..];
    }
    None
}

fn dimensiones_webp(chunk: &[u8]) -> Option<(u32, u32)> {
    match chunk {
        [
            b'V',
            b'P',
            b'8',
            b'X',
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            a,
            b,
            c,
            d,
            e,
            f,
            ..,
        ] => Some((
            u32::from_le_bytes([*a, *b, *c, 0]) + 1,
            u32::from_le_bytes([*d, *e, *f, 0]) + 1,
        )),
        [b'V', b'P', b'8', b'L', _, _, _, _, 0x2f, a, b, c, d, ..] => {
            let cabecera = u32::from_le_bytes([*a, *b, *c, *d]);
            Some(((cabecera & 0x3fff) + 1, ((cabecera >> 14) & 0x3fff) + 1))
        }
        [
            b'V',
            b'P',
            b'8',
            b' ',
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            0x9d,
            0x01,
            0x2a,
            a,
            b,
            c,
            d,
            ..,
        ] => Some((
            u32::from(u16::from_le_bytes([*a, *b]) & 0x3fff),
            u32::from(u16::from_le_bytes([*c, *d]) & 0x3fff),
        )),
        _ => None,
    }
}

#[cfg(test)]
mod pruebas {
    use super::{url_logo, validar_logo};
    use base64::{Engine, engine::general_purpose::STANDARD};

    #[test]
    fn admite_logo_png_y_rechaza_formatos_o_dimensiones_invalidos() {
        let mut png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jC1sAAAAASUVORK5CYII=").unwrap();
        assert_eq!(validar_logo(&png), Some("image/png"));
        png[16..20].copy_from_slice(&2049_u32.to_be_bytes());
        assert_eq!(validar_logo(&png), None);
        assert_eq!(validar_logo(&png[..20]), None);
        assert_eq!(validar_logo(b"<svg></svg>"), None);
        assert_eq!(url_logo(Some("image/svg+xml"), Some("logo")), None);
    }
}
