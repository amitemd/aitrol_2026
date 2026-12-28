use std::fmt::Write as _;

use crate::{modulos::saas, vista_acceso::escapar};

#[derive(Clone, Copy)]
pub(crate) enum MotivoVerificacion {
    Registro,
    NuevaEmpresa,
    MisEmpresas,
}

const PLAN: &str = "Elige el plan mensual o anual. Ten a mano la cédula o el RUC de quien hará el pago en PayPhone.";
const EMPRESA: &str =
    "Después del pago, ingresa el RUC de 13 dígitos y la razón social de tu empresa.";
const CUENTA: &str = "Si es tu primera cuenta en Aitrol, escribe tu nombre completo y crea una contraseña de al menos 12 caracteres.";

pub(super) fn mensaje(
    motivo: MotivoVerificacion,
    origen: &str,
    codigo: Option<&str>,
) -> (&'static str, String, String) {
    let (instruccion, pasos, ruta) = match motivo {
        MotivoVerificacion::Registro => (
            "Vuelve a la pestaña del registro e ingresa este código.",
            [PLAN, EMPRESA, CUENTA].as_slice(),
            "/registro",
        ),
        MotivoVerificacion::NuevaEmpresa => (
            "Vuelve a la pestaña de Aitrol e ingresa este código para agregar otra empresa a tu cuenta.",
            [PLAN, EMPRESA].as_slice(),
            saas::RUTA_ALTA,
        ),
        MotivoVerificacion::MisEmpresas => (
            "Vuelve a la pestaña de Aitrol e ingresa este código para abrir Mis empresas.",
            [].as_slice(),
            saas::RUTA,
        ),
    };
    let (asunto, titulo, codigo, vigencia) = match codigo {
        Some(codigo) => (
            "Aitrol - Confirma tu correo",
            "Confirma tu correo",
            codigo,
            "El código vence en 10 minutos. Si cerraste la pestaña, vuelve a Aitrol y solicita otro.",
        ),
        None => (
            "Aitrol - Prueba del correo de registro",
            "Prueba del correo de registro",
            "123456",
            "Este código es de ejemplo. En un registro real, el código vence en 10 minutos.",
        ),
    };
    let enlace = format!("{origen}{ruta}");
    let pie = "Si tú no pediste este código, puedes ignorar el mensaje.";
    let mut texto = format!("{titulo}\n\n{instruccion}\n\nCódigo: {codigo}\n{vigencia}\n");
    let mut pasos_html = String::new();
    if !pasos.is_empty() {
        texto.push_str("\nTen a mano estos datos para registrar tu empresa\n");
        pasos_html.push_str(
            r#"<h2 style="margin:24px 0 8px;color:#f6faff;font-size:17px;line-height:1.4">Ten a mano estos datos para registrar tu empresa</h2><ol style="margin:0;padding:0 0 0 22px;color:#cbd9e8;font-size:14px;line-height:1.55">"#,
        );
        for (indice, paso) in pasos.iter().enumerate() {
            let _ = writeln!(texto, "{}. {paso}", indice + 1);
            let _ = write!(pasos_html, r#"<li style="padding:0 0 7px 3px">{paso}</li>"#);
        }
        pasos_html.push_str("</ol>");
    }
    let _ = write!(texto, "\nAbrir Aitrol: {enlace}\n\n{pie}");
    let html = format!(
        include_str!("registro.html"),
        origen = escapar(origen),
        enlace = escapar(&enlace),
        titulo = titulo,
        instruccion = instruccion,
        codigo = codigo,
        vigencia = vigencia,
        pasos = pasos_html,
        pie = pie,
    );
    (asunto, texto, html)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_correo_distingue_una_empresa_adicional_de_la_confirmacion_de_cuenta() {
        let origen = "https://erp.example.invalid";
        for (motivo, ruta, muestra_datos_empresa) in [
            (MotivoVerificacion::NuevaEmpresa, saas::RUTA_ALTA, true),
            (MotivoVerificacion::MisEmpresas, saas::RUTA, false),
        ] {
            let (_, texto, html) = mensaje(motivo, origen, Some("003805"));
            for cuerpo in [&texto, &html] {
                assert!(cuerpo.contains("003805"));
                assert!(cuerpo.contains(&format!("{origen}{ruta}")));
                assert_eq!(cuerpo.contains(EMPRESA), muestra_datos_empresa);
                assert!(!cuerpo.contains(CUENTA));
            }
        }
    }

    #[test]
    fn el_correo_de_prueba_identifica_el_codigo_de_ejemplo() {
        let (asunto, texto, html) = mensaje(
            MotivoVerificacion::Registro,
            "https://erp.example.invalid",
            None,
        );
        assert!(asunto.contains("Prueba"));
        for cuerpo in [&texto, &html] {
            assert!(cuerpo.contains("Este código es de ejemplo."));
            assert!(cuerpo.contains(PLAN));
            assert!(cuerpo.contains(EMPRESA));
            assert!(cuerpo.contains(CUENTA));
        }
    }
}
