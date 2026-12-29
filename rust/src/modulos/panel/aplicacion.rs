use serde_json::{Value, json};
use std::collections::HashSet;

use super::dominio::{GRAFICOS, Opcion, orden};

pub fn preferencias(datos: &Value, guardar: bool) -> Option<Value> {
    crate::preferencias_panel::resolver(&json!({
        "modo": if guardar { "guardar" } else { "leer" },
        "orden": orden(),
        "graficos": GRAFICOS.map(|(id, _)| id),
        "preferencias": datos,
    }))
    .ok()
}

pub fn ordenar_menu(opciones: &mut [Opcion], orden: &[u64]) {
    opciones.sort_by_key(|opcion| {
        if opcion.padre.is_none() {
            orden
                .iter()
                .position(|&id| id == opcion.id)
                .unwrap_or(orden.len())
        } else {
            orden.len()
        }
    });
}

pub fn orden_solicitado(datos: &Value) -> Option<Vec<u64>> {
    let mut vistos = HashSet::new();
    datos["orden"]
        .as_array()?
        .iter()
        .map(|valor| {
            let id = valor
                .as_u64()
                .or_else(|| valor.as_str()?.trim().parse().ok())?;
            vistos.insert(id).then_some(id)
        })
        .collect()
}

#[test]
fn catalogo_administrativo_con_destinos_nativos() {
    let catalogo: Value = serde_json::from_str(include_str!("../configuracion/catalogos-acceso.json")).unwrap();
    let destinos = catalogo["destinos"].as_object().unwrap();
    let faltan: Vec<_> = destinos.keys().filter(|k| !ruta_nativa(k).is_some_and(|v| v.starts_with('/'))).collect();
    assert!(!destinos.is_empty() && faltan.is_empty(), "Destinos sin ruta: {faltan:?}");
}

pub fn ruta_nativa(ruta: &str) -> Option<&'static str> {
    if let Some(destino) = crate::modulos::tributario::ruta_menu(ruta) {
        return Some(destino);
    }
    if let Some(destino) = crate::modulos::rrhh::ruta_menu(ruta) {
        return Some(destino);
    }
    if let Some(destino) = crate::modulos::activos_fijos::ruta_menu(ruta) {
        return Some(destino);
    }
    if let Some(destino) = crate::modulos::comercial::ruta_tesoreria(ruta) {
        return Some(destino);
    }
    if let Some(destino) = crate::modulos::clientes::http::ruta_menu(ruta)
        .or_else(|| crate::modulos::comercial::cartera_proveedores::ruta_menu(ruta))
        .or_else(|| crate::modulos::comercial::http::ruta_archivo_directorios(ruta))
    {
        return Some(destino);
    }
    match ruta {
        "dashboard" => Some("/"),
        "ambulatorio.index" => Some("/ambulatorio"),
        "hospitalizacion.index" => Some("/hospital"),
        "swagger.index" => Some("/docs/api"),
        "hospitalizacion.cuentas" => Some(crate::modulos::clinica::cuenta::RUTA_ADMIN),
        "configuracion.importaciones.index" => Some("/configuracion/importaciones"),
        "configuracion.importaciones.productos.index" => {
            Some(crate::modulos::configuracion::importaciones::PRODUCTOS)
        }
        "configuracion.personas.importaciones.index" => {
            Some(crate::modulos::configuracion::importaciones::PERSONAS)
        }
        "configuracion.sucursales.index" => Some(crate::modulos::configuracion::sucursales::RUTA_SUCURSALES),
        "configuracion.empresas.index" => Some(crate::modulos::configuracion::empresas::RUTA_EMPRESAS),
        "configuracion.empresas.parametros" => Some(crate::modulos::configuracion::empresas::RUTA_FISCAL),
        "configuracion.menu.index" => Some(crate::modulos::configuracion::admin_menu::RUTA_ADMIN_MENU),
        "configuracion.suscripciones.planes.index" => Some(crate::modulos::saas::RUTA_PLANES),
        "configuracion.suscripciones.bancos.index" => Some(crate::modulos::saas::RUTA_CUENTA_RECEPTORA),
        "configuracion.mantenimiento.index" => Some(crate::modulos::configuracion::mantenimiento::RUTA),
        "configuracion.roles.index" => Some(crate::modulos::configuracion::roles::RUTA_ROLES),
        "configuracion.usuarios.index" => Some(crate::modulos::configuracion::usuarios::RUTA_USUARIOS),
        "configuracion.catalogos-ambulatorio.index" => Some("/configuraciones/catalogos-ambulatorio"),
        "disenador-formularios.index" => Some(crate::modulos::configuracion::formularios::DISENO),
        "formularios-dinamicos.index" => Some(crate::modulos::configuracion::formularios::PUBLICADOS),
        "auditoria.logs.index" => Some(crate::modulos::configuracion::auditoria::RUTA_BITACORA),
        "configuracion.ubicaciones.index" => Some(crate::modulos::configuracion::ubicaciones::RUTA_UBICACIONES),
        "inventarios.bodegas.index" => Some("/inventarios/bodegas"),
        "inventarios.transferencias.index" => Some(crate::modulos::inventarios::TRANSFERENCIAS),
        "inventarios.movimientos.index" => Some(crate::modulos::inventarios::MOVIMIENTOS),
        "inventarios.ajustes.index" => Some(crate::modulos::inventarios::AJUSTES),
        "inventarios.existencias.index" => Some(crate::modulos::inventarios::consultas::EXISTENCIAS),
        "inventarios.kardex.index" => Some(crate::modulos::inventarios::consultas::KARDEX),
        "inventarios.reportes.index" => Some(crate::modulos::inventarios::consultas::REPORTES),
        "inventarios.reposicion.index" => Some("/inventarios/reposicion"),
        "inventarios.wms.index" => Some("/inventarios/wms"),
        "inventarios.fabricacion.index" => Some(crate::modulos::comercial::fabricacion::RUTA),
        "proyectos.index" => Some(crate::modulos::proyectos::RUTA),
        "contabilidad.cuentas.index" => Some(crate::modulos::contabilidad::RUTA_CUENTAS),
        "contabilidad.consolidaciones.index" => Some(crate::modulos::contabilidad::consolidacion::RUTA),
        "contabilidad.asientos.index" => Some(crate::modulos::contabilidad::asientos::RUTA_ASIENTOS),
        "contabilidad.reportes.libro-diario" => Some(crate::modulos::contabilidad::libros::RUTA_DIARIO),
        "contabilidad.reportes.mayorizacion" => Some(crate::modulos::contabilidad::libros::RUTA_MAYOR),
        "contabilidad.periodos.index" => Some(crate::modulos::contabilidad::RUTA_PERIODOS),
        "contabilidad.centros-costos.index" => Some(crate::modulos::contabilidad::RUTA_CENTROS),
        "contabilidad.reportes.balance-financiero" => Some(crate::modulos::contabilidad::balance::RUTA_BALANCE),
        "contabilidad.reportes.balance-comprobacion" => Some(crate::modulos::contabilidad::reportes_periodo::RUTA_COMPROBACION),
        "contabilidad.reportes.estado-resultados" => Some(crate::modulos::contabilidad::reportes_periodo::RUTA_RESULTADOS),
        "contabilidad.reportes.planificacion-financiera" => Some(crate::modulos::contabilidad::planificacion::RUTA),
        "contabilidad.reportes.flujo-caja" => Some(crate::modulos::contabilidad::otros_reportes::RUTA_CAJA),
        "contabilidad.reportes.cambios-patrimonio" => Some(crate::modulos::contabilidad::otros_reportes::RUTA_PATRIMONIO),
        "contabilidad.reportes.resultados-centros-costos" => Some(crate::modulos::contabilidad::otros_reportes::RUTA_RESULTADOS),
        "contabilidad.reportes.movimientos-centros-costos" => Some(crate::modulos::contabilidad::otros_reportes::RUTA_MOVIMIENTOS),
        "inventarios.categorias.index" => Some("/inventarios/categorias"),
        "inventarios.productos.index" => Some("/inventarios/productos"),
        "inventarios.marcas.index" => Some("/inventarios/marcas"),
        "inventarios.unidades.index" => Some("/inventarios/unidades"),
        "inventarios.plantillas-contables.index" => Some("/inventarios/plantillas-contables"),
        "contabilidad.integraciones.index" => Some(crate::modulos::contabilidad::integracion::RUTA_INTEGRACION),
        "clientes.index" => Some("/clientes"),
        "clientes.crm" => Some("/clientes/crm"),
        "clientes.crm.agenda" => Some("/clientes/crm/agenda"),
        "clientes.crm.crear" => Some("/clientes/crm/crear"),
        "clientes.create" => Some("/clientes/create"),
        "proveedores.index" => Some("/proveedores"),
        "proveedores.documentos.liquidaciones-de-compra" => Some("/proveedores/documentos/liquidaciones-de-compra"),
        "proveedores.create" => Some("/proveedores/create"),
        "ventas.documentos.index" => Some("/ventas/documentos"),
        "ventas.pos.index" => Some("/ventas/punto-de-venta"),
        "ventas.documentos.create" => Some("/ventas/documentos/crear"),
        "compras.documentos.index" => Some("/compras/documentos"),
        "compras.documentos.create" => Some("/compras/documentos/crear"),
        "ventas.retenciones.index" => Some("/ventas/retenciones"),
        "ventas.retenciones.create" => Some("/ventas/retenciones/crear"),
        "compras.retenciones.index" => Some("/compras/retenciones"),
        "compras.retenciones.create" => Some("/compras/retenciones/crear"),
        "ventas.cotizaciones.index" => Some("/ventas/cotizaciones"),
        "ventas.notas-credito.index" => Some("/ventas/notas-credito"),
        "ventas.notas-debito.index" => Some("/ventas/notas-debito"),
        "ventas.anulaciones.index" => Some("/ventas/anulaciones"),
        "ventas.reportes.index" => Some("/ventas/reportes"),
        "compras.ordenes-compra.index" => Some("/compras/ordenes-compra"),
        "compras.acuerdos.index" => Some("/compras/acuerdos"),
        "compras.importaciones.index" => Some("/compras/importaciones"),
        "compras.acuerdos.create" => Some("/compras/acuerdos/crear"),
        "compras.ordenes-compra.create" => Some("/compras/ordenes-compra/crear"),
        "compras.aprobaciones.index" => Some("/compras/ordenes-compra/aprobaciones"),
        "compras.notas-credito.index" => Some("/compras/notas-credito"),
        "compras.notas-debito.index" => Some("/compras/notas-debito"),
        "compras.anulaciones.index" => Some("/compras/anulaciones"),
        "compras.reportes.index" => Some("/compras/reportes"),
        _ => None,
    }
}
