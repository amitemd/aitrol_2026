use serde_json::{Value, json};

pub const INDICADORES: [&str; 5] = ["ventas", "compras", "bancos", "cobrar", "pagar"];
pub const PANELES: [&str; 4] = ["tendencia", "alertas", "accesos", "productos"];
pub const GRAFICOS: [(&str, &str); 4] = [
    ("line", "Líneas"),
    ("bar", "Barras"),
    ("scatter", "Dispersión"),
    ("area", "Área"),
];

pub fn orden() -> Value {
    json!({ "indicadores": INDICADORES, "paneles": PANELES })
}

#[derive(Clone)]
pub struct Opcion {
    pub id: u64,
    pub padre: Option<u64>,
    pub nombre: String,
    pub ruta: Option<String>,
    pub icono: Option<String>,
    pub solo_administrador: bool,
}

pub struct Sucursal {
    pub id: u64,
    pub nombre: String,
    pub codigo: String,
    pub direccion: Option<String>,
}

pub struct Cabecera {
    pub clave_espacio: String,
    pub ambulatorio: bool,
    pub hospitalizacion: bool,
    pub configuracion_inicial_pendiente: bool,
    pub nombre: String,
    pub correo: String,
    pub tiene_foto: bool,
    pub administrador: bool,
    pub superadministrador: bool,
    pub cambiar_empresa: bool,
    pub empresa: Option<String>,
    pub sucursales: Vec<Sucursal>,
    pub sucursal: Option<u64>,
    pub periodo: u16,
    pub anio: u16,
    pub menu: Vec<Opcion>,
    pub formularios: Vec<crate::modulos::configuracion::formularios::AccesoPublicado>,
    pub ordenar_menu: bool,
}

impl Cabecera {
    pub fn sucursal_nombre(&self) -> Option<&str> {
        self.sucursales
            .iter()
            .find(|s| Some(s.id) == self.sucursal)
            .map(|s| s.nombre.as_str())
    }
}

pub struct Indicador {
    pub id: &'static str,
    pub titulo: &'static str,
    pub icono: &'static str,
    pub valores: Vec<(String, i64)>,
    pub destino: Option<String>,
    pub nota: String,
}

pub struct Acceso {
    pub ruta: &'static str,
    pub nombre: &'static str,
    pub icono: &'static str,
    pub accion: bool,
}

impl Acceso {
    pub fn destino(&self) -> Option<&'static str> {
        match (self.ruta, self.accion) {
            ("ventas.documentos.index", true) => Some("/ventas/documentos/crear"),
            ("compras.documentos.index", true) => Some("/compras/documentos/crear"),
            ("compras.ordenes-compra.index", true) => Some("/compras/ordenes-compra/crear"),
            ("caja-bancos.movimientos.index", true) => Some("/caja-bancos/movimientos/crear"),
            (ruta, false) => super::ruta_nativa(ruta),
            _ => None,
        }
    }
}

pub struct Datos {
    pub preferencias: Value,
    pub personalizable: bool,
    pub indicadores: Vec<Indicador>,
    pub series: Vec<Value>,
    pub alertas: Vec<(&'static str, u64, &'static str)>,
    pub accesos: Vec<Acceso>,
    pub productos: Option<Vec<Producto>>,
}

pub struct Producto {
    pub id: u64,
    pub nombre: String,
    pub codigo: String,
    pub precio: Option<i64>,
    pub imagen: Option<u64>,
}
