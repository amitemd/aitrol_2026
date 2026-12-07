use std::fmt::Write;

use serde_json::Value;

use super::{Alcance, Catalogo, Error, Filtro, Sesion, bandera, entero};
use crate::{
    modulos::{
        clientes::presentacion::menu_contextual,
        comercial::{codificar_busqueda, paginacion_tabla},
        configuracion::persistencia::CUENTAS_PRODUCTO,
    },
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const CONTENEDOR: &str = r#"<div class="app-content py-3"><div class="container-fluid">"#;
const FIN: &str = "</div></div>";

fn texto<'a>(r: &'a Value, campo: &str) -> &'a str {
    r[campo].as_str().unwrap_or_default()
}

fn fecha(local: &str) -> String {
    let Some((anio, mes, dia)) = local
        .get(..4)
        .zip(local.get(5..7))
        .zip(local.get(8..10))
        .map(|((anio, mes), dia)| (anio, mes, dia))
    else {
        return "—".into();
    };
    format!(r#"<time datetime="{}">{dia}/{mes}/{anio}</time>"#, e(local))
}

pub(super) fn listado(
    c: Catalogo,
    sesion: &Sesion,
    filas: &[Value],
    total: u64,
    f: &Filtro<'_>,
    abrir: bool,
) -> String {
    let ruta = c.ruta;
    let alta = format!("Nueva {}", c.singular);
    let editar = sesion.cuenta.permiso(c.permiso, "actualizar");
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera">
        <div class="container-fluid d-flex flex-nowrap flex-md-wrap align-items-center justify-content-between gap-2 gap-md-3">
        <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo">
        <span class="clientes-icono" aria-hidden="true"><i class="bi {}"></i></span>
        <div><h1 class="mb-0 fs-3 fw-semibold">{}</h1><p class="mb-0 text-body-secondary">Inventarios</p></div></div>"#,
        c.icono, c.titulo
    );
    if sesion.cuenta.permiso(c.permiso, "escribir") {
        let cargar = if c.categoria() && abrir {
            r#" data-ajax-open-on-load="nueva""#
        } else {
            ""
        };
        write!(html,r#"<a href="{ruta}/crear" class="btn btn-primary listado-cabecera-alta" data-ajax-open="{alta}" aria-label="{alta}"{cargar}>
            <i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">{alta}</span></a>"#).unwrap();
    }
    html.push_str("</div>");
    if sesion.cuenta.usuario.administrador && (c.bodega() || c.categoria() || c.plantilla()) {
        let (destino, atributo, texto) = if sesion
            .cuenta
            .empresa
            .is_some_and(|e| e.configuracion_inicial_pendiente)
        {
            ("/", r#" target="_top""#, "Volver a Configuración inicial")
        } else {
            (
                "/configuraciones/importaciones",
                "",
                "Volver a Importaciones",
            )
        };
        write!(html,r#"<div class="container-fluid mt-2"><a class="btn btn-sm btn-outline-secondary" href="{destino}"{atributo}>
            <i class="bi bi-arrow-left me-1" aria-hidden="true"></i> {texto}</a></div>"#).unwrap();
    }
    let (activos, inactivos) = match f.activo {
        Some(true) => (" selected", ""),
        Some(false) => ("", " selected"),
        _ => ("", ""),
    };
    write!(html,r#"</div><div class="app-content"><div class="container-fluid"><div class="card clientes-directorio" data-ajax-list>
        <form method="get" action="{ruta}" class="row g-2 align-items-end p-3 m-0 border-bottom" data-ajax-search>
        <div class="col-12 col-md-3"><label class="form-label" for="inventario-q">Buscar</label>
        <input id="inventario-q" name="q" class="form-control" value="{}" placeholder="Código o nombre" maxlength="120"></div>
        <div class="col-12 col-sm-5 col-md-2"><label class="form-label" for="inventario-activo">Estado</label>
        <select class="form-select" id="inventario-activo" name="activo"><option value="">Todos</option>
        <option value="1"{activos}>Activos</option><option value="0"{inactivos}>Inactivos</option></select></div>
        <div class="col-auto d-flex gap-2"><button class="btn btn-outline-primary">Filtrar</button>"#,e(f.q)).unwrap();
    if !f.q.is_empty() || f.activo.is_some() {
        write!(
            html,
            r#"<a href="{ruta}" class="btn btn-outline-secondary" data-ajax-list-link>Limpiar</a>"#
        )
        .unwrap();
    }
    write!(html,r#"</div></form><div data-ajax-resultados>
        <div class="table-responsive"><table class="table table-hover align-middle mb-0">
        <caption class="visually-hidden">{} de inventario</caption><thead class="clientes-tabla-cabecera">
        <tr><th scope="col">Código</th><th scope="col">Nombre</th><th scope="col">Descripción</th><th scope="col">Estado</th>"#,c.titulo).unwrap();
    for titulo in ["Creado por", "Creado el", "Modificado por", "Modificado el"] {
        write!(html, r#"<th scope="col" class="text-nowrap">{titulo}</th>"#).unwrap();
    }
    html.push_str(r#"<th scope="col">Acciones</th></tr></thead><tbody>"#);
    if filas.is_empty() {
        let mensaje = if f.q.is_empty() && f.activo.is_none() {
            "Todavía no hay registros"
        } else {
            "No hay resultados con estos filtros"
        };
        write!(html,r#"<tr data-ajax-vacio><td colspan="9" class="text-center clientes-vacio">
            <span class="clientes-icono mx-auto mb-3" aria-hidden="true"><i class="bi {}"></i></span>
            <p class="fw-semibold mb-1">{mensaje}</p></td></tr>"#,c.icono).unwrap();
    }
    for r in filas {
        let id = entero(&r["id"]).unwrap_or_default();
        let activa = bandera(&r["activo"]).unwrap_or(false);
        let estado = if activa { "Activo" } else { "Inactivo" };
        let clase = if activa { "success" } else { "secondary" };
        let insignia = if bandera(&r["es_principal"]) == Some(true) {
            r#"<span class="badge text-bg-primary ms-1">Principal</span>"#
        } else {
            ""
        };
        let descripcion = r["descripcion"].as_str().unwrap_or("—");
        write!(
            html,
            r#"<tr><th scope="row" class="text-nowrap">{}</th><td>{}{insignia}</td>
            <td>{}</td><td><span class="badge rounded-pill text-bg-{clase}">{estado}</span></td>"#,
            e(texto(r, "codigo")),
            e(texto(r, "nombre")),
            e(descripcion)
        )
        .unwrap();
        for (autor, dia) in [
            ("creado_por", "creado_el"),
            ("modificado_por", "modificado_el"),
        ] {
            write!(
                html,
                r#"<td class="text-nowrap">{}</td><td class="text-nowrap">{}</td>"#,
                e(r[autor].as_str().unwrap_or("—")),
                fecha(texto(r, dia))
            )
            .unwrap();
        }
        write!(html,r#"<td><div class="d-inline-flex gap-1 align-items-center">
            <a href="{ruta}/{id}" class="btn btn-sm btn-outline-secondary accion-fila-icono" data-ajax-open="Ver detalle"
            title="Ver detalle" aria-label="Ver detalle"><i class="bi bi-eye" aria-hidden="true"></i></a>"#).unwrap();
        if editar {
            let (activacion, valor, estilo, icono) = if activa {
                ("Desactivar", 0, "desactivar", "off")
            } else {
                ("Activar", 1, "activar", "on")
            };
            let menu = format!(
                r#"<a class="dropdown-item d-flex gap-2 align-items-center" href="{ruta}/{id}/editar" data-ajax-open="Editar {}">
                <i class="bi bi-pencil" aria-hidden="true"></i>Editar</a><hr class="dropdown-divider my-1">
                <form method="post" action="{ruta}/{id}/estado" data-ajax-action data-ajax-urlencoded><input type="hidden" name="activo" value="{valor}">
                <button type="submit" class="dropdown-item d-flex gap-2 align-items-center accion-fila-{estilo}">
                <i class="bi bi-toggle-{icono}" aria-hidden="true"></i>{activacion}</button></form>"#,
                c.singular
            );
            html.push_str(&menu_contextual(
                &format!("inventario-{}-{id}", c.clave),
                &menu,
            ));
        }
        html.push_str("</div></td></tr>");
    }
    let param = codificar_busqueda(f.q);
    let activo = f.activo.map_or("", |a| if a { "1" } else { "0" });
    let pie = paginacion_tabla(f.pagina, total, f.cantidad, filas.len(), |p| {
        format!(
            "{ruta}?q={param}&amp;activo={activo}&amp;per_page={}&amp;page={p}",
            f.cantidad
        )
    });
    write!(
        html,
        r#"</tbody></table></div><div class="card-footer">{pie}</div></div></div>{FIN}"#
    )
    .unwrap();
    html
}

pub(super) fn formulario(
    db: &mut Conexion,
    c: Catalogo,
    a: Alcance,
    sesion: &Sesion,
    titulo: &str,
    fila: Option<&Value>,
) -> Result<String, Error> {
    let vacia = Value::Null;
    let fila = fila.unwrap_or(&vacia);
    let id = entero(&fila["id"]);
    let ruta = c.ruta;
    let url = id.map_or_else(|| ruta.into(), |id| format!("{ruta}/{id}"));
    let mut html = format!(
        r#"{CONTENEDOR}<form class="card" method="post" data-ajax-form data-ajax-urlencoded action="{url}">
        <h1 class="card-header fs-5">{titulo}</h1><div class="card-body row g-3">
        <div class="col-sm-4"><label class="form-label" for="inv-codigo">Código</label>
        <input class="form-control" name="codigo" id="inv-codigo" maxlength="60" value="{}" required autofocus></div>
        <div class="col-sm-8"><label class="form-label" for="inv-nombre">Nombre</label>
        <input class="form-control" name="nombre" id="inv-nombre" maxlength="{}" value="{}" required></div>"#,
        e(texto(fila, "codigo")),
        c.maximo,
        e(texto(fila, "nombre"))
    );
    if c.categoria() {
        html.push_str(r#"<div class="col-12"><label class="form-label" for="inv-plantilla">Plantilla contable</label>
            <select name="id_plantilla_contable" id="inv-plantilla" class="form-select"><option value="">Sin plantilla</option>"#);
        let actual = entero(&fila["id_plantilla_contable"]).unwrap_or_default();
        let plantillas: Vec<(u64, String)> = db.exec(
            "SELECT id,nombre FROM inv_plantillas_contables
            WHERE id_empresa = ? AND (activo = TRUE OR id = ?) ORDER BY nombre,id",
            (a.empresa, actual),
        )?;
        for (id, nombre) in plantillas {
            opcion(&mut html, id, &nombre, actual == id);
        }
        html.push_str(r#"</select><p class="form-text">Los productos de esta categoría usarán estas cuentas.</p></div>"#);
    }
    if c.plantilla() {
        if sesion
            .cuenta
            .permiso("inventarios.categorias.index", "actualizar")
        {
            html.push_str(r#"<div class="col-12"><label class="form-label" for="inv-categorias-plantilla">Categorías que usarán esta plantilla</label>
                <input type="hidden" name="id_categorias[]" value="">
                <select name="id_categorias[]" id="inv-categorias-plantilla" multiple class="form-select"
                    aria-describedby="inv-categorias-plantilla-ayuda">"#);
            let categorias: Vec<(u64,String,bool,Option<u64>)> = db.exec("SELECT id,nombre,activo,id_plantilla_contable FROM inv_categorias
                WHERE id_empresa = ? AND (id_plantilla_contable = ? OR (id_plantilla_contable IS NULL AND activo = TRUE)) ORDER BY nombre,id",
                (a.empresa,id.unwrap_or_default()))?;
            for (categoria, nombre, activa, plantilla) in categorias {
                opcion(
                    &mut html,
                    categoria,
                    &format!("{nombre}{}", if activa { "" } else { " (inactiva)" }),
                    id.is_some() && plantilla == id,
                );
            }
            html.push_str(r#"</select><p class="form-text mb-0" id="inv-categorias-plantilla-ayuda">Puedes elegir varias categorías. Cada producto hereda las cuentas de su categoría.</p></div>"#);
        }
        let guardadas = cuentas_guardadas(fila)?;
        let cuentas = cuentas(db, a.empresa)?;
        for (rol, etiqueta, clase) in CUENTAS_PRODUCTO {
            write!(html,r#"<div class="col-sm-6"><label class="form-label" for="inv-cuenta-{rol}">{etiqueta}</label>
                <select id="inv-cuenta-{rol}" name="cuentas[{rol}]" class="form-select">
                <option value="">Seleccionar cuenta</option>"#).unwrap();
            let actual = entero(&guardadas[rol]);
            for (id, codigo, nombre, clase_cuenta, vigente) in &cuentas {
                if clase_cuenta == clase && (*vigente || Some(*id) == actual) {
                    opcion(
                        &mut html,
                        *id,
                        &format!(
                            "{codigo} · {nombre}{}",
                            if *vigente { "" } else { " (inactiva)" }
                        ),
                        Some(*id) == actual,
                    );
                }
            }
            html.push_str("</select></div>");
        }
    }
    write!(html,r#"<div class="col-12"><label class="form-label" for="inv-descripcion">Descripción</label>
        <textarea class="form-control" name="descripcion" id="inv-descripcion" maxlength="500" rows="2">{}</textarea></div>"#,e(texto(fila,"descripcion"))).unwrap();
    if c.bodega() {
        let principal = bandera(&fila["es_principal"]) == Some(true);
        let atributo = if principal { " checked disabled" } else { "" };
        let ayuda = if principal {
            "Para reemplazarla, marca otra bodega activa como principal."
        } else {
            "La bodega principal recibe las compras de toda la empresa."
        };
        write!(html,r#"<div class="col-12"><label class="form-check">
            <input class="form-check-input" type="checkbox" name="es_principal" value="1"{atributo}>
            <span class="form-check-label">Bodega principal de la empresa</span></label><p class="form-text mb-0">{ayuda}</p></div>"#).unwrap();
    }
    let activo = if bandera(&fila["activo"]).unwrap_or(true) {
        " checked"
    } else {
        ""
    };
    write!(html,r#"</div><div class="card-footer ficha-acciones d-flex flex-wrap align-items-center gap-2">
        <label class="form-check form-switch ficha-estado"><input type="hidden" name="activo" value="0">
        <input type="checkbox" name="activo" value="1" class="form-check-input" role="switch" aria-label="Activo"{activo}>
        <span class="ficha-estado-activo" aria-hidden="true">Activo</span><span class="ficha-estado-inactivo" aria-hidden="true">Inactivo</span></label>
        <div class="ms-auto d-flex gap-2"><a href="{ruta}" class="btn btn-outline-secondary" data-ajax-close>Cancelar</a>
        <button class="btn btn-primary"><i class="bi bi-check2 me-1" aria-hidden="true"></i>Guardar</button></div></div></form>{FIN}"#).unwrap();
    Ok(html)
}

fn opcion(html: &mut String, id: u64, nombre: &str, seleccionada: bool) {
    let seleccion = if seleccionada { " selected" } else { "" };
    write!(
        html,
        r#"<option value="{id}"{seleccion}>{}</option>"#,
        e(nombre)
    )
    .unwrap();
}

type Cuenta = (u64, String, String, String, bool);

fn cuentas(db: &mut Conexion, empresa: u64) -> Result<Vec<Cuenta>, Error> {
    Ok(db.exec("SELECT id,codigo,nombre,clase,activo FROM co_cuentas WHERE id_empresa = ? AND auxiliar = TRUE ORDER BY codigo,id",(empresa,))?)
}

fn cuentas_guardadas(fila: &Value) -> Result<Value, Error> {
    if let Some(serializadas) = fila["cuentas"].as_str() {
        serde_json::from_str(serializadas).map_err(|_| Error::Base)
    } else {
        Ok(fila["cuentas"].clone())
    }
}

pub(super) fn detalle(
    db: &mut Conexion,
    a: Alcance,
    c: Catalogo,
    fila: &Value,
) -> Result<String, Error> {
    let ruta = c.ruta;
    let mut html = format!(
        r#"{CONTENEDOR}<section class="card" data-ajax-form>
        <h1 class="card-header fs-5">Detalle de inventario</h1><div class="card-body"><dl class="row mb-0 mt-3">"#
    );
    for (campo, etiqueta) in [
        ("codigo", "Código"),
        ("nombre", "Nombre"),
        ("descripcion", "Descripción"),
        ("creado_el", "Fecha de registro"),
    ] {
        if let Some(texto) = fila[campo].as_str() {
            write!(
                html,
                r#"<dt class="col-sm-5">{etiqueta}</dt><dd class="col-sm-7">{}</dd>"#,
                e(texto)
            )
            .unwrap();
        }
    }
    html.push_str("</dl>");
    if c.plantilla() {
        let id = entero(&fila["id"]).unwrap_or_default();
        let categorias: Vec<(String, bool)> = db.exec(
            "SELECT nombre,activo FROM inv_categorias
            WHERE id_empresa = ? AND id_plantilla_contable = ? ORDER BY nombre,id",
            (a.empresa, id),
        )?;
        html.push_str(r#"<h2 class="h6 mt-3">Categorías asignadas</h2>"#);
        if categorias.is_empty() {
            html.push_str(r#"<p class="text-body-secondary mb-0">Sin categorías asignadas.</p>"#);
        } else {
            html.push_str(r#"<ul class="mb-0">"#);
            for (nombre, activa) in categorias {
                write!(
                    html,
                    "<li>{}{}</li>",
                    e(&nombre),
                    if activa { "" } else { " (inactiva)" }
                )
                .unwrap();
            }
            html.push_str("</ul>");
        }
        let guardadas = cuentas_guardadas(fila)?;
        if guardadas
            .as_object()
            .is_some_and(|valores| !valores.is_empty())
        {
            let cuentas = cuentas(db, a.empresa)?;
            html.push_str(r#"<h2 class="h6 mt-3">Cuentas contables</h2><dl class="row mb-0">"#);
            for (rol, etiqueta, _) in CUENTAS_PRODUCTO {
                let Some(id) = entero(&guardadas[rol]) else {
                    continue;
                };
                let nombre = cuentas
                    .iter()
                    .find(|(cuenta, _, _, _, _)| *cuenta == id)
                    .map_or_else(
                        || format!("#{id}"),
                        |(_, codigo, nombre, _, _)| format!("{codigo} · {nombre}"),
                    );
                write!(
                    html,
                    r#"<dt class="col-sm-5">{etiqueta}</dt><dd class="col-sm-7">{}</dd>"#,
                    e(&nombre)
                )
                .unwrap();
            }
            html.push_str("</dl>");
        }
    }
    write!(html,r#"</div><div class="card-footer text-end"><a href="{ruta}" class="btn btn-outline-secondary" data-ajax-close>Cerrar</a></div></section>{FIN}"#).unwrap();
    Ok(html)
}
