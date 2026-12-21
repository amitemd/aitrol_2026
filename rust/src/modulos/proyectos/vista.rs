use super::{
    RUTA,
    datos::{Documento, Evento, Listado, Presupuesto, Proyecto, Recurso, Resumen, Tarea, Tiempo},
};
use crate::{
    modulos::{
        comercial::{codificar_consulta, vista::paginacion_tabla},
        panel::presentacion::cabecera_listado,
    },
    vista_acceso::escapar as e,
};
use std::fmt::Write;

fn decimal(n: u64) -> String {
    format!("{}.{:02}", n / 100, n % 100)
}
fn monto(n: u64) -> String {
    format!("USD {}", decimal(n))
}
fn dinero(n: i64) -> String {
    format!(
        "{}USD {}",
        if n < 0 { "−" } else { "" },
        decimal(n.unsigned_abs())
    )
}
fn duracion(n: u64) -> String {
    format!("{} h {:02} min", n / 60, n % 60)
}
fn estado(s: &str) -> &str {
    match s {
        "borrador" => "Borrador",
        "activo" => "Activo",
        "cerrado" => "Cerrado",
        "cancelado" | "cancelada" => "Cancelado",
        "pendiente" => "Pendiente",
        "en_curso" => "En curso",
        "completada" => "Completada",
        "aprobado" => "Aprobado",
        "rechazado" => "Rechazado",
        "descartado" => "Descartado",
        "sustituido" => "Sustituido",
        "anulado" => "Anulado",
        _ => s,
    }
}
fn insignia(s: &str) -> String {
    let clase = match s {
        "activo" | "completada" | "aprobado" => "success",
        "pendiente" | "borrador" => "secondary",
        "en_curso" => "primary",
        "rechazado" | "anulado" | "cancelado" | "cancelada" => "danger",
        _ => "secondary",
    };
    format!(
        r#"<span class="badge text-bg-{clase}">{}</span>"#,
        e(estado(s))
    )
}

fn encabezado(titulo: &str, sub: &str) -> String {
    format!(
        r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}"><i class="bi bi-arrow-left"></i> Lista de proyectos</a><h1>{}</h1><p>{}</p></div></header>"#,
        e(titulo),
        e(sub)
    )
}
fn entrada(campo: &str, titulo: &str, tipo: &str, valor: &str, extras: &str) -> String {
    format!(
        r#"<label class="form-label w-100">{}<input class="form-control mt-1" name="{campo}" type="{tipo}" value="{}" {extras}></label>"#,
        e(titulo),
        e(valor)
    )
}
fn remoto(
    campo: &str,
    titulo: &str,
    catalogo: &str,
    seleccion: Option<(u64, &str)>,
    requerido: bool,
) -> String {
    let actual = seleccion.map_or(String::new(), |(id, nombre)| {
        format!(r#"<option value="{id}" selected>{}</option>"#, e(nombre))
    });
    format!(
        r#"<label class="w-100"><span class="form-label d-block">{}</span><select class="form-select" name="{campo}" data-select2-url="{RUTA}/opciones/{catalogo}" data-select2-min="0" data-select2-placeholder="Buscar o seleccionar" {}><option value=""></option>{actual}</select></label>"#,
        e(titulo),
        if requerido { "required" } else { "" }
    )
}
fn seleccion(
    campo: &str,
    titulo: &str,
    opciones: &[(u64, String)],
    actual: Option<u64>,
    requerido: bool,
) -> String {
    let mut html = format!(
        r#"<label class="w-100"><span class="form-label d-block">{}</span><select class="form-select" name="{campo}" {}><option value="">Seleccionar</option>"#,
        e(titulo),
        if requerido { "required" } else { "" }
    );
    for (id, nombre) in opciones {
        write!(
            html,
            r#"<option value="{id}" {}>{}</option>"#,
            if Some(*id) == actual { "selected" } else { "" },
            e(nombre)
        )
        .unwrap();
    }
    html.push_str("</select></label>");
    html
}
fn formulario_accion(ruta: &str, destino: &str, clave: Option<&str>) -> String {
    let hidden = clave.map_or(String::new(), |c| {
        format!(
            r#"<input type="hidden" name="clave_operacion" value="{}">"#,
            e(c)
        )
    });
    format!(
        r#"<form class="row g-3 mt-1" method="post" action="{ruta}" data-ajax-action data-ajax-urlencoded data-ajax-destino="{destino}">{hidden}"#
    )
}

pub(super) fn listado(
    filas: &[Listado],
    total: u64,
    pagina: u64,
    buscar: &str,
    filtro: &str,
    escribir: bool,
) -> String {
    let accion = if escribir {
        format!(
            r#"<a href="{RUTA}/crear" class="btn btn-primary listado-cabecera-accion" title="Nuevo proyecto" aria-label="Nuevo proyecto"><i class="bi bi-plus-lg" aria-hidden="true"></i><span class="d-none d-md-inline ms-1">Nuevo proyecto</span></a>"#
        )
    } else {
        String::new()
    };
    let mut html = cabecera_listado(
        "Proyectos y rentabilidad",
        "Gestión de proyectos",
        "bi-kanban",
        &accion,
    );
    write!(html,r#"<div class="app-content"><div class="container-fluid"><section class="card clientes-directorio" data-listado-tabla><form class="row g-2 align-items-end m-0 p-3 border-bottom" method="get" action="{RUTA}"><div class="col-md-6"><label class="form-label" for="proyecto-q">Buscar</label><div class="input-group"><span class="input-group-text"><i class="bi bi-search"></i></span><input id="proyecto-q" class="form-control" name="q" value="{}" placeholder="Código o nombre" maxlength="120"></div></div><div class="col-md-3"><label class="form-label" for="proyecto-estado">Estado</label><select name="estado" id="proyecto-estado" class="form-select"><option value="">Todos</option>"#,e(buscar)).unwrap();
    for s in ["borrador", "activo", "cerrado", "cancelado"] {
        write!(
            html,
            r#"<option value="{s}" {}>{}</option>"#,
            if s == filtro { "selected" } else { "" },
            estado(s)
        )
        .unwrap();
    }
    write!(html,r#"</select></div><div class="col-auto"><button class="btn btn-outline-primary">Buscar</button></div></form><div class="small text-body-secondary px-3 py-2 border-bottom">{total} proyectos</div><div class="table-responsive clientes-tabla-scroll"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr><th>Código</th><th>Proyecto</th><th>Responsable</th><th>Inicio</th><th>Fin</th><th>Avance</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#).unwrap();
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="8" class="text-center py-5"><i class="bi bi-kanban fs-3 text-primary"></i><p class="fw-semibold mt-2">Todavía no hay proyectos</p><p class="text-body-secondary">Crea un proyecto para organizar tareas, recursos y presupuesto.</p></td></tr>"#);
    }
    for (id, codigo, nombre, inicio, fin, s, responsable, tareas, completadas) in filas {
        let progreso = if *tareas == 0 {
            0
        } else {
            completadas * 100 / tareas
        };
        write!(html,r#"<tr><td><a href="{RUTA}/{id}">{}</a></td><td class="fw-semibold">{}</td><td>{}</td><td>{}</td><td>{}</td><td style="min-width:110px"><div class="small">{completadas}/{tareas} actividades</div><div class="progress" style="height:5px" role="progressbar" aria-label="Avance" aria-valuenow="{progreso}" aria-valuemin="0" aria-valuemax="100"><div class="progress-bar" style="width:{progreso}%"></div></div></td><td>{}</td><td class="text-end"><a href="{RUTA}/{id}" class="btn btn-sm btn-outline-primary" aria-label="Ver proyecto" title="Ver proyecto"><i class="bi bi-eye"></i></a></td></tr>"#,e(codigo),e(nombre),e(responsable.as_deref().unwrap_or("—")),e(inicio),e(fin.as_deref().unwrap_or("—")),insignia(s)).unwrap();
    }
    html.push_str("</tbody></table></div>");
    html.push_str(&paginacion_tabla(pagina, total, 50, filas.len(), |p| {
        format!(
            "{RUTA}?q={}&estado={filtro}&page={p}",
            codificar_consulta(buscar)
        )
    }));
    html.push_str("</section></div></div>");
    html
}

fn campos_proyecto(
    p: Option<&Proyecto>,
    hoy: &str,
    cliente: Option<&str>,
    responsable: Option<&str>,
) -> String {
    let mut html = String::new();
    if p.is_none() {
        write!(html,r#"<div class="col-md-4">{}<div class="form-text">Automático si se deja vacío.</div></div>"#,entrada("codigo","Código","text","","maxlength=30")).unwrap();
    }
    write!(html,r#"<div class="col-md-{}">{}</div><div class="col-md-6">{}</div><div class="col-md-6">{}</div><div class="col-md-6">{}</div><div class="col-md-6">{}</div><div class="col-12"><label class="w-100"><span class="form-label">Descripción</span><textarea class="form-control" name="descripcion" maxlength="500" rows="3">{}</textarea></label></div>"#,if p.is_none(){8}else{12},entrada("nombre","Nombre del proyecto","text",p.map_or("",|p|p.nombre.as_str()),"maxlength=160 required"),remoto("id_cliente","Cliente (opcional)","clientes",p.and_then(|p|p.cliente.zip(cliente)),false),remoto("id_responsable","Responsable","responsables",p.and_then(|p|p.responsable.zip(responsable)),false),entrada("inicio","Fecha de inicio","date",p.map_or(hoy,|p|&p.inicio),"required"),entrada("fin","Fecha prevista de cierre","date",p.and_then(|p|p.fin.as_deref()).unwrap_or(""),""),e(p.and_then(|p|p.descripcion.as_deref()).unwrap_or(""))).unwrap();
    if p.is_none() {
        write!(html,r#"<div class="col-12">{}<div class="form-text">Se creará un centro de costo para el proyecto si lo dejas vacío.</div></div>"#,remoto("id_centro_costo","Centro de costo contable","centros-costos",None,false)).unwrap();
    }
    html
}

pub(super) fn formulario(hoy: &str, clave: &str) -> String {
    let mut html = encabezado("Nuevo proyecto", "Información general y centro de costo");
    write!(html,r#"<form class="factura-distribucion" method="post" action="{RUTA}" data-ajax-action data-ajax-urlencoded data-ajax-destino="{RUTA}"><input type="hidden" name="clave_operacion" value="{clave}"><div class="factura-cuerpo"><section class="factura-seccion"><h2><i class="bi bi-kanban"></i> Datos del proyecto</h2><div class="row g-3">{}</div></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2>Crear proyecto</h2><p class="small text-body-secondary">Podrás agregar tareas, colaboradores, presupuesto y horas después de crear el expediente.</p><button type="submit" class="btn btn-primary w-100"><i class="bi bi-check2-circle"></i> Registrar proyecto</button></section></aside></form></div></main>"#,campos_proyecto(None,hoy,None,None)).unwrap();
    html
}

pub(super) struct Detalle<'a> {
    pub p: &'a Proyecto,
    pub r: &'a Resumen,
    pub tareas: &'a [Tarea],
    pub recursos: &'a [Recurso],
    pub presupuestos: &'a [Presupuesto],
    pub tiempos: &'a [Tiempo],
    pub documentos: &'a [Documento],
    pub eventos: &'a [Evento],
    pub cliente: Option<&'a str>,
    pub responsable: Option<&'a str>,
    pub centro: &'a str,
    pub hoy: &'a str,
    pub escribir: bool,
    pub actualizar: bool,
    pub pendientes: &'a [super::facturacion::Pendiente],
    pub facturas_horas: &'a [super::facturacion::Facturacion],
    pub costos: &'a [super::costos::Costo],
    pub tarifas: &'a std::collections::BTreeMap<u64, u64>,
    pub puede_facturar: bool,
    pub puede_liberar: bool,
    pub puede_costos: bool,
    pub puede_revertir_costos: bool,
    pub materiales: &'a [super::materiales::Material],
    pub bodegas: &'a [(u64, String)],
    pub puede_materiales: bool,
    pub puede_revertir_materiales: bool,
}

fn iniciar_tab(html: &mut String, id: &str, activo: bool) {
    write!(html,r#"<div class="tab-pane fade {}" id="proyecto-{id}" role="tabpanel" aria-labelledby="tab-{id}">"#,if activo{"show active"}else{""}).unwrap();
}
fn terminar_tab(html: &mut String) {
    html.push_str("</div>");
}

pub(super) fn detalle(d: Detalle<'_>, clave: &str) -> String {
    let p = d.p;
    let r = d.r;
    let ruta = format!("{RUTA}/{}", p.id);
    let mut html = encabezado(
        &format!("{} · {}", p.codigo, p.nombre),
        "Proyectos y rentabilidad",
    );
    html.push_str(r#"<div class="row g-3 mb-3">"#);
    for (titulo, valor, clase) in [
        ("Ingresos contabilizados", dinero(r.ingresos), ""),
        ("Costos contabilizados", dinero(r.costos), ""),
        (
            "Rentabilidad realizada",
            dinero(r.utilidad),
            if r.utilidad < 0 {
                "text-danger"
            } else {
                "text-success"
            },
        ),
        (
            "Compromisos de compras",
            monto(r.compromiso),
            "text-primary",
        ),
    ] {
        write!(html,r#"<div class="col-6 col-xl-3"><div class="card h-100"><div class="card-body"><small class="text-body-secondary">{titulo}</small><div class="fs-5 fw-semibold {clase}">{valor}</div></div></div></div>"#).unwrap();
    }
    html.push_str(r#"</div><div class="row g-3"><div class="col-xl-9"><section class="factura-seccion"><ul class="nav nav-pills flex-wrap gap-1 mb-3" role="tablist">"#);
    for (id, titulo, icono) in [
        ("general", "General", "bi-card-list"),
        ("equipo", "Equipo", "bi-people"),
        ("tareas", "Tareas", "bi-list-check"),
        ("presupuestos", "Presupuesto", "bi-calculator"),
        ("tiempos", "Horas", "bi-clock"),
        ("costos", "Costos reales", "bi-journal-text"),
        ("materiales", "Materiales", "bi-box-seam"),
        ("facturacion", "Facturación", "bi-receipt"),
        ("documentos", "Documentos", "bi-folder"),
        ("historial", "Historial", "bi-clock-history"),
    ] {
        write!(html,r##"<li class="nav-item" role="presentation"><button class="nav-link {}" id="tab-{id}" data-bs-toggle="tab" data-bs-target="#proyecto-{id}" type="button" role="tab" aria-controls="proyecto-{id}" aria-selected="{}"><i class="bi {icono} me-1"></i>{titulo}</button></li>"##,if id=="general"{"active"}else{""},id=="general").unwrap();
    }
    html.push_str(r#"</ul><div class="tab-content">"#);
    let editable = matches!(p.estado.as_str(), "borrador" | "activo");
    iniciar_tab(&mut html, "general", true);
    write!(html,r#"<div class="d-flex align-items-center justify-content-between mb-3"><h2>Información del proyecto</h2>{}</div><dl class="row g-2"><dt class="col-sm-4">Cliente</dt><dd class="col-sm-8">{}</dd><dt class="col-sm-4">Responsable</dt><dd class="col-sm-8">{}</dd><dt class="col-sm-4">Centro de costo</dt><dd class="col-sm-8"><a href="/contabilidad/centros-costos/{}">{}</a></dd><dt class="col-sm-4">Plazo</dt><dd class="col-sm-8">{} a {}</dd></dl><p>{}</p>"#,insignia(&p.estado),e(d.cliente.unwrap_or("Sin cliente")),e(d.responsable.unwrap_or("Sin asignar")),p.centro,e(d.centro),e(&p.inicio),e(p.fin.as_deref().unwrap_or("Sin fecha final")),e(p.descripcion.as_deref().unwrap_or(""))).unwrap();
    if d.actualizar && editable {
        write!(html,r#"<details class="border rounded p-3 mb-3"><summary class="fw-semibold"><i class="bi bi-pencil-square me-1"></i> Editar información</summary>{}{}<div class="col-12"><button class="btn btn-primary">Guardar cambios</button></div></form></details>"#,formulario_accion(&ruta,&ruta,None),campos_proyecto(Some(p),d.hoy,d.cliente,d.responsable)).unwrap();
    }
    if d.actualizar && p.estado != "cancelado" {
        write!(html,r#"<details class="border rounded p-3"><summary class="fw-semibold">Cambiar estado del proyecto</summary>{}<div class="col-md-4"><label class="form-label">Estado</label><select name="estado" class="form-select" required><option value="">Seleccionar</option>"#,formulario_accion(&format!("{ruta}/estado"),&ruta,None)).unwrap();
        for (s, etiqueta) in match p.estado.as_str() {
            "borrador" => vec![("activo", "Activar"), ("cancelado", "Cancelar")],
            "activo" => vec![("cerrado", "Cerrar"), ("cancelado", "Cancelar")],
            "cerrado" => vec![("activo", "Reabrir")],
            _ => vec![],
        } {
            write!(html, r#"<option value="{s}">{etiqueta}</option>"#).unwrap();
        }
        html.push_str(r#"</select></div><div class="col-md-8"><label class="form-label">Motivo</label><input class="form-control" name="motivo" required maxlength="250"></div><div class="col-12"><button class="btn btn-outline-primary">Confirmar cambio</button></div></form></details>"#);
    }
    terminar_tab(&mut html);
    iniciar_tab(&mut html, "equipo", false);
    html.push_str(&equipo(&d, &ruta, editable));
    terminar_tab(&mut html);
    iniciar_tab(&mut html, "tareas", false);
    html.push_str(&actividades(&d, &ruta, editable, clave));
    terminar_tab(&mut html);
    iniciar_tab(&mut html, "presupuestos", false);
    html.push_str(&presupuestos(&d, &ruta, editable, clave));
    terminar_tab(&mut html);
    iniciar_tab(&mut html, "tiempos", false);
    html.push_str(&horas(&d, &ruta, clave));
    terminar_tab(&mut html);
    iniciar_tab(&mut html, "costos", false);
    html.push_str(&costos(&d, &ruta, clave));
    terminar_tab(&mut html);
    iniciar_tab(&mut html, "materiales", false);
    html.push_str(&materiales(&d, &ruta, clave));
    terminar_tab(&mut html);
    iniciar_tab(&mut html, "facturacion", false);
    html.push_str(&facturacion(&d, &ruta, clave));
    terminar_tab(&mut html);
    iniciar_tab(&mut html, "documentos", false);
    html.push_str(&documentos(&d));
    terminar_tab(&mut html);
    iniciar_tab(&mut html, "historial", false);
    html.push_str(&historial(&d));
    terminar_tab(&mut html);
    write!(html,r#"</div></section></div><aside class="col-xl-3"><section class="factura-seccion factura-resumen"><h2>Seguimiento financiero</h2><dl class="factura-totales"><div><dt>Ingresos presupuestados</dt><dd>{}</dd></div><div><dt>Costos presupuestados</dt><dd>{}</dd></div><div><dt>Horas aprobadas</dt><dd>{}</dd></div><div><dt>Costo estimado de horas</dt><dd>{}</dd></div><div><dt>Horas facturables valoradas</dt><dd>{}</dd></div><div><dt>Órdenes pendientes</dt><dd>{}</dd></div><div class="factura-total"><dt>Rentabilidad contabilizada</dt><dd>{}</dd></div></dl><p class="small text-body-secondary">Los costos estimados de horas se muestran como seguimiento. La rentabilidad se calcula con los asientos del centro de costo.</p><a class="btn btn-outline-primary w-100" href="/contabilidad/reportes/resultados-centros-costos?id_centro_costo={}&desde={}&hasta={}"><i class="bi bi-journal-text"></i> Ver informe de resultados</a></section></aside></div></div></main>"#,monto(r.presupuesto_ingresos),monto(r.presupuesto_costos),duracion(r.horas),monto(r.costo_estimado),monto(r.facturable),r.ordenes_pendientes,dinero(r.utilidad),p.centro,e(&p.inicio),e(d.hoy)).unwrap();
    html
}

fn campos_recurso(r: Option<&Recurso>) -> String {
    let empleado = if let Some(r) = r {
        format!(
            r#"<label class="w-100"><span class="form-label d-block">Empleado</span><input class="form-control" value="{}" readonly><input type="hidden" name="id_empleado" value="{}"></label>"#,
            e(&r.2),
            r.1
        )
    } else {
        remoto("id_empleado", "Empleado", "empleados", None, true)
    };
    format!(
        r#"<div class="col-md-6">{}</div><div class="col-md-3">{}</div><div class="col-md-3">{}</div><div class="col-md-6">{}</div><div class="col-md-6"><label class="form-label">Vigencia</label><select class="form-select" name="activo"><option value="1" {}>Activo</option><option value="0" {}>Inactivo</option></select></div>"#,
        empleado,
        entrada(
            "costo_hora",
            "Costo por hora (USD)",
            "number",
            &decimal(r.map_or(0, |r| r.3)),
            "step=0.01 min=0 required"
        ),
        entrada(
            "tarifa_hora",
            "Tarifa facturable (USD)",
            "number",
            &decimal(r.map_or(0, |r| r.4)),
            "step=0.01 min=0 required"
        ),
        entrada(
            "minutos_dia",
            "Capacidad diaria (minutos)",
            "number",
            &r.map_or(480, |r| r.5).to_string(),
            "min=1 max=1440 required"
        ),
        if r.is_none_or(|r| r.6) {
            "selected"
        } else {
            ""
        },
        if r.is_some_and(|r| !r.6) {
            "selected"
        } else {
            ""
        }
    )
}

fn equipo(d: &Detalle<'_>, ruta: &str, editable: bool) -> String {
    let mut h = String::from(r#"<h2><i class="bi bi-people"></i> Equipo del proyecto</h2>"#);
    if editable && d.actualizar {
        write!(h,r#"<details class="border rounded p-3 mb-3"><summary class="fw-semibold"><i class="bi bi-person-plus"></i> Asignar colaborador</summary>{}{}<div class="col-12"><button class="btn btn-primary">Guardar recurso</button></div></form></details>"#,formulario_accion(&format!("{ruta}/recursos"),ruta,None),campos_recurso(None)).unwrap();
    }
    h.push_str(r#"<div class="table-responsive"><table class="table align-middle"><thead><tr><th>Empleado</th><th class="text-end">Costo/hora</th><th class="text-end">Tarifa/hora</th><th>Capacidad diaria</th><th>Estado</th><th>Acciones</th></tr></thead><tbody>"#);
    if d.recursos.is_empty() {
        h.push_str(r#"<tr><td colspan="6" class="text-body-secondary text-center py-4">Todavía no hay colaboradores asignados.</td></tr>"#);
    }
    for r in d.recursos {
        write!(h,r#"<tr><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td>{}</td><td>{}</td><td>"#,e(&r.2),monto(r.3),monto(r.4),duracion(r.5),insignia(if r.6{"activo"}else{"cancelado"})).unwrap();
        if editable && d.actualizar {
            write!(h,r#"<details><summary class="btn btn-sm btn-outline-primary" title="Editar recurso"><i class="bi bi-pencil"></i></summary><div class="p-2" style="min-width:260px">{}{}<div class="col-12"><button class="btn btn-sm btn-primary">Guardar</button></div></form></div></details>"#,formulario_accion(&format!("{ruta}/recursos"),ruta,None),campos_recurso(Some(r))).unwrap();
        }
        h.push_str("</td></tr>");
    }
    h.push_str("</tbody></table></div>");
    h
}

fn campos_tarea(d: &Detalle<'_>, t: Option<&Tarea>) -> String {
    let recursos: Vec<_> = d
        .recursos
        .iter()
        .filter(|r| r.6 || t.is_some_and(|t| t.8 == Some(r.0)))
        .map(|r| (r.0, r.2.clone()))
        .collect();
    let previas: Vec<_> = d
        .tareas
        .iter()
        .filter(|x| x.7 != "cancelada" && t.is_none_or(|t| t.0 != x.0))
        .map(|x| (x.0, x.1.clone()))
        .collect();
    format!(
        r#"<div class="col-12">{}</div><div class="col-md-6">{}</div><div class="col-md-6">{}</div><div class="col-md-6">{}</div><div class="col-md-6">{}</div><div class="col-md-6">{}</div><div class="col-12"><label class="form-label w-100">Descripción<textarea class="form-control" name="descripcion" maxlength="500" rows="2">{}</textarea></label></div>"#,
        entrada(
            "nombre",
            "Nombre de la tarea",
            "text",
            t.map_or("", |t| t.1.as_str()),
            "required maxlength=160"
        ),
        seleccion(
            "id_recurso",
            "Responsable asignado",
            &recursos,
            t.and_then(|t| t.8),
            false
        ),
        seleccion(
            "id_predecesora",
            "Tarea previa",
            &previas,
            t.and_then(|t| t.10),
            false
        ),
        entrada(
            "inicio",
            "Inicio previsto",
            "date",
            t.map_or(d.p.inicio.as_str(), |t| t.3.as_str()),
            "required"
        ),
        entrada(
            "fin",
            "Fecha límite",
            "date",
            t.map_or(d.p.fin.as_deref().unwrap_or(d.hoy), |t| t.4.as_str()),
            "required"
        ),
        entrada(
            "minutos_previstos",
            "Esfuerzo previsto (minutos)",
            "number",
            &t.map_or(0, |t| t.5).to_string(),
            "min=0 max=10000000 required"
        ),
        e(t.and_then(|t| t.2.as_deref()).unwrap_or(""))
    )
}

fn actividades(d: &Detalle<'_>, ruta: &str, editable: bool, clave: &str) -> String {
    let mut h = String::from(r#"<h2><i class="bi bi-list-check"></i> Tareas y entregables</h2>"#);
    if editable && d.escribir {
        write!(h,r#"<details class="border rounded p-3 mb-3"><summary class="fw-semibold"><i class="bi bi-plus-lg"></i> Nueva tarea</summary>{}{}<div class="col-12"><button class="btn btn-primary">Registrar tarea</button></div></form></details>"#,formulario_accion(&format!("{ruta}/tareas"),ruta,Some(clave)),campos_tarea(d,None)).unwrap();
    }
    if d.tareas.is_empty() {
        h.push_str(r#"<p class="text-center text-body-secondary py-4">Todavía no hay tareas registradas.</p>"#);
    }
    for t in d.tareas {
        write!(h,r#"<article class="border rounded p-3 mb-2"><div class="d-flex align-items-center justify-content-between gap-2"><strong>{}</strong>{}</div><div class="row g-2 mt-2"><div class="col-sm-6"><small class="text-body-secondary">Responsable</small><div>{}</div></div><div class="col-sm-6"><small class="text-body-secondary">Plazo</small><div>{} a {}</div></div><div class="col-sm-6"><small class="text-body-secondary">Esfuerzo previsto</small><div>{}</div></div><div class="col-sm-6"><small class="text-body-secondary">Avance · {} %</small><div class="progress mt-1" style="height:8px" role="progressbar" aria-label="Avance" aria-valuenow="{}" aria-valuemin="0" aria-valuemax="100"><div class="progress-bar" style="width:{}%"></div></div></div></div><p class="mt-2 mb-1">{}</p>"#,e(&t.1),insignia(&t.7),e(t.9.as_deref().unwrap_or("Sin asignar")),e(&t.3),e(&t.4),duracion(t.5),t.6,t.6,t.6,e(t.2.as_deref().unwrap_or(""))).unwrap();
        if let Some(anterior) = t.10 {
            if let Some(previa) = d.tareas.iter().find(|x| x.0 == anterior) {
                write!(
                    h,
                    r#"<p class="small text-body-secondary">Depende de: {}</p>"#,
                    e(&previa.1)
                )
                .unwrap();
            }
        }
        if editable && d.actualizar && matches!(t.7.as_str(), "pendiente" | "en_curso") {
            let url = format!("{ruta}/tareas/{}", t.0);
            write!(h,r#"<details class="border rounded p-2 mt-2"><summary class="fw-semibold small">Editar tarea</summary>{}{}<div class="col-12"><button class="btn btn-sm btn-primary">Guardar tarea</button></div></form></details>"#,formulario_accion(&url,ruta,None),campos_tarea(d,Some(t))).unwrap();
            write!(h,r#"<details class="border rounded p-2 mt-2"><summary class="fw-semibold small">Actualizar estado y avance</summary>{}<div class="col-md-4"><label class="form-label">Estado</label><select name="estado" class="form-select" required><option value="en_curso" {}>En curso</option><option value="completada">Completada</option><option value="cancelada">Cancelada</option></select></div><div class="col-md-4">{}</div><div class="col-md-4">{}</div><div class="col-12"><button class="btn btn-sm btn-outline-primary">Confirmar avance</button></div></form></details>"#,formulario_accion(&format!("{url}/estado"),ruta,None),if t.7=="en_curso"{"selected"}else{""},entrada("avance","Avance (%)","number",&t.6.to_string(),"min=0 max=100 required"),entrada("motivo","Motivo","text","","required maxlength=250")).unwrap();
        }
        h.push_str("</article>");
    }
    h
}

fn presupuestos(d: &Detalle<'_>, ruta: &str, editable: bool, clave: &str) -> String {
    let mut h =
        String::from(r#"<h2><i class="bi bi-calculator"></i> Presupuesto por versiones</h2>"#);
    if editable && d.escribir && !d.presupuestos.iter().any(|p| p.7 == "borrador") {
        write!(h,r#"<details class="border rounded p-3 mb-3"><summary class="fw-semibold"><i class="bi bi-plus-lg"></i> Nueva versión</summary>{}"#,formulario_accion(&format!("{ruta}/presupuestos"),ruta,Some(clave))).unwrap();
        let anterior = d.presupuestos.iter().find(|p| p.7 == "aprobado");
        for (campo, titulo, valor) in [
            (
                "ingresos",
                "Ingresos previstos",
                anterior.map_or(0, |p| p.2),
            ),
            ("materiales", "Materiales", anterior.map_or(0, |p| p.3)),
            ("mano_obra", "Mano de obra", anterior.map_or(0, |p| p.4)),
            ("servicios", "Servicios", anterior.map_or(0, |p| p.5)),
            ("otros", "Otros costos", anterior.map_or(0, |p| p.6)),
        ] {
            write!(
                h,
                r#"<div class="col-md-4">{}</div>"#,
                entrada(
                    campo,
                    &format!("{titulo} (USD)"),
                    "number",
                    &decimal(valor),
                    "min=0 step=0.01 required"
                )
            )
            .unwrap();
        }
        h.push_str(r#"<div class="col-12"><label class="form-label w-100">Observación<textarea class="form-control" name="observacion" maxlength="500" rows="2"></textarea></label></div><div class="col-12"><button class="btn btn-primary">Registrar versión</button></div></form></details>"#);
    }
    if d.presupuestos.is_empty() {
        h.push_str(r#"<p class="text-center text-body-secondary py-4">Todavía no se ha registrado un presupuesto.</p>"#);
    }
    for (id, version, ingresos, materiales, mano_obra, servicios, otros, s, nota, aprobado) in
        d.presupuestos
    {
        let costos = materiales + mano_obra + servicios + otros;
        write!(h,r#"<article class="border rounded p-3 mb-2"><div class="d-flex justify-content-between"><strong>Versión {version}</strong>{}</div><div class="row g-2 mt-2"><div class="col-sm-4"><small>Ingresos previstos</small><div class="fw-semibold">{}</div></div><div class="col-sm-4"><small>Costos previstos</small><div class="fw-semibold">{}</div></div><div class="col-sm-4"><small>Margen previsto</small><div class="fw-semibold">{}</div></div></div><dl class="row small mt-3 mb-2"><dt class="col-8">Materiales</dt><dd class="col-4 text-end">{}</dd><dt class="col-8">Mano de obra</dt><dd class="col-4 text-end">{}</dd><dt class="col-8">Servicios</dt><dd class="col-4 text-end">{}</dd><dt class="col-8">Otros costos</dt><dd class="col-4 text-end">{}</dd></dl><div class="small text-body-secondary">{}</div><p class="mb-0">{}</p>"#,insignia(s),monto(*ingresos),monto(costos),dinero(*ingresos as i64-costos as i64),monto(*materiales),monto(*mano_obra),monto(*servicios),monto(*otros),e(aprobado.as_deref().unwrap_or("")),e(nota.as_deref().unwrap_or(""))).unwrap();
        if editable && d.actualizar && s == "borrador" {
            write!(h,r#"{}<div class="col-md-4"><label class="form-label">Decisión</label><select name="accion" class="form-select" required><option value="aprobar">Aprobar versión</option><option value="descartar">Descartar</option></select></div><div class="col-md-8">{}</div><div class="col-12"><button class="btn btn-outline-primary">Confirmar</button></div></form>"#,formulario_accion(&format!("{ruta}/presupuestos/{id}"),ruta,None),entrada("motivo","Motivo","text","","required maxlength=250")).unwrap();
        }
        h.push_str("</article>");
    }
    h
}

fn horas(d: &Detalle<'_>, ruta: &str, clave: &str) -> String {
    let mut h = String::from(r#"<h2><i class="bi bi-clock"></i> Registro de horas</h2>"#);
    if d.p.estado == "activo" && d.escribir {
        let tareas: Vec<_> = d
            .tareas
            .iter()
            .filter(|t| matches!(t.7.as_str(), "en_curso" | "completada"))
            .map(|t| (t.0, t.1.clone()))
            .collect();
        let recursos: Vec<_> = d
            .recursos
            .iter()
            .filter(|r| r.6)
            .map(|r| (r.0, r.2.clone()))
            .collect();
        write!(h,r#"<details class="border rounded p-3 mb-3"><summary class="fw-semibold"><i class="bi bi-plus-lg"></i> Registrar tiempo</summary>{}<div class="col-md-6">{}</div><div class="col-md-6">{}</div><div class="col-md-4">{}</div><div class="col-md-4">{}</div><div class="col-md-4 d-flex align-items-end"><label class="form-check mb-3"><input type="checkbox" name="facturable" class="form-check-input" value="1"> Facturable</label></div><div class="col-12"><label class="form-label w-100">Trabajo realizado<textarea class="form-control" name="descripcion" required maxlength="500" rows="2"></textarea></label></div><div class="col-12"><button class="btn btn-primary" {}>Registrar tiempo</button></div></form></details>"#,formulario_accion(&format!("{ruta}/tiempos"),ruta,Some(clave)),seleccion("id_tarea","Tarea",&tareas,None,true),seleccion("id_recurso","Colaborador",&recursos,None,true),entrada("fecha","Fecha","date",d.hoy,"required"),entrada("minutos","Minutos trabajados","number","60","min=1 max=1440 required"),if tareas.is_empty()||recursos.is_empty(){"disabled"}else{""}).unwrap();
    }
    h.push_str(r#"<div class="table-responsive"><table class="table align-middle"><thead><tr><th>Fecha</th><th>Tarea / empleado</th><th>Duración</th><th class="text-end">Costo estimado</th><th class="text-end">Facturable</th><th>Estado</th><th>Acciones</th></tr></thead><tbody>"#);
    if d.tiempos.is_empty() {
        h.push_str(r#"<tr><td colspan="7" class="text-center py-4 text-body-secondary">Todavía no hay horas registradas.</td></tr>"#);
    }
    for (id, _, tarea, _, empleado, fecha, min, costo, tarifa, s, _, _) in d.tiempos {
        write!(h,r#"<tr><td>{}</td><td><strong>{}</strong><div class="small text-body-secondary">{}</div></td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td>{}</td><td>"#,e(fecha),e(tarea),e(empleado),duracion(*min),monto(*costo),monto(*tarifa),insignia(s)).unwrap();
        if d.actualizar && d.p.estado == "activo" && matches!(s.as_str(), "pendiente" | "aprobado")
        {
            write!(h,r#"<details><summary class="btn btn-sm btn-outline-primary" title="Revisar tiempo"><i class="bi bi-check2"></i></summary><div style="min-width:190px">{}<div class="col-12"><label class="form-label">Decisión</label><select class="form-select" name="accion">"#,formulario_accion(&format!("{ruta}/tiempos/{id}"),ruta,None)).unwrap();
            if s == "pendiente" {
                h.push_str(r#"<option value="aprobar">Aprobar</option><option value="rechazar">Rechazar</option>"#);
            }
            write!(h,r#"<option value="anular">Anular</option></select></div><div class="col-12">{}</div><div class="col-12"><button class="btn btn-sm btn-outline-primary">Confirmar</button></div></form></div></details>"#,entrada("motivo","Motivo","text","","required maxlength=250")).unwrap();
        }
        h.push_str("</td></tr>");
    }
    h.push_str("</tbody></table></div>");
    h
}

fn documentos(d: &Detalle<'_>) -> String {
    let mut h = String::from(
        r#"<h2><i class="bi bi-folder"></i> Documentos comerciales</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Documento</th><th>Fecha</th><th>Módulo</th><th class="text-end">Subtotal</th><th class="text-end">Total</th><th>Estado</th></tr></thead><tbody>"#,
    );
    if d.documentos.is_empty() {
        h.push_str(r#"<tr><td colspan="6" class="text-center py-4 text-body-secondary">Todavía no hay documentos vinculados.</td></tr>"#);
    }
    for (id, modulo, tipo, numero, fecha, subtotal, total, anulado) in d.documentos {
        write!(h,r#"<tr><td><a href="/{}/{}/{id}">{}</a><div class="small text-body-secondary">{}</div></td><td>{}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td>{}</td></tr>"#,e(modulo),e(tipo),e(numero),e(tipo),e(fecha),e(modulo),monto(*subtotal),monto(*total),insignia(if *anulado{"anulado"}else{"activo"})).unwrap();
    }
    h.push_str("</tbody></table></div>");
    h
}

fn historial(d: &Detalle<'_>) -> String {
    let mut h = String::from(
        r#"<h2><i class="bi bi-clock-history"></i> Historial del proyecto</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Fecha</th><th>Registro</th><th>Acción</th><th>Usuario</th><th>Motivo</th></tr></thead><tbody>"#,
    );
    for (entidad, id, accion, motivo, usuario, fecha) in d.eventos {
        write!(
            h,
            r#"<tr><td>{}</td><td>{} #{id}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            e(fecha),
            e(entidad),
            e(accion),
            e(usuario),
            e(motivo.as_deref().unwrap_or("—"))
        )
        .unwrap();
    }
    h.push_str("</tbody></table></div>");
    h
}

fn costos(d: &Detalle<'_>, ruta: &str, clave: &str) -> String {
    let mut html = String::from(
        r#"<h2><i class="bi bi-journal-text"></i> Asignaciones de costos reales</h2><p class="small text-body-secondary">Distribuye partidas de gasto contabilizadas de nómina, materiales y servicios al centro de costo del proyecto. El diario conserva la partida de origen y su contrapartida.</p>"#,
    );
    if d.p.estado == "activo" && d.actualizar && d.puede_costos {
        let tiempos: Vec<_> = d
            .tiempos
            .iter()
            .filter(|t| t.9 == "aprobado")
            .map(|t| {
                (
                    t.0,
                    format!("{} · {} · {} · {}", t.2, t.4, t.5, duracion(t.6)),
                )
            })
            .collect();
        write!(html,r#"<details class="border rounded p-3 mb-3"><summary class="fw-semibold"><i class="bi bi-plus-lg"></i> Asignar costo contabilizado</summary>{}<div class="col-md-6"><label class="form-label">Categoría del costo</label><select name="tipo" class="form-select"><option value="mano_obra">Mano de obra</option><option value="materiales">Materiales</option><option value="servicios">Servicios</option><option value="otros">Otros</option></select></div><div class="col-md-6">{}</div><div class="col-12"><label class="w-100"><span class="form-label d-block">Partida de gasto de origen</span><select name="id_fuente_linea" class="form-select" required data-select2-url="{ruta}/opciones-costos/fuentes" data-select2-min="0" data-select2-placeholder="Buscar asiento, cuenta o concepto"><option></option></select></label></div><div class="col-md-8"><label class="w-100"><span class="form-label d-block">Cuenta de gasto del proyecto</span><select name="id_cuenta_proyecto" class="form-select" required data-select2-url="{ruta}/opciones-costos/cuentas" data-select2-min="0" data-select2-placeholder="Buscar cuenta auxiliar"><option></option></select></label></div><div class="col-md-4">{}</div><div class="col-12">{}</div><div class="col-12"><button class="btn btn-primary"><i class="bi bi-check2-circle"></i> Contabilizar asignación</button></div></form></details>"#,formulario_accion(&format!("{ruta}/costos"),ruta,Some(clave)),seleccion("id_tiempo","Hoja de horas (opcional)",&tiempos,None,false),entrada("importe","Importe a asignar (USD)","number","","min=0.01 step=0.01 required"),entrada("motivo","Referencia o motivo","text","","maxlength=250 required")).unwrap();
    }
    html.push_str(r#"<div class="table-responsive"><table class="table align-middle"><thead><tr><th>Fecha / categoría</th><th>Cuenta del proyecto</th><th class="text-end">Importe</th><th>Asientos</th><th>Acciones</th></tr></thead><tbody>"#);
    if d.costos.is_empty() {
        html.push_str(r#"<tr><td colspan="5" class="text-center py-4 text-body-secondary">Todavía no existen asignaciones contables.</td></tr>"#);
    }
    for (id, tipo, fecha, importe, fuente, _, asiento, reversa, tiempo, cuenta, motivo) in d.costos
    {
        let tipo = match tipo.as_str() {
            "mano_obra" => "Mano de obra",
            "materiales" => "Materiales",
            "servicios" => "Servicios",
            _ => "Otros",
        };
        write!(html,r#"<tr><td><strong>{tipo}</strong><div class="small text-body-secondary">{}</div><div class="small">{}</div></td><td>{}</td><td class="text-end">{}</td><td><a href="/contabilidad/asientos/{fuente}">Origen {fuente}</a><a class="d-block" href="/contabilidad/asientos/{asiento}">Asignación {asiento}</a>"#,e(fecha),e(motivo),e(cuenta),monto(*importe)).unwrap();
        if let Some(t) = tiempo {
            write!(
                html,
                r#"<span class="small text-body-secondary d-block">Horas #{t}</span>"#
            )
            .unwrap();
        }
        if let Some(r) = reversa {
            write!(html,r#"<a class="text-danger d-block" href="/contabilidad/asientos/{r}">Reversión {r}</a>"#).unwrap();
        }
        html.push_str("</td><td>");
        if d.actualizar && d.puede_revertir_costos && reversa.is_none() && d.p.estado != "cancelado"
        {
            write!(html,r#"<details><summary class="btn btn-sm btn-outline-danger" title="Revertir costo"><i class="bi bi-arrow-counterclockwise"></i></summary>{}<div class="col-12">{}</div><div class="col-12"><button class="btn btn-sm btn-outline-danger">Revertir</button></div></form></details>"#,formulario_accion(&format!("{ruta}/costos/{id}/revertir"),ruta,None),entrada("motivo","Motivo","text","","maxlength=250 required")).unwrap();
        }
        html.push_str("</td></tr>");
    }
    html.push_str("</tbody></table></div>");
    html
}

fn facturacion(d: &Detalle<'_>, ruta: &str, clave: &str) -> String {
    let mut html = String::from(r#"<h2><i class="bi bi-receipt"></i> Facturación de horas</h2>"#);
    if d.p.estado == "activo" && d.actualizar && d.puede_facturar {
        if d.p.cliente.is_none() {
            html.push_str(r#"<p class="text-body-secondary">Vincula un cliente al proyecto para facturar sus horas.</p>"#);
        } else if d.pendientes.is_empty() {
            html.push_str(r#"<p class="text-body-secondary">Todavía no hay horas aprobadas pendientes de facturar.</p>"#);
        } else {
            write!(html,r#"<details class="border rounded p-3 mb-3" open><summary class="fw-semibold">Registrar factura de horas aprobadas</summary>{}<div class="col-12"><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Incluir</th><th>Tarea / colaborador</th><th>Fecha</th><th>Duración</th><th class="text-end">Base</th></tr></thead><tbody>"#,formulario_accion(&format!("{ruta}/facturar"),ruta,Some(clave))).unwrap();
            for (id, tarea, empleado, fecha, minutos, valor) in d.pendientes {
                write!(html,r#"<tr><td><input type="checkbox" class="form-check-input" name="tiempos[{id}]" value="1" aria-label="Facturar horas de {}"></td><td><strong>{}</strong><div class="small text-body-secondary">{}</div></td><td>{}</td><td>{}</td><td class="text-end">{}</td></tr>"#,e(tarea),e(tarea),e(empleado),e(fecha),duracion(*minutos),monto(*valor)).unwrap();
            }
            write!(html,r#"</tbody></table></div></div><div class="col-md-4">{}</div><div class="col-md-4"><label class="form-label">Forma de pago</label><select name="forma_pago" class="form-select" required><option value="">Seleccionar</option>"#,entrada("fecha","Fecha de emisión","date",d.hoy,"required")).unwrap();
            for (codigo, titulo) in crate::modulos::comercial::compra::PAGOS {
                write!(html, r#"<option value="{codigo}">{}</option>"#, e(titulo)).unwrap();
            }
            write!(html,r#"</select></div><div class="col-md-4">{}</div><div class="col-md-6"><label class="form-label">IVA de los servicios prestados</label><select name="iva_codigo" class="form-select" required><option value="">Seleccionar</option>"#,entrada("plazo_dias","Plazo de crédito (días)","number","0","min=0 max=3650 required")).unwrap();
            for (codigo, tarifa) in d.tarifas {
                let leyenda = match codigo {
                    6 => "No objeto de IVA".into(),
                    7 => "Exento de IVA".into(),
                    _ => format!("IVA {tarifa} %"),
                };
                write!(html, r#"<option value="{codigo}">{}</option>"#, e(&leyenda)).unwrap();
            }
            html.push_str(r#"</select></div><div class="col-md-6"><label class="w-100"><span class="form-label">Observación</span><input class="form-control" name="observacion" maxlength="500"></label></div><div class="col-12"><p class="form-text">Se registrará la factura de venta con sus líneas de servicio y su asiento contable. La emisión electrónica se administra en el documento generado.</p><button class="btn btn-primary"><i class="bi bi-check2-circle"></i> Registrar factura</button></div></form></details>"#);
        }
    }
    html.push_str(r#"<div class="table-responsive"><table class="table align-middle"><thead><tr><th>Factura</th><th>Fecha</th><th>Registros de horas</th><th class="text-end">Subtotal</th><th>Estado</th><th>Acciones</th></tr></thead><tbody>"#);
    if d.facturas_horas.is_empty() {
        html.push_str(r#"<tr><td colspan="6" class="text-center py-4 text-body-secondary">Todavía no hay facturas de horas.</td></tr>"#);
    }
    for (id, factura, numero, fecha, importe, liberada, anulada, cantidad) in d.facturas_horas {
        write!(html,r#"<tr><td><a href="/ventas/documentos/{factura}">{}</a></td><td>{}</td><td>{cantidad}</td><td class="text-end">{}</td><td><span class="badge text-bg-{}">{}</span></td><td>"#,e(numero),e(fecha),monto(*importe),if *liberada||*anulada{"secondary"}else{"success"},if *liberada||*anulada{"Horas disponibles"}else{"Facturada"}).unwrap();
        if d.actualizar && d.puede_liberar && !liberada {
            write!(html,r#"<details><summary class="btn btn-sm btn-outline-secondary" title="Liberar horas acreditadas"><i class="bi bi-arrow-counterclockwise"></i></summary>{}<div class="col-12">{}</div><div class="col-12"><button class="btn btn-sm btn-outline-primary">Liberar horas</button></div></form></details>"#,formulario_accion(&format!("{ruta}/facturacion/{id}/liberar"),ruta,None),entrada("motivo","Motivo de liberación","text","","required maxlength=250")).unwrap();
        }
        html.push_str("</td></tr>");
    }
    html.push_str("</tbody></table></div>");
    html
}

fn materiales(d: &Detalle<'_>, ruta: &str, clave: &str) -> String {
    let mut html = String::from(
        r#"<h2><i class="bi bi-box-seam"></i> Consumo de materiales del proyecto</h2><p class="small text-body-secondary">Registra las entregas de inventario al proyecto y su costo real. La devolución restaura las existencias y revierte el asiento asociado.</p>"#,
    );
    if d.actualizar && d.puede_materiales && d.p.estado == "activo" {
        let tareas: Vec<_> = d
            .tareas
            .iter()
            .filter(|t| t.7 != "cancelada")
            .map(|t| (t.0, t.1.clone()))
            .collect();
        write!(html,r#"<details class="border rounded p-3 mb-3"><summary class="fw-semibold"><i class="bi bi-box-arrow-up"></i> Entregar material</summary>{}<div class="col-md-7"><label class="w-100"><span class="form-label d-block">Producto de inventario</span><select class="form-select" name="id_producto" required data-select2-url="{ruta}/opciones-materiales/productos" data-select2-min="0" data-select2-placeholder="Buscar producto"><option></option></select></label></div><div class="col-md-5">{}</div><div class="col-md-4">{}</div><div class="col-md-8">{}</div><div class="col-12"><label class="w-100"><span class="form-label d-block">Cuenta de gasto del material</span><select name="id_cuenta_gasto" class="form-select" required data-select2-url="{ruta}/opciones-costos/cuentas" data-select2-min="0" data-select2-placeholder="Buscar cuenta auxiliar"><option></option></select></label></div><div class="col-12">{}</div><div class="col-12"><button class="btn btn-primary"><i class="bi bi-check2-circle"></i> Contabilizar entrega</button></div></form></details>"#,formulario_accion(&format!("{ruta}/materiales"),ruta,Some(clave)),seleccion("id_bodega","Bodega de salida",d.bodegas,None,true),entrada("cantidad","Cantidad","number","1","min=0.001 max=1000000 step=0.001 required"),seleccion("id_tarea","Tarea (opcional)",&tareas,None,false),entrada("motivo","Referencia de entrega","text","","maxlength=250 required")).unwrap();
    }
    html.push_str(r#"<div class="table-responsive"><table class="table align-middle"><thead><tr><th>Fecha / material</th><th>Bodega</th><th class="text-end">Cantidad</th><th class="text-end">Costo</th><th>Documentos vinculados</th><th>Acciones</th></tr></thead><tbody>"#);
    if d.materiales.is_empty() {
        html.push_str(r#"<tr><td colspan="6" class="text-center py-4 text-body-secondary">Todavía no hay materiales entregados.</td></tr>"#);
    }
    for (
        id,
        fecha,
        producto,
        bodega,
        cantidad,
        importe,
        movimiento,
        asiento,
        mov_reversa,
        reversa,
        _,
        motivo,
    ) in d.materiales
    {
        write!(html,r#"<tr><td><strong>{}</strong><div class="small text-body-secondary">{} · {}</div></td><td>{}</td><td class="text-end">{}.{:03}</td><td class="text-end">{}</td><td><a href="/inventarios/movimientos/{movimiento}">Salida {movimiento}</a><a class="d-block" href="/contabilidad/asientos/{asiento}">Asiento {asiento}</a>"#,e(producto),e(fecha),e(motivo),e(bodega),cantidad/1000,cantidad%1000,monto(*importe)).unwrap();
        if let Some(m) = mov_reversa {
            write!(html,r#"<a href="/inventarios/movimientos/{m}" class="d-block text-danger">Devolución {m}</a>"#).unwrap();
        }
        if let Some(r) = reversa {
            write!(html,r#"<a href="/contabilidad/asientos/{r}" class="d-block text-danger">Asiento inverso {r}</a>"#).unwrap();
        }
        html.push_str("</td><td>");
        if d.actualizar
            && d.puede_revertir_materiales
            && reversa.is_none()
            && d.p.estado != "cancelado"
        {
            write!(html,r#"<details><summary class="btn btn-sm btn-outline-danger" title="Devolver material"><i class="bi bi-arrow-counterclockwise"></i></summary>{}<div class="col-12">{}</div><div class="col-12"><button class="btn btn-sm btn-outline-danger">Confirmar devolución</button></div></form></details>"#,formulario_accion(&format!("{ruta}/materiales/{id}/revertir"),ruta,None),entrada("motivo","Motivo","text","","maxlength=250 required")).unwrap();
        }
        html.push_str("</td></tr>");
    }
    html.push_str("</tbody></table></div>");
    html
}
