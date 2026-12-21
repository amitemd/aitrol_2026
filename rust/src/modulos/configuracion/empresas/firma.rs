use std::{
    io::{Read, Write},
    path::Path,
};
#[cfg(not(test))]
use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::Error;
use crate::modulos::clinica::cifrado::CifradoClinico;

#[cfg(any(windows, target_os = "linux"))]
mod nativa;

pub(super) struct Firma {
    pub cifrada: String,
    pub vence: i64,
}

fn motor(proyecto: &Path, datos: Value) -> Result<Value, Error> {
    #[cfg(test)]
    let respuesta = procesar(proyecto, &datos);
    #[cfg(not(test))]
    let respuesta = {
        let entrada = datos.to_string();
        let mut respuesta = ejecutar_motor(proyecto, &entrada, None)?;
        if datos["xml"].is_string()
            && respuesta["sha1_bloqueado"] == true
            && let Some(configuracion) = compatibilidad_sha1(proyecto)
        {
            respuesta = ejecutar_motor(proyecto, &entrada, Some(&configuracion))?;
        }
        respuesta
    };
    if let Some(mensaje) = respuesta["error"].as_str() {
        let campo = respuesta["campo"].as_str().unwrap_or("firma");
        return Err(Error::CampoDetallado(campo.into(), mensaje.into()));
    }
    Ok(respuesta)
}

fn procesar(proyecto: &Path, datos: &Value) -> Value {
    #[cfg(any(windows, target_os = "linux"))]
    {
        nativa::procesar(proyecto, datos)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (proyecto, datos);
        json!({"error":"El motor fiscal requiere Linux o Windows.","campo":"xml"})
    }
}

pub(crate) fn ejecutar_cli(entrada: impl Read, mut salida: impl Write) -> std::io::Result<()> {
    let mut datos = Vec::new();
    entrada.take(4 * 1024 * 1024 + 1).read_to_end(&mut datos)?;
    if datos.len() > 4 * 1024 * 1024 {
        return Err(std::io::Error::other(
            "La petición fiscal supera el límite admitido.",
        ));
    }
    let datos: Value = serde_json::from_slice(&datos)
        .map_err(|_| std::io::Error::other("La petición fiscal no es válida."))?;
    serde_json::to_writer(&mut salida, &procesar(&std::env::current_dir()?, &datos))
        .map_err(std::io::Error::other)
}

#[cfg(not(test))]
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

#[cfg(not(test))]
fn ejecutar_motor(
    proyecto: &Path,
    datos: &str,
    configuracion: Option<&Path>,
) -> Result<Value, Error> {
    let error = || {
        Error::Campo(
            "xml",
            "No se pudo ejecutar el motor fiscal nativo de Aitrol.",
        )
    };
    let ejecutable = std::env::current_exe().map_err(|_| error())?;
    let mut comando = Command::new(ejecutable);
    if let Some(configuracion) = configuracion {
        comando.env("OPENSSL_CONF", configuracion);
    }
    let mut proceso = comando
        .arg("motor-fiscal")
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

pub(in crate::modulos) fn firmar_certificacion(
    proyecto: &Path, certificado:&[u8], clave:&str, tipo:&str, xml:&str,
)->Result<String,Error> {
    if certificado.is_empty() || certificado.len()>1024*1024 || clave.is_empty() || clave.chars().count()>255 || clave.contains('\0') {
        return Err(Error::Campo("firma","Revisa el certificado y su contraseña."));
    }
    let credencial=json!({"pkcs12":STANDARD.encode(certificado),"clave":clave});
    motor(proyecto,json!({"credencial":credencial,"tipo":tipo,"xml":xml}))?["xml"]
        .as_str().map(str::to_owned).ok_or(Error::Base)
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

#[cfg(test)]
pub(crate) fn verificar_motor_prueba(proyecto: &Path, tipo: &str, xml: &str) {
    // PHP se usa exclusivamente como implementación de referencia independiente en esta prueba.
    use std::process::{Command, Stdio};
    let php = std::env::var_os("AITROL_PHP").unwrap_or_else(|| "php".into());
    let certificado=Command::new(&php).args(["-r",r#"
        $config = tempnam(sys_get_temp_dir(), 'aitrol-cert-prueba');
        try {
            file_put_contents($config, "[req]\ndistinguished_name = dn\n[dn]\n");
            $opciones = ['config'=>$config,'private_key_type'=>OPENSSL_KEYTYPE_RSA,'private_key_bits'=>2048,'digest_alg'=>'sha256'];
            $key=openssl_pkey_new($opciones);
            $csr=openssl_csr_new(['commonName'=>'Prueba & soporte, S.A.'], $key, $opciones);
            $cert=openssl_csr_sign($csr,null,$key,2,$opciones,42);
            if (!openssl_pkcs12_export($cert,$p12,$key,'prueba-fiscal')) exit(1);
            echo json_encode(['p12'=>base64_encode($p12),'vence'=>openssl_x509_parse($cert)['validTo_time_t']], JSON_THROW_ON_ERROR);
        } finally { unlink($config); }
    "#]).output().unwrap();
    assert!(certificado.status.success());
    let certificado:Value=serde_json::from_slice(&certificado.stdout).unwrap();
    let pkcs12=certificado["p12"].as_str().unwrap();
    let incorrecta = procesar(
        proyecto,
        &json!({"credencial":{"pkcs12":pkcs12,"clave":"incorrecta"}}),
    );
    assert_eq!(incorrecta["campo"], "firma");
    let credencial = json!({"pkcs12":pkcs12,"clave":"prueba-fiscal"});
    assert_eq!(procesar(proyecto, &json!({"credencial":credencial}))["vence"], certificado["vence"]);
    assert!(validar_xml(proyecto, tipo, xml, false).is_ok());
    let xml_con_dtd = xml.replace(
        "<guiaRemision",
        "<!DOCTYPE guiaRemision [<!ENTITY prueba 'datos'>]><guiaRemision",
    );
    assert!(validar_xml(proyecto, tipo, &xml_con_dtd, false).is_err());
    let invalido = xml.replace("<placa>ABC1234</placa>", "<placa></placa>");
    assert!(validar_xml(proyecto, tipo, &invalido, false).is_err());
    let resultado = procesar(
        proyecto,
        &json!({"credencial":credencial,"tipo":tipo,"xml":xml}),
    );
    let firmado = resultado["xml"]
        .as_str()
        .unwrap_or_else(|| panic!("Error del motor fiscal: {}", resultado["error"]));
    assert!(validar_xml(proyecto, tipo, firmado, true).is_ok());
    assert!(validar_xml(proyecto, tipo, firmado, false).is_err());
    let mut verificador=Command::new(&php).args(["-r",r##"
        $doc=new DOMDocument();
        if (!$doc->loadXML(stream_get_contents(STDIN), LIBXML_NONET)) exit(1);
        $xpath=new DOMXPath($doc);
        $xpath->registerNamespace('ds','http://www.w3.org/2000/09/xmldsig#');
        $info=$xpath->query('//ds:SignedInfo')->item(0);
        $cert='-----BEGIN CERTIFICATE-----'.PHP_EOL.chunk_split($xpath->evaluate('string(//ds:X509Certificate)'),64,PHP_EOL).'-----END CERTIFICATE-----'.PHP_EOL;
        $firma=base64_decode($xpath->evaluate('string(//ds:SignatureValue)'),true);
        if (openssl_verify($info->C14N(),$firma,openssl_pkey_get_public($cert),OPENSSL_ALGO_SHA1)!==1) exit(2);
        if ($xpath->evaluate('string(//ds:X509SerialNumber)')!=='42') exit(3);
        foreach ($xpath->query('//ds:Reference') as $ref) {
            $id=substr($ref->getAttribute('URI'),1);
            if ($id==='comprobante') continue;
            $nodo=$xpath->query('//*[@Id="'.$id.'"]')->item(0);
            if (base64_encode(sha1($nodo->C14N(),true))!==$xpath->evaluate('string(ds:DigestValue)',$ref)) exit(4);
        }
        $esperado=$xpath->evaluate('string(//ds:Reference[@URI="#comprobante"]/ds:DigestValue)');
        $nodo=$xpath->query('//ds:Signature')->item(0); $nodo->parentNode->removeChild($nodo);
        if (base64_encode(sha1($doc->documentElement->C14N(),true))!==$esperado) exit(5);
    "##]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    verificador
        .stdin
        .take()
        .unwrap()
        .write_all(firmado.as_bytes())
        .unwrap();
    let resultado = verificador.wait().unwrap();
    assert!(
        resultado.success(),
        "La verificación independiente del XML firmado falló: {resultado}"
    );
}
