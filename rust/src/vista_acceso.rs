use std::{fmt::Write, sync::OnceLock};

use axum::response::Html;
use serde_json::Value;

pub(crate) const IDIOMAS: [(&str, &str); 6] = [
    ("es", "Español"),
    ("en", "English"),
    ("pt", "Português"),
    ("it", "Italiano"),
    ("fr", "Français"),
    ("zh_CN", "简体中文"),
];
const AREAS: [(&str, &str); 8] = [
    ("empresas", "Empresas"),
    ("medica", "Administración médica"),
    ("contabilidad", "Contabilidad"),
    ("inventario", "Inventario"),
    ("tributacion", "Tributación"),
    ("importaciones", "Importaciones"),
    ("logistica", "Logística"),
    ("servicios", "Servicios"),
];
const LOGIN: &str = r#"<header class="access-heading">
    <h1 id="access-title">{titulo}</h1><p>{introduccion}</p>
</header>
{aviso}
<form method="POST" action="/login" class="access-form" data-login-form>
    <div class="access-field">
        <label for="email">{correo}</label>
        <input id="email" name="email" type="email" autocomplete="username" maxlength="255"
            placeholder="nombre@empresa.com" required>
    </div>
    <div class="access-field">
        <div class="access-field-heading"><label for="password">{clave}</label></div>
        <div class="access-password">
            <input id="password" name="password" type="password" autocomplete="current-password" maxlength="255" required>
            <button class="access-password-toggle" type="button" data-password-toggle aria-controls="password"
                aria-label="{mostrar}" aria-pressed="false" hidden><span class="access-eye" aria-hidden="true"></span></button>
        </div>
    </div>
    <a href="/forgot-password">{recuperar}</a>
    <button class="btn btn-primary access-button access-login-submit" type="submit">
        <span class="access-progress" aria-hidden="true" hidden></span>
        <span data-submit-label>{entrar}</span>
    </button>
</form>
<p class="visually-hidden" data-login-feedback role="status"></p>"#;

pub fn idioma_valido(idioma: &str) -> Option<&'static str> {
    IDIOMAS
        .iter()
        .find(|(codigo, _)| codigo == &idioma)
        .map(|(codigo, _)| *codigo)
}

pub fn empresa_inicial(
    idioma: &str,
    datos: &std::collections::HashMap<String, String>,
    mensaje: Option<(&str, &str)>,
) -> Html<String> {
    let titulo = texto(idioma, "Registrar empresa");
    let mut contenido = format!(
        r#"<header class="access-heading"><h1 id="access-title">{titulo}</h1>
        <p>{}</p></header>"#,
        texto(
            idioma,
            "Completa estos datos para abrir el espacio de trabajo de tu empresa."
        )
    );
    if let Some(("", aviso)) = mensaje {
        write!(
            contenido,
            r#"<p class="access-error" role="alert">{}</p>"#,
            texto(idioma, aviso)
        )
        .unwrap();
    }
    contenido.push_str(r#"<form method="post" action="/empresa-inicial" class="access-form" data-empresa-inicial>"#);
    for campo in crate::modulos::empresas::CAMPOS {
        let clave = campo.clave;
        let etiqueta = texto(idioma, campo.etiqueta);
        let valor = escapar(datos.get(clave).map_or("", String::as_str));
        let obligatorio = if campo.requerido { "required" } else { "" };
        let formato = if clave == "ruc" {
            r#"inputmode="numeric" pattern="[0-9]{13}""#
        } else {
            ""
        };
        let error = mensaje.filter(|(campo, _)| *campo == clave);
        let accesibilidad = if error.is_some() {
            format!(r#"aria-invalid="true" aria-describedby="{clave}-error""#)
        } else {
            String::new()
        };
        write!(
            contenido,
            r#"<div class="access-field"><label for="{clave}">{etiqueta}</label>
            <input id="{clave}" name="{clave}" type="{}" maxlength="{}" value="{valor}"
            {obligatorio} {formato} {accesibilidad}>"#,
            campo.tipo, campo.limite
        )
        .unwrap();
        if let Some((_, aviso)) = error {
            write!(
                contenido,
                r#"<p id="{clave}-error" class="access-error" role="alert">{}</p>"#,
                texto(idioma, aviso)
            )
            .unwrap();
        }
        contenido.push_str("</div>");
    }
    write!(
        contenido,
        r#"<button type="submit" class="btn btn-primary access-button">{titulo}</button></form>
        <form method="post" action="/logout" class="access-company-logout"
            data-accion-confirmar="¿Deseas salir del sistema?" data-confirmar-titulo="{}"
            data-confirmar-boton="Sí, cerrar sesión" data-confirmar-cancelar="Seguir trabajando">
        <button type="submit" class="btn access-logout-button">{}</button></form>"#,
        texto(idioma, "Cerrar sesión"),
        texto(idioma, "Cerrar sesión")
    )
    .unwrap();
    pagina(idioma, &titulo, &contenido, "")
}

pub fn cambio_inicial(
    idioma: &str,
    error: Option<crate::credenciales::ErrorClave>,
) -> Html<String> {
    let t = |clave| texto(idioma, clave);
    let titulo = t("Establece tu contraseña");
    let mut contenido = format!(
        r#"<header class="access-heading"><h1 id="access-title">{titulo}</h1><p>{}</p></header>"#,
        t("Cambia tu contraseña inicial para continuar. Usa al menos 12 caracteres.")
    );
    if let Some(("", mensaje)) = error {
        write!(
            contenido,
            r#"<p class="access-error" role="alert">{}</p>"#,
            t(mensaje)
        )
        .unwrap();
    }
    contenido
        .push_str(r#"<form method="post" action="/establecer-contrasena" class="access-form">"#);
    for (campo, etiqueta, autocompletar, minimo) in [
        (
            "current_password",
            "Contraseña inicial",
            "current-password",
            "",
        ),
        (
            "password",
            "Nueva contraseña",
            "new-password",
            r#"minlength="12""#,
        ),
        (
            "password_confirmation",
            "Confirmar contraseña",
            "new-password",
            r#"minlength="12""#,
        ),
    ] {
        let mensaje = error.filter(|(nombre, _)| *nombre == campo);
        let accesible = mensaje.map_or_else(String::new, |_| {
            format!(r#"aria-invalid="true" aria-describedby="{campo}-error""#)
        });
        write!(
            contenido,
            r#"<div class="access-field"><label for="{campo}">{}</label>
            <input id="{campo}" name="{campo}" type="password" autocomplete="{autocompletar}"
            maxlength="72" {minimo} {accesible} required>"#,
            t(etiqueta)
        )
        .unwrap();
        if let Some((_, mensaje)) = mensaje {
            write!(
                contenido,
                r#"<p id="{campo}-error" class="access-error" role="alert">{}</p>"#,
                t(mensaje)
            )
            .unwrap();
        }
        contenido.push_str("</div>");
    }
    write!(
        contenido,
        r#"<button type="submit" class="btn btn-primary access-button">{}</button></form>
        <form method="post" action="/logout" class="mt-3">
        <button type="submit" class="btn btn-link access-back">{}</button></form>"#,
        t("Guardar y continuar"),
        t("Cerrar sesión")
    )
    .unwrap();
    pagina(idioma, &titulo, &contenido, "")
}

pub fn login(idioma: &str, mensaje: &str) -> Html<String> {
    let titulo = texto(idioma, "Iniciar sesión");
    let aviso = if mensaje.is_empty() {
        String::new()
    } else {
        format!(
            r#"<p class="access-status" role="alert">{}</p>"#,
            texto(idioma, mensaje)
        )
    };
    let contenido = traducir(
        LOGIN,
        idioma,
        &[
            ("{titulo}", "Iniciar sesión"),
            ("{introduccion}", "Ingresa con tu cuenta de trabajo."),
            ("{correo}", "Correo electrónico"),
            ("{clave}", "Contraseña"),
            ("{mostrar}", "Mostrar contraseña"),
            ("{recuperar}", "¿Olvidaste tu contraseña?"),
            ("{entrar}", "Entrar al ERP"),
        ],
    )
    .replace("{aviso}", &aviso);

    pagina(
        idioma,
        &titulo,
        &contenido,
        r#"<script src="/auth.js" defer></script>"#,
    )
}

pub fn recuperacion(idioma: &str) -> Html<String> {
    let titulo = texto(idioma, "Recuperar contraseña");
    let contenido = format!(
        r#"<header class="access-heading"><h1 id="access-title">{titulo}</h1>
        <p>La recuperación de contraseña está disponible en el acceso habitual de Aitrol.</p></header>
        <a href="/login">Volver al inicio de sesión</a>"#
    );
    pagina(idioma, &titulo, &contenido, "")
}

pub fn pagina(idioma: &str, titulo: &str, contenido: &str, script: &str) -> Html<String> {
    let mut idiomas = String::new();
    for (codigo, nombre) in IDIOMAS {
        let seleccionado = if codigo == idioma { " selected" } else { "" };
        write!(
            idiomas,
            r#"<option value="{codigo}" lang="{}"{seleccionado}>{nombre}</option>"#,
            codigo.replace('_', "-")
        )
        .unwrap();
    }
    let (diapositivas, selectores) = galeria();
    Html(
        traducir(
            include_str!("acceso.html"),
            idioma,
            &[
                ("{producto}", "ERP administrativo"),
                ("{etiqueta_idioma}", "Idioma"),
                ("{aplicar}", "Aplicar"),
            ],
        )
        .replace("{idioma}", &idioma.replace('_', "-"))
        .replace("{titulo}", titulo)
        .replace("{diapositivas}", diapositivas)
        .replace("{selectores}", selectores)
        .replace("{idiomas}", &idiomas)
        .replace("{script}", script)
        .replace("{contenido}", contenido),
    )
}

pub fn escapar(valor: &str) -> String {
    valor
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(crate) fn texto(idioma: &str, clave: &str) -> String {
    static DICT: OnceLock<Vec<Value>> = OnceLock::new();
    let traducciones = DICT.get_or_init(|| {
        [
            include_str!("../../lang/es.json"),
            include_str!("../../lang/en.json"),
            include_str!("../../lang/pt.json"),
            include_str!("../../lang/it.json"),
            include_str!("../../lang/fr.json"),
            include_str!("../../lang/zh_CN.json"),
        ]
        .map(|json| serde_json::from_str(json).unwrap_or(Value::Null))
        .into()
    });
    let indice = IDIOMAS
        .iter()
        .position(|(codigo, _)| codigo == &idioma)
        .unwrap_or(0);
    escapar(
        traducciones[indice]
            .get(clave)
            .and_then(Value::as_str)
            .unwrap_or(clave),
    )
}

fn traducir(plantilla: &str, idioma: &str, claves: &[(&str, &str)]) -> String {
    claves
        .iter()
        .fold(plantilla.to_owned(), |html, (marca, clave)| {
            html.replace(marca, &texto(idioma, clave))
        })
}

fn galeria() -> &'static (String, String) {
    static GALERIA: OnceLock<(String, String)> = OnceLock::new();
    GALERIA.get_or_init(|| {
        let mut fotos = String::new();
        let mut botones = String::new();
        for (indice, (archivo, etiqueta)) in AREAS.iter().enumerate() {
            let activo = indice == 0;
            let clase = if activo { " is-active" } else { "" };
            let prioridad = if activo { "high" } else { "low" };
            let oculto = !activo;
            write!(fotos, r#"<figure class="access-slide{clase}" data-showcase-slide aria-hidden="{oculto}">
                <picture><source media="(min-width: 768px)" srcset="/auth-erp/{archivo}.jpg">
                <img src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7"
                    alt="" draggable="false" decoding="async" fetchpriority="{prioridad}"></picture>
                <figcaption>{etiqueta}</figcaption></figure>"#).unwrap();
            write!(botones, r#"<button type="button" data-showcase-select aria-label="{etiqueta}"
                aria-controls="access-showcase-photos" aria-current="{activo}"></button>"#).unwrap();
        }
        (fotos, botones)
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn registro_inicial_reutiliza_la_vista_de_acceso_y_conserva_los_datos() {
        let datos = [("razon_social".into(), "Empresa \"Matriz\"".into())].into();
        let Html(html) = empresa_inicial("es", &datos, Some(("ruc", "Revisa el RUC.")));
        assert!(html.contains("Registrar empresa"));
        assert!(html.contains(r#"action="/empresa-inicial""#));
        assert!(html.contains(r#"aria-describedby="ruc-error""#));
        assert!(html.contains("Empresa &quot;Matriz&quot;"));
        assert!(html.contains(r#"action="/logout""#));
    }

    #[test]
    fn reproduce_el_contrato_visual_y_de_javascript_del_acceso() {
        let html = login("es", "Clave <inválida>").0;
        for marca in [
            "access-shell",
            "access-brand",
            "data-auth-showcase",
            "/aitrol-brand.css",
            "data-password-toggle",
            "data-login-feedback",
            "/auth.js",
            "/idioma",
            "/forgot-password",
        ] {
            assert!(html.contains(marca), "{marca}");
        }
        assert_eq!(html.matches("data-showcase-slide").count(), 8);
        assert_eq!(html.matches("is-active").count(), 1);
        assert!(html.contains("Clave &lt;inválida&gt;"));
        assert!(!html.contains(r#"name="referrer""#));
    }
}
