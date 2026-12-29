use std::{collections::HashMap, fmt::Write};

use axum::http::StatusCode;

use crate::{
    modulos::comercial::vista::documentos_vacios,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar,
};

use super::cartera::{buscar, encabezado, fecha_visible, moneda, nombre_cliente, paginacion};

pub(super) fn listado(
    db: &mut Conexion,
    empresa: u64,
    sucursal: u64,
    periodo: u16,
    nombre_sucursal: &str,
    filtros: &HashMap<String, String>,
    ver_estado: bool,
    ver_movimiento: bool,
) -> Result<String, StatusCode> {
    let (q, pagina) = buscar(filtros, 160)?;
    let patron = format!("%{q}%");
    let inicio = format!("{periodo:04}-01-01");
    let fin = format!("{periodo:04}-12-31");
    let valores = (
        empresa,
        sucursal,
        inicio.as_str(),
        fin.as_str(),
        q,
        patron.as_str(),
        patron.as_str(),
        patron.as_str(),
    );
    let origen = "FROM cb_operaciones op
        JOIN com_documentos f ON f.id = op.id_factura_venta AND f.id_empresa = op.id_empresa AND f.id_sucursal = op.id_sucursal
        JOIN cb_asientos a ON a.id_operacion = op.id AND a.id_empresa = op.id_empresa
            AND a.id=(SELECT MIN(z.id) FROM cb_asientos z WHERE z.id_empresa=op.id_empresa AND z.id_operacion=op.id)
        JOIN cb_cuentas c ON c.id = a.id_cuenta AND c.id_empresa = op.id_empresa
        WHERE op.id_empresa = ? AND op.id_sucursal = ? AND op.tipo IN ('ingreso','egreso','reembolso_pos','contracargo_pos')
            AND op.fecha BETWEEN ? AND ?
            AND (? = '' OR LOWER(f.numero) LIKE LOWER(?) OR LOWER(f.tercero) LIKE LOWER(?) OR LOWER(op.referencia) LIKE LOWER(?))";
    let fecha = db.sql(
        "DATE_FORMAT(op.fecha,'%Y-%m-%d')",
        "to_char(op.fecha,'YYYY-MM-DD')",
    );
    let desplazamiento = (pagina - 1) * 25;
    type Fila = (
        u64,
        String,
        String,
        Option<u64>,
        String,
        Option<String>,
        String,
        String,
        i64,
        bool,
        String,
    );
    let error_db = |_| StatusCode::SERVICE_UNAVAILABLE;
    let entero=db.sql("SIGNED","BIGINT");
    let filas: Vec<Fila> = db.exec(format!("SELECT op.id,{fecha},f.tercero,f.id_cliente,f.numero,op.referencia,c.nombre,op.moneda,CASE WHEN op.tipo='ingreso' THEN CAST(op.importe AS {entero}) ELSE -CAST(op.importe AS {entero}) END,
        EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_reversa_de = op.id AND r.id_empresa = op.id_empresa),op.tipo
        {origen} ORDER BY op.fecha DESC,op.id DESC LIMIT 25 OFFSET {desplazamiento}"),valores).map_err(error_db)?;
    let total = db
        .exec_first::<u64, _>(format!("SELECT COUNT(*) {origen}"), valores)
        .map_err(error_db)?
        .unwrap_or(0);
    let mut tabla = String::new();
    for (
        id,
        fecha,
        cliente,
        id_cliente,
        factura,
        referencia,
        destino,
        divisa,
        importe,
        revertido,
        tipo,
    ) in filas
    {
        let referencia = escapar(referencia.as_deref().unwrap_or(""));
        let referencia = if tipo=="contracargo_pos" {format!("Contracargo · {referencia}")} else {referencia};
        let referencia = if ver_movimiento {
            let etiqueta = if referencia.is_empty() {
                if importe<0 {"Ver reembolso"}else{"Ver cobro"}
            } else {
                &referencia
            };
            format!(
                r#"<a href="/caja-bancos/movimientos/{id}" data-ajax-open="Detalle del movimiento">{etiqueta}</a>"#
            )
        } else {
            referencia
        };
        let estado = if revertido { "Revertido" } else { "Registrado" };
        let importe = moneda(importe);
        write!(
            tabla,
            r#"<tr><td>{}</td><th scope="row">{}</th><td>{}</td><td>{referencia}</td><td>{}</td>
            <td class="text-end text-nowrap">{} {}</td><td>{estado}</td></tr>"#,
            fecha_visible(&fecha),
            nombre_cliente(id_cliente, &cliente, ver_estado, None),
            escapar(&factura),
            escapar(&destino),
            escapar(&divisa),
            importe.trim_start_matches("USD ")
        )
        .unwrap();
    }
    if tabla.is_empty() {
        write!(
            tabla,
            r#"<tr><td colspan="7">{}</td></tr>"#,
            documentos_vacios("bi-receipt-cutoff", !q.is_empty())
        )
        .unwrap();
    }
    let pendientes = if ver_estado {
        r#"<a class="btn btn-outline-primary btn-sm" href="/clientes/reportes/cuentas-por-cobrar" data-workspace-link="clientes.reportes.cuentas-por-cobrar" data-workspace-label="Cuentas por cobrar" data-workspace-forward>Ver facturas pendientes</a>"#
    } else {
        ""
    };
    let cabecera = encabezado(
        "Comprobantes de pago",
        "Clientes / Documentos",
        "bi-credit-card",
    );
    let sucursal = escapar(nombre_sucursal);
    let paginacion = paginacion(q, "", pagina, total);
    let q = escapar(q);
    Ok(format!(
        r#"{cabecera}<div class="app-content"><div class="container-fluid"><div class="d-flex align-items-center justify-content-between gap-2 mb-2">
        <p class="text-body-secondary mb-0">Sucursal {sucursal}</p>{pendientes}</div>
        <div class="card clientes-directorio" data-ajax-list>
        <form class="p-3 border-bottom" method="get" action="/clientes/documentos/comprobantes-de-pago" data-ajax-search>
        <div class="input-group clientes-busqueda"><span class="input-group-text"><i class="bi bi-search"></i></span><input type="search" class="form-control"
        name="q" value="{q}" placeholder="Cliente, factura o referencia" aria-label="Buscar" maxlength="160"><button class="btn btn-outline-primary">Buscar</button></div></form>
        <div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="clientes-tabla-cabecera"><tr>
        <th>Fecha</th><th>Cliente</th><th>Factura</th><th>Referencia</th><th>Caja o banco</th><th class="text-end">Importe</th><th>Estado</th>
        </tr></thead><tbody>{tabla}</tbody></table></div><div class="card-footer pagination gap-2">{paginacion}</div></div></div></div>"#
    ))
}
