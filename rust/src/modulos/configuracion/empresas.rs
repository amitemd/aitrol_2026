use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};

use super::administracion::{self, Acceso, Error};
use crate::{nativo::Estado, persistencia::Consulta, vista_acceso::escapar as e};

pub const RUTA_EMPRESAS: &str = "/configuraciones/empresas";
const RUTA_LOGO: &str = "/configuraciones/empresas/logo";
const MENU: &str = "configuracion.empresas.index";
const LIMITE_LOGO: usize = 1024 * 1024;

pub fn rutas() -> Router<Estado> {
    Router::new().route(RUTA_EMPRESAS, get(indice)).route(
        RUTA_LOGO,
        post(guardar_logo).layer(DefaultBodyLimit::max(LIMITE_LOGO)),
    )
}

async fn indice(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura("empresas"), false, |db, sesion| {
        let (nombre, mime, logo): (String, Option<String>, Option<String>) = db
            .exec_first(
                "SELECT e.razon_social, i.logo_mime, i.logo FROM erp_empresas e
                 LEFT JOIN erp_identidad_empresas i ON i.id_empresa=e.id WHERE e.id=?",
                (sesion.empresa,),
            )?
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let nombre = e(&nombre);
        let vista_previa = url_logo(mime.as_deref(), logo.as_deref()).map_or_else(
            || "<p class=\"text-body-secondary\">La empresa aún no tiene un logo.</p>".to_string(),
            |url| format!(r#"<img class="visor-factura__logo mb-3" src="{}" alt="Logo de {nombre}">"#, e(&url)),
        );
        let formulario = if sesion.cuenta.permiso("empresas", "actualizar") {
            format!(r#"<form action="{RUTA_LOGO}" method="post" data-empresa-logo>
                <label for="empresa-logo" class="form-label">Archivo del logo</label>
                <input class="form-control" id="empresa-logo" type="file" name="logo"
                       accept="image/png,image/jpeg,image/webp" aria-describedby="empresa-logo-ayuda" required>
                <div class="form-text" id="empresa-logo-ayuda">PNG, JPEG o WebP. Hasta 1 MB y 2048 × 2048 píxeles.</div>
                <button type="submit" class="btn btn-primary mt-3">Guardar logo</button>
                <p class="mt-3 mb-0" role="status" hidden></p>
            </form>"#)
        } else {
            String::new()
        };
        sesion.pagina(
            db, "Empresas", MENU,
            &format!(r#"<section class="card"><div class="card-body">
                <h2 class="h5">Logo de la empresa</h2><p>{nombre}</p>
                <div data-empresa-logo-vista="Logo de {nombre}">{vista_previa}</div>{formulario}
            </div></section>"#),
        )
    }).await
}

async fn guardar_logo(State(estado): State<Estado>, headers: HeaderMap, bytes: Bytes) -> Response {
    administracion::ejecutar(estado, headers, Acceso::Lectura("empresas"), true, move |db, sesion| {
        if !sesion.cuenta.permiso("empresas", "actualizar") {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        let mime = validar_logo(&bytes)
            .ok_or(Error::Campo("logo", "Selecciona una imagen PNG, JPEG o WebP de hasta 2048 × 2048 píxeles."))?;
        let logo = STANDARD.encode(bytes);
        db.escritura(|db| {
            db.exec_first::<u64, _>(
                "SELECT id FROM erp_empresas WHERE id=? AND deleted_at IS NULL FOR UPDATE",
                (sesion.empresa,),
            )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
            let existe = db.exec_first::<u64, _>(
                "SELECT id_empresa FROM erp_identidad_empresas WHERE id_empresa=? FOR UPDATE",
                (sesion.empresa,),
            )?.is_some();
            let fecha = super::persistencia::marca(db);
            let sql = if existe {
                format!("UPDATE erp_identidad_empresas SET logo=?, logo_mime=?, updated_at={fecha} WHERE id_empresa=?")
            } else {
                format!("INSERT INTO erp_identidad_empresas (logo, logo_mime, updated_at, id_empresa) VALUES (?, ?, {fecha}, ?)")
            };
            db.exec_drop(&sql, (logo, mime, sesion.empresa))?;
            Ok::<_, Error>(())
        })?;
        Ok(sesion.resultado(RUTA_EMPRESAS, "Logo guardado.", false))
    }).await
}

pub(crate) fn url_logo(mime: Option<&str>, logo: Option<&str>) -> Option<String> {
    let (mime, logo) = (mime?, logo?);
    if !matches!(mime, "image/jpeg" | "image/png" | "image/webp") || logo.is_empty() {
        return None;
    }
    Some(format!("data:{mime};base64,{logo}"))
}

fn validar_logo(bytes: &[u8]) -> Option<&'static str> {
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
    ((1..=2048).contains(&ancho) && (1..=2048).contains(&alto)).then_some(mime)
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
