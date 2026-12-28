use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    credenciales::{self, CodigoRecuperacion},
    persistencia::Conexion,
};

mod microsoft_graph;

#[derive(Clone, Default)]
pub(crate) struct Configuracion {
    transporte: Option<Transporte>,
    remitente: String,
    nombre_remitente: String,
    #[cfg(test)]
    simulador: Option<std::sync::Arc<dyn Fn(&[u8]) + Send + Sync>>,
}

#[derive(Clone)]
enum Transporte {
    Sendmail(PathBuf),
    Smtp(Smtp),
    MicrosoftGraph(microsoft_graph::MicrosoftGraph),
}

#[derive(Clone)]
struct Smtp {
    curl: PathBuf,
    url: String,
    usuario: String,
    clave: String,
}

fn ejecutable_curl() -> Option<PathBuf> {
    let ruta = if cfg!(windows) {
        PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/curl.exe")
    } else {
        PathBuf::from("/usr/bin/curl")
    };
    (ruta.is_absolute() && ruta.is_file()).then_some(ruta)
}

impl Smtp {
    fn leer(valor: &impl Fn(&str) -> String) -> Option<Self> {
        let curl = ejecutable_curl()?;
        let host = valor("MAIL_HOST");
        let puerto = valor("MAIL_PORT").parse::<u16>().ok().filter(|p| *p > 0)?;
        let esquema = valor("MAIL_SCHEME");
        let cifrado = valor("MAIL_ENCRYPTION");
        let esquema = match esquema.as_str() {
            "smtp" => "smtp",
            "smtps" => "smtps",
            "" | "null" if puerto == 465 || cifrado == "ssl" => "smtps",
            "" | "null" => "smtp",
            _ => return None,
        };
        let opcional = |c: &str| {
            let v = valor(c);
            if v == "null" { String::new() } else { v }
        };
        let usuario = opcional("MAIL_USERNAME");
        let clave = opcional("MAIL_PASSWORD");
        if host.is_empty()
            || host.len() > 253
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
            || usuario.is_empty() != clave.is_empty()
            || usuario.contains(':')
            || usuario.chars().any(char::is_control)
            || clave.chars().any(char::is_control)
        {
            return None;
        }
        Some(Self {
            curl,
            url: format!("{esquema}://{host}:{puerto}"),
            usuario,
            clave,
        })
    }

    fn enviar(
        &self,
        nombre: &str,
        remitente: &str,
        destinatario: &str,
        mensaje: &[u8],
    ) -> io::Result<()> {
        let ruta = std::env::temp_dir().join(format!("aitrol-correo-{nombre}.eml"));
        let mut opciones = OpenOptions::new();
        opciones.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opciones.mode(0o600);
        }
        let mut archivo = opciones.open(&ruta)?;
        let resultado = (|| {
            archivo.write_all(mensaje)?;
            drop(archivo);
            // La configuración llega por stdin para mantener la contraseña fuera de los argumentos.
            let mut proceso = Command::new(&self.curl)
                .args([
                    "--disable",
                    "--silent",
                    "--connect-timeout",
                    "5",
                    "--max-time",
                    "15",
                    "--ssl-reqd",
                    "--proto",
                    "=smtp,smtps",
                    "--config",
                    "-",
                    "--mail-from",
                    remitente,
                    "--mail-rcpt",
                    destinatario,
                    "--upload-file",
                ])
                .arg(&ruta)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            let mut entrada = proceso
                .stdin
                .take()
                .ok_or_else(|| io::Error::other("Correo saliente no disponible"))?;
            let escrito = (|| {
                writeln!(entrada, "url = {}", citar_curl(&self.url))?;
                if !self.usuario.is_empty() {
                    writeln!(
                        entrada,
                        "user = {}",
                        citar_curl(&format!("{}:{}", self.usuario, self.clave))
                    )?;
                }
                Ok::<_, io::Error>(())
            })();
            drop(entrada);
            let estado = proceso.wait()?;
            escrito?;
            if !estado.success() {
                return Err(io::Error::other("No se pudo enviar el correo"));
            }
            Ok(())
        })();
        let _ = fs::remove_file(ruta);
        resultado
    }
}

fn citar_curl(valor: &str) -> String {
    format!("\"{}\"", valor.replace('\\', "\\\\").replace('"', "\\\""))
}

fn fecha_correo(segundos: u64) -> String {
    let dias = segundos / 86400;
    let semana = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][(dias % 7) as usize];
    let meses = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let bisiesto = |anio: u64| {
        anio.is_multiple_of(4) && (!anio.is_multiple_of(100) || anio.is_multiple_of(400))
    };
    let mut restantes = dias;
    let mut anio = 1970;
    while restantes >= 365 + u64::from(bisiesto(anio)) {
        restantes -= 365 + u64::from(bisiesto(anio));
        anio += 1;
    }
    let dias_mes = [
        31,
        28 + u64::from(bisiesto(anio)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut mes = 0;
    while restantes >= dias_mes[mes] {
        restantes -= dias_mes[mes];
        mes += 1;
    }
    format!(
        "{semana}, {:02} {} {anio:04} {:02}:{:02}:{:02} +0000",
        restantes + 1,
        meses[mes],
        segundos / 3600 % 24,
        segundos / 60 % 60,
        segundos % 60
    )
}

pub(crate) fn es_clave_configuracion(clave: &str) -> bool {
    clave == "AITROL_SENDMAIL_PATH"
        || clave.starts_with("MAIL_")
        || clave.starts_with("MICROSOFT_GRAPH_")
}

impl Configuracion {
    pub(crate) fn leer(valor: impl Fn(&str) -> String) -> Self {
        let remitente = valor("MAIL_FROM_ADDRESS");
        let nombre_remitente = valor("MAIL_FROM_NAME");
        let nombre_remitente = nombre_remitente.trim();
        let nombre_remitente = if nombre_remitente.len() <= 160
            && !nombre_remitente.chars().any(char::is_control)
            && nombre_remitente != "null"
        {
            nombre_remitente.to_owned()
        } else {
            String::new()
        };
        let mailer = valor("MAIL_MAILER");
        let configurado = valor("AITROL_SENDMAIL_PATH");
        let transporte = if !credenciales::correo_valido(&remitente) {
            None
        } else if mailer == "microsoft-graph" {
            microsoft_graph::MicrosoftGraph::leer(&valor, &remitente)
                .map(Transporte::MicrosoftGraph)
        } else if !configurado.is_empty() {
            Some(PathBuf::from(configurado))
                .filter(|p| p.is_absolute() && p.is_file())
                .map(Transporte::Sendmail)
        } else if mailer == "sendmail" && cfg!(target_os = "linux") {
            Some(PathBuf::from("/usr/sbin/sendmail"))
                .filter(|p| p.is_file())
                .map(Transporte::Sendmail)
        } else if mailer == "smtp" {
            Smtp::leer(&valor).map(Transporte::Smtp)
        } else {
            None
        };
        Self {
            transporte,
            remitente,
            nombre_remitente,
            #[cfg(test)]
            simulador: None,
        }
    }

    pub(crate) fn disponible(&self) -> bool {
        #[cfg(test)]
        if self.simulador.is_some() {
            return true;
        }
        self.transporte.is_some()
    }

    #[cfg(test)]
    pub(crate) fn simulado(
        remitente: &str,
        recibir: impl Fn(&[u8]) + Send + Sync + 'static,
    ) -> Self {
        Self {
            transporte: None,
            remitente: remitente.into(),
            nombre_remitente: String::new(),
            simulador: Some(std::sync::Arc::new(recibir)),
        }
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
        self.enviar_alternativo(destinatario, asunto, mensaje, None)
    }

    pub(crate) fn enviar_verificacion(&self, destinatario: &str, codigo: &str) -> io::Result<()> {
        if codigo.len() != 6 || !codigo.bytes().all(|b| b.is_ascii_digit()) {
            return Err(io::Error::other("Código de verificación inválido"));
        }
        let texto = format!(
            "Tu código de verificación de Aitrol es {codigo}. Vence en 10 minutos. Si no solicitaste el acceso, ignora este correo."
        );
        let html = format!(
            r#"<!doctype html><html lang="es"><body style="margin:0;background:#102239;color:#f4f7fb;font-family:Arial,sans-serif"><table role="presentation" width="100%" cellspacing="0" cellpadding="0" style="background:#102239"><tr><td align="center" style="padding:32px 12px"><table role="presentation" width="100%" cellspacing="0" cellpadding="0" style="max-width:480px;background:#162a43;border:1px solid #395571;border-radius:16px"><tr><td style="padding:32px"><div style="color:#8ac5ff;font-size:22px;font-weight:bold;letter-spacing:4px">AITROL</div><p style="color:#bacce0;font-size:13px;margin:4px 0 28px">ERP administrativo</p><h1 style="color:#fff;font-size:26px;margin:0 0 16px">Confirma tu correo</h1><p style="color:#d8e5f2;font-size:15px;line-height:1.6">Ingresa este código en Aitrol para continuar con tu registro.</p><div style="background:#0b1b30;border:1px solid #528bd6;border-radius:10px;padding:20px;text-align:center;color:#fff;font-size:32px;font-weight:bold;letter-spacing:8px">{codigo}</div><p style="color:#bacce0;font-size:14px;line-height:1.6;margin-top:24px">El código vence en 10 minutos. Si no solicitaste el acceso, puedes ignorar este mensaje.</p></td></tr></table></td></tr></table></body></html>"#
        );
        self.enviar_alternativo(
            destinatario,
            "Aitrol - Confirma tu correo",
            &texto,
            Some(&html),
        )
    }

    fn enviar_alternativo(
        &self,
        destinatario: &str,
        asunto: &str,
        mensaje: &str,
        html: Option<&str>,
    ) -> io::Result<()> {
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
        if !self.disponible() {
            return Err(io::Error::other("Correo saliente no configurado"));
        }
        let asunto = cabecera_utf8(asunto);
        let from = if self.nombre_remitente.is_empty() {
            self.remitente.clone()
        } else {
            format!(
                "{} <{}>",
                cabecera_utf8(&self.nombre_remitente),
                self.remitente
            )
        };
        let mut aleatorio = [0u8; 16];
        getrandom::fill(&mut aleatorio)
            .map_err(|_| io::Error::other("No se pudo preparar el correo"))?;
        let nombre: String = aleatorio.iter().map(|b| format!("{b:02x}")).collect();
        let segundos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs();
        let dominio = self.remitente.split_once('@').unwrap().1;
        let mut correo = Vec::new();
        write!(
            correo,
            "Date: {}\r\nMessage-ID: <{nombre}@{dominio}>\r\nFrom: {from}\r\nTo: {destinatario}\r\nSubject: {asunto}\r\nMIME-Version: 1.0\r\n",
            fecha_correo(segundos)
        )?;
        let parte = |correo: &mut Vec<u8>, tipo: &str, contenido: &str| -> io::Result<()> {
            write!(
                correo,
                "Content-Type: {tipo}; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n"
            )?;
            let cuerpo = STANDARD.encode(contenido.replace("\r\n", "\n").replace('\n', "\r\n"));
            for linea in cuerpo.as_bytes().chunks(76) {
                correo.write_all(linea)?;
                correo.write_all(b"\r\n")?;
            }
            Ok(())
        };
        if let Some(html) = html {
            correo.write_all(b"Content-Type: multipart/alternative; boundary=\"aitrol-verificacion\"\r\n\r\n--aitrol-verificacion\r\n")?;
            parte(&mut correo, "text/plain", mensaje)?;
            correo.write_all(b"--aitrol-verificacion\r\n")?;
            parte(&mut correo, "text/html", html)?;
            correo.write_all(b"--aitrol-verificacion--\r\n")?;
        } else {
            parte(&mut correo, "text/plain", mensaje)?;
        }
        #[cfg(test)]
        if let Some(simulador) = &self.simulador {
            simulador(&correo);
            return Ok(());
        }
        let transporte = match self
            .transporte
            .as_ref()
            .ok_or_else(|| io::Error::other("Correo saliente no configurado"))?
        {
            Transporte::Smtp(smtp) => {
                return smtp.enviar(&nombre, &self.remitente, destinatario, &correo);
            }
            Transporte::MicrosoftGraph(graph) => return graph.enviar(&correo),
            Transporte::Sendmail(ruta) => ruta,
        };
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
        let escrito = entrada.write_all(&correo);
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

fn cabecera_utf8(texto: &str) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut palabras = Vec::new();
    let mut palabra = String::new();
    for c in texto.chars() {
        if palabra.len() + c.len_utf8() > 36 {
            palabras.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(&palabra)));
            palabra.clear();
        }
        palabra.push(c);
    }
    if !palabra.is_empty() {
        palabras.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(palabra)));
    }
    palabras.join("\r\n ")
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

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn graph_distingue_credenciales_de_entra_de_la_configuracion_smtp() {
        let mut valores = HashMap::from([
            ("MAIL_MAILER", "microsoft-graph"),
            ("MAIL_FROM_ADDRESS", "remitente@example.invalid"),
            ("MAIL_FROM_NAME", "Aitrol Registro"),
            ("MAIL_TIMEOUT_SECONDS", "20"),
            ("AITROL_SENDMAIL_PATH", "/ruta/anterior/sendmail"),
            (
                "MICROSOFT_GRAPH_TENANT_ID",
                "00000000-0000-0000-0000-000000000001",
            ),
            (
                "MICROSOFT_GRAPH_CLIENT_ID",
                "00000000-0000-0000-0000-000000000002",
            ),
            ("MICROSOFT_GRAPH_CLIENT_SECRET", "simulado"),
        ]);
        let leer = |valores: &HashMap<&str, &str>| {
            Configuracion::leer(|k| valores.get(k).copied().unwrap_or_default().into())
        };
        let config = leer(&valores);
        assert_eq!(config.nombre_remitente, "Aitrol Registro");
        if ejecutable_curl().is_some() {
            assert!(matches!(
                config.transporte,
                Some(Transporte::MicrosoftGraph(_))
            ));
        }
        valores.insert("MICROSOFT_GRAPH_TENANT_ID", "../tenant");
        assert!(!leer(&valores).disponible());
        valores.insert(
            "MICROSOFT_GRAPH_TENANT_ID",
            "00000000-0000-0000-0000-000000000001",
        );
        valores.insert("MICROSOFT_GRAPH_CLIENT_SECRET", "");
        assert!(!leer(&valores).disponible());
    }

    #[test]
    fn el_mensaje_de_verificacion_conserva_el_remitente_y_el_html_en_mime() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use std::sync::{Arc, Mutex};
        let capturado = Arc::new(Mutex::new(Vec::new()));
        let salida = Arc::clone(&capturado);
        let mut config = Configuracion::simulado("remitente@example.invalid", move |correo| {
            *salida.lock().unwrap() = correo.to_vec();
        });
        config.nombre_remitente = "Aitrol Registro".into();
        config
            .enviar_verificacion("destino@example.invalid", "123456")
            .unwrap();
        let correo = capturado.lock().unwrap();
        let mime = std::str::from_utf8(&correo).unwrap();
        assert!(mime.contains(&format!(
            "From: =?UTF-8?B?{}?= <remitente@example.invalid>\r\nTo: destino@example.invalid",
            STANDARD.encode("Aitrol Registro")
        )));
        assert!(mime.contains("Content-Type: multipart/alternative"));
        for tipo in ["text/plain", "text/html"] {
            let prefijo = format!(
                "Content-Type: {tipo}; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n"
            );
            let (_, parte) = mime.split_once(&prefijo).unwrap();
            let (cuerpo, _) = parte.split_once("\r\n--aitrol-verificacion").unwrap();
            let cuerpo = STANDARD.decode(cuerpo.replace("\r\n", "")).unwrap();
            assert!(std::str::from_utf8(&cuerpo).unwrap().contains("123456"));
        }
    }

    #[test]
    fn smtp_requiere_configuracion_completa_y_cifrado() {
        assert_eq!(fecha_correo(0), "Thu, 01 Jan 1970 00:00:00 +0000");
        assert_eq!(fecha_correo(1709210096), "Thu, 29 Feb 2024 12:34:56 +0000");
        let mut valores = HashMap::from([
            ("MAIL_MAILER", "smtp"),
            ("MAIL_HOST", "smtp.example.invalid"),
            ("MAIL_PORT", "587"),
            ("MAIL_USERNAME", "correo@example.invalid"),
            ("MAIL_PASSWORD", r#"clave:"simulada\"#),
            ("MAIL_FROM_ADDRESS", "correo@example.invalid"),
        ]);
        let leer = |valores: &HashMap<&str, &str>| {
            Configuracion::leer(|k| valores.get(k).copied().unwrap_or_default().into())
        };
        let config = leer(&valores);
        if ejecutable_curl().is_some() {
            let Some(Transporte::Smtp(smtp)) = config.transporte else {
                panic!("SMTP con configuración completa debe estar disponible");
            };
            assert_eq!(smtp.url, "smtp://smtp.example.invalid:587");
            assert_eq!(citar_curl(&smtp.clave), r#""clave:\"simulada\\""#);
            valores.insert("MAIL_PORT", "465");
            let Some(Transporte::Smtp(smtp)) = leer(&valores).transporte else {
                panic!("SMTP implícito debe estar disponible");
            };
            assert_eq!(smtp.url, "smtps://smtp.example.invalid:465");
        }
        valores.remove("MAIL_PASSWORD");
        assert!(!leer(&valores).disponible());
        valores.insert("MAIL_PASSWORD", "simulada");
        valores.insert("MAIL_HOST", "https://smtp.example.invalid");
        assert!(!leer(&valores).disponible());
        valores.insert("MAIL_HOST", "smtp.example.invalid");
        valores.insert("MAIL_FROM_ADDRESS", "correo inválido");
        assert!(!leer(&valores).disponible());
    }
}
