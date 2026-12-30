pub(in crate::modulos) mod administracion;
pub mod auditoria;
pub mod admin_menu;
pub(crate) mod empresas;
pub(crate) mod formularios;
pub mod http;
pub(crate) mod guia;
pub mod importaciones;
pub(in crate::modulos) mod listados;
pub(crate) mod mantenimiento;
pub(super) mod persistencia;
pub mod roles;
pub mod sucursales;
pub mod ubicaciones;
pub mod usuarios;
pub mod vista;

pub const RUTA: &str = "/configuracion/importaciones";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Paso {
    Sucursales,
    Bodegas,
    Periodos,
    Categorias,
    Plantillas,
    Productos,
    Integracion,
    Tesoreria,
    Marcas,
    Unidades,
}

pub const PASOS: [Paso; 8] = [
    Paso::Sucursales,
    Paso::Bodegas,
    Paso::Periodos,
    Paso::Categorias,
    Paso::Plantillas,
    Paso::Productos,
    Paso::Integracion,
    Paso::Tesoreria,
];

impl Paso {
    pub fn obligatorio(self) -> bool {
        self != Self::Productos
    }
    pub fn clave(self) -> &'static str {
        match self {
            Self::Sucursales => "sucursales",
            Self::Bodegas => "bodegas",
            Self::Periodos => "periodos",
            Self::Categorias => "categorias",
            Self::Plantillas => "plantillas",
            Self::Productos => "productos",
            Self::Integracion => "integracion",
            Self::Tesoreria => "tesoreria",
            Self::Marcas => "marcas",
            Self::Unidades => "unidades",
        }
    }

    pub fn titulo(self) -> &'static str {
        match self {
            Self::Sucursales => "Sucursales",
            Self::Bodegas => "Bodegas",
            Self::Periodos => "Período contable",
            Self::Categorias => "Categorías de productos",
            Self::Plantillas => "Plantillas contables por categoría",
            Self::Productos => "Productos y servicios",
            Self::Integracion => "Integración contable",
            Self::Tesoreria => "Caja o banco",
            Self::Marcas => "Marcas",
            Self::Unidades => "Unidades de medida",
        }
    }

    pub fn desde(clave: &str) -> Option<Self> {
        PASOS
            .into_iter()
            .chain([Self::Marcas, Self::Unidades])
            .find(|paso| paso.clave() == clave)
    }

    pub fn ruta_menu(self) -> &'static str {
        match self {
            Self::Sucursales => "configuracion.sucursales.index",
            Self::Bodegas => "inventarios.bodegas.index",
            Self::Periodos => "contabilidad.periodos.index",
            Self::Categorias => "inventarios.categorias.index",
            Self::Plantillas => "inventarios.plantillas-contables.index",
            Self::Productos => "inventarios.productos.index",
            Self::Integracion => "contabilidad.integraciones.index",
            Self::Tesoreria => "caja-bancos.cuentas.index",
            Self::Marcas => "inventarios.marcas.index",
            Self::Unidades => "inventarios.unidades.index",
        }
    }
}

pub struct EstadoInicial {
    pub pasos: [(bool, String); 8],
    pub productos: u64,
    pub personas: Option<bool>,
}

impl EstadoInicial {
    pub fn completos(&self) -> usize {
        self.pasos.iter().filter(|(listo, _)| *listo).count()
    }

    pub fn requeridos(&self) -> usize {
        PASOS.into_iter().filter(|paso| paso.obligatorio()).count()
    }

    pub fn requeridos_completos(&self) -> usize {
        PASOS.into_iter().zip(&self.pasos)
            .filter(|(paso, (listo, _))| paso.obligatorio() && *listo)
            .count()
    }

    pub fn listo_para_operar(&self) -> bool {
        self.requeridos_completos() == self.requeridos()
    }
}
