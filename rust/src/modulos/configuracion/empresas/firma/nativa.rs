use serde_json::{Value, json};
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    ptr::NonNull,
};

use crate::postgresql::Biblioteca;

#[derive(Debug)]
struct Fallo {
    campo: &'static str,
    mensaje: String,
    sha1_bloqueado: bool,
}

impl Fallo {
    fn nuevo(campo: &'static str, mensaje: impl Into<String>) -> Self {
        Self {
            campo,
            mensaje: mensaje.into(),
            sha1_bloqueado: false,
        }
    }
}

fn biblioteca(
    proyecto: &Path,
    clave: &'static str,
    sistema: &str,
    windows: &str,
    campo: &'static str,
) -> Result<Biblioteca, Fallo> {
    let perfil =
        crate::nativo::leer_perfil(&crate::nativo::perfil_local(proyecto)).unwrap_or_default();
    let variable = |nombre: &str| {
        std::env::var_os(nombre)
            .map(PathBuf::from)
            .or_else(|| perfil.get(nombre).map(PathBuf::from))
            .filter(|ruta| !ruta.as_os_str().is_empty())
    };
    let ruta = variable(clave)
        .or_else(|| {
            if cfg!(windows) {
                variable("AITROL_LIBPQ")
                    .and_then(|ruta| ruta.parent().map(|padre| padre.join(windows)))
            } else {
                Some(PathBuf::from(sistema))
            }
        })
        .ok_or_else(|| {
            Fallo::nuevo(
                campo,
                format!("Configura {clave} con la ruta absoluta a {windows}."),
            )
        })?;
    let nombre = if cfg!(windows) { windows } else { sistema };
    Biblioteca::abrir_nativa(&ruta, nombre).map_err(|_| {
        Fallo::nuevo(
            campo,
            format!(
                "No se pudo cargar {nombre}. Revisa {clave} y las bibliotecas nativas del servidor."
            ),
        )
    })
}

macro_rules! simbolo {
    ($biblioteca:expr, $nombre:expr, $tipo:ty, $campo:expr) => {{
        let puntero = $biblioteca.simbolo($nombre).map_err(|_| {
            Fallo::nuevo(
                $campo,
                format!(
                    "La biblioteca nativa no dispone de {}.",
                    $nombre.to_string_lossy()
                ),
            )
        })?;
        // El símbolo se comprueba al cargar y se invoca con la firma de su API C.
        unsafe { std::mem::transmute::<*mut c_void, $tipo>(puntero.as_ptr()) }
    }};
}

mod criptografia;
mod xml;

struct Recurso {
    puntero: NonNull<c_void>,
    liberar: unsafe extern "C" fn(*mut c_void),
}

impl Recurso {
    fn nuevo(
        puntero: *mut c_void,
        liberar: unsafe extern "C" fn(*mut c_void),
        fallo: Fallo,
    ) -> Result<Self, Fallo> {
        NonNull::new(puntero)
            .map(|puntero| Self { puntero, liberar })
            .ok_or(fallo)
    }
    fn ptr(&self) -> *mut c_void {
        self.puntero.as_ptr()
    }
}

impl Drop for Recurso {
    fn drop(&mut self) {
        unsafe { (self.liberar)(self.ptr()) }
    }
}

pub(super) fn procesar(proyecto: &Path, datos: &Value) -> Value {
    match procesar_operacion(proyecto, datos) {
        Ok(respuesta) => respuesta,
        Err(fallo) => {
            json!({"error":fallo.mensaje,"campo":fallo.campo,"sha1_bloqueado":fallo.sha1_bloqueado})
        }
    }
}

fn procesar_operacion(proyecto: &Path, datos: &Value) -> Result<Value, Fallo> {
    if let Some(contenido) = datos["xml"].as_str() {
        let tipo = datos["tipo"]
            .as_str()
            .ok_or_else(|| Fallo::nuevo("xml", "Indica el tipo de comprobante."))?;
        let motor = xml::Motor::abrir(proyecto)?;
        let validar = datos["validar"] == true;
        motor.validar(
            proyecto,
            tipo,
            contenido,
            validar && datos["firmado"] == true,
        )?;
        if validar {
            return Ok(json!({"valido":true}));
        }
        let cripto = criptografia::Motor::abrir(proyecto)?;
        let credencial = cripto.credencial(&datos["credencial"])?;
        let firmado = xml::firmar(&motor, &cripto, &credencial, contenido)?;
        motor.validar(proyecto, tipo, &firmado, true)?;
        return Ok(json!({"xml":firmado}));
    }
    let cripto = criptografia::Motor::abrir(proyecto)?;
    let certificado = cripto.credencial(&datos["credencial"])?;
    Ok(json!({"vence":certificado.vence}))
}
