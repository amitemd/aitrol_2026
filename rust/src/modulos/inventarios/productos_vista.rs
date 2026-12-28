use std::fmt::Write;

use serde_json::{Map, Value, json};

use super::{
    super::vista::{cantidad, url},
    ConsultaWeb, PERMISO, RUTA, datos, galeria,
};
use crate::{
    modulos::{
        comercial::paginacion_tabla,
        configuracion::{
            administracion::{Error, Sesion, bandera, entero},
            persistencia::CUENTAS_PRODUCTO,
        },
    },
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const FIN: &str = "</div></div>";
// El diálogo AJAX importa solo el formulario. La página que lo abre carga sus recursos.
pub(in crate::modulos) const RECURSOS_FICHA: &str = r#"<script src="/producto-galeria.js?v=20261211" defer></script><script src="/usuarios-form.js" defer></script>"#;
pub(in crate::modulos) const ABRIR_NUEVO: &str = r#"href="/inventarios/productos/crear" data-ajax-open="Nuevo producto" data-ajax-icono="bi-box-seam""#;
const STOCK_JS: &str = r#"<script src="/verificar-producto.js" defer></script>"#;

pub(super) struct Acciones {
    alta: bool,
    editar: bool,
    importar: bool,
    leer: bool,
    iva_temporal: bool,
}

impl Acciones {
    pub(super) fn de(sesion: &Sesion) -> Self {
        Self {
            alta: sesion.cuenta.permiso(PERMISO, "escribir"),
            editar: sesion.cuenta.permiso(PERMISO, "actualizar"),
            importar: sesion.cuenta.usuario.administrador,
            leer: sesion.cuenta.permiso(PERMISO, "leer"),
            iva_temporal: sesion.cuenta.permiso("empresas", "actualizar"),
        }
    }
}

fn cabecera(titulo: &str, icono: &str, volver: bool, acciones: &str) -> String {
    let regreso = if volver {
        r#"<a href="/inventarios/productos" class="btn btn-outline-secondary"><i class="bi bi-arrow-left" aria-hidden="true"></i> Productos</a>"#
    } else {
        ""
    };
    format!(
        r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex flex-wrap align-items-center justify-content-between gap-3">
        <div class="d-flex align-items-center gap-3"><span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span>
        <div><h1 class="mb-0 fs-3 fw-semibold">{}</h1><p class="mb-0 text-body-secondary">Inventarios</p></div></div>
        <div class="d-flex flex-wrap gap-2">{regreso}{acciones}</div>
        </div></div><div class="app-content py-3"><div class="container-fluid">"#,
        e(titulo)
    )
}

pub(super) fn listado(tabla: &str, q: &ConsultaWeb, permisos: &Acciones) -> String {
    let mut acciones = String::new();
    if permisos.iva_temporal {
        acciones.push_str(r#"<a href="/configuraciones/empresas/parametros#iva-temporal" class="btn btn-outline-primary" aria-label="IVA temporal" title="IVA temporal"><i class="bi bi-calendar-week" aria-hidden="true"></i><span class="d-none d-md-inline ms-1">IVA temporal</span></a>"#);
    }
    if permisos.importar {
        acciones.push_str(r#"<a href="/configuraciones/importaciones/productos" class="btn btn-outline-primary"><i class="bi bi-upload" aria-hidden="true"></i> Importar productos</a>"#);
    }
    if permisos.alta {
        write!(acciones, r#"<a {ABRIR_NUEVO} class="btn btn-primary"><i class="bi bi-plus-lg" aria-hidden="true"></i> Nuevo producto</a>"#).unwrap();
    }
    let mut html = cabecera("Productos y servicios", "bi-box-seam", false, &acciones);
    let filtro = |k: &str| q.get(k).map(String::as_str).unwrap_or("");
    let activo = match filtro("activo") {
        "1" | "true" => "1",
        "0" | "false" => "0",
        _ => "",
    };
    write!(html, r#"<div class="card clientes-directorio" data-ajax-list data-ajax-listado-productos>
        <form method="get" action="{RUTA}" class="row g-2 align-items-end p-3 m-0 border-bottom" data-ajax-search>
        <div class="col-12 col-md-3"><label class="form-label" for="inventario-q">Buscar</label>
        <input type="search" class="form-control" id="inventario-q" name="q" value="{}" maxlength="1024" data-ajax-busqueda-en-vivo placeholder="Nombre, código, QR o registro"></div>
        <div class="col-12 col-sm-5 col-md-2"><label class="form-label" for="inventario-activo">Estado</label>
        <select class="form-select" id="inventario-activo" name="activo" data-select2-nativo>{}{}{}</select></div>
        <input type="hidden" name="per_page" value="{}">
        <div class="col-12 col-sm-5 col-md-auto"><label class="form-label" for="inventario-vencimiento">Vencimiento hasta</label>
        <input class="form-control" type="date" min="1900-01-01" id="inventario-vencimiento" name="vencimiento_hasta" value="{}"></div>
        <div class="col-auto d-flex gap-2"><button class="btn btn-outline-primary">Filtrar</button>
        <a href="{RUTA}" class="btn btn-outline-secondary" data-ajax-list-link>Limpiar</a></div>
        <div class="col-auto ms-md-auto"><a href="{RUTA}/verificar" class="btn btn-outline-primary" data-verificar-producto><i class="bi bi-boxes me-1" aria-hidden="true"></i>Verificar producto</a></div></form>
        {tabla}</div>"#,
        e(filtro("q")), opcion("", "Todos", activo, ""), opcion("1", "Activos", activo, ""),
        opcion("0", "Inactivos", activo, ""), e(filtro("per_page")), e(filtro("vencimiento_hasta"))).unwrap();
    html.push_str(&dialogo_existencias());
    html.push_str(STOCK_JS);
    html.push_str(RECURSOS_FICHA);
    html.push_str(FIN);
    html
}

pub(super) fn tabla(
    filas: &[Value],
    total: u64,
    filtros: &datos::Filtros<'_>,
    q: &ConsultaWeb,
    permisos: &Acciones,
) -> String {
    let mut html = String::from(
        r#"<div data-ajax-resultados><div class="table-responsive"><table class="table table-hover align-middle mb-0">
        <caption class="visually-hidden">Productos y servicios</caption><thead class="clientes-tabla-cabecera">
        <tr><th scope="col">Código</th><th scope="col">Producto</th><th scope="col">Categoría</th><th scope="col">Unidad</th>
        <th scope="col" class="text-end">Stock sucursal</th><th scope="col" class="text-end">Stock mínimo</th>
        <th scope="col">Vencimiento</th><th scope="col">Estado</th><th scope="col" class="text-nowrap">Creado por</th>
        <th scope="col" class="text-nowrap">Creado el</th><th scope="col" class="text-nowrap">Modificado por</th>
        <th scope="col" class="text-nowrap">Modificado el</th><th scope="col">Acciones</th></tr></thead><tbody>"#,
    );
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="13" class="text-center clientes-vacio">No hay productos para esta búsqueda.</td></tr>"#);
    }
    for p in filas {
        let id = entero(&p["id"]).unwrap_or_default();
        let codigo = texto(p, "codigo");
        let nombre = texto(p, "nombre");
        let consulta = format!("{RUTA}/verificar?producto={id}");
        let etiqueta = e(&format!("{codigo} · {nombre}"));
        let barras = texto(p, "codigo_barras");
        let barras = (!barras.is_empty()).then(|| format!(r#"<small class="d-block text-body-secondary">{}</small>"#, e(barras))).unwrap_or_default();
        write!(html, r#"<tr><th scope="row" class="text-nowrap">{}</th><td>{}{barras}</td><td>{}</td><td>{}</td><td class="text-end text-nowrap">"#,
            e(codigo), e(nombre), mostrado(p, "categoria"), mostrado(p, "unidad")).unwrap();
        if p["tipo_producto"] == "producto" {
            write!(html, r#"<a href="{consulta}" class="fw-semibold" aria-label="Ver existencias totales de {}" data-verificar-producto="{id}" data-producto-etiqueta="{etiqueta}">{}</a>"#, e(nombre),
                stock(entero(&p["existencia_sucursal"]).unwrap_or_default())).unwrap();
        } else {
            html.push_str(r#"<span class="text-body-secondary">No aplica</span>"#);
        }
        let editado = if texto(p, "modificado_por").is_empty() && texto(p, "created_at") == texto(p, "updated_at") {
            "—".into()
        } else { fecha_corta(p, "updated_at") };
        write!(html, r#"</td><td class="text-end">{}</td><td class="text-nowrap">{}</td><td>{}</td>
            <td class="text-nowrap">{}</td><td class="text-nowrap">{}</td><td class="text-nowrap">{}</td><td class="text-nowrap">{editado}</td>
            <td><div class="d-inline-flex gap-1 align-items-center">
            <a href="{RUTA}/{id}" title="Ver detalle" aria-label="Ver detalle" data-ajax-open="Ver detalle" data-ajax-icono="bi-box-seam" class="btn btn-sm btn-outline-secondary accion-fila-icono"><i class="bi bi-eye" aria-hidden="true"></i></a>
            <button type="button" class="btn btn-sm btn-outline-secondary accion-fila-icono" popovertarget="acciones-producto-{id}" aria-label="Opciones" title="Opciones" data-acciones-boton><i class="bi bi-list-ul" aria-hidden="true"></i></button>
            <div id="acciones-producto-{id}" popover="auto" data-acciones-menu class="acciones-fila-menu text-start" role="group" aria-label="Acciones del registro">"#,
            stock(entero(&p["stock_minimo"]).unwrap_or_default()), fecha_corta(p, "fecha_vencimiento"), insignia(p),
            mostrado(p, "creado_por"), fecha_corta(p, "created_at"), mostrado(p, "modificado_por")).unwrap();
        if permisos.editar {
            write!(html, r#"<a href="{RUTA}/{id}/editar" data-ajax-open="Editar producto" data-ajax-icono="bi-box-seam" class="dropdown-item d-flex gap-2 align-items-center"><i class="bi bi-pencil" aria-hidden="true"></i> Editar</a>
                <hr class="dropdown-divider my-1">"#).unwrap();
        }
        write!(html, r#"<a href="{consulta}" class="dropdown-item d-flex gap-2 align-items-center" data-verificar-producto="{id}" data-producto-etiqueta="{etiqueta}"><i class="bi bi-boxes" aria-hidden="true"></i> Ver existencias totales</a>
            <a href="{RUTA}/{id}/historial" class="dropdown-item d-flex gap-2 align-items-center"><i class="bi bi-clock-history" aria-hidden="true"></i> Historial de movimientos</a>"#).unwrap();
        if permisos.editar {
            let (accion, valor, icono) = if bandera(&p["activo"]) == Some(true) { ("Desactivar", 0, "off") } else { ("Activar", 1, "on") };
            write!(html, r#"<form method="post" action="{RUTA}/{id}/estado" data-ajax-action data-ajax-urlencoded data-accion-confirmar="¿Cambiar el estado de este producto?">
                <input type="hidden" name="activo" value="{valor}"><button type="submit" class="dropdown-item d-flex gap-2 align-items-center"><i class="bi bi-toggle-{icono}" aria-hidden="true"></i> {accion}</button></form>"#).unwrap();
        }
        html.push_str("</div></div></td></tr>");
    }
    html.push_str("</tbody></table></div>");
    html.push_str(&paginacion_tabla(
        filtros.pagina,
        total,
        filtros.por_pagina,
        filas.len(),
        |pagina| {
            let consulta = ["q", "activo", "vencimiento_hasta", "per_page"]
                .iter()
                .filter_map(|clave| {
                    q.get(*clave)
                        .filter(|valor| !valor.is_empty())
                        .map(|valor| format!("&{clave}={}", url(valor)))
                })
                .collect::<String>();
            format!("{RUTA}?page={pagina}{consulta}")
        },
    ));
    html.push_str("</div>");
    html
}

fn texto<'a>(ficha: &'a Value, clave: &str) -> &'a str {
    datos::texto(&ficha[clave])
}

fn mostrado(ficha: &Value, clave: &str) -> String {
    let valor = datos::presentar_valor(&ficha[clave]);
    if valor.is_empty() {
        "—".into()
    } else {
        e(&valor)
    }
}

fn fecha_corta(ficha: &Value, clave: &str) -> String {
    let fecha = texto(ficha, clave);
    let Some((anio, mes, dia)) = fecha
        .get(..4)
        .zip(fecha.get(5..7))
        .zip(fecha.get(8..10))
        .map(|((anio, mes), dia)| (anio, mes, dia))
    else {
        return "—".into();
    };
    format!("{}/{}/{}", e(dia), e(mes), e(anio))
}

fn stock(valor: u64) -> String {
    cantidad(valor, 1_000, 3)
}

fn insignia(ficha: &Value) -> &'static str {
    if bandera(&ficha["activo"]) == Some(true) {
        r#"<span class="badge rounded-pill text-bg-success">Activo</span>"#
    } else {
        r#"<span class="badge rounded-pill text-bg-secondary">Inactivo</span>"#
    }
}

fn opcion(valor: &str, etiqueta: &str, actual: &str, atributos: &str) -> String {
    let sel = if actual == valor { " selected" } else { "" };
    format!(
        r#"<option value="{}"{sel}{atributos}>{}</option>"#,
        e(valor),
        e(etiqueta)
    )
}

fn input(html: &mut String, ficha: &Value, clave: &str, label: &str, tipo: &str, atributos: &str, columna: &str) {
    let valor = datos::presentar_valor(&ficha[clave]);
    write!(html, r#"<div class="{columna}"><label class="form-label" for="f-{clave}">{label}</label>
        <input class="form-control" id="f-{clave}" name="{clave}" type="{tipo}" value="{}"{atributos}></div>"#, e(&valor)).unwrap();
}

fn relacion(
    html: &mut String,
    db: &mut Conexion,
    empresa: u64,
    p: &Value,
    relacion: &(&str, &str, &str, &str),
) -> Result<(), Error> {
    let &(campo, texto_anterior, tabla, label) = relacion;
    let actual = entero(&p[campo]).unwrap_or_default();
    let casilla = if campo == "id_categoria" {
        "id_plantilla_contable"
    } else {
        "NULL"
    };
    let filas: Vec<(u64, String, bool, Option<u64>, String)> = db.exec(
        format!(
            "SELECT id,nombre,activo,{casilla},codigo FROM {tabla}
        WHERE id_empresa=? AND (activo=TRUE OR id=?) ORDER BY nombre,id"
        ),
        (empresa, actual),
    )?;
    let legado = texto(p, texto_anterior);
    let (columna, titulo, etiqueta, atributos) = match campo {
        "id_marca" => ("col-sm-4", label, "Sin marca", ""),
        "id_categoria" => ("col-sm-6", label, "Sin categoría", " data-producto-categoria"),
        _ => ("col-sm-6", "Unidad de medida", "Elige una unidad de medida", if legado.is_empty() || actual != 0 { " required" } else { "" }),
    };
    let elegido = if campo == "id_unidad" && p["id"].is_null() {
        filas.iter().find(|(_, _, activo, _, codigo)| *activo && codigo == "UND").map_or(actual, |fila| fila.0)
    } else { actual };
    let vacio = if actual == 0 && !legado.is_empty() { format!("{etiqueta} · {legado}") } else { etiqueta.into() };
    write!(html, r#"<div class="{columna}"><label class="form-label" for="f-{campo}">{titulo}</label><select class="form-select" id="f-{campo}" name="{campo}"{atributos}>{}"#,
        opcion("", &vacio, if elegido == 0 { "" } else { "elegido" }, "")).unwrap();
    for (id, nombre, activo, plantilla, _) in filas {
        let texto = if activo {
            nombre
        } else {
            format!("{nombre} (inactiva)")
        };
        let atributo = plantilla.map_or_else(String::new, |plantilla| format!(r#" data-plantilla="{plantilla}""#));
        html.push_str(&opcion(
            &id.to_string(),
            &texto,
            &elegido.to_string(),
            &atributo,
        ));
    }
    html.push_str("</select>");
    if campo == "id_categoria" {
        html.push_str(r#"<p class="form-text mb-0">La categoría define la plantilla contable cuando tiene una asignada.</p>"#);
    }
    html.push_str("</div>");
    Ok(())
}

fn seccion(html: &mut String, titulo: &str, cuerpo: &str) {
    write!(html, r#"<section class="border rounded p-3 mb-3"><h2 class="h6 fw-semibold mb-3">{titulo}</h2>{cuerpo}</section>"#).unwrap();
}

pub(super) fn formulario(
    db: &mut Conexion,
    empresa: u64,
    p: &Value,
    fotos: &[galeria::Foto],
    titulo: &str,
) -> Result<String, Error> {
    let id = entero(&p["id"]);
    let accion = id.map_or_else(|| RUTA.into(), |id| format!("{RUTA}/{id}"));
    let volver = id.map_or_else(|| RUTA.into(), |id| format!("{RUTA}/{id}"));
    let mut html = format!(r#"<div class="app-content py-3"><div class="container-fluid">
        <form method="post" action="{accion}" class="card" data-ajax-form data-ajax-action
        data-usuario-form data-ficha-producto data-ajax-archivos-json data-ajax-destino="{volver}">
        <h1 class="card-header fs-5">{titulo}</h1><div class="card-body">"#);
    let pestañas = [
        ("generales", "General", "bi-box-seam"),
        ("contabilidad", "Cuentas contables", "bi-journal-bookmark"),
        ("precios", "Precios y costos", "bi-tags"),
        ("imagenes", "Imágenes", "bi-images"),
        ("documentos", "Documentación", "bi-folder2-open"),
    ];
    html.push_str(r#"<div class="nav nav-pills ficha-tabs usuario-tabs" role="tablist" aria-label="Secciones de la ficha" hidden>"#);
    for (i, (panel, etiqueta, icono)) in pestañas.into_iter().enumerate() {
        let (activo, seleccionado, indice) = if i == 0 { (" active", true, 0) } else { ("", false, -1) };
        write!(html, r#"<button type="button" class="nav-link{activo}" id="producto-tab-{panel}" aria-controls="producto-{panel}"
            aria-label="{etiqueta}" title="{etiqueta}" role="tab" aria-selected="{seleccionado}" tabindex="{indice}" data-usuario-tab="{panel}">
            <i class="bi {icono}" aria-hidden="true"></i><span class="ficha-tab-etiqueta">{etiqueta}</span></button>"#).unwrap();
    }
    html.push_str("</div>");
    abrir_panel(&mut html, "generales");
    html.push_str(r#"<div class="ficha-bloque"><h2 class="h6"><i class="bi bi-upc-scan me-2" aria-hidden="true"></i>Identificación</h2><div class="row g-3">"#);
    let codigo = if id.is_some() { "readonly" } else { "required" };
    write!(html, r#"<div class="col-sm-4"><label class="form-label" for="f-codigo">Código</label>
        <input class="form-control" id="f-codigo" name="codigo" value="{}" maxlength="60" autocomplete="off" aria-describedby="producto-codigo-ayuda" {codigo}>
        <p id="producto-codigo-ayuda" class="form-text mb-0">{}</p></div>"#, e(texto(p, "codigo")),
        if id.is_some() { "Código fijo del producto." } else { "Puedes editar el código sugerido antes de guardar." }).unwrap();
    input(&mut html, p, "nombre", "Nombre", "text", " required maxlength=\"255\" autofocus", "col-sm-8");
    input(&mut html, p, "codigo_barras", "Código de barras", "text", " maxlength=\"80\"", "col-sm-4");
    relacion(&mut html, db, empresa, p, &datos::RELACIONES[1])?;
    input(&mut html, p, "modelo", "Modelo", "text", " maxlength=\"100\"", "col-sm-4");
    html.push_str(r#"</div></div><div class="ficha-bloque"><h2 class="h6"><i class="bi bi-qr-code me-2" aria-hidden="true"></i>Trazabilidad y referencias externas</h2>
        <div class="row g-3">"#);
    for &(clave, etiqueta, maximo) in &datos::TEXTOS[4..9] {
        input(&mut html, p, clave, etiqueta, "text", &format!(" maxlength=\"{maximo}\""), "col-sm-6");
    }
    input(&mut html, p, "fecha_vencimiento", "Fecha de vencimiento", "date", " min=\"1900-01-01\"", "col-sm-6");
    write!(html, r#"<div class="col-12"><label class="form-label" for="f-codigo_qr">Código QR</label>
        <textarea class="form-control" id="f-codigo_qr" name="codigo_qr" maxlength="1024" rows="2" aria-describedby="producto-qr-ayuda">{}</textarea>
        <p id="producto-qr-ayuda" class="form-text mb-0">Pega el contenido leído al escanear el QR.</p></div></div></div>"#, e(texto(p,"codigo_qr"))).unwrap();
    html.push_str(r#"<div class="ficha-bloque"><h2 class="h6"><i class="bi bi-diagram-3 me-2" aria-hidden="true"></i>Clasificación e inventario</h2>
        <div class="row g-3"><div class="col-sm-6"><label for="f-tipo_producto" class="form-label">Tipo</label>
        <select name="tipo_producto" id="f-tipo_producto" class="form-select" data-select2-nativo data-producto-tipo>"#);
    for &(valor, etiqueta) in datos::TIPOS {
        html.push_str(&opcion(valor, etiqueta, texto(p, "tipo_producto"), ""));
    }
    html.push_str("</select></div>");
    relacion(&mut html, db, empresa, p, &datos::RELACIONES[0])?;
    relacion(&mut html, db, empresa, p, &datos::RELACIONES[2])?;
    for (id, clave) in [("id_categoria", "categoria"), ("id_unidad", "unidad"), ("id_marca", "marca")] {
        if p[id].is_null() && !texto(p, clave).is_empty() {
            write!(html, r#"<input type="hidden" name="{clave}" value="{}">"#, e(texto(p, clave))).unwrap();
        }
    }
    let minimo = entero(&p["stock_minimo"]).unwrap_or_default();
    let (oculto, deshabilitado) = if p["tipo_producto"] == "producto" { ("", "") } else { (" hidden", " disabled") };
    write!(html, r#"<div class="col-sm-6" data-producto-stock{oculto}><label class="form-label" for="f-stock_minimo">Stock mínimo por bodega</label>
        <input class="form-control" id="f-stock_minimo" name="stock_minimo" type="number" min="0" max="1000000" step="0.001" value="{}.{:03}"{deshabilitado}></div></div></div></section>"#,
        minimo / 1000, minimo % 1000).unwrap();

    abrir_panel(&mut html, "contabilidad");
    let cuentas = cuentas_disponibles(db, empresa)?;
    let plantillas = plantillas_contables(db, empresa, &cuentas)?;
    write!(html, r#"<div class="ficha-bloque" data-producto-herencia data-plantillas="{}" hidden>
        <h2 class="h6"><i class="bi bi-journal-check me-2" aria-hidden="true"></i><span data-producto-plantilla></span></h2>
        <p class="text-body-secondary small">Estas cuentas se heredan de la categoría.</p><dl class="row mb-0">"#,
        e(&plantillas.to_string())).unwrap();
    for &(rol, etiqueta, _) in &CUENTAS_PRODUCTO {
        write!(html, r#"<dt class="col-sm-5">{etiqueta}</dt><dd class="col-sm-7" data-producto-cuenta="{rol}"></dd>"#).unwrap();
    }
    html.push_str(r#"</dl></div><div class="ficha-bloque" data-producto-manual>
        <h2 class="h6"><i class="bi bi-sliders me-2" aria-hidden="true"></i>Asignación manual</h2>
        <p class="text-body-secondary small">Disponible cuando la categoría carece de plantilla.</p><div class="row g-3">"#);
    for &(rol, etiqueta, clase) in &CUENTAS_PRODUCTO {
        let actual = datos::presentar_valor(&p["cuentas"][rol]);
        write!(html, r#"<div class="col-sm-6"><label class="form-label" for="f-cuenta-{rol}">{etiqueta}</label>
            <select class="form-select" id="f-cuenta-{rol}" name="cuentas[{rol}]">{}"#, opcion("", "Selecciona una cuenta", &actual, "")).unwrap();
        for (id, codigo, nombre, clase_cuenta, activa) in &cuentas {
            if clase_cuenta == clase && (*activa || id.to_string() == actual) {
                html.push_str(&opcion(&id.to_string(), &format!("{codigo} · {nombre}"), &actual, ""));
            }
        }
        html.push_str("</select></div>");
    }
    html.push_str("</div></div></section>");

    abrir_panel(&mut html, "precios");
    let actual = datos::presentar_valor(&p["iva_codigo"]);
    write!(html, r#"<div class="ficha-bloque"><h2 class="h6"><i class="bi bi-tags me-2" aria-hidden="true"></i>Precios y costos unitarios</h2><div class="row g-3">
        <div class="col-sm-6"><label for="f-iva_codigo" class="form-label">Tratamiento de IVA</label>
        <select name="iva_codigo" id="f-iva_codigo" class="form-select" data-select2-nativo>{}"#, opcion("", "Pendiente de configurar", &actual, "")).unwrap();
    for &(tarifa, etiqueta) in datos::IVA {
        html.push_str(&opcion(&tarifa.to_string(), etiqueta, &actual, ""));
    }
    html.push_str(r#"</select><p class="form-text mb-0">Tarifa habitual al facturar.</p></div>"#);
    let elegible = p["iva_turistico"].as_bool().unwrap_or(false);
    write!(html, r#"<div class="col-sm-6"><label for="f-iva_turistico" class="form-label">Elegible para IVA turístico</label>
        <select name="iva_turistico" id="f-iva_turistico" class="form-select" data-select2-nativo>
        <option value="0">No</option><option value="1" {}>Sí</option></select>
        <p class="form-text mb-0">Solo se guarda para fichas de tipo Servicio. El 8 % se aplica en las fechas programadas.</p></div>"#,
        if elegible { "selected" } else { "" }).unwrap();
    for &(clave, etiqueta, precision, maximo) in datos::PRECIOS {
        let etiqueta = if clave.starts_with("descuento_") { etiqueta.into() } else { format!("{etiqueta} (USD)") };
        let paso = if precision == 4 { "0.0001" } else { "0.01" };
        input(&mut html, p, clave, &etiqueta, "number", &format!(r#" min="0" max="{maximo}" step="{paso}""#), "col-sm-6");
    }
    html.push_str("</div></div></section>");

    abrir_panel(&mut html, "imagenes");
    let referencias = e(&galeria::referencias(fotos, id.unwrap_or_default()).to_string());
    let version = galeria::version(fotos);
    let orden = json_orden(fotos);
    let maximo = galeria::MAX_BYTES;
    write!(html, r#"<div class="ficha-bloque" data-galeria-producto data-imagenes="{referencias}">
        <h2 class="h6 d-flex align-items-center justify-content-between gap-2"><span><i class="bi bi-images me-2" aria-hidden="true"></i>Galería del producto</span>
        <span class="badge rounded-pill text-bg-secondary" data-galeria-contador>{} / 8</span></h2>
        <input name="orden_fotos" type="hidden" value="{orden}"><input name="version_fotos" type="hidden" value="{version}">
        <div class="producto-zona-carga" data-galeria-zona><span class="producto-zona-icono" aria-hidden="true"><i class="bi bi-cloud-arrow-up"></i></span>
        <span class="fw-semibold">Arrastra tus imágenes aquí</span>
        <label class="btn btn-sm btn-outline-primary position-relative"><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Seleccionar imágenes
        <input class="visually-hidden" type="file" name="imagenes[]" multiple accept="image/jpeg,image/png,image/webp" data-adjunto-max="{maximo}"></label>
        <small class="text-body-secondary">Hasta 8 imágenes JPG, PNG o WebP de 3 MB cada una.</small></div>
        <p class="form-text mb-2 mt-3">La primera imagen es la portada. Arrastra las tarjetas o usa las flechas para reordenarlas.</p>
        <p class="small mb-2" data-galeria-estado role="status" hidden></p><ol class="producto-galeria list-unstyled mb-0" data-galeria-lista></ol></div></section>"#, fotos.len()).unwrap();

    abrir_panel(&mut html, "documentos");
    write!(html, r#"<div class="ficha-bloque"><h2 class="h6"><i class="bi bi-file-earmark-text me-2" aria-hidden="true"></i>Ficha técnica</h2>
        <label class="form-label" for="f-ficha_tecnica_url">Enlace al documento (HTTPS)</label>
        <input id="f-ficha_tecnica_url" class="form-control mb-3" type="url" name="ficha_tecnica_url" maxlength="500" value="{}">
        <label class="form-label" for="f-descripcion">Descripción</label>
        <textarea id="f-descripcion" class="form-control" name="descripcion" maxlength="500" rows="3">{}</textarea></div></section>"#,
        e(texto(p, "ficha_tecnica_url")), e(texto(p, "descripcion"))).unwrap();

    let activo = if bandera(&p["activo"]) == Some(true) { " checked" } else { "" };
    write!(html, r#"</div><div class="card-footer ficha-acciones d-flex flex-wrap align-items-center gap-2">
        <label class="form-check form-switch ficha-estado"><input type="hidden" name="activo" value="0">
        <input type="checkbox" class="form-check-input" role="switch" aria-label="Activo" name="activo" value="1"{activo}>
        <span class="ficha-estado-activo" aria-hidden="true">Activo</span><span class="ficha-estado-inactivo" aria-hidden="true">Inactivo</span></label>
        <div class="ms-auto d-flex gap-2"><a href="{volver}" class="btn btn-outline-secondary" data-ajax-close>Cancelar</a>
        <button class="btn btn-primary"><i class="bi bi-check2 me-1" aria-hidden="true"></i>Guardar</button></div></div></form>{RECURSOS_FICHA}{FIN}"#).unwrap();
    Ok(html)
}

fn abrir_panel(html: &mut String, panel: &str) {
    write!(html, r#"<section id="producto-{panel}" role="tabpanel" aria-labelledby="producto-tab-{panel}" class="ficha-producto-panel" data-usuario-panel="{panel}">"#).unwrap();
}

fn plantillas_contables(db: &mut Conexion, empresa: u64, cuentas: &[Cuenta]) -> Result<Value, Error> {
    let tipo = db.sql("CHAR", "TEXT");
    let filas: Vec<(u64, String, Option<String>)> = db.exec(format!(
        "SELECT id,nombre,CAST(cuentas AS {tipo}) FROM inv_plantillas_contables WHERE id_empresa=?"
    ), (empresa,))?;
    let mut opciones = Map::new();
    for (id, nombre, contenido) in filas {
        let asignadas: Value = contenido.as_deref()
            .map(serde_json::from_str).transpose().map_err(|_| Error::Base)?.unwrap_or_default();
        let etiquetas: Map<_, _> = asignadas.as_object().into_iter().flatten().filter_map(|(rol, valor)| {
            let codigo = entero(valor)?;
            let etiqueta = cuentas.iter().find(|cuenta| cuenta.0 == codigo)
                .map_or_else(|| format!("Cuenta #{codigo}"), |(_, codigo, nombre, _, _)| format!("{codigo} · {nombre}"));
            Some((rol.clone(), json!(etiqueta)))
        }).collect();
        opciones.insert(id.to_string(), json!({"nombre":nombre,"cuentas":etiquetas}));
    }
    Ok(Value::Object(opciones))
}

fn json_orden(fotos: &[galeria::Foto]) -> String {
    e(&serde_json::json!(
        fotos
            .iter()
            .map(|f| format!("e:{}", f.id))
            .collect::<Vec<_>>()
    )
    .to_string())
}

type Cuenta = (u64, String, String, String, bool);
fn cuentas_disponibles(db: &mut Conexion, empresa: u64) -> Result<Vec<Cuenta>, Error> {
    Ok(db.exec("SELECT id,codigo,nombre,clase,activo FROM co_cuentas WHERE id_empresa=? AND auxiliar=TRUE ORDER BY codigo,id", (empresa,))?)
}

pub(super) fn detalle(
    db: &mut Conexion,
    empresa: u64,
    p: &Value,
    fotos: &[galeria::Foto],
    permisos: &Acciones,
) -> Result<String, Error> {
    let id = entero(&p["id"]).unwrap_or_default();
    let nombre = texto(p, "nombre");
    let codigo = texto(p, "codigo");
    let etiqueta = e(&format!("{codigo} · {nombre}"));
    let mut acciones = format!(
        r#"<a href="{RUTA}/{id}/historial" class="btn btn-outline-secondary">Historial</a>
        <a href="{RUTA}/verificar?producto={id}" data-verificar-producto="{id}" data-producto-etiqueta="{etiqueta}" class="btn btn-outline-primary">Verificar existencias</a>"#
    );
    if permisos.editar {
        write!(acciones, r#"<a href="{RUTA}/{id}/editar" class="btn btn-primary" data-ajax-open="Editar producto" data-ajax-icono="bi-box-seam"><i class="bi bi-pencil" aria-hidden="true"></i> Editar</a>"#).unwrap();
        let activo = bandera(&p["activo"]) == Some(true);
        let (texto, valor) = if activo {
            ("Desactivar", 0)
        } else {
            ("Activar", 1)
        };
        write!(acciones, r#"<form method="post" action="{RUTA}/{id}/estado" data-ajax-action data-ajax-urlencoded data-ajax-destino="{RUTA}/{id}" data-accion-confirmar="¿Cambiar el estado de este producto?">
            <input type="hidden" name="activo" value="{valor}"><button class="btn btn-outline-secondary">{texto}</button></form>"#).unwrap();
    }
    let mut html = cabecera(nombre, "bi-box-seam", permisos.leer, &acciones);
    let tipo = datos::TIPOS
        .iter()
        .find(|(valor, _)| p["tipo_producto"] == *valor)
        .map_or("—", |(_, etiqueta)| etiqueta);
    write!(html, r#"<section class="card clientes-directorio" data-ajax-form><div class="card-body">
        <div class="d-flex flex-wrap align-items-center gap-2 mb-3"><strong>{}</strong><span class="badge text-bg-primary">{tipo}</span>{}</div>"#, e(codigo), insignia(p)).unwrap();
    let mut detalle = String::from(r#"<dl class="row row-cols-1 row-cols-md-3 g-3 mb-0">"#);
    for (clave, etiqueta) in [
        ("categoria", "Categoría"),
        ("marca", "Marca"),
        ("unidad", "Unidad"),
        ("modelo", "Modelo"),
        ("codigo_barras", "Código de barras"),
        ("stock_minimo", "Stock mínimo"),
        ("descripcion", "Descripción"),
    ] {
        let valor = if clave == "stock_minimo" {
            stock(entero(&p[clave]).unwrap_or_default())
        } else {
            mostrado(p, clave)
        };
        dato(&mut detalle, etiqueta, &valor);
    }
    detalle.push_str("</dl>");
    seccion(&mut html, "General", &detalle);
    let mut detalle = String::from(r#"<dl class="row row-cols-1 row-cols-md-4 g-3 mb-0">"#);
    for &(clave, etiqueta, _, _) in datos::PRECIOS {
        dato(&mut detalle, etiqueta, &mostrado(p, clave));
    }
    let iva = entero(&p["iva_codigo"])
        .and_then(|id| datos::IVA.iter().find(|(clave, _)| *clave == id))
        .map_or("—", |(_, etiqueta)| etiqueta);
    dato(&mut detalle, "IVA", iva);
    detalle.push_str("</dl>");
    seccion(&mut html, "Precios y costos", &detalle);

    let mut detalle = String::from(r#"<dl class="row row-cols-1 row-cols-md-3 g-3 mb-0">"#);
    if let Some(plantilla) = p["plantilla_contable"].as_str() {
        dato(&mut detalle, "Plantilla contable", &e(plantilla));
    }
    let cuentas = cuentas_disponibles(db, empresa)?;
    for &(rol, etiqueta, _) in &CUENTAS_PRODUCTO {
        let cuenta = entero(&p["cuentas_efectivas"][rol])
            .and_then(|id| cuentas.iter().find(|fila| fila.0 == id))
            .map_or("—".to_owned(), |(_, codigo, nombre, _, _)| {
                e(&format!("{codigo} · {nombre}"))
            });
        dato(&mut detalle, etiqueta, &cuenta);
    }
    detalle.push_str("</dl>");
    seccion(&mut html, "Cuentas contables", &detalle);

    let mut detalle = String::from(r#"<dl class="row row-cols-1 row-cols-md-3 g-3 mb-0">"#);
    dato(
        &mut detalle,
        "Fecha de vencimiento",
        &mostrado(p, "fecha_vencimiento"),
    );
    for &(clave, etiqueta, _) in &datos::TEXTOS[4..] {
        dato(&mut detalle, etiqueta, &mostrado(p, clave));
    }
    if let Some(url) = p["ficha_tecnica_url"]
        .as_str()
        .filter(|s| s.starts_with("https://"))
    {
        write!(detalle, r#"<div class="col"><a href="{}" target="_blank" rel="noopener noreferrer" class="btn btn-outline-primary">Abrir ficha técnica</a></div>"#, e(url)).unwrap();
    }
    detalle.push_str("</dl>");
    seccion(&mut html, "Documentación y trazabilidad", &detalle);
    if let Some(v) = p.get("vademecum") {
        let mut detalle = String::from(r#"<dl class="row row-cols-1 row-cols-md-3 g-3 mb-0">"#);
        for (clave, etiqueta) in [
            ("generico", "Genérico"),
            ("comercial", "Nombre comercial"),
            ("composicion", "Composición"),
            ("concentracion", "Concentración"),
            ("presentacion", "Presentación"),
            ("forma", "Forma farmacéutica"),
            ("via", "Vía"),
            ("laboratorio", "Laboratorio"),
            ("atc", "ATC"),
            ("fuente", "Fuente"),
            ("referencia", "Referencia"),
        ] {
            dato(&mut detalle, etiqueta, &mostrado(v, clave));
        }
        detalle.push_str("</dl>");
        seccion(&mut html, "Vademécum", &detalle);
    }
    let mut imagenes = String::from(r#"<div class="d-flex flex-wrap gap-2">"#);
    if fotos.is_empty() {
        imagenes.push_str(r#"<p class="mb-0 text-body-secondary">Sin imágenes.</p>"#);
    }
    for (i, foto) in fotos.iter().enumerate() {
        let url = foto.url(id);
        let texto = if i == 0 {
            "Portada".into()
        } else {
            format!("Imagen {}", i + 1)
        };
        write!(imagenes, r#"<a href="{url}" target="_blank" rel="noopener" class="text-decoration-none">
            <img width="122" height="122" loading="lazy" class="rounded border object-fit-cover d-block" src="{url}" alt="{texto}">
            <span class="small">{texto}</span></a>"#).unwrap();
    }
    imagenes.push_str("</div>");
    seccion(&mut html, "Imágenes", &imagenes);
    write!(html, r#"</div><div class="card-footer text-end"><a href="{RUTA}" class="btn btn-outline-secondary" data-ajax-close>Cerrar</a></div></section>"#).unwrap();
    html.push_str(&dialogo_existencias());
    html.push_str(STOCK_JS);
    html.push_str(RECURSOS_FICHA);
    html.push_str(FIN);
    Ok(html)
}

fn dato(html: &mut String, etiqueta: &str, valor: &str) {
    write!(html, r#"<div class="col"><dt class="small text-body-secondary">{etiqueta}</dt><dd class="mb-0 text-break">{valor}</dd></div>"#).unwrap();
}

fn selector_verificar(p: Option<&Value>) -> String {
    let opcion_actual = p.map_or_else(String::new, |p| {
        let id = datos::presentar_valor(&p["id"]);
        opcion(
            &id,
            &format!("{} · {}", texto(p, "codigo"), texto(p, "nombre")),
            &id,
            "",
        )
    });
    format!(
        r#"<form method="get" action="{RUTA}/verificar" class="mb-3">
        <label class="form-label">Producto</label><div class="d-flex align-items-start gap-2">
        <div class="flex-grow-1"><select class="form-select" name="producto" aria-label="Producto" data-select2-url="{RUTA}/opciones/productos" data-select2-placeholder="Busca por código o nombre" required>
        <option value=""></option>{opcion_actual}</select></div><button type="submit" class="btn btn-primary">Consultar</button></div></form>"#
    )
}

fn dialogo_existencias() -> String {
    format!(
        r#"<dialog class="cliente-dialog cliente-dialog-redisenado" aria-labelledby="titulo-stock" data-dialogo-verificar-producto>
        <header class="d-flex align-items-center justify-content-between gap-3 cliente-dialog-cabecera">
        <h2 class="fs-5 fw-semibold mb-0" id="titulo-stock"><i class="bi bi-boxes me-2" aria-hidden="true"></i>Verificar producto</h2>
        <form method="dialog"><button class="cliente-dialog-cerrar" type="submit" aria-label="Cerrar"><i class="bi bi-x-lg" aria-hidden="true"></i></button></form></header>
        <div class="cliente-dialog-cuerpo">{}<div data-verificar-resultado aria-live="polite"></div></div></dialog>"#,
        selector_verificar(None)
    )
}

pub(super) fn verificar(p: Option<&Value>, contenido: &str) -> String {
    let mut html = cabecera("Verificar existencias", "bi-boxes", true, "");
    write!(html, r#"<div class="card clientes-directorio"><div class="card-body">{}{contenido}</div></div>{FIN}"#, selector_verificar(p)).unwrap();
    html
}

pub(super) fn existencias(
    p: Option<&Value>,
    existencias: &[datos::Existencia],
    sucursal: u64,
) -> String {
    let mut html = String::from("<div data-existencias-producto>");
    if let Some(p) = p {
        write!(html, r#"<h2 class="h6">{}</h2>"#, mostrado(p, "nombre")).unwrap();
        if p["tipo_producto"] == "producto" {
            let total = stock(
                existencias
                    .iter()
                    .map(|(_, _, cantidad)| *cantidad)
                    .fold(0, u64::saturating_add),
            );
            write!(html, r#"<p class="mb-2">Existencia total <strong>{total} {}</strong></p>
                <div class="table-responsive"><table class="table"><thead><tr><th scope="col">Sucursal</th><th scope="col" class="text-end">Existencia</th></tr></thead><tbody>"#,
                mostrado(p, "unidad")).unwrap();
            for (id, nombre, cantidad) in existencias {
                let actual = if *id == sucursal {
                    r#" <span class="badge text-bg-primary">Sucursal actual</span>"#
                } else {
                    ""
                };
                write!(
                    html,
                    r#"<tr><th scope="row">{}{actual}</th><td class="text-end">{}</td></tr>"#,
                    e(nombre),
                    stock(*cantidad)
                )
                .unwrap();
            }
            html.push_str("</tbody></table></div>");
        } else {
            html.push_str(r#"<p class="text-body-secondary">Este producto o servicio no gestiona existencias.</p>"#);
        }
    } else {
        html.push_str(r#"<p class="text-body-secondary">Selecciona un producto para consultar su disponibilidad.</p>"#);
    }
    html.push_str("</div>");
    html
}

pub(super) fn historial(
    p: &Value,
    periodo: u16,
    pagina: u64,
    movimientos: &[datos::Movimiento],
    kardex: Option<&[datos::Kardex]>,
) -> String {
    let id = entero(&p["id"]).unwrap_or_default();
    let ficha = format!(r#"<a class="btn btn-outline-primary" href="{RUTA}/{id}">Ver ficha</a>"#);
    let mut html = cabecera("Historial del producto", "bi-clock-history", true, &ficha);
    write!(
        html,
        r#"<div class="card clientes-directorio"><div class="card-body"><h2 class="h5">{}</h2>
        <p class="text-body-secondary">{} · Período {periodo}</p>"#,
        mostrado(p, "nombre"),
        mostrado(p, "codigo")
    )
    .unwrap();
    let mut tabla = String::from(
        r#"<div class="table-responsive"><table class="table table-hover"><thead><tr><th scope="col">Fecha</th><th scope="col">Documento</th>
        <th scope="col">Módulo</th><th scope="col">Estado</th><th scope="col">Cantidad</th></tr></thead><tbody>"#,
    );
    if movimientos.is_empty() {
        tabla.push_str(r#"<tr><td colspan="5">Sin documentos comerciales en esta sucursal y período.</td></tr>"#);
    }
    for (documento, modulo, tipo, numero, fecha, estado, cantidad) in movimientos.iter().take(25) {
        let es_nota = tipo == "notas-credito";
        let numero = if es_nota {
            format!(r#"<a href="/tributario/comprobantes-electronicos/notas-credito/{documento}">{}</a>"#, e(numero))
        } else { e(numero) };
        let modulo = if es_nota { format!("{} · Nota de crédito", e(modulo)) } else { e(modulo) };
        write!(
            tabla,
            "<tr><td>{}</td><td>{numero}</td><td>{modulo}</td><td>{}</td><td>{}</td></tr>",
            e(fecha),
            e(estado),
            stock(*cantidad)
        )
        .unwrap();
    }
    tabla.push_str("</tbody></table></div><div class=\"d-flex gap-2\">");
    if pagina > 1 {
        write!(tabla, r#"<a href="{RUTA}/{id}/historial?page={}" class="btn btn-sm btn-outline-secondary">Anterior</a>"#, pagina - 1).unwrap();
    }
    if movimientos.len() > 25 {
        write!(tabla, r#"<a href="{RUTA}/{id}/historial?page={}" class="btn btn-sm btn-outline-secondary">Siguiente</a>"#, pagina + 1).unwrap();
    }
    tabla.push_str("</div>");
    seccion(&mut html, "Documentos comerciales", &tabla);
    if let Some(kardex) = kardex {
        let mut tabla = String::from(
            r#"<div class="table-responsive"><table class="table table-hover"><thead><tr><th scope="col">Fecha</th><th scope="col">Bodega</th>
            <th scope="col">Tipo</th><th scope="col">Variación</th><th scope="col">Saldo</th></tr></thead><tbody>"#,
        );
        if kardex.is_empty() {
            tabla.push_str(
                r#"<tr><td colspan="5">Sin movimientos de inventario en esta sucursal.</td></tr>"#,
            );
        }
        for (_, fecha, bodega, tipo, variacion, saldo) in kardex {
            let signo = if *variacion < 0 { "−" } else { "+" };
            write!(
                tabla,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{signo}{}</td><td>{}</td></tr>",
                e(fecha),
                e(bodega),
                e(tipo),
                stock(variacion.unsigned_abs()),
                stock(*saldo)
            )
            .unwrap();
        }
        write!(tabla, r#"</tbody></table></div><a class="btn btn-sm btn-outline-secondary" href="/inventarios/kardex?id_producto={id}">Ver kardex completo</a>"#).unwrap();
        seccion(&mut html, "Últimos movimientos de kardex", &tabla);
    }
    write!(html, "</div></div>{FIN}").unwrap();
    html
}
