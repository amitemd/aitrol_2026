pub struct Turno {
    pub id: u64,
    pub inicio: String,
    pub fin: String,
    pub paciente: String,
    pub profesional: String,
    pub tipo: String,
    pub estado: String,
    pub especialidad: String,
    pub seguro: String,
    pub revision: u64,
    pub id_profesional: u64,
    pub consultorio: Option<String>,
}

pub struct IdentidadClinica {
    pub identificacion: Option<String>,
    pub nacimiento: Option<String>,
    pub meses_edad: Option<u32>,
    pub dias_edad: Option<u32>,
    pub telefono: Option<String>,
    pub celular: Option<String>,
    pub correo: Option<String>,
    pub direccion: Option<String>,
    pub ciudad: Option<String>,
    pub urbanizacion: Option<String>,
    pub etapa: Option<String>,
    pub manzana: Option<String>,
    pub villa: Option<String>,
    pub referencia: Option<String>,
    pub cortesia: bool,
}

pub struct RegistroClinico {
    pub id: u64,
    pub turno: u64,
    pub tipo: String,
    pub fecha: String,
    pub autor: String,
    pub autor_id: u64,
    pub contenido: Option<String>,
    pub adjunto: bool,
    pub resultado: Option<u64>,
    pub contenido_resultado: Option<String>,
    pub adjunto_resultado: bool,
    pub procedimiento: Option<String>,
}

pub struct SeccionClinica {
    pub clave: &'static str,
    pub nombre: &'static str,
    pub icono: &'static str,
    pub tipos: &'static [&'static str],
}

pub const SECCIONES_CLINICAS: &[SeccionClinica] = &[
    SeccionClinica { clave: "triaje", nombre: "Triaje", icono: "activity", tipos: &["triaje"] },
    SeccionClinica { clave: "consulta", nombre: "Consultas y evoluciones", icono: "activity", tipos: &["consulta", "evolucion"] },
    SeccionClinica { clave: "recetas", nombre: "Medicamentos", icono: "capsule", tipos: &["receta"] },
    SeccionClinica { clave: "ordenes", nombre: "Órdenes e interconsultas", icono: "clipboard2-plus", tipos: &["orden_lab", "orden_imagen", "orden_proc", "interconsulta"] },
    SeccionClinica { clave: "laboratorio", nombre: "Laboratorio", icono: "droplet", tipos: &["orden_lab", "resultado_lab"] },
    SeccionClinica { clave: "imagenes", nombre: "Imágenes y estudios", icono: "image", tipos: &["resultado_imagen"] },
    SeccionClinica { clave: "procedimientos", nombre: "Procedimientos", icono: "activity", tipos: &["procedimiento", "evolucion_proc"] },
    SeccionClinica { clave: "biopsias", nombre: "Biopsias", icono: "shield-plus", tipos: &["orden_biopsia", "biopsia"] },
    SeccionClinica { clave: "banco-imagenes", nombre: "Banco de imágenes", icono: "image", tipos: &["imagen_clinica"] },
    SeccionClinica { clave: "estudios", nombre: "Armar y visualizar estudios", icono: "file-earmark-text", tipos: &["estudio"] },
    SeccionClinica { clave: "externos", nombre: "Resultados externos", icono: "file-earmark-text", tipos: &["resultado_externo"] },
    SeccionClinica { clave: "documentos", nombre: "Epicrisis y protocolos", icono: "file-earmark-text", tipos: &["epicrisis", "protocolo"] },
    SeccionClinica { clave: "antecedentes", nombre: "Antecedentes y alergias", icono: "shield-plus", tipos: &["alergias", "antecedentes", "datos_clinicos"] },
    SeccionClinica { clave: "cobertura", nombre: "Cobertura y respaldo", icono: "file-earmark-text", tipos: &["cobertura", "respaldo_cobertura"] },
];

#[derive(Clone, Copy)]
pub enum PanelFicha {
    Resumen,
    Historia,
    Bitacora,
    Proximos,
    Seccion(&'static SeccionClinica),
}

impl PanelFicha {
    pub fn desde(clave: &str) -> Option<Self> {
        match clave {
            "resumen" => Some(Self::Resumen),
            "historia" => Some(Self::Historia),
            "bitacora" => Some(Self::Bitacora),
            "proximos" => Some(Self::Proximos),
            _ => SECCIONES_CLINICAS.iter().find(|seccion| seccion.clave == clave).map(Self::Seccion),
        }
    }

    pub fn clave(&self) -> &'static str {
        match self {
            Self::Resumen => "resumen",
            Self::Historia => "historia",
            Self::Bitacora => "bitacora",
            Self::Proximos => "proximos",
            Self::Seccion(seccion) => seccion.clave,
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Resumen => "Resumen de la atención",
            Self::Historia => "Historia clínica del paciente",
            Self::Bitacora => "Bitácora del turno",
            Self::Proximos => "Próximos turnos",
            Self::Seccion(seccion) => seccion.nombre,
        }
    }
}

pub enum ContenidoFicha {
    Registros(Vec<RegistroClinico>),
    Bitacora(Vec<(String, String, String)>),
    Proximos(Vec<Turno>),
}

pub struct PanelClinico {
    pub panel: PanelFicha,
    pub contenido: ContenidoFicha,
    pub pagina: u32,
}

pub struct Horario {
    pub profesional: u64,
    pub inicio: String,
    pub minutos: u16,
    pub consultorio: Option<String>,
}

pub(super) struct ControlTurno {
    pub tipo_documento: u8,
    pub documento: String,
    pub nombres: String,
    pub apellidos: String,
    pub profesional: u64,
}

pub struct RecursoClinico {
    pub id: u64,
    pub nombre: String,
    pub detalle: String,
    pub revision: u64,
}

pub const DIAS_SEMANA: &[&str] = &[
    "Lunes",
    "Martes",
    "Miércoles",
    "Jueves",
    "Viernes",
    "Sábado",
    "Domingo",
];

pub struct Reserva {
    pub tipo_documento: u8,
    pub documento: String,
    pub nombres: Option<String>,
    pub apellidos: Option<String>,
    pub profesional: u64,
    pub inicio: String,
    pub minutos: u16,
    pub tipo: String,
    pub consultorio: Option<String>,
    pub especialidad: Option<String>,
    pub seguro: Option<String>,
    pub filiacion: Vec<(&'static str, Option<String>)>,
    pub editar_persona: bool,
    pub cortesia: bool,
    pub clave_reserva: Option<String>,
}

pub enum RechazoTurno {
    NoEncontrado,
    PersonaSinNombre,
    CatalogoInvalido,
    Cruce,
    TransicionInvalida,
    RevisionObsoleta,
    ReservaReutilizada,
    NacimientoFuturo,
    ProfesionalNoAutorizado,
    RegistroClinicoIncompleto,
}

pub fn pasos_recepcion(estado: &str) -> &'static [(&'static str, &'static str)] {
    match estado {
        "agendado" => &[
            ("confirmado", "Confirmar turno"),
            ("espera", "Registrar llegada"),
            ("cancelado", "Cancelar turno"),
            ("ausente", "Marcar inasistencia"),
        ],
        "confirmado" => &[
            ("espera", "Registrar llegada"),
            ("cancelado", "Cancelar turno"),
            ("ausente", "Marcar inasistencia"),
        ],
        "espera" => &[("cancelado", "Cancelar turno")],
        _ => &[],
    }
}

pub const TIPOS: &[(&str, &str)] = &[("consulta", "Consulta"), ("procedimiento", "Procedimiento")];
pub const ESTADOS: &[(&str, &str)] = &[
    ("agendado", "Agendado"),
    ("confirmado", "Confirmado"),
    ("espera", "En espera"),
    ("atencion", "En atención"),
    ("atendido", "Atendido"),
    ("cancelado", "Cancelado"),
    ("ausente", "No asistió"),
];
pub const RECURSOS: &[(&str, &str, &str, bool)] = &[
    ("horarios", "Horario laborable", "clock", true),
    ("favoritos", "Exámenes favoritos", "clipboard2-plus", true),
    ("medicinas", "Medicinas", "capsule", false),
    (
        "plantillas",
        "Plantillas de procedimientos",
        "file-earmark-text",
        false,
    ),
];

#[derive(Clone, Default)]
pub struct FiltrosAgenda {
    pub desde: String,
    pub hasta: String,
    pub tipo: Option<String>,
    pub estado: Option<String>,
    pub profesional: Option<u64>,
    pub especialidad: Option<String>,
    pub seguro: Option<String>,
    pub identificacion: Option<String>,
    pub paciente: Option<String>,
    pub nombres: Option<String>,
    pub apellidos: Option<String>,
}

pub struct Estancia {
    pub id: u64,
    pub paciente: String,
    pub ingreso: String,
    pub cama: Option<String>,
    pub filiacion: u8,
}

#[derive(Clone, Copy)]
pub enum Unidad {
    Emergencia,
    Hospitalizacion,
    Uci,
    Ucin,
    Cirugia,
}

impl Unidad {
    pub fn desde(clave: &str) -> Option<Self> {
        match clave {
            "emergencia" => Some(Self::Emergencia),
            "hospitalizacion" => Some(Self::Hospitalizacion),
            "uci" => Some(Self::Uci),
            "ucin" => Some(Self::Ucin),
            "cirugia" => Some(Self::Cirugia),
            _ => None,
        }
    }

    pub fn clave(self) -> &'static str {
        match self {
            Self::Emergencia => "emergencia",
            Self::Hospitalizacion => "hospitalizacion",
            Self::Uci => "uci",
            Self::Ucin => "ucin",
            Self::Cirugia => "cirugia",
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Emergencia => "Emergencia",
            Self::Hospitalizacion => "Hospitalización",
            Self::Uci => "UCI",
            Self::Ucin => "UCIN",
            Self::Cirugia => "Cirugía",
        }
    }
}

pub struct Agenda {
    pub filtros: FiltrosAgenda,
    pub turnos: Vec<Turno>,
    pub conteos: Vec<(String, u64)>,
    pub pendientes: Option<u64>,
    pub profesional_elegido: Option<String>,
    pub dia_semana: usize,
}

pub enum VistaAgenda {
    Dia,
    Semana,
    Laboratorio,
    Busqueda(FiltrosAgenda),
}

impl VistaAgenda {
    pub fn consulta_paginacion(&self) -> &'static str {
        match self {
            Self::Dia => "/ambulatorio?",
            Self::Semana => "/ambulatorio?vista=semana&amp;",
            Self::Laboratorio => "/ambulatorio?vista=laboratorio&amp;",
            Self::Busqueda(_) => "/ambulatorio?vista=busqueda&amp;",
        }
    }
}

pub trait Repositorio {
    type Error;

    fn agenda(
        &mut self,
        empresa: u64,
        hoy: &str,
        vista: VistaAgenda,
        ficha: bool,
        pagina: u32,
    ) -> Result<Agenda, Self::Error>;

    fn indicadores(&mut self, empresa: u64) -> Result<Vec<(String, u64)>, Self::Error>;

    fn censo(
        &mut self,
        empresa: u64,
        unidad: Unidad,
        filtro: &super::listado::Filtros<'_>,
        egresadas: bool,
        pagina: u32,
    ) -> Result<Vec<Estancia>, Self::Error>;
}
