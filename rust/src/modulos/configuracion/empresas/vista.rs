use std::fmt::Write;

use super::{Empresa, RUTA_EMPRESAS as RUTA, e};

pub(super) fn encabezado(titulo: &str, subtitulo: &str, icono: &str, accion: &str) -> String {
    format!(
        r#"<div class="app-content-header clientes-cabecera">
    <div class="container-fluid d-flex flex-nowrap flex-md-wrap align-items-center justify-content-between gap-2 gap-md-3"><div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo">
    <span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span>
    <div><h1 class="mb-0 fs-3 fw-semibold">{titulo}</h1><p class="mb-0 text-body-secondary">{subtitulo}</p></div>
    </div>{accion}</div></div><div class="app-content"><div class="container-fluid">"#
    )
}

pub(super) fn listado(
    empresa: Option<&Empresa>,
    total: usize,
    q: &str,
    editable: bool,
    guardada: bool,
) -> String {
    let mut html = encabezado("Empresas", "Configuración", "bi-buildings", "");
    if guardada {
        html.push_str(
            r#"<div class="alert alert-success" role="status">Empresa actualizada.</div>"#,
        );
    }
    let limpiar = if q.is_empty() {
        String::new()
    } else {
        format!(
            r#"<a href="{RUTA}" class="btn btn-outline-secondary" data-ajax-list-link>Limpiar</a>"#
        )
    };
    write!(html, r#"<div class="row g-3 align-items-start"><div class="col-12"><section class="card clientes-directorio" data-ajax-list>
    <div class="card-header bg-body p-3"><form method="get" action="{RUTA}" class="d-flex flex-wrap gap-2" role="search" data-ajax-search>
    <label class="visually-hidden" for="q">Buscar en el listado</label>
    <div class="input-group clientes-busqueda"><span class="input-group-text bg-body-tertiary"><i class="bi bi-search" aria-hidden="true"></i></span>
    <input class="form-control" id="q" name="q" type="search" placeholder="Razón social, nombre comercial o RUC" maxlength="160" value="{}">
    <button class="btn btn-outline-primary" type="submit">Buscar</button></div>{limpiar}</form></div>
    <div class="small text-body-secondary px-3 py-2 border-bottom">{total} empresas registradas</div>
    <div class="table-responsive"><table class="table align-middle mb-0">
    <thead class="clientes-tabla-cabecera"><tr><th scope="col">Razón social</th><th scope="col">RUC</th><th scope="col">Contacto</th>
    <th scope="col">Estado</th><th scope="col" class="text-end">Acciones</th></tr></thead><tbody>"#, e(q)).unwrap();
    if let Some(registro) = empresa {
        let id = registro.id;
        let comercial = registro
            .comercial
            .as_deref()
            .filter(|valor| !valor.is_empty())
            .map_or_else(String::new, |valor| {
                format!(
                    r#"<small class="d-block fw-normal text-body-secondary">{}</small>"#,
                    e(valor)
                )
            });
        let contacto: String = [registro.correo.as_deref(), registro.telefono.as_deref()]
            .into_iter()
            .flatten()
            .filter(|valor| !valor.is_empty())
            .map(|valor| format!("<div>{}</div>", e(valor)))
            .collect();
        let contacto = if contacto.is_empty() {
            r#"<span class="text-body-secondary">Sin contacto</span>"#
        } else {
            &contacto
        };
        let editar = if editable {
            menu_editar(
                &format!("{RUTA}/{id}/editar"),
                &format!("empresa-{id}"),
                "Editar empresa",
            )
        } else {
            String::new()
        };
        write!(html, r#"<tr><th scope="row">{}{comercial}</th><td class="text-nowrap">{}</td><td>{contacto}</td>
        <td><span class="badge {}">{}</span></td><td class="text-end"><div class="d-inline-flex gap-1 align-items-center">
        <a href="{RUTA}/{id}" class="btn btn-sm btn-outline-secondary accion-fila-icono" data-ajax-open="Detalle de empresa"
        title="Ver detalle" aria-label="Detalle de empresa"><i class="bi bi-eye" aria-hidden="true"></i></a>{editar}
        </div></td></tr>"#, e(&registro.razon), e(&registro.ruc),
            if registro.activa {"text-bg-success"} else {"text-bg-secondary"},
            if registro.activa {"Activa"} else {"Inactiva"}).unwrap();
    } else {
        html.push_str(r#"<tr><td colspan="5" class="p-4 text-center text-body-secondary">Todavía no hay empresas registradas.</td></tr>"#);
    }
    html.push_str("</tbody></table></div>");
    let resumen = resumen(total as u64, empresa.map(|_| (1, 1)));
    write!(html, r#"<div class="card-footer"><div class="d-flex flex-wrap align-items-center justify-content-between gap-2" data-tabla-paginacion>
    {resumen}</div></div></section></div></div></div></div>"#).unwrap();
    html
}

pub(super) fn resumen(total: u64, rango: Option<(u64, u64)>) -> String {
    let mensaje = match (total, rango) {
        (0, _) => "0 registros".to_string(),
        (_, None) => "No hay registros en esta página".to_string(),
        (1, Some(_)) => "Mostrando 1 de 1 registro".to_string(),
        (_, Some((desde, hasta))) => format!("Mostrando {desde}-{hasta} de {total} registros"),
    };
    format!(r#"<p class="tabla-resumen" role="status">{mensaje}</p>"#)
}

pub(super) fn estado(activo: bool, si: &str, no: &str) -> String {
    let (clase, etiqueta) = if activo {
        ("success", si)
    } else {
        ("secondary", no)
    };
    format!(r#"<span class="badge rounded-pill text-bg-{clase}">{etiqueta}</span>"#)
}

pub(super) fn menu_editar(ruta: &str, llave: &str, titulo: &str) -> String {
    format!(
        r#"<button type="button" class="btn btn-sm btn-outline-secondary accion-fila-icono" popovertarget="acciones-{llave}"
    aria-label="Opciones" title="Opciones" data-acciones-boton><i class="bi bi-list-ul" aria-hidden="true"></i></button>
    <div id="acciones-{llave}" popover="auto" data-acciones-menu class="acciones-fila-menu text-start" role="group" aria-label="Acciones del registro">
    <a href="{ruta}" data-ajax-open="{titulo}" class="dropdown-item d-flex gap-2 align-items-center"><i class="bi bi-pencil" aria-hidden="true"></i>Editar</a></div>"#
    )
}

pub(super) fn detalle(empresa: &Empresa) -> String {
    let campos: String = [
        ("Razón social", Some(empresa.razon.as_str())),
        ("Nombre comercial", empresa.comercial.as_deref()),
        ("RUC", Some(empresa.ruc.as_str())),
        ("Correo electrónico", empresa.correo.as_deref()),
        ("Teléfono", empresa.telefono.as_deref()),
        ("Dirección", empresa.direccion.as_deref()),
        (
            "Estado",
            Some(if empresa.activa { "Activa" } else { "Inactiva" }),
        ),
    ]
    .into_iter()
    .filter_map(|(etiqueta, valor)| {
        valor.filter(|valor| !valor.is_empty()).map(|valor| {
            format!(
                r#"<dt class="col-sm-5">{etiqueta}</dt><dd class="col-sm-7 text-break">{}</dd>"#,
                e(valor)
            )
        })
    })
    .collect();
    let logo = if empresa.tiene_logo {
        format!(
            r#"<div class="col-auto"><img class="d-block ficha-detalle-foto" src="{RUTA}/{}/logo" alt="Imagen de Detalle de empresa" width="144" height="144" decoding="async"></div>"#,
            empresa.id
        )
    } else {
        String::new()
    };
    format!(
        r#"<div class="app-content py-3"><div class="container-fluid">
    <section class="card" data-ajax-form><h1 class="card-header fs-5">Detalle de empresa</h1>
    <div class="card-body"><div class="row gx-3 flex-nowrap align-items-start"><div class="col"><dl class="row mb-0">{campos}</dl></div>{logo}</div></div>
    <div class="card-footer d-flex justify-content-end gap-2"><a href="{RUTA}" class="btn btn-outline-secondary" data-ajax-close>Cerrar</a></div></section></div></div>"#
    )
}

pub(super) fn editar(
    empresa: &Empresa,
    sucursales: bool,
    periodos: bool,
    ambiente_del_servidor: u8,
    envio_produccion: bool,
) -> String {
    let id = empresa.id;
    let mut html = encabezado("Editar empresa", "Configuración", "bi-buildings", "");
    write!(html, r#"<form action="{RUTA}/{id}" method="post" class="card shadow-sm" data-ajax-form data-ajax-action
        data-ajax-archivos-json data-ajax-destino="{RUTA}?estado=guardado" data-usuario-form>
        <input type="hidden" name="_method" value="PUT"><div class="card-header"><h2 class="card-title mb-0">Editar empresa</h2></div>
        <div class="card-body"><div class="nav nav-pills ficha-tabs usuario-tabs" role="tablist" aria-label="Secciones de la ficha" hidden>"#).unwrap();
    for (clave, nombre, icono) in [
        ("generales", "General", "bi-buildings"),
        ("ubicacion", "Ubicación", "bi-geo-alt"),
        ("identidad", "Logo y firma", "bi-patch-check"),
        ("operacion", "Configuración", "bi-sliders"),
    ] {
        let activo = if clave == "generales" { " active" } else { "" };
        write!(html, r#"<button type="button" class="nav-link{activo}" id="empresa-tab-{clave}" aria-controls="empresa-{clave}"
        aria-label="{nombre}" title="{nombre}" role="tab" data-usuario-tab="{clave}"><i class="bi {icono}" aria-hidden="true"></i>
        <span class="ficha-tab-etiqueta">{nombre}</span></button>"#).unwrap();
    }
    html.push_str("</div>");
    panel(
        &mut html,
        "generales",
        "Identificación de la empresa",
        "bi-buildings",
    );
    html.push_str(r#"<div class="row g-3">"#);
    for (campo, etiqueta, tipo, limite, valor) in [
        (
            "razon_social",
            "Razón social",
            "text",
            160,
            Some(empresa.razon.as_str()),
        ),
        ("ruc", "RUC", "text", 13, Some(empresa.ruc.as_str())),
        (
            "nombre_comercial",
            "Nombre comercial",
            "text",
            160,
            empresa.comercial.as_deref(),
        ),
        (
            "email",
            "Correo electrónico",
            "email",
            254,
            empresa.correo.as_deref(),
        ),
        (
            "telefono",
            "Teléfono",
            "tel",
            30,
            empresa.telefono.as_deref(),
        ),
    ] {
        let columna = if matches!(campo, "email" | "telefono") {
            "col-md-6"
        } else {
            "col-12"
        };
        let validacion = match campo {
            "ruc" => r#"required inputmode="numeric" pattern="[0-9]{13}""#,
            "razon_social" => "required",
            _ => "",
        };
        write!(html, r#"<div class="{columna}"><label for="{campo}" class="form-label fw-semibold">{etiqueta}</label>
        <input id="{campo}" name="{campo}" type="{tipo}" maxlength="{limite}" class="form-control" value="{}" {validacion}></div>"#, e(valor.unwrap_or(""))).unwrap();
    }
    html.push_str("</div></section>");
    panel(&mut html, "ubicacion", "Dirección registrada", "bi-geo-alt");
    write!(html, r#"<label for="direccion" class="form-label fw-semibold">Dirección</label>
    <input id="direccion" name="direccion" class="form-control" autocomplete="street-address" maxlength="255" value="{}"></section>"#, e(empresa.direccion.as_deref().unwrap_or(""))).unwrap();
    panel(
        &mut html,
        "identidad",
        "Identidad y certificado",
        "bi-patch-check",
    );
    let logo = empresa.tiene_logo.then(|| format!("{RUTA}/{id}/logo"));
    let firma = empresa.vencimiento.as_deref().map_or_else(String::new, |vence| {
        let (clase, texto) = if empresa.firma_vigente { ("success", "Certificado vigente") } else { ("danger", "Certificado vencido") };
        format!(r#"<div class="d-flex flex-wrap align-items-center gap-2 mb-3"><span class="badge rounded-pill text-bg-{clase}">{texto}</span>
        <small class="text-body-secondary">Vencimiento {}</small></div>"#, e(vence))
    });
    write!(html, r#"<div class="row g-3 align-items-start"><div class="col-md-6 empresa-logo-adjunto">{}</div>
    <div class="col-md-6">{}<div class="ficha-adjunto mt-3 p-3">{firma}
    <label for="empresa-firma-clave" class="form-label fw-semibold">Clave del certificado</label>
    <input type="password" name="clave_firma" id="empresa-firma-clave" class="form-control" maxlength="255" autocomplete="new-password">
    <div class="form-text">Se requiere al seleccionar un certificado.</div></div></div></div></section>"#,
    adjunto("logo", "Logo de la empresa", "image/png,image/jpeg,image/webp", "PNG, JPG o WebP · máximo 1 MB",
        if logo.is_some() { "Cambiar logo" } else { "Seleccionar logo" }, logo.as_deref()),
    adjunto("firma", "Certificado de firma electrónica", ".p12,.pfx", "P12 o PFX · máximo 512 KB",
        if empresa.vencimiento.is_some() { "Reemplazar certificado" } else { "Seleccionar certificado" }, None)).unwrap();
    panel(
        &mut html,
        "operacion",
        "Configuración operativa y fiscal",
        "bi-sliders",
    );
    let predeterminado = match ambiente_del_servidor {
        1 => "Pruebas",
        2 => "Producción",
        _ => "Por configurar",
    };
    html.push_str(r#"<div class="mb-3"><label for="ambiente_sri" class="form-label fw-semibold">Ambiente de comprobantes electrónicos (SRI)</label>
    <select id="ambiente_sri" name="ambiente_sri" class="form-select" aria-describedby="empresa-ambiente-sri-ayuda">"#);
    for (valor, etiqueta) in [
        (None, format!("Usar el ambiente del servidor ({predeterminado})")),
        (Some(1), "Pruebas".into()),
        (Some(2), "Producción".into()),
    ] {
        let seleccionado = if empresa.ambiente_sri == valor { " selected" } else { "" };
        let valor = valor.map(|valor| valor.to_string()).unwrap_or_default();
        write!(html, r#"<option value="{valor}"{seleccionado}>{etiqueta}</option>"#).unwrap();
    }
    html.push_str(r#"</select><div id="empresa-ambiente-sri-ayuda" class="form-text">Se aplica a las nuevas facturas, retenciones y guías de remisión de esta empresa."#);
    if !envio_produccion {
        html.push_str(" El servidor tiene deshabilitado el envío a producción.");
    }
    html.push_str("</div></div>");
    html.push_str(r#"<div class="list-group">"#);
    if sucursales {
        html.push_str(r#"<a class="list-group-item list-group-item-action" href="/configuraciones/sucursales" data-workspace-link="configuracion.sucursales.index"><i class="bi bi-diagram-3 me-2" aria-hidden="true"></i>Sucursales</a>"#);
    }
    if periodos {
        html.push_str(r#"<a class="list-group-item list-group-item-action" href="/contabilidad/periodos" data-workspace-link="contabilidad.periodos.index"><i class="bi bi-calendar-range me-2" aria-hidden="true"></i>Períodos contables</a>"#);
    }
    write!(html, r#"<a class="list-group-item list-group-item-action" href="{RUTA}/parametros" data-workspace-link="configuracion.empresas.parametros"
    data-workspace-label="Parámetros fiscales"><i class="bi bi-percent me-2" aria-hidden="true"></i>Parámetros fiscales y participación de trabajadores</a>
    </div></section></div><div class="card-footer d-flex flex-wrap justify-content-between align-items-center gap-2">
    {}<div class="d-flex gap-2"><a href="{RUTA}" class="btn btn-outline-secondary" data-ajax-close>Cancelar</a>
    <button class="btn btn-primary" type="submit"><i class="bi bi-check2 me-1" aria-hidden="true"></i>Guardar cambios</button></div></div></form></div></div>"#,
        interruptor(empresa.activa, "Empresa activa")).unwrap();
    html
}

fn panel(html: &mut String, clave: &str, titulo: &str, icono: &str) {
    write!(html, r#"<section id="empresa-{clave}" role="tabpanel" aria-labelledby="empresa-tab-{clave}" class="ficha-bloque" data-usuario-panel="{clave}">{}"#,
        bloque(titulo, icono)).unwrap();
}

pub(super) fn bloque(titulo: &str, icono: &str) -> String {
    format!(r#"<h2 class="h6"><i class="bi {icono} me-2" aria-hidden="true"></i>{titulo}</h2>"#)
}

pub(super) fn interruptor(activo: bool, titulo: &str) -> String {
    let marcado = if activo { "checked" } else { "" };
    format!(
        r#"<label class="form-check form-switch ficha-estado"><input name="activo" type="hidden" value="0">
    <input name="activo" type="checkbox" value="1" class="form-check-input" role="switch" aria-label="{titulo}" {marcado}>
    <span class="ficha-estado-activo" aria-hidden="true">Activo</span><span class="ficha-estado-inactivo" aria-hidden="true">Inactivo</span></label>"#
    )
}

fn adjunto(
    campo: &str,
    titulo: &str,
    formatos: &str,
    ayuda: &str,
    accion: &str,
    logo: Option<&str>,
) -> String {
    let (clase, superior, etiqueta, pie, icono) = if campo == "logo" {
        let fuente = logo.map_or_else(|| "hidden".to_string(), |url| format!(r#"src="{url}""#));
        (
            " ficha-adjunto-foto",
            format!(
                r#"<div class="ficha-adjunto-encabezado"><strong id="{campo}-titulo">{titulo}</strong></div>
        <div class="ficha-foto" aria-hidden="true"><i class="bi bi-image"></i><img data-adjunto-vista {fuente} alt=""></div>"#
            ),
            String::new(),
            format!(r#"<small id="{campo}-ayuda" class="ficha-adjunto-ayuda">{ayuda}</small>"#),
            "bi-camera",
        )
    } else {
        (
            "",
            String::new(),
            format!(
                r#"<span class="clientes-icono" aria-hidden="true"><i class="bi bi-file-earmark-lock"></i></span>
        <span class="ficha-adjunto-texto"><strong id="{campo}-titulo">{titulo}</strong><small id="{campo}-ayuda">{ayuda}</small></span>"#
            ),
            String::new(),
            "bi-upload",
        )
    };
    format!(
        r#"<div class="ficha-adjunto{clase}" data-ficha-adjunto>{superior}<label class="ficha-adjunto-selector">
    <input type="file" id="{campo}" name="{campo}" accept="{formatos}" class="visually-hidden" data-adjunto-max="{}"
    aria-labelledby="{campo}-titulo {campo}-accion" aria-describedby="{campo}-ayuda">{etiqueta}
    <span class="ficha-adjunto-accion" id="{campo}-accion"><i class="bi {icono}" aria-hidden="true"></i>{accion}</span></label>{pie}
    <div class="ficha-adjunto-seleccion" data-adjunto-seleccion hidden><ul class="list-unstyled mb-0" data-adjunto-lista aria-live="polite"></ul>
    <button type="button" class="btn btn-sm btn-outline-secondary" data-adjunto-limpiar>Quitar selección</button></div></div>"#,
        if campo == "logo" {
            super::LIMITE_LOGO
        } else {
            512 * 1024
        }
    )
}
