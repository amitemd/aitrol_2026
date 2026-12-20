use std::{
    io::{self, Write},
    path::PathBuf,
    process::{Command, Stdio},
};

use crate::{
    credenciales::{self, CodigoRecuperacion},
    persistencia::Conexion,
};

#[derive(Clone, Default)]
pub(crate) struct Configuracion {
    transporte: Option<PathBuf>,
    remitente: String,
}

impl Configuracion {
    pub(crate) fn leer(valor: impl Fn(&str) -> String) -> Self {
        let remitente = valor("MAIL_FROM_ADDRESS");
        let configurado = valor("AITROL_SENDMAIL_PATH");
        let transporte = if !configurado.is_empty() {
            Some(PathBuf::from(configurado))
        } else if valor("MAIL_MAILER") == "sendmail" && cfg!(target_os = "linux") {
            Some(PathBuf::from("/usr/sbin/sendmail"))
        } else {
            None
        };
        Self {
            transporte: transporte.filter(|p| {
                p.is_absolute() && p.is_file() && credenciales::correo_valido(&remitente)
            }),
            remitente,
        }
    }

    pub(crate) fn disponible(&self) -> bool {
        self.transporte.is_some()
    }

    fn enviar_recuperacion(
        &self,
        destinatario: &str,
        origen: &str,
        codigo: &str,
    ) -> io::Result<()> {
        if !credenciales::correo_valido(destinatario)
            || !codigo.bytes().all(|b| b.is_ascii_hexdigit())
            || !origen.starts_with("http")
            || origen.chars().any(char::is_control)
        {
            return Err(io::Error::other("Dirección de correo inválida"));
        }
        // El enlace sólo se construye con el origen configurado, no con la cabecera Host.
        let enlace = format!(
            "{}/reset-password/{codigo}?email={}",
            origen.trim_end_matches('/'),
            codificar(destinatario)
        );
        self.enviar(destinatario,"Aitrol - Recuperación de acceso",&format!("Usa este enlace para establecer tu contraseña de Aitrol. Vence en 60 minutos y solo se puede usar una vez.\n\n{enlace}\n\nSi no solicitaste el cambio, ignora este mensaje.\n"))
    }

    pub(crate) fn enviar(&self, destinatario: &str, asunto: &str, mensaje: &str) -> io::Result<()> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        if !credenciales::correo_valido(destinatario)
            || asunto.is_empty()
            || asunto.chars().count() > 160
            || asunto.chars().any(char::is_control)
            || mensaje.is_empty()
            || mensaje.chars().count() > 5000
            || mensaje.contains('\0')
        {
            return Err(io::Error::other("Datos del correo inválidos"));
        }
        let transporte = self
            .transporte
            .as_ref()
            .ok_or_else(|| io::Error::other("Correo saliente no configurado"))?;
        let mut palabras = Vec::new();
        let mut palabra = String::new();
        for c in asunto.chars() {
            if palabra.len() + c.len_utf8() > 36 {
                palabras.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(&palabra)));
                palabra.clear();
            }
            palabra.push(c);
        }
        if !palabra.is_empty() {
            palabras.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(palabra)));
        }
        let asunto = palabras.join("\r\n ");
        let cuerpo = STANDARD.encode(mensaje.replace("\r\n", "\n").replace('\n', "\r\n"));
        let mut comando = if cfg!(target_os = "linux") {
            let mut c = Command::new("/usr/bin/timeout");
            c.args(["--kill-after=1s", "15s"]).arg(transporte);
            c
        } else {
            Command::new(transporte)
        };
        let mut proceso = comando
            .args(["-i", "-t"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let mut entrada = proceso
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Correo saliente no disponible"))?;
        let escrito = (|| -> io::Result<()> {
            write!(
                entrada,
                "From: {}\r\nTo: {}\r\nSubject: {asunto}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n",
                self.remitente, destinatario
            )?;
            for linea in cuerpo.as_bytes().chunks(76) {
                entrada.write_all(linea)?;
                entrada.write_all(b"\r\n")?;
            }
            Ok(())
        })();
        drop(entrada);
        let estado = proceso.wait()?;
        escrito?;
        if !estado.success() {
            return Err(io::Error::other("No se pudo enviar el correo"));
        }
        Ok(())
    }

    pub(crate) fn invitar(
        &self,
        db: &mut Conexion,
        correo: &str,
        origen: &str,
    ) -> mysql::Result<&'static str> {
        if !self.disponible() {
            return Ok("Configura el correo saliente para enviar la invitación.");
        }
        match credenciales::emitir_recuperacion(db, correo, true)? {
            CodigoRecuperacion::Emitido(codigo) => Ok(
                if self.enviar_recuperacion(correo, origen, &codigo).is_ok() {
                    "Se envió el enlace para crear la contraseña."
                } else {
                    "El servidor de correo rechazó el envío. Puedes reenviar la invitación."
                },
            ),
            CodigoRecuperacion::Espera => Ok("Espera un minuto antes de enviar otro enlace."),
            CodigoRecuperacion::NoDisponible => {
                Ok("La invitación quedó pendiente. Puedes reenviarla desde la lista de usuarios.")
            }
        }
    }
}

pub(crate) fn codificar(texto: &str) -> String {
    texto
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
