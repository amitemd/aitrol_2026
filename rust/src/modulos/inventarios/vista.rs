use std::{collections::HashMap, fmt::Write};

use axum::http::StatusCode;
use mysql::{Params, Value};

use crate::{
    modulos::configuracion::{administracion::Error, importaciones::identificador},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    AJUSTES, MENU, MOVIMIENTOS, PERMISO, TRANSFERENCIAS,
    traslados::{Contexto, reversiones},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Seccion {
    Movimientos,
    Transferencias,
    Ajustes,
}

impl Seccion {
    pub fn presentacion(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Movimientos => ("Movimientos de inventario", PERMISO, PERMISO),
            Self::Transferencias => ("Transferencias", MENU, PERMISO),
            Self::Ajustes => (
                "Ajustes de inventario",
                "inventarios.ajustes.index",
                "inventarios.ajustes.index",
            ),
        }
    }

    pub(super) fn ruta(self) -> &'static str {
        match self {
            Self::Movimientos => MOVIMIENTOS,
            Self::Transferencias => TRANSFERENCIAS,
            Self::Ajustes => AJUSTES,
        }
    }
}

pub(super) const POR_PAGINA: u64 = 25;
pub(super) const OPERACIONES: &str = "FROM inv_operaciones o
    JOIN inv_productos p ON p.id_empresa=o.id_empresa AND p.id=o.id_producto
    JOIN inv_bodegas b ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega
    LEFT JOIN inv_bodegas d ON d.id_empresa=o.id_empresa AND d.id=o.id_bodega_destino
    LEFT JOIN inv_guias_remision g ON g.id_empresa=o.id_empresa AND g.id_operacion=o.id
    WHERE o.id_empresa=? AND (b.id_sucursal=? OR d.id_sucursal=?)";

pub(super) fn pagina(filtros: &HashMap<String, String>) -> Result<u64, Error> {
    match filtros.get("page") {
        None => Ok(1),
        Some(texto) => texto
            .parse()
            .ok()
            .filter(|pagina| (1..=100_000).contains(pagina))
            .ok_or(Error::Campo("page", "La página indicada no es válida.")),
    }
}

pub(super) fn filtro_id(
    filtros: &HashMap<String, String>,
    campo: &'static str,
) -> Result<Option<u64>, Error> {
    filtros
        .get(campo)
        .filter(|v| !v.is_empty())
        .map(|v| {
            v.parse()
                .ok()
                .filter(|id| (1..=i64::MAX as u64).contains(id))
                .ok_or(Error::Campo(campo, "Selecciona un registro válido."))
        })
        .transpose()
}

pub(super) fn fecha<'a>(
    filtros: &'a HashMap<String, String>,
    campo: &'static str,
    defecto: &'a str,
) -> Result<&'a str, Error> {
    let valor = filtros
        .get(campo)
        .filter(|v| !v.is_empty())
        .map(String::as_str)
        .unwrap_or(defecto);
    if !aitrol::fiscal::fecha_iso_valida(valor) {
        return Err(Error::Campo(campo, "Ingresa una fecha válida."));
    }
    Ok(valor)
}

pub(super) fn cantidad(valor: u64, escala: u64, precision: usize) -> String {
    format!("{}.{:0precision$}", valor / escala, valor % escala)
}

pub(super) fn tipo(tipo: &str, retorno: Option<u64>) -> &str {
    match tipo {
        "transferencia" if retorno.is_some() => "Reversión",
        "transferencia" => "Transferencia",
        "entrada" => "Entrada",
        "salida" => "Salida",
        "ajuste_entrada" => "Ajuste de entrada",
        "ajuste_salida" => "Ajuste de salida",
        _ => tipo,
    }
}

fn recepcion(estado: Option<&str>) -> &str {
    match estado {
        Some("conforme") => "Recibida conforme",
        Some("con_novedades") => "Recibida con novedades",
        _ => "Pendiente de recepción",
    }
}

fn guia(numero: Option<&str>, estado: Option<&str>) -> String {
    match (numero, estado) {
        (Some(numero), Some(estado)) => format!("{numero} · {}", super::guias::estado_sri(estado)),
        (None, Some(estado)) => super::guias::estado_sri(estado).to_owned(),
        (Some(numero), None) => numero.to_owned(),
        _ => "Sin número de guía".into(),
    }
}

pub(super) fn indice(
    db: &mut Conexion,
    contexto: Contexto,
    filtros: &HashMap<String, String>,
    periodo: u16,
    seccion: Seccion,
    puede_crear: bool,
) -> Result<(String, String), Error> {
    let solo_traslados = seccion == Seccion::Transferencias;
    let q = filtros.get("q").map(|v| v.trim()).unwrap_or_default();
    if q.chars().count() > 120 || q.contains('\0') {
        return Err(Error::Campo("q", "Ingresa hasta 120 caracteres."));
    }
    let inicio = format!("{periodo}-01-01");
    let fin = format!("{periodo}-12-31");
    let desde = fecha(filtros, "desde", &inicio)?.max(&inicio);
    let hasta = fecha(filtros, "hasta", &fin)?.min(&fin);
    let pagina = pagina(filtros)?;
    let estado_guia = filtros.get("estado_guia").map(String::as_str).unwrap_or("");
    let mut sql = format!("SELECT o.id,o.tipo,CONCAT(p.codigo,' · ',p.nombre),b.nombre,d.nombre,
        o.cantidad,o.estado_recepcion,o.created_at,o.id_traslado_original,g.numero_sri,g.estado_sri,
        (SELECT COALESCE(SUM(r.cantidad),0) FROM inv_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_traslado_original=o.id)
        {OPERACIONES} AND CAST(o.created_at AS DATE) BETWEEN CAST(? AS DATE) AND CAST(? AS DATE)");
    let mut params = vec![
        contexto.empresa.into(),
        contexto.sucursal.into(),
        contexto.sucursal.into(),
        desde.into(),
        hasta.into(),
    ];
    if seccion == Seccion::Ajustes {
        sql.push_str(" AND o.tipo IN ('ajuste_entrada','ajuste_salida')");
    }
    if solo_traslados {
        sql.push_str(" AND o.tipo='transferencia'");
        match estado_guia {
            "" => {}
            "CON_GUIA" => sql.push_str(" AND g.numero_sri IS NOT NULL"),
            "SIN_GUIA" => sql.push_str(" AND g.id IS NULL"),
            "BORRADOR" => sql.push_str(" AND g.id IS NOT NULL AND g.estado_sri IS NULL"),
            otro if otro.len() <= 32
                && otro.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') =>
            {
                sql.push_str(" AND g.estado_sri=?");
                params.push(otro.into());
            }
            _ => {
                return Err(Error::Campo(
                    "estado_guia",
                    "Selecciona un estado de guía válido.",
                ));
            }
        }
    }
    if let Some(producto) = filtro_id(filtros, "id_producto")? {
        sql.push_str(" AND o.id_producto=?");
        params.push(producto.into());
    }
    if let Some(bodega) = filtro_id(filtros, "id_bodega")? {
        sql.push_str(" AND (o.id_bodega=? OR o.id_bodega_destino=?)");
        params.extend([Value::from(bodega), Value::from(bodega)]);
    }
    if !q.is_empty() {
        let patron = Value::from(format!("%{}%", q.to_lowercase()));
        sql.push_str(
            " AND (LOWER(p.codigo) LIKE ? OR LOWER(p.nombre) LIKE ? OR LOWER(b.nombre) LIKE ?",
        );
        params.extend([patron.clone(), patron.clone(), patron.clone()]);
        if solo_traslados {
            sql.push_str(" OR LOWER(d.nombre) LIKE ? OR LOWER(o.referencia) LIKE ? OR g.numero_sri LIKE ? OR g.clave_acceso=?");
            params.extend([patron.clone(), patron.clone(), patron, q.into()]);
            if let Some(id) = q.parse::<u64>().ok().filter(|id| *id <= i64::MAX as u64) {
                sql.push_str(" OR o.id=?");
                params.push(id.into());
            }
        }
        sql.push(')');
    }
    sql.push_str(" ORDER BY o.id DESC LIMIT ? OFFSET ?");
    params.extend([
        Value::from(POR_PAGINA + 1),
        Value::from((pagina - 1) * POR_PAGINA),
    ]);
    type Fila = (
        u64,
        String,
        String,
        String,
        Option<String>,
        u64,
        Option<String>,
        String,
        Option<u64>,
        Option<String>,
        Option<String>,
        u64,
    );
    let filas: Vec<Fila> = db.exec(sql, Params::Positional(params))?;
    let mas = filas.len() > POR_PAGINA as usize;
    let ruta = seccion.ruta();
    let detalle = if seccion == Seccion::Ajustes {
        AJUSTES
    } else {
        MOVIMIENTOS
    };
    let (titulo, _, _) = seccion.presentacion();
    let mut html = format!(
        r#"<div class="container-fluid py-3"><div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-3"><h1 class="h3 mb-0">{titulo}</h1><div class="d-flex flex-wrap gap-2">"#
    );
    if solo_traslados {
        write!(
            html,
            r#"<a class="btn btn-outline-secondary" href="{MOVIMIENTOS}">Todos los movimientos</a>"#
        )
        .unwrap();
    } else if seccion == Seccion::Movimientos {
        write!(
            html,
            r#"<a class="btn btn-outline-secondary" href="{TRANSFERENCIAS}">Transferencias</a>"#
        )
        .unwrap();
    }
    if puede_crear {
        match seccion {
            Seccion::Ajustes => write!(html,r#"<a class="btn btn-primary" href="{AJUSTES}/crear?tipo=ajuste_entrada">Ajuste de entrada</a><a class="btn btn-outline-primary" href="{AJUSTES}/crear?tipo=ajuste_salida">Ajuste de salida</a>"#).unwrap(),
            Seccion::Movimientos => write!(html,r#"<a class="btn btn-primary" href="{MOVIMIENTOS}/crear?tipo=entrada">Nueva entrada</a><a class="btn btn-outline-primary" href="{MOVIMIENTOS}/crear?tipo=salida">Nueva salida</a><a class="btn btn-outline-primary" href="{MOVIMIENTOS}/crear?tipo=transferencia">Nueva transferencia</a>"#).unwrap(),
            Seccion::Transferencias => write!(html,r#"<a class="btn btn-primary" href="{MOVIMIENTOS}/crear?tipo=transferencia">Nueva transferencia</a>"#).unwrap(),
        }
    }
    write!(html, r#"</div></div><div class="card mb-3"><div class="card-body"><form class="row g-2 align-items-end" action="{ruta}" method="get" data-inventario-filtros>
        <label class="col-auto flex-grow-1">Buscar<input class="form-control" type="search" name="q" value="{}" maxlength="120" placeholder="Producto, bodega o referencia"></label>
        <label class="col-auto">Desde<input class="form-control" type="date" name="desde" value="{}"></label>
        <label class="col-auto">Hasta<input class="form-control" type="date" name="hasta" value="{}"></label>"#,
        e(q), e(desde), e(hasta)).unwrap();
    if solo_traslados {
        html.push_str(r#"<label class="col-auto">Guía de remisión<select name="estado_guia" class="form-select">"#);
        for (valor, etiqueta) in [
            ("", "Todas"),
            ("CON_GUIA", "Con número"),
            ("SIN_GUIA", "Sin guía"),
            ("BORRADOR", "Borrador"),
            ("PENDIENTE_FIRMA", "Pendiente de firma"),
            ("AUTORIZADO", "Autorizada"),
            ("ANULADA_INTERNA", "Anulada internamente"),
        ] {
            let seleccionado = if estado_guia == valor {
                " selected"
            } else {
                ""
            };
            write!(
                html,
                r#"<option value="{valor}"{seleccionado}>{etiqueta}</option>"#
            )
            .unwrap();
        }
        html.push_str("</select></label>");
    }
    let ajustes = seccion == Seccion::Ajustes;
    html.push_str(&super::consultas::campos_filtro(db,contexto,if ajustes { AJUSTES } else { MOVIMIENTOS },
        filtro_id(filtros,"id_producto")?,filtro_id(filtros,"id_bodega")?,!ajustes)?);
    write!(html, r#"<div class="col-auto"><button class="btn btn-primary">Filtrar</button> <a href="{ruta}" class="btn btn-outline-secondary">Limpiar</a></div>
        </form></div></div>"#).unwrap();
    let encabezado = html;
    let mut html = String::from(r#"<div class="card" data-inventario-tabla><div class="table-responsive"><table class="table table-hover mb-0"><thead><tr>
        <th>Movimiento</th><th>Fecha</th><th>Producto</th><th>Origen</th><th>Destino</th><th class="text-end">Cantidad</th><th>Recepción</th><th>Guía</th></tr></thead><tbody>"#);
    if filas.is_empty() {
        html.push_str(r#"<tr><td colspan="8" class="text-body-secondary py-4 text-center">No hay movimientos para estos filtros.</td></tr>"#);
    }
    for (
        id,
        clase,
        producto,
        origen,
        destino,
        unidades,
        estado,
        fecha,
        retorno,
        numero,
        sri,
        devueltas,
    ) in filas.into_iter().take(POR_PAGINA as usize)
    {
        let estado = if clase != "transferencia" {
            "—"
        } else if devueltas >= unidades {
            "Revertida"
        } else {
            recepcion(estado.as_deref())
        };
        let guia = if clase != "transferencia" {
            "—".into()
        } else {
            guia(numero.as_deref(), sri.as_deref())
        };
        write!(
            html,
            r#"<tr><td><a href="{detalle}/{id}">{} #{id}</a></td><td>{}</td><td>{}</td><td>{}</td>
            <td>{}</td><td class="text-end">{}</td><td>{}</td><td>{}</td></tr>"#,
            e(tipo(&clase, retorno)),
            e(&fecha),
            e(&producto),
            e(&origen),
            e(destino.as_deref().unwrap_or("—")),
            cantidad(unidades, 1000, 3),
            e(estado),
            e(&guia)
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div>");
    if pagina > 1 || mas {
        html.push_str(
            r#"<nav class="card-footer d-flex gap-2" aria-label="Páginas de movimientos">"#,
        );
        for (mostrar, otra, etiqueta) in [
            (pagina > 1, pagina - 1, "Anterior"),
            (mas, pagina + 1, "Siguiente"),
        ] {
            if mostrar {
                let consulta: String = filtros
                    .iter()
                    .filter(|(k, _)| *k != "page")
                    .map(|(k, v)| format!("&{}={}", url(k), url(v)))
                    .collect();
                write!(html, r#"<a class="btn btn-outline-secondary btn-sm" href="{ruta}?page={otra}{}">{etiqueta}</a>"#, e(&consulta)).unwrap();
            }
        }
        html.push_str("</nav>");
    }
    html.push_str("</div>");
    Ok((encabezado, html))
}

pub(super) fn url(texto: &str) -> String {
    texto
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn selector(campo: &str, etiqueta: &str, catalogo: &str, requerido: bool) -> String {
    selector_en(MOVIMIENTOS,campo,etiqueta,catalogo,requerido)
}

fn selector_en(ruta:&str,campo:&str,etiqueta:&str,catalogo:&str,requerido:bool)->String {
    let requerido = if requerido { " required" } else { "" };
    format!(
        r#"<label class="col-md-6">{etiqueta}<select class="form-select" name="{campo}"{requerido}
        data-select2-min="0" data-select2-placeholder="Buscar y seleccionar" data-select2-url="{ruta}/opciones/{catalogo}">
        <option value=""></option></select></label>"#
    )
}

pub(super) fn crear_directo(tipo:&str,ajuste:bool)->Result<String,Error>{
    let titulo=match(tipo,ajuste){("entrada",false)=>"Nueva entrada de inventario",("salida",false)=>"Nueva salida de inventario",("ajuste_entrada",true)=>"Ajuste de entrada",("ajuste_salida",true)=>"Ajuste de salida",_=>return Err(Error::Campo("tipo","Selecciona un tipo de movimiento válido."))};
    let ruta=if ajuste{AJUSTES}else{MOVIMIENTOS};
    let clave=identificador().ok_or(Error::Base)?;
    let mut html=format!(r#"<div class="container-fluid py-3"><a href="{ruta}">Volver al listado</a><h1 class="h3 mt-3">{titulo}</h1><div class="card"><div class="card-body"><form class="row g-3" action="{ruta}" method="post"><input type="hidden" name="tipo" value="{tipo}"><input type="hidden" name="clave_operacion" value="{clave}">"#);
    html.push_str(&selector_en(ruta,"id_producto","Producto","productos",true));
    html.push_str(&selector_en(ruta,"id_bodega","Bodega","bodegas",true));
    html.push_str(r#"<label class="col-md-6">Cantidad<input class="form-control" type="number" name="cantidad" min="0.001" max="1000000" step="0.001" required></label>"#);
    if matches!(tipo,"entrada"|"ajuste_entrada") {
        let requerido=if tipo=="entrada"{"required"}else{"placeholder=\"Costo promedio de la bodega\""};
        write!(html,r#"<label class="col-md-6">Costo unitario USD<input class="form-control" type="number" name="costo_unitario" min="0" max="100000" step="0.0001" {requerido}></label>"#).unwrap();
    }
    html.push_str(r#"<label class="col-md-6">Motivo<input class="form-control" name="motivo" maxlength="250" required></label><label class="col-md-6">Referencia opcional<input class="form-control" name="referencia" maxlength="120"></label><div class="col-12"><button class="btn btn-primary">Registrar movimiento</button></div></form></div></div></div>"#);
    Ok(html)
}

pub(super) fn crear(contabilidad: bool) -> Result<String, Error> {
    let clave = identificador().ok_or(Error::Base)?;
    let mut html = format!(
        r#"<div class="container-fluid py-3"><a href="{TRANSFERENCIAS}">Volver a Transferencias</a>
        <h1 class="h3 mt-3">Nueva transferencia</h1><div class="card"><div class="card-body">
        <form class="row g-3" action="{MOVIMIENTOS}" method="post">
        <input type="hidden" name="tipo" value="transferencia"><input type="hidden" name="clave_operacion" value="{clave}">"#
    );
    html.push_str(&selector("id_producto", "Producto", "productos", true));
    html.push_str(r#"<label class="col-md-6">Cantidad<input type="number" class="form-control" name="cantidad" min="0.001" step="0.001" max="1000000" required></label>"#);
    html.push_str(&selector("id_bodega", "Bodega de origen", "bodegas", true));
    html.push_str(&selector(
        "id_bodega_destino",
        "Bodega de destino",
        "bodegas?toda_empresa=1",
        true,
    ));
    html.push_str(r#"<label class="col-md-6">Motivo<input class="form-control" name="motivo" required maxlength="250"></label>
        <label class="col-md-6">Referencia opcional<input class="form-control" name="referencia" maxlength="120"></label>"#);
    if contabilidad {
        html.push_str(r#"<div class="col-12"><details><summary>Registrar también un asiento contable</summary><div class="row g-3 mt-1">"#);
        html.push_str(&selector(
            "cuenta_origen",
            "Cuenta de origen",
            "cuentas",
            false,
        ));
        html.push_str(&selector(
            "cuenta_destino",
            "Cuenta de destino",
            "cuentas",
            false,
        ));
        html.push_str("</div></details></div>");
    }
    html.push_str(r#"<div class="col-12"><button class="btn btn-primary">Registrar transferencia</button></div></form></div></div></div>"#);
    Ok(html)
}

pub(super) fn detalle(
    db: &mut Conexion,
    contexto: Contexto,
    id: u64,
    recibir: bool,
    revertir: bool,
    ver_contabilidad: bool,
    generar_guia: bool,
) -> Result<String, Error> {
    type Fila = (
        String,
        String,
        String,
        Option<String>,
        u64,
        u64,
        String,
        Option<String>,
        String,
        Option<u64>,
        Option<u64>,
    );
    let (clase, producto, origen, destino, unidades, costo, motivo, referencia, fecha, original, sucursal_destino): Fila = db
        .exec_first(format!("SELECT o.tipo,CONCAT(p.codigo,' · ',p.nombre),b.nombre,d.nombre,o.cantidad,o.costo_unitario,
            o.motivo,o.referencia,o.created_at,o.id_traslado_original,d.id_sucursal {OPERACIONES} AND o.id=?"),
            (contexto.empresa, contexto.sucursal, contexto.sucursal, id))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let mut html = format!(
        r#"<div class="container-fluid py-3"><a href="{MOVIMIENTOS}">Volver a Movimientos</a> · <a href="{TRANSFERENCIAS}">Transferencias</a>
        <h1 class="h3 mt-3">{} #{id}</h1><div class="card"><div class="card-body"><dl class="row mb-0">"#,
        e(tipo(&clase, original))
    );
    for (etiqueta, valor) in [
        ("Producto", producto),
        ("Fecha", fecha),
        ("Origen", origen),
        ("Destino", destino.unwrap_or_else(|| "—".into())),
        ("Cantidad", cantidad(unidades, 1000, 3)),
        ("Costo unitario USD", cantidad(costo, 10000, 4)),
        ("Motivo", motivo),
        ("Referencia", referencia.unwrap_or_else(|| "—".into())),
    ] {
        write!(
            html,
            r#"<dt class="col-sm-4">{etiqueta}</dt><dd class="col-sm-8">{}</dd>"#,
            e(&valor)
        )
        .unwrap();
    }
    if let Some(original) = original {
        write!(html, r#"<dt class="col-sm-4">Traslado original</dt><dd class="col-sm-8"><a href="{MOVIMIENTOS}/{original}">#{original}</a></dd>"#).unwrap();
    }
    html.push_str("</dl></div></div>");
    let kardex: Vec<(String, i64, u64, u64, u64)> = db.exec(
        "SELECT b.nombre,k.variacion,k.saldo_anterior,k.saldo,k.costo_promedio FROM inv_kardex k
         JOIN inv_bodegas b ON b.id_empresa=k.id_empresa AND b.id=k.id_bodega
         WHERE k.id_empresa=? AND k.id_operacion=? ORDER BY k.id",
        (contexto.empresa, id),
    )?;
    html.push_str(r#"<div class="card"><h2 class="card-header h5">Kárdex</h2><div class="table-responsive">
        <table class="table mb-0"><thead><tr><th>Bodega</th><th>Variación</th><th>Saldo anterior</th><th>Saldo</th><th>Costo promedio USD</th></tr></thead><tbody>"#);
    for (bodega, variacion, anterior, saldo, promedio) in kardex {
        let signo = if variacion < 0 { "−" } else { "+" };
        write!(
            html,
            "<tr><td>{}</td><td>{signo}{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            e(&bodega),
            cantidad(variacion.unsigned_abs(), 1000, 3),
            cantidad(anterior, 1000, 3),
            cantidad(saldo, 1000, 3),
            cantidad(promedio, 10000, 4)
        )
        .unwrap();
    }
    html.push_str("</tbody></table></div></div>");
    if ver_contabilidad {
        if let Some((asiento, numero, total)) = db.exec_first::<(u64, u64, u64), _>(
            "SELECT id,numero,total FROM co_asientos WHERE id_empresa=? AND origen='inventario.movimiento' AND id_origen=?",
            (contexto.empresa,id))? {
            write!(html, r#"<div class="card"><div class="card-body"><a href="/contabilidad/asientos/{asiento}">Asiento N.º {numero}</a> · USD {}</div></div>"#,
                cantidad(total, 100, 2)).unwrap();
        }
    }
    if clase == "transferencia" {
        trazabilidad(
            db,
            contexto,
            &mut html,
            id,
            unidades,
            recibir && sucursal_destino == Some(contexto.sucursal),
            revertir && original.is_none(),
            generar_guia,
        )?;
    }
    html.push_str("</div>");
    Ok(html)
}

fn trazabilidad(
    db: &mut Conexion,
    contexto: Contexto,
    html: &mut String,
    id: u64,
    unidades: u64,
    recibir: bool,
    revertir: bool,
    generar_guia: bool,
) -> Result<(), Error> {
    type Recepcion = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let (estado, observacion, fecha, usuario): Recepcion = db.exec_first("SELECT o.estado_recepcion,o.observacion_recepcion,o.recibido_at,u.name
        FROM inv_operaciones o LEFT JOIN users u ON u.id=o.id_receptor AND u.id_empresa=o.id_empresa WHERE o.id_empresa=? AND o.id=?",
        (contexto.empresa,id))?.ok_or(Error::Base)?;
    let devueltas = reversiones(db, contexto.empresa, id)?;
    let pendiente = unidades.saturating_sub(devueltas);
    let etiqueta = if pendiente == 0 && fecha.is_none() {
        "Revertida"
    } else {
        recepcion(estado.as_deref())
    };
    write!(html, r#"<div class="card"><h2 class="card-header h5">Recepción</h2><div class="card-body"><p>{}</p>"#, e(etiqueta)).unwrap();
    if let Some(fecha) = &fecha {
        write!(
            html,
            "<p>{} · {}</p>",
            e(fecha),
            e(usuario.as_deref().unwrap_or("Usuario sin identificar"))
        )
        .unwrap();
    }
    if let Some(observacion) = observacion {
        write!(html, "<p>{}</p>", e(&observacion)).unwrap();
    }
    if recibir && fecha.is_none() && pendiente > 0 {
        write!(html, r#"<form method="post" action="{MOVIMIENTOS}/{id}/recepcion" class="row g-2 align-items-end">
            <label class="col-md-4">Resultado<select name="estado_recepcion" class="form-select" required><option value="conforme">Conforme</option>
            <option value="con_novedades">Con novedades</option></select></label>
            <label class="col-md-5">Observación si hay novedades<input class="form-control" name="observacion_recepcion" maxlength="250"></label>
            <div class="col-auto"><button class="btn btn-primary">Confirmar recepción</button></div></form>"#).unwrap();
    }
    html.push_str("</div></div>");
    if let Some((numero, estado)) = db.exec_first::<(Option<String>, Option<String>), _>(
        "SELECT numero_sri,estado_sri FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=?", (contexto.empresa,id))? {
        let texto = if numero.is_none() && estado.is_none() { "Borrador".into() } else { guia(numero.as_deref(), estado.as_deref()) };
        write!(html, r#"<div class="card"><h2 class="card-header h5">Guía de remisión</h2><div class="card-body">
            <a href="{MOVIMIENTOS}/{id}/guia-remision">{}</a> ·
            <a href="{MOVIMIENTOS}/{id}/guia-remision/estado">Ver estado e historial</a></div></div>"#, e(&texto)).unwrap();
    } else if generar_guia && pendiente > 0 {
        write!(html,r#"<div class="card"><div class="card-body"><a href="{MOVIMIENTOS}/{id}/guia-remision">Generar guía de remisión</a></div></div>"#).unwrap();
    }
    if revertir || devueltas > 0 {
        write!(
            html,
            r#"<div class="card"><h2 class="card-header h5">Reversiones</h2><div class="card-body">
            <p>Revertido {} · Pendiente {}</p>"#,
            cantidad(devueltas, 1000, 3),
            cantidad(pendiente, 1000, 3)
        )
        .unwrap();
        let filas: Vec<(u64, u64, String)> = db.exec(
            "SELECT id,cantidad,motivo FROM inv_operaciones
            WHERE id_empresa=? AND id_traslado_original=? ORDER BY id",
            (contexto.empresa, id),
        )?;
        if !filas.is_empty() {
            html.push_str("<ul>");
            for (retorno, unidades, motivo) in filas {
                write!(html, r#"<li><a href="{MOVIMIENTOS}/{retorno}">Reversión #{retorno}</a> · {} · {}</li>"#,
                    cantidad(unidades, 1000, 3), e(&motivo)).unwrap();
            }
            html.push_str("</ul>");
        }
        if revertir && pendiente > 0 {
            let clave = identificador().ok_or(Error::Base)?;
            write!(html, r#"<form method="post" action="{MOVIMIENTOS}/{id}/reversion" class="row g-2 align-items-end">
                <input type="hidden" name="clave_operacion" value="{clave}">
                <label class="col-md-3">Alcance<select class="form-select" name="alcance" required><option value="total">Total del saldo</option>
                <option value="parcial">Parcial</option></select></label>
                <label class="col-md-3">Cantidad si es parcial<input class="form-control" name="cantidad" type="number" min="0.001" max="{}" step="0.001"></label>
                <label class="col-md-4">Motivo<input class="form-control" name="motivo" required maxlength="250"></label>
                <div class="col-auto"><button class="btn btn-outline-danger">Registrar reversión</button></div></form>"#, cantidad(pendiente, 1000, 3)).unwrap();
        }
        html.push_str("</div></div>");
    }
    Ok(())
}
