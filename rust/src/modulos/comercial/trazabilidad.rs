use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use super::{
    dominio::{Ambito, Detalle, Registro},
    mysql::referencias,
    vista::importe,
};
use crate::{
    modulos::panel::infraestructura::{Cuenta, existe},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

#[path = "diagrama_trazabilidad.rs"]
mod diagrama;

type Vinculado = (
    u64,
    String,
    String,
    String,
    u64,
    Option<String>,
    String,
    Option<u64>,
);
type Movimiento = (
    u64,
    u64,
    bool,
    String,
    u64,
    u64,
    Option<String>,
    String,
    String,
    String,
);
type Cobro = (
    u64,
    String,
    u64,
    bool,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    Option<u64>,
    String,
);
type Concepto = (String, u64, u64, Option<String>, Option<String>);

pub(super) fn pagina(
    db: &mut Conexion,
    ambito: &Ambito,
    registro: Registro,
    ruta: &str,
    detalle: &Detalle,
    cuenta: &Cuenta,
) -> mysql::Result<String> {
    let ver_asiento = cuenta.permiso("contabilidad.asientos.index", "leer");
    let ver_inventario = cuenta.permiso("inventarios.movimientos.index", "leer");
    let d = &detalle.documento;
    let empresa = ambito.empresa;
    let sucursal = ambito.sucursal;
    let (modulo, _) = registro.origen();
    let venta = matches!(registro, Registro::Venta);
    let titulo = if venta {
        "Trazabilidad de la factura"
    } else {
        "Trazabilidad de la compra"
    };
    let fecha = db.sql("CAST(d.fecha AS CHAR)", "CAST(d.fecha AS TEXT)");
    let alta = hora_local(db, "d.created_at");
    let anulacion = hora_local(db, "d.anulado_at");
    let columnas = format!(
        "d.id,d.tipo,d.numero,{fecha},d.total,{anulacion},COALESCE({alta},''),d.id_documento_origen"
    );
    let (creado, usuario, anulada): (String, Option<u64>, Option<String>) = db
        .exec_first(
            format!(
                "SELECT COALESCE({alta},''),d.id_usuario_creacion,{anulacion} FROM com_documentos d
            WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=?"
            ),
            (empresa, sucursal, d.id),
        )?
        .unwrap_or_default();
    let mut vinculados:Vec<Vinculado>=db.exec(format!("SELECT {columnas} FROM com_documentos d
        WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo=? AND d.id_documento_origen=? ORDER BY d.fecha,d.id"),
        (empresa,sucursal,modulo,d.id))?;
    if !venta && existe(db, "com_facturas_recepciones", None)? {
        let recibidas:Vec<Vinculado>=db.exec(format!("SELECT {columnas} FROM com_facturas_recepciones v
            JOIN com_documentos d ON d.id_empresa=v.id_empresa AND d.id=v.id_recepcion
            WHERE v.id_empresa=? AND v.id_factura=? AND d.id_sucursal=? AND d.modulo='compras' AND d.tipo='recepciones'
            ORDER BY d.fecha,d.id"),(empresa,d.id,sucursal))?;
        let previas: BTreeSet<_> = vinculados.iter().map(|v| v.0).collect();
        vinculados.extend(recibidas.into_iter().filter(|v| !previas.contains(&v.0)));
    }
    let ids: Vec<_> = std::iter::once(d.id)
        .chain(vinculados.iter().map(|v| v.0))
        .collect();
    let asientos = referencias(db, empresa, &ids)?;
    let estados_notas = if venta {
        let notas: Vec<_> = vinculados.iter().filter(|v| v.1=="notas-credito").map(|v| v.0).collect();
        super::sri::estados(db, empresa, &notas)?
    } else {
        BTreeMap::new()
    };
    let (asiento, reversion) = asientos.get(&d.id).copied().unwrap_or_default();
    let movimientos = movimientos(db, empresa, &ids)?;
    let cobros = if venta {
        cobros(db, ambito, d.id)?
    } else {
        Vec::new()
    };
    let conceptos: Vec<Concepto> = db.exec(
        "SELECT l.descripcion,l.cantidad,l.total,p.tipo_producto,p.codigo FROM com_lineas l
         LEFT JOIN inv_productos p ON p.id_empresa=l.id_empresa AND p.id=l.id_producto
         WHERE l.id_empresa=? AND l.id_documento=? ORDER BY l.id",
        (empresa, d.id),
    )?;
    let fechas_asientos = fechas_asientos(
        db,
        empresa,
        asientos
            .values()
            .flat_map(|(a, r)| a.iter().chain(r))
            .map(|(id, _)| *id)
            .collect(),
    )?;
    let mut html = format!(
        r#"<div class="app-content py-3"><div class="container-fluid"><section class="card" data-ajax-form>
        <h1 class="card-header fs-5">{titulo}</h1><div class="card-body">
        <p class="fw-semibold">{} · {}</p><dl class="row">"#,
        e(&d.numero),
        e(&d.tercero)
    );
    let asiento_html = asiento.map_or_else(
        || "Pendiente de contabilizar".into(),
        |a| referencia(a, ver_asiento),
    );
    write!(
        html,
        r#"<dt class="col-sm-4">Registro</dt><dd class="col-sm-8">{}</dd>
        <dt class="col-sm-4">Asiento</dt><dd class="col-sm-8">{asiento_html}</dd>"#,
        e(if creado.is_empty() { &d.fecha } else { &creado })
    )
    .unwrap();
    if venta {
        write!(html, r#"<dt class="col-sm-4">Estado comercial</dt><dd class="col-sm-8">{}</dd>"#, d.estado_venta().0).unwrap();
    }
    let corte_pago = if !venta && cuenta.permiso(super::cartera_proveedores::CUENTAS, "leer") {
        let (hoy, _) = crate::modulos::panel::infraestructura::fecha(db)?;
        if let Some(pago) = super::cartera_proveedores::resumenes(db, ambito, &hoy, &[d.id])?.remove(&d.id) {
            write!(html, r#"<dt class="col-sm-4">Estado de pago</dt><dd class="col-sm-8">{}</dd>"#, pago.estado.0).unwrap();
            for (titulo, valor) in [("Ajustes y retenciones", pago.ajuste), ("Pagado", pago.pagado), ("Saldo", pago.saldo)] {
                if let Some(importe) = valor {
                    write!(html, r#"<dt class="col-sm-4">{titulo}</dt><dd class="col-sm-8">USD {}</dd>"#, super::cartera_proveedores::dinero(importe)).unwrap();
                }
            }
        }
        Some(hoy)
    } else { None };
    let saldo = if venta && !d.anulado {
        let saldo = d.acciones.cartera.saldo(d.total);
        let (titulo, monto) = saldo_visible(saldo);
        write!(
            html,
            r#"<dt class="col-sm-4">{titulo}</dt><dd class="col-sm-8">USD {}</dd>"#,
            monto
        )
        .unwrap();
        Some(saldo)
    } else {
        None
    };
    if let Some(anulado) = &detalle.anulado_el {
        let motivo = detalle.motivo.as_deref().unwrap_or("—");
        let reversion = reversion.map_or_else(|| "—".into(), |a| referencia(a, ver_asiento));
        write!(
            html,
            r#"<dt class="col-sm-4">Anulación</dt><dd class="col-sm-8">{} · {}</dd>
            <dt class="col-sm-4">Asiento de reversión</dt><dd class="col-sm-8">{reversion}</dd>"#,
            e(anulado),
            e(motivo)
        )
        .unwrap();
    }
    resumen_inventario(&mut html, &movimientos, d.id, ver_inventario);
    html.push_str("</dl>");
    if let Some(cotejo) = &detalle.cotejo {
        html.push_str(r#"<h2 class="h6">Mercadería aplicada a esta factura</h2><div class="table-responsive"><table class="table table-sm"><thead><tr>
            <th>Recepción</th><th>Producto</th><th class="text-end">Cantidad aplicada</th><th class="text-end">Base aplicada (USD)</th></tr></thead><tbody>"#);
        for a in &cotejo.aplicaciones {
            write!(html,r#"<tr><td>{}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,
                e(&a.numero),e(&a.descripcion),super::xml_compra::decimal(a.cantidad,3),importe(a.subtotal)).unwrap();
        }
        html.push_str("</tbody></table></div>");
        if let Some(motivo) = &cotejo.motivo {
            write!(
                html,
                "<p><strong>Motivo de diferencias</strong> · {}</p>",
                e(motivo)
            )
            .unwrap();
        }
    }
    html.push_str(
        r#"<h2 class="h6">Documentos vinculados</h2><ul class="list-group list-group-flush">"#,
    );
    if vinculados.is_empty() {
        html.push_str(r#"<li class="list-group-item px-0 text-body-secondary">Sin notas ni retenciones vinculadas.</li>"#);
    }
    for documento @ (id, tipo, _, fecha, total, anulado, ..) in &vinculados {
        let (etiqueta, _, _) = metadatos(tipo);
        let numero = enlace_documento(documento, modulo, ambito.periodo, cuenta, false);
        write!(
            html,
            r#"<li class="list-group-item px-0"><strong>{numero}</strong> · {etiqueta} · USD {}
            <small class="d-block text-body-secondary">{} · {}"#,
            importe(*total),
            e(fecha),
            if anulado.is_some() {
                "Anulado"
            } else {
                "Vigente"
            }
        )
        .unwrap();
        if anulado.is_none() && let Some((estado, _)) = estados_notas.get(id) {
            let (texto, _) = super::sri::etiqueta(estado);
            write!(html, " · SRI: {}", e(texto)).unwrap();
        }
        if let Some(asiento) = asientos.get(id).and_then(|a| a.0) {
            let concepto = if venta && tipo=="notas-credito" { " · Reverso por nota de crédito " } else { " · " };
            write!(html, "{concepto}{}", referencia(asiento, ver_asiento)).unwrap();
        }
        html.push_str("</small></li>");
    }
    html.push_str("</ul>");
    if let Some(corte) = corte_pago
        && let Some(pagos) = super::cartera_proveedores::movimientos_pago(db, ambito, cuenta, &corte, &[d.id], true)?.get(&d.id) {
        write!(html, r#"<h2 class="h6 mt-3">Pagos y reversiones</h2>{}"#, pagos.concat()).unwrap();
    }
    if cobros.iter().any(|cobro| !cobro.3) {
        html.push_str(r#"<h2 class="h6 mt-3">Cobros registrados y reembolsos</h2><ul class="list-group list-group-flush">"#);
        for cobro in cobros.iter().filter(|cobro| !cobro.3) {
            let (_, fecha, importe_cobro, _, _, _, destino, ..) = cobro;
            let enlaces = enlaces_cobro(cobro, cuenta);
            write!(
                html,
                r#"<li class="list-group-item px-0">{} · USD {} · {} · {}<small class="d-block text-body-secondary">{} · {}</small>{enlaces}</li>"#,
                match cobro.9.as_str(){"egreso"|"reembolso_pos"=>"Reembolso","contracargo_pos"=>"Contracargo",_=>"Cobro"}, importe(*importe_cobro), e(fecha), e(&referencia_cobro(cobro)),
                e(destino.as_deref().unwrap_or("—")), estado_cobro(cobro)
            )
            .unwrap();
        }
        html.push_str("</ul>");
    }
    diagrama::renderizar(
        &mut html,
        diagrama::Datos {
            factura: d,
            venta,
            modulo,
            cuenta,
            periodo: ambito.periodo,
            saldo,
            creado: &creado,
            usuario,
            anulada: anulada.as_deref(),
            vinculados: &vinculados,
            movimientos: &movimientos,
            cobros: &cobros,
            conceptos: &conceptos,
            asientos: &asientos,
            fechas_asientos: &fechas_asientos,
        },
    );
    let devoluciones = if !venta && vinculados.iter().any(|v| v.1 == "recepciones") {
        format!(
            r#"<a class="btn btn-outline-primary me-1" href="/compras/documentos/{}/devoluciones">Devoluciones de mercadería</a>"#,
            d.id
        )
    } else {
        String::new()
    };
    write!(html,r#"</div><div class="card-footer text-end">{devoluciones}<a class="btn btn-outline-secondary" href="{ruta}" data-ajax-close>Cerrar</a>
       </div></section></div></div>"#).unwrap();
    Ok(html)
}

fn resumen_inventario(html: &mut String, movimientos: &[Movimiento], factura: u64, permiso: bool) {
    let referencias = |reversa| {
        movimientos.iter()
            .filter(|m| m.0 == factura && m.2 == reversa)
            .map(|m| m.1)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|id| if permiso {
                format!(r#"<a href="/inventarios/movimientos/{id}">{id}</a>"#)
            } else {
                id.to_string()
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let originales = referencias(false);
    let reversas = referencias(true);
    if originales.is_empty() && reversas.is_empty() {
        return;
    }
    write!(html, r#"<dt class="col-sm-4">Movimientos de inventario</dt><dd class="col-sm-8">{originales}"#).unwrap();
    if !reversas.is_empty() {
        write!(html, r#"<span class="d-block">Reversiones: {reversas}</span>"#).unwrap();
    }
    html.push_str("</dd>");
}

pub(super) fn referencia((id, numero): (u64, u64), permiso: bool) -> String {
    if permiso {
        format!(
            r#"<a href="/contabilidad/asientos/{id}" data-ajax-modal-page>Asiento N.º {numero}</a>"#
        )
    } else {
        format!("Asiento N.º {numero}")
    }
}

fn saldo_visible(saldo: i128) -> (&'static str, String) {
    let etiqueta = if saldo < 0 {
        "Saldo a favor"
    } else {
        "Saldo por cobrar"
    };
    (
        etiqueta,
        importe(saldo.unsigned_abs().min(u128::from(u64::MAX)) as u64),
    )
}

fn metadatos(tipo: &str) -> (&'static str, &'static str, &'static str) {
    match tipo {
        "retenciones" => ("Retención", "bi-percent", "retencion"),
        "notas-credito" => ("Nota de crédito", "bi-file-earmark-minus", "credito"),
        "notas-debito" => ("Nota de débito", "bi-file-earmark-plus", "debito"),
        "recepciones" => ("Recepción de compra", "bi-box-arrow-in-down", "documento"),
        "ordenes-compra" => ("Orden de compra", "bi-clipboard", "documento"),
        _ => ("Documento vinculado", "bi-file-earmark-text", "documento"),
    }
}

fn enlace_documento(
    (id, tipo, numero, fecha, _, _, _, origen): &Vinculado,
    modulo: &str,
    periodo: u16,
    cuenta: &Cuenta,
    pestana: bool,
) -> String {
    if tipo == "recepciones"
        && modulo == "compras"
        && cuenta.permiso("compras.ordenes-compra.index", "leer")
        && let Some(orden) = origen
    {
        return format!(
            r#"<a href="/compras/ordenes-compra/{orden}/recepciones/gestionar#recepcion-{id}">{}</a>"#,
            e(numero)
        );
    }
    if matches!(
        tipo.as_str(),
        "retenciones" | "notas-credito" | "notas-debito" | "ordenes-compra" | "documentos"
    ) && fecha.get(..4).and_then(|a| a.parse::<u16>().ok()) == Some(periodo)
        && cuenta.permiso(&format!("{modulo}.{tipo}.index"), "leer")
    {
        let atributos = if pestana {
            r#"target="_blank" rel="noopener""#
        } else {
            "data-ajax-modal-page"
        };
        return format!(
            r#"<a href="/{modulo}/{tipo}/{id}" {atributos}>{}</a>"#,
            e(numero)
        );
    }
    format!("<strong>{}</strong>", e(numero))
}

fn referencia_cobro(cobro: &Cobro) -> String {
    cobro
        .4
        .as_deref()
        .filter(|valor| !valor.is_empty())
        .map_or_else(|| format!("N.º {}", cobro.0), str::to_owned)
}

fn estado_cobro(cobro: &Cobro) -> &str {
    match (cobro.7.as_deref(), cobro.8) {
        (Some("caja"), _) if cobro.9=="egreso" => "Reembolsado en caja",
        (Some("caja"), _) => "Cobrado en caja",
        (Some("adquirente"), _) if cobro.9=="reembolso_pos" || cobro.9=="contracargo_pos" => "Ajuste del adquirente registrado",
        (Some("adquirente"), _) => "Cobro mediante adquirente",
        (_, Some(_)) => "Conciliado",
        (Some(_), None) => "Pendiente de conciliación",
        _ => "Cobro registrado",
    }
}

fn enlaces_cobro(cobro: &Cobro, cuenta: &Cuenta) -> String {
    let mut enlaces = String::new();
    if cuenta.permiso("caja-bancos.movimientos.index", "leer") {
        write!(enlaces, r#"<a class="me-2" href="/caja-bancos/movimientos/{}" data-ajax-modal-page>{}</a>"#, cobro.0,if cobro.9=="ingreso"{"Ver ingreso"}else{"Ver egreso"}).unwrap();
    }
    if let Some(id) = cobro.8
        && cuenta.permiso("caja-bancos.conciliacion.index", "leer")
    {
        write!(
            enlaces,
            r#"<a href="/caja-bancos/conciliacion/{id}" data-ajax-modal-page>Ver conciliación</a>"#
        )
        .unwrap();
    }
    enlaces
}

fn cobros(db: &mut Conexion, ambito: &Ambito, id: u64) -> mysql::Result<Vec<Cobro>> {
    if !existe(db, "cb_operaciones", Some("id_factura_venta"))? {
        return Ok(Vec::new());
    }
    let fecha = db.sql("CAST(m.fecha AS CHAR)", "CAST(m.fecha AS TEXT)");
    let alta = hora_local(db, "m.created_at");
    db.exec(format!("SELECT m.id,{fecha},m.importe,EXISTS(SELECT 1 FROM cb_operaciones r
        WHERE r.id_empresa=m.id_empresa AND r.id_reversa_de=m.id),m.referencia,COALESCE({alta},''),c.nombre,c.tipo,x.id,m.tipo
        FROM cb_operaciones m
        LEFT JOIN cb_asientos a ON a.id_empresa=m.id_empresa AND a.id_operacion=m.id AND a.id=(
            SELECT p.id FROM cb_asientos p JOIN cb_cuentas t ON t.id_empresa=p.id_empresa AND t.id=p.id_cuenta
            WHERE p.id_empresa=m.id_empresa AND p.id_operacion=m.id ORDER BY CASE WHEN t.tipo='banco' THEN 0 ELSE 1 END,p.id LIMIT 1)
        LEFT JOIN cb_cuentas c ON c.id_empresa=a.id_empresa AND c.id=a.id_cuenta AND c.id_sucursal=m.id_sucursal
        LEFT JOIN cb_lineas_extracto x ON x.id_empresa=c.id_empresa AND x.id_cuenta=c.id AND x.id_asiento=a.id
        WHERE m.id_empresa=? AND m.id_sucursal=? AND m.id_factura_venta=? AND m.tipo IN ('ingreso','egreso','reembolso_pos','contracargo_pos')
        ORDER BY m.fecha,m.id,a.id"), (ambito.empresa,ambito.sucursal,id))
}

fn fechas_asientos(
    db: &mut Conexion,
    empresa: u64,
    ids: Vec<u64>,
) -> mysql::Result<BTreeMap<u64, (String, String)>> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let alta = hora_local(db, "created_at");
    let (marcas, valores) = parametros(empresa, &ids);
    let filas: Vec<(u64, String, Option<String>)> = db.exec(
        format!(
            "SELECT id,{fecha},{alta} FROM co_asientos WHERE id_empresa=? AND id IN ({marcas})"
        ),
        valores,
    )?;
    Ok(filas
        .into_iter()
        .map(|(id, fecha, alta)| (id, (fecha, alta.unwrap_or_default())))
        .collect())
}

fn movimientos(db: &mut Conexion, empresa: u64, ids: &[u64]) -> mysql::Result<Vec<Movimiento>> {
    if !existe(db, "inv_operaciones", None)?
        || !existe(db, "com_lineas", Some("id_operacion_reversa"))?
    {
        return Ok(Vec::new());
    }
    let (marcas, valores) = parametros(empresa, ids);
    let fecha = hora_local(db, "m.created_at");
    db.exec(format!("SELECT DISTINCT l.id_documento,m.id,CASE WHEN m.id=l.id_operacion_reversa THEN TRUE ELSE FALSE END,
        m.tipo,m.cantidad,m.costo_unitario,b.nombre,{fecha},p.nombre,p.codigo FROM com_lineas l
        JOIN inv_operaciones m ON m.id_empresa=l.id_empresa AND (m.id=l.id_operacion OR m.id=l.id_operacion_reversa)
        JOIN inv_productos p ON p.id_empresa=m.id_empresa AND p.id=m.id_producto
        LEFT JOIN inv_bodegas b ON b.id_empresa=m.id_empresa AND b.id=m.id_bodega
        WHERE l.id_empresa=? AND l.id_documento IN ({marcas}) ORDER BY l.id_documento,m.id"),valores)
}

fn hora_local(db: &Conexion, columna: &str) -> String {
    db.sql(
        &format!("CAST({columna} - INTERVAL 5 HOUR AS CHAR)"),
        &format!("CAST({columna} - INTERVAL '5 hours' AS TEXT)"),
    )
    .to_owned()
}

fn parametros(empresa: u64, ids: &[u64]) -> (String, mysql::Params) {
    let marcas = vec!["?"; ids.len()].join(",");
    let valores = mysql::Params::Positional(
        std::iter::once(empresa)
            .chain(ids.iter().copied())
            .map(mysql::Value::from)
            .collect(),
    );
    (marcas, valores)
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use serde_json::json;

    pub(crate) fn comprobantes_web(
        db: &mut Conexion,
        peticion: &impl Fn(&str, &str, &str, &str, u16) -> String,
        contexto: (u64, u64, u64),
        hoy: &str,
        sesiones: (&str, &str),
    ) {
        let (empresa, sucursal, venta) = contexto;
        let (sesion, ajena) = sesiones;
        let cuenta = |db: &mut Conexion, codigo, clase, efectivo| {
            db.exec_first::<u64,_>(
            "INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase,auxiliar,efectivo) VALUES (?,?,?,?,TRUE,?) RETURNING id",
            (empresa,codigo,codigo,clase,efectivo),
        ).unwrap().unwrap()
        };
        let cliente = cuenta(db, "PRUEBA-CLIENTE", "activo", false);
        let retenida = cuenta(db, "PRUEBA-RETENIDA", "activo", false);
        let ingresos = cuenta(db, "PRUEBA-VENTAS", "ingreso", false);
        let iva = cuenta(db, "PRUEBA-IVA", "pasivo", false);
        let efectivo = cuenta(db, "PRUEBA-EFECTIVO", "activo", true);
        let banco = db
            .exec_first::<u64, _>(
                "INSERT INTO cb_cuentas (id_empresa,id_sucursal,codigo,nombre,tipo,moneda)
            VALUES (?,?,'BANCO-CTX','Banco de pruebas','banco','USD') RETURNING id",
                (empresa, sucursal),
            )
            .unwrap()
            .unwrap();
        let caja = db
            .exec_first::<u64, _>(
                "INSERT INTO cb_cuentas (id_empresa,id_sucursal,codigo,nombre,tipo,moneda)
            VALUES (?,?,'CAJA-CTX','Caja de pruebas','caja','USD') RETURNING id",
                (empresa, sucursal),
            )
            .unwrap()
            .unwrap();
        let reglas=json!({"clientes":cliente,"ventas":ingresos,"impuesto_ventas":iva,"retencion_ventas":retenida}).to_string();
        let tesoreria = json!({banco.to_string():efectivo,caja.to_string():efectivo}).to_string();
        db.exec_drop("UPDATE co_integraciones SET activa=TRUE,fecha_inicio=?,reglas=?,tesoreria=? WHERE id_empresa=?",
            (hoy,reglas,tesoreria,empresa)).unwrap();
        assert!(peticion("GET", "/ventas/documentos", sesion, "", 200).contains("Generar asiento"));
        let contabilizar = format!("/ventas/documentos/{venta}/contabilizar");
        peticion("POST", &contabilizar, sesion, "{}", 200);
        peticion("POST", &contabilizar, sesion, "{}", 200);
        let original=db.exec_first::<u64,_>("SELECT id FROM co_asientos WHERE id_empresa=? AND origen='comercial.documento' AND id_origen=?",
            (empresa,venta)).unwrap().unwrap();
        let lista = peticion("GET", "/ventas/documentos", sesion, "", 200);
        assert!(
            lista.contains("acciones-comercial-")
                && lista.contains("Asiento N.º")
                && lista.contains("Agregar retención")
                && lista.contains(&format!("/contabilidad/asientos/{original}"))
        );
        let formulario = format!("/ventas/retenciones/crear?origen={venta}");
        let html = peticion("GET", &formulario, sesion, "", 200);
        assert!(html.contains("VENTA-CTX") && html.contains(r#"data-base-renta="100.00""#));
        let origenes = "/ventas/retenciones/opciones/origenes?q=VENTA-CTX";
        assert!(peticion("GET",origenes,sesion,"",200).contains(r#""base_renta":"100.00""#));
        assert!(!peticion("GET",origenes,ajena,"",200).contains("VENTA-CTX"));
        let retencion = |tipo: &str| {
            json!({"numero":"RET-CTX","fecha":hoy,"id_documento_origen":venta,
            "lineas":[{"tipo_retencion":tipo,"codigo_retencion":"303","descripcion":"Retención de prueba","porcentaje_retencion":"10"}]}).to_string()
        };
        peticion(
            "POST",
            "/ventas/retenciones",
            sesion,
            &retencion("otro"),
            422,
        );
        peticion(
            "POST",
            "/ventas/retenciones",
            sesion,
            &retencion("renta"),
            201,
        );
        peticion(
            "POST",
            "/ventas/retenciones",
            sesion,
            &retencion("renta"),
            422,
        );
        let (id, total) = db
            .exec_first::<(u64, u64), _>(
                "SELECT id,total FROM com_documentos WHERE id_empresa=? AND numero='RET-CTX'",
                (empresa,),
            )
            .unwrap()
            .unwrap();
        assert_eq!(total, 1000);
        let partidas=db.exec::<(u64,u64,u64),_>("SELECT l.id_cuenta,l.debe,l.haber FROM co_lineas l JOIN co_asientos a
            ON a.id=l.id_asiento WHERE a.id_empresa=? AND a.origen='comercial.documento' AND a.id_origen=? ORDER BY l.id",
            (empresa,id)).unwrap();
        assert_eq!(partidas, [(retenida, 1000, 0), (cliente, 0, 1000)]);
        let trace = format!("/ventas/documentos/{venta}/trazabilidad");
        let html = peticion("GET", &trace, sesion, "", 200);
        assert!(
            html.contains("RET-CTX")
                && html.contains("Saldo por cobrar")
                && html.contains("Asiento N.º")
                && html.contains(r#"<details class="trazabilidad-diagrama" data-trazabilidad-diagrama>"#)
                && html.contains("Documentos relacionados")
                && html.contains("Flujo de trazabilidad")
                && html.contains("/archivo-documentos.css")
                && html.contains("/comercial.js")
                && html.contains(&format!(r##"href="#traza-ventas-{venta}-documento-{id}""##))
                && html.contains(&format!(r#"id="traza-ventas-{venta}-documento-{id}""#))
                && html.contains(&format!("/ventas/retenciones/{id}"))
        );
        let anular = format!("/ventas/retenciones/{id}/anular");
        peticion("GET", &anular, sesion, "", 200);
        peticion(
            "POST",
            &anular,
            sesion,
            r#"{"motivo":"Retención duplicada en origen"}"#,
            200,
        );
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND id_origen=? AND origen='comercial.anulacion'",
            (empresa,id)).unwrap(),Some(1));
        let cobro = format!("/ventas/documentos/{venta}/cobro");
        assert!(peticion("GET", "/ventas/documentos", sesion, "", 200).contains("Registrar cobro"));
        let html = peticion("GET", &cobro, sesion, "", 200);
        assert!(html.contains("Banco de pruebas") && html.contains("Confirmar cobro"));
        assert!(html.contains("data-ajax-form data-ajax-urlencoded") && html.contains("data-ajax-close"));
        let pago = |cuenta: u64, importe: &str| {
            json!({"id_cuenta":cuenta,"importe":importe,"fecha":hoy,"referencia":"Cobro de prueba",
            "clave_operacion":"70b344c6-e873-4a44-82ee-b4a3ff32c151"})
            .to_string()
        };
        peticion("POST", &cobro, sesion, &pago(caja, "15.50"), 409);
        peticion("POST", &cobro, sesion, &pago(banco, "116"), 422);
        peticion("POST", &cobro, sesion, &pago(banco, "15.50"), 200);
        peticion("POST", &cobro, sesion, &pago(banco, "15.50"), 200);
        peticion("POST", &cobro, sesion, &pago(banco, "16.50"), 409);
        let saldo = db
            .exec_first::<u64, _>(
                "SELECT saldo FROM cb_cuentas WHERE id_empresa=? AND id=?",
                (empresa, banco),
            )
            .unwrap();
        assert_eq!(saldo, Some(1550));
        let cuentas=db.exec::<(u64,u64,u64),_>("SELECT l.id_cuenta,l.debe,l.haber FROM co_lineas l JOIN co_asientos a
             ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento JOIN cb_operaciones op ON op.id_empresa=a.id_empresa AND a.id_origen=op.id
             WHERE a.id_empresa=? AND a.origen='tesoreria.operacion' AND op.id_factura_venta=? ORDER BY l.id",
            (empresa,venta)).unwrap();
        assert_eq!(cuentas, [(efectivo, 1550, 0), (cliente, 0, 1550)]);
        let archivo = "/clientes/documentos/facturas";
        let tarjetas = peticion("GET", &format!("{archivo}?q=VENTA-CTX&desde={hoy}&hasta={hoy}"), sesion, "", 200);
        assert!(tarjetas.contains("archivo-documentos__tarjeta") && tarjetas.contains(&format!("{archivo}/{venta}")));
        assert!(peticion("GET", &format!("{archivo}/{venta}"), sesion, "", 200).contains("VENTA-CTX"));
        peticion("GET", &format!("{archivo}/{venta}"), ajena, "", 404);
        let retenciones = peticion("GET", "/clientes/documentos/retenciones?q=RET-CTX", sesion, "", 200);
        assert!(retenciones.contains("RET-CTX") && retenciones.contains("Anulado"));
        for (ruta,titulo) in [
            ("notas-de-credito","Notas de crédito"),
            ("notas-de-debito","Notas de débito"),
            ("notas-de-venta","Esta sección aún no está conectada"),
        ] {
            assert!(peticion("GET",&format!("/clientes/documentos/{ruta}"),sesion,"",200).contains(titulo));
        }
        let recibo = peticion("GET","/clientes/documentos/comprobantes-de-pago?q=Cobro",sesion,"",200);
        assert!(recibo.contains("VENTA-CTX") && recibo.contains("15.50") && recibo.contains("Registrado"));
        assert!(!peticion("GET","/clientes/documentos/comprobantes-de-pago?q=Cobro",ajena,"",200).contains("VENTA-CTX"));
        let por_cobrar = peticion("GET","/clientes/reportes/cuentas-por-cobrar?q=VENTA-CTX",sesion,"",200);
        assert!(por_cobrar.contains("VENTA-CTX") && por_cobrar.contains("USD 99.50") && por_cobrar.contains(&cobro));
        let cartera_ajena = peticion("GET", "/clientes/reportes/cuentas-por-cobrar?q=VENTA-CTX", ajena, "", 200);
        assert!(cartera_ajena.contains("No hay registros para esta consulta."));
        assert!(!cartera_ajena.contains(&cobro) && !cartera_ajena.contains("USD 99.50"));
        let saldos = peticion("GET","/clientes/reportes/saldos-de-cartera?q=VENTA-CTX",sesion,"",200);
        assert!(saldos.contains("Saldo neto") && saldos.contains("USD 99.50") && !saldos.contains(&cobro));
        let edad = peticion("GET","/clientes/reportes/edad-de-cartera?q=VENTA-CTX",sesion,"",200);
        assert!(edad.contains("Más de 90 días") && edad.contains("USD 99.50"));
        let vencida = peticion("GET","/clientes/reportes/cartera-vencida?q=VENTA-CTX",sesion,"",200);
        assert!(vencida.contains("No hay registros para esta consulta."));
        peticion("GET","/clientes/reportes/cuentas-por-cobrar?corte=2099-01-01",sesion,"",422);
        let html = peticion("GET", &trace, sesion, "", 200);
        for texto in [
            "Cobros registrados",
            "Cobro de prueba",
            "Pendiente de conciliación",
            "Pago recibido",
            "Asiento de reversión",
            "Anulación",
        ] {
            assert!(html.contains(texto), "Falta en la trazabilidad: {texto}");
        }
        let (id_cobro, partida): (u64,u64) = db.exec_first(
            "SELECT m.id,a.id FROM cb_operaciones m JOIN cb_asientos a ON a.id_empresa=m.id_empresa AND a.id_operacion=m.id
             WHERE m.id_empresa=? AND m.id_factura_venta=? AND m.tipo='ingreso'", (empresa,venta),
        ).unwrap().unwrap();
        let movimiento = format!("/caja-bancos/movimientos/{id_cobro}");
        assert!(html.contains(&movimiento));
        assert!(
            peticion("GET", &movimiento, sesion, "", 200)
                .contains("Movimientos en el libro de cuentas")
        );
        peticion("GET", &movimiento, ajena, "", 404);
        let extracto: u64 = db
            .exec_first(
                "INSERT INTO cb_extractos (id_empresa,id_cuenta,nombre,importadas,omitidas)
             VALUES (?,?,'Extracto de prueba',1,0) RETURNING id",
                (empresa, banco),
            )
            .unwrap()
            .unwrap();
        let conciliada: u64 = db.exec_first(
            "INSERT INTO cb_lineas_extracto (id_empresa,id_extracto,id_cuenta,fecha,referencia,descripcion,importe)
             VALUES (?,?,?,?,'REF-CTX','Abono del banco',1550) RETURNING id", (empresa,extracto,banco,hoy),
        ).unwrap().unwrap();
        let conciliacion = format!("/caja-bancos/conciliacion/{conciliada}");
        let pendientes = format!("/caja-bancos/conciliacion?id_extracto={extracto}&conciliado=0");
        assert!(peticion("GET", &pendientes, sesion, "", 200).contains("Abono del banco"));
        assert!(!peticion("GET", &pendientes, ajena, "", 200).contains("Abono del banco"));
        assert!(peticion("GET", &format!("{conciliacion}/candidatos?q=cobro"), sesion, "", 200).contains("Cobro de prueba"));
        assert!(peticion("GET", &format!("{conciliacion}/conciliar"), sesion, "", 200).contains("Movimiento del libro"));
        peticion("POST", &format!("{conciliacion}/conciliar"), sesion, "id_asiento=999999", 422);
        let campos = format!("id_asiento={partida}");
        peticion("POST", &format!("{conciliacion}/conciliar"), ajena, &campos, 404);
        peticion("POST", &format!("{conciliacion}/conciliar"), sesion, &campos, 303);
        peticion("POST", &format!("{conciliacion}/conciliar"), sesion, &campos, 409);
        assert!(!peticion("GET", &pendientes, sesion, "", 200).contains("Abono del banco"));
        peticion("POST", &format!("{conciliacion}/desconciliar"), sesion, "motivo=", 422);
        peticion("POST", &format!("{conciliacion}/desconciliar"), sesion, "motivo=Correccion+de+prueba", 303);
        assert!(peticion("GET", &pendientes, sesion, "", 200).contains("Abono del banco"));
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM cb_conciliaciones WHERE id_empresa=? AND id_linea_extracto=?",
            (empresa,conciliada)).unwrap(),Some(2));
        peticion("POST", &format!("{conciliacion}/conciliar"), sesion, &campos, 303);
        for ruta in ["cuentas","movimientos","transferencias","depositos","notas-debito","notas-credito","cierres","extractos","conciliacion","reportes"] {
            peticion("GET", &format!("/caja-bancos/{ruta}"), sesion, "", 200);
        }
        let cobros = format!("/caja-bancos/movimientos?id_cuenta={banco}&desde={hoy}&hasta={hoy}&q=Cobro");
        let listado = peticion("GET", &cobros, sesion, "", 200);
        assert!(listado.contains("Cobro de factura VENTA-CTX") && listado.contains(&movimiento) && listado.contains("Banco de pruebas"));
        assert!(!peticion("GET", &cobros, ajena, "", 200).contains("Cobro de factura VENTA-CTX"));
        let opciones = peticion("GET","/caja-bancos/movimientos/filtros/cuentas?q=Banco",sesion,"",200);
        assert!(opciones.contains("Banco de pruebas"));
        let otra_cuenta: u64 = db.exec_first(
            "INSERT INTO cb_cuentas (id_empresa,id_sucursal,codigo,nombre,tipo,moneda)
             SELECT id_empresa,id,'BANCO-PRUEBA-OTRA-SUC','Reserva de otra sucursal','banco','USD'
             FROM erp_sucursales WHERE id_empresa=? AND id<>? ORDER BY id LIMIT 1 RETURNING id",
            (empresa,sucursal),
        ).unwrap().unwrap();
        assert!(!peticion("GET","/caja-bancos/movimientos/filtros/cuentas?q=Reserva",sesion,"",200).contains("Reserva de otra sucursal"));
        peticion("GET",&format!("/caja-bancos/cuentas/{otra_cuenta}"),sesion,"",404);
        let resumen = peticion("GET", &format!("/caja-bancos/reportes?id_cuenta={banco}"), sesion, "", 200);
        assert!(resumen.contains("Entradas USD") && resumen.contains("15.50"));
        let csv=peticion("GET", &format!("/caja-bancos/reportes/exportar?id_cuenta={banco}"), sesion, "", 200);
        assert!(csv.contains("libro-caja-bancos.csv") && csv.contains("Cobro de prueba") && csv.contains("15.50"));
        let html = peticion("GET", &trace, sesion, "", 200);
        assert!(html.contains(&conciliacion) && html.contains("Conciliado"));
        let detalle = peticion("GET", &conciliacion, sesion, "", 200);
        assert!(
            detalle.contains("Historial de conciliación") && detalle.contains("Abono del banco")
        );
        peticion("GET", &conciliacion, ajena, "", 404);
        db.exec_drop("INSERT INTO com_sri_consultas (id_empresa,id_documento,estado,mensajes,xml_autorizado,created_at)
            VALUES (?,?,'AUTORIZADO',?,? ,CURRENT_TIMESTAMP)",
            (empresa,venta,json!([{"mensaje":"Historial sintético del comprobante"}]).to_string(),"<autorizacion/>")).unwrap();
        let sri = format!("/ventas/documentos/{venta}/sri");
        assert!(peticion("GET", "/ventas/documentos", sesion, "", 200).contains("Ver log del SRI"));
        assert!(
            peticion("GET", &sri, sesion, "", 200).contains("Historial sintético del comprobante")
        );
        assert!(
            peticion("GET", &format!("{sri}/xml"), sesion, "", 200).ends_with("<autorizacion/>")
        );
        peticion("GET", &sri, ajena, "", 404);
        assert!(!peticion("GET", "/ventas/documentos", ajena, "", 200).contains("VENTA-CTX"));
        peticion("GET", &trace, ajena, "", 404);
        peticion("POST", &cobro, ajena, &pago(banco, "15.50"), 404);
        let compra=db.exec_first::<u64,_>("INSERT INTO com_documentos
            (id_empresa,id_sucursal,modulo,tipo,numero,emisor,tercero,fecha,subtotal,impuesto,total)
            VALUES (?,?,'compras','documentos','COMPRA-CTX',0,'Proveedor de prueba',?,10000,0,10000) RETURNING id",
            (empresa,sucursal,hoy)).unwrap().unwrap();
        let lista = peticion("GET", "/compras/documentos", sesion, "", 200);
        assert!(lista.contains("COMPRA-CTX") && lista.contains("Generar retención")
            && lista.contains("Creado por") && lista.contains("Factura de compra COMPRA-CTX"));
        let visor_venta = peticion("GET", &format!("/ventas/documentos/{venta}"), sesion, "", 200);
        assert!(visor_venta.contains("visor-factura") && visor_venta.contains("Facturar a")
            && visor_venta.contains("USD 99.50"));
        let visor_compra = format!("/compras/documentos/{compra}");
        let sin_respaldo = peticion("GET", &visor_compra, sesion, "", 200);
        assert!(sin_respaldo.contains("visor-factura") && sin_respaldo.contains("Comprador")
            && !sin_respaldo.contains("visor-factura__respaldo"));
        peticion("GET", &format!("{visor_compra}?respaldo=1"), sesion, "", 404);
        assert!(
            peticion(
                "GET",
                &format!("/compras/documentos/{compra}/trazabilidad"),
                sesion,
                "",
                200
            )
            .contains("Trazabilidad de la compra")
        );
        let respaldo = format!("/compras/documentos/{compra}/respaldo");
        assert!(
            peticion("GET", &respaldo, sesion, "", 200).contains("Adjuntar respaldo de compra")
        );
        peticion("POST", &respaldo, sesion, r#"{"archivo":"SG9sYQ=="}"#, 422);
        let pdf = r#"{"archivo":"JVBERi0xLjcK"}"#;
        peticion("POST", &respaldo, sesion, pdf, 201);
        peticion("POST", &respaldo, sesion, pdf, 409);
        let archivo = peticion("GET", &format!("{respaldo}/archivo"), sesion, "", 200);
        assert!(
            archivo.contains("content-type: application/pdf") && archivo.ends_with("%PDF-1.7\n")
        );
        let vista_respaldo = format!("{visor_compra}?respaldo=1");
        assert!(peticion("GET", "/compras/documentos", sesion, "", 200).contains(&vista_respaldo));
        let visor_con_respaldo = peticion("GET", &vista_respaldo, sesion, "", 200);
        assert!(visor_con_respaldo.contains("visor-factura__pdf")
            && visor_con_respaldo.contains(&format!("{respaldo}/archivo?descargar=1")));
        peticion("GET", &vista_respaldo, ajena, "", 404);
    }
}
