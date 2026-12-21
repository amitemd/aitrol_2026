use super::super::{
    capacidad::ProgramaOrden,
    datos::{Consumo, Orden},
    vista::opciones,
};
use super::{RUTA, Resumen};
use crate::vista_acceso::escapar as e;
use std::fmt::Write;

fn cantidad(n: u64) -> String {
    super::super::super::xml_compra::decimal(n, 3)
}
fn monto(n: u64) -> String {
    format!("USD {}", super::super::super::xml_compra::decimal(n, 2))
}
fn decimal(n: u64) -> String {
    super::super::super::xml_compra::decimal(n, 2)
}
fn etiqueta(tipo: &str, clase: Option<&str>) -> &'static str {
    match tipo {
        "consumo" => "Consumo de materiales",
        "produccion" => "Ingreso de producción",
        "conversion" if clase == Some("mano_obra") => "Mano de obra",
        "conversion" => "Costos indirectos",
        _ => "Movimiento",
    }
}

pub(in crate::modulos::comercial::fabricacion) fn seccion(
    o: &Orden,
    lineas: &[Consumo],
    programa: &ProgramaOrden,
    r: &Resumen,
    contabilizar: bool,
    clave: &str,
) -> String {
    let editable = o.estado == "planificada" && contabilizar;
    if !editable && r.lotes.is_empty() {
        return String::new();
    }
    let ruta = format!("{RUTA}/ordenes/{}", o.id);
    let mut html = format!(
        r#"<section class="factura-seccion"><h2><i class="bi bi-boxes"></i> Producción parcial y costos</h2><div class="row g-2 mb-3"><div class="col-sm-6 col-lg-3"><div class="border rounded p-2"><small class="text-body-secondary">Materiales aplicados</small><div class="fw-semibold">{}</div></div></div><div class="col-sm-6 col-lg-3"><div class="border rounded p-2"><small class="text-body-secondary">Conversión</small><div class="fw-semibold">{}</div></div></div><div class="col-sm-6 col-lg-3"><div class="border rounded p-2"><small class="text-body-secondary">Producto terminado</small><div class="fw-semibold">{}</div></div></div><div class="col-sm-6 col-lg-3"><div class="border rounded p-2 bg-primary-subtle"><small>Producción en proceso</small><div class="fw-semibold">{}</div></div></div></div>"#,
        monto(r.materiales_capitalizados),
        monto(r.conversion),
        monto(r.costo_terminado),
        monto(r.saldo)
    );
    if editable {
        write!(html,r#"<details class="border rounded p-3 mb-2"><summary class="fw-semibold"><i class="bi bi-box-arrow-up me-1"></i> Registrar consumo de materiales</summary><form class="mt-3" method="post" action="{ruta}/parciales/consumir" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}"><input type="hidden" name="clave_operacion" value="{clave}"><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Material</th><th class="text-end">Plan pendiente</th><th>Consumo</th><th>Merma</th></tr></thead><tbody>"#).unwrap();
        for (id, _, nombre, plan, merma, real, merma_real, _, _, _, _) in lineas {
            let pendiente =
                (*plan + *merma).saturating_sub(real.unwrap_or(0) + merma_real.unwrap_or(0));
            write!(html,r#"<tr><td>{}</td><td class="text-end">{}</td><td><input name="cantidad_real[{id}]" type="number" min="0" step="0.001" value="0" class="form-control" aria-label="Consumo de {}"></td><td><input name="merma_real[{id}]" type="number" min="0" step="0.001" value="0" class="form-control" aria-label="Merma de {}"></td></tr>"#,e(nombre),cantidad(pendiente),e(nombre),e(nombre)).unwrap();
        }
        write!(html,r#"</tbody></table></div>{}<div class="mt-2"><label class="form-label">Observación</label><input name="motivo" class="form-control" maxlength="250"></div><button class="btn btn-primary mt-3"><i class="bi bi-check2"></i> Contabilizar consumo</button></form></details>"#,opciones("id_cuenta_merma","Cuenta de merma extraordinaria","cuentas-merma",None,false)).unwrap();
        write!(html,r#"<details class="border rounded p-3 mb-2"><summary class="fw-semibold"><i class="bi bi-calculator me-1"></i> Asignar mano de obra o costos indirectos</summary><form class="row g-3 mt-1" method="post" action="{ruta}/parciales/convertir" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}"><input type="hidden" name="clave_operacion" value="{clave}"><div class="col-md-6"><label class="form-label">Tipo de costo</label><select class="form-select" name="clase_conversion" required><option value="mano_obra">Mano de obra</option><option value="indirectos">Costos indirectos</option></select></div><div class="col-md-6"><label class="form-label">Costo aplicado (USD)</label><input class="form-control" type="number" name="importe" min="0.01" step="0.01" required></div><div class="col-12"><label class="form-label">Partida contable de gasto</label><select name="id_fuente_linea" class="form-select" data-select2-url="{ruta}/costos-disponibles" data-select2-placeholder="Busca asiento, cuenta o concepto" required><option></option></select><p class="form-text">El costo seleccionado pasa a producción en proceso por el importe disponible de la partida.</p></div><div class="col-md-6"><label class="form-label">Operación (opcional)</label><select name="id_operacion_ruta" class="form-select"><option value="">General de la orden</option>"#).unwrap();
        for (id, _, centro, nombre, _) in &programa.operaciones {
            if programa
                .ejecucion
                .iter()
                .any(|(op, estado, _, _, _)| op == id && estado != "pendiente")
            {
                write!(
                    html,
                    r#"<option value="{id}">{} · {}</option>"#,
                    e(centro),
                    e(nombre)
                )
                .unwrap();
            }
        }
        html.push_str(r#"</select></div><div class="col-md-6"><label class="form-label">Observación</label><input name="motivo" class="form-control" maxlength="250"></div><div class="col-12"><button class="btn btn-primary"><i class="bi bi-check2"></i> Contabilizar costo</button></div></form></details>"#);
        let pendiente = o.cantidad.saturating_sub(r.producida);
        write!(html,r#"<details class="border rounded p-3 mb-2"><summary class="fw-semibold"><i class="bi bi-box-arrow-in-down me-1"></i> Ingresar productos terminados</summary><form class="row g-3 mt-1" method="post" action="{ruta}/parciales/producir" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}"><input type="hidden" name="clave_operacion" value="{clave}"><div class="col-md-6"><label class="form-label">Cantidad producida</label><input class="form-control" name="cantidad" type="number" min="0.001" max="{}" step="0.001" value="{}" required></div><div class="col-md-6"><label class="form-label">Costo a aplicar (USD)</label><input class="form-control" name="importe" type="number" min="0.01" max="{}" step="0.01" value="{}" required><div class="form-text">Saldo de producción en proceso: {}.</div></div><div class="col-12"><label class="form-label">Observación</label><input name="motivo" class="form-control" maxlength="250"></div><div class="col-12"><button class="btn btn-primary" {}><i class="bi bi-check2"></i> Contabilizar ingreso parcial</button></div></form></details>"#,cantidad(pendiente),cantidad(pendiente),decimal(r.saldo),decimal(r.saldo),monto(r.saldo),if pendiente==0||r.saldo==0{"disabled"}else{""}).unwrap();
        if !r.lotes.is_empty() {
            write!(html,r#"<details class="border rounded p-3 mb-2"><summary class="fw-semibold"><i class="bi bi-check2-circle me-1"></i> Cerrar producción</summary><form class="mt-3" method="post" action="{ruta}/parciales/cerrar" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}"><p class="small text-body-secondary">Cantidad ingresada: {} de {}. Saldo por aplicar: {}.</p><label class="form-label">Motivo o referencia del cierre</label><input name="motivo" class="form-control" maxlength="250" required><button class="btn btn-success mt-3" {}>Cerrar orden</button></form></details>"#,cantidad(r.producida),cantidad(o.cantidad),monto(r.saldo),if r.saldo!=0||r.producida==0{"disabled"}else{""}).unwrap();
        }
    }
    if !r.lotes.is_empty() {
        let ultimo = r.lotes.iter().find(|l| l.9.is_none()).map(|l| l.0);
        html.push_str(r#"<h3 class="h6 mt-3">Movimientos contabilizados</h3><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Fecha / movimiento</th><th class="text-end">Cantidad</th><th class="text-end">Costo</th><th>Asiento</th><th class="text-end">Acciones</th></tr></thead><tbody>"#);
        for (
            id,
            tipo,
            fecha,
            motivo,
            cant,
            costo,
            merma,
            clase,
            asiento,
            reversa,
            fuente,
            operacion,
        ) in &r.lotes
        {
            write!(html,r#"<tr><td><strong>{}</strong><div class="small text-body-secondary">{} · {}</div><div class="small text-body-secondary">{}</div></td><td class="text-end">{}</td><td class="text-end">{}<div class="small text-body-secondary">{}</div></td><td>"#,etiqueta(tipo,clase.as_deref()),e(fecha),id,e(motivo.as_deref().unwrap_or("")),if *cant>0{cantidad(*cant)}else{"—".into()},monto(*costo),if *merma>0{format!("Merma: {}",monto(*merma))}else{String::new()}).unwrap();
            if let Some(asiento) = asiento {
                write!(html,r#"<a class="btn btn-sm btn-outline-primary" href="/contabilidad/asientos/{asiento}" title="Ver asiento"><i class="bi bi-journal-text"></i> {asiento}</a>"#).unwrap();
            }
            if let Some(fuente) = fuente {
                write!(html,r#"<a class="small d-block" href="/contabilidad/asientos/{fuente}">Origen {fuente}</a>"#).unwrap();
            }
            if let Some(operacion) = operacion {
                write!(html,r#"<a class="small d-block" href="/inventarios/movimientos/{operacion}">Inventario {operacion}</a>"#).unwrap();
            }
            if let Some(reversa) = reversa {
                write!(html,r#"<a class="small d-block text-danger" href="/contabilidad/asientos/{reversa}">Reversión {reversa}</a>"#).unwrap();
            }
            html.push_str(r#"</td><td class="text-end">"#);
            if editable && ultimo == Some(*id) && reversa.is_none() {
                write!(html,r#"<details><summary class="btn btn-sm btn-outline-danger" title="Revertir movimiento"><i class="bi bi-arrow-counterclockwise"></i></summary><form method="post" class="mt-2" action="{ruta}/parciales/{id}/revertir" data-ajax-action data-ajax-urlencoded data-ajax-destino="{ruta}"><input name="motivo" class="form-control form-control-sm mb-2" maxlength="250" placeholder="Motivo" required><button class="btn btn-sm btn-outline-danger">Confirmar</button></form></details>"#).unwrap();
            }
            html.push_str("</td></tr>");
        }
        html.push_str("</tbody></table></div>");
    }
    if !r.materiales.is_empty() {
        html.push_str(r#"<details class="mt-3"><summary class="fw-semibold">Historial de materiales y merma</summary><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Movimiento</th><th>Material</th><th class="text-end">Cantidad</th><th class="text-end">Merma total</th><th class="text-end">Merma normal</th><th class="text-end">Costo</th><th>Kardex</th></tr></thead><tbody>"#);
        for (lote, nombre, cant, merma, normal, costo, _, operacion, reversa) in &r.materiales {
            write!(html,r#"<tr><td>#{lote}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td><a href="/inventarios/movimientos/{operacion}">Salida {operacion}</a>"#,e(nombre),cantidad(*cant),cantidad(*merma),cantidad(*normal),monto(*costo)).unwrap();
            if let Some(reversa) = reversa {
                write!(html,r#"<a class="d-block text-danger" href="/inventarios/movimientos/{reversa}">Reversión {reversa}</a>"#).unwrap();
            }
            html.push_str("</td></tr>");
        }
        html.push_str("</tbody></table></div></details>");
    }
    html.push_str("</section>");
    html
}
