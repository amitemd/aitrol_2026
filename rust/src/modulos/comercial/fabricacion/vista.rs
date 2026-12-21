use std::{collections::HashMap, fmt::Write};

use crate::{modulos::panel::presentacion::cabecera_listado, vista_acceso::escapar as e};

use super::super::{vista::paginacion_tabla, xml_compra::decimal};
use super::{
    RUTA,
    capacidad::{Paso, ProgramaOrden},
    datos::{Componente, Consumo, Control, Orden, Receta},
    plan::Fila,
};

pub(super) type FilaOrden = (
    u64,
    String,
    String,
    String,
    u64,
    String,
    Option<u64>,
    Option<u64>,
);

fn monto(n: u64) -> String {
    format!("USD {}", decimal(n, 2))
}
fn cantidad(n: u64) -> String {
    decimal(n, 3)
}
fn estado(s: &str) -> &str {
    match s {
        "planificada" => "Planificada",
        "completada" => "Completada",
        "cancelada" => "Cancelada",
        "revertida" => "Revertida",
        _ => s,
    }
}
fn insignia(s: &str) -> String {
    let clase = match s {
        "completada" => "success",
        "cancelada" | "revertida" => "secondary",
        _ => "primary",
    };
    format!(
        r#"<span class="badge text-bg-{clase}">{}</span>"#,
        e(estado(s))
    )
}
fn accion(url: &str, titulo: &str, icono: &str, primaria: bool) -> String {
    format!(
        r#"<a class="btn {} listado-cabecera-accion" href="{}" title="{}" aria-label="{}"><i class="bi {icono} me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">{}</span></a>"#,
        if primaria {
            "btn-primary"
        } else {
            "btn-outline-primary"
        },
        e(url),
        e(titulo),
        e(titulo),
        e(titulo)
    )
}
fn enlace(id: u64, ruta: &str) -> String {
    format!(
        r#"<a class="btn btn-sm btn-outline-primary" href="{RUTA}/{ruta}/{id}" title="Ver detalle" aria-label="Ver detalle"><i class="bi bi-eye" aria-hidden="true"></i></a>"#
    )
}
fn contenedor() -> &'static str {
    r#"<div class="app-content"><div class="container-fluid">"#
}
fn encabezado(titulo: &str, descripcion: &str, volver: &str, etiqueta: &str) -> String {
    format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{}"><i class="bi bi-arrow-left" aria-hidden="true"></i> {}</a><h1>{}</h1><p>{}</p></div></header>"#,
        e(volver),
        e(etiqueta),
        e(titulo),
        e(descripcion)
    )
}
pub(super) fn opciones(
    campo: &str,
    leyenda: &str,
    catalogo: &str,
    seleccion: Option<(u64, &str)>,
    requerido: bool,
) -> String {
    let valor = seleccion.map_or(String::new(), |(id, nombre)| {
        format!(r#"<option value="{id}" selected>{}</option>"#, e(nombre))
    });
    format!(
        r#"<label class="w-100"><span class="form-label d-block">{}</span><select name="{campo}" class="form-select" data-select2-url="{RUTA}/opciones/{catalogo}" data-select2-min="0" data-select2-placeholder="Buscar o seleccionar" {}><option value=""></option>{valor}</select></label>"#,
        e(leyenda),
        if requerido { "required" } else { "" }
    )
}

pub(super) fn ordenes(
    filas: &[FilaOrden],
    busqueda: &str,
    filtro_estado: &str,
    pagina: u64,
    total: u64,
    abiertas: u64,
    vigentes: u64,
    escribir: bool,
) -> String {
    let mut acciones = accion(
        &format!("{RUTA}/recetas"),
        "Listas de materiales",
        "bi-diagram-3",
        false,
    );
    acciones.push_str(&accion(
        &format!("{RUTA}/mrp"),
        "Planificación MRP",
        "bi-graph-up-arrow",
        false,
    ));
    acciones.push_str(&accion(
        &format!("{RUTA}/centros"),
        "Centros de trabajo",
        "bi-gear",
        false,
    ));
    acciones.push_str(&accion(
        &format!("{RUTA}/capacidad"),
        "Capacidad",
        "bi-calendar-week",
        false,
    ));
    if escribir {
        acciones.push_str(&accion(
            &format!("{RUTA}/ordenes/crear"),
            "Nueva orden",
            "bi-plus-lg",
            true,
        ));
    }
    let mut html = cabecera_listado(
        "Fabricación y MRP",
        "Inventarios · Órdenes de producción",
        "bi-gear-wide-connected",
        &acciones,
    );
    html.push_str(contenedor());
    write!(html,r#"<div class="row g-3 mb-3"><div class="col-md-4"><div class="card h-100"><div class="card-body"><div class="small text-body-secondary">Órdenes planificadas</div><strong class="fs-4">{abiertas}</strong></div></div></div><div class="col-md-4"><div class="card h-100"><div class="card-body"><div class="small text-body-secondary">Recetas vigentes</div><strong class="fs-4">{vigentes}</strong></div></div></div><div class="col-md-4"><div class="card h-100"><div class="card-body"><div class="small text-body-secondary">Órdenes del resultado</div><strong class="fs-4">{total}</strong></div></div></div></div><section class="card clientes-directorio" data-listado-tabla><form class="row g-2 align-items-end m-0 p-3 border-bottom" method="get" action="{RUTA}"><div class="col-md-6"><label for="fab-q" class="form-label">Buscar</label><input id="fab-q" name="q" class="form-control" placeholder="Orden o producto" value="{}" maxlength="120"></div><div class="col-md-3"><label for="fab-estado" class="form-label">Estado</label><select id="fab-estado" name="estado" class="form-select"><option value="">Todos</option>"#,e(busqueda)).unwrap();
    for s in ["planificada", "completada", "cancelada", "revertida"] {
        write!(
            html,
            r#"<option value="{s}" {}>{}</option>"#,
            if s == filtro_estado { "selected" } else { "" },
            estado(s)
        )
        .unwrap();
    }
    write!(html,r#"</select></div><div class="col-auto"><button class="btn btn-outline-primary">Buscar</button></div></form><div class="small text-body-secondary px-3 py-2 border-bottom">{total} órdenes</div><div class="table-responsive clientes-tabla-scroll"><table class="table table-hover align-middle mb-0" data-listado-tabla><thead class="clientes-tabla-cabecera"><tr><th>Orden</th><th>Producto terminado</th><th>Bodega de materiales</th><th>Fecha prevista</th><th class="text-end">Plan</th><th class="text-end">Producido</th><th class="text-end">Costo</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#).unwrap();
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="9" class="text-center py-5"><i class="bi bi-gear-wide-connected fs-3 text-primary" aria-hidden="true"></i><p class="fw-semibold mt-2">Todavía no hay órdenes de fabricación</p></td></tr>"#);
    }
    for (id, nombre, bodega, fecha, plan, s, producida, costo) in filas {
        write!(html,r#"<tr><td><a href="{RUTA}/ordenes/{id}">OF-{id:06}</a></td><td>{}</td><td>{}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td>{}</td><td class="text-end">{}</td></tr>"#,e(nombre),e(bodega),e(fecha),cantidad(*plan),producida.map_or("—".into(),cantidad),costo.map_or("—".into(),monto),insignia(s),enlace(*id,"ordenes")).unwrap();
    }
    html.push_str("</tbody></table></div>");
    html.push_str(&paginacion_tabla(pagina, total, 25, filas.len(), |p| {
        format!(
            "{RUTA}?q={}&estado={filtro_estado}&page={p}",
            super::super::codificar_consulta(busqueda)
        )
    }));
    html.push_str("</section></div></div>");
    html
}

pub(super) fn recetas(
    filas: &[Receta],
    busqueda: &str,
    pagina: u64,
    total: u64,
    escribir: bool,
) -> String {
    let mut acciones = accion(RUTA, "Órdenes", "bi-list-check", false);
    if escribir {
        acciones.push_str(&accion(
            &format!("{RUTA}/recetas/crear"),
            "Nueva receta",
            "bi-plus-lg",
            true,
        ));
    }
    let mut html = cabecera_listado(
        "Listas de materiales",
        "Fabricación · Recetas y versiones",
        "bi-diagram-3",
        &acciones,
    );
    html.push_str(contenedor());
    write!(html,r#"<section class="card clientes-directorio"><form method="get" class="d-flex flex-wrap gap-2 p-3 border-bottom"><input name="q" class="form-control" style="max-width:520px" aria-label="Buscar receta" placeholder="Producto o receta" value="{}" maxlength="120"><button class="btn btn-outline-primary">Buscar</button></form><div class="small text-body-secondary px-3 py-2 border-bottom">{total} versiones</div><div class="table-responsive clientes-tabla-scroll"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Producto</th><th>Receta</th><th>Versión</th><th class="text-end">Rendimiento</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#,e(busqueda)).unwrap();
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="6" class="text-center py-5"><i class="bi bi-diagram-3 fs-3 text-primary"></i><p class="fw-semibold mt-2">Todavía no hay listas de materiales</p></td></tr>"#);
    }
    for (id, _, producto, nombre, version, rendimiento, activa) in filas {
        write!(html,r#"<tr><td>{}</td><td><a href="{RUTA}/recetas/{id}">{}</a></td><td>{version}</td><td class="text-end">{}</td><td><span class="badge text-bg-{}">{}</span></td><td class="text-end">{}</td></tr>"#,e(producto),e(nombre),cantidad(*rendimiento),if *activa{"success"}else{"secondary"},if *activa{"Vigente"}else{"Histórica"},enlace(*id,"recetas")).unwrap();
    }
    html.push_str("</tbody></table></div>");
    html.push_str(&paginacion_tabla(pagina, total, 25, filas.len(), |p| {
        format!(
            "{RUTA}/recetas?q={}&page={p}",
            super::super::codificar_consulta(busqueda)
        )
    }));
    html.push_str("</section></div></div>");
    html
}

fn fila_componente(fila: Option<&Componente>) -> String {
    let (seleccion, cant, merma) = fila
        .map_or((None, "1.000".into(), "0.00".into()), |(id, n, c, m)| {
            (Some((*id, n.as_str())), cantidad(*c), decimal(*m, 2))
        });
    format!(
        r#"<div class="row g-2 align-items-end border rounded p-3 mb-2 bg-body-tertiary" data-fabricacion-componente><div class="col-md-6">{}</div><div class="col-5 col-md-3"><label class="w-100"><span class="form-label d-block">Cantidad por receta</span><input class="form-control" name="cantidades[]" type="number" min="0.001" max="1000000" step="0.001" value="{cant}" required></label></div><div class="col-5 col-md-2"><label class="w-100"><span class="form-label d-block">Merma (%)</span><input class="form-control" name="mermas[]" type="number" min="0" max="100" step="0.01" value="{merma}" required></label></div><div class="col-2 col-md-1 text-end"><button type="button" class="btn btn-outline-danger" data-fabricacion-retirar title="Quitar componente" aria-label="Quitar componente"><i class="bi bi-trash"></i></button></div></div>"#,
        opciones(
            "materiales[]",
            "Material o subensamble",
            "productos",
            seleccion,
            true
        )
    )
}

fn fila_operacion(paso: Option<&Paso>) -> String {
    let (centro, nombre, preparacion, produccion) = paso
        .map_or((None, "", 0, 1), |(id, centro, nombre, p, d)| {
            (Some((*id, centro.as_str())), nombre.as_str(), *p, *d)
        });
    format!(
        r#"<div class="row g-2 align-items-end border rounded p-3 mb-2 bg-body-tertiary" data-fabricacion-operacion><div class="col-md-4">{}</div><div class="col-md-4"><label class="w-100"><span class="form-label d-block">Operación</span><input class="form-control" name="operaciones_nombres[]" value="{}" maxlength="120" required></label></div><div class="col-5 col-md-2"><label class="w-100"><span class="form-label d-block">Preparación (min)</span><input class="form-control" name="operaciones_preparacion[]" type="number" min="0" step="1" value="{preparacion}" required></label></div><div class="col-5 col-md-1"><label class="w-100"><span class="form-label d-block">Proceso (min)</span><input class="form-control" name="operaciones_duracion[]" type="number" min="1" step="1" value="{produccion}" required></label></div><div class="col-2 col-md-1 text-end"><button type="button" class="btn btn-outline-danger" data-fabricacion-retirar-operacion title="Quitar operación" aria-label="Quitar operación"><i class="bi bi-trash"></i></button></div></div>"#,
        opciones(
            "operaciones_centros[]",
            "Centro de trabajo",
            "centros-trabajo",
            centro,
            true
        ),
        e(nombre)
    )
}

pub(super) fn formulario_receta(
    previa: Option<&(Receta, Vec<Componente>, Vec<Paso>)>,
    clave: &str,
) -> String {
    let mut html = encabezado(
        if previa.is_some() {
            "Nueva versión de receta"
        } else {
            "Nueva lista de materiales"
        },
        "Define el rendimiento, los materiales y su merma prevista",
        &format!("{RUTA}/recetas"),
        "Listas de materiales",
    );
    let producto = previa.map(|(r, _, _)| (r.1, r.2.as_str()));
    let nombre = previa.map_or("", |(r, _, _)| r.3.as_str());
    let rendimiento = previa.map_or(1000, |(r, _, _)| r.5);
    write!(html,r#"<form method="post" action="{RUTA}/recetas" data-fabricacion-receta data-ajax-action data-ajax-urlencoded data-ajax-destino="{RUTA}/recetas" class="factura-distribucion"><input type="hidden" name="clave_operacion" value="{clave}"><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-box-seam"></i> Producto terminado y rendimiento</h2><div class="row g-3"><div class="col-md-6">{}</div><div class="col-md-6"><label class="w-100"><span class="form-label d-block">Nombre de la receta</span><input class="form-control" name="nombre" value="{}" maxlength="120" required></label></div><div class="col-md-6"><label class="w-100"><span class="form-label d-block">Cantidad producida por receta</span><input class="form-control" name="rendimiento" type="number" min="0.001" max="1000000" step="0.001" value="{}" required></label><div class="form-text">Los componentes se calculan en proporción a este rendimiento.</div></div></div></section><section class="factura-seccion factura-detalle"><div class="d-flex justify-content-between align-items-center gap-2"><h2><i class="bi bi-diagram-3"></i> Componentes</h2><button class="btn btn-sm btn-outline-primary" type="button" data-fabricacion-agregar><i class="bi bi-plus-lg"></i> Agregar material</button></div><div data-fabricacion-componentes>"#,opciones("id_producto","Producto terminado","productos",producto,true),e(nombre),cantidad(rendimiento)).unwrap();
    if let Some((_, materiales, _)) = previa {
        for m in materiales {
            html.push_str(&fila_componente(Some(m)));
        }
    } else {
        html.push_str(&fila_componente(None));
    }
    write!(html,r#"</div><template data-fabricacion-plantilla-material>{}</template></section><section class="factura-seccion"><div class="d-flex align-items-center justify-content-between gap-2"><h2><i class="bi bi-gear"></i> Operaciones de fabricación</h2><button type="button" class="btn btn-sm btn-outline-primary" data-fabricacion-agregar-operacion><i class="bi bi-plus-lg"></i> Agregar operación</button></div><p class="small text-body-secondary">Ordena las operaciones según la secuencia de trabajo. Los minutos de preparación se aplican una vez por orden y los minutos de proceso por cada rendimiento de la receta.</p><div data-fabricacion-operaciones>"#,fila_componente(None)).unwrap();
    if let Some((_, _, pasos)) = previa {
        for paso in pasos {
            html.push_str(&fila_operacion(Some(paso)));
        }
    }
    write!(html,r#"</div><template data-fabricacion-plantilla-operacion>{}</template></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-check-circle"></i> Guardar receta</h2><p class="small text-body-secondary">Al registrar una nueva versión para este producto, las órdenes ya planificadas conservan su receta y cantidades originales.</p><button class="btn btn-primary w-100" type="submit"><i class="bi bi-check2"></i> Guardar versión</button></section></aside></form></div></main>"#,fila_operacion(None)).unwrap();
    html
}

pub(super) fn receta(
    r: &Receta,
    materiales: &[Componente],
    pasos: &[Paso],
    escribir: bool,
) -> String {
    let (id, _, producto, nombre, version, rendimiento, activa) = r;
    let mut html = encabezado(
        nombre,
        &format!("{producto} · Versión {version}"),
        &format!("{RUTA}/recetas"),
        "Listas de materiales",
    );
    write!(html,r#"<div class="row g-3"><div class="col-lg-8"><section class="factura-seccion"><h2><i class="bi bi-diagram-3"></i> Componentes</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Material</th><th class="text-end">Cantidad base</th><th class="text-end">Merma (%)</th></tr></thead><tbody>"#).unwrap();
    for (_, p, c, m) in materiales {
        write!(
            html,
            "<tr><td>{}</td><td class=\"text-end\">{}</td><td class=\"text-end\">{} %</td></tr>",
            e(p),
            cantidad(*c),
            decimal(*m, 2)
        )
        .unwrap();
    }
    html.push_str(r#"</tbody></table></div></section><section class="factura-seccion mt-3"><h2><i class="bi bi-gear"></i> Operaciones de fabricación</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Secuencia</th><th>Centro</th><th>Operación</th><th class="text-end">Preparación (min)</th><th class="text-end">Proceso (min)</th></tr></thead><tbody>"#);
    if pasos.is_empty() {
        html.push_str(r#"<tr><td colspan="5" class="text-center text-body-secondary">Sin operaciones configuradas</td></tr>"#);
    }
    for (i, (_, centro, nombre, p, d)) in pasos.iter().enumerate() {
        write!(html,"<tr><td>{}</td><td>{}</td><td>{}</td><td class=\"text-end\">{p}</td><td class=\"text-end\">{d}</td></tr>",i+1,e(centro),e(nombre)).unwrap();
    }
    write!(html,r#"</tbody></table></div></section></div><aside class="col-lg-4"><section class="factura-seccion"><h2>Rendimiento</h2><p class="fs-4 fw-semibold mb-2">{}</p><p class="small text-body-secondary">{}</p>"#,cantidad(*rendimiento),if *activa{"Versión vigente"}else{"Versión histórica"}).unwrap();
    if escribir {
        if *activa {
            write!(html,r#"<a class="btn btn-primary w-100 mb-2" href="{RUTA}/ordenes/crear?receta={id}"><i class="bi bi-plus-lg"></i> Crear orden de fabricación</a>"#).unwrap();
        }
        write!(html,r#"<a class="btn btn-outline-primary w-100" href="{RUTA}/recetas/crear?origen={id}"><i class="bi bi-copy"></i> Crear nueva versión</a>"#).unwrap();
    }
    html.push_str("</section></aside></div></div></main>");
    html
}

pub(super) fn formulario_orden(
    receta: Option<&Receta>,
    bodegas: &[(u64, String)],
    cuenta: Option<&(u64, String)>,
    hoy: &str,
    prevista: &str,
    cant: u64,
    destino: Option<u64>,
    clave: &str,
) -> String {
    let mut html = encabezado(
        "Nueva orden de fabricación",
        "Planifica cantidades, bodegas y fecha prevista",
        RUTA,
        "Órdenes de producción",
    );
    let seleccion = receta.map(|r| (r.0, r.2.as_str()));
    let cuenta = cuenta.map(|(id, n)| (*id, n.as_str()));
    let selector_bodega = |campo: &str, titulo: &str, preferida: Option<u64>| {
        let mut html = format!(
            r#"<label class="w-100"><span class="form-label d-block">{titulo}</span><select class="form-select" name="{campo}" required><option value="">Seleccionar bodega</option>"#
        );
        for (i, (id, nombre)) in bodegas.iter().enumerate() {
            write!(
                html,
                r#"<option value="{id}" {}>{}</option>"#,
                if preferida.map_or(i == 0, |p| p == *id) {
                    "selected"
                } else {
                    ""
                },
                e(nombre)
            )
            .unwrap();
        }
        html.push_str("</select></label>");
        html
    };
    write!(html,r#"<form method="post" action="{RUTA}/ordenes" data-ajax-action data-ajax-urlencoded data-ajax-destino="{RUTA}" class="factura-distribucion"><input type="hidden" name="clave_operacion" value="{clave}"><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-diagram-3"></i> Receta y producción prevista</h2><div class="row g-3"><div class="col-md-6">{}</div><div class="col-md-3"><label class="w-100"><span class="form-label d-block">Cantidad planificada</span><input class="form-control" name="cantidad" type="number" step="0.001" min="0.001" max="1000000" value="{}" required></label></div><div class="col-md-3"><label class="w-100"><span class="form-label d-block">Fecha prevista</span><input type="date" class="form-control" name="fecha_prevista" value="{prevista}" min="{hoy}" required></label></div></div></section><section class="factura-seccion factura-detalle"><h2><i class="bi bi-boxes"></i> Bodegas</h2><div class="row g-3"><div class="col-md-6">{}</div><div class="col-md-6">{}</div></div></section><section class="factura-seccion"><h2><i class="bi bi-journal-text"></i> Contabilización</h2><div class="row g-3"><div class="col-md-8">{}<p class="form-text">Cuenta utilizada para transferir el costo de los materiales al producto terminado.</p></div><div class="col-12"><label class="w-100"><span class="form-label d-block">Observación</span><textarea name="observacion" class="form-control" rows="2" maxlength="500"></textarea></label></div></div></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2>Planificar orden</h2><p class="small text-body-secondary">Aitrol calculará los materiales y la merma prevista. La salida y el ingreso de inventario se contabilizarán al completar la producción aprobada por calidad.</p><button class="btn btn-primary w-100" type="submit"><i class="bi bi-check2"></i> Crear orden</button></section></aside></form></div></main>"#,opciones("id_receta","Lista de materiales vigente","recetas",seleccion,true),cantidad(cant),selector_bodega("id_bodega","Bodega de materiales",destino),selector_bodega("id_destino","Bodega de producto terminado",destino),opciones("id_cuenta_proceso","Cuenta de producción en proceso","cuentas-proceso",cuenta,true)).unwrap();
    html
}

fn duracion_real(segundos: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        segundos / 3600,
        (segundos / 60) % 60,
        segundos % 60
    )
}

fn estado_operacion(estado: &str) -> (&str, &str) {
    match estado {
        "ejecutando" => ("En ejecución", "primary"),
        "pausada" => ("Pausada", "warning"),
        "completada" => ("Completada", "success"),
        _ => ("Pendiente", "secondary"),
    }
}

fn programa_orden(o: &Orden, programa: &ProgramaOrden, actualizar: bool, clave: &str) -> String {
    let ruta = format!("{RUTA}/ordenes/{}", o.id);
    let editable = o.estado == "planificada" && actualizar;
    let mut html = String::new();
    if editable
        && programa
            .ejecucion
            .iter()
            .all(|(_, estado, _, _, _)| estado == "pendiente")
    {
        write!(html,r#"<section class="factura-seccion"><details><summary class="fw-semibold"><i class="bi bi-calendar-check me-1"></i> Reprogramar orden</summary><form class="row g-3 mt-1" method="post" action="{ruta}/reprogramar" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}"><input type="hidden" name="clave_operacion" value="{clave}"><div class="col-md-4"><label class="form-label" for="nueva-fecha">Nueva fecha prevista</label><input id="nueva-fecha" class="form-control" name="fecha_prevista" type="date" value="{}" required></div><div class="col-md-8"><label class="form-label" for="motivo-programa">Motivo</label><input id="motivo-programa" class="form-control" name="motivo" maxlength="250" required></div><div class="col-12"><button class="btn btn-outline-primary">Reprogramar capacidad</button></div></form></details></section>"#,e(&o.prevista)).unwrap();
    }
    if !programa.operaciones.is_empty() {
        html.push_str(r#"<section class="factura-seccion"><h2><i class="bi bi-calendar-week"></i> Operaciones y capacidad</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Secuencia</th><th>Operación / centro</th><th class="text-end">Minutos plan</th><th>Tramos reservados</th><th>Estado / tiempo real</th><th class="text-end">Acciones</th></tr></thead><tbody>"#);
        let mut anterior_completada = true;
        for (id, secuencia, centro, nombre, minutos) in &programa.operaciones {
            let ejecucion = programa.ejecucion.iter().find(|(op, _, _, _, _)| op == id);
            let (estado, segundos) = ejecucion
                .map_or(("pendiente", 0), |(_, estado, segundos, _, _)| {
                    (estado.as_str(), *segundos)
                });
            let (etiqueta, color) = estado_operacion(estado);
            write!(html,r#"<tr><td>{secuencia}</td><td><strong>{}</strong><div class="small text-body-secondary">{}</div></td><td class="text-end">{minutos}</td><td>"#,e(nombre),e(centro)).unwrap();
            for (_, fecha, inicio, fin) in programa.reservas.iter().filter(|(op, _, _, _)| op == id)
            {
                write!(
                    html,
                    r#"<div class="small">{} · {} – {}</div>"#,
                    e(fecha),
                    super::capacidad::hora(*inicio),
                    super::capacidad::hora(*fin)
                )
                .unwrap();
            }
            write!(html,r#"</td><td><span class="badge text-bg-{color}">{etiqueta}</span><div class="small">{}</div>"#,duracion_real(segundos)).unwrap();
            if let Some((_, _, _, inicio, fin)) = ejecucion {
                if let Some(inicio) = inicio {
                    write!(
                        html,
                        r#"<div class="small text-body-secondary">Desde {}</div>"#,
                        e(inicio)
                    )
                    .unwrap();
                }
                if let Some(fin) = fin {
                    write!(
                        html,
                        r#"<div class="small text-body-secondary">Hasta {}</div>"#,
                        e(fin)
                    )
                    .unwrap();
                }
            }
            html.push_str(r#"</td><td class="text-end"><div class="d-flex justify-content-end flex-wrap gap-1">"#);
            let acciones: &[(&str, &str, &str)] = match estado {
                "pendiente" if anterior_completada => &[("iniciar", "Iniciar", "bi-play-fill")],
                "ejecutando" => &[
                    ("pausar", "Pausar", "bi-pause-fill"),
                    ("completar", "Completar", "bi-check-lg"),
                ],
                "pausada" => &[("reanudar", "Reanudar", "bi-play-fill")],
                _ => &[],
            };
            if editable {
                for (accion, etiqueta, icono) in acciones {
                    write!(html,r#"<form method="post" action="{ruta}/operaciones/{id}/{accion}" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}"><input type="hidden" name="clave_operacion" value="{clave}"><button type="submit" class="btn btn-sm btn-outline-primary" title="{etiqueta}" aria-label="{etiqueta}"><i class="bi {icono}"></i></button></form>"#).unwrap();
                }
            }
            anterior_completada = anterior_completada && estado == "completada";
            html.push_str("</div></td></tr>");
        }
        html.push_str("</tbody></table></div></section>");
    }
    if !programa.eventos.is_empty() {
        html.push_str(r#"<section class="factura-seccion"><details><summary class="fw-semibold">Historial de ejecución</summary><div class="table-responsive mt-2"><table class="table align-middle"><thead><tr><th>Fecha</th><th>Operación</th><th>Actuación</th><th>Usuario</th><th>Tiempo registrado</th></tr></thead><tbody>"#);
        for (_, op, tipo, segundos, motivo, usuario, fecha) in &programa.eventos {
            let nombre = programa
                .operaciones
                .iter()
                .find(|(id, _, _, _, _)| id == op)
                .map_or("Operación", |(_, _, _, n, _)| n.as_str());
            let etiqueta = match tipo.as_str() {
                "iniciar" => "Inicio",
                "pausar" => "Pausa",
                "reanudar" => "Reanudación",
                "completar" => "Finalización",
                _ => tipo,
            };
            write!(html,"<tr><td>{}</td><td>{}</td><td>{}<div class=\"small text-body-secondary\">{}</div></td><td>{}</td><td>{}</td></tr>",e(fecha),e(nombre),e(etiqueta),e(motivo.as_deref().unwrap_or("")),e(usuario),duracion_real(*segundos)).unwrap();
        }
        html.push_str("</tbody></table></div></details></section>");
    }
    if !programa.cambios.is_empty() {
        html.push_str(r#"<section class="factura-seccion"><details><summary class="fw-semibold">Historial de reprogramaciones</summary>"#);
        for (id, anterior, nueva, motivo, usuario, fecha) in &programa.cambios {
            write!(html,r#"<div class="border rounded p-3 mt-2"><strong>{} → {}</strong><div>{}</div><small class="text-body-secondary">{} · {}</small>"#,e(anterior),e(nueva),e(motivo),e(usuario),e(fecha)).unwrap();
            for (_, op, fecha, inicio, fin) in programa
                .tramos_historicos
                .iter()
                .filter(|(c, _, _, _, _)| c == id)
            {
                let nombre = programa
                    .operaciones
                    .iter()
                    .find(|(id, _, _, _, _)| id == op)
                    .map_or("Operación", |(_, _, _, n, _)| n.as_str());
                write!(
                    html,
                    r#"<div class="small text-body-secondary">{} · {} · {} – {}</div>"#,
                    e(nombre),
                    e(fecha),
                    super::capacidad::hora(*inicio),
                    super::capacidad::hora(*fin)
                )
                .unwrap();
            }
            html.push_str("</div>");
        }
        html.push_str("</details></section>");
    }
    html
}

pub(super) fn orden(
    o: &Orden,
    lineas: &[Consumo],
    controles: &[Control],
    programa: &ProgramaOrden,
    parcial: &super::parcial::Resumen,
    stock: &[(u64, u64)],
    origen: &str,
    destino: &str,
    cuenta: &str,
    actualizar: bool,
    contabilizar: bool,
    clave: &str,
) -> String {
    let id = o.id;
    let ruta = format!("{RUTA}/ordenes/{id}");
    let mut html = encabezado(
        &format!("Orden de fabricación OF-{id:06}"),
        &o.nombre,
        RUTA,
        "Órdenes de producción",
    );
    let planificada = o.estado == "planificada";
    let disponible: HashMap<_, _> = stock.iter().copied().collect();
    write!(html,r#"<div class="row g-3"><div class="col-xl-8"><section class="factura-seccion"><h2><i class="bi bi-info-circle"></i> Información de producción</h2><div class="row g-3"><div class="col-sm-4"><div class="small text-body-secondary">Estado</div>{}</div><div class="col-sm-4"><div class="small text-body-secondary">Fecha prevista</div>{}</div><div class="col-sm-4"><div class="small text-body-secondary">Receta</div><a href="{RUTA}/recetas/{}">Ver lista de materiales</a></div><div class="col-sm-6"><div class="small text-body-secondary">Bodega de materiales</div>{}</div><div class="col-sm-6"><div class="small text-body-secondary">Bodega de producto terminado</div>{}</div><div class="col-sm-6"><div class="small text-body-secondary">Cuenta de producción en proceso</div>{}</div>"#,insignia(&o.estado),e(&o.prevista),o.receta,e(origen),e(destino),e(cuenta)).unwrap();
    if let Some(observacion) = &o.observacion {
        write!(html,r#"<div class="col-12"><div class="small text-body-secondary">Observación</div>{}</div>"#,e(observacion)).unwrap();
    }
    html.push_str("</div></section>");
    write!(html,r#"<section class="factura-seccion factura-detalle"><h2><i class="bi bi-box-seam"></i> Materiales de la orden</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Material</th><th class="text-end">Plan neto</th><th class="text-end">Merma prevista</th><th class="text-end">Existencia</th><th class="text-end">Consumo real</th><th class="text-end">Merma real</th><th class="text-end">Costo de salida</th></tr></thead><tbody>"#).unwrap();
    for (_, p, n, plan, merma, real, merma_real, costo, operacion, _, _) in lineas {
        let existencia = disponible.get(p).copied().unwrap_or(0);
        let clase = if planificada && existencia < plan + merma {
            "text-danger fw-semibold"
        } else {
            ""
        };
        let movimiento = operacion.map_or_else(|| costo.map_or("—".into(), monto), |id| {
            format!(
                r#"<a href="/inventarios/movimientos/{id}">{}</a>"#,
                monto(costo.unwrap_or(0))
            )
        });
        write!(html,r#"<tr><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end {clase}">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{movimiento}</td></tr>"#,e(n),cantidad(*plan),cantidad(*merma),cantidad(existencia),real.map_or("—".into(),cantidad),merma_real.map_or("—".into(),cantidad)).unwrap();
    }
    html.push_str("</tbody></table></div></section>");
    html.push_str(&programa_orden(o, programa, actualizar, clave));
    html.push_str(r#"<section class="factura-seccion"><h2><i class="bi bi-shield-check"></i> Control de calidad</h2>"#);
    if controles.is_empty() {
        html.push_str(
            r#"<p class="text-body-secondary">Todavía no hay inspecciones registradas.</p>"#,
        );
    }
    for (_, resultado, aceptada, nota, usuario, fecha) in controles {
        write!(html,r#"<div class="border rounded p-3 mb-2"><div class="d-flex justify-content-between"><strong>{}</strong><span class="badge text-bg-{}">{} unidades aceptadas</span></div><small class="text-body-secondary">{} · {}</small><p class="mb-0 mt-1">{}</p></div>"#,if resultado=="aprobada"{"Aprobada"}else{"Rechazada"},if resultado=="aprobada"{"success"}else{"danger"},cantidad(*aceptada),e(usuario),e(fecha),e(nota)).unwrap();
    }
    if planificada && actualizar {
        write!(html,r#"<form method="post" action="{ruta}/calidad" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}" class="row g-3 pt-2"><input type="hidden" name="clave_operacion" value="{clave}"><div class="col-md-6"><label class="w-100"><span class="form-label d-block">Resultado de inspección</span><select name="resultado" class="form-select" required><option value="aprobada">Aprobada</option><option value="rechazada">Rechazada</option></select></label></div><div class="col-md-6"><label class="w-100"><span class="form-label d-block">Cantidad aceptada acumulada</span><input type="number" name="cantidad_aceptada" class="form-control" min="0" max="{}" step="0.001" value="{}" required></label><p class="form-text">Indica cero cuando se rechaza el resultado.</p></div><div class="col-12"><label class="w-100"><span class="form-label d-block">Observaciones de la inspección</span><textarea name="observacion" class="form-control" rows="2" required maxlength="500"></textarea></label></div><div class="col-12"><button class="btn btn-outline-primary" type="submit">Registrar inspección</button></div></form>"#,cantidad(o.cantidad),cantidad(o.cantidad)).unwrap();
    }
    html.push_str("</section>");
    html.push_str(&super::parcial::vista::seccion(o, lineas, programa, parcial, contabilizar, clave));
    if parcial.lotes.is_empty()
        && planificada
        && contabilizar
        && programa
            .ejecucion
            .iter()
            .all(|(_, estado, _, _, _)| estado == "completada")
        && controles.first().is_some_and(|c| c.1 == "aprobada")
    {
        write!(html,r#"<section class="factura-seccion"><h2><i class="bi bi-check2-circle"></i> Confirmar producción</h2><p class="small text-body-secondary">Registra el consumo efectivo y la merma de cada material. La merma extraordinaria se contabiliza como gasto. Se ingresarán {} unidades aceptadas.</p><form method="post" action="{ruta}/completar" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}"><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Material</th><th>Consumo neto</th><th>Merma real</th></tr></thead><tbody>"#,cantidad(controles[0].2)).unwrap();
        for (id, _, nombre, plan, merma, _, _, _, _, _, _) in lineas {
            write!(html,r#"<tr><td>{}</td><td><input class="form-control" aria-label="Consumo de {}" type="number" name="cantidad_real[{id}]" min="0.001" step="0.001" max="1000000" value="{}" required></td><td><input class="form-control" aria-label="Merma de {}" type="number" name="merma_real[{id}]" min="0" step="0.001" max="1000000" value="{}" required></td></tr>"#,e(nombre),e(nombre),cantidad(*plan),e(nombre),cantidad(*merma)).unwrap();
        }
        write!(html,r#"</tbody></table></div><div class="mb-3">{}<div class="form-text">Selecciona la cuenta de gasto si existen mermas superiores a las previstas en la receta.</div></div><button class="btn btn-primary" type="submit"><i class="bi bi-check-circle"></i> Contabilizar producción</button></form></section>"#,opciones("id_cuenta_merma","Cuenta de gasto por merma extraordinaria","cuentas-merma",None,false)).unwrap();
    }
    html.push_str("</div><aside class=\"col-xl-4\"><section class=\"factura-seccion factura-resumen\"><h2>Resumen de fabricación</h2><dl class=\"factura-totales\">");
    write!(html,r#"<div><dt>Cantidad planificada</dt><dd>{}</dd></div><div><dt>Cantidad producida</dt><dd>{}</dd></div><div><dt>Costo de producción</dt><dd>{}</dd></div><div><dt>Merma extraordinaria</dt><dd>{}</dd></div><div class="factura-total"><dt>Costo unitario</dt><dd>{}</dd></div>"#,cantidad(o.cantidad),o.producida.map_or("—".into(),cantidad),o.costo.map_or("—".into(),monto),o.costo_merma.map_or("—".into(),monto),o.unitario.map_or("—".into(),|c|format!("USD {}",decimal(c,4)))).unwrap();
    if let Some(fecha) = &o.cierre {
        write!(
            html,
            "<div><dt>Fecha de cierre</dt><dd>{}</dd></div>",
            e(fecha)
        )
        .unwrap();
    }
    html.push_str("</dl>");
    if let Some(asiento) = o.asiento {
        write!(html,r#"<a class="btn btn-outline-primary w-100 mb-2" href="/contabilidad/asientos/{asiento}"><i class="bi bi-journal-text"></i> Ver asiento contable</a>"#).unwrap();
    }
    if let Some(entrada) = o.entrada {
        write!(html,r#"<a class="btn btn-outline-primary w-100 mb-2" href="/inventarios/movimientos/{entrada}"><i class="bi bi-box-arrow-in-down"></i> Ver ingreso de producción</a>"#).unwrap();
    }
    if let Some(reversa) = o.reversa {
        write!(html,r#"<a class="btn btn-outline-secondary w-100 mb-2" href="/contabilidad/asientos/{reversa}">Ver asiento de reversión</a>"#).unwrap();
    }
    if let Some(motivo) = &o.motivo {
        write!(
            html,
            r#"<p class="small text-body-secondary">{}</p>"#,
            e(motivo)
        )
        .unwrap();
    }
    if planificada && actualizar || o.estado == "completada" && contabilizar {
        let (accion, titulo, ayuda) = if planificada {
            (
                "cancelar",
                "Cancelar orden",
                "Libera los materiales de la planificación.",
            )
        } else {
            (
                "revertir",
                "Revertir producción",
                "Para corregir una producción registrada por error. Se revertirán el asiento y los movimientos de inventario si su valoración y existencias lo permiten.",
            )
        };
        write!(html,r#"<details class="border rounded p-2 mt-3"><summary>{titulo}</summary><p class="small text-body-secondary mt-2">{ayuda}</p><form method="post" action="{ruta}/{accion}" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}"><label class="w-100"><span class="form-label d-block">Motivo</span><textarea class="form-control" name="motivo" rows="2" maxlength="250" required></textarea></label><button type="submit" class="btn btn-outline-danger w-100 mt-2">{titulo}</button></form></details>"#).unwrap();
    }
    html.push_str("</section></aside></div></div></main>");
    html
}

pub(super) fn mrp(filas: &[Fila], hoy: &str, hasta: &str, escribir: bool, comprar: bool) -> String {
    let mut html = cabecera_listado(
        "Planificación de materiales",
        "Fabricación · Plan multinivel por fecha y bodega",
        "bi-graph-up-arrow",
        &accion(RUTA, "Órdenes", "bi-list-check", false),
    );
    html.push_str(contenedor());
    let fabricar = filas
        .iter()
        .filter(|f| f.propuesta > 0 && f.receta.is_some() && f.activo)
        .count();
    let adquirir = filas
        .iter()
        .filter(|f| f.propuesta > 0 && f.receta.is_none() && f.activo)
        .count();
    let revisar = filas
        .iter()
        .filter(|f| f.propuesta > 0 && !f.activo)
        .count();
    write!(html,r#"<div class="row g-3 mb-3"><div class="col-6 col-lg-3"><div class="card"><div class="card-body"><div class="small text-body-secondary">Necesidades por fecha</div><strong class="fs-4">{}</strong></div></div></div><div class="col-6 col-lg-3"><div class="card"><div class="card-body"><div class="small text-body-secondary">Fabricar</div><strong class="fs-4 text-primary">{fabricar}</strong></div></div></div><div class="col-6 col-lg-3"><div class="card"><div class="card-body"><div class="small text-body-secondary">Comprar</div><strong class="fs-4 text-warning-emphasis">{adquirir}</strong></div></div></div><div class="col-6 col-lg-3"><div class="card"><div class="card-body"><div class="small text-body-secondary">Revisar</div><strong class="fs-4 text-danger-emphasis">{revisar}</strong></div></div></div></div><section class="card clientes-directorio"><form method="get" class="d-flex align-items-end flex-wrap gap-2 p-3 border-bottom"><div><label for="mrp-hasta" class="form-label">Planificar hasta</label><input id="mrp-hasta" class="form-control" type="date" name="hasta" value="{}" required></div><button class="btn btn-outline-primary">Actualizar plan</button></form><p class="small text-body-secondary px-3 py-2 mb-0">Existencia física al {}. Las compras confirmadas y la producción programada cubren necesidades de su fecha o posteriores. Se consideran las cantidades pendientes de recepción. Las propuestas consumen materiales de sus recetas vigentes e incluyen merma. Confirma capacidad y plazos de compra antes de convertirlas en órdenes.</p><div class="table-responsive clientes-tabla-scroll"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Fecha necesaria</th><th>Material</th><th>Bodega</th><th class="text-end">Órdenes vigentes</th><th class="text-end">Subensambles</th><th class="text-end">Disponible anterior</th><th class="text-end">Producción prevista</th><th class="text-end">Compras previstas</th><th class="text-end">Propuesta</th><th class="text-end">Saldo proyectado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#,filas.len(),e(hasta),e(hoy)).unwrap();
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="11" class="text-center py-5"><i class="bi bi-graph-up-arrow fs-3 text-primary"></i><p class="fw-semibold mt-2">Todavía no hay necesidades de materiales</p></td></tr>"#);
    }
    for f in filas {
        let propuesta = cantidad(f.propuesta.min(1_000_000_000));
        let fecha = e(&f.fecha);
        let bodega = f.bodega;
        let accion = match (f.propuesta > 0, f.activo, f.receta) {
            (true, true, Some(r)) if escribir => format!(
                r#"<a href="{RUTA}/ordenes/crear?receta={r}&amp;cantidad={propuesta}&amp;destino={bodega}&amp;fecha={fecha}" class="btn btn-sm btn-outline-primary" title="Planificar subensamble" aria-label="Planificar subensamble"><i class="bi bi-gear"></i></a>"#
            ),
            (true, true, None) if comprar => format!(
                r#"<a href="/compras/ordenes-compra/crear?producto={}&amp;cantidad={propuesta}&amp;bodega={bodega}&amp;necesaria={fecha}" class="btn btn-sm btn-outline-primary" title="Planificar compra" aria-label="Planificar compra"><i class="bi bi-cart-plus"></i></a>"#,
                f.producto
            ),
            (true, false, _) => {
                r#"<span class="badge text-bg-warning">Revisar vigencia</span>"#.into()
            }
            _ => String::new(),
        };
        let clase = if f.propuesta > 0 {
            "text-danger fw-semibold"
        } else {
            "text-success"
        };
        let vencida = if f.fecha.as_str() < hoy
            && (f.directa > 0 || f.dependiente > 0 || f.prevista > 0 || f.compras > 0)
        {
            r#" <span class="badge text-bg-warning">Vencida</span>"#
        } else {
            ""
        };
        write!(html,r#"<tr><td>{fecha}{vencida}</td><td>{} · {}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end {clase}">{}</td><td class="text-end">{}</td><td class="text-end">{accion}</td></tr>"#,e(&f.codigo),e(&f.nombre),e(&f.ubicacion),cantidad(f.directa),cantidad(f.dependiente),cantidad(f.disponible),cantidad(f.prevista),cantidad(f.compras),cantidad(f.propuesta),cantidad(f.saldo)).unwrap();
    }
    html.push_str("</tbody></table></div></section></div></div>");
    html
}
