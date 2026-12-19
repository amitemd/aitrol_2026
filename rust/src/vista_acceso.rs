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
const AREAS: [(&str, &str, &str, &str); 8] = [
    ("empresas", "Empresas", "Tus empresas, bajo control.", "Centraliza la administración de una o varias empresas."),
    ("medica", "Administración médica", "Coordina la atención médica.", "Gestiona pacientes, citas y servicios de salud."),
    ("contabilidad", "Contabilidad", "Tus cuentas, al día.", "Consulta tus movimientos contables y estados financieros."),
    ("inventario", "Inventario", "Conoce tu inventario.", "Controla existencias, movimientos y bodegas."),
    ("tributacion", "Tributación", "Gestiona tus impuestos.", "Organiza tus comprobantes y obligaciones tributarias."),
    ("importaciones", "Importaciones", "Controla tus importaciones.", "Gestiona compras internacionales y sus costos."),
    ("logistica", "Logística", "Coordina cada entrega.", "Organiza traslados, despachos y guías de remisión."),
    ("servicios", "Servicios", "Organiza tus servicios.", "Gestiona tus servicios, clientes y facturación."),
];
const LOGIN: &str = r#"<header class="access-heading">
    <h1 id="access-title">{titulo}</h1><p>{introduccion}</p>
</header>
{aviso}
<form method="POST" action="/login" class="access-form" data-login-form data-verificando="{verificando}">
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
            "Comienza con dos datos de tu empresa. Aitrol te ayudará con lo demás."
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
        if clave == "nombre_comercial" {
            let abierto = crate::modulos::empresas::CAMPOS.iter().filter(|campo| !campo.requerido)
                .any(|campo| datos.get(campo.clave).is_some_and(|valor| !valor.is_empty()) || mensaje.is_some_and(|(clave, _)| clave == campo.clave));
            write!(contenido, r#"<details class="access-company-extra" {}><summary>{}</summary><div class="access-form mt-3">"#,
                if abierto { "open" } else { "" }, texto(idioma, "Más datos (opcional)")).unwrap();
        }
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
        } else if clave == "ruc" || clave == "razon_social" {
            write!(contenido, r#"<small class="access-field-help">{}</small>"#,
                texto(idioma, if clave == "ruc" { "Escribe los 13 dígitos del RUC de tu empresa." } else { "Escribe el nombre registrado en el RUC." })).unwrap();
        }
        contenido.push_str("</div>");
    }
    contenido.push_str("</div></details>");
    write!(
        contenido,
        r#"<button type="submit" class="btn btn-primary access-button">{titulo}</button></form>
        <form method="post" action="/logout" class="access-company-logout"
            data-accion-confirmar="{}" data-confirmar-titulo="{}"
            data-confirmar-boton="{}" data-confirmar-cancelar="{}">
        <button type="submit" class="btn access-logout-button">{}</button></form>"#,
        texto(idioma, "¿Deseas salir del sistema?"),
        texto(idioma, "Cerrar sesión"),
        texto(idioma, "Sí, cerrar sesión"),
        texto(idioma, "Seguir trabajando"),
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
            ("{verificando}", "Verificando acceso…"),
        ],
    )
    .replace("{aviso}", &aviso);

    pagina(
        idioma,
        &titulo,
        &contenido,
        r#"<script src="/auth.js?v=idiomas" defer></script>"#,
    )
}

pub fn recuperacion(idioma: &str) -> Html<String> {
    let titulo = texto(idioma, "Recuperar contraseña");
    let contenido = format!(
        r#"<header class="access-heading"><h1 id="access-title">{titulo}</h1>
        <p>{}</p></header>
        <a href="/login">{}</a>"#,
        texto(idioma, "La recuperación de contraseña está disponible en el acceso habitual de Aitrol."),
        texto(idioma, "Volver al inicio de sesión")
    );
    pagina(idioma, &titulo, &contenido, "")
}

pub fn pagina(idioma: &str, titulo: &str, contenido: &str, script: &str) -> Html<String> {
    let mut idiomas = String::new();
    let (codigo, nombre) = IDIOMAS.iter().find(|(codigo, _)| *codigo == idioma).copied().unwrap_or(IDIOMAS[0]);
    write!(idiomas, r#"<option value="{codigo}" lang="{}" selected>{nombre}</option>"#,
        codigo.replace('_', "-")).unwrap();
    let galeria = galeria(idioma);
    Html(
        traducir(
            include_str!("acceso.html"),
            idioma,
            &[
                ("{producto}", "ERP administrativo"),
                ("{etiqueta_idioma}", "Idioma"),
                ("{aplicar}", "Aplicar"),
                ("{areas}", "Áreas de gestión"),
                ("{elegir_imagen}", "Elegir imagen"),
                ("{pausar}", "Pausar"),
                ("{reanudar}", "Reanudar"),
            ],
        )
        .replace("{idioma}", &idioma.replace('_', "-"))
        .replace("{titulo}", titulo)
        .replace("{diapositivas}", &galeria.diapositivas)
        .replace("{selectores}", &galeria.selectores)
        .replace("{primera_area}", &galeria.etiqueta)
        .replace("{marca_titulo}", &galeria.titulo)
        .replace("{marca_descripcion}", &galeria.descripcion)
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

struct Galeria {
    diapositivas: String,
    selectores: String,
    etiqueta: String,
    titulo: String,
    descripcion: String,
}

fn galeria(idioma: &str) -> Galeria {
    let mut areas = AREAS;
    let mut aleatorio = [0u8; AREAS.len() - 1];
    if getrandom::fill(&mut aleatorio).is_ok() {
        for (indice, byte) in (1..areas.len()).rev().zip(aleatorio) {
            areas.swap(indice, usize::from(byte) % (indice + 1));
        }
    }
    let mut diapositivas = String::new();
    let mut selectores = String::new();
    for (indice, (archivo, etiqueta, titulo, descripcion)) in areas.iter().enumerate() {
        let etiqueta = texto(idioma, etiqueta);
        let titulo = texto(idioma, titulo);
        let descripcion = texto(idioma, descripcion);
        let activo = indice == 0;
        let clase = if activo { " is-active" } else { "" };
        let prioridad = if activo { "high" } else { "low" };
        let oculto = !activo;
        write!(diapositivas, r#"<figure class="access-slide{clase}" data-showcase-slide data-slide-title="{titulo}" data-slide-description="{descripcion}" aria-hidden="{oculto}">
            <picture><source media="(min-width: 768px)" srcset="/auth-erp/{archivo}.jpg">
            <img src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7"
                alt="" draggable="false" decoding="async" fetchpriority="{prioridad}"></picture>
            <figcaption>{etiqueta}</figcaption></figure>"#).unwrap();
        write!(selectores, r#"<button type="button" data-showcase-select aria-label="{etiqueta}"
            aria-controls="access-showcase-photos" aria-current="{activo}"></button>"#).unwrap();
    }
    let (_, etiqueta, titulo, descripcion) = areas[0];
    Galeria {
        diapositivas,
        selectores,
        etiqueta: texto(idioma, etiqueta),
        titulo: texto(idioma, titulo),
        descripcion: texto(idioma, descripcion),
    }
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

    #[test]
    fn cambio_inicial_y_registro_traducen_el_formulario_y_la_galeria() {
        for (idioma, _) in IDIOMAS.into_iter().filter(|(idioma, _)| *idioma != "es") {
            let html = cambio_inicial(idioma, Some(("password_confirmation", "Las contraseñas no coinciden."))).0;
            for clave in ["Establece tu contraseña", "Contraseña inicial", "Nueva contraseña", "Confirmar contraseña", "Guardar y continuar", "Las contraseñas no coinciden.", "Tus empresas, bajo control.", "Centraliza la administración de una o varias empresas."] {
                let traducido = texto(idioma, clave);
                assert_ne!(traducido, clave, "{idioma}: {clave}");
                assert!(html.contains(&traducido), "{idioma}: {clave}");
            }
            let registro = empresa_inicial(idioma, &Default::default(), None).0;
            assert!(registro.contains(&texto(idioma, "Más datos (opcional)")));
            assert!(!registro.contains("Comienza con dos datos de tu empresa."));
            let primera = html.split(r#"<figure class="access-slide is-active""#).nth(1).unwrap().split("</figure>").next().unwrap();
            for (archivo, _, titulo, descripcion) in AREAS {
                let titulo_traducido = texto(idioma, titulo);
                let descripcion_traducida = texto(idioma, descripcion);
                assert_ne!(titulo_traducido, titulo, "{idioma}: {titulo}");
                assert_ne!(descripcion_traducida, descripcion, "{idioma}: {descripcion}");
                let metadatos = format!(r#"data-slide-title="{titulo_traducido}" data-slide-description="{descripcion_traducida}""#);
                assert!(html.contains(&metadatos));
                if primera.contains(&format!("/auth-erp/{archivo}.jpg")) {
                    assert!(primera.contains(&metadatos));
                    assert!(html.contains(&format!("data-showcase-title>{titulo_traducido}</p>")));
                    assert!(html.contains(&format!("data-showcase-description>{descripcion_traducida}</p>")));
                }
            }
        }
    }

    #[test]
    fn galeria_varia_el_orden_y_mantiene_la_imagen_inicial_con_su_etiqueta() {
        let mut ordenes = std::collections::HashSet::new();
        for _ in 0..12 {
            let galeria = galeria("en");
            for (archivo, _, _, _) in AREAS {
                assert_eq!(galeria.diapositivas.matches(&format!("/auth-erp/{archivo}.jpg")).count(), 1);
            }
            assert_eq!(galeria.diapositivas.matches("is-active").count(), 1);
            assert_eq!(galeria.selectores.matches(r#"aria-current="true""#).count(), 1);
            let primera = galeria.diapositivas.split("</figure>").next().unwrap();
            assert!(primera.contains(&format!("<figcaption>{}</figcaption>",galeria.etiqueta)));
            assert!(primera.contains(&format!(r#"data-slide-title="{}" data-slide-description="{}""#,galeria.titulo,galeria.descripcion)));
            assert!(galeria.selectores.split("</button>").next().unwrap().contains(&format!(r#"aria-label="{}""#,galeria.etiqueta)));
            ordenes.insert(galeria.diapositivas);
        }
        assert!(ordenes.len() > 1);
    }
}
