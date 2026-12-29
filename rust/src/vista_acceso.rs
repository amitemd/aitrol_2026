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
<form method="POST" action="{accion}" class="access-form" data-login-form data-verificando="{verificando}">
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
    empresa_formulario(idioma, datos, mensaje, None)
}

pub(crate) struct AltaContratada<'a> {
    pub accion: &'a str,
    pub correo: &'a str,
    pub prueba: bool,
}

pub(crate) fn empresa_formulario(
    idioma: &str,
    datos: &std::collections::HashMap<String, String>,
    mensaje: Option<(&str, &str)>,
    contratacion: Option<AltaContratada<'_>>,
) -> Html<String> {
    const SCRIPT_CATASTRO: &str = r#"<script src="/empresa-catastro.js?v=5" defer></script>"#;
    let titulo = texto(idioma, "Registrar empresa");
    let introduccion = match &contratacion {
        Some(alta) if alta.prueba => "Registra los datos de tu empresa para iniciar la prueba.",
        Some(_) => "Pago confirmado. Completa los datos de tu empresa para empezar.",
        None => "Comienza con dos datos de tu empresa. Aitrol te ayudará con lo demás.",
    };
    let mut contenido = format!(
        r#"<header class="access-heading"><h1 id="access-title">{titulo}</h1>
        <p>{}</p></header>"#,
        texto(idioma, introduccion)
    );
    if let Some(alta) = &contratacion {
        write!(contenido, r#"<p class="small text-body-secondary mb-3">Cuenta verificada <strong class="text-break">{}</strong></p>"#, escapar(alta.correo)).unwrap();
    }
    if let Some(("", aviso)) = mensaje {
        write!(
            contenido,
            r#"<p class="access-error" role="alert">{}</p>"#,
            texto(idioma, aviso)
        )
        .unwrap();
    }
    let accion = contratacion.as_ref().map_or("/empresa-inicial", |alta| alta.accion);
    let consulta = if contratacion.is_some() { "/registro/consultar-ruc" } else { "/empresa-inicial/consultar-ruc" };
    let compacto = if contratacion.is_some() { " data-ruc-compacto" } else { "" };
    write!(contenido, r#"<form method="post" action="{accion}" class="access-form" data-empresa-inicial{compacto}
        data-ruc-url="{consulta}" data-ruc-invalido="{}" data-ruc-buscando="{}"
        data-ruc-encontrado="{}" data-ruc-sin-catastro="{}" data-ruc-no-encontrado="{}"
        data-ruc-no-asociado="{}" data-ruc-error-consulta="{}" data-ruc-incompleto="{}"
        data-ruc-sesion="{}" data-ruc-servicio="{}" data-ruc-requiere-completo="{}">"#,
        texto(idioma, "Escribe exactamente 10 o 13 dígitos numéricos."),
        texto(idioma, "Buscando en el catastro del SRI…"),
        texto(idioma, "Datos encontrados. Revisa la información antes de registrar."),
        texto(idioma, "El catastro aún no está cargado. Puedes escribir los datos manualmente."),
        texto(idioma, "No encontramos ese RUC en las provincias cargadas. Puedes consultar el SRI o completar los datos."),
        texto(idioma, "No encontramos un RUC asociado a esa cédula en las provincias cargadas. Escribe el RUC completo de 13 dígitos."),
        texto(idioma, "No pudimos consultar el catastro. Puedes completar los datos manualmente o volver a intentar."),
        texto(idioma, "Hay archivos del catastro que no se pueden leer. Revisa sus permisos o integridad."),
        texto(idioma, "Actualiza la página e inicia sesión nuevamente para consultar el catastro."),
        texto(idioma, "La consulta del catastro no está disponible. Revisa el servicio de Aitrol y sus permisos de lectura."),
        texto(idioma, "Para registrar la empresa necesitas el RUC de 13 dígitos.")
    ).unwrap();
    for campo in crate::modulos::empresas::CAMPOS {
        let clave = campo.clave;
        if clave == "nombre_comercial" {
            let abierto = crate::modulos::empresas::CAMPOS.iter().filter(|campo| !campo.requerido)
                .any(|campo| datos.get(campo.clave).is_some_and(|valor| !valor.is_empty()) || mensaje.is_some_and(|(clave, _)| clave == campo.clave));
            write!(contenido, r#"<details class="access-company-extra" data-ruc-opcionales {}><summary>{}</summary><div class="access-form mt-3">"#,
                if abierto { "open" } else { "" }, texto(idioma, "Más datos (opcional)")).unwrap();
        }
        let etiqueta = texto(idioma, campo.etiqueta);
        let valor = escapar(datos.get(clave).map_or("", String::as_str));
        let obligatorio = if campo.requerido { "required" } else { "" };
        let maximo = if clave == "ruc" { 32 } else { campo.limite };
        let formato = if clave == "ruc" {
            r#"inputmode="numeric" pattern="[0-9]{10}(?:[0-9]{3})?""#
        } else {
            ""
        };
        let error = mensaje.filter(|(campo, _)| *campo == clave);
        let accesibilidad = if error.is_some() {
            format!(r#"aria-invalid="true" aria-describedby="{clave}-error""#)
        } else if clave == "ruc" {
            r#"aria-describedby="ruc-ayuda ruc-consulta-estado""#.into()
        } else {
            String::new()
        };
        write!(
            contenido,
            r#"<div class="access-field"><label for="{clave}">{etiqueta}</label>
            <input id="{clave}" name="{clave}" type="{}" maxlength="{}" value="{valor}"
            {obligatorio} {formato} {accesibilidad}>"#,
            campo.tipo, maximo
        )
        .unwrap();
        if let Some((_, aviso)) = error {
            write!(
                contenido,
                r#"<p id="{clave}-error" class="access-error" role="alert">{}</p>"#,
                texto(idioma, aviso)
            )
            .unwrap();
        } else if clave == "razon_social" {
            write!(contenido, r#"<small class="access-field-help">{}</small>"#,
                texto(idioma, "Escribe el nombre registrado en el RUC.")).unwrap();
        }
        if clave == "ruc" {
            write!(contenido, r#"<small id="ruc-ayuda" class="access-field-help">{}</small>
                <p id="ruc-consulta-estado" class="access-ruc-status" role="status" aria-live="polite" hidden></p>
                <details class="access-company-extra access-ruc-detalle" data-ruc-detalle hidden><summary>{}</summary><dl class="mb-0 mt-2">"#,
                texto(idioma, "Escribe 10 dígitos de cédula o 13 de RUC. La búsqueda se realiza al salir del campo."),
                texto(idioma, "Información del catastro SRI")).unwrap();
            for (campo, etiqueta) in [
                ("razon_social", "Razón social"), ("estado", "Estado del contribuyente"),
                ("tipo", "Tipo de contribuyente"), ("regimen", "Régimen tributario"),
                ("obligado", "Obligado a llevar contabilidad"), ("actividad", "Actividad económica"),
                ("numero_establecimiento", "Establecimiento consultado"), ("ubicacion", "Ubicación"),
                ("fecha_actualizacion", "Fecha de actualización del contribuyente"),
                ("fuente", "Provincia del catastro"), ("dias_desde_carga", "Días desde la carga del catastro"),
            ] {
                write!(contenido, r#"<div data-ruc-fila="{campo}" hidden><dt>{}</dt><dd class="mb-2" data-ruc-valor></dd></div>"#, texto(idioma, etiqueta)).unwrap();
            }
            write!(contenido, r#"</dl></details><a class="d-inline-block mt-2" href="{}" target="_blank" rel="noopener noreferrer">{}</a>"#,
                crate::catastro_sri::PORTAL, texto(idioma, "Verificar RUC en el SRI")).unwrap();
        }
        contenido.push_str("</div>");
    }
    contenido.push_str("</div></details>");
    if contratacion.is_some() {
        contenido.push_str(r#"<button type="submit" class="btn btn-primary access-button">Registrar empresa y empezar</button></form><a class="access-back" href="/registro/empresas">Volver a mis empresas</a>"#);
        return pagina(idioma, &titulo, &contenido, SCRIPT_CATASTRO);
    }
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
    pagina(idioma, &titulo, &contenido, SCRIPT_CATASTRO)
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
    login_con_destino(idioma, mensaje, false)
}

pub(crate) fn login_con_destino(idioma: &str, mensaje: &str, agregar_empresa: bool) -> Html<String> {
    let titulo = texto(idioma, "Iniciar sesión");
    let aviso = if mensaje.is_empty() {
        String::new()
    } else {
        format!(
            r#"<p class="access-status" role="alert">{}</p>"#,
            texto(idioma, mensaje)
        )
    };
    let mut contenido = traducir(
        LOGIN,
        idioma,
        &[
            ("{titulo}", "Iniciar sesión"),
            ("{introduccion}", if agregar_empresa { "Ingresa con tu cuenta de Aitrol para agregar una empresa." } else { "Ingresa con tu cuenta de trabajo." }),
            ("{correo}", "Correo electrónico"),
            ("{clave}", "Contraseña"),
            ("{mostrar}", "Mostrar contraseña"),
            ("{recuperar}", "¿Olvidaste tu contraseña?"),
            ("{entrar}", if agregar_empresa { "Iniciar sesión y continuar" } else { "Entrar al ERP" }),
            ("{verificando}", "Verificando acceso…"),
        ],
    )
    .replace("{aviso}", &aviso)
    .replace("{accion}", if agregar_empresa { crate::modulos::saas::RUTA_INGRESO } else { "/login" });
    if agregar_empresa {
        contenido.push_str(r#"<a class="access-back d-block mt-3" href="/registro">Volver al registro</a>"#);
    }

    pagina(
        idioma,
        &titulo,
        &contenido,
        r#"<script src="/auth.js?v=idiomas" defer></script>"#,
    )
}

pub fn recuperacion(idioma: &str, disponible: bool, correo: &str, aviso: &str, error: bool) -> Html<String> {
    let titulo = texto(idioma, "Recuperar contraseña");
    let mut contenido = format!(
        r#"<header class="access-heading"><h1 id="access-title">{titulo}</h1>
        <p>{}</p></header>"#,
        texto(idioma, if disponible {"Ingresa el correo de tu cuenta para recibir un enlace de recuperación."} else {"Solicita al administrador de Aitrol un código de recuperación para tu cuenta."}),
    );
    if !aviso.is_empty() { write!(contenido,r#"<p class="{}" role="status">{}</p>"#,if error{"access-error"}else{"access-status"},texto(idioma,aviso)).unwrap(); }
    if disponible {
        write!(contenido,r#"<form method="post" action="/forgot-password" class="access-form"><div class="access-field"><label for="email">{}</label><input id="email" name="email" type="email" maxlength="255" autocomplete="username" value="{}" required></div><button type="submit" class="btn btn-primary access-button">{}</button></form>"#,texto(idioma,"Correo electrónico"),escapar(correo),texto(idioma,"Enviar enlace")).unwrap();
    }
    write!(contenido,r#"<div class="access-form"><a class="{}" href="/forgot-password?modo=codigo">{}</a><a class="access-back" href="/login">{}</a></div>"#,if disponible{"access-back"}else{"btn btn-primary access-button"},texto(idioma,"Usar código de recuperación"),texto(idioma,"Volver al inicio de sesión")).unwrap();
    pagina(idioma, &titulo, &contenido, "")
}

pub fn restablecer(idioma:&str, codigo:&str, correo:&str, aviso:&str)->Html<String> {
    let t=|clave|texto(idioma,clave);
    let titulo=t("Nueva contraseña");
    let mut contenido=format!(r#"<header class="access-heading"><h1 id="access-title">{titulo}</h1><p>{}</p></header>"#,t("Usa al menos 12 caracteres para proteger tu acceso a Aitrol."));
    if !aviso.is_empty(){write!(contenido,r#"<p class="access-error" role="alert">{}</p>"#,t(aviso)).unwrap();}
    contenido.push_str(r#"<form method="post" action="/reset-password" class="access-form">"#);
    if codigo.is_empty(){write!(contenido,r#"<div class="access-field"><label for="token">{}</label><input id="token" name="token" type="password" maxlength="72" autocomplete="one-time-code" required></div>"#,t("Código de recuperación")).unwrap();}
    else {write!(contenido,r#"<input type="hidden" name="token" value="{}">"#,escapar(codigo)).unwrap();}
    write!(contenido,r#"<div class="access-field"><label for="email">{}</label><input id="email" name="email" type="email" maxlength="255" autocomplete="username" value="{}" required></div>"#,t("Correo electrónico"),escapar(correo)).unwrap();
    for (campo,etiqueta) in [("password","Nueva contraseña"),("password_confirmation","Confirmar contraseña")] {
        write!(contenido,r#"<div class="access-field"><label for="{campo}">{}</label><input id="{campo}" name="{campo}" type="password" minlength="12" maxlength="72" autocomplete="new-password" required></div>"#,t(etiqueta)).unwrap();
    }
    write!(contenido,r#"<button type="submit" class="btn btn-primary access-button">{}</button><a class="access-back" href="/forgot-password">{}</a></form>"#,t("Guardar contraseña"),t("Volver a recuperación")).unwrap();
    pagina(idioma,&titulo,&contenido,"")
}

pub fn pagina(idioma: &str, titulo: &str, contenido: &str, script: &str) -> Html<String> {
    let mut idiomas = String::new();
    let seleccionado = IDIOMAS.iter().find(|(codigo, _)| *codigo == idioma).copied().unwrap_or(IDIOMAS[0]).0;
    for (codigo, nombre) in IDIOMAS {
        let atributo = if codigo == seleccionado { " selected" } else { "" };
        write!(idiomas, r#"<option value="{codigo}" lang="{}"{atributo}>{nombre}</option>"#,
            codigo.replace('_', "-")).unwrap();
    }
    let galeria = galeria(idioma);
    Html(
        traducir(
            include_str!("acceso.html"),
            idioma,
            &[
                ("{producto}", "ERP administrativo"),
                ("{etiqueta_idioma}", "Idioma"),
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
        assert!(html.contains(r#"data-ruc-url="/empresa-inicial/consultar-ruc""#));
        assert!(html.contains(r#"pattern="[0-9]{10}(?:[0-9]{3})?""#));
        assert!(html.contains(r#"id="ruc" name="ruc" type="text" maxlength="32""#));
        assert!(html.contains("ruc-consulta-estado"));
        assert!(html.contains("/empresa-catastro.js"));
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
        let formulario = html.split(r#"action="/idioma""#).nth(1).unwrap().split("</form>").next().unwrap();
        assert!(formulario.contains("data-access-language-form"));
        assert!(formulario.contains("data-select2-notificar"));
        assert_eq!(formulario.matches("<option ").count(), IDIOMAS.len());
        assert_eq!(formulario.matches(" selected").count(), 1);
        assert!(!formulario.contains("<button"));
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
