#[derive(Clone, Copy)]
pub enum Registro {
    Venta,
    Compra,
    CotizacionVenta,
    NotaCreditoVenta,
    NotaDebitoVenta,
    OrdenCompra,
    NotaCreditoCompra,
    NotaDebitoCompra,
    DevolucionCompra,
    RetencionVenta,
    RetencionCompra,
}

impl Registro {
    pub fn permiso(self) -> &'static str {
        match self {
            Self::Venta => "ventas.documentos.index",
            Self::Compra => "compras.documentos.index",
            Self::CotizacionVenta => "ventas.cotizaciones.index",
            Self::NotaCreditoVenta => "ventas.notas-credito.index",
            Self::NotaDebitoVenta => "ventas.notas-debito.index",
            Self::OrdenCompra => "compras.ordenes-compra.index",
            Self::NotaCreditoCompra | Self::DevolucionCompra => "compras.notas-credito.index",
            Self::NotaDebitoCompra => "compras.notas-debito.index",
            Self::RetencionVenta => "ventas.retenciones.index",
            Self::RetencionCompra => "compras.retenciones.index",
        }
    }

    pub fn origen(self) -> (&'static str, &'static str) {
        match self {
            Self::Venta => ("ventas", "documentos"),
            Self::Compra => ("compras", "documentos"),
            Self::CotizacionVenta => ("ventas", "cotizaciones"),
            Self::NotaCreditoVenta => ("ventas", "notas-credito"),
            Self::NotaDebitoVenta => ("ventas", "notas-debito"),
            Self::OrdenCompra => ("compras", "ordenes-compra"),
            Self::NotaCreditoCompra | Self::DevolucionCompra => ("compras", "notas-credito"),
            Self::NotaDebitoCompra => ("compras", "notas-debito"),
            Self::RetencionVenta => ("ventas", "retenciones"),
            Self::RetencionCompra => ("compras", "retenciones"),
        }
    }

    pub fn titulo(self) -> &'static str {
        match self {
            Self::Venta => "Facturas de venta",
            Self::Compra => "Facturas de compra",
            Self::CotizacionVenta => "Cotizaciones de venta",
            Self::NotaCreditoVenta => "Notas de crédito de venta",
            Self::NotaDebitoVenta => "Notas de débito de venta",
            Self::OrdenCompra => "Órdenes de compra",
            Self::NotaCreditoCompra => "Notas de crédito de compra",
            Self::NotaDebitoCompra => "Notas de débito de compra",
            Self::DevolucionCompra => "Nota de crédito de compra",
            Self::RetencionVenta => "Retenciones de venta",
            Self::RetencionCompra => "Retenciones de compra",
        }
    }
}

pub struct Ambito {
    pub empresa: u64,
    pub sucursal: u64,
    pub periodo: u16,
}

pub struct Filtros<'a> {
    pub desde: Option<&'a str>,
    pub hasta: Option<&'a str>,
    pub q: &'a str,
    pub pagina: u64,
    pub por_pagina: u64,
    pub compras: Option<FiltrosCompras<'a>>,
}

pub struct FiltrosCompras<'a> {
    pub comprobante: &'a str,
    pub destino: &'a str,
    pub liquidaciones: bool,
}

#[derive(Debug)]
pub struct Documento {
    pub id: u64,
    pub numero: String,
    pub fecha: String,
    pub tercero: String,
    pub subtotal: u64,
    pub impuesto: u64,
    pub total: u64,
    pub anulado: bool,
    pub acciones: DatosAcciones,
}

impl Documento {
    pub fn credito_total(&self) -> bool {
        let acreditado = self.acciones.cartera.acreditado;
        acreditado > 0 && acreditado >= self.total
    }

    pub fn estado_venta(&self) -> (&'static str, &'static str) {
        if self.anulado {
            ("Anulada directamente", "text-bg-secondary")
        } else if self.credito_total() {
            ("Anulada por nota de crédito", "text-bg-secondary")
        } else if self.acciones.cartera.acreditado > 0 {
            ("Nota de crédito parcial", "text-bg-warning")
        } else {
            ("Vigente", "text-bg-success")
        }
    }

    pub fn etiqueta_saldo_venta(&self) -> Option<&'static str> {
        if self.anulado {
            return None;
        }
        let cartera = self.acciones.cartera;
        Some(match cartera.saldo(self.total).cmp(&0) {
            std::cmp::Ordering::Less => "Saldo a favor",
            std::cmp::Ordering::Greater => "Por cobrar",
            std::cmp::Ordering::Equal
                if cartera.acreditado == 0 && cartera.cobrado > 0 && cartera.cobrado >= self.total =>
            {
                "Pagada"
            }
            std::cmp::Ordering::Equal => "Sin saldo pendiente",
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CarteraVenta {
    pub ajuste_documentos: i64,
    pub acreditado: u64,
    pub cobrado: u64,
}

impl CarteraVenta {
    pub fn saldo(self, total: u64) -> i128 {
        i128::from(total) + i128::from(self.ajuste_documentos) - i128::from(self.cobrado)
    }
}

#[derive(Debug, Default)]
pub struct DatosAcciones {
    pub asiento: Option<(u64, u64)>,
    pub reversion: Option<(u64, u64)>,
    pub estado_aprobacion: Option<String>,
    pub clave_compra: Option<String>,
    pub xml: bool,
    pub respaldo: bool,
    pub cotejada: bool,
    pub devolucion_fisica: bool,
    pub cartera: CarteraVenta,
    pub estado_sri: Option<String>,
    pub mostrar_estado_sri: bool,
    pub auditoria: [Option<String>; 4],
    pub liquidacion: bool,
    pub reembolso: bool,
    pub destinos_compra: String,
}

pub struct Detalle {
    pub documento: Documento,
    pub observacion: Option<String>,
    pub motivo: Option<String>,
    pub anulado_el: Option<String>,
    pub origen: Option<String>,
    pub clave_acceso: Option<String>,
    pub ambiente: Option<&'static str>,
    pub estado_sri: Option<String>,
    pub xml_retencion: bool,
    pub xml_compra: bool,
    pub respaldo_mime: Option<String>,
    pub numero_asiento: Option<u64>,
    pub cotejo: Option<CotejoDetalle>,
    pub compra_cotejada: bool,
    pub factura_devolucion: Option<u64>,
    pub extension: serde_json::Value,
    pub lineas: Vec<Linea>,
}

pub struct CotejoDetalle {
    pub diferencia: i64,
    pub motivo: Option<String>,
    pub aplicaciones: Vec<AplicacionRecepcion>,
}

pub struct AplicacionRecepcion {
    pub numero: String,
    pub descripcion: String,
    pub cantidad: u64,
    pub subtotal: u64,
    pub impuesto: u64,
}

pub struct Linea {
    pub descripcion: String,
    pub id_producto: Option<u64>,
    pub codigo_producto: Option<String>,
    pub destino_compra: String,
    pub bodega: Option<String>,
    pub tipo_retencion: Option<String>,
    pub codigo_retencion: Option<String>,
    pub base_retencion: Option<u64>,
    pub porcentaje_retencion: Option<u64>,
    pub cantidad: u64,
    pub precio: u64,
    pub total: u64,
}

pub struct Pagina {
    pub total: u64,
    pub documentos: Vec<Documento>,
}

#[derive(Debug)]
pub struct ErrorRepositorio;

pub trait Repositorio {
    fn listar(
        &mut self,
        registro: Registro,
        ambito: &Ambito,
        filtros: &Filtros<'_>,
    ) -> Result<Pagina, ErrorRepositorio>;
    fn detalle(
        &mut self,
        registro: Registro,
        ambito: &Ambito,
        id: u64,
    ) -> Result<Option<Detalle>, ErrorRepositorio>;
}
