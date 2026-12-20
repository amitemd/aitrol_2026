use std::fmt::Write;

use super::dominio::{COMPONENTES, Cliente, Edicion, Filtros, PERFIL_PERSONA, Pagina};
use crate::vista_acceso::escapar;

const LISTADO: &str = r#"<div class="app-content-header clientes-cabecera">
    <div class="container-fluid d-flex flex-nowrap flex-md-wrap align-items-center justify-content-between gap-2 gap-md-3">
        <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo">
            <span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span>
            <div><h1 class="mb-0 fs-3 fw-semibold">{titulo}</h1><p class="mb-0 text-body-secondary">Directorio de {plural}</p></div>
        </div>
        {crear}
    </div>
</div>
<div class="app-content"><div class="container-fluid">
    <div class="card clientes-directorio" data-ajax-list>
        <div class="card-header bg-body p-3">
            <form method="get" action="{ruta}" class="d-flex flex-wrap gap-2" role="search" data-ajax-search>
                <label class="visually-hidden" for="q">Buscar en el listado</label>
                <div class="input-group clientes-busqueda">
                    <span class="input-group-text bg-body-tertiary"><i class="bi bi-search" aria-hidden="true"></i></span>
                    <input class="form-control" id="q" name="q" type="search" maxlength="160"
                        value="{busqueda}" placeholder="Nombre, identificación o correo">
                    <button class="btn btn-outline-primary" type="submit">Buscar</button>
                </div>
                <input type="hidden" name="per_page" value="{por_pagina}">
                {limpiar}
            </form>
        </div>
        <div data-clientes-listado data-workspace-resultados>
            <div class="px-3 py-2 small text-body-secondary border-bottom">{conteo}</div>
            <div class="table-responsive">
                <table class="table table-hover align-middle mb-0">
                    <caption class="visually-hidden">Listado de {plural}</caption>
                    <thead class="clientes-tabla-cabecera"><tr>
                        <th scope="col">Nombre</th><th scope="col">Identificación</th><th scope="col">Contacto</th>
                        <th scope="col">Estado</th><th scope="col" class="text-nowrap">Creado por</th>
                        <th scope="col" class="text-nowrap">Creado el</th><th scope="col" class="text-nowrap">Modificado por</th>
                        <th scope="col" class="text-nowrap">Modificado el</th><th scope="col"><span class="visually-hidden">Acciones</span></th>
                    </tr></thead>
                    <tbody>{filas}</tbody>
                </table>
            </div>
            <div class="card-footer">{paginacion}</div>
        </div>
    </div>
</div></div>"#;

pub(in crate::modulos) struct Directorio {
    pub titulo: &'static str,
    pub singular: &'static str,
    pub plural: &'static str,
    pub ruta: &'static str,
    pub icono: &'static str,
}

const CLIENTES: Directorio = Directorio {
    titulo: "Clientes",
    singular: "cliente",
    plural: "clientes",
    ruta: "/clientes",
    icono: "bi-people",
};

#[derive(Clone, Copy, Default)]
pub struct Acciones {
    pub crear: bool,
    pub editar: bool,
    pub estado_cuenta: bool,
    pub compras: bool,
    pub eliminar: bool,
    pub apertura: bool,
}

pub fn listado(pagina: &Pagina, filtros: &Filtros, acciones: Acciones) -> String {
    directorio_listado(pagina, filtros, &CLIENTES, acciones)
}

pub(in crate::modulos) fn render_listado(
    pagina: &Pagina,
    filtros: &Filtros,
    directorio: &Directorio,
    acciones: Acciones,
) -> String {
    directorio_listado(pagina, filtros, directorio, acciones)
}

fn directorio_listado(
    pagina: &Pagina,
    filtros: &Filtros,
    directorio: &Directorio,
    acciones: Acciones,
) -> String {
    let Directorio {
        titulo,
        singular,
        plural,
        ruta,
        icono,
    } = *directorio;
    let mut filas = String::new();
    for cliente in &pagina.clientes {
        let mut nombre = escapar(&cliente.nombre);
        if ruta == "/proveedores" && acciones.estado_cuenta {
            crate::modulos::comercial::cartera_proveedores::enlace_cuenta(&mut nombre, Some(cliente.id), None);
        }
        let identificacion = escapar(&cliente.identificacion);
        let tipo = cliente.etiqueta_identificacion();
        let estado = cliente.estado();
        let clase = if cliente.activo {
            "bg-success-subtle text-success-emphasis"
        } else {
            "bg-secondary-subtle text-secondary-emphasis"
        };
        let id = cliente.id;
        let mut contacto = String::new();
        for dato in [cliente.correo.as_deref(), cliente.telefono.as_deref()]
            .into_iter()
            .flatten()
            .filter(|dato| !dato.is_empty())
        {
            write!(contacto, "<div>{}</div>", escapar(dato)).unwrap();
        }
        if contacto.is_empty() {
            contacto.push_str(r#"<span class="text-body-secondary">-</span>"#);
        }
        write!(filas, r#"<tr><th scope="row">{nombre}</th><td><small class="d-block text-body-secondary">{tipo}</small>
            <span class="text-nowrap clientes-identificacion">{identificacion}</span></td><td>{contacto}</td>
            <td><span class="badge rounded-pill {clase}">{estado}</span></td>"#).unwrap();
        for dato in [
            &cliente.creado_por,
            &cliente.creado_el,
            &cliente.modificado_por,
            &cliente.modificado_el,
        ] {
            write!(
                filas,
                r#"<td class="text-nowrap">{}</td>"#,
                escapar(dato.as_deref().unwrap_or("-"))
            )
            .unwrap();
        }
        write!(filas, r#"<td class="text-end"><div class="d-inline-flex gap-1 align-items-center">
            <a class="btn btn-sm btn-outline-secondary accion-fila-icono" href="{ruta}/{id}" data-ajax-open="Detalle de {singular}"
            aria-label="Detalle de {singular}" title="Ver detalle"><i class="bi bi-eye" aria-hidden="true"></i></a>{}</div></td></tr>"#,
            menu_fila(cliente, directorio, acciones)).unwrap();
    }
    let buscando = !filtros.busqueda.is_empty();
    if filas.is_empty() {
        let mensaje: String = if buscando {
            "No hay coincidencias".into()
        } else {
            format!("Todavía no hay {plural}")
        };
        let ayuda = if buscando {
            "Prueba con otro término de búsqueda."
        } else if acciones.crear {
            "Usa Nuevo cliente para agregar el primer registro."
        } else {
            ""
        };
        write!(filas, r#"<tr><td colspan="9" class="text-center clientes-vacio">
            <span class="clientes-icono mx-auto mb-3" aria-hidden="true"><i class="bi bi-person-lines-fill"></i></span>
            <p class="fw-semibold mb-1">{mensaje}</p><p class="text-body-secondary mb-0">{ayuda}</p></td></tr>"#).unwrap();
    }
    let conteo = format!(
        "{} {} {}",
        pagina.total,
        if pagina.total == 1 { singular } else { plural },
        if buscando {
            "encontrados"
        } else {
            "en el directorio"
        }
    );
    let limpiar = if buscando {
        format!(r#"<a href="{ruta}" class="btn btn-outline-secondary">Limpiar</a>"#)
    } else {
        String::new()
    };
    let mut crear = if acciones.crear {
        format!(r#"<a href="{ruta}/create" class="btn btn-primary listado-cabecera-alta" data-ajax-open="Nuevo {singular}" aria-label="Nuevo {singular}"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nuevo {singular}</span></a>"#)
    } else { String::new() };
    if acciones.apertura {
        crear=format!(r#"<div class="d-flex flex-nowrap gap-2"><a class="btn btn-outline-primary listado-cabecera-accion" href="{ruta}/saldos-iniciales" title="Saldos iniciales" aria-label="Saldos iniciales"><i class="bi bi-wallet2 me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Saldos iniciales</span></a>{crear}</div>"#);
    }
    LISTADO
        .replace("{crear}", &crear)
        .replace("{icono}", icono)
        .replace("{titulo}", titulo)
        .replace("{plural}", plural)
        .replace("{ruta}", ruta)
        .replace("{por_pagina}", &filtros.por_pagina.to_string())
        .replace("{limpiar}", &limpiar)
        .replace("{conteo}", &conteo)
        .replace("{paginacion}", &paginacion(pagina, filtros, ruta))
        .replace("{filas}", &filas)
        .replace("{busqueda}", &escapar(&filtros.busqueda))
}

pub(in crate::modulos) fn menu_contextual(id: &str, contenido: &str) -> String {
    if contenido.is_empty() {
        return String::new();
    }
    let id = escapar(id);
    format!(
        r#"<button type="button" class="btn btn-sm btn-outline-secondary accion-fila-icono" popovertarget="{id}"
        aria-label="Opciones" title="Opciones" data-acciones-boton><i class="bi bi-list-ul" aria-hidden="true"></i></button>
        <div id="{id}" popover="auto" data-acciones-menu class="acciones-fila-menu text-start" role="group" aria-label="Acciones del registro">{contenido}</div>"#
    )
}

fn menu_fila(cliente: &Cliente, directorio: &Directorio, acciones: Acciones) -> String {
    let id = cliente.id;
    let Directorio { ruta, singular, plural, .. } = *directorio;
    let mut menu = String::new();
    if acciones.editar {
        write!(menu, r#"<a class="dropdown-item d-flex gap-2 align-items-center" href="{ruta}/{id}/edit" data-ajax-open="Editar {singular}">
            <i class="bi bi-pencil" aria-hidden="true"></i>Editar</a>"#).unwrap();
        if acciones.estado_cuenta || acciones.compras || acciones.eliminar {
            menu.push_str(r#"<hr class="dropdown-divider my-1">"#);
        }
    }
    if acciones.estado_cuenta {
        menu.push_str(&enlace_directorio(ruta, id, "estado-de-cuenta", "Estado de cuenta", "bi-wallet2", true));
    }
    if acciones.compras {
        menu.push_str(&enlace_directorio(ruta, id, "compras", "Compras del proveedor", "bi-bag-check", true));
    }
    if acciones.eliminar {
        write!(menu, r#"<form method="post" action="{ruta}/{id}/eliminar" data-ajax-action data-ajax-urlencoded data-accion-confirmar="¿Eliminar {singular} {}?">
            <button type="submit" class="dropdown-item d-flex gap-2 align-items-center text-danger"><i class="bi bi-trash3" aria-hidden="true"></i>Eliminar</button></form>"#, escapar(&cliente.nombre)).unwrap();
    }
    menu_contextual(&format!("acciones-{plural}-{id}"), &menu)
}

fn enlace_directorio(ruta: &str, id: u64, destino: &str, titulo: &str, icono: &str, menu: bool) -> String {
    let seccion = ruta.trim_start_matches('/');
    let clave = if destino == "estado-de-cuenta" { "estado-cuenta" } else { destino };
    let clase = if menu { "dropdown-item d-flex gap-2 align-items-center" } else { "btn btn-outline-primary" };
    let reenviar = if menu || seccion == "proveedores" { " data-workspace-forward" } else { "" };
    format!(r#"<a class="{clase}" href="{ruta}/{id}/{destino}" data-workspace-link="{seccion}.{clave}.{id}" data-workspace-label="{titulo}"{reenviar}>
        <i class="bi {icono}{margen}" aria-hidden="true"></i>{titulo}</a>"#, margen = if menu { "" } else { " me-1" })
}

fn paginacion(pagina: &Pagina, filtros: &Filtros, ruta: &str) -> String {
    let desde = if pagina.clientes.is_empty() {
        0
    } else {
        filtros.desplazamiento() + 1
    };
    let hasta = if desde == 0 {
        0
    } else {
        filtros.desplazamiento() + pagina.clientes.len() as u64
    };
    let ultima = pagina.total.div_ceil(filtros.por_pagina);
    let resumen = match (pagina.total, hasta) {
        (0, _) => "0 registros".into(),
        (_, 0) => "No hay registros en esta página".into(),
        (1, _) => "Mostrando 1 de 1 registro".into(),
        (total, _) => format!("Mostrando {desde}-{hasta} de {total} registros"),
    };
    let mut html = format!(
        r#"<div class="d-flex flex-wrap align-items-center justify-content-between gap-2" data-tabla-paginacion>
        <p class="tabla-resumen" role="status">{resumen}</p>"#,
    );
    if ultima > 1 {
        let mut busqueda = String::new();
        for byte in filtros.busqueda.bytes() {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                busqueda.push(char::from(byte));
            } else {
                write!(busqueda, "%{byte:02X}").unwrap();
            }
        }
        let enlace = |pagina| {
            format!(
                "{ruta}?q={busqueda}&amp;per_page={}&amp;page={pagina}",
                filtros.por_pagina
            )
        };
        html.push_str(r#"<nav aria-label="Paginación de registros"><ul class="pagination pagination-sm mb-0">"#);
        if filtros.pagina > 1 {
            write!(html, r#"<li class="page-item"><a class="page-link" href="{}" rel="prev" aria-label="Anterior">&lt;</a></li>"#, enlace(filtros.pagina - 1)).unwrap();
        }
        write!(html, r#"<li class="page-item active" aria-current="page"><span class="page-link">{}</span></li>"#, filtros.pagina).unwrap();
        if filtros.pagina < ultima && filtros.pagina < 1_000_000 {
            write!(html, r#"<li class="page-item"><a class="page-link" href="{}" rel="next" aria-label="Siguiente">&gt;</a></li>"#, enlace(filtros.pagina + 1)).unwrap();
        }
        html.push_str("</ul></nav>");
    }
    html.push_str("</div>");
    html
}

pub fn ficha(cliente: &Cliente, estado_cuenta: bool, tiene_foto: bool) -> String {
    detalle(cliente, &CLIENTES, estado_cuenta, false, tiene_foto)
}

pub fn formulario(id: Option<u64>, edicion: &Edicion) -> String {
    formulario_directorio(id, edicion, &CLIENTES)
}

pub(in crate::modulos) fn formulario_directorio(id: Option<u64>, edicion: &Edicion, vista: &Directorio) -> String {
    formulario_ficha(id, edicion, vista, None)
}

pub(in crate::modulos) fn formulario_para_factura() -> String {
    formulario_ficha(None, &Edicion::default(), &CLIENTES, Some("/ventas/documentos/clientes/vincular"))
}

fn formulario_ficha(id: Option<u64>, edicion: &Edicion, vista: &Directorio, destino: Option<&str>) -> String {
    let Directorio { ruta, singular, .. } = *vista;
    let cliente = ruta == "/clientes";
    let verbo = if id.is_some() { "Editar" } else { "Nuevo" };
    let titulo = format!("{verbo} {singular}");
    let url = destino.map_or_else(|| id.map_or_else(|| ruta.to_owned(), |id| format!("{ruta}/{id}")), str::to_owned);
    let estado_editable = if destino.is_some() { " disabled" } else { "" };
    let envio = if destino.is_some() { "data-ajax-urlencoded" } else { "data-ajax-archivos-json data-ajax-action" };
    let mut pestanas = String::new();
    let paneles = [
        ("generales", "Datos generales", "bi-person-vcard"),
        ("distribucion", "Distribución", "bi-signpost-2"),
        ("contactos", "Contactos", "bi-person-lines-fill"),
        ("documentos", "Documentos", "bi-folder2-open"),
    ];
    for (clave, nombre, icono) in paneles {
        let nombre = if !cliente && clave == "distribucion" { "Ubicación" } else { nombre };
        let activa = clave == "generales";
        let clase = if activa { " active" } else { "" };
        write!(pestanas, r#"<button type="button" class="nav-link{clase}" data-ficha-tab="{clave}" aria-pressed="{activa}" aria-controls="ficha-{clave}" title="{nombre}">
            <i class="bi {icono}" aria-hidden="true"></i><span class="ficha-tab-etiqueta">{nombre}</span></button>"#).unwrap();
    }
    let (tipo, etiqueta) = crate::modulos::selectores::IDENTIFICACION_CLIENTE.iter()
        .find(|(tipo, _)| *tipo == edicion.valor("tipo_identificacion")).copied()
        .unwrap_or(crate::modulos::selectores::IDENTIFICACION_CLIENTE[0]);
    let opciones = format!(r#"<option value="{tipo}" selected>{etiqueta}</option>"#);
    let mut nombre = String::new();
    for (clave, etiqueta, limite) in COMPONENTES {
        nombre.push_str(&campo(edicion, clave, etiqueta, limite, "text", "col-md-6"));
    }
    let anterior = if id.is_some() && edicion.valor("primer_nombre").is_empty() {
        " open"
    } else {
        ""
    };
    let anterior = format!(
        r#"<details class="col-12"{anterior}><summary>Razón social o nombre completo anterior</summary>
        <div class="row g-3 mt-1">{}{}</div></details>"#,
        campo(
            edicion,
            "nombres",
            "Nombres o razón social",
            160,
            "text",
            "col-md-6"
        ),
        campo(edicion, "apellidos", "Apellidos", 100, "text", "col-md-6")
    );
    let nacimiento = campo(
        edicion,
        "fecha_nacimiento",
        "Fecha de nacimiento",
        10,
        "date",
        "col-md-6",
    );
    let observacion = escapar(edicion.valor("observacion"));
    let mut distribucion = String::new();
    let mut contactos = String::new();
    let perfil: serde_json::Value =
        serde_json::from_str(edicion.valor("perfil")).unwrap_or_default();
    let mut adicionales = String::new();
    if let Some(lista) = perfil["contactos"].as_array() {
        for (indice, valores) in lista.iter().take(10).enumerate() {
            adicionales.push_str(&contacto(&indice.to_string(), valores));
        }
    }
    let plantilla_contacto = contacto("__indice__", &serde_json::Value::Null);
    let mut archivos = String::new();
    if let Some(id) = id {
        if let Ok(documentos) =
            serde_json::from_str::<Vec<serde_json::Value>>(edicion.valor("documentos"))
        {
            for documento in documentos {
                if let Some(archivo) = documento["id"]
                    .as_str()
                    .filter(|valor| super::archivos::uuid(valor))
                {
                    let nombre = escapar(documento["nombre"].as_str().unwrap_or("Documento"));
                    write!(archivos, r#"<li class="list-group-item px-0"><a class="ficha-archivo-guardado" href="{ruta}/{id}/documentos/{archivo}">
                        <i class="bi bi-file-earmark" aria-hidden="true"></i><span>{nombre}</span><i class="bi bi-download ms-auto" aria-hidden="true"></i></a></li>"#).unwrap();
                }
            }
        }
    }
    if archivos.is_empty() {
        archivos.push_str(r#"<li class="list-group-item px-0 text-body-secondary">Todavía no hay archivos adjuntos.</li>"#);
    }
    let foto_url = id.filter(|_| edicion.valor("foto").starts_with(&format!("{}/fotos/", &ruta[1..])))
        .map(|id| format!("{ruta}/{id}/foto"));
    let foto_titulo = if cliente { "Foto del cliente" } else { "Foto o logotipo del proveedor" };
    let foto_icono = if cliente { "bi-person" } else { "bi-truck" };
    let foto = if destino.is_none() {
        adjunto_ficha("foto", foto_titulo, foto_icono, foto_url.as_deref())
    } else {
        format!(r#"<div class="ficha-adjunto ficha-adjunto-foto pb-3"><div class="ficha-adjunto-encabezado"><strong>{foto_titulo}</strong></div>
          <div class="ficha-foto"><i class="bi {foto_icono}" aria-hidden="true"></i></div></div>"#)
    };
    distribucion.push_str(&campo(edicion, "direccion", "Dirección", 255, "text", "col-12"));
    let ciudad = escapar(edicion.valor("id_ciudad"));
    write!(distribucion, r#"<div class="col-12" data-ubicacion data-url="/configuraciones/ubicaciones/opciones" data-ciudad="{ciudad}">
      <div class="row g-3">
        <div class="col-md-4"><label for="ficha-pais" class="form-label">País</label><select class="form-select" id="ficha-pais" data-ubicacion-pais><option value="">Seleccionar</option></select></div>
        <div class="col-md-4"><label for="ficha-provincia" class="form-label">Provincia o estado</label><select class="form-select" id="ficha-provincia" data-ubicacion-provincia disabled><option value="">Seleccionar</option></select></div>
        <div class="col-md-4"><label for="ficha-ciudad" class="form-label">Ciudad</label><select class="form-select" id="ficha-ciudad" name="id_ciudad" data-ubicacion-ciudad disabled><option value="">Seleccionar</option></select></div>
      </div><p class="form-text mb-0" data-ubicacion-estado role="status"></p></div>"#).unwrap();
    for (clave, etiqueta, limite) in PERFIL_PERSONA.into_iter().skip(3).take(4) {
        distribucion.push_str(&campo(edicion, clave, etiqueta, limite, "text", "col-md-3"));
    }
    let referencia = escapar(edicion.valor("referencia"));
    let etiqueta_referencia = if cliente { "Referencia de entrega" } else { "Referencia de la dirección" };
    write!(distribucion, r#"<div class="col-12"><label for="referencia" class="form-label">{etiqueta_referencia}</label>
      <textarea id="referencia" name="referencia" class="form-control" rows="2" maxlength="1000">{referencia}</textarea></div>"#).unwrap();
    if cliente {
        distribucion.push_str(&campo(
        edicion,
        "zona",
        "Zona de distribución",
        100,
        "text",
        "col-md-4",
    ));
    for (clave, etiqueta, maximo) in [("latitud", "Latitud", 90), ("longitud", "Longitud", 180)] {
        let valor = escapar(edicion.valor(clave));
        write!(distribucion, r#"<div class="col-md-6"><label class="form-label" for="{clave}">{etiqueta}</label>
            <input class="form-control" id="{clave}" name="{clave}" type="number" min="-{maximo}" max="{maximo}" step="any" value="{valor}"></div>"#).unwrap();
        }
    } else if !edicion.valor("ciudad").is_empty() || !edicion.valor("provincia").is_empty() {
        distribucion.push_str(&campo(edicion, "ciudad", "Ciudad", 100, "text", "col-md-6"));
        distribucion.push_str(&campo(edicion, "provincia", "Provincia", 100, "text", "col-md-6"));
    }
    let mapa = if cliente { r#"<div class="d-flex flex-wrap gap-2 align-items-center mt-3">
        <button type="button" class="btn btn-outline-primary btn-sm" data-ficha-mapa-abrir><i class="bi bi-map me-1" aria-hidden="true"></i>Abrir mapa</button>
        <span class="small text-body-secondary" data-ficha-mapa-estado role="status">Selecciona un punto en el mapa o ingresa las coordenadas.</span>
        </div><div class="ficha-mapa mt-3" data-ficha-mapa hidden aria-label="Mapa de ubicación del cliente"></div>"# } else { "" };
    let titulo_ubicacion = if cliente { "Distribución" } else { "Ubicación" };
    let adjuntar = if destino.is_none() { adjunto_ficha("adjuntos", "Adjuntar documentos", "bi-paperclip", None) } else { String::new() };
    let documentos = format!(r#"<section id="ficha-documentos" class="ficha-bloque" data-ficha-panel="documentos" aria-label="Documentos" hidden>
        <h2 class="ficha-bloque-titulo fs-6"><i class="bi bi-folder2-open me-2"></i>Documentos</h2>
        {adjuntar}<h3 class="fs-6 fw-semibold mt-4">Archivos del {singular}</h3><ul class="list-group list-group-flush">{archivos}</ul>
        </section>"#);
    for (clave, etiqueta, limite, tipo) in [
        ("email", "Correo electrónico", 254, "email"),
        ("telefono", "Teléfono", 30, "tel"),
        ("celular", "Celular", 100, "tel"),
    ] {
        contactos.push_str(&campo(edicion, clave, etiqueta, limite, tipo, "col-md-4"));
    }
    let identificacion = escapar(edicion.valor("identificacion"));
    let formulario_persona = &ruta[1..];
    let registro_persona = id.unwrap_or(0);
    let permite_existente = if destino.is_some() { " data-persona-permitir-existente" } else { "" };
    let ayuda_identificacion = if destino.is_some() {
        r#"<p class="form-text mb-0" id="ficha-ayuda-identificacion">Si la identificación ya está registrada, puedes guardar con ese dato. Si es nueva, completa el nombre.</p>"#
    } else {
        ""
    };
    let descripcion_identificacion = if destino.is_some() { r#" aria-describedby="ficha-ayuda-identificacion""# } else { "" };
    let checked = if id.is_none() || edicion.valor("activo") == "1" {
        " checked"
    } else {
        ""
    };
    format!(
        r#"<div class="app-content-header"><div class="container-fluid"><h1 class="fs-3 mb-0">{titulo}</h1></div></div>
        <div class="app-content"><div class="container-fluid">
        <form method="post" action="{url}" class="card ficha-cliente" data-ajax-form {envio} data-ajax-destino="{ruta}" data-ficha-cliente>
            <div class="card-body">
                <div class="nav nav-pills ficha-tabs" role="navigation" aria-label="Secciones de la ficha">{pestanas}</div>
                <section id="ficha-generales" class="ficha-bloque" data-ficha-panel="generales" aria-label="Datos generales">
                    <h2 class="ficha-bloque-titulo fs-6"><i class="bi bi-person-vcard me-2"></i>Identificación</h2>
                    <div class="ficha-perfil"><div class="row g-3">
                        <div class="col-md-6"><label class="form-label" for="tipo_identificacion">Tipo de identificación</label>
                            <select class="form-select" id="tipo_identificacion" name="tipo_identificacion" required data-select2-url="/selectores/identificacion-cliente" data-select2-min="0">{opciones}</select></div>
                        <div class="col-md-6"><label class="form-label" for="identificacion">Identificación</label>
                            <div data-selector-persona="/personas/formularios/{formulario_persona}" data-persona-registro="{registro_persona}"{permite_existente}>
                                <input class="form-control text-end" id="identificacion" name="identificacion" maxlength="30" value="{identificacion}" required autofocus{descripcion_identificacion} autocomplete="off" spellcheck="false" data-identificacion-persona>
                                <div class="list-group mt-1" data-persona-resultados hidden></div><p class="form-text mb-0" data-persona-estado role="status" hidden></p>
                            </div>{ayuda_identificacion}</div>
                        {nombre}{anterior}{nacimiento}
                        <div class="col-12"><label class="form-label" for="observacion">Observación</label>
                            <textarea id="observacion" name="observacion" class="form-control" rows="2" maxlength="3000">{observacion}</textarea></div>
                    </div><aside class="ficha-perfil-foto">{foto}</aside></div>
                </section>
                <section id="ficha-distribucion" class="ficha-bloque" data-ficha-panel="distribucion" aria-label="{titulo_ubicacion}" hidden>
                    <h2 class="ficha-bloque-titulo fs-6"><i class="bi bi-signpost-2 me-2"></i>{titulo_ubicacion}</h2>
                    <div class="row g-3">{distribucion}</div>{mapa}</section>
                <section id="ficha-contactos" class="ficha-bloque" data-ficha-panel="contactos" aria-label="Contactos" hidden>
                    <h2 class="ficha-bloque-titulo fs-6"><i class="bi bi-person-lines-fill me-2"></i>Datos de contacto</h2>
                    <div class="row g-3">{contactos}</div>
                    <div class="d-flex justify-content-between align-items-center mt-4 mb-2"><h3 class="fs-6 fw-semibold mb-0">Contactos adicionales</h3>
                        <button type="button" class="btn btn-sm btn-outline-primary" data-ficha-contacto-agregar><i class="bi bi-person-plus me-1"></i>Agregar contacto</button></div>
                    <div data-ficha-contactos>{adicionales}</div><template data-ficha-contacto-template>{plantilla_contacto}</template></section>
                {documentos}
            </div>
            <div class="card-footer d-flex flex-wrap align-items-center gap-2 ficha-acciones">
                <div class="me-auto"><label class="form-check form-switch ficha-estado">
                    <input type="checkbox" name="activo" value="1" class="form-check-input" role="switch" aria-label="Activo"{checked}{estado_editable}>
                    <span class="ficha-estado-activo" aria-hidden="true">Activo</span><span class="ficha-estado-inactivo" aria-hidden="true">Inactivo</span>
                </label></div>
                <a href="{ruta}" class="btn btn-outline-secondary" data-ajax-close>Cancelar</a>
                <button type="submit" class="btn btn-primary"><i class="bi bi-check2 me-1" aria-hidden="true"></i>Guardar {singular}</button>
            </div>
        </form></div></div>"#
    )
}

pub(in crate::modulos) fn adjunto_ficha(campo: &str, titulo: &str, icono: &str, foto_url: Option<&str>) -> String {
    let foto = campo == "foto";
    let nombre_documentos = format!("{campo}[]");
    let (clase, nombre, multiple, formatos, limite, ayuda, accion) = if foto {
        (" ficha-adjunto-foto", "foto", "", "image/jpeg,image/png,image/webp", 3_145_728,
            "JPG, PNG o WebP · máximo 3 MB", if foto_url.is_some() { "Cambiar fotografía" } else { "Seleccionar imagen" })
    } else {
        ("", nombre_documentos.as_str(), " multiple", "application/pdf,image/jpeg,image/png", 8_388_608,
            if campo == "adjuntos" { "PDF, JPG o PNG · hasta 5 archivos de 8 MB cada uno" } else { "PDF, JPG o PNG" }, "Seleccionar archivos")
    };
    let (cabecera, texto, pie, icono_accion) = if foto {
        let imagen = foto_url.map_or("hidden".into(), |url| format!(r#"src="{url}""#));
        (format!(r#"<div class="ficha-adjunto-encabezado"><strong id="{campo}-titulo">{titulo}</strong></div>
            <div class="ficha-foto" aria-hidden="true"><i class="bi {icono}"></i><img data-adjunto-vista {imagen} alt=""></div>"#),
            String::new(), format!(r#"<small id="{campo}-ayuda" class="ficha-adjunto-ayuda">{ayuda}</small>"#), "bi-camera")
    } else {
        (String::new(), format!(r#"<span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span>
           <span class="ficha-adjunto-texto"><strong id="{campo}-titulo">{titulo}</strong><small id="{campo}-ayuda">{ayuda}</small></span>"#), String::new(), "bi-upload")
    };
    format!(r#"<div class="ficha-adjunto{clase}" data-ficha-adjunto>{cabecera}<label class="ficha-adjunto-selector">
       <input id="{campo}" name="{nombre}" type="file" class="visually-hidden" accept="{formatos}"{multiple} data-adjunto-max="{limite}"
         aria-labelledby="{campo}-titulo {campo}-accion" aria-describedby="{campo}-ayuda">{texto}
       <span class="ficha-adjunto-accion" id="{campo}-accion"><i class="bi {icono_accion}" aria-hidden="true"></i> {accion}</span>
       </label>{pie}<div class="ficha-adjunto-seleccion" data-adjunto-seleccion hidden>
       <ul class="list-unstyled mb-0" data-adjunto-lista aria-live="polite"></ul>
       <button type="button" class="btn btn-sm btn-outline-secondary" data-adjunto-limpiar>Quitar selección</button></div></div>"#)
}

fn campo(
    edicion: &Edicion,
    clave: &str,
    etiqueta: &str,
    limite: usize,
    tipo: &str,
    ancho: &str,
) -> String {
    let valor = escapar(edicion.valor(clave));
    format!(
        r#"<div class="{ancho}"><label class="form-label" for="{clave}">{etiqueta}</label>
        <input class="form-control" id="{clave}" name="{clave}" maxlength="{limite}" type="{tipo}" value="{valor}"></div>"#
    )
}

fn contacto(indice: &str, valores: &serde_json::Value) -> String {
    let mut campos = String::new();
    for (clave, etiqueta, limite, tipo) in [
        ("nombre", "Nombre", 120, "text"),
        ("cargo", "Cargo", 80, "text"),
        ("email", "Correo electrónico", 254, "email"),
        ("telefono", "Teléfono", 30, "tel"),
    ] {
        let valor = escapar(valores[clave].as_str().unwrap_or(""));
        write!(campos, r#"<div class="col-md-3"><label class="form-label" for="contacto-{indice}-{clave}">{etiqueta}</label>
            <input class="form-control" id="contacto-{indice}-{clave}" name="contactos[{indice}][{clave}]" type="{tipo}" maxlength="{limite}" value="{valor}"></div>"#).unwrap();
    }
    format!(
        r#"<div class="ficha-bloque mb-2" data-ficha-contacto data-indice="{indice}"><div class="row g-2">{campos}</div>
        <button type="button" class="btn btn-sm btn-outline-danger mt-2" data-ficha-contacto-quitar aria-label="Quitar contacto"><i class="bi bi-trash3"></i></button></div>"#
    )
}

pub(in crate::modulos) fn render_ficha(cliente: &Cliente, directorio: &Directorio, estado_cuenta: bool, compras: bool) -> String {
    detalle(cliente, directorio, estado_cuenta, compras, false)
}

fn detalle(
    cliente: &Cliente,
    directorio: &Directorio,
    estado_cuenta: bool,
    compras: bool,
    tiene_foto: bool,
) -> String {
    let Directorio { singular, ruta, .. } = *directorio;
    let mut campos = String::new();
    for (etiqueta, valor) in [
        ("Nombre", Some(cliente.nombre.as_str())),
        (
            cliente.etiqueta_identificacion(),
            Some(cliente.identificacion.as_str()),
        ),
        ("Correo electrónico", cliente.correo.as_deref()),
        ("Teléfono", cliente.telefono.as_deref()),
        ("Dirección", cliente.direccion.as_deref()),
        ("Estado", Some(cliente.estado())),
    ] {
        if let Some(valor) = valor.filter(|valor| !valor.is_empty()) {
            write!(
                campos,
                r#"<dt class="col-sm-5">{etiqueta}</dt><dd class="col-sm-7 text-break">{}</dd>"#,
                escapar(valor)
            )
            .unwrap();
        }
    }
    let id = cliente.id;
    let estado_cuenta = if estado_cuenta {
        enlace_directorio(ruta, id, "estado-de-cuenta", "Estado de cuenta", "bi-wallet2", false)
    } else {
        String::new()
    };
    let compras = if compras {
        enlace_directorio(ruta, id, "compras", "Compras del proveedor", "bi-bag-check", false)
    } else {
        String::new()
    };
    let foto = if tiene_foto {
        format!(
            r#"<img class="rounded object-fit-cover" width="100" height="100" src="/clientes/{id}/foto" alt="Foto del cliente">"#
        )
    } else {
        String::new()
    };
    format!(
        r#"<div class="app-content py-3"><div class="container-fluid">
        <section class="card" data-ajax-form><h1 class="card-header fs-5">Detalle de {singular}</h1>
        <div class="card-body"><div class="d-flex gap-3 align-items-start">{foto}<div class="flex-grow-1"><dl class="row mb-0">{campos}</dl></div></div></div>
        <div class="card-footer d-flex flex-wrap justify-content-end gap-2">{estado_cuenta}{compras}<a href="{ruta}" class="btn btn-outline-secondary" data-ajax-close>Cerrar</a></div></section>
        </div></div>"#
    )
}
