use crate::vista_acceso::escapar;
use serde_json::Value;
use std::{collections::{BTreeMap, HashMap}, fmt::Write};

use super::{
    Clase, PRODUCTOS,
    datos::{Revision, Tarea},
    uuid_valido,
};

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
            "Completa código, nombre, unidad e IVA (Sí, No, porcentaje vigente, Exento o No objeto de IVA). Para cargar existencias, añade categoría, cantidad inicial y costo unitario en USD. Aitrol prepara los catálogos y te pide revisar los datos de apertura. Puedes volver a importar para completar el IVA pendiente de productos existentes. Hasta 4 MB y 20.000 filas. También se aceptan CSV UTF-8 separados por punto y coma.",
        ),
        Clase::Personas => (
            "Configuración · Personas",
            "bi-person-vcard",
            "personas",
            "Archivo Excel de personas",
            "Importar en segundo plano",
            ".xlsx",
            "Formato .xlsx de hasta 64 MB y 1.048.575 filas. Incluye identificación y nombres en los encabezados. Las personas ya registradas se conservan.",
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
    let limite_carga = clase.limite();
    write!(html, r#"<form action="{ruta}" method="post" enctype="multipart/form-data" data-importacion-carga data-importacion-rust data-importacion-max="{limite_carga}">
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
        r#"<section class="card" data-importaciones-historial {activo}><div class="card-header">
        <h2 class="h5 mb-0">Historial de importaciones</h2></div>
        <div class="table-responsive"><table class="table align-middle mb-0"><thead><tr>
        <th scope="col">Archivo</th><th scope="col">Estado y avance</th><th scope="col">Tiempo restante</th>
        <th scope="col">Filas nuevas / existentes / omitidas</th></tr></thead><tbody>"#
    );
    if tareas.is_empty() {
        html.push_str(r#"<tr><td colspan="4" class="p-4 text-center text-body-secondary">Todavía no hay importaciones.</td></tr>"#);
    }
    for t in tareas {
        let mostrando_filas = t.total > 0
            && matches!(t.estado.as_str(), "procesando" | "completada" | "fallida");
        let etiqueta = match t.estado.as_str() {
            "pendiente" => "En cola",
            "preparando" => "Leyendo el archivo",
            "por_confirmar" => "Pendiente de revisión",
            "procesando" => "Importando",
            "completada" => "Completada",
            "fallida" => "Interrumpida",
            _ => "Sin estado",
        };
        write!(html, r#"<tr data-importacion-fase="{}"><th scope="row">{}<small class="d-block fw-normal text-body-secondary">{}</small>"#,
            escapar(&t.estado), escapar(&t.archivo), escapar(t.creada.as_deref().unwrap_or(""))).unwrap();
        if clase == Clase::Productos {
            write!(html, r#"<small class="d-block fw-normal text-body-secondary text-break">Referencia {}</small>"#, escapar(&t.id)).unwrap();
        }
        write!(html, r#"</th><td class="importacion-avance"><div class="d-flex justify-content-between gap-2"><span class="fw-semibold">{etiqueta}</span>"#).unwrap();
        if mostrando_filas {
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
        if mostrando_filas || matches!(t.estado.as_str(), "preparando" | "procesando") {
            let valor = if mostrando_filas {
                format!(r#"value="{}" max="{}""#, t.procesadas.min(t.total), t.total)
            } else {
                String::new()
            };
            write!(html, r#"<progress class="importacion-barra w-100 d-block my-1 {color}" {valor} aria-label="{etiqueta}"></progress>"#).unwrap();
        }
        if mostrando_filas {
            write!(
                html,
                r#"<small class="text-body-secondary">{} de {} filas procesadas</small>"#,
                t.procesadas, t.total
            )
            .unwrap();
        } else if t.estado == "por_confirmar" {
            write!(html, r#"<small class="text-body-secondary">{} filas detectadas. Revisa el archivo antes de importar.</small>"#, t.total).unwrap();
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
            let estimado = t.segundos_etapa.unwrap_or(1).max(1) as u64
                * t.total.saturating_sub(t.procesadas)
                / t.procesadas;
            if estimado >= 60 {
                write!(html, "~{} min", estimado.div_ceil(60)).unwrap();
            } else {
                write!(html, "~{estimado} s").unwrap();
            }
        } else {
            html.push_str(match t.estado.as_str() {
                "pendiente" if t.segundos_etapa.unwrap_or(0) >= 120 => r#"<span class="text-warning-emphasis">El archivo sigue en cola. Todavía no ha empezado a procesarse.</span>"#,
                "pendiente" => "Esperando a que se procese",
                "procesando" => "Calculando con las primeras filas",
                _ => "—",
            });
        }
        write!(
            html,
            "</td><td>{} / {} / {}",
            t.nuevas, t.existentes, t.omitidas
        )
        .unwrap();
        if t.ingresos > 0 {
            let etiqueta = if t.ingresos == 1 {
                "ingreso inicial contabilizado"
            } else {
                "ingresos iniciales contabilizados"
            };
            write!(
                html,
                r#"<small class="d-block text-body-secondary">{} {etiqueta}</small>"#,
                t.ingresos
            )
            .unwrap();
        }
        html.push_str("</td></tr>");
    }
    html.push_str("</tbody></table></div></section>");
    html
}

fn activa(estado: &str) -> bool {
    matches!(estado, "pendiente" | "preparando" | "procesando")
}

#[derive(Default)]
pub(super) struct GuiaIva {
    pub generales: Option<usize>,
    pub editar: bool,
}

fn incidencias(datos: &Value) -> impl Iterator<Item = (&str, u64)> {
    datos["incidencias"].as_array().into_iter().flatten().filter_map(|i| {
        Some((i["motivo"].as_str()?, i["fila"].as_u64()?))
    })
}

pub(super) fn requiere_tarifa_general(datos: &Value) -> bool {
    super::datos::revision_vigente(datos)
        && (datos["motivos"].get(super::iva::GENERAL).is_some()
            || incidencias(datos).any(|(motivo, _)| motivo == super::iva::GENERAL))
}

fn observaciones(html: &mut String, datos: &Value, guia: GuiaIva) {
    let mut ejemplos = BTreeMap::<&str, Vec<String>>::new();
    for (motivo, fila) in incidencias(datos) {
        ejemplos.entry(motivo).or_default().push(fila.to_string());
    }
    // Las revisiones antiguas solo conservan los primeros 15 ejemplos.
    if let Some(motivos) = datos["motivos"].as_object() {
        for motivo in motivos.keys() {
            ejemplos.entry(motivo).or_default();
        }
    }
    let general = ejemplos.contains_key(super::iva::GENERAL);
    let (tipo, titulo, explicacion, paso) = if general {
        match guia.generales {
            Some(0) => ("iva-ausente", "Revisemos el IVA de tu empresa",
                "El archivo indica «Sí», pero no encuentro una tarifa general de IVA vigente para esta empresa.",
                if guia.editar {
                    "Abre las tarifas de IVA. Comprueba el código, el porcentaje, la fecha de inicio y que esté activa. Si falta, usa «Nueva tarifa» con los datos que confirme tu contador."
                } else {
                    "Pide al administrador que revise el código, el porcentaje y la vigencia del IVA en Parámetros fiscales."
                }),
            Some(1) => ("iva-listo", "Ya encuentro una tarifa general de IVA",
                "La revisión guardada todavía muestra el aviso anterior.",
                "Comprueba que la tarifa de tu empresa corresponde a los productos marcados con «Sí»."),
            Some(_) => ("iva-varias", "Indica el IVA de cada producto",
                "Hay varias tarifas generales vigentes. Con solo «Sí» no puedo distinguir cuál corresponde a cada producto.",
                "En el Excel, indica el porcentaje aplicable en «IVA porcentaje» o el código del SRI en «IVA código». Confírmalo con tu contador si tienes dudas."),
            None => ("iva-consulta", "Revisemos las tarifas de IVA",
                "No pude comprobar las tarifas actuales de tu empresa.",
                "Verifica con el administrador si hay una tarifa general vigente. Si hay varias, indica el porcentaje o código en el Excel."),
        }
    } else if ejemplos.keys().any(|motivo| motivo.contains("IVA")) {
        ("iva-archivo", "Revisemos la columna de IVA",
            "Hay productos con el IVA vacío, sin una tarifa válida o con indicaciones que no coinciden.",
            "Abre las observaciones y revisa esos registros en el Excel. Completa «IVA» o indica el tratamiento específico de cada producto. Si usas varias columnas de IVA, deben coincidir.")
    } else {
        ("archivo", "Te ayudo a corregir el archivo",
            "Agrupé las observaciones para que puedas revisar cada problema una sola vez.",
            "Abre las observaciones, busca los registros de ejemplo y revisa esa misma columna en el resto del Excel.")
    };
    write!(html, r#"<section class="mt-3 bg-body-tertiary border rounded-3 p-3" data-faustito-guia="{tipo}">
        <h3 class="h6 fw-semibold" data-faustito-titulo><i class="bi bi-chat-heart me-2" aria-hidden="true"></i>{titulo}</h3>
        <p class="mb-2" data-faustito-explicacion>{explicacion}</p>
        <ol class="ps-3 mb-3" data-faustito-pasos><li>{paso}</li>"#).unwrap();
    if general && guia.generales.is_none_or(|n| n < 2) {
        html.push_str("<li>Vuelve aquí y pulsa «Volver a validar». Aitrol revisará el archivo guardado sin importar productos.</li>");
    } else {
        html.push_str("<li>Guarda el Excel y sube el archivo corregido. Revisa el nuevo resumen antes de confirmar.</li>");
    }
    html.push_str(r#"</ol><div class="d-flex flex-wrap gap-2">"#);
    if general && guia.editar && guia.generales != Some(1) {
        write!(html, r#"<a class="btn btn-sm btn-outline-primary" href="{}" data-workspace-link="configuracion.empresas.parametros" data-workspace-label="Parámetros fiscales" data-workspace-forward data-faustito-accion>Revisar tarifas de IVA</a>"#, super::super::empresas::RUTA_FISCAL).unwrap();
    }
    write!(html, r#"<a class="btn btn-sm btn-outline-secondary" href="{PRODUCTOS}" data-faustito-accion>Subir archivo corregido</a></div></section>"#).unwrap();
    html.push_str(r#"<details class="mt-3" data-faustito-observaciones><summary>Observaciones del archivo</summary><ul class="small mb-0 mt-2 ps-3">"#);
    for (motivo, filas) in ejemplos {
        html.push_str("<li>");
        if let Some(n) = datos["motivos"][motivo].as_u64() {
            write!(html, "<strong>{n} {}</strong> · ", if n == 1 { "fila" } else { "filas" }).unwrap();
        }
        if let Some(campo) = motivo.strip_prefix("Revisa los campos de la fila: ") {
            write!(html, "Revisa la columna «{}».", escapar(&campo.trim_end_matches('.').replace('_', " "))).unwrap();
        } else {
            html.push_str(&escapar(motivo));
        }
        if !filas.is_empty() {
            write!(html, r#"<span class="d-block text-body-secondary">Registros de ejemplo · {}</span>"#, filas.join(", ")).unwrap();
        }
        html.push_str("</li>");
    }
    html.push_str("</ul></details>");
}

pub(super) fn revision(
    id: &str,
    archivo: &str,
    preparacion: &Value,
    config: &Revision,
    error: Option<&str>,
    elegidas: &HashMap<String, (u64, String)>,
    guia: GuiaIva,
) -> String {
    let mut html = cabecera(
        "Revisar importación de productos",
        "Configuración · Importaciones",
        "bi-list-check",
        "Volver a Importar productos",
        PRODUCTOS,
    );
    let total = preparacion["rust_filas"].as_array().map_or(0, Vec::len);
    let stock = preparacion["filas_existencias"]
        .as_u64()
        .unwrap_or_default();
    let invalidas = preparacion["filas_invalidas"].as_u64().unwrap_or_default();
    let revalidar = !super::datos::revision_vigente(preparacion);
    let bloqueada = invalidas >= total as u64 && preparacion.get("bodega_original").is_none();
    let archivo = escapar(archivo);
    write!(html, r#"<div class="app-content"><div class="container-fluid">
        <form method="post" action="{PRODUCTOS}/{id}/confirmar">
        <section class="card mb-3"><div class="card-body"><h2 class="h5">{archivo}</h2>
        <p class="text-body-secondary mb-0">Filas leídas · {total}</p>"#).unwrap();
    if !revalidar && stock > 0 {
        write!(html, r#"<p class="mb-0">Filas con existencias iniciales · {stock}</p>"#).unwrap();
    }
    if revalidar {
        html.push_str(r#"<p class="text-body-secondary mt-2 mb-0" role="status">Actualiza la revisión del archivo guardado con las reglas vigentes de cantidades, costos e IVA.</p>"#);
    } else if invalidas > 0 {
        let aviso = if bloqueada { "Ninguna fila está lista para importar." } else { "Si confirmas, se omitirán las filas con errores." };
        write!(html, r#"<p class="text-warning-emphasis mt-2 mb-0" role="status"><strong>Filas por corregir · {invalidas} de {total}</strong>. {aviso}</p>"#).unwrap();
    }
    if !revalidar {
        let pendientes = preparacion["iva_pendiente"].as_u64().unwrap_or_default();
        let completar = preparacion["iva_por_completar"].as_u64().unwrap_or_default();
        if pendientes > 0 {
            write!(html, r#"<p class="text-warning-emphasis mt-2 mb-0">{pendientes} productos existentes seguirán con IVA pendiente. Completa su columna IVA y vuelve a subir el archivo para asignarlo.</p>"#).unwrap();
        }
        if completar > 0 {
            write!(html, r#"<p class="text-success mt-2 mb-0">{completar} filas permitirán completar el IVA de productos existentes, conservando sus demás datos y existencias.</p>"#).unwrap();
        }
    }
    if let Some(error) = error {
        write!(html, r#"<div class="alert alert-warning mt-3 mb-0" role="alert"><ul class="mb-0 ps-3"><li>{}</li></ul></div>"#, escapar(error)).unwrap();
    }
    if !revalidar && invalidas > 0 {
        observaciones(&mut html, preparacion, guia);
    }
    html.push_str("</div></section>");

    if !revalidar && !config.categorias.is_empty() {
        html.push_str(r#"<section class="card mb-3">
        <div class="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
        <h2 class="h5 mb-0">Plantillas contables por categoría</h2>
        <a href="/configuracion/importaciones/plantillas" target="_blank" rel="noopener" class="btn btn-outline-primary btn-sm">Crear plantilla</a>
        </div><div class="list-group list-group-flush">"#);
        for categoria in &config.categorias {
            let id = categoria.id;
            write!(html, r#"<div class="list-group-item"><label for="plantilla-{id}" class="form-label fw-semibold">{}</label>"#,
                escapar(&categoria.nombre)).unwrap();
            if categoria.lista {
                write!(
                    html,
                    r#"<span class="badge text-bg-success ms-2">{}</span>"#,
                    escapar(categoria.plantilla.as_deref().unwrap_or_default())
                )
                .unwrap();
            } else if !categoria.activa {
                html.push_str(r#"<p class="mb-0 small">Activa esta categoría desde <a href="/configuracion/importaciones/categorias" target="_blank" rel="noopener">Categorías</a>.</p>"#);
            } else {
                let campo = format!("plantillas[{id}]");
                write!(html, r#"<select class="form-select" id="plantilla-{id}" name="{campo}"
                    data-select2-min="0" data-select2-url="/configuracion/selectores/plantillas" data-select2-placeholder="Seleccionar plantilla activa">
                    <option value="">Seleccionar plantilla activa</option>"#).unwrap();
                elegida(&mut html, elegidas.get(&campo));
                html.push_str("</select>");
                if categoria.requiere_inventario {
                    html.push_str(r#"<small class="text-body-secondary">La plantilla debe incluir una cuenta auxiliar de inventario.</small>"#);
                }
            }
            html.push_str("</div>");
        }
        write!(html, r#"</div><div class="card-footer"><a class="btn btn-outline-secondary btn-sm" href="{PRODUCTOS}/{id}/revisar">Actualizar plantillas</a></div></section>"#).unwrap();
    }
    if !revalidar && stock > 0 {
        html.push_str(r#"<section class="card mb-3"><div class="card-header"><h2 class="h5 mb-0">Ingreso inicial de inventario</h2></div>
        <div class="card-body row g-3"><div class="col-12 col-md-6">
        <label class="form-label fw-semibold" for="bodega-apertura">Bodega</label>
        <select class="form-select" id="bodega-apertura" name="id_bodega_apertura" required
            data-select2-min="0" data-select2-url="/configuracion/selectores/bodegas" data-select2-placeholder="Seleccionar bodega activa">
            <option value="">Seleccionar bodega activa</option>"#);
        elegida(&mut html, elegidas.get("id_bodega_apertura"));
        html.push_str(r#"</select></div><div class="col-12 col-md-6">
        <label class="form-label fw-semibold" for="cuenta-apertura">Cuenta de contrapartida de apertura</label>
        <select class="form-select" id="cuenta-apertura" name="id_cuenta_apertura" required
            data-select2-min="0" data-select2-url="/configuracion/selectores/cuentas?clase=patrimonio" data-select2-placeholder="Seleccionar cuenta de patrimonio">
            <option value="">Seleccionar cuenta de patrimonio</option>"#);
        elegida(&mut html, elegidas.get("id_cuenta_apertura"));
        html.push_str(r#"</select></div><p class="col-12 small text-body-secondary mb-0">Cada ingreso debitará inventario y acreditará la cuenta de apertura seleccionada. Requiere <a href="/configuracion/importaciones/integracion">contabilización activa</a> y un <a href="/configuracion/importaciones/periodos">período abierto</a>.</p>
        </div></section>"#);
    }
    html.push_str(r#"<div class="d-flex flex-wrap gap-2">"#);
    if revalidar || invalidas > 0 {
        html.push_str(r#"<button class="btn btn-primary" type="submit" form="revisar-archivo" data-faustito-siguiente>Volver a validar</button>"#);
    }
    if !revalidar && !bloqueada {
        let (color, boton) = if invalidas > 0 {
            ("outline-primary", "Confirmar e importar filas válidas")
        } else {
            ("primary", "Confirmar e importar")
        };
        write!(html, r#"<button class="btn btn-{color}" type="submit">{boton}</button>"#).unwrap();
    }
    html.push_str("</div></form>");
    if revalidar || invalidas > 0 {
        write!(html, r#"<form id="revisar-archivo" method="post" action="{PRODUCTOS}/{id}/confirmar"><input type="hidden" name="revalidar" value="1"></form>"#).unwrap();
    }
    html.push_str("</div></div>");
    html
}

fn elegida(html: &mut String, fila: Option<&(u64, String)>) {
    if let Some((id, nombre)) = fila {
        write!(
            html,
            r#"<option value="{id}" selected>{}</option>"#,
            escapar(nombre)
        )
        .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guia_de_iva_agrupa_revisiones_guardadas_y_separa_validar_de_importar() {
        let general = super::super::iva::GENERAL;
        let mut datos = serde_json::json!({
            "version": 5, "rust_revision": true, "rust_filas": vec![0; 3030],
            "filas_invalidas": 3030, "incidencias": [
                {"fila": 1, "motivo": general}, {"fila": 2, "motivo": general}
            ]
        });
        let render = |datos: &Value, generales, editar| revision(
            "prueba", "productos.xlsx", datos, &Revision { categorias: vec![] },
            None, &HashMap::new(), GuiaIva { generales, editar },
        );
        assert!(requiere_tarifa_general(&datos));
        let html = render(&datos, Some(0), false);
        assert_eq!(html.matches(general).count(), 1);
        assert!(html.contains("3030 de 3030") && html.contains("Ninguna fila"));
        assert!(html.contains("Pide al administrador") && !html.contains("/empresas/parametros"));
        assert!(!html.contains("Confirmar e importar"));
        assert!(html.contains(r#"name="revalidar" value="1""#));
        assert!(render(&datos, Some(0), true).contains("Revisar tarifas de IVA"));
        assert!(render(&datos, Some(1), true).contains("Ya encuentro una tarifa"));
        assert!(render(&datos, None, true).contains("No pude comprobar"));
        datos["filas_invalidas"] = serde_json::json!(3029);
        datos["motivos"] = serde_json::json!({(general): 3028, "<script>": 1});
        let parcial = render(&datos, Some(2), true);
        assert!(parcial.contains("varias tarifas") && parcial.contains("IVA porcentaje"));
        assert!(parcial.contains("3028 filas") && parcial.contains("&lt;script&gt;"));
        assert!(parcial.contains("Confirmar e importar filas válidas"));
        assert!(parcial.contains("Volver a validar"));
        datos["version"] = serde_json::json!(4);
        let antigua = render(&datos, None, true);
        assert!(!antigua.contains("Confirmar e importar") && !antigua.contains("data-faustito-guia"));
    }

    #[test]
    fn personas_muestra_la_capacidad_de_excel_ampliada() {
        let html = inicio(Clase::Personas, &[], false);
        assert!(html.contains("64 MB y 1.048.575 filas"));
        assert!(html.contains(r#"data-importacion-max="67108864""#));
        let productos = inicio(Clase::Productos, &[], false);
        assert!(productos.contains(r#"data-importacion-max="4194304""#));
    }

    #[test]
    fn distingue_espera_revision_y_avance_de_importacion() {
        let mut tarea = Tarea {
            id: "04e69edf-a6d9-4a8a-81dd-a606dc535bc6".into(),
            archivo: "productos.xlsx".into(),
            estado: "pendiente".into(),
            total: 200,
            procesadas: 0,
            nuevas: 0,
            existentes: 0,
            omitidas: 0,
            ingresos: 0,
            error: None,
            creada: None,
            segundos_etapa: Some(120),
        };
        let html = historial(Clase::Productos, std::slice::from_ref(&tarea));
        assert!(html.contains("El archivo sigue en cola"));
        assert!(!html.contains("<progress"));

        tarea.estado = "preparando".into();
        let html = historial(Clase::Productos, std::slice::from_ref(&tarea));
        assert!(html.contains("<progress") && !html.contains("max="));

        tarea.estado = "por_confirmar".into();
        let html = historial(Clase::Productos, std::slice::from_ref(&tarea));
        assert!(html.contains("200 filas detectadas. Revisa el archivo antes de importar."));
        assert!(html.contains("Revisar y continuar"));
        assert!(!html.contains("<progress") && !html.contains("data-importaciones-activas"));

        tarea.estado = "procesando".into();
        tarea.procesadas = 50;
        let html = historial(Clase::Productos, &[tarea]);
        assert!(html.contains("25 %"));
        assert!(html.contains(r#"value="50" max="200""#));
    }
}
