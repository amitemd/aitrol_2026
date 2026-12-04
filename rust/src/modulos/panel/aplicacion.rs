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

pub fn ruta_nativa(ruta: &str) -> Option<&'static str> {
    match ruta {
        "dashboard" => Some("/"),
        "configuracion.importaciones.index" => Some("/configuracion/importaciones"),
        "configuracion.importaciones.productos.index" => {
            Some(crate::modulos::configuracion::importaciones::PRODUCTOS)
        }
        "configuracion.personas.importaciones.index" => {
            Some(crate::modulos::configuracion::importaciones::PERSONAS)
        }
        "configuracion.sucursales.index" => Some(crate::modulos::configuracion::sucursales::RUTA_SUCURSALES),
        "inventarios.bodegas.index" => Some("/configuracion/importaciones/bodegas"),
        "contabilidad.periodos.index" => Some("/configuracion/importaciones/periodos"),
        "inventarios.categorias.index" => Some("/configuracion/importaciones/categorias"),
        "inventarios.productos.index" => Some("/configuracion/importaciones/productos"),
        "inventarios.marcas.index" => Some("/configuracion/importaciones/marcas"),
        "inventarios.unidades.index" => Some("/configuracion/importaciones/unidades"),
        "inventarios.plantillas-contables.index" => Some("/configuracion/importaciones/plantillas"),
        "contabilidad.integraciones.index" => Some("/configuracion/importaciones/integracion"),
        "caja-bancos.cuentas.index" => Some("/configuracion/importaciones/tesoreria"),
        "clientes.index" => Some("/clientes"),
        "clientes.create" => Some("/clientes/create"),
        "proveedores.index" => Some("/proveedores"),
        "ventas.documentos.index" => Some("/ventas/documentos"),
        "compras.documentos.index" => Some("/compras/documentos"),
        "ventas.retenciones.index" => Some("/ventas/retenciones"),
        "compras.retenciones.index" => Some("/compras/retenciones"),
        _ => None,
    }
}
