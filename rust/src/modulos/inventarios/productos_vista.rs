use std::fmt::Write;

use serde_json::Value;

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
const GALERIA_JS: &str = r#"<script src="/producto-galeria.js?v=20261211" defer></script>"#;
const STOCK_JS: &str = r#"<script src="/verificar-producto.js" defer></script>"#;

pub(super) struct Acciones {
    alta: bool,
    editar: bool,
    importar: bool,
    leer: bool,
}

impl Acciones {
    pub(super) fn de(sesion: &Sesion) -> Self {
        Self {
            alta: sesion.cuenta.permiso(PERMISO, "escribir"),
            editar: sesion.cuenta.permiso(PERMISO, "actualizar"),
            importar: sesion.cuenta.usuario.administrador,
            leer: sesion.cuenta.permiso(PERMISO, "leer"),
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
    let mut acciones = String::from(
        r#"<a href="/inventarios/productos/verificar" class="btn btn-outline-primary" data-verificar-producto><i class="bi bi-boxes" aria-hidden="true"></i> Verificar existencias</a>"#,
    );
    if permisos.importar {
        acciones.push_str(r#"<a href="/configuraciones/importaciones/productos" class="btn btn-outline-primary"><i class="bi bi-upload" aria-hidden="true"></i> Importar productos</a>"#);
    }
    if permisos.alta {
        acciones.push_str(r#"<a href="/inventarios/productos/crear" data-ajax-open="Nuevo producto o servicio" class="btn btn-primary"><i class="bi bi-plus-lg" aria-hidden="true"></i> Nuevo producto</a>"#);
    }
    let mut html = cabecera("Productos y servicios", "bi-box-seam", false, &acciones);
    let filtro = |k: &str| q.get(k).map(String::as_str).unwrap_or("");
    let activo = match filtro("activo") {
        "1" | "true" => "1",
        "0" | "false" => "0",
        _ => "",
    };
    write!(html, r#"<div class="card clientes-directorio" data-ajax-list data-ajax-listado-productos>
        <form method="get" action="{RUTA}" class="row g-3 align-items-end p-3 m-0 border-bottom" data-ajax-search>
        <div class="col-12 col-md-5"><label class="form-label" for="producto-buscar">Buscar</label>
        <input class="form-control" id="producto-buscar" name="q" value="{}" maxlength="120" data-ajax-busqueda-en-vivo placeholder="Nombre, código, código de barras o QR"></div>
        <div class="col-6 col-md-2"><label class="form-label" for="producto-activo">Estado</label>
        <select class="form-select" id="producto-activo" name="activo">{}{}{}</select></div>
        <div class="col-6 col-md-2"><label class="form-label" for="producto-vence">Vence hasta</label>
        <input class="form-control" type="date" id="producto-vence" name="vencimiento_hasta" value="{}"></div>
        <div class="col-auto d-flex gap-2"><button class="btn btn-primary"><i class="bi bi-search" aria-hidden="true"></i> Buscar</button>
        <a href="{RUTA}" class="btn btn-outline-secondary" data-ajax-list-link>Limpiar</a></div></form>
        {tabla}</div>"#,
        e(filtro("q")), opcion("", "Todos", activo, ""), opcion("1", "Activos", activo, ""),
        opcion("0", "Inactivos", activo, ""), e(filtro("vencimiento_hasta"))).unwrap();
    html.push_str(&dialogo_existencias());
    html.push_str(STOCK_JS);
    html.push_str(GALERIA_JS);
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
        <tr><th scope="col">Producto</th><th scope="col">Categoría</th><th scope="col">Unidad</th><th scope="col">Existencia en sucursal</th>
        <th scope="col">Stock mínimo</th><th scope="col">Vencimiento</th><th scope="col">Estado</th>
        <th scope="col">Creación</th><th scope="col">Última modificación</th><th scope="col" class="text-end">Acciones</th></tr></thead><tbody>"#,
    );
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="10" class="text-center clientes-vacio">No hay productos para esta búsqueda.</td></tr>"#);
    }
    for p in filas {
        let id = entero(&p["id"]).unwrap_or_default();
        let codigo = texto(p, "codigo");
        let nombre = texto(p, "nombre");
        let consulta = format!("{RUTA}/verificar?producto={id}");
        let etiqueta = e(&format!("{codigo} · {nombre}"));
        let portada = entero(&p["portada"]).map_or_else(|| String::from(r#"<span class="clientes-icono" aria-hidden="true"><i class="bi bi-box-seam"></i></span>"#), |imagen|
            format!(r#"<img class="rounded border object-fit-cover" width="44" height="44" loading="lazy" alt="" src="{RUTA}/{id}/imagenes/{imagen}">"#));
        let barras = texto(p, "codigo_barras");
        let referencia = if barras.is_empty() {
            e(codigo)
        } else {
            e(&format!("{codigo} · {barras}"))
        };
        write!(html, r#"<tr><th scope="row"><div class="d-flex align-items-center gap-2">{portada}<div>
        <a href="{RUTA}/{id}" class="fw-semibold text-decoration-none">{}</a>
        <div class="small text-body-secondary">{}</div></div></div></th><td>{}</td><td>{}</td><td>"#,
            e(nombre), referencia, mostrado(p, "categoria"), mostrado(p, "unidad")).unwrap();
        if p["tipo_producto"] == "producto" {
            write!(html, r#"<a href="{consulta}" data-verificar-producto="{id}" data-producto-etiqueta="{etiqueta}">{}</a>"#,
                stock(entero(&p["existencia_sucursal"]).unwrap_or_default())).unwrap();
        } else {
            html.push_str("—");
        }
        write!(html, r#"</td><td class="text-nowrap">{}</td><td class="text-nowrap">{}</td><td>{}</td>
            <td>{}</td><td>{}</td><td><div class="d-flex flex-wrap gap-1 justify-content-end">
            <a href="{RUTA}/{id}" title="Ver ficha" aria-label="Ver ficha" class="btn btn-sm btn-outline-primary"><i class="bi bi-eye" aria-hidden="true"></i></a>
            <a href="{RUTA}/{id}/historial" title="Historial" aria-label="Historial" class="btn btn-sm btn-outline-secondary"><i class="bi bi-clock-history" aria-hidden="true"></i></a>"#,
            stock(entero(&p["stock_minimo"]).unwrap_or_default()), fecha_corta(p, "fecha_vencimiento"), insignia(p),
            auditoria(p, "creado_por", "created_at"), auditoria(p, "modificado_por", "updated_at")).unwrap();
        if permisos.editar {
            write!(html, r#"<a href="{RUTA}/{id}/editar" title="Editar" aria-label="Editar" data-ajax-open="Editar producto"
                class="btn btn-sm btn-outline-primary"><i class="bi bi-pencil" aria-hidden="true"></i></a>"#).unwrap();
        }
        html.push_str("</div></td></tr>");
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

fn auditoria(ficha: &Value, usuario: &str, fecha: &str) -> String {
    format!(
        r#"{}<small class="d-block text-body-secondary">{}</small>"#,
        mostrado(ficha, usuario),
        fecha_corta(ficha, fecha)
    )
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

fn input(html: &mut String, ficha: &Value, clave: &str, label: &str, tipo: &str, atributos: &str) {
    let valor = datos::presentar_valor(&ficha[clave]);
    write!(html, r#"<div class="col"><label class="form-label" for="f-{clave}">{label}</label>
        <input class="form-control" id="f-{clave}" name="{clave}" type="{tipo}" value="{}"{atributos}></div>"#, e(&valor)).unwrap();
}

fn relacion(
    html: &mut String,
    db: &mut Conexion,
    empresa: u64,
    p: &Value,
    campo: &str,
    tabla: &str,
    label: &str,
) -> Result<(), Error> {
    let actual = entero(&p[campo]).unwrap_or_default();
    let casilla = if campo == "id_categoria" {
        "id_plantilla_contable"
    } else {
        "NULL"
    };
    let filas: Vec<(u64, String, bool, Option<u64>)> = db.exec(
        format!(
            "SELECT id,nombre,activo,{casilla} FROM {tabla}
        WHERE id_empresa=? AND (activo=TRUE OR id=?) ORDER BY nombre,id"
        ),
        (empresa, actual),
    )?;
    write!(html, r#"<div class="col"><label class="form-label" for="f-{campo}">{label}</label><select class="form-select" id="f-{campo}" name="{campo}">{}"#,
        opcion("", "Selecciona", &datos::presentar_valor(&p[campo]), "")).unwrap();
    for (id, nombre, activo, plantilla) in filas {
        let texto = if activo {
            nombre
        } else {
            format!("{nombre} (inactiva)")
        };
        let atributo = if plantilla.is_some() {
            r#" data-producto-hereda="1""#
        } else {
            ""
        };
        html.push_str(&opcion(
            &id.to_string(),
            &texto,
            &actual.to_string(),
            atributo,
        ));
    }
    html.push_str("</select></div>");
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
    let mut html = cabecera(titulo, "bi-box-seam", true, "");
    write!(html, r#"<form method="post" action="{accion}" class="card clientes-directorio" data-ajax-form data-ajax-action
        data-ajax-archivos-json data-ajax-destino="{volver}"><div class="card-body">"#).unwrap();
    let mut cuerpo = String::from(r#"<div class="row row-cols-1 row-cols-md-3 g-3">"#);
    let atributos = if id.is_some() {
        " required maxlength=\"60\" readonly"
    } else {
        " required maxlength=\"60\""
    };
    input(&mut cuerpo, p, "codigo", "Código", "text", atributos);
    input(
        &mut cuerpo,
        p,
        "nombre",
        "Nombre",
        "text",
        " required maxlength=\"255\" autofocus",
    );
    cuerpo.push_str(
        r#"<div class="col"><label for="f-tipo_producto" class="form-label">Tipo</label>
        <select name="tipo_producto" id="f-tipo_producto" class="form-select">"#,
    );
    for &(valor, etiqueta) in datos::TIPOS {
        cuerpo.push_str(&opcion(valor, etiqueta, texto(p, "tipo_producto"), ""));
    }
    cuerpo.push_str("</select></div>");
    for &(campo, _, tabla, label) in datos::RELACIONES {
        relacion(&mut cuerpo, db, empresa, p, campo, tabla, label)?;
    }
    input(
        &mut cuerpo,
        p,
        "unidad",
        "Unidad de medida (texto)",
        "text",
        " maxlength=\"30\" placeholder=\"Para productos sin unidad de catálogo\"",
    );
    input(
        &mut cuerpo,
        p,
        "marca",
        "Marca (texto)",
        "text",
        " maxlength=\"100\"",
    );
    input(
        &mut cuerpo,
        p,
        "codigo_barras",
        "Código de barras",
        "text",
        " maxlength=\"80\"",
    );
    input(
        &mut cuerpo,
        p,
        "modelo",
        "Modelo",
        "text",
        " maxlength=\"100\"",
    );
    let minimo = entero(&p["stock_minimo"]).unwrap_or_default();
    write!(cuerpo, r#"<div class="col"><label class="form-label" for="f-stock_minimo">Stock mínimo</label>
        <input class="form-control" id="f-stock_minimo" name="stock_minimo" type="number" min="0" max="1000000" step="0.001" value="{}"></div>"#,
        format_args!("{}.{:03}", minimo / 1000, minimo % 1000)).unwrap();
    let activo = if bandera(&p["activo"]) == Some(true) {
        "1"
    } else {
        "0"
    };
    write!(cuerpo, r#"<div class="col"><label for="f-activo" class="form-label">Estado</label><select name="activo" id="f-activo" class="form-select">{}{}</select></div></div>
        <div class="mt-3"><label class="form-label" for="f-descripcion">Descripción</label><textarea class="form-control" id="f-descripcion" name="descripcion" maxlength="500" rows="3">{}</textarea></div>"#,
        opcion("1", "Activo", activo, ""), opcion("0", "Inactivo", activo, ""), e(texto(p, "descripcion"))).unwrap();
    seccion(&mut html, "General", &cuerpo);

    let plantilla = p["plantilla_contable"].as_str();
    let modelos = if let Some(plantilla) = plantilla {
        format!(
            "La categoría actual usa la plantilla {}. El sistema aplica la plantilla de la categoría seleccionada al guardar.",
            e(plantilla)
        )
    } else {
        "Si la categoría tiene una plantilla contable, se aplicarán sus cuentas al guardar.".into()
    };
    let mut cuerpo = format!(
        r#"<p class="small text-body-secondary">{modelos}</p><div class="row row-cols-1 row-cols-md-3 g-3">"#
    );
    let todas = cuentas_disponibles(db, empresa)?;
    for &(rol, etiqueta, clase) in &CUENTAS_PRODUCTO {
        let actual = if plantilla.is_some() {
            String::new()
        } else {
            datos::presentar_valor(&p["cuentas"][rol])
        };
        write!(
            cuerpo,
            r#"<div class="col"><label class="form-label" for="f-cuenta-{rol}">{etiqueta}</label>
            <select class="form-select" id="f-cuenta-{rol}" name="cuentas[{rol}]">{}"#,
            opcion("", "Selecciona una cuenta", &actual, "")
        )
        .unwrap();
        for (id, codigo, nombre, clase_cuenta, activa) in &todas {
            if clase_cuenta == clase && (*activa || id.to_string() == actual) {
                cuerpo.push_str(&opcion(
                    &id.to_string(),
                    &format!("{codigo} · {nombre}"),
                    &actual,
                    "",
                ));
            }
        }
        cuerpo.push_str("</select></div>");
    }
    cuerpo.push_str("</div>");
    seccion(&mut html, "Cuentas contables", &cuerpo);

    let mut cuerpo = String::from(r#"<div class="row row-cols-1 row-cols-md-3 g-3">"#);
    for &(clave, etiqueta, precision, maximo) in datos::PRECIOS {
        input(
            &mut cuerpo,
            p,
            clave,
            etiqueta,
            "number",
            &format!(
                r#" min="0" max="{maximo}" step="{}""#,
                10_f64.powi(-(precision as i32))
            ),
        );
    }
    let actual = datos::presentar_valor(&p["iva_codigo"]);
    write!(
        cuerpo,
        r#"<div class="col"><label for="f-iva_codigo" class="form-label">IVA</label>
        <select name="iva_codigo" id="f-iva_codigo" class="form-select">{}"#,
        opcion("", "Sin tarifa asignada", &actual, "")
    )
    .unwrap();
    for &(tarifa, etiqueta) in datos::IVA {
        cuerpo.push_str(&opcion(&tarifa.to_string(), etiqueta, &actual, ""));
    }
    cuerpo.push_str("</select></div></div>");
    seccion(&mut html, "Precios y costos", &cuerpo);

    let referencias = e(&galeria::referencias(fotos, id.unwrap_or_default()).to_string());
    let version = galeria::version(fotos);
    let orden = json_orden(fotos);
    let maximo = galeria::MAX_BYTES;
    seccion(
        &mut html,
        "Imágenes",
        &format!(
            r#"<div data-galeria-producto data-imagenes="{referencias}">
        <input name="orden_fotos" type="hidden" value="{orden}"><input name="version_fotos" type="hidden" value="{version}">
        <div class="producto-galeria-zona p-3 border rounded mb-3" data-galeria-zona>
        <label for="producto-imagenes" class="form-label">Imágenes del producto <span data-galeria-contador></span></label>
        <input id="producto-imagenes" class="form-control" type="file" name="imagenes[]" multiple accept="image/jpeg,image/png,image/webp" data-adjunto-max="{maximo}">
        <div class="form-text">Arrastra imágenes o elige archivos JPG, PNG o WebP. Hasta 8 imágenes de 3 MB cada una. La primera será la portada.</div></div>
        <p data-galeria-estado role="status" hidden></p><ul class="producto-galeria-lista list-unstyled" data-galeria-lista></ul></div>"#
        ),
    );

    let mut cuerpo = String::from(r#"<div class="row row-cols-1 row-cols-md-3 g-3">"#);
    input(
        &mut cuerpo,
        p,
        "fecha_vencimiento",
        "Fecha de vencimiento",
        "date",
        " min=\"1900-01-01\"",
    );
    for &(clave, etiqueta, maximo) in &datos::TEXTOS[4..] {
        input(
            &mut cuerpo,
            p,
            clave,
            etiqueta,
            if clave == "ficha_tecnica_url" {
                "url"
            } else {
                "text"
            },
            &format!(" maxlength=\"{maximo}\""),
        );
    }
    cuerpo.push_str("</div>");
    seccion(&mut html, "Documentación y trazabilidad", &cuerpo);
    write!(
        html,
        r#"</div><div class="card-footer d-flex justify-content-end gap-2">
        <a href="{volver}" class="btn btn-outline-secondary" data-ajax-close>Cancelar</a>
        <button class="btn btn-primary">Guardar producto</button></div></form>{GALERIA_JS}{FIN}"#
    )
    .unwrap();
    Ok(html)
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
        write!(acciones, r#"<a href="{RUTA}/{id}/editar" class="btn btn-primary" data-ajax-open="Editar producto"><i class="bi bi-pencil" aria-hidden="true"></i> Editar</a>"#).unwrap();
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
    write!(html, r#"<div class="card clientes-directorio" data-ajax-list><div data-ajax-resultados><div class="card-body">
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
    html.push_str("</div></div></div>");
    html.push_str(&dialogo_existencias());
    html.push_str(STOCK_JS);
    html.push_str(GALERIA_JS);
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
        r#"<form method="get" action="{RUTA}/verificar" class="row g-2 align-items-end mb-3">
        <div class="col"><label class="form-label" for="stock-producto">Producto</label>
        <select id="stock-producto" class="form-select" name="producto" data-select2-url="{RUTA}/opciones/productos" data-placeholder="Busca por código o nombre" required>
        <option value=""></option>{opcion_actual}</select></div><div class="col-auto"><button class="btn btn-primary">Consultar</button></div></form>"#
    )
}

fn dialogo_existencias() -> String {
    format!(
        r#"<dialog class="cliente-dialog cliente-dialog-redisenado" aria-labelledby="titulo-stock" data-dialogo-verificar-producto>
        <div class="cliente-dialog-encabezado p-3 d-flex justify-content-between align-items-center">
        <h2 class="h5 mb-0" id="titulo-stock">Verificar existencias</h2><form method="dialog"><button class="btn-close" aria-label="Cerrar"></button></form></div>
        <div class="p-3">{}<div data-verificar-resultado aria-live="polite"></div></div></dialog>"#,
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
    for (_, modulo, numero, fecha, anulado, cantidad) in movimientos.iter().take(25) {
        let estado = if *anulado { "Anulado" } else { "Vigente" };
        write!(
            tabla,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{estado}</td><td>{}</td></tr>",
            e(fecha),
            e(numero),
            e(modulo),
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
