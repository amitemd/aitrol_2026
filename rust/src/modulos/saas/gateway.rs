use std::{
    io::Write,
    process::{Command, Stdio},
};

use serde_json::{Value, json};

use super::datos::Pago;

#[derive(Clone, Default)]
pub(crate) struct Configuracion {
    origen: String,
    token: String,
    modo: String,
    #[cfg(test)]
    pub(crate) simulador: Option<std::sync::Arc<Simulador>>,
}

#[cfg(test)]
pub(crate) type Simulador = dyn Fn(&str, &str, Option<&Value>) -> (u16, Value) + Send + Sync;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Error {
    Configuracion,
    Servicio,
    Inconsistente,
    Ambiente,
    Dominio,
    Frecuencia,
}

impl Configuracion {
    pub(crate) fn leer(valor: impl Fn(&str) -> String) -> Self {
        let token = valor("AITROL_PASARELA_TOKEN");
        let url = valor("AITROL_PASARELA_URL");
        let modo = valor("AITROL_PASARELA_MODO");
        let modo = if modo.is_empty() { "live".into() } else { modo };
        let url = if url.is_empty() {
            "https://registro.aitrol.com".into()
        } else {
            url
        };
        let origen = crate::nativo::origen_publico(&url)
            .ok()
            .map(|(_, o)| o)
            .unwrap_or_default();
        let permite_http = modo == "demo"
            && (origen.starts_with("http://127.0.0.1:") || origen.starts_with("http://localhost:"));
        if !matches!(modo.as_str(), "live" | "test" | "demo")
            || !(origen.starts_with("https://") || permite_http)
            || !(8..=512).contains(&token.len())
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
        {
            return Self::default();
        }
        Self {
            origen,
            token,
            modo,
            #[cfg(test)]
            simulador: None,
        }
    }

    pub(crate) fn disponible(&self) -> bool {
        !self.origen.is_empty() && !self.token.is_empty()
    }

    pub(super) fn modo(&self) -> &str {
        &self.modo
    }

    fn pedir(
        &self,
        metodo: &str,
        ruta: &str,
        cuerpo: Option<&Value>,
        modo: &str,
    ) -> Result<(u16, Value), Error> {
        if !self.disponible() {
            return Err(Error::Configuracion);
        }
        if self.modo != modo {
            return Err(Error::Ambiente);
        }
        #[cfg(test)]
        if let Some(simulador) = &self.simulador {
            return Ok(simulador(metodo, ruta, cuerpo));
        }
        let curl = if cfg!(windows) {
            std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or(Error::Configuracion)?)
                .join("System32/curl.exe")
        } else {
            std::path::PathBuf::from("/usr/bin/curl")
        };
        let protocolo = if self.origen.starts_with("https://") {
            "=https"
        } else {
            "=http"
        };
        let mut hijo = Command::new(curl)
            .args([
                "--disable",
                "--silent",
                "--show-error",
                "--connect-timeout",
                "5",
                "--max-time",
                "15",
                "--max-filesize",
                "262144",
                "--proto",
                protocolo,
                "--config",
                "-",
                "--write-out",
                "\n%{http_code}",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Error::Servicio)?;
        let citar = |s: &str| {
            format!(
                "\"{}\"",
                s.replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('\n', "\\n")
                    .replace('\r', "\\r")
            )
        };
        let mut entrada = hijo.stdin.take().ok_or(Error::Servicio)?;
        let escrito = (|| -> std::io::Result<()> {
            writeln!(
                entrada,
                "url = {}\nrequest = {}\nheader = {}\nheader = {}\nheader = {}",
                citar(&format!("{}{}", self.origen, ruta)),
                citar(metodo),
                citar(&format!("Authorization: Bearer {}", self.token)),
                citar(&format!("X-Expected-Mode: {modo}")),
                citar("Accept: application/json")
            )?;
            if let Some(datos) = cuerpo {
                writeln!(
                    entrada,
                    "header = \"Content-Type: application/json\"\ndata = {}",
                    citar(&datos.to_string())
                )?;
            }
            Ok(())
        })();
        drop(entrada);
        let salida = hijo.wait_with_output().map_err(|_| Error::Servicio)?;
        escrito.map_err(|_| Error::Servicio)?;
        if !salida.status.success() || salida.stdout.len() > 262_150 {
            return Err(Error::Servicio);
        }
        let texto = String::from_utf8(salida.stdout).map_err(|_| Error::Servicio)?;
        let (json, codigo) = texto.rsplit_once('\n').ok_or(Error::Servicio)?;
        let codigo = codigo.parse().map_err(|_| Error::Servicio)?;
        let datos = serde_json::from_str(json).map_err(|_| Error::Servicio)?;
        Ok((codigo, datos))
    }

    pub(super) fn verificar_integracion(&self) -> Result<(), Error> {
        self.comprobar_conexion().map(|_| ())
    }

    pub(super) fn comprobar_conexion(&self) -> Result<bool, Error> {
        Ok(self.integracion()?["return_configured"] == true)
    }

    fn integracion(&self) -> Result<Value, Error> {
        let (codigo, d) = self.pedir("GET", "/api/v1/integration", None, &self.modo)?;
        if codigo != 200 {
            return Err(Error::Servicio);
        }
        if d["mode"] != self.modo
            || d["mode_matches"] != true
            || d["provider"] != "payphone"
            || d["currency"] != "USD"
            || d["demo"] != (self.modo != "live")
        {
            return Err(Error::Ambiente);
        }
        if d["response_url"] != format!("{}/return", self.origen) {
            return Err(Error::Dominio);
        }
        Ok(d)
    }

    pub(super) fn consultar(
        &self,
        pago: &Pago,
        iniciar: bool,
    ) -> Result<Option<Confirmacion>, Error> {
        let ruta = if let Some(id) = &pago.id_pago {
            format!("/api/v1/payments/{id}")
        } else {
            format!("/api/v1/payments/reference/{}", pago.referencia)
        };
        let (mut codigo, mut d) = self.pedir("GET", &ruta, None, &pago.modo)?;
        if codigo == 404 && pago.id_pago.is_none() {
            if !iniciar {
                return Ok(None);
            }
            if pago.meses == 12 && self.integracion()?["monthly_recurrence"]["default"] == true {
                return Err(Error::Frecuencia);
            }
            let descripcion = if pago.meses == 12 { "Plan Aitrol (anual)" } else { "Plan Aitrol (mensual)" };
            let tipo = if pago.ruc.len() == 13 { "04" } else { "05" };
            let cuerpo = json!({
                "reference": pago.referencia,
                "amount": pago.monto,
                "amountWithTax": pago.gravado,
                "tax": pago.impuesto,
                "currency": "USD",
                "description": descripcion,
                "payment_method": "redirect",
                "prefill_customer": true,
                "customer": {"email": pago.correo, "document": pago.ruc},
                "billing": {"tipo_documento": tipo},
                "metadata": {"registro_id": pago.solicitud},
            });
            (codigo, d) = self.pedir("POST", "/api/v1/payments", Some(&cuerpo), &pago.modo)?;
        }
        if !matches!(codigo, 200 | 201 | 202) {
            return Err(if codigo == 409 {
                Error::Ambiente
            } else {
                Error::Servicio
            });
        }
        let confirmacion = self.comprobar(pago, &d)?;
        if iniciar && confirmacion.url.is_some() && !d["subscription"].is_null() {
            let esperada = if pago.meses == 12 { "yearly" } else { "monthly" };
            if d["subscription"]["frequency"] != esperada {
                return Err(Error::Frecuencia);
            }
        }
        if (!iniciar || confirmacion.url.is_none())
            && matches!(confirmacion.estado.as_str(), "pending" | "review")
        {
            let ruta = format!("/api/v1/payments/{}/verify", confirmacion.id);
            if let Ok((200, actualizado)) = self.pedir("POST", &ruta, None, &pago.modo) {
                return self.comprobar(pago, &actualizado).map(Some);
            }
        }
        Ok(Some(confirmacion))
    }

    pub(super) fn comprobar(&self, pago: &Pago, d: &Value) -> Result<Confirmacion, Error> {
        let id = d["id"]
            .as_str()
            .filter(|id| identificador(id))
            .ok_or(Error::Inconsistente)?;
        if pago.id_pago.as_ref().is_some_and(|anterior| anterior != id)
            || d["reference"] != pago.referencia
            || d["currency"] != "USD"
            || d["provider"] != "payphone"
            || d["mode"] != pago.modo
            || d["demo"] != (pago.modo != "live")
            || d["amount"].as_u64() != Some(pago.monto)
            || d["tax"].as_u64() != Some(pago.impuesto)
            || d["amountWithTax"].as_u64() != Some(pago.gravado)
        {
            return Err(Error::Inconsistente);
        }
        let estado = d["status"]
            .as_str()
            .filter(|s| {
                matches!(
                    *s,
                    "created"
                        | "preparing"
                        | "pending"
                        | "review"
                        | "paid"
                        | "rejected"
                        | "canceled"
                )
            })
            .ok_or(Error::Inconsistente)?;
        let transaccion = d["transactionId"]
            .as_u64()
            .filter(|n| *n > 0 && *n <= i64::MAX as u64);
        if estado == "paid" && (transaccion.is_none() || d["confirmed_at"].as_str().is_none()) {
            return Err(Error::Inconsistente);
        }
        let enlace_suscripcion = d["subscription"]["id"] == id
            && matches!(d["subscription"]["frequency"].as_str(), Some("monthly" | "yearly"));
        let url = d["payment_url"]
            .as_str()
            .filter(|s| {
                *s == format!("{}/pay/{id}", self.origen)
                    || (enlace_suscripcion && *s == format!("{}/suscribir/{id}", self.origen))
            })
            .map(str::to_owned);
        if d["payment_url"].as_str().is_some() && url.is_none() {
            return Err(Error::Inconsistente);
        }
        Ok(Confirmacion {
            id: id.into(),
            estado: estado.into(),
            transaccion,
            url,
            vence_en: d["expires_at"].as_str().map(str::to_owned),
            conciliacion_en_curso: matches!(d["verification"].as_str(), Some("pending" | "unverified" | "confirmation_unavailable")),
            consulta_inconclusa: matches!(d["verification"].as_str(), Some("lookup_denied" | "lookup_unavailable")),
            sin_transaccion: d["verification"] == "not_found" && d.get("transactionId").is_some_and(Value::is_null),
        })
    }
}

pub(super) fn identificador(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub(super) struct Confirmacion {
    pub id: String,
    pub estado: String,
    pub transaccion: Option<u64>,
    pub url: Option<String>,
    pub vence_en: Option<String>,
    pub conciliacion_en_curso: bool,
    pub consulta_inconclusa: bool,
    pub sin_transaccion: bool,
}
