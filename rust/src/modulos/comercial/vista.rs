use std::fmt::Write;

use crate::vista_acceso::escapar;

use super::dominio::{Detalle, Documento, Filtros, Pagina, Registro};
use super::cartera_proveedores::{self, PagoCompra};

#[derive(Default)]
pub struct Acciones {
    pub(super) pagos_compra: Option<std::collections::BTreeMap<u64, PagoCompra>>,
    pub ver_proveedores: bool,
    pub crear: bool,
    pub actualizar: bool,
    pub crear_liquidacion: bool,
    pub actualizar_liquidacion: bool,
    pub asiento: bool,
    pub contabilizar: bool,
    pub cobrar: bool,
    pub retencion: bool,
    pub devolucion: bool,
    pub nota_credito: bool,
    pub guia_venta: bool,
    pub recepcion: bool,
    pub aprobaciones: bool,
    pub seguimiento: bool,
    pub bandeja_sri: bool,
}

pub(in crate::modulos) fn documentos_vacios(icono: &str, con_filtros: bool) -> String {
    let mensaje = if con_filtros {
        "No hay documentos con estos filtros"
    } else {
        "Todavía no hay documentos"
    };
    format!(r#"<div class="text-center clientes-vacio tabla-vacio-contenido"><span class="clientes-icono mx-auto mb-3" aria-hidden="true"><i class="bi {icono}"></i></span><p class="fw-semibold mb-0">{mensaje}</p></div>"#)
}

pub fn listado(registro: Registro, ruta: &str, filtros: &Filtros<'_>, pagina: &Pagina, acciones: &Acciones) -> String {
    let factura = matches!(registro, Registro::Venta | Registro::Compra);
    let solo_liquidaciones=ruta==super::liquidacion::RUTA;
    let titulo = match registro {
        Registro::Venta => "Lista de ventas",
        Registro::Compra if solo_liquidaciones => "Liquidaciones de compra",
        Registro::Compra => "Lista de compras",
        _ => registro.titulo(),
    };
    let orden = matches!(registro, Registro::OrdenCompra);
    let icono = if orden {"bi-clipboard-check"} else if factura {"bi-receipt-cutoff"} else {"bi-receipt"};
    let q = escapar(filtros.q);
    let desde = escapar(filtros.desde.unwrap_or_default());
    let hasta = escapar(filtros.hasta.unwrap_or_default());
    let por_pagina = filtros.por_pagina;
    let total = pagina.total;
    let (tercero, subtitulo) = if registro.origen().0 == "ventas" { ("Cliente","Ventas") } else { ("Proveedor","Compras") };
    let auditoria_visible = factura || orden || subtitulo == "Ventas";
    let numero_titulo = if matches!(registro,Registro::Compra) { "Número de comprobante" } else { "Número" };
    let buscar_texto = if matches!(registro,Registro::Compra) { "Número, clave de acceso o proveedor" }
        else if registro.origen().0 == "ventas" { "Número o cliente" } else { "Número o proveedor" };
    let limpiar = if !filtros.q.is_empty() || filtros.desde.is_some() || filtros.hasta.is_some()
        || filtros.compras.as_ref().is_some_and(|f|!f.destino.is_empty()||(!solo_liquidaciones&&!f.comprobante.is_empty())||f.comprobante=="reembolso") {
        format!(r#"<a class="btn btn-outline-secondary" href="{ruta}" data-ajax-list-link>Limpiar</a>"#)
    } else { String::new() };
    let registros=if total==1 {"documento"}else{"documentos"};
    let total_visible = |valor: u64| if factura { super::reportes_web::decimal(valor.into(),2) } else { importe(valor) };
    let crear = match (registro, acciones.crear) {
        (Registro::Compra, true) => r#"<a class="btn btn-primary listado-cabecera-alta" href="/compras/documentos/crear" data-workspace-link="compras.documentos.create" data-workspace-label="Nueva compra" data-workspace-forward aria-label="Nueva compra"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nueva compra</span></a>"#,
        (Registro::Venta, true) => r#"<a class="btn btn-primary listado-cabecera-alta" href="/ventas/documentos/crear" data-workspace-link="ventas.documentos.create" data-workspace-label="Nueva factura" data-workspace-forward aria-label="Nueva factura"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nueva factura</span></a>"#,
        (Registro::CotizacionVenta, true) => r#"<a class="btn btn-primary listado-cabecera-alta" href="/ventas/cotizaciones/crear" data-workspace-link="ventas.cotizaciones.create" data-workspace-label="Nueva cotización" data-workspace-forward aria-label="Nueva cotización"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nueva cotización</span></a>"#,
        (Registro::RetencionCompra, true) => r#"<a class="btn btn-primary listado-cabecera-alta" href="/compras/retenciones/crear" data-workspace-link="compras.retenciones.create" data-workspace-label="Nueva retención" data-workspace-forward aria-label="Nueva retención" title="Nueva retención"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nueva retención</span></a>"#,
        (Registro::RetencionVenta, true) => r#"<a class="btn btn-primary listado-cabecera-alta" href="/ventas/retenciones/crear" data-workspace-link="ventas.retenciones.create" data-workspace-label="Nueva retención recibida" data-workspace-forward aria-label="Nueva retención recibida" title="Nueva retención recibida"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nueva retención</span></a>"#,
        (Registro::OrdenCompra, true) => r#"<a class="btn btn-primary listado-cabecera-alta" href="/compras/ordenes-compra/crear" data-workspace-link="compras.ordenes-compra.create" data-workspace-label="Nueva orden de compra" data-workspace-forward aria-label="Nueva orden de compra"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nueva orden de compra</span></a>"#,
        (Registro::NotaCreditoVenta, true) => r#"<a class="btn btn-primary listado-cabecera-alta" href="/ventas/notas-credito/crear" data-workspace-link="ventas.notas-credito.create" data-workspace-label="Nueva nota de crédito" data-workspace-forward aria-label="Nueva nota de crédito" title="Nueva nota de crédito"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nueva nota de crédito</span></a>"#,
        (Registro::NotaCreditoCompra, true) => r#"<a class="btn btn-primary listado-cabecera-alta" href="/compras/notas-credito/crear" data-workspace-link="compras.notas-credito.create" data-workspace-label="Nueva nota de crédito" data-workspace-forward aria-label="Nueva nota de crédito" title="Nueva nota de crédito"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nueva nota de crédito</span></a>"#,
        (Registro::NotaDebitoVenta, true) => r#"<a class="btn btn-primary listado-cabecera-alta" href="/ventas/notas-debito/crear" data-workspace-link="ventas.notas-debito.create" data-workspace-label="Nueva nota de débito" data-workspace-forward aria-label="Nueva nota de débito" title="Nueva nota de débito"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Nueva nota de débito</span></a>"#,
        (Registro::NotaDebitoCompra, true) => r#"<a class="btn btn-primary listado-cabecera-alta" href="/compras/notas-debito/crear" data-workspace-link="compras.notas-debito.create" data-workspace-label="Registrar nota de débito" data-workspace-forward aria-label="Registrar nota de débito" title="Registrar nota de débito"><i class="bi bi-plus-lg me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Registrar nota de débito</span></a>"#,
        _ => "",
    };
    let aprobaciones = if matches!(registro, Registro::OrdenCompra) && acciones.aprobaciones {
        r#"<a class="btn btn-outline-primary" href="/compras/ordenes-compra/aprobaciones" data-workspace-link="compras.aprobaciones.index" data-workspace-label="Aprobaciones de compra" data-workspace-forward>Aprobaciones</a>"#
    } else { "" };
    let solicitudes = if matches!(registro, Registro::OrdenCompra) {
        r#"<a class="btn btn-outline-primary" href="/compras/acuerdos" data-workspace-link="compras.acuerdos.index" data-workspace-label="Acuerdos marco de compra" data-workspace-forward>Acuerdos marco</a><a class="btn btn-outline-primary" href="/compras/solicitudes" data-workspace-link="compras.solicitudes.index" data-workspace-label="Solicitudes de compra" data-workspace-forward>Solicitudes</a><a class="btn btn-outline-primary" href="/compras/presupuestos" data-workspace-link="compras.presupuestos.index" data-workspace-label="Presupuestos de compra" data-workspace-forward>Presupuestos</a>"#
    } else { "" };
    let seguimiento = if matches!(registro, Registro::Compra | Registro::OrdenCompra) && acciones.seguimiento {
        r#"<a class="btn btn-outline-primary listado-cabecera-accion" href="/compras/seguimiento" data-workspace-link="compras.seguimiento" data-workspace-label="Seguimiento de abastecimiento" data-workspace-forward aria-label="Seguimiento de abastecimiento" title="Seguimiento de abastecimiento"><i class="bi bi-bar-chart-line me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Seguimiento</span></a>"#
    } else { "" };
    let bandeja = if acciones.bandeja_sri && matches!(registro, Registro::Venta | Registro::RetencionCompra | Registro::NotaDebitoVenta | Registro::NotaCreditoVenta | Registro::Compra | Registro::RetencionVenta | Registro::NotaCreditoCompra | Registro::NotaDebitoCompra) {
        let tipo = match registro {Registro::Venta=>"facturas",Registro::NotaDebitoVenta=>"notas-debito",Registro::NotaCreditoVenta=>"notas-credito",Registro::Compra if solo_liquidaciones=>"liquidaciones",Registro::Compra=>"facturas-recibidas",Registro::RetencionVenta=>"retenciones-recibidas",Registro::NotaCreditoCompra=>"notas-credito-recibidas",Registro::NotaDebitoCompra=>"notas-debito-recibidas",_=>"retenciones"};
        format!(r#"<a class="btn btn-outline-primary listado-cabecera-accion" href="{}?tipo={tipo}" data-workspace-link="tributario.comprobantes-electronicos.{tipo}" data-workspace-label="Comprobantes electrónicos" data-workspace-forward aria-label="Comprobantes electrónicos" title="Comprobantes electrónicos"><i class="bi bi-file-earmark-check d-md-none" aria-hidden="true"></i><span class="d-none d-md-inline">Comprobantes electrónicos</span></a>"#,super::electronicos::RUTA)
    } else { String::new() };
    let cuentas_hospitalarias = if matches!(registro, Registro::Venta) {
        r#"<a class="btn btn-outline-primary listado-cabecera-accion" href="/administracion/cuentas-hospitalarias" data-workspace-link="hospitalizacion.cuentas" data-workspace-label="Cuentas hospitalarias" data-workspace-forward aria-label="Cuentas hospitalarias" title="Cuentas hospitalarias"><i class="bi bi-hospital d-md-none" aria-hidden="true"></i><span class="d-none d-md-inline">Cuentas hospitalarias</span></a>"#
    } else { "" };
    let opcion_adicional = match registro {
        Registro::Venta if acciones.crear && acciones.cobrar => r#"<a class="btn btn-outline-primary listado-cabecera-accion" href="/ventas/punto-de-venta" data-workspace-link="ventas.pos.index" data-workspace-label="Punto de venta" data-workspace-forward title="Punto de venta" aria-label="Punto de venta"><i class="bi bi-shop me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Punto de venta</span></a>"#,
        Registro::NotaCreditoCompra if acciones.crear => r#"<a class="btn btn-outline-primary listado-cabecera-accion" href="/compras/notas-credito/importar" data-workspace-link="compras.notas-credito.importar" data-workspace-label="Nota electrónica recibida" data-workspace-forward title="Importar nota electrónica" aria-label="Importar nota electrónica"><i class="bi bi-file-earmark-arrow-down me-md-1" aria-hidden="true"></i><span class="d-none d-md-inline">Importar XML</span></a>"#,
        _ => "",
    };
    let liquidaciones=if acciones.crear_liquidacion {
        let clase=if solo_liquidaciones{"btn-primary"}else{"btn-outline-primary"};
        let reembolso=if solo_liquidaciones {format!(r#"<a class="btn btn-outline-primary listado-cabecera-accion" href="{}/crear?modo=reembolso" data-workspace-link="proveedores.liquidaciones.reembolso" data-workspace-label="Reembolso a empleado" data-workspace-forward title="Reembolso a empleado" aria-label="Reembolso a empleado"><i class="bi bi-person-badge me-md-1"></i><span class="d-none d-md-inline">Reembolso</span></a>"#,super::liquidacion::RUTA)}else{String::new()};
        format!(r#"{reembolso}<a class="btn {clase} listado-cabecera-accion" href="{}/crear" data-workspace-link="proveedores.liquidaciones.crear" data-workspace-label="Nueva liquidación" data-workspace-forward title="Nueva liquidación de compra" aria-label="Nueva liquidación de compra"><i class="bi bi-receipt me-md-1"></i><span class="d-none d-md-inline">Nueva liquidación</span></a>"#,super::liquidacion::RUTA)
    }else{String::new()};
    let clasificacion=filtros.compras.as_ref().map(|f|{
        let opcion=|valor:&str,texto:&str,actual:&str|format!(r#"<option value="{valor}" {}>{texto}</option>"#,if valor==actual{"selected"}else{""});
        let comprobantes=if solo_liquidaciones{[("liquidacion","Todas las liquidaciones"),("reembolso","Reembolso a empleado")].into_iter().map(|(v,t)|opcion(v,t,f.comprobante)).collect::<String>()}
            else if f.liquidaciones{[("","Todos"),("factura","Facturas de compra"),("liquidacion","Liquidaciones de compra"),("reembolso","Reembolso a empleado")].into_iter().map(|(v,t)|opcion(v,t,f.comprobante)).collect::<String>()}else{opcion("","Facturas de compra",f.comprobante)};
        let destinos=[("","Todos"),("inventario","Inventario (incluye materia prima)"),("materia_prima","Materia prima de recetas"),("activo","Activos vinculados"),("gasto","Gastos y servicios"),("mixta","Compra mixta"),("sin_clasificar","Sin clasificación")].into_iter().map(|(v,t)|opcion(v,t,f.destino)).collect::<String>();
        format!(r#"<div class="col-12 col-sm-6 col-lg-auto"><label class="form-label" for="comprobante">Comprobante</label><select class="form-select" id="comprobante" name="comprobante">{comprobantes}</select></div><div class="col-12 col-sm-6 col-lg-auto"><label class="form-label" for="destino">Destino de compra</label><select class="form-select" id="destino" name="destino">{destinos}</select></div>"#)
    }).unwrap_or_default();
    let columna_destino=if filtros.compras.is_some(){"<th>Destino</th>"}else{""};
    let ver_pagos = matches!(registro, Registro::Compra) && acciones.pagos_compra.is_some();
    let (titulos_estado, cuentas) = if ver_pagos {
        (cartera_proveedores::COLUMNAS_PAGO, r#"<a class="btn btn-outline-primary" href="/proveedores/reportes/cuentas-por-pagar" data-workspace-link="proveedores.reportes.cuentas-por-pagar" data-workspace-label="Cuentas por pagar" data-workspace-forward><i class="bi bi-wallet2 me-1" aria-hidden="true"></i>Cuentas por pagar</a>"#)
    } else { ("<th>Estado</th>", "") };
    let titulos_auditoria = if auditoria_visible {
        "<th>Creado por</th><th>Creado el</th><th>Modificado por</th><th>Modificado el</th>"
    } else { "" };
    let seguimiento_orden=if orden && !seguimiento.is_empty() {format!(r#"<span class="d-none d-md-inline-flex">{seguimiento}</span>"#)} else {String::new()};
    let acciones_orden=if orden {format!("{solicitudes}{aprobaciones}{seguimiento_orden}")} else {String::new()};
    let seguimiento_cabecera=if orden && !seguimiento.is_empty() {format!(r#"<span class="d-md-none">{seguimiento}</span>"#)} else {seguimiento.to_owned()};
    let mut html = format!(
        r#"<div class="app-content-header clientes-cabecera">
      <div class="container-fluid d-flex flex-nowrap flex-md-wrap align-items-center justify-content-between gap-2 gap-md-3">
      <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo"><span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span>
      <div><h1 class="mb-0 fs-3 fw-semibold">{titulo}</h1><p class="mb-0 text-body-secondary">{subtitulo}</p></div></div>
      <div class="d-flex flex-nowrap flex-md-wrap align-items-center gap-2 listado-cabecera-acciones">{crear}{liquidaciones}{opcion_adicional}{seguimiento_cabecera}{bandeja}{cuentas_hospitalarias}</div></div></div>
      <div class="app-content"><div class="container-fluid"><div class="card clientes-directorio" data-ajax-list>
      <form action="{ruta}" method="get" class="row g-2 align-items-end m-0 p-3 border-bottom" role="search" data-ajax-search>
        <div class="col-12 col-sm-5 col-lg-4"><label class="form-label" for="q">Buscar</label>
          <input class="form-control" id="q" type="search" name="q" value="{q}" maxlength="120" placeholder="{buscar_texto}"></div>
        <div class="col-6 col-sm-3 col-lg-auto"><label class="form-label" for="desde">Desde</label><input class="form-control" id="desde" type="date" name="desde" value="{desde}"></div>
        <div class="col-6 col-sm-3 col-lg-auto"><label class="form-label" for="hasta">Hasta</label><input class="form-control" id="hasta" type="date" name="hasta" value="{hasta}"></div>
        {clasificacion}
        <div class="col-auto d-flex flex-wrap gap-2"><input type="hidden" name="per_page" value="{por_pagina}"><button class="btn btn-outline-primary" type="submit">Filtrar</button>{acciones_orden}{limpiar}</div>
        <div class="col-auto">{cuentas}</div>
      </form>
      <div class="px-3 py-2 small text-body-secondary border-bottom">{total} {registros}</div>
      <div class="table-responsive"><table class="table table-hover align-middle mb-0"><caption class="visually-hidden">{titulo}</caption>
      <thead class="clientes-tabla-cabecera"><tr><th>{numero_titulo}</th><th>Fecha</th><th>{tercero}</th>{columna_destino}<th class="text-end">Total</th>{titulos_estado}{titulos_auditoria}<th scope="col" class="text-end">Acciones</th></tr></thead><tbody>"#
    );
    if pagina.documentos.is_empty() {
        let columnas = (if ver_pagos { 12 } else if auditoria_visible { 10 } else { 6 })+usize::from(filtros.compras.is_some());
        let con_filtros = !filtros.q.is_empty() || filtros.desde.is_some() || filtros.hasta.is_some()
            || filtros.compras.as_ref().is_some_and(|f| !f.destino.is_empty() || (!f.comprobante.is_empty() && !solo_liquidaciones));
        write!(html,r#"<tr><td colspan="{columnas}">{}</td></tr>"#, documentos_vacios(icono, con_filtros)).unwrap();
    }
    for d in &pagina.documentos {
        let (estado, clase) = if matches!(registro, Registro::Venta) {
            d.estado_venta()
        } else {
            match (d.anulado,d.acciones.estado_aprobacion.as_deref()) {
                (true,_) => ("Anulado", "text-bg-secondary"),
                (false,Some("pendiente")) => ("Pendiente de aprobación", "text-bg-warning"),
                (false,Some("rechazada")) => ("Rechazada", "text-bg-danger"),
                (false,Some("aprobada")) => ("Aprobada", "text-bg-success"),
                _ => ("Vigente", "text-bg-success"),
            }
        };
        let mut referencia=String::new();
        let mut destino_compra=String::new();
        if filtros.compras.is_some() {
            let etiqueta=if d.acciones.reembolso{"Reembolso"}else if d.acciones.liquidacion{"Liquidación de compra"}else{"Factura de compra"};
            let clase=if d.acciones.liquidacion{"text-bg-info"}else{"text-bg-light"};
            write!(referencia,r#"<span class="badge {clase} d-inline-block mt-1">{etiqueta}</span>"#).unwrap();
            let destinos:Vec<_>=d.acciones.destinos_compra.split(',').filter(|s|!s.is_empty()).collect();
            destino_compra.push_str(r#"<td><div class="d-flex flex-wrap gap-1">"#);
            for destino in &destinos {
                let (texto,clase)=match *destino{
                    "inventario"=>("Inventario","text-bg-primary"),"materia_prima"=>("Materia prima","text-bg-info"),
                    "activo"=>("Activo fijo","text-bg-success"),"gasto"=>("Gasto / servicio","text-bg-secondary"),_=>continue,
                };
                write!(destino_compra,r#"<span class="badge {clase}">{texto}</span>"#).unwrap();
            }
            if destinos.is_empty(){destino_compra.push_str(r#"<span class="text-body-secondary small">Sin clasificación</span>"#);}
            destino_compra.push_str("</div></td>");
        }
        if let Some(clave)=&d.acciones.clave_compra {
            write!(referencia,r#"<small class="d-block fw-normal text-body-secondary text-break">Clave: {}</small>"#,escapar(clave)).unwrap();
        }
        let mut estado_adicional=String::new();
        if matches!(registro, Registro::Venta) {
            let cartera = d.acciones.cartera;
            if let Some(etiqueta) = d.etiqueta_saldo_venta() {
                let saldo = cartera.saldo(d.total);
                let monto = if saldo == 0 { String::new() } else { format!(" · USD {}", super::reportes_web::decimal(saldo.abs(), 2)) };
                write!(estado_adicional,r#"<small class="d-block text-body-secondary mt-1">{etiqueta}{monto}</small>"#).unwrap();
            }
            for (etiqueta, monto) in [("Acreditado", cartera.acreditado), ("Cobrado", cartera.cobrado)] {
                if monto > 0 {
                    write!(estado_adicional,r#"<small class="d-block text-body-secondary">{etiqueta} · USD {}</small>"#, super::reportes_web::decimal(monto.into(), 2)).unwrap();
                }
            }
        }
        if let Some(sri)=d.acciones.estado_sri.as_deref().filter(|_| d.acciones.mostrar_estado_sri) {
            let (etiqueta,clase)=super::sri::etiqueta(sri);
            write!(estado_adicional,r#"<span class="badge {clase} mt-1">SRI · {}</span>"#,escapar(etiqueta)).unwrap();
            if ver_pagos && d.acciones.liquidacion{referencia.push_str(&estado_adicional);}
        }
        if d.acciones.asiento.is_some() || d.acciones.reversion.is_some() {
            let numero=d.acciones.asiento.map(|(_,n)|format!("Asiento N.º {n}"));
            let reversion=d.acciones.reversion.map(|(_,n)|format!("Reversión N.º {n}"));
            write!(referencia,r#"<small class="d-block fw-normal text-body-secondary">{}</small>"#,
                [numero,reversion].into_iter().flatten().collect::<Vec<_>>().join(" · ")).unwrap();
        }
        let mut auditoria = String::new();
        if auditoria_visible {
            for celda in &d.acciones.auditoria {
                write!(auditoria,r#"<td class="text-nowrap">{}</td>"#,escapar(celda.as_deref().unwrap_or("—"))).unwrap();
            }
        }
        let detalle = match registro {
            Registro::Venta => format!("Factura {}",escapar(&d.numero)),
            Registro::Compra if d.acciones.liquidacion => format!("Liquidación {}",escapar(&d.numero)),
            Registro::Compra => format!("Factura de compra {}",escapar(&d.numero)),
            _ => "Detalle del documento".to_owned(),
        };
        let menu=menu_documento(registro,ruta,d,acciones);
        let mut nombre = escapar(&d.tercero);
        let mut celdas = String::new();
        if ver_pagos {
            let pago = acciones.pagos_compra.as_ref().and_then(|pagos| pagos.get(&d.id));
            if acciones.ver_proveedores {
                cartera_proveedores::enlace_cuenta(&mut nombre, pago.and_then(|p| p.proveedor), None);
            }
            cartera_proveedores::celdas_pago(&mut celdas, pago);
        } else {
            write!(celdas, r#"<td><span class="badge rounded-pill {clase}">{estado}</span>{estado_adicional}</td>"#).unwrap();
        }
        let ruta_fila=if d.acciones.liquidacion{super::liquidacion::RUTA}else{ruta};
        let apertura=if d.acciones.liquidacion{format!(r#"data-workspace-link="proveedores.liquidaciones.{}" data-workspace-label="{detalle}" data-workspace-forward"#,d.id)}
            else if orden {format!(r#"data-workspace-link="compras.ordenes-compra.{}" data-workspace-label="{detalle}" data-workspace-forward"#,d.id)}else{format!(r#"data-ajax-open="{detalle}""#)};
        write!(
            html,
            r#"<tr><th scope="row"><a href="{ruta_fila}/{}" {apertura}>{}</a>{referencia}</th><td class="text-nowrap">{}</td><td>{nombre}</td>{destino_compra}
            <td class="text-end">{}</td>
            {celdas}{auditoria}
            <td class="text-end"><div class="d-inline-flex gap-1 align-items-center"><a href="{ruta_fila}/{}" class="btn btn-sm btn-outline-secondary accion-fila-icono"
                title="Ver detalle" aria-label="{detalle}" {apertura}>
                <i class="bi bi-eye" aria-hidden="true"></i></a>{menu}</div></td></tr>"#,
            d.id,
            escapar(&d.numero),
            escapar(&d.fecha),
            total_visible(d.total),
            d.id,
        )
        .unwrap();
    }
    let paginacion = paginacion_documentos(ruta,filtros,pagina);
    write!(html,r#"</tbody></table></div><div class="card-footer">{paginacion}</div></div></div></div>"#).unwrap();
    html
}

fn paginacion_documentos(ruta: &str, filtros: &Filtros<'_>, pagina: &Pagina) -> String {
    let q = super::reportes_web::codificar(filtros.q);
    let desde = filtros.desde.unwrap_or("");
    let hasta = filtros.hasta.unwrap_or("");
    let por_pagina = filtros.por_pagina;
    let compras=filtros.compras.as_ref().map(|f|format!("&amp;comprobante={}&amp;destino={}",super::reportes_web::codificar(f.comprobante),super::reportes_web::codificar(f.destino))).unwrap_or_default();
    paginacion_tabla(filtros.pagina,pagina.total,por_pagina,pagina.documentos.len(),
        |pagina| format!("{ruta}?q={q}&amp;desde={desde}&amp;hasta={hasta}&amp;per_page={por_pagina}{compras}&amp;page={pagina}"))
}

pub(in crate::modulos) fn paginacion_tabla(p: u64, n: u64, por_pagina: u64, cantidad: usize, enlace: impl Fn(u64) -> String) -> String {
    let inicio = (p - 1) * por_pagina;
    let resumen = match cantidad {
        0 if n == 0 => "0 registros".into(),
        0 => "No hay registros en esta página".into(),
        _ if n == 1 => "Mostrando 1 de 1 registro".into(),
        cantidad => format!("Mostrando {}-{} de {n} registros",inicio+1,inicio+cantidad as u64),
    };
    let mut html = format!(r#"<div class="d-flex flex-wrap align-items-center justify-content-between gap-2" data-tabla-paginacion><p class="tabla-resumen" role="status">{resumen}</p>"#);
    let ultima = n.div_ceil(por_pagina).min(1_000_000);
    if ultima > 1 {
        html.push_str(r#"<nav aria-label="Paginación de registros"><ul class="pagination pagination-sm mb-0">"#);
        if p > 1 {
            write!(html,r#"<li class="page-item"><a class="page-link" href="{}" rel="prev" aria-label="Anterior">&lt;</a></li>"#,enlace(p-1)).unwrap();
        } else {html.push_str(r#"<li class="page-item disabled"><span class="page-link" aria-disabled="true">&lt;</span></li>"#);}
        let paginas: std::collections::BTreeSet<_> = [1,2,ultima-1,ultima].into_iter()
            .chain(p.saturating_sub(3).max(1)..=p.saturating_add(3).min(ultima)).collect();
        let mut anterior = 0;
        for numero in paginas {
            if numero > anterior + 1 {
                html.push_str(r#"<li class="page-item disabled d-none d-sm-block" aria-hidden="true"><span class="page-link">...</span></li>"#);
            }
            if numero == p {
                write!(html,r#"<li class="page-item active" aria-current="page"><span class="page-link">{numero}</span></li>"#).unwrap();
            } else {
                write!(html,r#"<li class="page-item d-none d-sm-block"><a class="page-link" href="{}">{numero}</a></li>"#,enlace(numero)).unwrap();
            }
            anterior = numero;
        }
        if p < ultima {
            write!(html,r#"<li class="page-item"><a class="page-link" href="{}" rel="next" aria-label="Siguiente">&gt;</a></li>"#,enlace(p+1)).unwrap();
        } else {html.push_str(r#"<li class="page-item disabled"><span class="page-link" aria-disabled="true">&gt;</span></li>"#);}
        html.push_str("</ul></nav>");
    }
    html.push_str("</div>");
    html
}

fn menu_documento(registro:Registro,ruta:&str,d:&Documento,acciones:&Acciones)->String {
    let id=d.id;
    let base=format!("{ruta}/{id}");
    let mut menu=String::new();
    let agregar=|menu:&mut String,destino:&str,etiqueta:&str,icono:&str,modal:bool|{
        let apertura=if modal {format!(r#" data-ajax-open="{}""#,escapar(etiqueta))}else{String::new()};
        write!(menu,r#"<a href="{}" class="dropdown-item d-flex gap-2 align-items-center"{apertura}><i class="bi {icono}" aria-hidden="true"></i>{}</a>"#,
            escapar(destino),escapar(etiqueta)).unwrap();
    };
    if d.acciones.liquidacion {
        if acciones.cobrar && !d.anulado && acciones.pagos_compra.as_ref().and_then(|p|p.get(&id)).and_then(|p|p.saldo).is_some_and(|s|s>0) {
            agregar(&mut menu,&format!("/proveedores/pagos/{id}/crear"),"Registrar pago","bi-cash-coin",true);
        }
        if let Some((asiento,_))=d.acciones.asiento.filter(|_|acciones.asiento) {
            agregar(&mut menu,&format!("/contabilidad/asientos/{asiento}"),"Ver asiento","bi-journal-text",true);
        }
        if !d.anulado && !d.acciones.reembolso && acciones.retencion && d.acciones.asiento.is_some() {
            agregar(&mut menu,&format!("/compras/retenciones/crear?origen={id}"),"Generar retención","bi-percent",false);
        }
        if acciones.bandeja_sri {
            agregar(&mut menu,&format!("/tributario/comprobantes-electronicos/liquidaciones/{id}"),"Estado y archivos SRI","bi-file-earmark-check",false);
        }
        if acciones.actualizar_liquidacion && !d.anulado && !d.acciones.xml && !matches!(d.acciones.estado_sri.as_deref(),Some("AUTORIZADO"|"ANULADO"|"PENDIENTE_ANULAR")) {
            agregar(&mut menu,&format!("{}/{id}/anular",super::liquidacion::RUTA),"Anular liquidación","bi-x-circle",false);
        }
        return crate::modulos::clientes::presentacion::menu_contextual(&format!("acciones-comercial-{id}"),&menu);
    }
    if matches!(registro, Registro::Compra) && acciones.cobrar && !d.anulado
        && acciones.pagos_compra.as_ref().and_then(|pagos| pagos.get(&id)).and_then(|p| p.saldo).is_some_and(|saldo| saldo > 0) {
        agregar(&mut menu, &format!("/proveedores/pagos/{id}/crear"), "Registrar pago", "bi-cash-coin", true);
    }
    if matches!(registro,Registro::Venta) && acciones.cobrar && d.acciones.asiento.is_some() && !d.anulado && d.acciones.cartera.saldo(d.total)>0 {
        agregar(&mut menu,&format!("{base}/cobro"),"Registrar cobro","bi-cash-coin",false);
    }
    if matches!(registro,Registro::Venta|Registro::Compra) {
        agregar(&mut menu,&format!("{base}/trazabilidad"),"Ver trazabilidad","bi-diagram-3",true);
        if !d.anulado && acciones.retencion {
            let (url,etiqueta)=if matches!(registro,Registro::Venta) {
                ("/ventas/retenciones/crear","Agregar retención")
            }else{("/compras/retenciones/crear","Generar retención")};
            agregar(&mut menu,&format!("{url}?origen={id}"),etiqueta,"bi-percent",false);
        }
    }
    if let Some((id_asiento,_))=d.acciones.asiento.filter(|_|acciones.asiento) {
        agregar(&mut menu,&format!("/contabilidad/asientos/{id_asiento}"),"Ver asiento","bi-journal-text",true);
    } else if matches!(registro,Registro::Venta|Registro::Compra) && d.acciones.asiento.is_none() && !d.anulado && acciones.contabilizar {
        write!(menu,r#"<form method="post" action="{base}/contabilizar" data-ajax-action data-ajax-urlencoded
          data-accion-confirmar="¿Generar el asiento de esta factura?"><button class="dropdown-item d-flex gap-2 align-items-center" type="submit">
          <i class="bi bi-journal-plus" aria-hidden="true"></i>Generar asiento</button></form>"#).unwrap();
    }
    if matches!(registro,Registro::Compra) && d.acciones.respaldo {
        let numero=escapar(&d.numero);
        write!(menu,r#"<a href="{base}?respaldo=1" class="dropdown-item d-flex gap-2 align-items-center" data-ajax-open="Respaldo de compra {numero}"><i class="bi bi-file-earmark-text" aria-hidden="true"></i>Ver archivo</a>"#).unwrap();
    } else if matches!(registro,Registro::Compra) && acciones.actualizar {
        agregar(&mut menu,&format!("{base}/respaldo"),"Subir archivo","bi-upload",false);
    }
    if d.acciones.xml {
        if matches!(registro,Registro::NotaCreditoVenta|Registro::NotaDebitoVenta) {
            let clase=if matches!(registro,Registro::NotaCreditoVenta){"notas-credito"}else{"notas-debito"};
            let ficha = format!("/tributario/comprobantes-electronicos/{clase}/{id}/xml");
            if acciones.bandeja_sri {
                agregar(&mut menu,&format!("{ficha}/autorizado"),"Descargar XML","bi-download",false);
                if d.acciones.estado_sri.as_deref()==Some("AUTORIZADO") && !d.anulado { agregar(&mut menu,&format!("{ficha}/pdf"),"Descargar PDF","bi-file-earmark-pdf",false); }
            }
        } else {
            let sufijo=if matches!(registro,Registro::Venta) { "sri/xml" } else { "xml" };
            agregar(&mut menu,&format!("{base}/{sufijo}"),"Descargar XML","bi-download",false);
            if matches!(registro,Registro::Venta) && d.acciones.estado_sri.as_deref()==Some("AUTORIZADO") && !d.anulado { agregar(&mut menu,&format!("{base}/sri/pdf"),"Descargar PDF","bi-file-earmark-pdf",false); }
        }
    }
    if d.acciones.estado_sri.is_some() && matches!(registro,Registro::Venta) {
        agregar(&mut menu,&format!("{base}/sri"),"Ver log del SRI","bi-clock-history",true);
    }
    if acciones.bandeja_sri && d.acciones.mostrar_estado_sri {
        let tipo = match registro {
            Registro::Venta => Some("facturas"),
            Registro::Compra => Some("facturas-recibidas"),
            Registro::NotaCreditoVenta => Some("notas-credito"),
            Registro::NotaDebitoVenta => Some("notas-debito"),
            Registro::NotaCreditoCompra => Some("notas-credito-recibidas"),
            Registro::NotaDebitoCompra => Some("notas-debito-recibidas"),
            Registro::RetencionCompra => Some("retenciones"),
            Registro::RetencionVenta => Some("retenciones-recibidas"),
            _=>None,
        };
        if let Some(tipo)=tipo {
            agregar(&mut menu,&format!("/tributario/comprobantes-electronicos/{tipo}/{id}"),"Vigencia SRI","bi-clock-history",false);
        }
    }
    if matches!(registro,Registro::Venta) && acciones.nota_credito && !d.anulado && !d.credito_total() && d.acciones.xml && d.acciones.estado_sri.as_deref()==Some("AUTORIZADO") {
        agregar(&mut menu,&format!("{base}/nota-credito"),"Emitir nota de crédito","bi-file-earmark-minus",false);
    }
    if matches!(registro,Registro::Venta) && acciones.guia_venta && !d.anulado && d.acciones.xml {
        agregar(&mut menu,&format!("{base}/guia-remision"),"Guía de remisión","bi-truck",false);
    }
    if matches!(registro,Registro::NotaCreditoCompra) && acciones.guia_venta && d.acciones.devolucion_fisica && !d.anulado {
        agregar(&mut menu,&format!("{base}/guia-remision"),"Guía de devolución","bi-truck",false);
    }
    if matches!(registro,Registro::Compra) && d.acciones.cotejada && acciones.devolucion && !d.anulado {
        agregar(&mut menu,&format!("{base}/devoluciones"),"Devoluciones de mercadería","bi-box-arrow-up-right",false);
    }
    if matches!(registro,Registro::OrdenCompra) && acciones.recepcion {
        if acciones.aprobaciones && d.acciones.estado_aprobacion.is_some() {
            agregar(&mut menu,&format!("{base}/aprobacion"),"Revisar aprobación","bi-clipboard-check",false);
        }
        agregar(&mut menu,&format!("{base}/recepciones/gestionar"),"Recepciones de la orden","bi-box-arrow-in-down",false);
    }
    let anulable=match registro {
        Registro::Venta=>!d.acciones.xml && !d.credito_total() && !matches!(d.acciones.estado_sri.as_deref(),Some("AUTORIZADO"|"ANULADO"|"PENDIENTE_ANULAR"|"VIGENCIA_NO_AUTORIZADO")),
        Registro::RetencionCompra=>!matches!(d.acciones.estado_sri.as_deref(),Some("AUTORIZADO"|"ANULADO"|"PENDIENTE_ANULAR"|"VIGENCIA_NO_AUTORIZADO")),
        Registro::RetencionVenta|Registro::Compra=>!d.acciones.mostrar_estado_sri,
        Registro::CotizacionVenta=>true,
        Registro::OrdenCompra=>true,
        Registro::NotaCreditoVenta|Registro::NotaDebitoVenta|Registro::NotaDebitoCompra=>!d.acciones.xml,
        _=>false,
    };
    if acciones.actualizar && anulable && !d.anulado {
        if !menu.is_empty(){menu.push_str(r#"<hr class="dropdown-divider my-1">"#);}
        let etiqueta=match registro { Registro::Venta|Registro::Compra =>"Anular factura", Registro::OrdenCompra=>"Anular orden", Registro::CotizacionVenta=>"Anular cotización",Registro::NotaCreditoVenta|Registro::NotaDebitoVenta|Registro::NotaDebitoCompra=>"Anular nota", _=>"Anular retención" };
        agregar(&mut menu,&format!("{base}/anular"),etiqueta,"bi-x-circle",false);
    }
    crate::modulos::clientes::presentacion::menu_contextual(&format!("acciones-comercial-{id}"),&menu)
}

pub(super) fn formulario_respaldo(d: &Documento) -> String {
    format!(r#"<div class="app-content-header"><div class="container-fluid">
        <a href="/compras/documentos" class="text-decoration-none"><i class="bi bi-arrow-left" aria-hidden="true"></i> Facturas de compra</a>
        <h1 class="fs-3 mt-2 mb-0">Adjuntar respaldo de compra</h1></div></div>
        <div class="app-content"><div class="container-fluid">
        <form method="post" action="/compras/documentos/{}/respaldo" class="card" data-respaldo-compra>
          <div class="card-body"><p class="fw-semibold">{} · {}</p><div class="alert alert-danger" role="alert" hidden data-respaldo-error></div>
            <label class="form-label" for="respaldo-archivo">Archivo de respaldo</label>
            <input type="file" name="archivo" id="respaldo-archivo" class="form-control" accept="application/pdf,image/jpeg,image/png,image/webp" required>
            <p class="form-text mb-0">PDF, JPG, PNG o WebP de hasta 10 MB.</p>
          </div><div class="card-footer d-flex justify-content-end gap-2">
            <a href="/compras/documentos" class="btn btn-outline-secondary">Cancelar</a>
            <button type="submit" class="btn btn-primary">Guardar respaldo</button>
          </div></form></div></div>"#,d.id,escapar(&d.numero),escapar(&d.tercero))
}

pub(super) fn formulario_cobro(d: &Documento, hoy: &str, saldo: u64, cuentas: &[(u64,String,String)], clave: &str) -> String {
    let opciones=cuentas.iter().map(|(id,codigo,nombre)|format!(r#"<option value="{id}">{} · {}</option>"#,escapar(codigo),escapar(nombre))).collect::<String>();
    let deshabilitado=if cuentas.is_empty() { " disabled" } else { "" };
    let aviso=if cuentas.is_empty() { r#"<p class="alert alert-warning">Configura una caja o cuenta bancaria en USD para esta sucursal.</p>"# } else { "" };
    let maximo=super::xml_compra::decimal(saldo.min(10_000_000_000),2);
    format!(r#"<div class="app-content py-3"><div class="container-fluid">
        <form method="post" action="/ventas/documentos/{}/cobro" class="card" data-cobro-venta data-ajax-form data-ajax-urlencoded>
          <h1 class="card-header fs-5">Registrar cobro</h1>
          <div class="card-body"><p>{} · {}</p><p class="fw-semibold">Saldo por cobrar · USD {}</p>{aviso}
            <div class="alert alert-danger" role="alert" hidden data-respaldo-error></div>
            <input type="hidden" name="clave_operacion" value="{clave}">
            <div class="row g-3"><div class="col-md-6"><label class="form-label" for="cobro-cuenta">Caja o banco que recibió el pago</label><select id="cobro-cuenta" class="form-select" name="id_cuenta" required>
              <option value="">Seleccionar cuenta</option>{opciones}</select></div>
            <div class="col-md-6"><label class="form-label" for="cobro-fecha">Fecha del pago</label><input id="cobro-fecha" type="date" class="form-control" name="fecha" value="{hoy}" max="{hoy}" min="{}" required></div>
            <div class="col-md-6"><label class="form-label" for="cobro-importe">Importe recibido</label><input id="cobro-importe" type="number" class="form-control" name="importe" value="{maximo}" min="0.01" max="{maximo}" step="0.01" required></div>
            <div class="col-md-6"><label class="form-label" for="cobro-referencia">Referencia o número de recibo</label><input id="cobro-referencia" class="form-control" name="referencia" maxlength="120" required></div></div>
          </div><div class="card-footer d-flex justify-content-end gap-2">
            <a href="/ventas/documentos" class="btn btn-outline-secondary" data-ajax-close>Cancelar</a>
            <button type="submit" class="btn btn-primary"{deshabilitado}>Confirmar cobro</button>
          </div></form></div></div>"#,d.id,escapar(&d.numero),escapar(&d.tercero),importe(saldo),escapar(&d.fecha))
}

use crate::modulos::configuracion::formularios::predeterminados::Secciones;
use crate::modulos::inventarios::productos;

#[derive(Default)]
pub(in crate::modulos) struct OpcionesFormularioCompra<'a> {
    pub bodega: Option<&'a str>,
    pub puede_cotejar: bool,
    pub puede_editar_proveedor: bool,
    pub puede_crear_proveedor: bool,
    pub puede_crear_producto: bool,
    pub puede_proyectos: bool,
}

pub fn formulario_compra(hoy: &str, periodo: u16, opciones: OpcionesFormularioCompra<'_>, manual: &Secciones, extension_xml: &Secciones) -> String {
    let selector_proyecto=crate::modulos::proyectos::comercial::selector(opciones.puede_proyectos);
    let recursos = manual.recursos();
    let (cabecera, lineas, pie, adicional) = (manual.zona("cabecera"), manual.zona("lineas"), manual.zona("pie"), manual.al_final());
    let (xml_cabecera, xml_lineas, xml_pie, xml_adicional) = (
        extension_xml.zona("cabecera"), extension_xml.zona("lineas"), extension_xml.zona("pie"), extension_xml.al_final());
    let fecha = if hoy.get(..4).is_some_and(|anio| anio.parse() == Ok(periodo)) {
        hoy.to_owned()
    } else { format!("{periodo}-01-01") };
    let pagos: String = super::compra::PAGOS.iter().map(|(codigo, texto)|
        format!(r#"<option value="{codigo}">{codigo} · {}</option>"#, escapar(texto))).collect();
    let bodega = escapar(opciones.bodega.unwrap_or("Sin bodega principal configurada"));
    let editar_proveedor = if opciones.puede_editar_proveedor {
        r##"<a class="btn btn-sm btn-outline-secondary mt-2" href="#" data-compra-editar-proveedor data-ajax-open="Editar proveedor" hidden><i class="bi bi-pencil me-1" aria-hidden="true"></i>Editar proveedor</a>"##
    } else { "" };
    let crear_proveedor = if opciones.puede_crear_proveedor {
        r#"<a class="btn btn-sm btn-outline-primary mt-2" href="/proveedores/create" data-ajax-open="Nuevo proveedor" data-compra-crear-proveedor><i class="bi bi-person-plus me-1" aria-hidden="true"></i>Nuevo proveedor</a>"#
    } else { "" };
    let (crear_producto, recursos_producto) = if opciones.puede_crear_producto {
        let enlace = format!(r#"<a class="btn btn-sm btn-outline-primary mt-2" {} data-compra-crear-producto><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Nuevo producto</a>"#, productos::ABRIR_NUEVO);
        (enlace, productos::RECURSOS_FICHA)
    } else { (String::new(), "") };
    let cotejo = if opciones.puede_cotejar {
        r#"<label class="form-check mb-2"><input type="checkbox" class="form-check-input" data-cotejo-activar> Cotejar con recepciones de compra</label>
        <fieldset class="ficha-bloque d-none mb-3" data-cotejo disabled>
          <legend class="h6 mb-3">Orden y recepciones</legend>
          <div class="row g-2 mb-3 align-items-end">
            <label class="col-md">Buscar orden<input type="search" class="form-control mt-1" data-cotejo-busqueda maxlength="120" placeholder="Número de orden"></label>
            <div class="col-md-auto"><button type="button" class="btn btn-outline-primary" data-cotejo-buscar>Buscar</button></div>
            <label class="col-md">Orden de compra<select class="form-select mt-1" data-cotejo-orden data-select2-notificar required><option value="">Seleccionar orden</option></select></label>
          </div>
          <div class="d-grid gap-1" data-cotejo-recepciones></div>
          <label class="form-label mt-3 w-100">Motivo de diferencias<textarea class="form-control mt-1" name="motivo_diferencia" rows="2" maxlength="500"></textarea></label>
          <p class="small text-body-secondary mb-0">Indica el motivo si hay diferencias de precio, subtotal o IVA. Su aprobación requiere permiso contable.</p>
        </fieldset>"#
    } else { "" };
    format!(r##"<link rel="stylesheet" href="/factura-venta.css">
        <div class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
        <header class="factura-cabecera"><div>
            <a href="/compras/documentos" data-workspace-link="compras.documentos.index" data-workspace-label="Lista de compras" data-workspace-forward><i class="bi bi-arrow-left" aria-hidden="true"></i> Lista de compras</a>
            <h1>Nueva compra</h1><p>Período {periodo} · USD</p>
        </div></header>
        <section class="factura-seccion mb-3" aria-labelledby="compra-importar" data-compra-xml>
          <details class="compra-importador">
            <summary class="compra-importador-resumen">
              <span class="compra-importador-icono"><i class="bi bi-file-earmark-code" aria-hidden="true"></i></span>
              <span><strong class="d-block" id="compra-importar">Importar factura electrónica</strong><span class="small text-body-secondary">Archivo XML o clave de acceso del SRI</span></span>
              <i class="bi bi-chevron-down compra-importador-flecha" aria-hidden="true"></i>
            </summary>
            <div class="compra-importador-opciones">
              <form data-xml-carga class="compra-importador-opcion" action="/compras/documentos/importar-xml" method="post">
                <label for="compra-xml" class="form-label fw-semibold">Archivo XML</label>
                <input id="compra-xml" type="file" class="form-control compra-importador-archivo" accept=".xml,application/xml,text/xml" required>
                <button type="submit" class="btn btn-primary align-self-start"><i class="bi bi-upload me-1" aria-hidden="true"></i>Importar XML</button>
              </form>
              <form data-xml-sri class="compra-importador-opcion" action="/compras/documentos/importar-xml" method="post">
                <label for="compra-clave" class="form-label fw-semibold">Clave de acceso del SRI</label>
                <input id="compra-clave" name="clave_compra" type="text" inputmode="numeric" pattern="[0-9]{{49}}" maxlength="49" placeholder="49 dígitos" class="form-control" required>
                <button type="submit" class="btn btn-outline-primary align-self-start"><i class="bi bi-search me-1" aria-hidden="true"></i>Consultar SRI</button>
              </form>
            </div>
          </details>
          <div class="alert alert-danger mt-3 mb-0" role="alert" data-xml-error hidden></div>
          <section class="mt-3" data-xml-consulta aria-labelledby="titulo-consulta-xml" hidden>
            <div class="d-flex flex-wrap gap-2 align-items-center justify-content-between mb-2">
              <h2 class="h5 mb-0" id="titulo-consulta-xml"><i class="bi bi-receipt me-1" aria-hidden="true"></i>Comprobante recibido</h2>
              <button class="btn btn-sm btn-outline-secondary" type="button" data-xml-cerrar>Empezar otra compra</button>
            </div>
            <div class="alert alert-info py-2" role="status"><strong>Solo consulta.</strong> <span data-xml-motivo></span> Se muestran los valores originales. No se ha registrado la compra.</div>
            <dl class="row g-2 mb-3" data-xml-datos></dl>
            <div class="table-responsive">
              <table class="table table-hover table-sm align-middle">
                <thead><tr><th>#</th><th>Concepto del XML</th><th class="text-end">Cantidad</th><th class="text-end">Precio unitario</th>
                  <th class="text-end">Descuento</th><th class="text-end">Subtotal</th><th class="text-end">Impuestos</th></tr></thead>
                <tbody data-xml-detalle></tbody>
              </table>
            </div>
            <div class="row g-3">
              <div class="col-lg-7"><h3 class="h6">Formas de pago del XML</h3><ul data-xml-pagos class="list-unstyled small mb-0"></ul></div>
              <div class="col-lg-5"><dl class="factura-totales mb-0" data-xml-totales></dl></div>
            </div>
          </section>
            <form class="mt-3 d-none" data-xml-confirmar data-formulario-extension method="post" action="/compras/documentos">
              <p class="fw-semibold mb-2" data-xml-factura></p>
              {selector_proyecto}{xml_cabecera}
              {cotejo}
              <p class="small text-body-secondary" data-xml-ayuda>Los productos inventariables vinculados ingresan a la bodega principal. Las líneas sin producto se registran como gasto.</p>
              <div class="table-responsive"><table class="table align-middle"><thead><tr>
                <th>Concepto del XML</th><th class="text-end">Cantidad</th><th class="text-end">Precio</th><th class="text-end">Subtotal</th><th class="text-end">IVA</th><th data-xml-columna>Producto de Aitrol</th>
              </tr></thead><tbody data-xml-lineas></tbody></table></div>
              <template data-xml-fila><tr><td></td><td class="text-end"></td><td class="text-end"></td><td class="text-end"></td><td class="text-end"></td>
                <td style="min-width: 15rem"><div data-xml-producto><select class="form-select" aria-label="Producto de la línea"
                  data-select2-url="/compras/documentos/opciones/productos" data-select2-min="0" data-select2-notificar data-select2-placeholder="Buscar por código o nombre"><option value=""></option></select>
                  <small class="d-block mt-1" data-xml-destino aria-live="polite"></small>{crear_producto}</div>
                  <label class="d-none" data-cotejo-vinculo><span class="visually-hidden">Línea de la orden de compra</span>
                    <select class="form-select" data-cotejo-linea data-select2-notificar disabled><option value="">Seleccionar línea de la orden</option></select>
                    <small class="text-body-secondary" data-cotejo-saldo></small></label></td></tr></template>
              {xml_lineas}
              <div class="row g-2 mb-3">
                <label class="col-md-6 d-none" data-xml-pago>Forma de pago<select name="forma_pago" class="form-select mt-1"><option value="">Seleccionar</option>{pagos}</select></label>
                <label class="col-md-6">Días de crédito<input name="plazo_dias" class="form-control mt-1" type="number" min="0" max="3650"></label>
                <label class="col-12">Observación<textarea name="observacion" class="form-control mt-1" maxlength="500" rows="2"></textarea></label>
              </div>
              {xml_pie}{xml_adicional}
              <button type="submit" class="btn btn-primary">Confirmar compra del XML</button>
              <button type="button" class="btn btn-outline-secondary ms-2" data-xml-cancelar>Empezar otra compra</button>
            </form>
        </section>
        <form class="factura-distribucion" method="post" action="/compras/documentos" data-compra-nativa data-formulario-extension>
          <div class="factura-cuerpo">
            <div class="alert alert-danger mb-0" role="alert" data-compra-error hidden></div>
            <section class="factura-seccion" aria-labelledby="compra-datos">
              <h2 id="compra-datos"><i class="bi bi-receipt" aria-hidden="true"></i> Proveedor y comprobante recibido</h2>
              <div class="row g-3">
                <div class="col-md-7">
                  <label class="form-label" for="compra-proveedor">Proveedor</label>
                  <select id="compra-proveedor" name="id_tercero" class="form-select" required data-select2-url="/compras/documentos/proveedores/buscar" data-select2-min="0" data-select2-notificar data-select2-placeholder="Busca por nombre o identificación"><option value=""></option></select>
                  {crear_proveedor} {editar_proveedor}
                </div>
                <div class="col-sm-6 col-md-5">
                  <label class="form-label" for="compra-fecha">Fecha de emisión</label>
                  <input id="compra-fecha" name="fecha" type="date" class="form-control" required min="{periodo}-01-01" max="{periodo}-12-31" value="{fecha}">
                </div>
                <fieldset class="col-12">
                  <legend class="fs-6 fw-semibold mb-2">Identificación del comprobante</legend>
                  <div class="row g-3">
                    <div class="col-6 col-md-4"><label class="form-label" for="compra-establecimiento">Establecimiento</label><input id="compra-establecimiento" name="establecimiento" class="form-control" inputmode="numeric" maxlength="3" pattern="(?!000)[0-9]{{3}}" placeholder="001" required></div>
                    <div class="col-6 col-md-4"><label class="form-label" for="compra-punto">Punto de emisión</label><input id="compra-punto" name="punto_emision" class="form-control" inputmode="numeric" maxlength="3" pattern="(?!000)[0-9]{{3}}" placeholder="001" required></div>
                    <div class="col-6 col-md-4"><label class="form-label" for="compra-numero">Número del comprobante</label><input id="compra-numero" name="secuencial" class="form-control" inputmode="numeric" maxlength="9" pattern="(?!0+$)[0-9]{{1,9}}" placeholder="000000005" required></div>
                    <div class="col-12"><label class="form-label" for="compra-clave-acceso">Clave de acceso de la factura del proveedor <span class="text-body-secondary">(si aplica)</span></label><input id="compra-clave-acceso" name="clave_acceso" class="form-control font-monospace" inputmode="numeric" maxlength="49" pattern="[0-9]{{49}}" placeholder="49 dígitos"></div>
                  </div>
                </fieldset>
                <div class="col-md-6"><label class="form-label" for="compra-pago">Forma de pago</label><select id="compra-pago" name="forma_pago" class="form-select" required><option value="">Seleccionar</option>{pagos}</select></div>
                <div class="col-sm-6 col-md-3"><label class="form-label" for="compra-recepcion">Bodega de recepción</label><input id="compra-recepcion" class="form-control" data-compra-bodega data-bodega-principal="{bodega}" value="{bodega}" readonly></div>
                <div class="col-sm-6 col-md-3"><label class="form-label" for="compra-plazo">Plazo de pago en días</label><input id="compra-plazo" name="plazo_dias" type="number" class="form-control" min="0" max="3650" step="1"><small class="form-text">Sin plazo indicado, se usa la fecha de la factura para la cartera.</small></div>
              </div>
              {selector_proyecto}{cabecera}
            </section>
            <section class="factura-seccion factura-detalle" aria-labelledby="compra-detalle">
              <div class="factura-seccion-barra"><h2 id="compra-detalle"><i class="bi bi-box-seam" aria-hidden="true"></i> Productos y servicios</h2><button class="btn btn-sm btn-outline-primary" type="button" data-compra-agregar><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Agregar línea</button></div>
              <p class="form-text">Solo los productos inventariables ingresan a bodega. Puedes seleccionar productos no inventariables para compras de consumo.</p>
              <div class="d-grid gap-2" data-compra-lineas></div>
              <template data-compra-plantilla><fieldset class="factura-linea">
                <div class="factura-linea-conceptos">
                  <div><label class="w-100"><span class="form-label d-block">Producto o servicio</span><select name="id_producto" class="form-select" required data-select2-url="/compras/documentos/opciones/productos" data-select2-min="0" data-select2-notificar data-select2-placeholder="Busca por nombre o código"><option value=""></option></select></label>{crear_producto}</div>
                  <label><span class="form-label d-block">Concepto</span><input name="descripcion" class="form-control" maxlength="255"></label>
                </div>
                <div class="factura-linea-importes">
                  <div><label class="form-label">Cantidad</label><input aria-label="Cantidad" name="cantidad" class="form-control" type="number" step="0.001" min="0.001" max="1000000" value="1" required></div>
                  <div><label class="form-label">Precio unitario</label><input aria-label="Precio unitario" name="precio" class="form-control" type="number" step="0.0001" min="0.0001" max="100000" required></div>
                  <div><label class="form-label">Impuesto (%)</label><input aria-label="Impuesto (%)" data-compra-tasa class="form-control" type="number" readonly><small class="form-text text-danger" data-factura-iva-origen hidden>Configura el IVA en la ficha del producto.</small></div>
                  <div><label class="form-label">Descuento USD</label><input aria-label="Descuento USD" name="descuento" class="form-control" type="number" step="0.01" min="0" value="0"></div>
                  <div class="factura-linea-total"><span class="form-label">Total</span><strong data-compra-linea-total>$0,00</strong></div>
                  <div class="factura-linea-accion"><button class="btn btn-outline-danger" type="button" data-compra-quitar aria-label="Quitar línea"><i class="bi bi-trash3" aria-hidden="true"></i></button></div>
                </div>
              </fieldset></template>
              {lineas}
            </section>
            <section class="factura-seccion"><label class="form-label" for="compra-observacion">Observación</label><textarea id="compra-observacion" name="observacion" class="form-control" maxlength="500" rows="2"></textarea>{pie}</section>
            {adicional}
          </div>
          <aside class="factura-resumen" aria-labelledby="compra-resumen"><section class="factura-seccion">
            <h2 id="compra-resumen"><i class="bi bi-calculator" aria-hidden="true"></i> Resumen de compra</h2>
            <dl class="factura-totales" aria-live="polite">
              <div><dt>Subtotal sin impuestos</dt><dd data-compra-total="subtotal">$0,00</dd></div>
              <div><dt>Impuesto</dt><dd data-compra-total="impuesto">$0,00</dd></div>
              <div class="factura-total"><dt>Total</dt><dd data-compra-total="total">$0,00</dd></div>
            </dl>
            <button type="submit" class="btn btn-primary w-100"><i class="bi bi-check2-circle me-1" aria-hidden="true"></i>Registrar compra</button>
          </section></aside>
        </form></div></div>{recursos}{recursos_producto}"##)
}

pub fn formulario_venta(hoy: &str, periodo: u16, bodegas: &[(u64, String)], extension: &Secciones, puede_crear_cliente: bool, puede_proyectos:bool) -> String {
    let selector_proyecto=crate::modulos::proyectos::comercial::selector(puede_proyectos);
    let recursos = extension.recursos();
    let (cabecera, lineas, pie, adicional) = (extension.zona("cabecera"), extension.zona("lineas"), extension.zona("pie"), extension.al_final());
    let alta_cliente = if puede_crear_cliente {
        r#"<a href="/ventas/documentos/clientes/vincular" class="btn btn-sm btn-outline-primary" aria-haspopup="dialog"
            data-ajax-open="Nuevo cliente" data-ajax-icono="bi-people" data-venta-abrir-cliente>
          <i class="bi bi-person-plus me-1" aria-hidden="true"></i>Nuevo cliente</a>"#
    } else { "" };
    let fecha = if hoy.starts_with(&periodo.to_string()) { hoy.to_owned() } else { format!("{periodo}-12-31") };
    let pagos: String = super::compra::PAGOS.iter().map(|(codigo, texto)|
        format!(r#"<option value="{codigo}">{codigo} - {}</option>"#, escapar(texto))).collect();
    let bodegas: String = bodegas.iter().map(|(id, nombre)|
        format!(r#"<option value="{id}">{}</option>"#, escapar(nombre))).collect();
    let tarifas: String = super::venta::TARIFAS.iter().map(|(codigo, tasa)| {
        let etiqueta = match codigo {
            6 => "No objeto de IVA".into(),
            7 => "Exento de IVA".into(),
            _ => format!("{tasa} %"),
        };
        format!(r#"<option value="{codigo}">{etiqueta}</option>"#)
    }).collect();
    format!(r#"<link rel="stylesheet" href="/factura-venta.css">
        <div class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
        <header class="factura-cabecera"><div>
          <a href="/ventas/documentos" data-workspace-link="ventas.documentos.index" data-workspace-label="Lista de ventas" data-workspace-forward><i class="bi bi-arrow-left" aria-hidden="true"></i> Lista de ventas</a>
          <h1>Nueva factura</h1><p>Período {periodo} · USD</p>
        </div><a class="btn btn-outline-primary" href="/ventas/facturas-recurrentes"><i class="bi bi-arrow-repeat me-1"></i>Facturas recurrentes</a></header>
        <form class="factura-distribucion" method="post" action="/ventas/documentos" data-venta-nativa data-formulario-extension>
          <div class="factura-cuerpo">
            <div class="alert alert-danger mb-0" role="alert" data-compra-error hidden></div>
            <section class="factura-seccion" aria-labelledby="factura-encabezado-datos">
              <div class="factura-seccion-barra"><h2 id="factura-encabezado-datos"><i class="bi bi-person-vcard" aria-hidden="true"></i> Cliente y comprobante</h2>{alta_cliente}</div>
              <div class="row g-3">
                <div class="col-lg-8"><label class="form-label" for="factura-cliente">Cliente</label>
                  <select id="factura-cliente" name="id_tercero" class="form-select" required data-select2-notificar
                    data-select2-url="/ventas/documentos/clientes/buscar" data-select2-min="0" data-select2-placeholder="Busca por nombre o identificación"><option value=""></option></select></div>
                <div class="col-sm-5 col-lg-4"><label class="form-label" for="factura-fecha">Fecha de emisión</label>
                  <input id="factura-fecha" name="fecha" type="date" class="form-control" required min="{periodo}-01-01" max="{fecha}" value="{fecha}"></div>
                <div class="col-12" data-venta-contacto hidden><div class="row g-3">
                  <label class="col-md-4"><span class="form-label d-block">Dirección</span><input class="form-control" data-venta-contacto-campo="direccion" placeholder="Sin registrar" readonly></label>
                  <label class="col-md-4"><span class="form-label d-block">Teléfono</span><input class="form-control" data-venta-contacto-campo="telefono" placeholder="Sin registrar" readonly></label>
                  <label class="col-md-4"><span class="form-label d-block">Correo electrónico</span><input class="form-control" data-venta-contacto-campo="email" placeholder="Sin registrar" readonly></label>
                </div></div>
              {selector_proyecto}</div>{cabecera}
            </section>
            <section class="factura-seccion factura-detalle" aria-labelledby="factura-encabezado-detalle">
              <div class="factura-seccion-barra"><h2 id="factura-encabezado-detalle"><i class="bi bi-box-seam" aria-hidden="true"></i> Productos y servicios</h2>
                <button class="btn btn-sm btn-outline-primary" type="button" data-compra-agregar><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Agregar línea</button></div>
              <p class="small text-body-secondary">Elige la bodega de salida de cada producto. El IVA se toma de su ficha. Si ingresas un servicio manual, indica su tratamiento de IVA.</p>
              <div class="d-grid gap-2" data-compra-lineas></div>
              <template data-compra-plantilla><fieldset class="factura-linea">
                <div class="factura-linea-conceptos">
                  <label><span class="form-label d-block">Producto</span><select name="id_producto" class="form-select"
                    data-select2-url="/ventas/documentos/opciones/productos" data-select2-min="0" data-select2-placeholder="Buscar producto"><option value=""></option></select></label>
                  <label data-venta-bodega data-factura-bodega-bloque hidden><span class="form-label d-block">Bodega de salida</span><select name="id_bodega" class="form-select" data-select2-nativo disabled><option value="">Elegir bodega</option>{bodegas}</select></label>
                  <label><span class="form-label d-block">Concepto</span><input name="descripcion" class="form-control" placeholder="Descripción del servicio o del producto" maxlength="255"></label>
                </div>
                <div class="factura-linea-importes">
                  <div><span class="form-label">Cantidad</span><input aria-label="Cantidad" name="cantidad" class="form-control" type="number" inputmode="decimal" step="0.001" min="0.001" max="1000000" value="1" required></div>
                  <div><span class="form-label">Precio unitario</span><input aria-label="Precio unitario" name="precio" class="form-control" type="number" inputmode="decimal" step="0.0001" min="0.0001" max="100000" required></div>
                  <div><span class="form-label">Descuento USD</span><input aria-label="Descuento USD" name="descuento" class="form-control" type="number" inputmode="decimal" step="0.01" min="0" value="0"></div>
                  <div data-venta-iva><span class="form-label">IVA</span><select name="iva_codigo" aria-label="IVA" class="form-select" data-select2-nativo required><option value="">Elegir</option>{tarifas}</select>
                    <small class="text-body-secondary" data-factura-iva-origen hidden>IVA de la ficha</small></div>
                  <div class="factura-linea-total"><span class="form-label">Total línea</span><strong data-venta-linea-total>$0,00</strong></div>
                  <div class="factura-linea-accion"><button class="btn btn-outline-danger" type="button" data-compra-quitar aria-label="Quitar línea" title="Quitar línea"><i class="bi bi-trash" aria-hidden="true"></i></button></div>
                </div>
              </fieldset></template>
              {lineas}
            </section>
            <section class="factura-seccion" aria-labelledby="factura-encabezado-pago">
              <h2 id="factura-encabezado-pago"><i class="bi bi-credit-card" aria-hidden="true"></i> Pago e información adicional</h2>
              <div class="row g-3">
                <div class="col-md-8"><label class="form-label" for="factura-pago">Forma de pago</label>
                  <select id="factura-pago" name="forma_pago" class="form-select" required><option value="">Selecciona una forma de pago</option>{pagos}</select></div>
                <div class="col-md-4"><label class="form-label" for="factura-plazo">Días de crédito</label>
                  <input id="factura-plazo" name="plazo_dias" type="number" class="form-control" min="0" max="3650" value="0"></div>
                <div class="col-12"><label class="form-label" for="factura-observacion">Observación <span class="text-body-secondary fw-normal">opcional</span></label>
                  <textarea id="factura-observacion" name="observacion" class="form-control" maxlength="500" rows="2"></textarea></div>
                <div class="col-md-6"><label class="form-label" for="factura-frecuencia">Repetir factura</label><select id="factura-frecuencia" name="frecuencia" class="form-select"><option value="">Sin programación</option><option value="semanal">Semanal</option><option value="mensual">Mensual</option><option value="anual">Anual</option></select></div>
                <div class="col-md-6"><label class="form-label" for="factura-primera-fecha">Primera fecha programada</label><input id="factura-primera-fecha" name="primera_fecha" type="date" class="form-control"><div class="form-text">Solo para facturas recurrentes.</div></div>
                <div class="col-12">
                  <div class="d-flex flex-wrap align-items-center gap-2 mb-2"><span class="form-label mb-0">Datos adicionales</span>
                    <button type="button" class="btn btn-sm btn-outline-primary" data-venta-adicional-agregar><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Agregar dato</button></div>
                  <div class="d-grid gap-2" data-venta-adicionales></div>
                  <template data-venta-adicional-plantilla><div class="d-flex flex-wrap flex-sm-nowrap align-items-center gap-2" data-venta-adicional>
                    <input type="text" class="form-control" maxlength="299" aria-label="Nombre del dato adicional" placeholder="Nombre" data-venta-adicional-campo="nombre" required>
                    <input type="text" class="form-control" maxlength="299" aria-label="Valor del dato adicional" placeholder="Dato" data-venta-adicional-campo="valor" required>
                    <button type="button" class="btn btn-outline-danger" data-venta-adicional-quitar aria-label="Quitar dato adicional"><i class="bi bi-trash" aria-hidden="true"></i></button>
                  </div></template>
                </div>
              </div>{pie}
            </section>
            {adicional}
          </div>
          <aside class="factura-resumen" data-venta-resumen aria-labelledby="factura-encabezado-total">
            <section class="factura-seccion">
              <h2 id="factura-encabezado-total"><i class="bi bi-calculator" aria-hidden="true"></i> Resumen de factura</h2>
              <dl class="factura-totales" aria-live="polite">
                <div><dt>Subtotal bruto</dt><dd data-venta-total="bruto">$0,00</dd></div>
                <div><dt>Descuento</dt><dd data-venta-total="descuento">$0,00</dd></div>
                <div><dt>Base sin impuestos</dt><dd data-venta-total="base">$0,00</dd></div>
                <div><dt>IVA</dt><dd data-venta-total="iva">$0,00</dd></div>
                <div><dt><label class="d-flex align-items-center gap-2"><input class="form-check-input mt-0" type="checkbox" name="aplicar_propina" value="1">Propina (10 %)</label></dt>
                  <dd data-venta-total="propina">$0,00</dd></div>
                <div class="factura-total"><dt>Total</dt><dd data-venta-total="total">$0,00</dd></div>
              </dl>
              <button type="submit" class="btn btn-primary w-100"><i class="bi bi-check2-circle me-1" aria-hidden="true"></i>Registrar factura</button>
              <p class="small text-danger mt-2 mb-0" role="status" data-venta-tarifas-estado hidden>No se pudieron consultar las tarifas de IVA de la fecha seleccionada.</p>
              <p class="small text-body-secondary mt-3 mb-0">Registro en Aitrol. La emisión electrónica requiere firma y autorización del SRI.</p>
            </section>
          </aside>
        </form></div></div>{recursos}"#)
}

pub(in crate::modulos) fn formulario_retencion_recibida(hoy: &str, periodo: u16, origen: Option<&(u64, String, u64, u64)>, extension: &Secciones) -> String {
    let recursos = extension.recursos();
    let (cabecera, lineas, pie, adicional) = (extension.zona("cabecera"), extension.zona("lineas"), extension.zona("pie"), extension.al_final());
    let fecha = if hoy.get(..4).is_some_and(|anio| anio.parse() == Ok(periodo)) { hoy.to_owned() } else { format!("{periodo}-01-01") };
    let origen = origen.map(|(id,texto,subtotal,impuesto)| format!(
        r#"<option value="{id}" data-base-renta="{}" data-base-iva="{}" selected>{}</option>"#,
        super::xml_compra::decimal(*subtotal,2), super::xml_compra::decimal(*impuesto,2), escapar(texto)
    )).unwrap_or_default();
    format!(r#"<div class="app-content py-3"><div class="container-fluid">
      <form class="card mb-3" method="post" action="/ventas/retenciones/importar" enctype="multipart/form-data" data-retencion-importar>
        <div class="card-header"><i class="bi bi-file-earmark-code me-2" aria-hidden="true"></i>Importar retención electrónica recibida</div>
        <div class="card-body"><div class="alert alert-danger" data-retencion-importar-error role="alert" hidden></div><div class="row g-3 align-items-end">
          <label class="col-md-6"><span class="form-label d-block">Archivo XML</span><input class="form-control" type="file" name="xml_retencion" accept=".xml,application/xml,text/xml"></label>
          <label class="col-md-6"><span class="form-label d-block">Clave de acceso del SRI</span><input class="form-control" name="clave_acceso" inputmode="numeric" maxlength="49" pattern="[0-9]{{49}}" placeholder="49 dígitos"></label>
          <div class="col"><p class="form-text mb-0">Selecciona una opción. Aitrol verifica la factura, el emisor y los importes antes de registrar y contabilizar la retención.</p></div>
          <div class="col-auto"><button class="btn btn-primary" type="submit"><i class="bi bi-upload me-1" aria-hidden="true"></i>Importar retención</button></div>
        </div></div>
      </form>
      <form class="card" method="post" action="/ventas/retenciones" data-retencion-nativa data-formulario-extension>
        <h1 class="card-header fs-5">Registrar retención recibida</h1>
        <div class="card-body">
          <div class="alert alert-danger" data-compra-error hidden role="alert"></div>
          <div class="row g-3">
            <div class="col-sm-6"><label class="form-label" for="com-numero">Número de documento</label><input id="com-numero" class="form-control" name="numero" required maxlength="60"></div>
            <div class="col-sm-6"><label class="form-label" for="com-fecha">Fecha</label><input id="com-fecha" type="date" class="form-control" name="fecha" value="{fecha}" min="{periodo}-01-01" max="{hoy}" required></div>
            <div class="col-12"><label class="form-label" for="com-tercero">Documento de origen</label>
              <select id="com-tercero" class="form-select" name="id_documento_origen" required data-select2-notificar
                data-select2-url="/ventas/retenciones/opciones/origenes" data-select2-min="0" data-select2-placeholder="Buscar por número o cliente"><option value=""></option>{origen}</select></div>
            <div class="col-12" data-retencion-venta-bases hidden><div class="d-flex flex-wrap gap-3 rounded border bg-body-tertiary px-3 py-2">
              <span>Subtotal sin IVA <strong class="ms-1" data-retencion-venta-base="renta"></strong></span>
              <span>IVA de la factura <strong class="ms-1" data-retencion-venta-base="iva"></strong></span>
            </div></div>
            <div class="col-12"><label class="form-label" for="com-observacion">Observación</label><textarea id="com-observacion" class="form-control" name="observacion" maxlength="500" rows="2"></textarea></div>
          </div>
          {cabecera}
          <div class="d-flex flex-wrap gap-2 justify-content-between align-items-center mt-4 mb-2">
            <h2 class="h6 mb-0">Detalle de retenciones</h2>
            <button class="btn btn-sm btn-outline-primary" type="button" data-compra-agregar><i class="bi bi-plus-lg me-1" aria-hidden="true"></i>Agregar línea</button></div>
          <div class="d-grid gap-2" data-compra-lineas></div>
          <template data-compra-plantilla><fieldset class="rounded border p-3" data-comercial-linea>
            <legend class="visually-hidden">Línea de retención</legend><div class="row g-2">
              <label class="col-12"><span class="form-label d-block">Concepto</span><input class="form-control" data-retencion-campo="descripcion" maxlength="255" required></label>
              <label class="col-sm-4 col-xl-2"><span class="form-label d-block">Tipo</span><select class="form-select" data-retencion-campo="tipo_retencion" data-retencion-tipo required>
                <option value="renta">Renta</option><option value="iva">IVA</option></select></label>
              <label class="col-sm-8 col-xl-4"><span class="form-label d-block">Código de retención</span><select class="form-select" data-retencion-campo="codigo_retencion" data-retencion-catalogo
                data-retencion-recibida data-select2-url="/ventas/retenciones/catalogo" data-select2-min="0" data-select2-placeholder="Código o descripción" required><option value=""></option></select></label>
              <label class="col-6 col-sm"><span class="form-label d-block">Base</span><input type="number" class="form-control" data-retencion-venta-base-linea readonly></label>
              <label class="col-6 col-sm"><span class="form-label d-block">Retención (%)</span><input type="number" class="form-control" data-retencion-campo="porcentaje_retencion" min="0.01" max="100" step="0.01" required></label>
              <div class="col-6 col-sm-auto align-self-end py-2"><span class="small text-body-secondary d-block">Valor retenido</span><strong data-retencion-venta-total-linea>$0,00</strong></div>
              <div class="col-auto align-self-end"><button class="btn btn-outline-danger" type="button" data-compra-quitar aria-label="Quitar línea"><i class="bi bi-trash3" aria-hidden="true"></i></button></div>
            </div></fieldset></template>
          {lineas}
          <div class="d-flex justify-content-end gap-2 align-items-baseline mt-3 pt-3 border-top">
            <span>Total retenido</span><output class="fw-bold fs-5" data-retencion-venta-total>$0,00</output></div>
          {pie}{adicional}
        </div>
        <div class="card-footer d-flex justify-content-end gap-2"><a href="/ventas/retenciones" class="btn btn-outline-secondary">Cancelar</a>
          <button type="submit" class="btn btn-primary">Registrar retención</button></div>
      </form></div></div>{recursos}"#)
}

pub fn formulario_retencion(hoy: &str, periodo: u16, origen: Option<&(u64, String)>, extension: &Secciones) -> String {
    let recursos = extension.recursos();
    let (cabecera, lineas, pie, adicional) = (extension.zona("cabecera"), extension.zona("lineas"), extension.zona("pie"), extension.al_final());
    let fecha = if hoy.starts_with(&periodo.to_string()) { hoy.to_owned() } else { format!("{periodo}-12-31") };
    let sustento: String = super::retencion::SUSTENTOS.iter().map(|(codigo, texto)|
        format!(r#"<option value="{codigo}">{codigo} · {}</option>"#, escapar(texto))).collect();
    let pagos: String = super::compra::PAGOS.iter().map(|(codigo, texto)|
        format!(r#"<option value="{codigo}">{}</option>"#, escapar(texto))).collect();
    let origen = origen.map_or_else(String::new, |(id, nombre)| format!(r#"<option value="{id}" selected>{}</option>"#, escapar(nombre)));
    format!(r#"<div class="app-content-header"><div class="container-fluid">
        <a class="text-decoration-none" href="/compras/retenciones"><i class="bi bi-arrow-left" aria-hidden="true"></i> Retenciones de compra</a>
        <h1 class="fs-3 mb-0 mt-2">Nueva retención</h1>
        <p class="text-body-secondary mb-0">Período {periodo} · USD</p></div></div>
        <div class="app-content"><div class="container-fluid">
        <form class="card" method="post" action="/compras/retenciones" data-retencion-nativa data-formulario-extension>
          <div class="card-body d-grid gap-3">
            <div class="alert alert-danger mb-0" role="alert" data-compra-error hidden></div>
            <section class="ficha-bloque"><h2 class="h6">Sustento tributario</h2><div class="row g-3">
              <label class="col-md-8">Factura de compra<select name="id_documento_origen" class="form-select mt-1" required
                data-select2-url="/compras/retenciones/opciones/origenes" data-select2-min="0" data-select2-placeholder="Buscar por número o proveedor"><option value=""></option>{origen}</select></label>
              <label class="col-md-4">Fecha de emisión<input name="fecha" type="date" class="form-control mt-1" required min="{periodo}-01-01" max="{fecha}" value="{fecha}"></label>
              <label class="col-md-8">Código de sustento<select name="codigo_sustento" class="form-select mt-1" required><option value="">Seleccionar</option>{sustento}</select></label>
              <label class="col-md-4">Parte relacionada<select name="parte_relacionada" class="form-select mt-1" required><option value="NO">No</option><option value="SI">Sí</option></select></label>
              <label class="col-md-6">Tratamiento de las líneas sin IVA<select name="iva_cero" class="form-select mt-1">
                <option value="">Seleccionar si aplica</option><option value="0">IVA 0 %</option><option value="6">No objeto de IVA</option><option value="7">Exento de IVA</option></select></label>
              <label class="col-md-6">Forma de pago del sustento<select name="forma_pago" class="form-select mt-1"><option value="">Usar la forma de pago de la compra</option>{pagos}</select></label>
            </div>{cabecera}</section>
            <section class="ficha-bloque"><div class="d-flex justify-content-between align-items-center gap-2 mb-2">
              <h2 class="h6 mb-0">Conceptos de retención</h2><button class="btn btn-sm btn-outline-primary" type="button" data-compra-agregar>Agregar línea</button></div>
              <p class="small text-body-secondary">La base de Renta se toma del subtotal de la compra y la base de IVA, del impuesto de la compra.</p>
              <div class="d-grid gap-2" data-compra-lineas></div>
              <template data-compra-plantilla><fieldset class="border rounded p-2 row g-2" data-comercial-linea>
                <label class="col-md-3">Impuesto<select class="form-select mt-1" data-retencion-tipo data-retencion-campo="tipo_retencion" required><option value="renta">Renta</option><option value="iva">IVA</option></select></label>
                <label class="col-md-5">Código<select class="form-select mt-1" data-retencion-campo="codigo_retencion" data-retencion-catalogo
                  data-select2-url="/compras/retenciones/catalogo" data-select2-min="0" data-select2-placeholder="Buscar código vigente" required><option value=""></option></select></label>
                <label class="col-md-2">Porcentaje<input class="form-control mt-1" type="number" data-retencion-campo="porcentaje_retencion" min="0" max="100" step="0.01" required></label>
                <div class="col-md-2 d-flex align-items-end"><button class="btn btn-outline-danger" type="button" data-compra-quitar>Quitar línea</button></div>
              </fieldset></template>
              {lineas}
            </section>
            <label>Observación<textarea name="observacion" class="form-control mt-1" maxlength="500" rows="2"></textarea></label>
            {pie}{adicional}
          </div>
          <div class="card-footer d-flex justify-content-end gap-2"><a href="/compras/retenciones" class="btn btn-outline-secondary">Cancelar</a>
            <button type="submit" class="btn btn-primary">Generar retención</button></div>
        </form></div></div>{recursos}"#)
}

pub(in crate::modulos) fn importe(centavos: u64) -> String {
    format!("{},{:02}", centavos / 100, centavos % 100)
}

pub(super) fn archivo_directorio(ruta: &str, titulo: &str, tipo: &str, compra: bool, filtros: &Filtros<'_>, pagina: &Pagina) -> String {
    let q = escapar(filtros.q);
    let (grupo, tercero) = if compra {("Proveedores","proveedor")} else {("Clientes","cliente")};
    let desde = filtros.desde.unwrap_or("");
    let hasta = filtros.hasta.unwrap_or("");
    let con_filtros = !q.is_empty() || !desde.is_empty() || !hasta.is_empty();
    let limpiar = if con_filtros {
        format!(r#"<a class="btn btn-outline-secondary" href="{ruta}">Limpiar</a>"#)
    } else { String::new() };
    let mut tarjetas = String::new();
    for doc in &pagina.documentos {
        let numero = escapar(&doc.numero);
        let tercero = escapar(&doc.tercero);
        let id = doc.id;
        let fecha = escapar(&doc.fecha);
        let fecha_visible = doc.fecha.split('-').rev().collect::<Vec<_>>().join("/");
        let (estado,color) = if doc.anulado {("Anulado","secondary")} else {("Vigente","success")};
        let total = format!("{}.{:02}",doc.total / 100,doc.total % 100);
        write!(tarjetas,r#"<div class="archivo-documentos__ficha"><a class="card archivo-documentos__tarjeta mb-0 text-decoration-none"
            href="{ruta}/{id}" data-ajax-open="{tipo} {numero}" aria-haspopup="dialog">
            <span class="archivo-documentos__portada" aria-hidden="true"><i class="bi bi-file-earmark-pdf"></i></span>
            <span class="archivo-documentos__datos"><span class="small archivo-documentos__tipo">{tipo}</span>
            <strong class="d-block text-break">{numero}</strong><span class="small text-body-secondary text-break">{tercero}</span>
            <span class="small text-body-secondary">Emisión <time datetime="{fecha}">{fecha_visible}</time></span>
            <span class="archivo-documentos__pie"><span class="badge rounded-pill text-bg-{color}">{estado}</span>
            <strong class="archivo-documentos__total">USD {total}</strong></span></span></a></div>"#).unwrap();
    }
    if tarjetas.is_empty() {
        write!(tarjetas, r#"<div class="card archivo-documentos__vacio p-3">{}</div>"#,
            documentos_vacios("bi-receipt-cutoff", con_filtros)).unwrap();
    }
    let mut paginacion = String::new();
    let q_url: String = filtros.q.bytes().map(|byte| format!("%{byte:02X}")).collect();
    let p = filtros.pagina;
    for (mostrar,destino,etiqueta) in [(p > 1,p - 1,"Anterior"),(p * filtros.por_pagina < pagina.total,p + 1,"Siguiente")] {
        if mostrar {
            write!(paginacion,r#"<a class="btn btn-sm btn-outline-secondary" href="{ruta}?q={q_url}&amp;desde={desde}&amp;hasta={hasta}&amp;page={destino}">{etiqueta}</a>"#).unwrap();
        }
    }
    let total = pagina.total;
    let etiqueta = if total == 1 {"documento"} else {"documentos"};
    format!(r#"<div class="app-content-header clientes-cabecera"><div class="container-fluid d-flex align-items-center gap-3">
        <span class="clientes-icono"><i class="bi bi-file-earmark-text"></i></span>
        <div><h1 class="mb-0 fs-3 fw-semibold">{titulo}</h1><p class="mb-0 text-body-secondary">{grupo} / Documentos</p></div></div></div>
        <div class="app-content archivo-documentos" data-archivo-documentos><div class="container-fluid"><form method="get" action="{ruta}" class="card card-body mb-3">
        <div class="row g-3 align-items-end"><div class="col-sm-12 col-lg-5"><label class="form-label" for="archivo-busqueda">Buscar</label>
        <input id="archivo-busqueda" type="search" class="form-control" name="q" value="{q}" maxlength="120" placeholder="Número o {tercero}"></div>
        <div class="col-sm-5 col-lg-2"><label class="form-label" for="archivo-desde">Desde</label><input id="archivo-desde" class="form-control" type="date" name="desde" value="{desde}"></div>
        <div class="col-sm-5 col-lg-2"><label class="form-label" for="archivo-hasta">Hasta</label><input id="archivo-hasta" class="form-control" type="date" name="hasta" value="{hasta}"></div>
        <div class="col-auto d-flex gap-2"><button class="btn btn-outline-primary">Filtrar</button>{limpiar}</div></div></form>
        <p class="small text-body-secondary mb-2">{total} {etiqueta}</p><div class="archivo-documentos__cuadricula">{tarjetas}</div>
        <div class="mt-3 pagination gap-2">{paginacion}</div></div></div>"#)
}

pub(super) fn detalle_archivo_clientes(registro: Registro, ruta: &str, detalle: &Detalle, xml: bool) -> String {
    contenido_detalle(registro,ruta,detalle,false,xml,None,None,None,None)
}

pub fn detalle(registro: Registro, ruta: &str, detalle: &Detalle, puede_actualizar: bool) -> String {
    contenido_detalle(registro,ruta,detalle,puede_actualizar,true,None,None,None,None)
}

pub(super) fn detalle_cotizacion(ruta: &str, detalle: &Detalle, oportunidad: Option<(u64,String,String,u64)>, puede_actualizar: bool) -> String {
    contenido_detalle(Registro::CotizacionVenta,ruta,detalle,puede_actualizar,false,oportunidad,None,None,None)
}

pub(super) fn detalle_orden_acuerdo(ruta: &str, detalle: &Detalle, puede_actualizar: bool, acuerdo: Option<(u64,String)>, reposicion: Option<(String,String,u64,u64)>, importacion:Option<(u64,String)>) -> String {
    contenido_detalle(Registro::OrdenCompra,ruta,detalle,puede_actualizar,true,None,acuerdo,reposicion,importacion)
}

fn contenido_detalle(registro: Registro, ruta: &str, detalle: &Detalle, puede_actualizar: bool, mostrar_xml: bool, oportunidad: Option<(u64,String,String,u64)>, acuerdo: Option<(u64,String)>, reposicion: Option<(String,String,u64,u64)>, importacion:Option<(u64,String)>) -> String {
    let d = &detalle.documento;
    let retencion = matches!(
        registro,
        Registro::RetencionCompra | Registro::RetencionVenta
    );
    let tercero = if registro.origen().0 == "compras" { "Proveedor" } else { "Cliente" };
    let (columna_base, columna_tasa) = if retencion {
        ("Base", "Retención (%)")
    } else {
        ("Cantidad", "Precio unitario")
    };
    let numero = escapar(&d.numero);
    let recepciones = if let Some((id,numero))=&importacion {
        format!(r#"<a class="btn btn-sm btn-outline-primary" href="/compras/importaciones/{id}"><i class="bi bi-globe-americas me-1"></i>Importación {}</a>"#,escapar(numero))
    } else if matches!(registro, Registro::OrdenCompra) {
        format!(r#"<a class="btn btn-sm btn-outline-primary" href="{ruta}/{id}/aprobacion">Aprobación</a>
            <a class="btn btn-sm btn-outline-primary" href="{ruta}/{id}/recepciones/gestionar">Recepciones</a>"#, id=d.id)
    } else { String::new() };
    let anular = if puede_actualizar && !d.anulado {
        match registro {
            Registro::Venta => format!(r#"<a class="btn btn-sm btn-outline-danger" href="{ruta}/{}/anular">Anular factura</a>"#, d.id),
            Registro::RetencionCompra | Registro::RetencionVenta => format!(r#"<a class="btn btn-sm btn-outline-danger" href="{ruta}/{}/anular">Anular retención</a>"#, d.id),
            Registro::Compra => format!(r#"<a class="btn btn-sm btn-outline-danger" href="{ruta}/{}/anular">Anular compra</a>"#, d.id),
            Registro::CotizacionVenta => format!(r#"<a class="btn btn-sm btn-outline-danger" href="{ruta}/{}/anular">Anular cotización</a>"#, d.id),
            Registro::DevolucionCompra | Registro::NotaCreditoCompra if detalle.factura_devolucion.is_some() && !detalle.xml_compra =>
                format!(r#"<a class="btn btn-sm btn-outline-danger" href="{ruta}/{}/anular">Anular devolución</a>"#, d.id),
            _ => String::new(),
        }
    } else { String::new() };
    let puede_descargar = matches!(registro, Registro::RetencionCompra | Registro::RetencionVenta) && detalle.xml_retencion
        || matches!(registro, Registro::Compra | Registro::NotaCreditoCompra) && detalle.xml_compra;
    let xml = if mostrar_xml && puede_descargar {
        format!(r#"<a class="btn btn-sm btn-outline-primary" href="{ruta}/{}/xml">Descargar XML</a>"#, d.id)
    } else { String::new() };
    let devoluciones = if detalle.compra_cotejada {
        format!(r#"<a class="btn btn-sm btn-outline-primary" href="/compras/documentos/{}/devoluciones">Devoluciones</a>"#, d.id)
    } else { String::new() };
    let mut html = format!(
        r#"<div class="app-content py-3"><div class="container-fluid">
        <section class="card" data-ajax-form><div class="card-header d-flex justify-content-between align-items-center gap-2"><h1 class="fs-5 mb-0">Documento {numero}</h1><div class="d-flex flex-wrap gap-2">{recepciones}{devoluciones}{xml}{anular}</div></div>
        <div class="card-body">"#
    );
    if let Some((id,titulo,vigencia,revision))=oportunidad {
        write!(html,r#"<div class="border rounded p-3 mb-3 d-flex flex-wrap align-items-center justify-content-between gap-2"><div><strong>Oportunidad de origen</strong><div>{}</div><small>Revisión {revision} · Vigente hasta {}</small></div><a class="btn btn-outline-primary btn-sm" href="/clientes/crm/{id}"><i class="bi bi-arrow-up-right-square"></i> Ver oportunidad</a></div>"#,escapar(&titulo),escapar(&vigencia)).unwrap();
    }
    if let Some((id,numero))=acuerdo {
        write!(html,r#"<div class="border rounded p-3 mb-3 d-flex flex-wrap align-items-center justify-content-between gap-2"><div><strong>Acuerdo marco de origen</strong><div>{}</div></div><a class="btn btn-outline-primary btn-sm" href="/compras/acuerdos/{id}"><i class="bi bi-arrow-up-right-square"></i> Ver acuerdo</a></div>"#,escapar(&numero)).unwrap();
    }
    if let Some((codigo,nombre,dias,sugerencia))=reposicion {
        write!(html,r#"<div class="border rounded p-3 mb-3 d-flex flex-wrap align-items-center justify-content-between gap-2"><div><strong>Reposición planificada de origen</strong><div>{} · {}</div><small>Historial {dias} días · Sugerencia original {}</small></div><a class="btn btn-outline-primary btn-sm" href="/inventarios/reposicion?q={}&amp;dias={dias}"><i class="bi bi-arrow-up-right-square"></i> Ver planificación</a></div>"#,escapar(&codigo),escapar(&nombre),decimal(sugerencia,1000,3),super::codificar_consulta(&codigo)).unwrap();
    }
    html.push_str("<dl class=\"row\">");
    let estado = if d.anulado { "Anulado" } else { "Vigente" };
    let asiento = detalle.numero_asiento.map(|numero| numero.to_string());
    for (nombre, valor) in [
        ("Número", Some(d.numero.as_str())),
        ("Fecha", Some(d.fecha.as_str())),
        (tercero, Some(d.tercero.as_str())),
        ("Documento de origen", detalle.origen.as_deref()),
        ("Estado", Some(estado)),
        ("Clave de acceso", detalle.clave_acceso.as_deref()),
        ("Ambiente SRI", detalle.ambiente),
        ("Estado SRI", detalle.estado_sri.as_deref()),
        ("Asiento contable", asiento.as_deref()),
        ("Motivo de anulación", detalle.motivo.as_deref()),
        ("Fecha de anulación", detalle.anulado_el.as_deref()),
        ("Observación", detalle.observacion.as_deref()),
        ("Entrega prevista", detalle.extension["fecha_entrega_prevista"].as_str()),
        ("Bodega de destino", detalle.extension["bodega_entrega"].as_str()),
    ] {
        if let Some(valor) = valor.filter(|valor| !valor.is_empty()) {
            write!(
                html,
                r#"<dt class="col-sm-4">{nombre}</dt><dd class="col-sm-8 text-break">{}</dd>"#,
                escapar(valor)
            )
            .unwrap();
        }
    }
    html.push_str("</dl>");
    crate::modulos::configuracion::formularios::predeterminados::detalle(&mut html, &detalle.extension);
    cotejo_detalle(&mut html,detalle);
    write!(html, r#"<div class="table-responsive"><table class="table align-middle">
        <caption class="visually-hidden">Detalle del documento</caption>
        <thead><tr><th>Concepto</th><th class="text-end">{columna_base}</th>
        <th class="text-end">{columna_tasa}</th><th class="text-end">Total</th></tr></thead><tbody>"#).unwrap();
    for l in &detalle.lineas {
        write!(html, r#"<tr><th scope="row">{}"#, escapar(&l.descripcion)).unwrap();
        if let Some(bodega) = &l.bodega {
            write!(
                html,
                r#"<small class="d-block text-body-secondary">Bodega: {}</small>"#,
                escapar(bodega)
            )
            .unwrap();
        }
        if let Some(tipo) = &l.tipo_retencion {
            write!(
                html,
                r#"<small class="d-block text-body-secondary">{} · {}</small>"#,
                escapar(&tipo.to_uppercase()),
                escapar(l.codigo_retencion.as_deref().unwrap_or_default())
            )
            .unwrap();
        }
        let (base, tasa) = if retencion {
            (
                l.base_retencion.map(importe).unwrap_or_default(),
                l.porcentaje_retencion.map(importe).unwrap_or_default(),
            )
        } else {
            (decimal(l.cantidad, 1000, 3), decimal(l.precio, 10000, 4))
        };
        write!(html, r#"</th><td class="text-end">{base}</td><td class="text-end">{tasa}</td><td class="text-end">{}</td></tr>"#, importe(l.total)).unwrap();
    }
    html.push_str("</tbody><tfoot>");
    if !retencion {
        pie(&mut html, "Subtotal", d.subtotal);
        pie(&mut html, "Impuesto", d.impuesto);
    }
    pie(
        &mut html,
        if retencion { "Total retenido" } else { "Total" },
        d.total,
    );
    let volver = detalle.factura_devolucion.map_or_else(|| ruta.to_owned(), |factura| format!("/compras/documentos/{factura}/devoluciones"));
    write!(
        html,
        r#"</tfoot></table></div></div><div class="card-footer text-end">
        <a href="{volver}" class="btn btn-outline-secondary" data-ajax-close>Volver</a></div></section></div></div>"#
    )
    .unwrap();
    html
}

pub(super) fn cotejo_detalle(html: &mut String, detalle: &Detalle) {
    if let Some(cotejo) = &detalle.cotejo {
        let diferencia = importe(cotejo.diferencia.unsigned_abs());
        let signo = if cotejo.diferencia < 0 { "−" } else { "" };
        write!(html,r#"<section class="border rounded p-3 mb-3"><h2 class="h6">Recepciones aplicadas</h2>
            <p class="mb-2">Diferencia de mercancía USD {signo}{diferencia}</p>"#).unwrap();
        if let Some(motivo) = &cotejo.motivo {
            write!(html,r#"<p>Motivo de aprobación · {}</p>"#,escapar(motivo)).unwrap();
        }
        html.push_str(r#"<div class="table-responsive"><table class="table table-sm align-middle mb-0"><thead><tr>
            <th>Recepción</th><th>Concepto</th><th class="text-end">Cantidad</th>
            <th class="text-end">Base aplicada</th><th class="text-end">IVA de recepción</th></tr></thead><tbody>"#);
        for linea in &cotejo.aplicaciones {
            write!(html,r#"<tr><th scope="row">{}</th><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td>
                <td class="text-end">{}</td></tr>"#,escapar(&linea.numero),escapar(&linea.descripcion),
                decimal(linea.cantidad,1000,3),importe(linea.subtotal),importe(linea.impuesto)).unwrap();
        }
        html.push_str("</tbody></table></div></section>");
    }
}

pub fn formulario_devolucion(id: u64, datos: &serde_json::Value, puede_devolver: bool) -> String {
    let factura = &datos["factura"];
    let proveedor = escapar(factura["proveedor"].as_str().unwrap_or_default());
    let numero = escapar(factura["numero"].as_str().unwrap_or_default());
    let lineas = datos["lineas"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let editar = puede_devolver && lineas.iter().any(|linea| linea["cantidad_disponible"].as_str().unwrap_or("0.000") != "0.000");
    let ruta = format!("/compras/documentos/{id}/devoluciones");
    let mut html = format!(r#"<div class="app-content-header"><div class="container-fluid">
        <a class="text-decoration-none" href="/compras/documentos/{id}"><i class="bi bi-arrow-left" aria-hidden="true"></i> Volver a la factura</a>
        <h1 class="fs-3 mb-0 mt-2">Devoluciones de compra</h1><p class="text-body-secondary">{numero} · {proveedor}</p>
        </div></div><div class="app-content"><div class="container-fluid">
        <form class="card mb-3" action="{ruta}" method="post" data-devolucion-compra>
        <div class="card-body d-grid gap-3"><h2 class="h6 mb-0">Mercancía facturada por recepción</h2>
        <div class="alert alert-danger mb-0" role="alert" hidden></div>"#);
    if editar {
        html.push_str(r#"<div class="row g-3"><label class="col-md-5">Número de nota de crédito<input name="numero" class="form-control mt-1" maxlength="60" required></label>
            <label class="col-md-7">Motivo<input name="motivo" class="form-control mt-1" maxlength="250" required></label></div>"#);
    }
    write!(html,r#"<div class="table-responsive"><table class="table align-middle mb-0"><thead><tr>
        <th>Producto</th><th>Recepción</th><th>Bodega</th><th class="text-end">Facturado</th><th class="text-end">Disponible</th>{}</tr></thead><tbody>"#,
        if editar { r#"<th class="text-end">Cantidad a devolver</th>"# } else { "" }).unwrap();
    let mut indice = 0;
    for linea in lineas {
        let disponible = linea["cantidad_disponible"].as_str().unwrap_or("0.000");
        write!(html,r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td>"#,
            escapar(linea["descripcion"].as_str().unwrap_or_default()),
            escapar(linea["numero_recepcion"].as_str().unwrap_or_default()),escapar(linea["bodega"].as_str().unwrap_or_default()),
            escapar(linea["cantidad_facturada"].as_str().unwrap_or_default()),escapar(disponible)).unwrap();
        if editar && disponible != "0.000" {
            let linea = escapar(linea["id_linea_recepcion"].as_str().unwrap_or_default());
            let maximo = escapar(disponible);
            write!(html,r#"<td><input type="hidden" name="lineas[{indice}][id_linea_recepcion]" value="{linea}">
                <input class="form-control text-end" type="number" name="lineas[{indice}][cantidad]"
                    min="0.001" max="{maximo}" step="0.001" data-devolucion-cantidad="{linea}" aria-label="Cantidad a devolver"></td>"#).unwrap();
            indice += 1;
        } else if editar {
            html.push_str("<td>—</td>");
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table></div></div>");
    if editar {
        html.push_str(r#"<div class="card-footer text-end"><button class="btn btn-primary" type="submit">Registrar devolución y nota de crédito</button></div>"#);
    }
    html.push_str(r#"</form><section class="card"><h2 class="h6 card-header mb-0">Notas de crédito de la compra</h2>
        <div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Número</th><th>Fecha</th><th>Motivo</th>
        <th class="text-end">Total</th><th>Estado</th></tr></thead><tbody>"#);
    let notas = datos["notas"]["data"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    if notas.is_empty() {
        html.push_str(r#"<tr><td colspan="5" class="text-body-secondary">Sin devoluciones registradas.</td></tr>"#);
    }
    for nota in notas {
        let id_nota = escapar(nota["id"].as_str().unwrap_or_default());
        let estado = if nota["anulada"] == true { "Anulada" } else { "Vigente" };
        write!(html,r#"<tr><th scope="row"><a href="/compras/notas-credito/{id_nota}">{}</a></th>
            <td>{}</td><td>{}</td><td class="text-end">{}</td><td>{estado}</td></tr>"#,
            escapar(nota["numero"].as_str().unwrap_or_default()),escapar(nota["fecha"].as_str().unwrap_or_default()),
            escapar(nota["motivo"].as_str().unwrap_or_default()),escapar(nota["total"].as_str().unwrap_or_default())).unwrap();
    }
    html.push_str("</tbody></table></div>");
    let pagina = datos["notas"]["pagina"].as_u64().unwrap_or(1);
    let mas = datos["notas"]["mas"] == true;
    if pagina > 1 || mas {
        html.push_str(r#"<div class="card-footer d-flex justify-content-end gap-2">"#);
        if pagina > 1 {
            write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="?page={}">Anterior</a>"#,pagina-1).unwrap();
        }
        if mas {
            write!(html,r#"<a class="btn btn-sm btn-outline-secondary" href="?page={}">Siguiente</a>"#,pagina+1).unwrap();
        }
        html.push_str("</div>");
    }
    html.push_str("</section></div></div>");
    html
}

pub fn formulario_anulacion(registro: Registro, ruta: &str, detalle: &Detalle) -> String {
    let id = detalle.documento.id;
    let numero = escapar(&detalle.documento.numero);
    let (titulo, aviso) = match registro {
        Registro::RetencionCompra => ("Anular retención", "La anulación restituye el saldo de la compra y revierte el asiento de retención si existe."),
        Registro::CotizacionVenta => ("Anular cotización", "La cotización quedará anulada y su historial continuará disponible."),
        Registro::RetencionVenta => ("Anular retención", "La anulación restituye el saldo de la factura y revierte el asiento de retención si existe."),
        Registro::Compra if detalle.compra_cotejada => ("Anular compra cotejada", "La anulación libera las cantidades aplicadas a las recepciones y revierte el asiento de compra."),
        Registro::Compra => ("Anular compra", "La anulación revierte el asiento contable y retira las unidades recibidas de su bodega. Si el costo cambió, se contabiliza la diferencia de valoración."),
        Registro::DevolucionCompra => ("Anular devolución", "La anulación devuelve las unidades a su bodega, habilita el saldo para devolver y revierte el asiento de la nota de crédito."),
        Registro::NotaCreditoVenta|Registro::NotaDebitoVenta|Registro::NotaDebitoCompra => ("Anular nota", "La anulación interna está disponible antes de la firma o el envío fiscal. Se libera el ajuste de cartera y se revierte el asiento cuando corresponda."),
        _ => ("Anular factura", "La anulación repone los productos en su bodega y revierte el asiento contable."),
    };
    if registro.origen().0 == "ventas" {
        return format!(r#"<div class="app-content py-3"><div class="container-fluid">
          <form class="card" method="post" action="{ruta}/{id}/anular" data-anulacion-nativa>
            <h1 class="card-header fs-5">Anular documento</h1>
            <div class="card-body">
              <div class="alert alert-danger" role="alert" hidden></div>
              <p><strong>{numero}</strong> · {}</p><p class="text-body-secondary">{aviso}</p>
              <label class="form-label" for="com-motivo">Motivo de anulación</label>
              <textarea name="motivo" id="com-motivo" class="form-control" rows="3" maxlength="250" required></textarea>
            </div>
            <div class="card-footer d-flex justify-content-end gap-2">
              <a class="btn btn-outline-secondary" href="{ruta}/{id}">Cancelar</a>
              <button class="btn btn-danger" type="submit">Confirmar anulación</button>
            </div>
          </form></div></div>"#, escapar(&detalle.documento.tercero));
    }
    format!(r#"<div class="app-content py-3"><div class="container-fluid">
        <form class="card" method="post" action="{ruta}/{id}/anular" data-anulacion-nativa>
          <h1 class="card-header fs-5">{titulo} {numero}</h1>
          <div class="card-body d-grid gap-3">
            <div class="alert alert-danger mb-0" role="alert" hidden></div>
            <p class="mb-0">{aviso}</p>
            <label>Motivo de la anulación<textarea name="motivo" class="form-control mt-1" maxlength="250" required></textarea></label>
          </div>
          <div class="card-footer d-flex justify-content-end gap-2">
            <a class="btn btn-outline-secondary" href="{ruta}/{id}">Volver al detalle</a>
            <button class="btn btn-danger" type="submit">Confirmar anulación</button>
          </div>
        </form></div></div>"#)
}

fn pie(html: &mut String, titulo: &str, valor: u64) {
    write!(html, r#"<tr><th scope="row" colspan="3" class="text-end">{titulo}</th><td class="text-end">{}</td></tr>"#, importe(valor)).unwrap();
}

fn decimal(valor: u64, escala: u64, precision: usize) -> String {
    format!("{},{:0precision$}", valor / escala, valor % escala)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::modulos::comercial::dominio::{CarteraVenta, DatosAcciones};

    #[test]
    fn alta_de_producto_comparte_la_ficha_en_compra_manual_y_xml() {
        let secciones = Secciones::default();
        let compra = |puede_crear_producto| formulario_compra("2026-12-14", 2026,
            OpcionesFormularioCompra { puede_crear_producto, ..Default::default() },
            &secciones, &secciones);
        let html = compra(true);
        for plantilla in ["data-compra-plantilla", "data-xml-fila"] {
            let fila = html.split_once(plantilla).unwrap().1.split_once("</template>").unwrap().0;
            assert!(fila.contains(productos::ABRIR_NUEVO) && fila.contains("data-compra-crear-producto"));
        }
        for recurso in ["/usuarios-form.js", "/producto-galeria.js"] {
            assert_eq!(html.matches(recurso).count(), 1);
        }
        let sin_alta = compra(false);
        assert!(!sin_alta.contains("data-compra-crear-producto"));
        assert!(!sin_alta.contains(productos::RECURSOS_FICHA));
        assert!(sin_alta.contains("/compras/documentos/opciones/productos"));
    }

    #[test]
    fn pagos_de_compra_separan_la_consulta_del_permiso_de_tesoreria() {
        let pagina = Pagina { total: 1, documentos: vec![Documento {
            id: 22, numero: "C-22".into(), fecha: "2026-11-01".into(), tercero: "Proveedor".into(),
            subtotal: 10000, impuesto: 0, total: 10000, anulado: false, acciones: DatosAcciones::default(),
        }] };
        let filtros = Filtros { desde: None, hasta: None, q: "", pagina: 1, por_pagina: 20, compras: None };
        let mostrar = |acciones: &Acciones| listado(Registro::Compra, "/compras/documentos", &filtros, &pagina, acciones);
        let mut acciones = Acciones::default();
        assert!(!mostrar(&acciones).contains("Estado de pago"));
        acciones.pagos_compra = Some([(22, PagoCompra {
            proveedor: Some(8), vence: Some("2026-11-15".into()), ajuste: Some(-500), pagado: Some(3500),
            saldo: Some(6000), estado: ("Pago parcial","text-bg-primary"), vencida: true,
        })].into());
        let html = mostrar(&acciones);
        for texto in ["Estado de pago", "35.00", "60.00", "Pago parcial", "Vencida", "Cuentas por pagar"] {
            assert!(html.contains(texto), "{texto}");
        }
        assert!(!html.contains("/proveedores/8/estado-de-cuenta") && !html.contains("Registrar pago"));
        acciones.ver_proveedores = true;
        acciones.cobrar = true;
        let html = mostrar(&acciones);
        assert!(html.contains("/proveedores/8/estado-de-cuenta") && html.contains("/proveedores/pagos/22/crear"));
        acciones.pagos_compra.as_mut().unwrap().get_mut(&22).unwrap().saldo = Some(0);
        assert!(!mostrar(&acciones).contains("Registrar pago"));
    }

    #[test]
    fn la_lista_distingue_el_credito_abonado_de_un_cobro() {
        let factura = |cartera, anulado| Documento {
            id: 1,
            numero: "001-001-000000001".into(),
            fecha: "2026-12-14".into(),
            tercero: "Cliente de prueba".into(),
            subtotal: 1500,
            impuesto: 0,
            total: 1500,
            anulado,
            acciones: DatosAcciones {
                cartera,
                ..DatosAcciones::default()
            },
        };
        let filtros = Filtros {
            desde: None,
            hasta: None,
            q: "",
            pagina: 1,
            por_pagina: 20,
            compras: None,
        };
        let mostrar = |documento| {
            listado(
                Registro::Venta,
                "/ventas/documentos",
                &filtros,
                &Pagina { total: 1, documentos: vec![documento] },
                &Acciones::default(),
            )
        };
        let parcial = CarteraVenta {
            ajuste_documentos: -400,
            acreditado: 400,
            cobrado: 100,
        };
        let html = mostrar(factura(parcial, false));
        for texto in [
            "Nota de crédito parcial",
            "Por cobrar · USD 10.00",
            "Acreditado · USD 4.00",
            "Cobrado · USD 1.00",
        ] {
            assert!(html.contains(texto), "{texto}");
        }
        let completo = CarteraVenta {
            ajuste_documentos: -1500,
            acreditado: 1500,
            cobrado: 0,
        };
        let html = mostrar(factura(completo, false));
        assert!(html.contains("Anulada por nota de crédito") && html.contains("Sin saldo pendiente"));
        assert!(!html.contains("Pagada") && !html.contains("Cobrado · USD"));
        let cobrada = CarteraVenta { cobrado: 1500, ..CarteraVenta::default() };
        assert!(mostrar(factura(cobrada, false)).contains("Pagada"));
        assert!(mostrar(factura(CarteraVenta::default(), true)).contains("Anulada directamente"));
    }
}
