use std::fmt::Write;

use serde_json::Value;

use super::{Alcance, Error, Seccion, Sesion, activo, importe, numero, seccion, texto};
use super::{
    gestion::{self, proceso},
    nomina::{fin_mes, mes},
};
use crate::modulos::{comercial::paginacion_tabla, panel::infraestructura::fecha};
use crate::{
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

const CONTENEDOR: &str = r#"<div class="app-content"><div class="container-fluid">"#;
const FIN: &str = "</div></div>";

fn cabecera(s: Seccion, crear: bool) -> String {
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera">
        <div class="container-fluid d-flex flex-nowrap flex-md-wrap align-items-center justify-content-between gap-2 gap-md-3">
        <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo">
        <span class="clientes-icono" aria-hidden="true"><i class="bi {}"></i></span>
        <div><h1 class="mb-0 fs-3 fw-semibold">{}</h1><p class="mb-0 text-body-secondary">Recursos humanos</p></div></div>"#,
        s.icono, s.titulo
    );
    if crear {
        let apertura = if s.clave == "prestamos" {
            format!(r#"data-workspace-link="rrhh.{}.create" data-workspace-label="{}" data-workspace-forward"#, s.clave, s.alta)
        } else {
            format!(r#"data-ajax-open="{}""#, s.alta)
        };
        write!(html, r#"<a href="{}/crear" class="btn btn-primary listado-cabecera-alta" {apertura} aria-label="{}">
            <i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">{}</span></a>"#,
            s.ruta, s.alta, s.alta).unwrap();
    }
    html.push_str(FIN);
    html
}

fn etiqueta(s: Seccion, estado: &str) -> &str {
    let estados =
        proceso(s)
            .and_then(|f| f.estados)
            .unwrap_or(["Pendiente", "Aprobado", "Rechazado"]);
    match estado {
        "pendiente" => estados[0],
        "aprobado" => estados[1],
        "rechazado" => estados[2],
        "borrador" => "Borrador",
        "cerrada" => "Cerrada",
        "pagada" => "Pagada",
        otro => otro,
    }
}

fn insignia(etiqueta: &str, positiva: bool) -> String {
    let color = if positiva { "success" } else { "secondary" };
    format!(
        r#"<span class="badge text-bg-{color}">{}</span>"#,
        e(etiqueta)
    )
}

fn activacion(fila: &Value) -> (&'static str, bool) {
    let activo = activo(fila);
    (if activo { "Activo" } else { "Inactivo" }, activo)
}

pub(super) fn listado(
    s: Seccion,
    sesion: &Sesion,
    filas: &[Value],
    total: u64,
    q: &str,
    pagina: u64,
    hoy: &str,
) -> String {
    let puede_editar = sesion.cuenta.permiso(s.permiso, "actualizar");
    let mut html = cabecera(
        s,
        !s.alta.is_empty() && sesion.cuenta.permiso(s.permiso, "escribir"),
    );
    let titulo = s.titulo.to_lowercase();
    let ruta = s.ruta;
    let encabezado = match s.clave {
        "nomina" => "Período",
        "contratos" => "Empleado",
        _ => "Nombre o concepto",
    };
    write!(html, r#"{CONTENEDOR}<section class="card clientes-directorio" data-ajax-list>
        <form class="card-body d-flex flex-wrap align-items-end gap-2 border-bottom" action="{ruta}" method="get" data-ajax-search>
        <div class="flex-grow-1"><label for="rrhh-busqueda" class="form-label">Buscar en {titulo}</label>
        <input id="rrhh-busqueda" name="q" class="form-control" type="search" maxlength="100" value="{}"></div>
        <button class="btn btn-outline-primary" type="submit">Buscar</button>"#, e(q)).unwrap();
    if !q.is_empty() {
        write!(
            html,
            r#"<a class="btn btn-outline-secondary" href="{ruta}" data-ajax-list-link>Limpiar</a>"#
        )
        .unwrap();
    }
    if s.clave=="prestamos"&&sesion.cuenta.usuario.administrador {
        html.push_str(r#"<a class="btn btn-outline-primary" href="/rrhh/prestamos/saldos-iniciales"><i class="bi bi-wallet2 me-1"></i>Saldos iniciales de préstamos</a>"#);
    }
    if matches!(s.clave, "empleados" | "incorporacion") && sesion.cuenta.permiso("rrhh.incorporacion.index", "leer") {
        html.push_str(r#"<a class="btn btn-outline-primary" href="/rrhh/liquidaciones" data-workspace-link="rrhh.liquidaciones.index" data-workspace-label="Liquidaciones de empleados" data-workspace-forward>Liquidaciones de empleados</a>"#);
    }
    write!(html, r#"</form><div class="table-responsive"><table class="table table-hover align-middle mb-0">
        <thead><tr><th scope="col">{encabezado}</th><th scope="col">Información</th>
        <th scope="col">Estado</th><th scope="col" class="text-end">Acciones</th></tr></thead><tbody>"#).unwrap();
    for fila in filas {
        let nombre = ["titulo", "nombre", "empleado"]
            .into_iter()
            .find_map(|k| fila[k].as_str())
            .unwrap_or_else(|| mes(texto(fila, "periodo")));
        write!(html, r#"<tr><th scope="row">{}"#, e(nombre)).unwrap();
        let detalle = texto(fila, "detalle");
        if !detalle.is_empty() {
            let mut caracteres = detalle.chars();
            let corto = caracteres.by_ref().take(90).collect::<String>();
            write!(
                html,
                r#"<div class="small fw-normal text-body-secondary text-break">{}{}</div>"#,
                e(&corto),
                if caracteres.next().is_some() {
                    "..."
                } else {
                    ""
                }
            )
            .unwrap();
        }
        html.push_str("</th><td>");
        informacion(&mut html, s, fila);
        html.push_str("</td><td>");
        estado_listado(&mut html, s, fila, hoy);
        html.push_str(r#"</td><td class="text-end">"#);
        acciones(&mut html, s, fila, puede_editar);
        let id = numero(fila, "id");
        if s.clave == "prestamos" {
            write!(html, r#" <a class="btn btn-sm btn-outline-primary" href="/rrhh/prestamos/{id}/cuotas" data-workspace-link="rrhh.prestamos.{id}.cuotas" data-workspace-label="Plan de cuotas" data-workspace-forward>Cuotas</a>"#).unwrap();
        }
        if s.clave == "empleados" && sesion.cuenta.permiso("rrhh.incorporacion.index", "escribir") {
            write!(html, r#" <a class="btn btn-sm btn-outline-primary" href="/rrhh/empleados/{id}/liquidacion" data-workspace-link="rrhh.empleados.{id}.liquidacion" data-workspace-label="Preparar liquidación" data-workspace-forward>Liquidar</a>"#).unwrap();
        }
        html.push_str("</td></tr>");
    }
    if filas.is_empty() {
        html.push_str(r#"<tr><td class="py-5 text-center text-body-secondary" colspan="4">Aún no hay registros en esta vista.</td></tr>"#);
    }
    let q = crate::modulos::comercial::codificar_busqueda(q);
    let pie = paginacion_tabla(pagina, total, 25, filas.len(), |p| {
        format!("{ruta}?q={q}&amp;page={p}")
    });
    write!(
        html,
        r#"</tbody></table></div><div class="card-footer">{pie}</div></section>{FIN}"#
    )
    .unwrap();
    html
}

fn informacion(html: &mut String, s: Seccion, fila: &Value) {
    let inicio = texto(fila, "inicio");
    let fin = texto(fila, "fin");
    let fin = if fin.is_empty() {
        String::new()
    } else {
        format!(" a {}", e(fin))
    };
    match s.clave {
        "empleados" => {
            let ingreso = fila["ingreso"].as_str().map_or_else(|| "Ingreso pendiente".to_owned(), |fecha| format!("Ingreso {}", e(fecha)));
            write!(html, "{} · {ingreso}", e(texto(fila, "codigo"))).unwrap();
        },
        "contratos" => write!(
            html,
            r#"{} · {}{fin}<div class="small text-body-secondary">USD {} mensuales</div>"#,
            e(texto(fila, "tipo")),
            e(inicio),
            importe(numero(fila, "sueldo"))
        )
        .unwrap(),
        "roles" => write!(
            html,
            "{} · Neto USD {}",
            e(mes(texto(fila, "periodo"))),
            importe(numero(fila, "neto"))
        )
        .unwrap(),
        "nomina" => {
            let referencia = texto(fila, "referencia_pago");
            if referencia.is_empty() {
                html.push_str("Nómina mensual");
            } else {
                write!(html, "Pago {}", e(referencia)).unwrap();
            }
        }
        _ => {
            let flujo = proceso(s).expect("vista de procesos");
            let tipo = texto(fila, "tipo");
            html.push_str(&e(flujo
                .tipos
                .iter()
                .find(|(clave, _)| *clave == tipo)
                .map_or(tipo, |(_, nombre)| nombre)));
            let empleado = texto(fila, "empleado");
            if !empleado.is_empty() {
                write!(html, " · {}", e(empleado)).unwrap();
            }
            if !inicio.is_empty() {
                write!(
                    html,
                    r#"<div class="text-body-secondary small">{}{fin}</div>"#,
                    e(inicio)
                )
                .unwrap();
            }
            if !fila["importe"].is_null() && !(s.clave == "prestamos" && texto(fila,"estado") == "aprobado") {
                write!(
                    html,
                    r#"<div class="small">USD {}</div>"#,
                    importe(numero(fila, "importe"))
                )
                .unwrap();
            }
            if !fila["cantidad"].is_null() {
                write!(
                    html,
                    r#"<div class="small">{} {}</div>"#,
                    flujo.cantidad,
                    e(&valor(fila, "cantidad"))
                )
                .unwrap();
            }
            if s.clave == "prestamos" && texto(fila, "estado") == "aprobado" {
                let saldo = numero(fila, "importe") - numero(fila, "descontado");
                let estado = if saldo == 0 { "Capital cubierto" } else if numero(fila,"programado") == 0 { "Sin cuotas pendientes" } else { "En cobro" };
                let asiento = fila["asiento"].as_u64().map_or_else(||"Sin asiento de desembolso".to_owned(), |n|format!("Asiento de desembolso N.º {n}"));
                write!(html, r#"<div class="fw-semibold">Total USD {} · Pagado USD {} · Saldo USD {}</div><div class="small">{estado} · Programado USD {} · {asiento}</div>"#,
                    importe(numero(fila,"importe")),importe(numero(fila,"descontado")+numero(fila,"interes_pagado")),importe(saldo),importe(numero(fila,"programado").min(saldo))).unwrap();
            }
            if s.clave == "novedades" && texto(fila,"tipo") == "cuota" {
                write!(html,r#"<div class="small">Interés USD {} · Total USD {}</div>"#,importe(numero(fila,"interes_cuota")),importe(numero(fila,"importe")+numero(fila,"interes_cuota"))).unwrap();
            }
        }
    }
}

fn estado_listado(html: &mut String, s: Seccion, fila: &Value, hoy: &str) {
    if s.clave == "empleados" && fila["ingreso"].is_null() {
        html.push_str("Ingreso pendiente");
        return;
    }
    if matches!(s.clave, "empleados" | "contratos") {
        let (inicio, fin, futura, anterior, vigente) = if s.clave == "empleados" {
            (
                "ingreso",
                "salida",
                "Por ingresar",
                "Desvinculado",
                "Activo",
            )
        } else {
            ("inicio", "fin", "Programado", "Vencido", "Vigente")
        };
        html.push_str(if fila[fin].as_str().is_some_and(|fin| fin < hoy) {
            anterior
        } else if texto(fila, inicio) > hoy {
            futura
        } else {
            vigente
        });
        return;
    }
    if s.clave != "organizacion" {
        let estado = texto(fila, "estado");
        html.push_str(&insignia(
            etiqueta(s, estado),
            matches!(estado, "aprobado" | "pagada"),
        ));
    }
    if matches!(s.clave, "organizacion" | "conceptos") {
        let (etiqueta, activa) = activacion(fila);
        write!(html, " {}", insignia(etiqueta, activa)).unwrap();
    }
}

fn acciones(html: &mut String, s: Seccion, fila: &Value, puede_editar: bool) {
    let url = format!("{}/{}", s.ruta, numero(fila, "id"));
    let editable = !matches!(s.clave, "nomina" | "roles");
    if editable {
        html.push_str(r#"<div class="d-inline-flex flex-wrap gap-1 justify-content-end">"#);
    }
    let abre = if editable {
        format!("Detalle de {}", s.titulo.to_lowercase())
    } else {
        s.titulo.into()
    };
    let ver = if s.clave == "empleados" { r#"<i class="bi bi-eye" aria-hidden="true"></i>"# } else { "Ver" };
    write!(
        html,
        r#"<a class="btn btn-sm btn-outline-primary" href="{url}" data-ajax-open="{}" title="Ver" aria-label="Ver">{ver}</a>"#,
        e(&abre)
    )
    .unwrap();
    let procesable = gestion::procesable(s);
    let pendiente = texto(fila, "estado") == "pendiente";
    let solo_estado = gestion::solo_estado(s, fila);
    if editable && puede_editar && fila["tasa_anual_pb"].is_null() && (!procesable || pendiente || solo_estado) {
        let accion = if solo_estado {
            "Cambiar estado"
        } else {
            "Editar"
        };
        let contenido = if s.clave == "empleados" { r#"<i class="bi bi-pencil-square" aria-hidden="true"></i>"# } else { accion };
        write!(html, r#"<a class="btn btn-sm btn-outline-secondary" href="{url}/editar" data-ajax-open="Editar registro" title="{accion}" aria-label="{accion}">{contenido}</a>"#).unwrap();
    }
    if puede_editar && procesable && pendiente {
        let [_, aprobar, rechazar] = proceso(s)
            .and_then(|p| p.estados)
            .unwrap_or(["", "Aprobar", "Rechazar"]);
        write!(html, r#"<form method="post" action="{url}/estado"><button class="btn btn-sm btn-outline-success" name="estado" value="aprobado">{aprobar}</button>
            <button class="btn btn-sm btn-outline-danger" name="estado" value="rechazado">{rechazar}</button></form>"#).unwrap();
    }
    if editable {
        html.push_str("</div>");
    }
}

pub(super) fn panel(
    db: &mut Conexion,
    a: Alcance,
    s: Seccion,
    sesion: &Sesion,
) -> Result<String, Error> {
    let mut html = cabecera(s, false);
    let (hoy, _) = fecha(db)?;
    let dia = format!("{}-01", mes(&hoy));
    let fin = fin_mes(db, &hoy)?;
    let fecha_tope = db.sql("DATE_ADD(?, INTERVAL 30 DAY)", "(CAST(? AS DATE) + 30)");
    let contratos = format!(
        "rh_contratos WHERE id_empresa = ? AND id_sucursal = ? AND fin BETWEEN ? AND {fecha_tope}"
    );
    let indicadores = [
        (
            "empleados",
            "Empleados activos",
            "rh_empleados WHERE id_empresa = ? AND id_sucursal = ? AND ingreso <= ? AND (salida IS NULL OR salida >= ?)",
            [&hoy, &hoy],
        ),
        (
            "contratos",
            "Contratos que vencen en 30 días",
            &contratos,
            [&hoy, &hoy],
        ),
        (
            "permisos",
            "Permisos por aprobar",
            "rh_procesos WHERE id_empresa = ? AND id_sucursal = ? AND seccion = 'permisos' AND estado = 'pendiente'",
            [&hoy, &hoy],
        ),
        (
            "asistencia",
            "Registros de asistencia del mes",
            "rh_procesos WHERE id_empresa = ? AND id_sucursal = ? AND seccion = 'asistencia' AND inicio BETWEEN ? AND ?",
            [&dia, &fin],
        ),
        (
            "reclutamiento",
            "Vacantes abiertas",
            "rh_procesos WHERE id_empresa = ? AND id_sucursal = ? AND seccion = 'reclutamiento' AND tipo = 'vacante' AND estado = 'pendiente'",
            [&hoy, &hoy],
        ),
        (
            "nomina",
            "Nóminas por cerrar",
            "rh_nominas WHERE id_empresa = ? AND id_sucursal = ? AND estado = 'borrador'",
            [&hoy, &hoy],
        ),
    ];
    write!(html, r#"{CONTENEDOR}<div class="row g-3">"#).unwrap();
    let mut visibles = 0;
    for (clave, titulo, consulta, fechas) in indicadores {
        let destino = seccion(clave).unwrap();
        if !sesion.cuenta.permiso(destino.permiso, "leer") {
            continue;
        }
        let mut params = a.parametros();
        if matches!(clave, "empleados" | "contratos" | "asistencia") {
            params.extend(fechas.map(|s| mysql::Value::from(s.as_str())));
        }
        let total = db
            .exec_first::<u64, _>(
                format!("SELECT COUNT(*) FROM {consulta}"),
                mysql::Params::Positional(params),
            )?
            .unwrap_or(0);
        write!(html, r#"<div class="col-12 col-sm-6 col-xl-4"><section class="card h-100"><div class="card-body">
            <h2 class="fs-6 text-body-secondary">{titulo}</h2><p class="fs-2 fw-semibold">{total}</p>
            <a class="btn btn-sm btn-outline-primary" href="{}">{}</a></div></section></div>"#, destino.ruta, destino.titulo).unwrap();
        visibles += 1;
    }
    if visibles == 0 {
        html.push_str(r#"<div class="col-12"><p class="alert alert-info">Los indicadores se muestran según tus permisos de acceso.</p></div>"#);
    }
    write!(html, "</div>{FIN}").unwrap();
    Ok(html)
}

struct Campo {
    clave: &'static str,
    nombre: &'static str,
    tipo: &'static str,
    obligatorio: bool,
    opciones: Vec<(String, String)>,
}

impl Campo {
    fn nuevo(
        clave: &'static str,
        nombre: &'static str,
        tipo: &'static str,
        obligatorio: bool,
    ) -> Self {
        Self {
            clave,
            nombre,
            tipo,
            obligatorio,
            opciones: Vec::new(),
        }
    }
    fn selector(
        clave: &'static str,
        nombre: &'static str,
        obligatorio: bool,
        opciones: Vec<(String, String)>,
    ) -> Self {
        Self {
            clave,
            nombre,
            tipo: "select",
            obligatorio,
            opciones,
        }
    }
}

const IDENTIFICACIONES: [(u64, &str, &str); 3] = [
    (1, "cedula", "Cédula"),
    (2, "ruc", "RUC"),
    (3, "pasaporte", "Pasaporte"),
];

fn campos(db: &mut Conexion, a: Alcance, s: Seccion, fila: &Value) -> Result<Vec<Campo>, Error> {
    let c = Campo::nuevo;
    let empleados = |db: &mut Conexion| -> Result<Campo, Error> {
        let opciones: Vec<(u64, String)> = db.exec("SELECT id,nombre FROM rh_empleados WHERE id_empresa = ? AND id_sucursal = ? ORDER BY nombre,id",
            (a.empresa, a.sucursal))?;
        Ok(Campo::selector(
            "id_empleado",
            "Empleado",
            true,
            opciones_iter(opciones),
        ))
    };
    Ok(match s.clave {
        "empleados" => {
            let catalogo = |db: &mut Conexion, tipo, id| -> Result<Vec<(String, String)>, Error> {
                Ok(opciones_iter(db.exec("SELECT id,titulo FROM rh_procesos WHERE id_empresa = ? AND id_sucursal = ? AND seccion = 'organizacion'
                    AND tipo = ? AND (activo = TRUE OR id = ?) ORDER BY titulo,id", (a.empresa, a.sucursal, tipo, id))?))
            };
            vec![
                Campo::selector(
                    "tipo_identificacion",
                    "Tipo de identificación",
                    false,
                    IDENTIFICACIONES
                        .iter()
                        .map(|(_, k, n)| (k.to_string(), n.to_string()))
                        .collect(),
                ),
                c("identificacion", "Identificación", "text", false),
                c("primer_nombre", "Primer nombre", "text", false),
                c("segundo_nombre", "Segundo nombre", "text", false),
                c("primer_apellido", "Primer apellido", "text", false),
                c("segundo_apellido", "Segundo apellido", "text", false),
                c("codigo", "Código de empleado", "text", false),
                c("correo", "Correo de trabajo", "email", false),
                c("nombre", "Nombre completo", "text", false),
                c("ingreso", "Fecha de ingreso", "date", false),
                c("salida", "Fecha de salida", "date", false),
                Campo::selector(
                    "id_departamento",
                    "Departamento",
                    false,
                    catalogo(db, "departamento", numero(fila, "id_departamento"))?,
                ),
                Campo::selector(
                    "id_cargo",
                    "Cargo",
                    false,
                    catalogo(db, "cargo", numero(fila, "id_cargo"))?,
                ),
                c("id_ciudad","Ubicación","ubicacion",false),
                c("direccion","Dirección residencial","text",false),
                c("telefono","Teléfono personal","tel",false),
                c("correo_personal","Correo personal","email",false),
                Campo::selector("nivel_estudios","Nivel de estudios",false,super::expediente::NIVELES.iter().map(|(codigo,nombre)|(codigo.to_string(),nombre.to_string())).collect()),
                c("profesion","Profesión o especialidad","text",false),
                c("institucion_formacion","Institución de formación","text",false),
                c("formacion_adicional","Estudios adicionales y capacitaciones","textarea",false),
            ]
        }
        "contratos" => vec![
            empleados(db)?,
            c("tipo", "Modalidad contractual", "text", true),
            c("inicio", "Inicio del contrato", "date", true),
            c("fin", "Fin del contrato", "date", false),
            c("sueldo", "Sueldo bruto mensual (USD)", "number", true),
            c("horas_semanales", "Horas semanales", "number", true),
        ],
        "nomina" => vec![c("periodo", "Mes de nómina", "month", true)],
        _ => {
            let f = proceso(s).expect("campos de proceso");
            let mut campos = vec![
                c("titulo", "Descripción breve", "text", true),
                Campo::selector(
                    "tipo",
                    "Tipo",
                    true,
                    f.tipos
                        .iter()
                        .map(|(k, n)| (k.to_string(), n.to_string()))
                        .collect(),
                ),
            ];
            if f.empleado {
                campos.push(empleados(db)?);
            }
            if !f.inicio.is_empty() {
                campos.push(c("inicio", f.inicio, "date", true));
            }
            if !f.fin.is_empty() {
                campos.push(c("fin", f.fin, "date", s.clave == "permisos"));
            }
            if !f.cantidad.is_empty() {
                campos.push(c("cantidad", f.cantidad, "number", s.clave != "conceptos"));
            }
            if f.importe {
                campos.push(c(
                    "importe",
                    "Importe (USD)",
                    "number",
                    s.clave != "conceptos",
                ));
            }
            if s.clave == "novedades" {
                let filas = db.exec(
                    "SELECT id,titulo FROM rh_procesos WHERE id_empresa = ? AND id_sucursal = ?
                    AND seccion = 'prestamos' AND estado = 'aprobado' ORDER BY titulo,id",
                    (a.empresa, a.sucursal),
                )?;
                campos.push(Campo::selector(
                    "id_prestamo",
                    "Préstamo o anticipo (solo para cuotas)",
                    false,
                    opciones_iter(filas),
                ));
            }
            campos.push(c("detalle", "Notas", "textarea", false));
            campos
        }
    })
}

fn opciones_iter(filas: Vec<(u64, String)>) -> Vec<(String, String)> {
    filas
        .into_iter()
        .map(|(id, nombre)| (id.to_string(), nombre))
        .collect()
}

fn valor(fila: &Value, campo: &str) -> String {
    let dato = &fila[campo];
    if dato.is_null() {
        return String::new();
    }
    if matches!(campo, "importe" | "sueldo") {
        return importe(numero(fila, campo));
    }
    dato.as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| dato.to_string())
}

pub(super) fn formulario(
    db: &mut Conexion,
    a: Alcance,
    s: Seccion,
    fila: Option<&Value>,
) -> Result<String, Error> {
    let editando = fila.is_some();
    let mut datos = fila.cloned().unwrap_or_else(|| serde_json::json!({}));
    if s.clave == "empleados" {
        if let Some((_, tipo, _)) = IDENTIFICACIONES
            .iter()
            .find(|(id, _, _)| datos["id_tipo_identificacion"].as_u64() == Some(*id))
        {
            datos["tipo_identificacion"] = serde_json::json!(tipo);
            let nombre = format!(
                "{} {}",
                texto(&datos, "persona_nombre"),
                texto(&datos, "persona_apellido")
            );
            datos["nombre"] = serde_json::json!(nombre.trim());
            for (campo, _, _) in crate::modulos::clientes::dominio::COMPONENTES {
                datos[campo] = datos[format!("persona_{campo}")].clone();
            }
        }
    }
    let solo_estado = gestion::solo_estado(s, &datos);
    let campos = if solo_estado {
        Vec::new()
    } else {
        campos(db, a, s, &datos)?
    };
    let pestanas:&[(&str,&str,&str)]=match s.clave{
        "empleados"=>&[("general","Datos personales","bi-person"),("laboral","Información laboral","bi-diagram-3"),("ubicacion","Ubicación y contacto","bi-geo-alt"),("formacion","Formación","bi-mortarboard"),("documentos","Documentos","bi-folder2-open")],
        "contratos"=>&[("general","Contrato","bi-file-earmark-text"),("laboral","Condiciones laborales","bi-wallet2")],
        _=>&[],
    };
    let ruta = s.ruta;
    let accion = if editando {
        format!("{ruta}/{}", numero(&datos, "id"))
    } else {
        ruta.into()
    };
    let titulo = if editando {
        "Editar registro"
    } else {
        "Nuevo registro"
    };
    let mut html = cabecera(s, false);
    let envio=if s.clave=="empleados"{r#"enctype="multipart/form-data" novalidate data-ajax-archivos-json data-ajax-action data-ajax-destino="/rrhh/empleados""#}else{"data-ajax-urlencoded"};
    let clase = if s.clave == "empleados" { "card ficha-empleado" } else { "card" };
    let registro_persona = if editando { numero(&datos,"id") } else { 0 };
    write!(html, r#"{CONTENEDOR}<form class="{clase}" method="post" data-ajax-form {envio} data-usuario-form data-persona-registro="{registro_persona}"
        action="{accion}"><div class="card-header"><h2 class="card-title">{titulo}</h2></div><div class="card-body">"#).unwrap();
    if s.clave == "empleados" {
        html.push_str(r#"<input type="hidden" name="_token" value="">"#);
    }
    if solo_estado {
        write!(html, r#"<input type="hidden" name="solo_estado" value="1"><p class="text-body-secondary mb-0">{}. Cambia su disponibilidad para las próximas nóminas.</p>"#,
            e(texto(&datos, "titulo"))).unwrap();
    } else if s.clave == "nomina" {
        html.push_str(r#"<p class="text-body-secondary mb-0">Selecciona el mes. El cierre toma los contratos vigentes y las novedades y beneficios aprobados.</p>"#);
    } else if s.clave == "conceptos" {
        html.push_str(r#"<p class="text-body-secondary mb-0">La nómina aplica los conceptos activos y aprobados que estén vigentes al último día del mes.</p>"#);
    }
    if !pestanas.is_empty() {
        html.push_str(r#"<div class="nav nav-pills ficha-tabs usuario-tabs" role="tablist" aria-label="Secciones de la ficha" hidden>"#);
        for (i, (grupo,titulo, icono)) in pestanas.iter().enumerate() {
            let (activa, tab) = if i == 0 { (" active", 0) } else { ("", -1) };
            write!(html, r#"<button type="button" class="nav-link{activa}" id="rrhh-tab-{grupo}" aria-controls="rrhh-{grupo}" aria-label="{titulo}" title="{titulo}"
                role="tab" aria-selected="{}" tabindex="{tab}" data-usuario-tab="{grupo}"><i class="bi {icono}" aria-hidden="true"></i>
                <span class="ficha-tab-etiqueta">{titulo}</span></button>"#, i == 0).unwrap();
        }
        html.push_str("</div>");
        for (grupo,titulo, icono) in pestanas {
            let atributos = format!(
                r#" id="rrhh-{grupo}" role="tabpanel" aria-labelledby="rrhh-tab-{grupo}" data-usuario-panel="{grupo}""#
            );
            bloque(
                &mut html,
                titulo,
                icono,
                &atributos,
                campos
                    .iter()
                    .filter(|c| grupo_campo(c.clave) == *grupo),
                &datos,
                Some(grupo),
                s.clave == "empleados" && *grupo == "general",
            );
        }
    } else if !campos.is_empty() {
        bloque(&mut html, s.titulo, s.icono, "", campos.iter(), &datos,None,false);
    }
    html.push_str(r#"</div><div class="card-footer d-flex flex-wrap align-items-center gap-2">"#);
    if matches!(s.clave, "organizacion" | "conceptos") {
        let estado = if activo(&datos) { " checked" } else { "" };
        write!(html, r#"<label class="form-check form-switch ficha-estado"><input type="hidden" name="activo" value="0">
            <input type="checkbox" name="activo" value="1" class="form-check-input" role="switch" aria-label="Activo"{estado}>
            <span class="ficha-estado-activo" aria-hidden="true">Activo</span><span class="ficha-estado-inactivo" aria-hidden="true">Inactivo</span></label>"#).unwrap();
    }
    let estado = match s.clave {
        "nomina" => "Borrador",
        "empleados" | "contratos" => "Vigencia según fechas",
        "organizacion" => "",
        _ => etiqueta(s, datos["estado"].as_str().unwrap_or("pendiente")),
    };
    if !estado.is_empty() {
        html.push_str(&insignia(estado, false));
    }
    write!(html, r#"<div class="ms-auto d-flex gap-2"><a class="btn btn-outline-secondary" href="{ruta}" data-ajax-close>Cancelar</a>
        <button class="btn btn-primary" type="submit">Guardar</button></div></div></form>{FIN}"#).unwrap();
    Ok(html)
}

fn grupo_campo(clave:&str)->&'static str{
    match clave {
        "ingreso"|"salida"|"id_departamento"|"id_cargo"|"sueldo"|"horas_semanales"=>"laboral",
        "id_ciudad"|"direccion"|"telefono"|"correo_personal"=>"ubicacion",
        "nivel_estudios"|"profesion"|"institucion_formacion"|"formacion_adicional"=>"formacion",
        _=>"general",
    }
}

fn bloque<'a>(
    html: &mut String,
    titulo: &str,
    icono: &str,
    atributos: &str,
    campos: impl Iterator<Item = &'a Campo>,
    fila: &Value,
    grupo:Option<&str>,
    con_foto: bool,
) {
    write!(html, r#"<section class="ficha-bloque"{atributos}><h2 class="ficha-bloque-titulo h6"><i class="bi {icono} me-2" aria-hidden="true"></i>{titulo}</h2>"#).unwrap();
    if con_foto {
        html.push_str(r#"<p class="small text-body-secondary">Para abrir la ficha solo necesitas el primer nombre. Completa los demás datos cuando estén disponibles.</p>"#);
        html.push_str(r#"<div class="ficha-perfil">"#);
    }
    html.push_str(r#"<div class="row g-3">"#);
    for Campo {
        clave,
        nombre,
        tipo,
        obligatorio,
        opciones,
    } in campos
    {
        if *tipo=="ubicacion"{super::expediente::ubicacion(html,&valor(fila,clave));continue;}
        if con_foto && *clave == "nombre" {
            let nombre = valor(fila, clave);
            let abierto = if texto(fila, "primer_nombre").is_empty() && !nombre.is_empty() { " open" } else { "" };
            write!(html, r#"<details class="col-12" data-nombre-anterior-empleado{abierto}><summary>Nombre completo anterior</summary><label class="form-label mt-2" for="rrhh-nombre">Nombre registrado</label><input class="form-control" id="rrhh-nombre" name="nombre" value="{}" maxlength="160"><small class="form-text">Completa los nombres y apellidos de arriba para actualizar este registro.</small></details>"#, e(&nombre)).unwrap();
            continue;
        }
        let columna = if *tipo == "textarea" {
            "col-12"
        } else if con_foto {
            "col-md-6"
        } else {
            "col-md-6 col-xl-4"
        };
        let requisito = if *obligatorio { " required" } else { "" };
        let valor = valor(fila, clave);
        write!(html, r#"<div class="{columna}"><label class="form-label" for="rrhh-{clave}">{nombre}</label>"#).unwrap();
        match *tipo {
            "textarea" => write!(html, r#"<textarea class="form-control" id="rrhh-{clave}" name="{clave}" rows="3" maxlength="3000">{}</textarea>"#, e(&valor)).unwrap(),
            "select" => {
                write!(html, r#"<select class="form-select" id="rrhh-{clave}" name="{clave}"{requisito}><option value="">Seleccionar</option>"#).unwrap();
                for (id, etiqueta) in opciones {
                    let seleccion = if id == &valor { " selected" } else { "" };
                    write!(html, r#"<option value="{}"{seleccion}>{}</option>"#, e(id), e(etiqueta)).unwrap();
                }
                html.push_str("</select>");
            }
            _ if *clave == "identificacion" => write!(html, r#"<div data-selector-persona="/personas/formularios/empleados">
                <input class="form-control" id="rrhh-identificacion" name="identificacion" maxlength="40" value="{}"
                    autocomplete="off" spellcheck="false" role="combobox" aria-autocomplete="list" aria-expanded="false" data-identificacion-persona>
                <div class="list-group mt-1 overflow-auto" style="max-height: 13rem" role="listbox" aria-label="Personas encontradas" data-persona-resultados hidden></div>
                <p class="form-text mb-0" data-persona-estado role="status" hidden></p></div>"#, e(&valor)).unwrap(),
            _ => {
                let extra = if *tipo == "number" { r#" step="0.01" min="0""#.to_owned() } else if *clave=="codigo" {r#" maxlength="30" placeholder="Automático al guardar""#.to_owned()}else if let Some((_,_,limite))=crate::modulos::clientes::dominio::COMPONENTES.iter().find(|(campo,_,_)|campo==clave){format!(r#" maxlength="{limite}""#)}else{ String::new() };
                write!(html, r#"<input class="form-control" type="{tipo}" id="rrhh-{clave}" name="{clave}" value="{}"{requisito}{extra}>"#, e(&valor)).unwrap();
                if *clave=="codigo"{html.push_str(r#"<small class="form-text">Único por empresa.</small>"#);}
                if *clave=="ingreso"{html.push_str(r#"<small class="form-text">Puedes completarla más adelante. Se requiere para registrar contratos.</small>"#);}
            }
        }
        html.push_str("</div>");
    }
    html.push_str("</div>");
    if con_foto {
        super::expediente::foto_formulario(html, fila);
        html.push_str("</div>");
    }
    if let Some(grupo @ ("formacion"|"documentos"))=grupo{super::expediente::archivos_formulario(html,grupo,fila);}
    html.push_str("</section>");
}

pub(super) fn detalle(
    db: &mut Conexion,
    a: Alcance,
    s: Seccion,
    fila: &Value,
) -> Result<String, Error> {
    let mut html = format!(
        r#"<div class="app-content py-3"><div class="container-fluid"><section class="card" data-ajax-form>
        <h1 class="card-header fs-5">{}</h1><div class="card-body"><div class="row gx-3 flex-nowrap align-items-start">
        <div class="col"><dl class="row mb-0">"#,
        s.titulo
    );
    for campo in campos(db, a, s, fila)? {
        let mut valor = valor(fila, campo.clave);
        if s.clave=="prestamos" && campo.clave=="importe" && texto(fila,"estado")=="aprobado" {continue;}
        if valor.is_empty() {
            continue;
        }
        if let Some((_, etiqueta)) = campo.opciones.iter().find(|(id, _)| id == &valor) {
            valor.clone_from(etiqueta);
        }
        if campo.clave=="id_ciudad" {
            if let Some((ciudad,provincia,pais))=db.exec_first::<(String,String,String),_>("SELECT c.nombre,p.nombre,n.nombre FROM ciudades c JOIN provincias p ON p.id=c.id_provincia JOIN paises n ON n.id=p.id_pais WHERE c.id=?",(numero(fila,"id_ciudad"),))?{valor=format!("{ciudad}, {provincia}, {pais}");}
        }
        if matches!(campo.clave, "importe" | "sueldo") {
            valor = format!("USD {valor}");
        }
        ficha_campo(&mut html, campo.nombre, &valor);
    }
    if s.clave == "novedades" && texto(fila,"tipo")=="cuota" {
        ficha_campo(&mut html,"Interés (USD)",&importe(numero(fila,"interes_cuota")));
        ficha_campo(&mut html,"Descuento total (USD)",&importe(numero(fila,"importe")+numero(fila,"interes_cuota")));
        ficha_campo(&mut html,"Autorización",texto(fila,"autorizacion_descuento"));
    }
    if s.clave != "organizacion" && !fila["estado"].is_null() {
        ficha_campo(&mut html, "Estado", etiqueta(s, texto(fila, "estado")));
    }
    if matches!(s.clave, "organizacion" | "conceptos") {
        ficha_campo(&mut html, "Activación", activacion(fila).0);
    }
    html.push_str("</dl></div>");
    if s.clave == "empleados" {
        if let Some(url) = super::expediente::foto_url(fila) {
            write!(html, r#"<div class="col-auto"><img class="d-block ficha-detalle-foto" src="{}" alt="Foto del empleado" width="144" height="144" decoding="async"></div>"#, e(&url)).unwrap();
        }
    }
    html.push_str("</div>");
    if s.clave=="empleados"{super::expediente::archivos_detalle(&mut html,fila);}
    if s.clave=="prestamos" && texto(fila,"estado")=="aprobado" {
        super::prestamos::estado_cuenta(db,a,fila,&mut html)?;
    }
    write!(html, r#"</div><div class="card-footer d-flex justify-content-end gap-2">
        <a href="{}" class="btn btn-outline-secondary" data-ajax-close>Cerrar</a></div></section>{FIN}"#, s.ruta).unwrap();
    Ok(html)
}

fn ficha_campo(html: &mut String, etiqueta: &str, valor: &str) {
    write!(
        html,
        r#"<dt class="col-sm-5">{etiqueta}</dt><dd class="col-sm-7 text-break">{}</dd>"#,
        e(valor)
    )
    .unwrap();
}

pub(super) fn nomina(
    db: &mut Conexion,
    a: Alcance,
    sesion: &Sesion,
    fila: &Value,
    pagina: u64,
) -> Result<String, Error> {
    let s = seccion("nomina").unwrap();
    let mut html = cabecera(s, false);
    let id = numero(fila, "id");
    let ruta = format!("{}/{id}", s.ruta);
    let estado = texto(fila, "estado");
    let actualizar = sesion.cuenta.permiso(s.permiso, "actualizar");
    let (aviso,cuentas,pago) = super::asientos::panel_nomina(db,a,sesion,fila)?;
    write!(html, r#"{CONTENEDOR}<section class="card" data-ajax-form><div class="card-header d-flex flex-wrap align-items-center gap-2" data-ajax-conservar-cabecera>
        <h2 class="card-title me-auto">Nómina {} · {}</h2>
        <a class="btn btn-sm btn-outline-secondary" href="{}" data-ajax-close>Cerrar</a>"#,
        e(mes(texto(fila, "periodo"))), e(etiqueta(s, estado)), s.ruta).unwrap();
    if estado == "borrador" {
        html.push_str(r#"</div><div class="card-body"><p>Verifica los contratos, las deducciones y los beneficios del mes. El cierre calcula los roles y guarda su desglose.</p>"#);
        if actualizar {
            write!(html, r#"<form method="post" action="{ruta}/estado" data-ajax-form data-ajax-urlencoded data-ajax-destino="{ruta}"
                data-ajax-mantener-modal data-accion-confirmar="El cierre emitirá los roles de pago y bloqueará los cambios en las novedades del período.">
                <input type="hidden" name="estado" value="cerrar">{cuentas}<button type="submit" class="btn btn-primary">Cerrar y emitir roles</button></form>"#).unwrap();
        }
        html.push_str("</div>");
    } else {
        write!(html, r#"<a class="btn btn-sm btn-outline-primary" href="{ruta}/exportar">Exportar CSV</a></div>
            <div class="table-responsive"><table class="table table-hover mb-0">
            <thead><tr><th scope="col">Empleado</th><th scope="col">Ingresos</th><th scope="col">Descuentos</th><th scope="col">Neto</th></tr></thead><tbody>"#).unwrap();
        let total = db.exec_first::<u64, _>("SELECT COUNT(*) FROM rh_roles WHERE id_empresa = ? AND id_sucursal = ? AND id_nomina = ?",
            (a.empresa, a.sucursal, id))?.unwrap_or_default();
        let roles: Vec<(String, u64, u64, u64)> = db.exec("SELECT empleado,ingresos,descuentos,neto FROM rh_roles
            WHERE id_empresa = ? AND id_sucursal = ? AND id_nomina = ? ORDER BY empleado,id LIMIT 30 OFFSET ?",
            (a.empresa, a.sucursal, id, (pagina - 1) * 30))?;
        for (empleado, ingresos, descuentos, neto) in &roles {
            write!(
                html,
                r#"<tr><th scope="row">{}</th><td>USD {}</td><td>USD {}</td><td>USD {}</td></tr>"#,
                e(empleado),
                importe(*ingresos as i64),
                importe(*descuentos as i64),
                importe(*neto as i64)
            )
            .unwrap();
        }
        let pie = paginacion_tabla(pagina, total, 30, roles.len(), |p| {
            format!("{ruta}?page={p}")
        });
        write!(
            html,
            r#"</tbody></table></div><div class="card-footer" data-ajax-modal-page>{pie}</div>"#
        )
        .unwrap();
        if estado == "cerrada" && actualizar {
            write!(html, r#"<form method="post" action="{ruta}/estado" class="card-footer d-flex flex-wrap gap-2 align-items-end"
                data-ajax-form data-ajax-urlencoded data-ajax-destino="{ruta}" data-ajax-mantener-modal>
                <input type="hidden" name="estado" value="pagar">{pago}<div><label class="form-label" for="rrhh-pago">Referencia del pago efectuado</label>
                <input class="form-control" id="rrhh-pago" name="referencia" maxlength="80" required></div>
                <button type="submit" class="btn btn-primary">Registrar pago</button></form>"#).unwrap();
        } else if estado == "pagada" {
            write!(
                html,
                r#"<p class="card-footer mb-0">Referencia del pago {}</p>"#,
                e(texto(fila, "referencia_pago"))
            )
            .unwrap();
        }
    }
    write!(html, r#"<div class="card-footer">{aviso}</div></section>{FIN}"#).unwrap();
    Ok(html)
}

pub(super) fn rol(fila: &Value) -> Result<String, Error> {
    let s = seccion("roles").unwrap();
    let mut html = cabecera(s, false);
    write!(html, r#"{CONTENEDOR}<section class="card" data-ajax-form><div class="card-header d-flex flex-wrap align-items-center gap-2" data-ajax-conservar-cabecera>
        <h2 class="card-title me-auto">{} · {}</h2><a class="btn btn-sm btn-outline-secondary" href="{}" data-ajax-close>Cerrar</a></div>
        <div class="table-responsive"><table class="table mb-0"><thead>
        <tr><th scope="col">Concepto</th><th scope="col">Tipo</th><th scope="col" class="text-end">Importe</th></tr></thead><tbody>"#,
        e(texto(fila, "empleado")), e(mes(texto(fila, "periodo"))), s.ruta).unwrap();
    let lineas = if let Some(serializado) = fila["lineas"].as_str() {
        serde_json::from_str(serializado).map_err(|_| Error::Base)?
    } else {
        fila["lineas"].clone()
    };
    for linea in lineas.as_array().ok_or(Error::Base)? {
        let tipo = match texto(linea, "tipo") {
            "ingreso" => "Ingreso",
            "descuento" => "Descuento",
            otro => otro,
        };
        write!(
            html,
            r#"<tr><td>{}</td><td>{}</td><td class="text-end">USD {}</td></tr>"#,
            e(texto(linea, "concepto")),
            e(tipo),
            importe(numero(linea, "importe"))
        )
        .unwrap();
    }
    write!(html, r#"</tbody><tfoot><tr><th scope="row" colspan="2">Neto</th><td class="text-end fw-semibold">USD {}</td></tr>
        </tfoot></table></div></section>{FIN}"#, importe(numero(fila, "neto"))).unwrap();
    Ok(html)
}

#[cfg(test)]
mod pruebas_cabecera {
    use super::*;

    #[test]
    fn nuevo_empleado_abre_la_ficha_modal_solo_con_permiso_de_alta() {
        let empleados = seccion("empleados").unwrap();
        let enlace = cabecera(empleados, true);
        assert!(enlace.contains(r#"href="/rrhh/empleados/crear""#));
        assert!(enlace.contains(r#"data-ajax-open="Nuevo empleado""#));
        assert!(!enlace.contains("data-workspace-link"));
        assert!(!cabecera(empleados, false).contains("/crear"));
        let prestamos = cabecera(seccion("prestamos").unwrap(), true);
        assert!(prestamos.contains(r#"data-workspace-link="rrhh.prestamos.create""#));
    }
}
