use std::fmt::Write;

use axum::response::Html;
use serde_json::json;

use crate::preferencias_panel::GRAFICO_INICIAL;
use crate::vista_acceso::{IDIOMAS, escapar as e, texto};

use super::{
    aplicacion::ruta_nativa,
    dominio::{Cabecera, Datos, GRAFICOS, Indicador, Sucursal, orden},
};

const PENDIENTE: &str = r#"aria-disabled="true" title="Disponible cuando se migre este módulo""#;

pub fn sucursal_de_trabajo(
    idioma: &str,
    empresa: &str,
    sucursales: &[Sucursal],
    administrador: bool,
    pendiente: bool,
    volver: bool,
    error: Option<&str>,
) -> Html<String> {
    let mut html = format!(r#"<p class="text-body-secondary mb-2">{}</p>"#, e(empresa));
    if sucursales.is_empty() {
        html.push_str(r#"<h1 id="access-title">Configura tu primera sucursal</h1>"#);
        html.push_str(r#"<div class="d-flex align-items-center gap-3 mb-3"><img src="/faustito.png" alt="" width="34" height="80"><p class="mb-0"><strong>Hola, soy Faustito.</strong> Para empezar, Aitrol necesita saber desde qué oficina o local vas a trabajar.</p></div>"#);
        if administrador {
            html.push_str(r#"<p class="text-body-secondary mb-4">Si es tu matriz, puedes conservar el código PRINCIPAL. Escribe un nombre para identificarla y pulsa «Crear sucursal y entrar».</p>
            <form method="post" action="/configuraciones/sucursales">
                <label class="form-label" for="inicio-sucursal-codigo">Código</label>
                <input class="form-control mb-3" id="inicio-sucursal-codigo" name="codigo" maxlength="30" value="PRINCIPAL" required>
                <label class="form-label" for="inicio-sucursal-nombre">Nombre</label>
                <input class="form-control mb-3" id="inicio-sucursal-nombre" name="nombre" maxlength="120" required>
                <label class="form-label" for="inicio-sucursal-direccion">Dirección</label>
                <input class="form-control mb-3" id="inicio-sucursal-direccion" name="direccion" maxlength="255">
                <button type="submit" class="btn btn-primary w-100">Crear sucursal y entrar</button>
            </form>"#);
        } else {
            html.push_str(r#"<p class="text-body-secondary">Pide al administrador de tu empresa que registre la primera sucursal.</p>"#);
        }
    } else {
        let ruta = super::http::RUTA_CONTEXTO;
        write!(html, r#"<div class="access-heading">
            <h1 id="access-title">Elige tu sucursal</h1>
        </div>
        <form class="access-branches" method="post" action="{ruta}" aria-labelledby="access-title">"#).unwrap();
        if volver {
            html.push_str(r#"<input type="hidden" name="desde" value="importaciones">"#);
        }
        for sucursal in sucursales {
            write!(html, r#"<button class="access-branch" type="submit" name="id_sucursal" value="{}">
                <span class="access-branch-icon" aria-hidden="true"></span>
                <span class="access-branch-copy">
                    <strong>{}</strong>
                    <span class="access-branch-code">{}</span>"#, sucursal.id, e(&sucursal.nombre), e(&sucursal.codigo)).unwrap();
            if let Some(direccion) = sucursal.direccion.as_deref().filter(|texto| !texto.trim().is_empty()) {
                write!(html, r#"<span class="access-branch-address">{}</span>"#, e(direccion)).unwrap();
            }
            html.push_str(r#"</span><span class="access-branch-arrow" aria-hidden="true">→</span></button>"#);
        }
        html.push_str("</form>");
    }
    if let Some(error) = error {
        write!(
            html,
            r#"<div class="alert alert-danger mt-3" role="alert">{}</div>"#,
            e(error)
        )
        .unwrap();
    }
    if volver && administrador {
        let (ruta, etiqueta) = if pendiente {
            ("/", "Volver a Configuración inicial")
        } else {
            ("/configuracion/importaciones", "Volver a Importaciones")
        };
        write!(html, r#"<a class="btn btn-outline-secondary w-100 mt-3" href="{ruta}" target="_top">{etiqueta}</a>"#).unwrap();
    }
    html.push_str(
        r#"<form method="post" class="mt-3 text-center" action="/logout">
        <button type="submit" class="btn btn-link">Cerrar sesión</button></form>"#,
    );
    crate::vista_acceso::pagina(idioma, "Sucursal de trabajo · Aitrol", &html, "")
}
const MOVER: &str = r#"<div class="dashboard-mover" data-dashboard-mover hidden>
    <span data-dashboard-grip draggable="true" aria-hidden="true" title="Arrastrar para mover"><i class="bi bi-grip-vertical"></i></span>
    <button type="button" class="btn btn-sm btn-outline-secondary" data-dashboard-step="-1" aria-label="Mover antes"><i class="bi bi-arrow-left" aria-hidden="true"></i></button>
    <button type="button" class="btn btn-sm btn-outline-secondary" data-dashboard-step="1" aria-label="Mover después"><i class="bi bi-arrow-right" aria-hidden="true"></i></button>
</div>"#;

pub(crate) fn cabecera_listado(titulo: &str, subtitulo: &str, icono: &str, acciones: &str) -> String {
    let oculto = if acciones.is_empty() { " hidden" } else { "" };
    format!(
        r#"<header class="app-content-header clientes-cabecera">
        <div class="container-fluid d-flex flex-wrap justify-content-between align-items-center gap-3">
            <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo">
                <span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span>
                <div class="text-break"><h1 class="mb-0 fs-3 fw-semibold">{}</h1><p class="mb-0 text-body-secondary">{}</p></div>
            </div>
            <div class="d-flex flex-wrap gap-2"{oculto}>{acciones}</div>
        </div></header>"#,
        e(titulo),
        e(subtitulo),
    )
}

pub fn shell(
    c: &Cabecera,
    idioma: &str,
    titulo: &str,
    activa: &str,
    contenido: &str,
) -> Html<String> {
    renderizar_shell(c, idioma, titulo, activa, contenido, false)
}

pub(crate) fn shell_suscripcion(c: &Cabecera, idioma: &str, contenido: &str) -> Html<String> {
    renderizar_shell(c, idioma, "Panel general", "dashboard", contenido, true)
}

fn renderizar_shell(
    c: &Cabecera,
    idioma: &str,
    titulo: &str,
    activa: &str,
    contenido: &str,
    vista_previa: bool,
) -> Html<String> {
    let iniciales: String = c
        .nombre
        .split_whitespace()
        .take(2)
        .filter_map(|palabra| palabra.chars().next())
        .flat_map(char::to_uppercase)
        .collect();
    let mut idiomas = String::new();
    for (codigo, nombre) in IDIOMAS {
        let activo = if idioma == codigo {
            r#"aria-current="true""#
        } else {
            ""
        };
        write!(idiomas, r#"<button class="dropdown-item aitrol-profile-locale" type="submit" name="idioma" value="{codigo}" {activo}>{}</button>"#, e(nombre)).unwrap();
    }
    let mut navegacion = String::new();
    menu(c, None, activa, idioma, &mut navegacion, vista_previa);
    let mut accesos_formularios = String::new();
    let mut flotantes = String::new();
    let mut hay_modales = false;
    let origen = crate::modulos::configuracion::formularios::origen_activo(activa, contenido);
    for acceso in &c.formularios {
        let id = &acceso.id;
        let clave = crate::modulos::configuracion::formularios::clave_publicada(*id);
        let destino = format!("{}/{id}", crate::modulos::configuracion::formularios::PUBLICADOS);
        let nombre = e(&acceso.titulo);
        let link = format!(r#"href="{destino}" data-workspace-link="{clave}" data-workspace-label="{nombre}""#);
        if acceso.menu {
            let (activo, actual) = if clave == activa { (" active", r#"aria-current="page""#) } else { ("", "") };
            write!(navegacion, r#"<li class="nav-item"><a class="nav-link{activo}" {link} {actual} data-panel-search-item><i class="nav-icon bi bi-card-checklist" aria-hidden="true"></i><p class="text-wrap text-break">{nombre}</p></a></li>"#).unwrap();
        }
        if acceso.pagina.is_empty() || acceso.pagina != (if acceso.modal { origen.as_str() } else { activa }) {
            continue;
        }
        if acceso.modal {
            hay_modales = true;
            let barra = if acceso.flotante { &mut flotantes } else { &mut accesos_formularios };
            write!(barra, r#"<button type="button" class="btn btn-sm btn-primary text-break" data-fd-abrir="{destino}" aria-haspopup="dialog"><i class="bi bi-window me-2" aria-hidden="true"></i>{}</button>"#, e(&acceso.boton)).unwrap();
        } else {
            write!(accesos_formularios, r#"<a class="btn btn-sm btn-outline-primary" {link} data-workspace-forward><i class="bi bi-card-checklist me-2" aria-hidden="true"></i>{nombre}</a>"#).unwrap();
        }
    }
    let accesos_formularios = if accesos_formularios.is_empty() {
        String::new()
    } else {
        format!(r#"<nav class="d-flex flex-wrap gap-2 pt-3" aria-label="Formularios de esta página">{accesos_formularios}</nav>"#)
    };
    let flotantes = if flotantes.is_empty() {
        String::new()
    } else {
        format!(r#"<nav class="position-fixed bottom-0 start-50 translate-middle-x d-flex flex-wrap justify-content-center gap-2 mb-3 shadow" style="z-index:1025;max-width:85vw" aria-label="Formularios flotantes">{flotantes}</nav>"#)
    };
    let recursos_modales = if hay_modales {
        r#"<link rel="stylesheet" href="/formularios-lienzo.css?v=12"><script defer src="/formularios-dinamicos.js?v=8"></script>"#
    } else { "" };
    let contrato_menu = if c.ordenar_menu {
        r#"data-menu-orden-url="/menu/preferencias" data-menu-orden-csrf="""#
    } else {
        ""
    };
    let scripts = if activa == "dashboard" {
        r#"<script src="https://cdn.jsdelivr.net/npm/chart.js@4.6.1/dist/chart.umd.min.js" integrity="sha256-hzZMwrKnamaEkp59a4Cxiol3lNs4QAyv8fzxeRxpJdI=" crossorigin="anonymous" defer></script>
        <script src="/panel-administrativo.js" defer></script>"#
    } else if activa == "contabilidad.cuentas.index" {
        r#"<script src="/plan-cuentas.js" defer></script>"#
    } else if activa == "contabilidad.reportes.balance-financiero" {
        r#"<link rel="stylesheet" href="/balance-financiero.css"><script src="/balance-financiero.js" defer></script>"#
    } else if activa == "configuracion.usuarios.index" {
        r#"<script src="/usuarios-form.js?v=20261207" defer></script><script src="/adjuntos.js?v=20261207" defer></script>"#
    } else if activa == "rrhh.empleados.index" {
        r#"<script src="/usuarios-form.js?v=20261207" defer></script><script src="/adjuntos.js?v=20261207" defer></script>"#
    } else if activa == "rrhh.contratos.index" {
        r#"<script src="/usuarios-form.js?v=20261207" defer></script>"#
    } else if activa == "activos-fijos.activos.index" {
        r#"<script src="/usuarios-form.js?v=20261218-activos" defer></script>"#
    } else if activa == "configuracion.empresas.index" {
        r#"<script src="/usuarios-form.js?v=20261207" defer></script><script src="/adjuntos.js?v=20261207" defer></script>"#
    } else if matches!(activa, "caja-bancos.extractos.index" | "clientes.index" | "proveedores.index") {
        r#"<script src="/adjuntos.js?v=20261207" defer></script>"#
    } else if activa == "configuracion.mantenimiento.index" {
        r#"<script src="/mantenimiento.js?v=20261218-reinicio" defer></script>"#
    } else {
        ""
    };
    let contexto = contexto(c);
    let avatar = if c.tiene_foto {
        r#"<img data-aitrol-avatar src="/cuenta/foto" alt="" hidden>"#
    } else {
        r#"<img data-aitrol-avatar alt="" hidden>"#
    };
    let mut accesos_clinicos = String::new();
    for (permitido, ruta, icono, etiqueta) in [
        (
            c.ambulatorio,
            "/ambulatorio",
            "bi-heart-pulse",
            "Ambulatorio",
        ),
        (
            c.hospitalizacion,
            "/hospital",
            "bi-hospital",
            "Hospitalización",
        ),
    ] {
        if permitido {
            let (ruta, aviso) = if c.configuracion_inicial_pendiente {
                ("/", r#"<small class="d-block text-body-secondary">Requiere configuración inicial</small>"#)
            } else {
                (ruta, "")
            };
            let contenido = format!(
                r#"
                <i class="bi {icono}" aria-hidden="true"></i><span>{}{aviso}</span>
                <i class="bi bi-arrow-up-right aitrol-profile-indicator" aria-hidden="true"></i>"#,
                texto(idioma, etiqueta)
            );
            write!(accesos_clinicos, r#"<a class="dropdown-item aitrol-profile-option" href="{ruta}" target="_top">{contenido}</a>"#).unwrap();
        }
    }
    let valores = [
        ("estilos_base", ESTILOS_BASE.to_owned()),
        ("clase_panel", if vista_previa { " suscripcion-panel" } else { "" }.into()),
        ("recursos_panel", if vista_previa {
            format!(r#"{}<script src="/suscripcion-panel.js?v=panel-erp" defer></script>"#, crate::modulos::saas::ESTILOS_SUSCRIPCION)
        } else { String::new() }),
        ("auditoria_workspace", if vista_previa { "" } else {
            r#"data-workspace-audit="/auditoria/navegacion" data-workspace-csrf="""#
        }.into()),
        ("accesos_clinicos", accesos_clinicos),
        ("empresas_y_planes", if c.superadministrador || c.cambiar_empresa {
            let etiqueta = if c.superadministrador { "Mis empresas y planes" } else { "Cambiar empresa" };
            format!(r#"<li><a class="dropdown-item" href="/registro/empresas" target="_top"><i class="bi bi-buildings" aria-hidden="true"></i> {}</a></li>"#, texto(idioma, etiqueta))
        } else { String::new() }),
        ("clave_espacio", e(&c.clave_espacio)),
        ("ruta_activa", e(activa)),
        ("anio", c.anio.to_string()),
        ("derechos", texto(idioma, "All rights reserved.")),
        (
            "icono_rol",
            if c.administrador {
                "bi-shield-check"
            } else {
                "bi-person"
            }
            .into(),
        ),
        (
            "icono_modal",
            match activa {
                "clientes.index" => "bi-people",
                "proveedores.index" => "bi-truck",
                "configuracion.usuarios.index" => "bi-person-vcard",
                "configuracion.empresas.index" => "bi-buildings",
                "configuracion.empresas.parametros" => "bi-percent",
                _ => crate::modulos::comercial::icono_tesoreria(activa)
                    .or_else(||crate::modulos::activos_fijos::icono_menu(activa))
                    .or_else(|| crate::modulos::rrhh::icono_menu(activa))
                    .or_else(|| crate::modulos::inventarios::catalogos::icono_menu(activa)).unwrap_or("bi-receipt"),
            }
            .into(),
        ),
        ("idioma", idioma.replace('_', "-")),
        ("titulo", texto(idioma, titulo)),
        ("contexto", contexto),
        ("nombre", e(&c.nombre)),
        ("correo", e(&c.correo)),
        ("iniciales", e(&iniciales)),
        ("avatar", avatar.to_string()),
        (
            "rol",
            texto(
                idioma,
                if c.superadministrador {
                    "Superadministrador"
                } else if c.administrador {
                    "Administrador"
                } else {
                    "Usuario"
                },
            ),
        ),
        (
            "idioma_actual",
            IDIOMAS
                .iter()
                .find(|(codigo, _)| *codigo == idioma)
                .map_or("Español", |(_, nombre)| nombre)
                .to_string(),
        ),
        ("idiomas", idiomas),
        ("navegacion", navegacion),
        ("contrato_menu", contrato_menu.to_string()),
        ("contenido", format!("{accesos_formularios}{contenido}{flotantes}{recursos_modales}")),
        ("vicky", if c.empresa.is_some() {
            crate::modulos::vicky::widget(c.superadministrador, c.menu.iter().filter_map(|opcion| opcion.ruta.as_deref()), c.configuracion_inicial_pendiente)
        } else { String::new() }),
        ("scripts", scripts.to_string()),
    ];
    let plantilla = include_str!("../../panel_nativo.html");
    let mut html = String::with_capacity(plantilla.len() + contenido.len());
    let mut resto = plantilla;
    while let Some((antes, despues)) = resto.split_once("{{") {
        html.push_str(antes);
        let (clave, siguiente) = despues
            .split_once("}}")
            .expect("marca de plantilla cerrada");
        html.push_str(
            &valores
                .iter()
                .find(|(nombre, _)| *nombre == clave)
                .expect("marca de plantilla conocida")
                .1,
        );
        resto = siguiente;
    }
    html.push_str(resto);
    Html(html)
}

pub(crate) const ESTILOS_BASE: &str = r#"<link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/@fontsource/source-sans-3@5.3.1/index.css" integrity="sha256-VzMk9RVNVApO0cXfOO7il3dD8OPyu0aDyyLDd8EEGk8=" crossorigin="anonymous">
    <link rel="stylesheet" href="/adminlte/css/adminlte.min.css">
    <link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/bootstrap-icons@1.13.2/font/bootstrap-icons.min.css">"#;

fn contexto(c: &Cabecera) -> String {
    let Some(empresa) = c.empresa.as_deref() else {
        return String::new();
    };
    let mut sucursales = String::new();
    if let Some(sucursal) = c
        .sucursales
        .iter()
        .find(|sucursal| Some(sucursal.id) == c.sucursal)
    {
        write!(
            sucursales,
            r#"<option value="{}" selected>{}</option>"#,
            sucursal.id,
            e(&sucursal.nombre)
        )
        .unwrap();
    }
    let empresa = e(empresa);
    let sucursal = e(c.sucursal_nombre().unwrap_or("Sucursal"));
    let periodo = c.periodo;
    format!(
        r#"<li class="nav-item dropdown">
        <button id="aitrol-contexto-toggle" class="nav-link aitrol-contexto" type="button" data-bs-toggle="dropdown" data-bs-auto-close="outside" aria-expanded="false">
            <i class="bi bi-buildings" aria-hidden="true"></i>
            <span class="aitrol-contexto-empresa">{empresa}</span>
            <span class="aitrol-contexto-sucursal">{sucursal}</span>
            <span class="aitrol-contexto-periodo">{periodo}</span>
            <i class="bi bi-chevron-down d-none d-lg-inline" aria-hidden="true"></i>
        </button>
        <div class="dropdown-menu dropdown-menu-end aitrol-contexto-menu p-3" data-select2-contenedor aria-labelledby="aitrol-contexto-toggle">
            <span class="text-body-secondary small">Empresa</span>
            <strong class="d-block text-break mb-3">{empresa}</strong>
            <form method="post" action="/configuraciones/contexto-operativo">
                <label class="form-label" for="aitrol-contexto-sucursal">Sucursal</label>
                <select class="form-select mb-3" id="aitrol-contexto-sucursal" name="id_sucursal" required data-select2-min="0" data-select2-url="/configuracion/selectores/sucursales" data-select2-placeholder="Buscar sucursal"><option value="">Buscar sucursal</option>{sucursales}</select>
                <label class="form-label" for="aitrol-contexto-periodo">Año del período</label>
                <select class="form-select mb-3" id="aitrol-contexto-periodo" name="periodo" required data-select2-url="/selectores/periodos" data-select2-min="0"><option value="{periodo}" selected>{periodo}</option></select>
                <button class="btn btn-primary w-100" type="submit">Aplicar contexto</button>
            </form>
        </div>
    </li>"#
    )
}

fn menu(c: &Cabecera, padre: Option<u64>, activa: &str, idioma: &str, html: &mut String, vista_previa: bool) {
    for opcion in c.menu.iter().filter(|o| o.padre == padre) {
        let raiz = padre.is_none();
        let movible = raiz && c.ordenar_menu;
        let hijos = opcion.ruta.is_none() && c.menu.iter().any(|o| o.padre == Some(opcion.id));
        let abierto = hijos
            && c.menu
                .iter()
                .any(|o| o.padre == Some(opcion.id) && o.ruta.as_deref() == Some(activa));
        let seleccionado = abierto || opcion.ruta.as_deref() == Some(activa);
        let datos = if raiz {
            format!(r#" data-menu-principal="{}""#, opcion.id)
        } else {
            String::new()
        };
        let clase = if abierto { " menu-open" } else { "" };
        write!(html, r#"<li class="nav-item{clase}"{datos}>"#).unwrap();
        let activo = if seleccionado { " active" } else { "" };
        let mover = if movible {
            r#" data-menu-movible draggable="false" tabindex="0" aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown""#
        } else {
            ""
        };
        let etiqueta = texto(idioma, &opcion.nombre);
        let bloqueado = vista_previa && !seleccionado && !hijos;
        let destino = if bloqueado {
            r#"role="link" aria-disabled="true" title="Disponible al activar la suscripción""#.to_owned()
        } else {
            match opcion
                .ruta
                .as_deref()
                .and_then(|clave| ruta_nativa(clave).map(|url| (clave, url)))
            {
                Some((clave, url)) => format!(
                    r#"href="{url}" data-workspace-link="{}" data-workspace-label="{etiqueta}""#,
                    e(clave)
                ),
                None if hijos => format!(r##"href="#" aria-expanded="{abierto}""##),
                None if opcion.ruta.is_some() => PENDIENTE.to_owned(),
                None => String::new(),
            }
        };
        let tag = if bloqueado {
            "span"
        } else if opcion.ruta.is_some() || hijos {
            "a"
        } else {
            "div"
        };
        let icono = e(opcion.icono.as_deref().unwrap_or("bi-circle"));
        let nombre = etiqueta;
        let flecha = if bloqueado {
            r#"<i class="nav-arrow bi bi-lock" aria-hidden="true"></i>"#
        } else if hijos {
            r#"<i class="nav-arrow bi bi-chevron-right" aria-hidden="true"></i>"#
        } else {
            ""
        };
        let asa = if movible {
            r#"<i class="bi bi-grip-vertical menu-orden-agarre" aria-hidden="true"></i>"#
        } else {
            ""
        };
        let ruta = if opcion.ruta.is_some() {
            " data-panel-search-item"
        } else {
            ""
        };
        write!(html, r#"<{tag} class="nav-link{activo}" {destino}{mover}{ruta}>{asa}<i class="nav-icon bi {icono}" aria-hidden="true"></i><p class="text-wrap text-break">{nombre} {flecha}</p></{tag}>"#).unwrap();
        if hijos {
            html.push_str(r#"<ul class="nav nav-treeview">"#);
            menu(c, Some(opcion.id), activa, idioma, html, vista_previa);
            html.push_str("</ul>");
        }
        html.push_str("</li>");
    }
}

pub fn dashboard(c: &Cabecera, d: &Datos, idioma: &str) -> String {
    renderizar_dashboard(c, d, idioma, None)
}

pub(crate) fn dashboard_suscripcion(c: &Cabecera, idioma: &str, accion: &str) -> String {
    let indicadores = [
        ("ventas", "Ventas netas", "bi-cart-check"),
        ("compras", "Compras netas", "bi-bag-check"),
        ("bancos", "Caja y bancos", "bi-bank"),
        ("cobrar", "Cartera vencida", "bi-receipt"),
        ("pagar", "Cuentas por pagar", "bi-wallet2"),
    ]
    .into_iter()
    .map(|(id, titulo, icono)| Indicador {
        id,
        titulo,
        icono,
        valores: Vec::new(),
        destino: None,
        nota: c.periodo.to_string(),
    })
    .collect();
    let series = [("ventas", "Ventas netas"), ("compras", "Compras netas")]
        .into_iter()
        .map(|(id, titulo)| json!({ "id": id, "titulo": texto(idioma, titulo), "valores": [] }))
        .collect();
    let datos = Datos {
        preferencias: json!({ "distribucion": orden(), "grafico": GRAFICO_INICIAL }),
        personalizable: false,
        indicadores,
        series,
        alertas: Vec::new(),
        accesos: Vec::new(),
        productos: Some(Vec::new()),
    };
    renderizar_dashboard(c, &datos, idioma, Some(accion))
}

fn renderizar_dashboard(c: &Cabecera, d: &Datos, idioma: &str, accion_suscripcion: Option<&str>) -> String {
    let mut html = String::new();
    let t = |s| texto(idioma, s);
    let meses = [
        "ene.", "feb.", "mar.", "abr.", "may.", "jun.", "jul.", "ago.", "sept.", "oct.", "nov.",
        "dic.",
    ];
    let chart = e(&json!({ "meses": meses, "series": d.series }).to_string());
    let preferencias = e(&d.preferencias.to_string());
    let orden = e(&orden().to_string());
    let guardar = if d.personalizable {
        "/panel/preferencias"
    } else {
        ""
    };
    let sucursal = e(c.sucursal_nombre().unwrap_or("Selecciona una sucursal"));
    let periodo = c.periodo;
    let contexto = if accion_suscripcion.is_some() {
        t("Vista de solo lectura")
    } else {
        format!(r#"{sucursal} <span aria-hidden="true">·</span> {} {periodo}"#, t("Período"))
    };
    write!(html, r#"<div class="app-content dashboard-admin" data-admin-dashboard data-preferences="{preferencias}"
        data-default-order="{orden}" data-default-chart="{GRAFICO_INICIAL}" data-chart="{chart}" data-save-url="{guardar}" data-csrf=""
        data-saved="Preferencias guardadas." data-save-error="No se pudieron guardar las preferencias. Inténtalo de nuevo."
        data-chart-error="No se pudo cargar el gráfico." data-moved="Orden actualizado.">
        <div class="container-fluid"><header class="dashboard-heading">
        <div><h1>{}</h1><p>{contexto}</p></div>"#,
        t("Panel general")).unwrap();
    if let Some(accion) = accion_suscripcion {
        write!(html, r#"<button class="btn btn-outline-primary" type="button" data-suscripcion-abrir aria-haspopup="dialog" aria-controls="suscripcion-dialogo"><i class="bi bi-credit-card me-2" aria-hidden="true"></i>{}</button>"#, e(accion)).unwrap();
    }
    let mover = if d.personalizable {
        html.push_str(r#"<div class="dashboard-tools">
            <button type="button" class="btn btn-outline-primary" data-dashboard-edit aria-expanded="false"><i class="bi bi-sliders2" aria-hidden="true"></i> Personalizar</button>
            <div class="dashboard-tools" data-dashboard-edit-tools hidden>
                <button type="button" class="btn btn-outline-secondary" data-dashboard-reset>Restablecer</button>
                <button type="button" class="btn btn-outline-secondary" data-dashboard-cancel>Cancelar</button>
                <button type="button" class="btn btn-primary" data-dashboard-save><i class="bi bi-check-lg" aria-hidden="true"></i> Guardar</button>
            </div></div>"#);
        MOVER
    } else {
        ""
    };
    html.push_str(r#"</header><p class="dashboard-status text-body-secondary small" data-dashboard-status role="status"></p>"#);
    if accion_suscripcion.is_some() {
        html.push_str(r#"<details class="dashboard-card p-3 mb-3"><summary class="fw-semibold">Primeros pasos</summary><p class="text-body-secondary mt-2 mb-0">Activa tu plan para configurar tu empresa y empezar a registrar tus movimientos.</p></details>"#);
    } else {
        guia_primeros_pasos(&mut html, d, idioma);
    }
    html.push_str(r#"<section class="dashboard-metrics" data-dashboard-lane="indicadores" aria-label="Indicadores">"#);
    if let Some(ids) = d.preferencias["distribucion"]["indicadores"].as_array() {
        for id in ids.iter().filter_map(|v| v.as_str()) {
            if let Some(i) = d.indicadores.iter().find(|i| i.id == id) {
                indicador(&mut html, i, mover, idioma);
            }
        }
    }
    html.push_str(r#"</section><section class="dashboard-panels" data-dashboard-lane="paneles" aria-label="Cuadros del panel">"#);
    if let Some(ids) = d.preferencias["distribucion"]["paneles"].as_array() {
        for id in ids.iter().filter_map(|v| v.as_str()) {
            let (icono, titulo) = match id {
                "tendencia" => ("bi-graph-up", "Evolución mensual"),
                "alertas" => ("bi-bell", "Requiere atención"),
                "accesos" => ("bi-grid", "Accesos rápidos"),
                "productos" if d.productos.is_some() => {
                    ("bi-box-seam", "Últimos productos registrados")
                }
                _ => continue,
            };
            write!(html, r#"<article class="dashboard-card dashboard-panel" data-dashboard-card="{id}">
                <header class="dashboard-panel-heading"><h2><i class="bi {icono}" aria-hidden="true"></i> {}</h2>
                <div class="dashboard-tools">"#, t(titulo)).unwrap();
            if id == "tendencia" && accion_suscripcion.is_none() {
                write!(html, r#"<select class="form-select form-select-sm" data-dashboard-chart-type data-select2-notificar
                    data-select2-url="/selectores/graficos" data-select2-min="0" data-select2-width="110px"
                    data-grafico-inicial-etiqueta="{}" aria-label="Tipo de gráfico">"#, e(&t("Área"))).unwrap();
                if let Some((id, nombre)) = GRAFICOS
                    .iter()
                    .find(|(id, _)| d.preferencias["grafico"].as_str() == Some(*id))
                {
                    write!(
                        html,
                        r#"<option value="{id}" selected>{}</option>"#,
                        e(&t(nombre))
                    )
                    .unwrap();
                }
                html.push_str("</select>");
            }
            write!(
                html,
                r#"{mover}</div></header><div class="dashboard-panel-body">"#
            )
            .unwrap();
            cuerpo_panel(&mut html, id, d, idioma);
            html.push_str("</div></article>");
        }
    }
    html.push_str("</section></div></div>");
    html
}

fn guia_primeros_pasos(html: &mut String, d: &Datos, idioma: &str) {
    let t = |s| texto(idioma, s);
    let tareas = [
        ("Productos", "Añade lo que vendes", "Registra los productos o servicios que ofrece tu negocio.", "/inventarios/productos"),
        ("Clientes", "Registra a tus clientes", "Agrega las personas o empresas que te compran.", "/clientes"),
        ("Proveedores", "Registra a tus proveedores", "Agrega a las personas o empresas que te venden.", "/proveedores"),
        ("Nueva compra", "Registra una compra", "Ingresa una factura que recibiste de un proveedor.", "/compras/documentos/crear"),
        ("Nueva factura", "Registra una venta", "Crea una factura para tu cliente.", "/ventas/documentos/crear"),
    ];
    let tareas: Vec<_> = tareas.into_iter().filter_map(|(nombre, titulo, descripcion, url)| {
        let acceso = d.accesos.iter().find(|acceso| acceso.nombre == nombre)?;
        let url = if acceso.accion { url } else { ruta_nativa(acceso.ruta)? };
        Some((acceso, titulo, descripcion, url))
    }).collect();
    if tareas.is_empty() {
        return;
    }
    let abierto = if d.productos.as_ref().is_some_and(Vec::is_empty) { "open" } else { "" };
    write!(html, r#"<details class="dashboard-card p-3 mb-3" data-faustito-inicio {abierto}><summary class="fw-semibold">{}</summary><p class="text-body-secondary mt-2 mb-3">{}</p><div class="row row-cols-1 row-cols-sm-2 row-cols-xl-3 g-2">"#,
        t("Primeros pasos"), t("Elige lo que necesitas hacer hoy. Puedes completar los demás datos después.")).unwrap();
    for (acceso, titulo, descripcion, url) in tareas {
        let destino = enlace_panel(url, &t(acceso.nombre));
        write!(html, r#"<div class="col"><a {destino} class="d-flex align-items-start gap-2 h-100 border rounded-3 p-3 text-decoration-none"><i class="bi {} fs-5" aria-hidden="true"></i><span><strong class="d-block">{}</strong><small class="text-body-secondary d-block">{}</small></span><i class="bi bi-chevron-right ms-auto" aria-hidden="true"></i></a></div>"#,
            acceso.icono, t(titulo), t(descripcion)).unwrap();
    }
    html.push_str("</div></details>");
}

fn enlace_panel(url: &str, titulo: &str) -> String {
    let url = e(url);
    format!(r#"href="{url}" data-workspace-link="panel.{url}" data-workspace-label="{}" data-workspace-forward"#, e(titulo))
}

fn indicador(html: &mut String, i: &Indicador, mover: &str, idioma: &str) {
    let titulo = texto(idioma, i.titulo);
    let nota = texto(idioma, &i.nota);
    let (id, icono) = (i.id, i.icono);
    let titulo = if let Some(url) = &i.destino {
        format!("<a {}>{titulo}</a>", enlace_panel(url, &titulo))
    } else {
        titulo
    };
    write!(html, r#"<article class="dashboard-card dashboard-metric" data-dashboard-card="{id}">
        <div class="dashboard-metric-heading"><i class="bi {icono}" aria-hidden="true"></i><h2>{titulo}</h2></div>
        <div class="dashboard-value">"#).unwrap();
    if i.valores.is_empty() {
        write!(
            html,
            r#"<span class="dashboard-empty">{}</span>"#,
            texto(idioma, "Sin datos")
        )
        .unwrap();
    }
    for (moneda, valor) in &i.valores {
        write!(
            html,
            "<div><small>{}</small> {}</div>",
            e(moneda),
            importe(*valor, idioma)
        )
        .unwrap();
    }
    write!(
        html,
        r#"</div><div class="dashboard-metric-footer"><span>{nota}</span>{mover}</div></article>"#
    )
    .unwrap();
}

fn cuerpo_panel(html: &mut String, id: &str, d: &Datos, idioma: &str) {
    let t = |s| texto(idioma, s);
    match id {
        "tendencia" => {
            html.push_str(r#"<div class="dashboard-chart">
                    <canvas id="sales-chart" role="img" aria-label="Evolución mensual de ventas y compras en USD"></canvas>
                    <p class="dashboard-empty dashboard-chart-empty" data-dashboard-chart-error hidden></p>
                </div>"#);
        }
        "alertas" => {
            html.push_str(r#"<ul class="dashboard-list">"#);
            if d.alertas.is_empty() {
                write!(
                    html,
                    r#"<li class="dashboard-empty">{}</li>"#,
                    t("No hay alertas disponibles.")
                )
                .unwrap();
            }
            for (nombre, cantidad, url) in &d.alertas {
                let clase = if *cantidad > 0 { " has-items" } else { "" };
                let destino = enlace_panel(url, &t(nombre));
                write!(html, r#"<li><a {destino}><span>{}</span><strong class="dashboard-alert-count{clase}">{cantidad}</strong></a></li>"#, t(nombre)).unwrap();
            }
            html.push_str("</ul>");
        }
        "accesos" => {
            html.push_str(r#"<ul class="dashboard-links">"#);
            if d.accesos.is_empty() {
                write!(
                    html,
                    r#"<li class="dashboard-empty">{}</li>"#,
                    t("No hay accesos disponibles.")
                )
                .unwrap();
            }
            for item in &d.accesos {
                let Some(url) = item.destino() else { continue };
                let destino = enlace_panel(url, &t(item.nombre));
                let flecha = if item.accion {
                    "bi-plus-lg"
                } else {
                    "bi-arrow-up-right"
                };
                write!(
                    html,
                    r#"<li><a {destino}><i class="bi {}" aria-hidden="true"></i>{}
                    <i class="bi {flecha}" aria-hidden="true"></i></a></li>"#,
                    item.icono,
                    t(item.nombre)
                )
                .unwrap();
            }
            html.push_str("</ul>");
        }
        "productos" => {
            html.push_str(r#"<ul class="dashboard-list dashboard-products">"#);
            if let Some(productos) = &d.productos {
                if productos.is_empty() {
                    write!(
                        html,
                        r#"<li class="dashboard-empty">{}</li>"#,
                        t("Todavía no hay productos registrados.")
                    )
                    .unwrap();
                }
                for producto in productos {
                    let valor = producto.precio.map_or_else(String::new, |p| {
                        format!("<small>USD {}</small>", importe(p, idioma))
                    });
                    let imagen = producto.imagen.map_or_else(
                        || r#"<i class="bi bi-box-seam" aria-hidden="true"></i>"#.into(),
                        |id| format!(r#"<img width="40" height="40" class="rounded object-fit-contain" loading="lazy" alt="" src="/inventarios/productos/{}/imagen/{id}">"#, producto.id),
                    );
                    let destino = enlace_panel(&format!("/inventarios/productos/{}", producto.id), &producto.nombre);
                    write!(html, r#"<li>{imagen}<a {destino}>
                        <span>{}</span><small class="text-body-secondary">{}</small></a>{valor}</li>"#, e(&producto.nombre), e(&producto.codigo)).unwrap();
                }
            }
            write!(
                html,
                r#"</ul><a class="dashboard-list-more" {}>{}</a>"#,
                enlace_panel("/inventarios/productos", &t("Productos")),
                t("Ver todos los productos")
            )
            .unwrap();
        }
        _ => {}
    }
}

fn importe(centavos: i64, idioma: &str) -> String {
    let absoluto = centavos.unsigned_abs();
    let signo = if centavos < 0 { "-" } else { "" };
    let (miles, decimal) = match idioma {
        "en" | "zh_CN" => (',', '.'),
        "fr" => ('\u{202f}', ','),
        _ => ('.', ','),
    };
    let entero = (absoluto / 100).to_string();
    let mut agrupado = String::new();
    for (indice, digito) in entero.chars().enumerate() {
        if indice > 0 && (entero.len() - indice).is_multiple_of(3) {
            agrupado.push(miles);
        }
        agrupado.push(digito);
    }
    format!("{signo}{agrupado}{decimal}{:02}", absoluto % 100)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::modulos::panel::{
        aplicacion::preferencias,
        dominio::{Acceso, Opcion, Sucursal},
    };
    use serde_json::Value;

    #[test]
    fn panel_y_clientes_comparten_el_menu_y_los_componentes_de_aitrol() {
        let opcion = |id, padre, nombre: &str, ruta: Option<&str>| Opcion {
            id,
            padre,
            nombre: nombre.into(),
            ruta: ruta.map(str::to_owned),
            icono: None,
            solo_administrador: false,
        };
        let mut cuenta = Cabecera {
            clave_espacio: "1:1".into(),
            ambulatorio: true,
            hospitalizacion: true,
            configuracion_inicial_pendiente: false,
            nombre: "<Alex> {{titulo}}".into(),
            correo: "prueba@example.invalid".into(),
            tiene_foto: true,
            administrador: true,
            superadministrador: false,
            cambiar_empresa: false,
            empresa: Some("Empresa".into()),
            sucursales: vec![Sucursal {
                id: 1,
                nombre: "Matriz".into(),
                codigo: "PRINCIPAL".into(),
                direccion: None,
            }],
            sucursal: Some(1),
            periodo: 2026,
            anio: 2026,
            menu: vec![
                opcion(1, None, "Panel general", Some("dashboard")),
                opcion(2, None, "Clientes", None),
                opcion(3, Some(2), "Lista de clientes", Some("clientes.index")),
                opcion(4, None, "Ventas", Some("ventas.documentos.index")),
                opcion(5, None, "Inventario", Some("inventarios.productos.index")),
                opcion(6, None, "Kardex", Some("inventarios.kardex.index")),
                opcion(7, None, "Conciliación", Some("caja-bancos.conciliacion.index")),
            ],
            ordenar_menu: true,
            formularios: Vec::new(),
        };
        let datos = Datos {
            preferencias: preferencias(&Value::Null, false).unwrap(),
            personalizable: true,
            indicadores: vec![Indicador {
                id: "ventas",
                titulo: "Ventas netas",
                icono: "bi-cart-check",
                valores: vec![("USD".into(), 2125)],
                nota: "2026".into(),
                destino: Some("/ventas/reportes?desde=2026-01-01&hasta=2026-12-31".into()),
            }],
            series: vec![json!({"id":"ventas","titulo":"Ventas netas","valores":[21.25]})],
            alertas: vec![("Cajas con cierre pendiente", 1, "/caja-bancos/cierres?abierta=1")],
            accesos: vec![Acceso {
                ruta: "ventas.documentos.index",
                nombre: "Nueva factura",
                icono: "bi-cart-plus",
                accion: true,
            }],
            productos: Some(vec![]),
        };
        let inicio = shell(
            &cuenta,
            "es",
            "Panel general",
            "dashboard",
            &dashboard(&cuenta, &datos, "es"),
        )
        .0;
        assert!(inicio.contains("/ventas/reportes?desde=2026-01-01&amp;hasta=2026-12-31"));
        assert!(inicio.contains("/caja-bancos/cierres?abierta=1"));
        assert!(inicio.contains("/ventas/documentos/crear"));
        let clientes = shell(
            &cuenta,
            "es",
            "Clientes",
            "clientes.index",
            "<h1>Clientes</h1>",
        )
        .0;
        for html in [&inicio, &clientes] {
            assert!(html.contains(r#"data-lte-toggle="sidebar-search""#));
            assert!(html.contains(r#"href="/caja-bancos/conciliacion""#));
            assert!(html.contains(r#"href="/clientes""#));
            assert!(html.contains(r#"<footer class="app-footer"#));
            assert!(html.contains(r#"href="/faustito.css""#));
            assert!(html.contains(r#"src="/faustito.js" defer"#));
            assert!(html.contains("Copyright &copy; 2026"));
            assert!(html.contains(r#"href="/ventas/documentos""#));
            assert!(html.contains(r#"href="/inventarios/productos""#));
            assert!(html.contains(r#"href="/inventarios/kardex""#));
            assert!(html.contains("&lt;Alex&gt; {{titulo}}"));
            assert!(html.contains("aitrol-contexto-periodo"));
        }
        for marca in [
            "sales-chart",
            r#"value="area" selected"#,
            "dashboard-metrics",
            "dashboard-products",
            "data-dashboard-edit",
            "21,25",
        ] {
            assert!(inicio.contains(marca), "{marca}");
        }
        assert!(clientes.contains("nav-item menu-open"));
        assert!(inicio.contains(r#"href="/ventas/documentos/crear""#));
        assert!(inicio.contains(r#"href="/ambulatorio" target="_top""#));
        assert!(!inicio.contains("/registro/empresas"));
        cuenta.cambiar_empresa = true;
        let multiple = shell(&cuenta, "es", "Panel general", "dashboard", "").0;
        assert!(multiple.contains("Cambiar empresa") && !multiple.contains("Mis empresas y planes"));
        cuenta.superadministrador = true;
        let global = shell(&cuenta, "es", "Panel general", "dashboard", "").0;
        assert!(global.contains("Mis empresas y planes") && global.contains("Superadministrador"));
        cuenta.superadministrador = false;
        cuenta.cambiar_empresa = false;
        assert!(inicio.contains(r#"href="/hospital" target="_top""#));
        assert!(clientes.contains(r#"href="/hospital" target="_top""#));
        cuenta.hospitalizacion = false;
        let limitado = shell(&cuenta, "es", "Clientes", "clientes.index", "").0;
        assert!(limitado.contains(r#"href="/ambulatorio" target="_top""#));
        assert!(!limitado.contains(r#"href="/hospital" target="_top""#));
        cuenta.configuracion_inicial_pendiente = true;
        let pendiente = shell(&cuenta, "es", "Configuración inicial", "dashboard", "").0;
        assert!(pendiente.contains("Requiere configuración inicial"));
        assert!(pendiente.contains("data-vicky-widget") && pendiente.contains("Cómo configuro mi empresa"));
        assert!(!pendiente.contains("¿Cuánto vendí este mes?"));
        assert!(!pendiente.contains(r#"href="/ambulatorio" target="_top""#));
    }
}
