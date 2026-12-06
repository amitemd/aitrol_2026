use std::{collections::BTreeSet, fmt::Write};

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

type Vinculado = (u64, String, String, String, u64, bool);
type Movimiento = (u64, String, u64, u64, Option<String>);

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
    let columnas = format!("d.id,d.tipo,d.numero,{fecha},d.total,d.anulado_at IS NOT NULL");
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
    let (asiento, reversion) = asientos.get(&d.id).copied().unwrap_or_default();
    let movimientos = movimientos(db, empresa, &ids)?;
    let cobros = if venta && existe(db, "cb_operaciones", Some("id_factura_venta"))? {
        let fecha = db.sql("CAST(m.fecha AS CHAR)", "CAST(m.fecha AS TEXT)");
        db.exec::<(String,u64,bool),_>(format!("SELECT {fecha},m.importe,EXISTS(SELECT 1 FROM cb_operaciones r
            WHERE r.id_empresa=m.id_empresa AND r.id_reversa_de=m.id)
            FROM cb_operaciones m WHERE m.id_empresa=? AND m.id_sucursal=? AND m.id_factura_venta=? AND m.tipo='ingreso'
            ORDER BY m.fecha,m.id"),(empresa,sucursal,d.id))?
    } else {
        Vec::new()
    };
    let mut html = format!(
        r#"<div class="app-content py-3"><div class="container-fluid"><section class="card" data-ajax-form>
        <h1 class="card-header fs-5">{titulo}</h1><div class="card-body">
        <p class="fw-semibold mb-3">{} · {}</p><dl class="row">"#,
        e(&d.numero),
        e(&d.tercero)
    );
    let asiento_html = asiento.map_or_else(
        || "Pendiente de contabilizar".into(),
        |a| referencia(a, ver_asiento),
    );
    write!(
        html,
        r#"<dt class="col-sm-4">Emisión</dt><dd class="col-sm-8">{}</dd>
        <dt class="col-sm-4">Asiento</dt><dd class="col-sm-8">{asiento_html}</dd>"#,
        e(&d.fecha)
    )
    .unwrap();
    if venta && !d.anulado {
        let mut saldo = i128::from(d.total);
        for (_, tipo, _, _, monto, anulado) in &vinculados {
            if *anulado {
                continue;
            }
            let monto = i128::from(*monto);
            saldo += match tipo.as_str() {
                "notas-debito" => monto,
                "notas-credito" | "retenciones" => -monto,
                _ => 0,
            };
        }
        saldo -= cobros
            .iter()
            .filter(|c| !c.2)
            .map(|c| i128::from(c.1))
            .sum::<i128>();
        let titulo = if saldo < 0 {
            "Saldo a favor"
        } else {
            "Saldo por cobrar"
        };
        write!(
            html,
            r#"<dt class="col-sm-4">{titulo}</dt><dd class="col-sm-8">USD {}</dd>"#,
            importe(saldo.unsigned_abs().min(u128::from(u64::MAX)) as u64)
        )
        .unwrap();
    }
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
        r#"<h2 class="h6 mt-3">Documentos vinculados</h2><ul class="list-group list-group-flush">"#,
    );
    if vinculados.is_empty() {
        html.push_str(r#"<li class="list-group-item px-0 text-body-secondary">Sin notas, retenciones ni recepciones vinculadas.</li>"#);
    }
    for (id, tipo, numero, fecha, total, anulado) in vinculados {
        let etiqueta = match tipo.as_str() {
            "retenciones" => "Retención",
            "notas-credito" => "Nota de crédito",
            "notas-debito" => "Nota de débito",
            "recepciones" => "Recepción de mercadería",
            "ordenes-compra" => "Orden de compra",
            _ => "Documento",
        };
        let detalle = matches!(
            tipo.as_str(),
            "retenciones" | "notas-credito" | "notas-debito" | "ordenes-compra" | "documentos"
        ) && fecha.get(..4).and_then(|a| a.parse::<u16>().ok())
            == Some(ambito.periodo)
            && cuenta.permiso(&format!("{modulo}.{tipo}.index"), "leer");
        let numero = if detalle {
            format!(
                r#"<a href="/{modulo}/{tipo}/{id}" data-ajax-modal-page>{}</a>"#,
                e(&numero)
            )
        } else {
            e(&numero)
        };
        write!(
            html,
            r#"<li class="list-group-item px-0"><strong>{numero}</strong> · {etiqueta} · USD {}
            <small class="d-block text-body-secondary">{} · {}"#,
            importe(total),
            e(&fecha),
            if anulado { "Anulado" } else { "Vigente" }
        )
        .unwrap();
        if let Some(asiento) = asientos.get(&id).and_then(|a| a.0) {
            write!(html, " · {}", referencia(asiento, ver_asiento)).unwrap();
        }
        html.push_str("</small></li>");
    }
    html.push_str("</ul>");
    if !movimientos.is_empty() {
        html.push_str(r#"<h2 class="h6 mt-3">Movimientos de inventario</h2><div class="table-responsive"><table class="table table-sm">
            <thead><tr><th>Movimiento</th><th>Tipo</th><th>Bodega</th><th class="text-end">Cantidad</th><th class="text-end">Costo unitario</th></tr></thead><tbody>"#);
        for (id, tipo, cantidad, costo, bodega) in movimientos {
            let enlace = if ver_inventario {
                format!(r#"<a href="/inventarios/movimientos/{id}">#{id}</a>"#)
            } else {
                format!("#{id}")
            };
            write!(html,r#"<tr><td>{enlace}</td><td>{}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,
                e(&tipo),e(bodega.as_deref().unwrap_or("—")),super::xml_compra::decimal(cantidad,3),super::xml_compra::decimal(costo,4)).unwrap();
        }
        html.push_str("</tbody></table></div>");
    }
    if !cobros.is_empty() {
        html.push_str(r#"<h2 class="h6 mt-3">Cobros registrados</h2><ul class="list-group list-group-flush">"#);
        for (fecha, importe_cobro, revertido) in cobros {
            write!(
                html,
                r#"<li class="list-group-item px-0">USD {} · {}{}</li>"#,
                importe(importe_cobro),
                e(&fecha),
                if revertido { " · Revertido" } else { "" }
            )
            .unwrap();
        }
        html.push_str("</ul>");
    }
    write!(html,r#"</div><div class="card-footer text-end"><a class="btn btn-outline-secondary" href="{ruta}" data-ajax-close>Cerrar</a>
       </div></section></div></div>"#).unwrap();
    Ok(html)
}

fn referencia((id, numero): (u64, u64), permiso: bool) -> String {
    if permiso {
        format!(
            r#"<a href="/contabilidad/asientos/{id}" data-ajax-modal-page>Asiento N.º {numero}</a>"#
        )
    } else {
        format!("Asiento N.º {numero}")
    }
}

fn movimientos(db: &mut Conexion, empresa: u64, ids: &[u64]) -> mysql::Result<Vec<Movimiento>> {
    if !existe(db, "inv_operaciones", None)?
        || !existe(db, "com_lineas", Some("id_operacion_reversa"))?
    {
        return Ok(Vec::new());
    }
    let marcas = vec!["?"; ids.len()].join(",");
    let valores = mysql::Params::Positional(
        std::iter::once(empresa)
            .chain(ids.iter().copied())
            .map(mysql::Value::from)
            .collect(),
    );
    db.exec(format!("SELECT DISTINCT m.id,m.tipo,m.cantidad,m.costo_unitario,b.nombre FROM com_lineas l
        JOIN inv_operaciones m ON m.id_empresa=l.id_empresa AND (m.id=l.id_operacion OR m.id=l.id_operacion_reversa)
        LEFT JOIN inv_bodegas b ON b.id_empresa=m.id_empresa AND b.id=m.id_bodega
        WHERE l.id_empresa=? AND l.id_documento IN ({marcas}) ORDER BY m.id"),valores)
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
        assert!(peticion("GET", &formulario, sesion, "", 200).contains("VENTA-CTX"));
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
        assert!(peticion("GET", &cobro, sesion, "", 200).contains("Banco de pruebas"));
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
        assert!(peticion("GET", &trace, sesion, "", 200).contains("Cobros registrados"));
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
        assert!(lista.contains("COMPRA-CTX") && lista.contains("Generar retención"));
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
        assert!(
            peticion("GET", "/compras/documentos", sesion, "", 200)
                .contains(&format!("{respaldo}/archivo"))
        );
    }
}
