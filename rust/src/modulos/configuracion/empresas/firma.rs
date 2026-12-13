use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::Error;
use crate::modulos::clinica::cifrado::CifradoClinico;

pub(super) struct Firma {
    pub cifrada: String,
    pub vence: i64,
}

const MOTOR: &str = r#"
require 'app/Services/AutorizacionSri.php';
require 'app/Services/EsquemaSri.php';
require 'app/Services/FirmaSri.php';
$campo = 'firma';
try {
    $datos = json_decode(stream_get_contents(STDIN, 3 * 1024 * 1024), true, flags: JSON_THROW_ON_ERROR);
    if (isset($datos['validar'])) {
        $campo = 'xml';
        \App\Services\EsquemaSri::validar($datos['xml'], $datos['tipo'], $datos['firmado']);
        $resultado = ['valido' => true];
    } elseif (isset($datos['xml'])) {
        $campo = 'xml';
        \App\Services\EsquemaSri::validar($datos['xml'], $datos['tipo']);
        $campo = 'firma';
        $resultado = ['xml' => \App\Services\FirmaSri::firmarConCredencial($datos['xml'], $datos['tipo'], $datos['credencial'])];
        $campo = 'xml';
        \App\Services\EsquemaSri::validar($resultado['xml'], $datos['tipo'], true);
    } else {
        [, $certificado] = \App\Services\FirmaSri::abrirCredencial($datos['credencial']);
        $resultado = ['vence' => $certificado['validTo_time_t']];
    }
    echo json_encode($resultado, JSON_THROW_ON_ERROR);
} catch (InvalidArgumentException $error) {
    echo json_encode([
        'error' => $error->getMessage(),
        'campo' => $campo,
        'sha1_bloqueado' => $error->getCode() === \App\Services\FirmaSri::SHA1_NO_DISPONIBLE,
    ], JSON_THROW_ON_ERROR);
}
"#;

fn motor(proyecto: &Path, datos: Value) -> Result<Value, Error> {
    let entrada = datos.to_string();
    let mut respuesta = ejecutar_motor(proyecto, &entrada, None)?;
    if datos["xml"].is_string()
        && respuesta["sha1_bloqueado"] == true
        && let Some(configuracion) = compatibilidad_sha1(proyecto)
    {
        respuesta = ejecutar_motor(proyecto, &entrada, Some(&configuracion))?;
    }
    if let Some(mensaje) = respuesta["error"].as_str() {
        let campo = respuesta["campo"].as_str().unwrap_or("firma");
        return Err(Error::CampoDetallado(campo.into(), mensaje.into()));
    }
    Ok(respuesta)
}

fn compatibilidad_sha1(proyecto: &Path) -> Option<PathBuf> {
    if !cfg!(target_os = "linux")
        || std::env::var_os("OPENSSL_CONF").is_some()
        || !std::fs::read_to_string("/proc/sys/crypto/fips_enabled").is_ok_and(|v| v.trim() == "0")
        || !std::fs::read_to_string("/etc/crypto-policies/state/current")
            .is_ok_and(|v| v.trim() == "DEFAULT")
        || !Path::new("/etc/ssl/openssl.cnf").is_file()
    {
        return None;
    }
    std::fs::canonicalize(proyecto.join("rust/firma-sri-openssl.cnf")).ok()
}

fn ejecutar_motor(
    proyecto: &Path,
    datos: &str,
    configuracion: Option<&Path>,
) -> Result<Value, Error> {
    let error = || {
        Error::Campo("xml", "El servidor necesita PHP CLI con DOM y OpenSSL para validar y firmar comprobantes.")
    };
    let php = std::env::var_os("AITROL_PHP").unwrap_or_else(|| "php".into());
    let mut comando = Command::new(php);
    if let Some(configuracion) = configuracion {
        comando.env("OPENSSL_CONF", configuracion);
    }
    let mut proceso = comando
        .args(["-d", "display_errors=0", "-r", MOTOR])
        .current_dir(proyecto)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| error())?;
    let entrada = proceso
        .stdin
        .take()
        .ok_or_else(error)?
        .write_all(datos.as_bytes());
    let mut salida = Vec::new();
    let lectura = proceso
        .stdout
        .take()
        .ok_or_else(error)?
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut salida);
    if entrada.is_err() || lectura.is_err() || salida.len() > 2 * 1024 * 1024 {
        let _ = proceso.kill();
        let _ = proceso.wait();
        return Err(error());
    }
    if !proceso.wait().map_err(|_| error())?.success() {
        return Err(error());
    }
    serde_json::from_slice(&salida).map_err(|_| error())
}

pub(super) fn preparar(
    proyecto: &Path,
    nombre: &str,
    bytes: Vec<u8>,
    datos: &Value,
    cifrado: Option<&CifradoClinico>,
) -> Result<Firma, Error> {
    if !nombre.rsplit_once('.').is_some_and(|(_, extension)| {
        matches!(extension.to_ascii_lowercase().as_str(), "p12" | "pfx")
    }) {
        return Err(Error::Campo("firma", "Selecciona un archivo P12 o PFX."));
    }
    let clave = datos["clave_firma"]
        .as_str()
        .filter(|clave| !clave.is_empty() && clave.chars().count() <= 255 && !clave.contains('\0'))
        .ok_or(Error::Campo(
            "clave_firma",
            "Ingresa la clave del certificado.",
        ))?;
    let cifrado = clave_cifrado(cifrado)?;
    let credencial = json!({"pkcs12":STANDARD.encode(bytes),"clave":clave});
    let vence = motor(proyecto, json!({"credencial":credencial}))?["vence"]
        .as_i64()
        .ok_or(Error::Base)?;
    let cifrada = cifrado
        .cifrar(credencial.to_string().into_bytes())
        .map_err(|_| Error::Base)?;
    Ok(Firma { cifrada, vence })
}

fn clave_cifrado(cifrado: Option<&CifradoClinico>) -> Result<&CifradoClinico, Error> {
    cifrado.ok_or(Error::Campo(
        "firma",
        "Falta configurar la clave de cifrado de AITROL.",
    ))
}

pub(in crate::modulos) fn firmar(
    proyecto: &Path,
    cifrado: Option<&CifradoClinico>,
    certificado: &str,
    tipo: &str,
    xml: &str,
) -> Result<String, Error> {
    let credencial = clave_cifrado(cifrado)?
        .abrir_certificado(certificado)
        .map_err(|_| {
            Error::Campo(
                "firma",
                "Vuelve a cargar el certificado de la empresa. No se pudo abrir.",
            )
        })?;
    motor(
        proyecto,
        json!({"credencial":credencial,"tipo":tipo,"xml":xml}),
    )?["xml"]
        .as_str()
        .map(str::to_owned)
        .ok_or(Error::Base)
}

pub(in crate::modulos) fn validar_xml(
    proyecto: &Path,
    tipo: &str,
    xml: &str,
    firmado: bool,
) -> Result<(), Error> {
    let resultado = motor(
        proyecto,
        json!({"validar":true,"tipo":tipo,"xml":xml,"firmado":firmado}),
    )?;
    if resultado["valido"] != true {
        return Err(Error::Base);
    }
    Ok(())
}
