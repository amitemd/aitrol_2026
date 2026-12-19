#[derive(Debug)]
pub struct Cliente {
    pub id: u64,
    pub nombre: String,
    pub tipo: u64,
    pub identificacion: String,
    pub correo: Option<String>,
    pub telefono: Option<String>,
    pub direccion: Option<String>,
    pub activo: bool,
    pub creado_por: Option<String>,
    pub creado_el: Option<String>,
    pub modificado_por: Option<String>,
    pub modificado_el: Option<String>,
}

impl Cliente {
    pub fn etiqueta_identificacion(&self) -> &'static str {
        match self.tipo {
            1 => "Cédula",
            2 => "RUC",
            3 => "Pasaporte",
            _ => "Identificación",
        }
    }

    pub fn estado(&self) -> &'static str {
        if self.activo { "Activo" } else { "Inactivo" }
    }
}

pub struct Filtros {
    pub busqueda: String,
    pub pagina: u64,
    pub por_pagina: u64,
}

impl Filtros {
    pub fn nuevos(busqueda: &str, pagina: u64, por_pagina: u64) -> Option<Self> {
        let busqueda = busqueda.trim();
        if busqueda.chars().count() > 160
            || !(1..=1_000_000).contains(&pagina)
            || !(1..=100).contains(&por_pagina)
        {
            return None;
        }
        Some(Self {
            busqueda: busqueda.into(),
            pagina,
            por_pagina,
        })
    }

    pub fn desplazamiento(&self) -> u64 {
        (self.pagina - 1) * self.por_pagina
    }
}

pub struct Pagina {
    pub clientes: Vec<Cliente>,
    pub total: u64,
}

#[derive(Debug)]
pub struct ErrorRepositorio;

pub trait RepositorioClientes {
    fn listar(&mut self, empresa: u64, filtros: &Filtros) -> Result<Pagina, ErrorRepositorio>;
    fn buscar(&mut self, empresa: u64, id: u64) -> Result<Option<Cliente>, ErrorRepositorio>;
}

pub const COMPONENTES: [(&str, &str, usize); 4] = [
    ("primer_nombre", "Primer nombre", 80),
    ("segundo_nombre", "Segundo nombre", 80),
    ("primer_apellido", "Primer apellido", 50),
    ("segundo_apellido", "Segundo apellido", 50),
];

pub const PERFIL_PERSONA: [(&str, &str, usize); 9] = [
    ("fecha_nacimiento", "Fecha de nacimiento", 10),
    ("observacion", "Observación", 3000),
    ("celular", "Celular", 100),
    ("urbanizacion", "Urbanización", 100),
    ("etapa", "Etapa", 100),
    ("manzana", "Manzana", 100),
    ("villa", "Villa", 100),
    ("referencia", "Referencia de entrega", 1000),
    ("direccion", "Dirección", 255),
];

#[derive(Default)]
pub struct Edicion {
    pub campos: std::collections::HashMap<String, String>,
}

impl Edicion {
    pub fn valor(&self, campo: &str) -> &str {
        self.campos.get(campo).map_or("", String::as_str)
    }
}

pub struct DatosCliente {
    pub tipo: u64,
    pub identificacion: String,
    pub activo: bool,
    pub persona: Vec<(&'static str, Option<String>)>,
    pub perfil: serde_json::Value,
    pub nombre_simple: bool,
}

#[derive(Debug)]
pub enum ErrorEscritura {
    NoExiste,
    Duplicado,
    Ubicacion,
    Almacenamiento,
}

pub trait EscrituraClientes {
    fn guardar(
        &mut self,
        empresa: u64,
        usuario: u64,
        id: Option<u64>,
        datos: DatosCliente,
    ) -> Result<(), ErrorEscritura>;
    fn eliminar(&mut self, empresa: u64, id: u64) -> Result<(), ErrorEscritura>;
}
