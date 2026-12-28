use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;

use super::{citar_curl, codificar, ejecutable_curl};
use crate::credenciales::correo_valido;

#[derive(Clone)]
pub(super) struct MicrosoftGraph {
    curl: PathBuf,
    tenant: String,
    cliente: String,
    secreto: String,
    buzon: String,
    espera: Duration,
}

struct Solicitud<'a> {
    url: &'a str,
    tipo: &'static str,
    cuerpo: &'a str,
    token: Option<&'a str>,
}

type Respuesta = (u16, String);

impl MicrosoftGraph {
    pub(super) fn leer(valor: &impl Fn(&str) -> String, remitente: &str) -> Option<Self> {
        let tenant = valor("MICROSOFT_GRAPH_TENANT_ID");
        let cliente = valor("MICROSOFT_GRAPH_CLIENT_ID");
        let secreto = valor("MICROSOFT_GRAPH_CLIENT_SECRET");
        let buzon = valor("MICROSOFT_GRAPH_SENDER_USER_ID");
        let buzon = if matches!(buzon.trim(), "" | "null") {
            remitente
        } else {
            buzon.trim()
        };
        if !es_guid(&tenant)
            || !es_guid(&cliente)
            || matches!(secreto.trim(), "" | "null")
            || secreto.chars().any(char::is_control)
            || !(es_guid(buzon) || correo_valido(buzon))
        {
            return None;
        }
        let segundos = valor("MAIL_TIMEOUT_SECONDS");
        let segundos = match segundos.trim() {
            "" | "null" => 20,
            s => s.parse::<u64>().ok().filter(|s| (1..=120).contains(s))?,
        };
        Some(Self {
            curl: ejecutable_curl()?,
            tenant,
            cliente,
            secreto,
            buzon: buzon.into(),
            espera: Duration::from_secs(segundos),
        })
    }

    pub(super) fn enviar(&self, correo: &[u8]) -> io::Result<()> {
        self.enviar_con(correo, |solicitud, espera| {
            post(&self.curl, &solicitud, espera)
        })
    }

    fn enviar_con(
        &self,
        correo: &[u8],
        mut post: impl FnMut(Solicitud<'_>, Duration) -> io::Result<Respuesta>,
    ) -> io::Result<()> {
        let inicio = Instant::now();
        let url_token = format!(
            "https://login.microsoftonline.com/{}/oauth2/v2.0/token",
            self.tenant,
        );
        let cuerpo = format!(
            "grant_type=client_credentials&scope=https%3A%2F%2Fgraph.microsoft.com%2F.default&client_id={}&client_secret={}",
            self.cliente,
            codificar(&self.secreto),
        );
        let (estado, respuesta) = post(
            Solicitud {
                url: &url_token,
                tipo: "application/x-www-form-urlencoded",
                cuerpo: &cuerpo,
                token: None,
            },
            self.espera,
        )?;
        if estado != 200 {
            return Err(rechazo("Microsoft Entra", estado, &respuesta));
        }
        let datos: Value = serde_json::from_str(&respuesta)
            .map_err(|_| io::Error::other("Microsoft Entra devolvió una respuesta inválida."))?;
        let token = datos["access_token"]
            .as_str()
            .filter(|token| {
                !token.is_empty()
                    && token.len() <= 32_768
                    && token.bytes().all(|b| b.is_ascii_graphic())
            })
            .filter(|_| {
                datos["token_type"]
                    .as_str()
                    .is_some_and(|t| t.eq_ignore_ascii_case("Bearer"))
            })
            .ok_or_else(|| {
                io::Error::other("Microsoft Entra no entregó un token Bearer válido.")
            })?;
        let url_envio = format!(
            "https://graph.microsoft.com/v1.0/users/{}/sendMail",
            codificar(&self.buzon),
        );
        let cuerpo = STANDARD.encode(correo);
        let restante = self.espera.saturating_sub(inicio.elapsed());
        if restante < Duration::from_millis(1) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Se agotó el tiempo para enviar el correo con Microsoft Graph.",
            ));
        }
        let (estado, respuesta) = post(
            Solicitud {
                url: &url_envio,
                tipo: "text/plain",
                cuerpo: &cuerpo,
                token: Some(token),
            },
            restante,
        )?;
        if estado == 202 {
            return Ok(());
        }
        Err(rechazo("Microsoft Graph", estado, &respuesta))
    }
}

fn es_guid(texto: &str) -> bool {
    texto.len() == 36
        && texto.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

fn rechazo(proveedor: &str, estado: u16, respuesta: &str) -> io::Error {
    let codigo = serde_json::from_str::<Value>(respuesta)
        .ok()
        .and_then(|d| {
            d["error"]
                .as_str()
                .or_else(|| d["error"]["code"].as_str())
                .map(str::to_owned)
        })
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .map(|s| format!(", {s}"))
        .unwrap_or_default();
    io::Error::other(format!(
        "{proveedor} rechazó la solicitud (HTTP {estado}{codigo})."
    ))
}

fn post(curl: &Path, solicitud: &Solicitud<'_>, espera: Duration) -> io::Result<Respuesta> {
    // Enviar el secreto, el token y el mensaje por stdin evita exponerlos en los argumentos.
    let mut hijo = Command::new(curl)
        .args([
            "--disable",
            "--silent",
            "--proto",
            "=https",
            "--max-filesize",
            "65536",
            "--max-time",
            &format!("{:.3}", espera.as_secs_f64()),
            "--config",
            "-",
            "--write-out",
            "\n%{http_code}",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut entrada = hijo
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("No se pudo iniciar el transporte de Microsoft Graph."))?;
    let escrito = (|| -> io::Result<()> {
        writeln!(entrada, "url = {}", citar_curl(solicitud.url))?;
        writeln!(
            entrada,
            "header = {}",
            citar_curl(&format!("Content-Type: {}", solicitud.tipo))
        )?;
        if let Some(token) = solicitud.token {
            writeln!(
                entrada,
                "header = {}",
                citar_curl(&format!("Authorization: Bearer {token}"))
            )?;
        }
        writeln!(entrada, "data-binary = {}", citar_curl(solicitud.cuerpo))
    })();
    drop(entrada);
    let salida = hijo.wait_with_output()?;
    if !salida.status.success() {
        return Err(if salida.status.code() == Some(28) {
            io::Error::new(
                io::ErrorKind::TimedOut,
                "Se agotó el tiempo de respuesta del servicio de correo de Microsoft.",
            )
        } else {
            io::Error::other(format!(
                "Falló la conexión con el servicio de correo de Microsoft (curl {}).",
                salida.status.code().unwrap_or_default()
            ))
        });
    }
    escrito?;
    let invalida =
        || io::Error::other("El servicio de correo de Microsoft devolvió una respuesta inválida.");
    let texto = std::str::from_utf8(&salida.stdout).map_err(|_| invalida())?;
    let (cuerpo, estado) = texto.rsplit_once('\n').ok_or_else(invalida)?;
    let estado = estado.parse().map_err(|_| invalida())?;
    Ok((estado, cuerpo.to_owned()))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn graph() -> MicrosoftGraph {
        MicrosoftGraph {
            curl: PathBuf::new(),
            tenant: "00000000-0000-0000-0000-000000000001".into(),
            cliente: "00000000-0000-0000-0000-000000000002".into(),
            secreto: "secreto+&/simulado".into(),
            buzon: "correo@example.invalid".into(),
            espera: Duration::from_secs(20),
        }
    }

    #[test]
    fn autentica_la_aplicacion_y_entrega_mime_base64_al_buzon_configurado() {
        let mensaje = b"From: correo@example.invalid\r\nTo: destino@example.invalid\r\n\r\nMensaje";
        let mut peticiones = 0;
        graph().enviar_con(mensaje, |solicitud, espera| {
            peticiones += 1;
            assert!(espera <= Duration::from_secs(20));
            if peticiones == 1 {
                assert_eq!(solicitud.url, "https://login.microsoftonline.com/00000000-0000-0000-0000-000000000001/oauth2/v2.0/token");
                assert_eq!(solicitud.tipo, "application/x-www-form-urlencoded");
                assert!(solicitud.token.is_none());
                assert!(solicitud.cuerpo.contains("scope=https%3A%2F%2Fgraph.microsoft.com%2F.default"));
                assert!(solicitud.cuerpo.contains("client_secret=secreto%2B%26%2Fsimulado"));
                return Ok((200, r#"{"access_token":"token-simulado","token_type":"Bearer"}"#.into()));
            }
            assert_eq!(solicitud.url, "https://graph.microsoft.com/v1.0/users/correo%40example.invalid/sendMail");
            assert_eq!(solicitud.tipo, "text/plain");
            assert_eq!(solicitud.token, Some("token-simulado"));
            assert_eq!(STANDARD.decode(solicitud.cuerpo).unwrap(), mensaje);
            Ok((202, String::new()))
        }).unwrap();
        assert_eq!(peticiones, 2);
    }

    #[test]
    fn conserva_el_codigo_de_error_y_omite_textos_del_proveedor() {
        let error = graph()
            .enviar_con(b"contenido", |solicitud, _| {
                assert!(solicitud.token.is_none());
                Ok((
                    401,
                    r#"{"error":"invalid_client","error_description":"dato privado"}"#.into(),
                ))
            })
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Microsoft Entra rechazó la solicitud (HTTP 401, invalid_client)."
        );

        let error = graph()
            .enviar_con(b"contenido", |solicitud, _| {
                if solicitud.token.is_none() {
                    Ok((
                        200,
                        r#"{"access_token":"token-simulado","token_type":"Bearer"}"#.into(),
                    ))
                } else {
                    Ok((
                        403,
                        r#"{"error":{"code":"ErrorAccessDenied","message":"dato privado"}}"#.into(),
                    ))
                }
            })
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Microsoft Graph rechazó la solicitud (HTTP 403, ErrorAccessDenied)."
        );
    }
}
