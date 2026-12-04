mod anulacion;
mod aplicacion;
mod compra;
mod cotejo;
mod dominio;
pub(crate) mod http;
mod devolucion;
mod movimientos;
mod mysql;
mod retencion;
pub(crate) mod venta;
mod vista;

mod xml;
mod xml_compra;

#[cfg(test)]
pub(crate) use xml_compra::pruebas::comprobante as comprobante_xml_prueba;
