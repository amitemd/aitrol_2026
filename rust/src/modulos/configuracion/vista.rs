use std::fmt::Write;

use crate::{modulos::panel::Cabecera, vista_acceso::{escapar, texto}};

use super::{
    EstadoInicial, PASOS, Paso, RUTA,
    persistencia::{CUENTAS_PRODUCTO, Ficha},
    sucursales::{ErrorCampo, RUTA_SUCURSALES, Sucursal},
};

pub(super) fn montar_directorio(html: &mut String, ruta: &str) {
    montar_administracion(html, "Directorio", ruta);
}

pub(in crate::modulos) fn montar_administracion(html: &mut String, componente: &str, ruta: &str) {
    montar_pagina(html, componente, serde_json::json!({"ruta": ruta}));
}

pub(in crate::modulos) const VERSION: &str = "administracion-6";

pub(super) fn montar_pagina(html: &mut String, componente: &str, mut props: serde_json::Value) {
    props["errors"] = serde_json::json!({});
    let pagina = serde_json::json!({
        "component": format!("Administracion/{componente}"),
        "version": VERSION,
        "props": props
    });
    write!(html, r#"<div id="aitrol-directorio" data-page="{}"></div><script type="module" src="/inertia-formularios.js?v=10"></script>"#, escapar(&pagina.to_string())).unwrap();
}

pub(super) fn listar_sucursales(registros: &[Sucursal], filtro: Option<&str>) -> String {
    let mut html = encabezado("Sucursales", "bi-diagram-3");
    write!(html, r#"<div class="d-flex justify-content-between gap-2 mb-3">
        <a href="/configuraciones/importaciones" class="btn btn-outline-secondary btn-sm">Volver a Importaciones</a>
        <a href="{RUTA_SUCURSALES}/crear" class="btn btn-primary" data-ajax-open="Nueva sucursal"><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Nueva sucursal</a></div>
        <section class="card clientes-directorio" data-ajax-list>"#).unwrap();
    if let Some(q) = filtro {
        write!(html, r#"<div class="card-header bg-body p-3"><form method="get" action="{RUTA_SUCURSALES}" data-ajax-search role="search" class="d-flex flex-wrap gap-2">
            <label for="q" class="visually-hidden">Buscar sucursal</label>
            <div class="input-group clientes-busqueda"><span class="input-group-text bg-body-tertiary"><i class="bi bi-search" aria-hidden="true"></i></span>
            <input type="search" class="form-control" id="q" name="q" value="{}" placeholder="Código, nombre, dirección o serie SRI" maxlength="160">
            <button class="btn btn-outline-primary">Buscar</button></div>"#, escapar(q)).unwrap();
        if !q.is_empty() {
            write!(html, r#"<a href="{RUTA_SUCURSALES}" class="btn btn-outline-secondary" data-ajax-list-link>Limpiar</a>"#).unwrap();
        }
        html.push_str("</form></div>");
    }
    html.push_str(r#"<div class="table-responsive"><table class="table table-hover align-middle mb-0">
        <thead><tr><th>Código</th><th>Nombre</th><th>Dirección</th><th>Serie SRI</th>
        <th class="text-nowrap">Creado por</th><th class="text-nowrap">Creado el</th><th class="text-nowrap">Modificado por</th><th class="text-nowrap">Modificado el</th><th class="text-end">Acciones</th></tr></thead><tbody>"#);
    for (id, codigo, nombre, direccion, establecimiento, punto, creador, creacion, editor, edicion) in registros {
        let serie = match (establecimiento, punto) {
            (Some(establecimiento), Some(punto)) => format!("{}-{}", escapar(establecimiento), escapar(punto)),
            _ => "Sin configurar".into(),
        };
        let fecha = |fecha: &Option<String>| {
            let Some((anio, mes_dia)) = fecha.as_deref().and_then(|fecha| fecha.split_once('-')) else {
                return String::from("—");
            };
            let Some((mes, dia)) = mes_dia.split_once('-') else { return "—".into(); };
            escapar(&format!("{dia}/{mes}/{anio}"))
        };
        write!(html, r#"<tr><td>{}</td><th scope="row">{}</th><td>{}</td><td>{serie}</td>
            <td>{}</td><td>{}</td><td>{}</td><td>{}</td>
            <td class="text-end text-nowrap"><a class="btn btn-sm btn-outline-secondary" href="{RUTA_SUCURSALES}/{id}" data-ajax-open="Detalle de sucursal" aria-label="Detalle de sucursal"><i class="bi bi-eye" aria-hidden="true"></i></a>
            <a class="btn btn-sm btn-outline-secondary" href="{RUTA_SUCURSALES}/{id}/editar" data-ajax-open="Editar sucursal" aria-label="Editar sucursal"><i class="bi bi-pencil" aria-hidden="true"></i></a></td></tr>"#,
            escapar(codigo), escapar(nombre), escapar(direccion.as_deref().unwrap_or("Sin dirección")),
            escapar(creador.as_deref().unwrap_or("—")), fecha(creacion), escapar(editor.as_deref().unwrap_or("—")), fecha(edicion)).unwrap();
    }
    if registros.is_empty() {
        html.push_str(if filtro.is_some_and(|q| !q.is_empty()) {
            r#"<tr><td colspan="9" class="text-center py-5 text-body-secondary">No se encontraron sucursales.</td></tr>"#
        } else {
            r#"<tr><td colspan="9" class="text-center py-5 text-body-secondary">Aún no hay sucursales registradas.</td></tr>"#
        });
    }
    write!(html, "</tbody></table></div><div class=\"card-footer small text-body-secondary\">{} registros</div></section></div></div>", registros.len()).unwrap();
    html
}

pub(super) fn detalle_sucursal(registro: &Sucursal) -> String {
    let (_, codigo, nombre, direccion, establecimiento, punto, ..) = registro;
    let mut html = String::from(r#"<div class="app-content py-3"><div class="container-fluid"><div class="card" data-ajax-form>
        <h1 class="card-header fs-5">Detalle de sucursal</h1><dl class="card-body row g-2 mb-0">"#);
    for (campo, valor) in [("Código", Some(codigo.as_str())), ("Nombre", Some(nombre.as_str())),
        ("Dirección", direccion.as_deref()), ("Establecimiento SRI", establecimiento.as_deref()),
        ("Punto de emisión SRI", punto.as_deref())] {
        write!(html, r#"<dt class="col-sm-5">{campo}</dt><dd class="col-sm-7">{}</dd>"#, escapar(valor.unwrap_or("—"))).unwrap();
    }
    write!(html, r#"</dl><div class="card-footer"><a href="{RUTA_SUCURSALES}" class="btn btn-outline-secondary" data-ajax-close>Volver</a></div></div></div></div>"#).unwrap();
    html
}

pub(super) fn formulario_sucursal(
    titulo: &str, registro: Option<&Sucursal>, invalido: Option<(&std::collections::HashMap<String, String>, &[ErrorCampo])>,
) -> String {
    let accion = registro.map_or_else(|| RUTA_SUCURSALES.to_owned(), |r| format!("{RUTA_SUCURSALES}/{}", r.0));
    let mut html = format!(r#"<div class="app-content py-3"><div class="container-fluid">
        <form class="card" method="post" action="{accion}" data-ajax-form data-ajax-urlencoded>
        <h1 class="card-header fs-5">{titulo}</h1><div class="card-body">"#);
    if registro.is_some() {
        html.push_str(r#"<input type="hidden" name="_method" value="PUT">"#);
    }
    let campos = [
        ("codigo", "Código interno", 30, registro.map(|r| r.1.as_str()), "required"),
        ("nombre", "Nombre", 120, registro.map(|r| r.2.as_str()), "required"),
        ("direccion", "Dirección", 255, registro.and_then(|r| r.3.as_deref()), ""),
        ("establecimiento_sri", "Establecimiento SRI", 3, registro.and_then(|r| r.4.as_deref()), r#"inputmode="numeric" pattern="(?!000)[0-9]{3}" aria-describedby="sucursal-serie-ayuda""#),
        ("punto_emision_sri", "Punto de emisión SRI", 3, registro.and_then(|r| r.5.as_deref()), r#"inputmode="numeric" pattern="(?!000)[0-9]{3}" aria-describedby="sucursal-serie-ayuda""#),
    ];
    html.push_str(r#"<section class="ficha-bloque"><h2 class="h6 mb-3">Identificación de la sucursal</h2><div class="row g-3">"#);
    for (campo, etiqueta, longitud, valor, atributos) in campos {
        if campo == "establecimiento_sri" {
            html.push_str(r#"</div></section><section class="ficha-bloque mt-3"><h2 class="h6 mb-3">Facturación electrónica</h2><div class="row g-3">"#);
        }
        let principal = campo == "codigo" && registro.is_some_and(|r| r.1 == "PRINCIPAL");
        let anterior = invalido.and_then(|(datos, _)| datos.get(campo)).map(String::as_str);
        let valor = if principal { "PRINCIPAL" } else { anterior.or(valor).unwrap_or("") };
        let error = invalido.and_then(|(_, errores)| errores.iter().find(|error| error.0 == campo));
        let clase = if campo == "direccion" { "col-12" } else { "col-md-6" };
        let readonly = if principal { "readonly" } else { "" };
        let invalido = if error.is_some() { " is-invalid" } else { "" };
        write!(html, r#"<div class="{clase}"><label class="form-label" for="sucursal-{campo}">{etiqueta}</label>
            <input class="form-control{invalido}" id="sucursal-{campo}" name="{campo}" maxlength="{longitud}" value="{}" {atributos} {readonly}>"#, escapar(valor)).unwrap();
        if let Some(error) = error {
            write!(html, r#"<div class="invalid-feedback">{}</div>"#, escapar(error.1)).unwrap();
        }
        html.push_str("</div>");
    }
    write!(html, r#"</div><p class="form-text mb-0 mt-2" id="sucursal-serie-ayuda">Ambos campos requieren tres dígitos para facturar.</p></section>
        </div><div class="card-footer d-flex justify-content-end gap-2"><a href="{RUTA_SUCURSALES}" class="btn btn-outline-secondary" data-ajax-close>Cancelar</a>
        <button class="btn btn-primary" type="submit">Guardar sucursal</button></div></form></div></div>"#).unwrap();
    html
}

pub(super) fn encabezado(titulo: &str, icono: &str) -> String {
    format!(
        r#"<div class="app-content-header"><div class="container-fluid">
      <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo">
        <span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span>
        <div><h1 class="mb-0 fs-3 fw-semibold">{titulo}</h1><p class="mb-0 text-body-secondary">Configuración</p></div>
      </div></div></div><div class="app-content"><div class="container-fluid">"#
    )
}

fn aviso(html: &mut String, mensaje: &str) {
    write!(
        html,
        r#"<div class="alert alert-warning" role="alert">{}</div>"#,
        escapar(mensaje)
    )
    .unwrap();
}

pub fn inicio(estado: Option<&EstadoInicial>, arranque: bool, error: Option<&str>, idioma: &str) -> String {
    let titulo = if arranque {
        "Configuración inicial"
    } else {
        "Importaciones"
    };
    let mut html = encabezado(
        &texto(idioma, titulo),
        if arranque {
            "bi-list-check"
        } else {
            "bi-cloud-arrow-up"
        },
    );
    let Some(estado) = estado else {
        html.push_str(r#"<div class="alert alert-info" role="status" data-faustito-config="solicitar">Pide a un administrador que complete la configuración inicial de tu empresa. Después podrás entrar al panel general.</div></div></div>"#);
        return html;
    };

    if let Some(error) = error {
        write!(html, r#"<div class="alert alert-warning" role="alert">{}</div>"#, texto(idioma, error)).unwrap();
    }
    if arranque {
        asistente(&mut html, estado, idioma);
        write!(html, r#"<details class="card p-3 mb-4" {}><summary class="fw-semibold">{}</summary><div class="mt-3">"#,
            if error.is_some() { "open" } else { "" }, texto(idioma, "Configuración detallada e importaciones")).unwrap();
    }

    html.push_str(r#"<h2 data-importaciones-titulo class="h5 mb-3">Catálogos y activos</h2>"#);
    html.push_str(r#"<div class="row row-cols-1 row-cols-md-2 g-3 mb-4">"#);
    let productos = match estado.productos {
        0 => "Sin registros activos".into(),
        1 => "1 registro activo".into(),
        n => format!("{n} registros activos"),
    };
    tarjeta(
        &mut html,
        "Productos y servicios",
        "bi-box-seam",
        &productos,
        estado.productos > 0,
        "Llena la plantilla Excel con los códigos, unidades y precios del catálogo de tu empresa.",
        Some((
            "Importar productos",
            super::importaciones::PRODUCTOS,
            "configuracion.importaciones.productos.index",
        )),
    );
    if let Some(personas) = estado.personas {
        tarjeta(
            &mut html,
            "Personas",
            "bi-person-vcard",
            if personas {
                "Catálogo con registros"
            } else {
                "Sin personas identificadas"
            },
            personas,
            "El catastro del SRI se sincroniza cada domingo. El superadministrador también puede cargar personas desde Excel.",
            Some((
                "Importar personas",
                super::importaciones::PERSONAS,
                "configuracion.personas.importaciones.index",
            )),
        );
    }
    super::importaciones::masivos::tarjetas(&mut html, false);
    html.push_str(r#"</div><h2 data-importaciones-titulo class="h5 mb-3">Saldos de apertura</h2><div class="row row-cols-1 row-cols-md-2 row-cols-xl-3 g-3 mb-4">"#);
    super::importaciones::masivos::tarjetas(&mut html, true);
    let guia = if arranque { "inicial" } else { "revision" };
    write!(html, r#"</div><section class="card" data-faustito-config="{guia}"><div class="card-header"><h2 class="h5 mb-0">Datos para empezar a operar</h2></div>
        <div class="list-group list-group-flush">"#).unwrap();
    for (paso, (listo, detalle)) in PASOS.into_iter().zip(&estado.pasos) {
        let destino = if paso == Paso::Sucursales {
            RUTA_SUCURSALES.to_owned()
        } else {
            format!("{RUTA}/{}", paso.clave())
        };
        let (color, estado) = if *listo {
            ("success", "Configurado")
        } else if arranque && !paso.obligatorio() {
            ("secondary", "Opcional")
        } else {
            ("warning", "Pendiente")
        };
        let guia = if paso.obligatorio() {
            format!(r#" data-faustito-paso="{}" data-listo="{listo}""#, paso.clave())
        } else {
            String::new()
        };
        write!(html, r#"<a class="list-group-item list-group-item-action d-flex justify-content-between align-items-center gap-3" href="{destino}"{guia}>
          <span><strong class="d-block">{}</strong><small class="text-body-secondary">{}</small></span>
          <span class="d-flex align-items-center gap-2"><span class="badge text-bg-{color}">{estado}</span><i class="bi bi-chevron-right" aria-hidden="true"></i></span></a>"#,
          paso.titulo(), escapar(detalle)).unwrap();
    }
    html.push_str("</div></section>");
    if arranque {
        html.push_str("</div></details>");
    }
    html.push_str("</div></div>");
    html
}

fn asistente(html: &mut String, estado: &EstadoInicial, idioma: &str) {
    let t = |s| texto(idioma, s);
    let total = estado.requeridos();
    let completos = estado.requeridos_completos();
    let porcentaje = 100 * completos / total;
    let listo = estado.listo_para_operar();
    let titulo = t(if listo { "Tu empresa está lista para operar" } else { "Vamos a preparar tu empresa" });
    write!(html, r#"<section class="card mb-4" aria-labelledby="configuracion-avance"><div class="card-body p-3 p-md-4">
        <h2 class="h3 mb-2" id="configuracion-avance">{titulo}</h2><p class="text-body-secondary">{}</p>
        <div class="d-flex justify-content-between small mb-2"><span>{}</span><strong>{completos}/{total}</strong></div>
        <div class="progress mb-4" role="progressbar" aria-labelledby="configuracion-avance" aria-valuenow="{completos}" aria-valuemin="0" aria-valuemax="{total}"><div class="progress-bar" style="width:{porcentaje}%"></div></div>
        <div class="row row-cols-1 row-cols-md-3 g-3 mb-4">"#,
        t("Aitrol prepara la configuración contable por ti. Puedes añadir tus productos y clientes cuando estés listo."),
        t("Pasos necesarios completados")).unwrap();
    for (icono, titulo, detalle, terminado) in [
        ("bi-building", "Tu empresa", "Ya registraste los datos básicos de tu negocio.", true),
        ("bi-gear", "Preparar el sistema", "Aitrol configura las categorías de productos y servicios usando tu plan de cuentas.", listo),
        ("bi-rocket-takeoff", "Empieza a trabajar", "Registra compras, ventas y tus contactos desde el panel general.", false),
    ] {
        write!(html, r#"<div class="col"><div class="border rounded-3 p-3 h-100"><div class="d-flex align-items-center gap-2 mb-2"><span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span><h3 class="h6 mb-0">{}</h3>{}</div><p class="mb-0 text-body-secondary small">{}</p></div></div>"#,
            t(titulo), if terminado { r#"<i class="bi bi-check-circle-fill text-success ms-auto" aria-hidden="true"></i>"# } else { "" }, t(detalle)).unwrap();
    }
    html.push_str(r#"</div><div class="d-flex flex-wrap gap-2 align-items-center">"#);
    if listo {
        write!(html, r#"<form method="post" action="{RUTA}/finalizar"><button class="btn btn-primary" data-faustito-siguiente>{} <i class="bi bi-arrow-right" aria-hidden="true"></i></button></form><a class="btn btn-outline-primary" href="{RUTA}/productos"><i class="bi bi-plus-lg" aria-hidden="true"></i> {}</a>"#,
            t("Entrar al sistema"), t("Añadir producto o servicio (opcional)")).unwrap();
    } else {
        if PASOS.iter().zip(&estado.pasos).any(|(paso, (completo, _))| matches!(paso, Paso::Categorias | Paso::Plantillas) && !completo) {
            write!(html, r#"<form method="post" action="{RUTA}/preparar"><button class="btn btn-primary" data-faustito-siguiente><i class="bi bi-magic" aria-hidden="true"></i> {}</button></form>"#,
                t("Configurar mi empresa")).unwrap();
        }
        if let Some((paso, _)) = PASOS.iter().zip(&estado.pasos).find(|(paso, (completo, _))| paso.obligatorio() && !completo && !matches!(paso, Paso::Categorias | Paso::Plantillas)) {
            let destino = if *paso == Paso::Sucursales { RUTA_SUCURSALES.to_owned() } else { format!("{RUTA}/{}", paso.clave()) };
            write!(html, r#"<a class="btn btn-outline-primary" href="{destino}">{} <i class="bi bi-arrow-right" aria-hidden="true"></i></a>"#, t(paso.titulo())).unwrap();
        }
    }
    html.push_str("</div></div></section>");
}

fn tarjeta(
    html: &mut String,
    titulo: &str,
    icono: &str,
    estado: &str,
    listo: bool,
    descripcion: &str,
    accion: Option<(&str, &str, &str)>,
) {
    let color = if listo { "success" } else { "warning" };
    write!(html, r#"<div class="col"><section class="card h-100"><div class="card-body d-flex flex-column align-items-start gap-2">
          <div class="d-flex flex-wrap align-items-center gap-2"><h2 class="h5 mb-0"><i class="bi {icono} me-2" aria-hidden="true"></i>{titulo}</h2>
          <span class="badge text-bg-{color}">{estado}</span></div><p class="text-body-secondary">{descripcion}</p>"#).unwrap();
    if let Some((texto, destino, clave)) = accion {
        write!(
            html,
            r#"<a class="btn btn-primary mt-auto" href="{destino}" data-workspace-link="{clave}" data-workspace-label="{texto}" data-workspace-forward>{texto}</a>"#
        )
        .unwrap();
    }
    html.push_str("</div></section></div>");
}

pub fn editar(paso: Paso, ficha: &Ficha, cabecera: &Cabecera, error: Option<&str>) -> String {
    let mut html = encabezado(paso.titulo(), "bi-list-check");
    write!(html, r#"<a class="btn btn-outline-secondary btn-sm mb-3" href="{RUTA}"><i class="bi bi-arrow-left me-1" aria-hidden="true"></i>Volver a Configuración inicial</a>"#).unwrap();
    if paso == Paso::Productos {
        let ruta = super::importaciones::PRODUCTOS;
        html.push_str(&format!(r#"<a class="btn btn-outline-primary btn-sm mb-3 ms-2" href="{ruta}"
            data-workspace-link="configuracion.importaciones.productos.index" data-workspace-label="Importar productos" data-workspace-forward>
            <i class="bi bi-upload me-1" aria-hidden="true"></i>Importar productos</a>"#));
    }
    if let Some(error) = error {
        aviso(&mut html, error);
    }
    if paso == Paso::Sucursales && !cabecera.sucursales.is_empty() {
        let sucursal = cabecera
            .sucursal
            .zip(cabecera.sucursal_nombre())
            .map(|(id, nombre)| (id, nombre.to_owned()));
        html.push_str(r#"<section class="card mb-3"><div class="card-body"><form method="post" action="/contexto" class="row g-3 align-items-end">"#);
        seleccionar(
            &mut html,
            "id_sucursal",
            "Sucursal activa",
            "sucursales",
            sucursal.as_ref(),
            "Selecciona una sucursal",
        );
        write!(html, r#"<input type="hidden" name="periodo" value="{}"><div class="col-12"><button class="btn btn-outline-primary">Seleccionar sucursal</button></div></form></div></section>"#, cabecera.periodo).unwrap();
    }
    if !ficha.registros.is_empty() {
        html.push_str(r#"<section class="card mb-3" data-registros-configuracion><div class="card-header">Registros</div><ul class="list-group list-group-flush">"#);
        for (id, nombre) in &ficha.registros {
            let nombre = escapar(nombre);
            if ficha.categorias_inactivas.contains(id) {
                write!(html, r#"<li class="list-group-item d-flex justify-content-between align-items-center gap-2"><span>{nombre}
                    <small class="badge text-bg-secondary">Inactiva</small></span>
                    <form method="post" action="{RUTA}/categorias">
                    <button class="btn btn-outline-primary btn-sm" name="activar" value="{id}" type="submit">Activar</button></form></li>"#).unwrap();
            } else {
                write!(html, r#"<li class="list-group-item">{nombre}</li>"#).unwrap();
            }
        }
        html.push_str("</ul></section>");
    }
    if cabecera.sucursal.is_none() && matches!(paso, Paso::Bodegas | Paso::Tesoreria) {
        write!(html, r#"<div class="alert alert-info">Selecciona una sucursal para continuar. <a href="{RUTA_SUCURSALES}">Ir a sucursales</a></div></div></div>"#).unwrap();
        return html;
    }
    let accion = paso.clave();
    write!(
        html,
        r#"<section class="card"><div class="card-body">
        <form method="post" action="{RUTA}/{accion}" class="row g-3">"#
    )
    .unwrap();
    match paso {
        Paso::Sucursales | Paso::Bodegas | Paso::Marcas | Paso::Unidades => {
            codigo_nombre(&mut html, true)
        }
        Paso::Periodos => {
            campo(
                &mut html,
                "nombre",
                "Nombre",
                "text",
                r#"maxlength="100" required"#,
            );
            campo(&mut html, "desde", "Desde", "date", "required");
            campo(&mut html, "hasta", "Hasta", "date", "required");
        }
        Paso::Categorias => {
            codigo_nombre(&mut html, true);
            seleccionar(
                &mut html,
                "plantilla",
                "Plantilla contable",
                "plantillas",
                None,
                "Sin plantilla",
            );
        }
        Paso::Plantillas => {
            html.push_str(r#"<div class="col-md-6">
                <label class="form-label" for="categorias-plantilla">Categorías</label>
                <select class="form-select" id="categorias-plantilla" name="id_categorias[]" multiple required
                    data-select2-min="0" data-select2-url="/configuracion/selectores/categorias-sin-plantilla"
                    data-select2-placeholder="Selecciona una o varias categorías" data-close-on-select="false"
                    aria-describedby="categorias-plantilla-ayuda"></select>
                <p class="form-text mb-0" id="categorias-plantilla-ayuda">Solo aparecen categorías sin plantilla contable.</p>
            </div>"#);
            seleccionar(
                &mut html,
                "plantilla",
                "Plantilla contable",
                "plantillas",
                None,
                "Crear una plantilla",
            );
            codigo_nombre(&mut html, false);
            for (clave, etiqueta, clase) in CUENTAS_PRODUCTO {
                let fuente = format!("cuentas?clase={clase}");
                seleccionar(
                    &mut html,
                    clave,
                    etiqueta,
                    &fuente,
                    None,
                    "Selecciona una cuenta",
                );
            }
        }
        Paso::Productos => {
            campo(&mut html, "nombre", "¿Qué vendes o compras?", "text", r#"maxlength="160" placeholder="Ej. Camiseta o consulta" required"#);
            campo(&mut html, "codigo", "Código (opcional)", "text", r#"maxlength="60" placeholder="Se genera automáticamente""#);
            html.push_str(r#"<div class="col-md-6"><label class="form-label" for="tipo">¿Qué tipo es?</label><select class="form-select" id="tipo" name="tipo" required>
                <option value="producto" selected>Producto que almacenas</option><option value="servicio">Servicio que prestas</option><option value="no_inventariable">Producto sin control de inventario</option></select></div>"#);
            seleccionar(
                &mut html,
                "categoria",
                "Categoría",
                "categorias",
                None,
                "Automática según el tipo",
            );
            seleccionar(
                &mut html,
                "unidad",
                "Unidad de medida",
                "unidades",
                ficha.unidad_sugerida.as_ref(),
                "Selecciona una unidad",
            );
            campo(
                &mut html,
                "precio",
                "Precio de venta",
                "number",
                r#"step="0.01" min="0" max="1000000" required"#,
            );
        }
        Paso::Integracion => {
            let activa = if ficha.integracion.activa {
                "checked"
            } else {
                ""
            };
            write!(html, r#"<div class="col-md-6"><div class="form-check">
                <input class="form-check-input" type="checkbox" id="activa" name="activa" value="1" {activa}>
                <label class="form-check-label" for="activa">Activar contabilización automática</label></div></div>"#).unwrap();
            let fecha = escapar(ficha.integracion.fecha.as_deref().unwrap_or(""));
            campo(
                &mut html,
                "desde",
                "Fecha de inicio",
                "date",
                &format!(r#"value="{fecha}""#),
            );
            for (regla, clase) in &ficha.reglas {
                let fuente = format!("cuentas?clase={}", clase.as_deref().unwrap_or_default());
                let seleccion = ficha
                    .integracion
                    .reglas
                    .get(regla)
                    .and_then(|valor| valor.as_u64().or_else(|| valor.as_str()?.parse().ok()));
                let seleccion = ficha
                    .cuentas_elegidas
                    .iter()
                    .find(|(id, _)| Some(*id) == seleccion);
                seleccionar(
                    &mut html,
                    regla,
                    &regla.replace('_', " "),
                    &fuente,
                    seleccion,
                    "Selecciona una cuenta",
                );
            }
        }
        Paso::Tesoreria => {
            seleccionar(
                &mut html,
                "caja",
                "Caja o banco en USD",
                "tesoreria",
                None,
                "Registrar una caja o banco",
            );
            codigo_nombre(&mut html, false);
            html.push_str(r#"<div class="col-md-6"><label class="form-label" for="tipo">Tipo</label><select class="form-select" id="tipo" name="tipo" data-select2-url="/selectores/tipos-tesoreria" data-select2-min="0"><option value="caja" selected>Caja</option></select></div>"#);
            seleccionar(
                &mut html,
                "cuenta",
                "Cuenta contable de efectivo",
                "cuentas?clase=activo&efectivo=1",
                None,
                "Selecciona una cuenta de efectivo",
            );
        }
    }
    html.push_str(r#"<div class="col-12"><button class="btn btn-primary">Guardar</button></div></form></div></section></div></div>"#);
    html
}

fn codigo_nombre(html: &mut String, requerido: bool) {
    let requerido = if requerido { "required" } else { "" };
    campo(
        html,
        "codigo",
        "Código",
        "text",
        &format!(r#"maxlength="60" {requerido}"#),
    );
    campo(
        html,
        "nombre",
        "Nombre",
        "text",
        &format!(r#"maxlength="160" {requerido}"#),
    );
}

fn campo(html: &mut String, clave: &str, etiqueta: &str, tipo: &str, atributos: &str) {
    write!(
        html,
        r#"<div class="col-md-6"><label class="form-label" for="{clave}">{etiqueta}</label>
        <input class="form-control" id="{clave}" name="{clave}" type="{tipo}" {atributos}></div>"#
    )
    .unwrap();
}

fn seleccionar(
    html: &mut String,
    clave: &str,
    etiqueta: &str,
    fuente: &str,
    actual: Option<&(u64, String)>,
    vacio: &str,
) {
    write!(html,
        r#"<div class="col-md-6"><label class="form-label" for="{clave}">{}</label>
        <select class="form-select" id="{clave}" name="{clave}" data-select2-min="0" data-select2-url="/configuracion/selectores/{}"
            data-select2-placeholder="{vacio}"><option value="">{vacio}</option>"#,
        escapar(etiqueta), escapar(fuente)
    ).unwrap();
    if let Some((id, nombre)) = actual {
        write!(
            html,
            r#"<option value="{id}" selected>{}</option>"#,
            escapar(nombre)
        )
        .unwrap();
    }
    html.push_str("</select></div>");
}
