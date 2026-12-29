mod anulacion;
mod acuerdos;
pub(in crate::modulos) use anulacion::revertir_asiento_vinculado;
mod api_documentos;
mod aplicacion;
mod archivo_clientes;
pub(in crate::modulos) mod cartera_proveedores;
mod cobro;
pub(in crate::modulos) mod compra;
mod compras_pendientes;
mod importaciones_compra;
mod importaciones_compra_datos;
pub(in crate::modulos) use importaciones_compra_datos::documento_vinculado as compra_en_importacion;
mod solicitudes;
pub(in crate::modulos) use compras_pendientes::ordenes_pendientes;
mod cotejo;
mod cotizaciones;
pub(in crate::modulos) mod dominio;
pub(crate) mod http;
mod devolucion;
pub(in crate::modulos) mod movimientos;
pub(in crate::modulos) mod orden;
pub(crate) mod recepcion;
pub(in crate::modulos) use recepcion::compatibilidad as compatibilidad_contable;
mod mysql;
mod retencion;
mod recurrencias;
mod trazabilidad;
pub(super) mod liquidacion;
mod liquidacion_reembolso;
mod terceros;
pub(in crate::modulos) use terceros::{buscar_saldo, ruta_selector_tercero, vincular_documento as vincular_saldo};
mod respaldo;
mod reportes_web;
mod sri;
pub(in crate::modulos) use sri::PRIORIDAD_ESTADO as PRIORIDAD_ESTADO_SRI;
mod electronicos;
pub(crate) use electronicos::certificacion::ejecutar as homologar_sri;
mod factura_xml;
pub(in crate::modulos) mod nota_credito;
mod nota_credito_recibida;
mod pos;
mod pos_adquirentes;
pub(in crate::modulos) mod fabricacion;
pub(in crate::modulos) mod nota_debito;
mod ride;
mod tesoreria;
pub(crate) use tesoreria::listados::ruta_menu as ruta_tesoreria;
pub(crate) use tesoreria::listados::icono_menu as icono_tesoreria;
pub(crate) mod venta;
pub(in crate::modulos) mod vista;
pub(in crate::modulos) use vista::paginacion_tabla;
pub(in crate::modulos) use reportes_web::codificar as codificar_busqueda;
pub(in crate::modulos) use reportes_web::codificar as codificar_consulta;
pub(in crate::modulos) use reportes_web::tipos_neto_sql;

pub(in crate::modulos) mod xml;
mod xml_compra;
mod xml_retencion;

#[cfg(test)]
pub(crate) use xml_compra::pruebas::comprobante as comprobante_xml_prueba;
#[cfg(test)]
pub(crate) use trazabilidad::pruebas::comprobantes_web;

#[cfg(test)]
pub(crate) fn firmar_nota_debito_prueba(certificado: &str, xml: &str) -> String {
    let cifrado = crate::modulos::clinica::cifrado::CifradoClinico::nuevo(&"P".repeat(32), "").unwrap();
    let proyecto = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    crate::modulos::configuracion::empresas::firma::firmar(proyecto, Some(&cifrado), certificado, "notaDebito", xml).unwrap()
}
