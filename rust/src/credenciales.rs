use std::{
    io::{self, Read},
    process::ExitCode,
};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{
    modulos::empresas::insertar_id,
    persistencia::{Conexion, Consulta},
};

pub(crate) const TIPO_USUARIO: &str = r"App\Models\User";

pub(crate) fn emitir_token(
    db: &mut Conexion,
    usuario: u64,
    empresa: Option<u64>,
    nombre: &str,
    alcances: &[String],
    dias: u16,
) -> mysql::Result<String> {
    let mut aleatorio = [0; 32];
    getrandom::fill(&mut aleatorio)
        .map_err(|_| mysql::Error::IoError(io::Error::other("No se pudo generar el token")))?;
    let secreto: String = aleatorio.iter().map(|byte| format!("{byte:02x}")).collect();
    let huella = format!("{:x}", Sha256::digest(secreto.as_bytes()));
    let marca = db.sql("UTC_TIMESTAMP()", "(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')");
    let vence = db.sql(
        "UTC_TIMESTAMP() + INTERVAL ? DAY",
        "(CURRENT_TIMESTAMP AT TIME ZONE 'UTC') + CAST(? AS INTEGER) * INTERVAL '1 day'",
    );
    let id = insertar_id(db, &format!(
        "INSERT INTO personal_access_tokens
        (id_empresa,tokenable_type,tokenable_id,name,token,abilities,expires_at,created_at,updated_at)
        VALUES (?,?,?,?,?,?,{vence},{marca},{marca})"),
        (empresa, TIPO_USUARIO, usuario, nombre, huella, serde_json::json!(alcances).to_string(), dias),
    )?;
    Ok(format!("{id}|{secreto}"))
}

pub(crate) type ErrorClave = (&'static str, &'static str);

pub(crate) fn validar_cambio(
    actual: &str,
    nueva: &str,
    confirmacion: &str,
) -> Result<(), ErrorClave> {
    if actual.is_empty() || actual.len() > 72 || actual.contains('\0') {
        return Err(("current_password", "Ingresa una contraseña inicial válida."));
    }
    if nueva.chars().count() < 12 || nueva.len() > 72 || nueva.contains('\0') {
        return Err((
            "password",
            "Usa al menos 12 caracteres, hasta 72 bytes y sin caracteres nulos.",
        ));
    }
    if nueva != confirmacion {
        return Err(("password_confirmation", "Las contraseñas no coinciden."));
    }
    if actual == nueva {
        return Err(("password", "Elige una contraseña distinta de la inicial."));
    }
    Ok(())
}

pub(crate) enum CambioInicial {
    Guardado,
    Incorrecta,
    SesionVencida,
}

pub(crate) fn cambiar_inicial(
    db: &mut Conexion,
    usuario: u64,
    actual: &str,
    nueva: &str,
) -> mysql::Result<CambioInicial> {
    db.escritura(|db| {
        let cuenta: Option<(String, String)> = db.exec_first(
            "SELECT email, password FROM users WHERE id = ? AND activo AND debe_cambiar_clave FOR UPDATE",
            (usuario,),
        )?;
        let Some((correo, hash)) = cuenta else {
            return Ok(CambioInicial::SesionVencida);
        };
        if !coincide(actual, &hash) {
            return Ok(CambioInicial::Incorrecta);
        }
        let hash = bcrypt::hash_with_result(nueva, 12)
            .map_err(|_| mysql::Error::IoError(io::Error::other("No se pudo generar el hash")))?
            .format_for_version(bcrypt::Version::TwoY);
        let marca = db.sql("UTC_TIMESTAMP()", "(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')");
        db.exec_drop(
            &format!("UPDATE users SET password = ?, debe_cambiar_clave = FALSE, remember_token = NULL, updated_at = {marca} WHERE id = ?"),
            (hash, usuario),
        )?;
        db.exec_drop("DELETE FROM password_reset_tokens WHERE email = ?", (correo,))?;
        db.exec_drop(
            "DELETE FROM personal_access_tokens WHERE tokenable_type = ? AND tokenable_id = ?",
            (r"App\Models\User", usuario),
        )?;
        Ok(CambioInicial::Guardado)
    })
}

pub fn verificar(entrada: impl Read) -> io::Result<ExitCode> {
    let mut datos = Vec::new();
    entrada.take(1025).read_to_end(&mut datos)?;
    if datos.len() > 1024 {
        return Err(entrada_invalida());
    }
    let solicitud: Value = serde_json::from_slice(&datos).map_err(|_| entrada_invalida())?;
    let clave = solicitud["clave"].as_str().ok_or_else(entrada_invalida)?;
    let hash = solicitud["hash"].as_str().ok_or_else(entrada_invalida)?;
    Ok(if coincide(clave, hash) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    })
}

pub(crate) fn coincide(clave: &str, hash: &str) -> bool {
    if clave.len() > 72 || clave.as_bytes().contains(&0) || !hash.starts_with("$2y$") {
        return false;
    }

    bcrypt::verify(clave, hash).unwrap_or(false)
}

fn entrada_invalida() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Entrada de credenciales inválida",
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use bcrypt::{Version, hash_with_result};

    #[test]
    fn cambio_inicial_exige_una_clave_distinta_confirmada_y_sin_truncar() {
        let inicial = "Clave-inicial-123";
        let nueva = "Clave-definitiva-123";
        assert!(validar_cambio(inicial, nueva, nueva).is_ok());
        assert!(validar_cambio(inicial, inicial, inicial).is_err());
        assert!(validar_cambio(inicial, nueva, inicial).is_err());
        assert!(validar_cambio(inicial, "12345678901", "12345678901").is_err());
        let larga = "ñ".repeat(37);
        assert!(validar_cambio(inicial, &larga, &larga).is_err());
    }

    #[test]
    fn verifica_bcrypt_en_formato_php_y_rechaza_clave_incorrecta() {
        let hash = hash_with_result("Prueba-ñ", 4)
            .unwrap()
            .format_for_version(Version::TwoY);
        assert!(coincide("Prueba-ñ", &hash));
        assert!(!coincide("Prueba-n", &hash));
        assert!(!coincide("Prueba-ñ", "$2y$04$malformado"));
        assert!(!coincide("Prueba-ñ", &hash.replacen("$2y$", "$2b$", 1)));
    }

    #[test]
    fn acepta_72_bytes_pero_rechaza_truncamiento_y_bytes_nulos() {
        let clave = "a".repeat(72);
        let hash = hash_with_result(&clave, 4)
            .unwrap()
            .format_for_version(Version::TwoY);
        assert!(coincide(&clave, &hash));
        assert!(!coincide(&(clave + "b"), &hash));
        assert!(!coincide("a\0", &hash));
    }
}
