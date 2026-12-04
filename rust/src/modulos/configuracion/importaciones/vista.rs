use crate::vista_acceso::escapar;
use serde_json::Value;
use std::fmt::Write;

use super::{Clase, PRODUCTOS, datos::Tarea, uuid_valido};

fn cabecera(titulo: &str, subtitulo: &str, icono: &str, retorno: &str, destino: &str) -> String {
    format!(
        r#"<div class="app-content-header clientes-cabecera">
        <div class="container-fluid d-flex flex-nowrap flex-md-wrap align-items-center justify-content-between gap-2 gap-md-3">
            <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo">
                <span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span>
                <div><h1 class="mb-0 fs-3 fw-semibold">{titulo}</h1><p class="mb-0 text-body-secondary">{subtitulo}</p></div>
            </div>
        </div>
        <div class="container-fluid mt-2">
            <a class="btn btn-sm btn-outline-secondary" href="{destino}" target="_top">
                <i class="bi bi-arrow-left me-1" aria-hidden="true"></i> {retorno}</a>
        </div>
    </div>"#
    )
}

pub fn inicio(clase: Clase, tareas: &[Tarea], arranque: bool) -> String {
    let (subtitulo, icono, tipo, etiqueta, boton, formatos, ayuda) = match clase {
        Clase::Productos => (
            "Configuración · Importaciones",
            "bi-box-seam",
            "productos",
            "Archivo de productos",
            "Preparar importación",
            ".xlsx,.csv",
            "Completa código, nombre y unidad. AITROL prepara las categorías, unidades y marcas. Hasta 4 MB y 20.000 filas. Los códigos existentes se conservan. También se aceptan CSV UTF-8 separados por punto y coma.",
        ),
        Clase::Personas => (
            "Configuración · Personas",
            "bi-person-vcard",
            "personas",
            "Archivo Excel de personas",
            "Importar en segundo plano",
            ".xlsx",
            "Formato .xlsx de hasta 16 MB. Incluya identificación y nombres en los encabezados. Las personas ya registradas se conservan.",
        ),
    };
    let (retorno, destino) = if arranque {
        ("Volver a Configuración inicial", "/")
    } else {
        ("Volver a Importaciones", super::super::RUTA)
    };
    let mut html = cabecera(clase.titulo(), subtitulo, icono, retorno, destino);
    let ruta = clase.ruta();
    html.push_str(
        r#"<div class="app-content"><div class="container-fluid">
        <section class="card mb-4"><div class="card-body">"#,
    );
    if clase == Clase::Productos {
        write!(
            html,
            r#"<a class="btn btn-outline-primary mb-3" href="{ruta}/plantilla" download>
            <i class="bi bi-download me-1" aria-hidden="true"></i> Descargar plantilla Excel</a>"#
        )
        .unwrap();
    }
    write!(html, r#"<form action="{ruta}" method="post" enctype="multipart/form-data" data-importacion-carga data-importacion-rust>
        <label for="archivo-{tipo}" class="form-label fw-semibold">{etiqueta}</label>
        <div class="d-flex flex-wrap flex-md-nowrap gap-2">
            <input type="file" id="archivo-{tipo}" name="archivo" accept="{formatos}" required class="form-control" aria-describedby="formato-{tipo}">
            <button type="submit" class="btn btn-primary text-nowrap">
                <i class="bi bi-upload me-1" aria-hidden="true"></i> {boton}
            </button>
        </div>
        <p class="text-danger small mt-2 mb-0" data-importacion-error role="alert" hidden></p>
        <p id="formato-{tipo}" class="form-text mb-0">{ayuda}</p>
        <div class="mt-3" data-importacion-carga-estado hidden>
            <p class="small mb-1" id="{tipo}-carga-etiqueta" role="status">Subiendo el archivo.</p>
            <progress class="importacion-barra w-100 d-block" aria-labelledby="{tipo}-carga-etiqueta"></progress>
        </div>
        </form></div></section>"#).unwrap();
    if clase == Clase::Personas {
        write!(html, r#"<section class="card mb-4"><div class="card-body">
            <h2 class="h5">Token para la API de Personas</h2>
            <form method="post" action="{ruta}/token" data-personas-token data-importacion-rust>
                <label for="nombre-integracion-personas" class="form-label">Nombre de la integración</label>
                <div class="d-flex flex-wrap flex-md-nowrap gap-2">
                    <input type="text" class="form-control" name="nombre" id="nombre-integracion-personas"
                        maxlength="100" placeholder="Por ejemplo, Gastroclínica" required>
                    <button type="submit" class="btn btn-outline-primary text-nowrap">Generar token</button>
                </div>
                <p class="form-text mb-0">Permite consultar personas por identificación durante 90 días.</p>
                <p class="text-danger small my-2" role="alert" data-personas-token-error hidden></p>
                <div class="mt-3" data-personas-token-resultado hidden>
                    <label for="valor-token-personas" class="form-label">Copia el token antes de salir de la pantalla</label>
                    <input type="text" class="form-control font-monospace" id="valor-token-personas" readonly autocomplete="off">
                </div>
            </form></div></section>"#).unwrap();
    }
    write!(
        html,
        r#"<div data-importacion-estado="{ruta}/estado">{}</div></div></div>"#,
        historial(clase, tareas)
    )
    .unwrap();
    html
}

pub fn historial(clase: Clase, tareas: &[Tarea]) -> String {
    let activo = if tareas.iter().any(|t| activa(&t.estado)) {
        "data-importaciones-activas"
    } else {
        ""
    };
    let mut html = format!(
        r#"<section class="card" {activo}><div class="card-header">
        <h2 class="h5 mb-0">Historial de importaciones</h2></div>
        <div class="table-responsive"><table class="table align-middle mb-0"><thead><tr>
        <th scope="col">Archivo</th><th scope="col">Estado y avance</th><th scope="col">Tiempo restante</th>
        <th scope="col">Filas nuevas / existentes / omitidas</th></tr></thead><tbody>"#
    );
    if tareas.is_empty() {
        html.push_str(r#"<tr><td colspan="4" class="p-4 text-center text-body-secondary">Todavía no hay importaciones.</td></tr>"#);
    }
    for t in tareas {
        let etiqueta = match t.estado.as_str() {
            "pendiente" => "En cola",
            "preparando" => "Leyendo el archivo",
            "por_confirmar" => "Pendiente de revisión",
            "procesando" => "Importando",
            "completada" => "Completada",
            "fallida" => "Interrumpida",
            _ => "Sin estado",
        };
        write!(html, r#"<tr><th scope="row">{}<small class="d-block fw-normal text-body-secondary">{}</small>"#,
            escapar(&t.archivo), escapar(t.creada.as_deref().unwrap_or(""))).unwrap();
        if clase == Clase::Productos {
            write!(html, r#"<small class="d-block fw-normal text-body-secondary text-break">Referencia {}</small>"#, escapar(&t.id)).unwrap();
        }
        write!(html, r#"</th><td class="importacion-avance"><div class="d-flex justify-content-between gap-2"><span>{etiqueta}</span>"#).unwrap();
        if t.total > 0 {
            write!(
                html,
                r#"<span class="text-nowrap fw-semibold">{} %</span>"#,
                t.procesadas
                    .saturating_mul(100)
                    .checked_div(t.total)
                    .unwrap_or(0)
                    .min(100)
            )
            .unwrap();
        }
        html.push_str("</div>");
        let color = match t.estado.as_str() {
            "completada" => "text-success",
            "fallida" => "text-danger",
            _ => "",
        };
        if t.total > 0 || activa(&t.estado) {
            let valor = if t.total > 0 {
                format!(r#"value="{}" max="{}""#, t.procesadas.min(t.total), t.total)
            } else {
                String::new()
            };
            write!(html, r#"<progress class="importacion-barra w-100 d-block my-1 {color}" {valor} aria-label="{etiqueta}"></progress>"#).unwrap();
        }
        if t.total > 0 {
            write!(
                html,
                r#"<small class="text-body-secondary">{} de {} filas procesadas</small>"#,
                t.procesadas, t.total
            )
            .unwrap();
        }
        if let Some(error) = &t.error {
            write!(
                html,
                r#"<small class="d-block text-danger">{}</small>"#,
                escapar(error)
            )
            .unwrap();
        }
        html.push_str("</td><td>");
        if clase == Clase::Productos && t.estado == "por_confirmar" && uuid_valido(&t.id) {
            write!(html, r#"<a class="btn btn-sm btn-outline-primary" href="{PRODUCTOS}/{}/revisar">Revisar y continuar</a>"#, t.id).unwrap();
        } else if t.estado == "procesando" && t.procesadas > 0 {
            let estimado = t.segundos.unwrap_or(1).max(1) as u64
                * t.total.saturating_sub(t.procesadas)
                / t.procesadas;
            if estimado >= 60 {
                write!(html, "~{} min", estimado.div_ceil(60)).unwrap();
            } else {
                write!(html, "~{estimado} s").unwrap();
            }
        } else {
            html.push_str(match t.estado.as_str() {
                "pendiente" => "Esperando a que se procese",
                "preparando" | "procesando" => "Calculando",
                _ => "—",
            });
        }
        write!(
            html,
            "</td><td>{} / {} / {}</td></tr>",
            t.nuevas, t.existentes, t.omitidas
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div></section>");
    html
}

fn activa(estado: &str) -> bool {
    matches!(estado, "pendiente" | "preparando" | "procesando")
}

pub fn revision(id: &str, archivo: &str, preparacion: &Value) -> String {
    let mut html = cabecera(
        "Revisar importación de productos",
        "Configuración · Importaciones",
        "bi-box-seam",
        "Volver a Importar productos",
        PRODUCTOS,
    );
    let filas = preparacion["rust_filas"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let stock = preparacion["filas_existencias"]
        .as_u64()
        .unwrap_or_default();
    write!(html, r#"<div class="app-content"><div class="container-fluid"><section class="card mb-4"><div class="card-body">
        <h2 class="h5">{}</h2><p class="text-body-secondary">{} filas en el archivo.</p>"#, escapar(archivo), filas.len()).unwrap();
    if stock > 0 {
        html.push_str(r#"<p class="alert alert-warning" role="status">Este archivo incluye existencias iniciales. La contabilización de apertura está pendiente en Rust, por lo que el archivo no se puede confirmar.</p>"#);
    } else {
        write!(html, r#"<form action="{PRODUCTOS}/{id}/confirmar" method="post">
            <button class="btn btn-primary" type="submit"><i class="bi bi-check-lg me-1" aria-hidden="true"></i> Confirmar importación</button></form>"#).unwrap();
    }
    html.push_str(r#"</div></section><section class="card"><div class="card-header"><h2 class="h5 mb-0">Vista previa</h2></div><div class="table-responsive"><table class="table mb-0">
        <thead><tr><th>Código</th><th>Nombre</th><th>Unidad</th><th>Categoría</th></tr></thead><tbody>"#);
    for fila in filas.iter().take(30) {
        html.push_str("<tr>");
        for campo in ["codigo", "nombre", "unidad", "categoria"] {
            write!(
                html,
                "<td>{}</td>",
                escapar(fila[campo].as_str().unwrap_or("—"))
            )
            .unwrap();
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table></div></section></div></div>");
    html
}
