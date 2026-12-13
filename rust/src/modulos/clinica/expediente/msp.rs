//! Índice del Anexo 1 del Acuerdo 00115-2021 y del catálogo documental de Aitrol.
pub(super) const ANEXO: &str =
    "https://enlace.17d07.mspz9.gob.ec/biblioteca/estad/AC-00115-2021%20ENE%2010.pdf";
pub(super) const FE_DE_ERRATAS: &str =
    "https://www.registroficial.gob.ec/cuarto-suplemento-al-registro-oficial-no-454-3/";
pub(super) const REPOSITORIO_MODELOS: &str = "https://www.htmc.gob.ec/FORMULARIOS/";
const MAMA: &str = "https://esacc.corteconstitucional.gob.ec/storage/api/v1/10_DWL_FL/eyJjYXJwZXRhIjoicm8iLCJ1dWlkIjoiNGQzODU2ZWUtOTMzNy00OGRiLTg3MjMtZjExMzRiMDgxYjYxLnBkZiJ9#page=22";
const COMPRA: &str = "https://www.compraspublicas.gob.ec/ProcesoContratacion/compras/NCO/NCORegistroDetalle.cpe?id=faqxbD13Z9pkBlz2xECJYdUp03qsCGSzNUZommzmAwg%2C&op=0";
const COMPRA_RECIENTE: &str = "https://www.compraspublicas.gob.ec/ProcesoContratacion/compras/NCO/NCORegistroDetalle.cpe?id=w1Z0lw6iGVem895Nw3EgFHkr8vktgMPSORiM57F8lt4%2C&op=0";
const COMPRA_LAB: &str = "https://www.compraspublicas.gob.ec/ProcesoContratacion/compras/NCO/NCORegistroDetalle.cpe?id=kJQ5dPnBwEgVhgzA0Ydl8FUiKkLDmdSZ1qEUenKxkvU%2C&op=0";
const COMPRA_ANAMNESIS: &str = "https://www.compraspublicas.gob.ec/ProcesoContratacion/compras/NCO/NCORegistroDetalle.cpe?id=obYlnyMzMhj2PcYlVhg0ZdqeSh0JfkRVUP7tzBN_Bkk";

pub(super) struct Ficha {
    pub(super) renglon: u8,
    pub(super) codigo: &'static str,
    pub(super) titulo: &'static str,
    pub(super) grupo: &'static str,
    pub(super) registros: Option<&'static str>,
    pub(super) edicion: Option<(&'static str, &'static str, &'static str)>,
    pub(super) modelo: Option<(&'static str, &'static str)>,
    pub(super) alias: &'static str,
}

impl Ficha {
    const fn nueva(
        renglon: u8,
        codigo: &'static str,
        titulo: &'static str,
        grupo: &'static str,
    ) -> Self {
        Self {
            renglon,
            codigo,
            titulo,
            grupo,
            registros: None,
            edicion: None,
            modelo: None,
            alias: "",
        }
    }

    const fn registros(mut self, ruta: &'static str) -> Self {
        self.registros = Some(ruta);
        self
    }

    const fn modelo(mut self, edicion: &'static str, url: &'static str) -> Self {
        self.modelo = Some((edicion, url));
        self
    }

    const fn alias(mut self, alias: &'static str) -> Self {
        self.alias = alias;
        self
    }

    const fn edicion(
        mut self,
        codigo: &'static str,
        titulo: &'static str,
        fuente: &'static str,
    ) -> Self {
        self.edicion = Some((codigo, titulo, fuente));
        self
    }

    pub(super) fn pagina(&self) -> u8 {
        match self.renglon {
            1..=14 => 17,
            15..=27 => 18,
            28..=42 => 19,
            _ => 20,
        }
    }

    pub(super) fn nombre(&self) -> &'static str {
        self.edicion.map_or(self.titulo, |(_, titulo, _)| titulo)
    }

    pub(super) fn modelo_disponible(&self) -> Option<(&'static str, String)> {
        if let Some((edicion, url)) = self.modelo {
            return Some((edicion, url.into()));
        }
        let archivo = MODELOS_IESS
            .iter()
            .find_map(|(entrada, archivo)| (*entrada == self.renglon).then_some(*archivo))?;
        let edicion = if archivo.contains("2021") {
            "Plantilla 2021 · Hospital del IESS"
        } else if archivo.contains("2019") {
            "Plantilla 2019 · Hospital del IESS"
        } else if self.renglon == 3 {
            "Plantilla 2008 · Hospital del IESS"
        } else {
            "Plantilla de referencia · Hospital del IESS"
        };
        Some((edicion, format!("{REPOSITORIO_MODELOS}{archivo}")))
    }
}

pub(super) fn catalogo() -> impl Iterator<Item = &'static Ficha> {
    FICHAS.iter().chain(COMPLEMENTARIOS)
}

pub(super) struct Modelo {
    pub(super) codigo: &'static str,
    pub(super) contenido: &'static [u8],
    pub(super) borja: bool,
}

pub(super) fn modelo_pdf(renglon: u8) -> Option<Modelo> {
    macro_rules! modelos {
        ($($($id:literal)|+ => $archivo:literal, $borja:literal,)+) => {
            match renglon {
                $($($id)|+ => Some(Modelo {
                    codigo: $archivo,
                    contenido: include_bytes!(concat!("modelos/", $archivo, ".pdf")),
                    borja: $borja,
                }),)+
                _ => None,
            }
        };
    }
    modelos!(
        1 => "001", true,
        2 => "002", true,
        3 => "003", true,
        4 => "005", true,
        5 => "006", true,
        6 => "007", true,
        7 => "008", true,
        8 => "010A", true,
        9 => "010B", true,
        10 => "012A", true,
        11 => "012B", true,
        12 => "013A", true,
        13 => "013B", true,
        14 => "016", true,
        15 => "018", true,
        16 => "017", true,
        17 => "018A", true,
        18 => "019", true,
        19 => "020", true,
        20 => "022", true,
        21 => "120", true,
        22 => "024", true,
        23 => "028A", true,
        24 => "028A1", true,
        25 => "028A2", true,
        26 => "028A3", true,
        27 => "028A4", true,
        28 => "028B", true,
        29 => "028C", true,
        30 => "028D", true,
        31 => "033", true,
        32 => "038", true,
        33 => "051", true,
        34 => "051A", true,
        35 => "053", true,
        36 => "056", true,
        37 => "056A", true,
        38 => "056B", true,
        39 => "057", true,
        40 => "057A", true,
        42 => "116", true,
        43 => "117", true,
        44 => "118", true,
        45 => "122", true,
        46 => "119", true,
        47 => "114", true,
        48 => "115", true,
        49 => "113", true,
        50 => "121", true,
        52 => "052", false,
        53 => "058", false,
        54 => "058A", false,
        55 => "ANEXO-1", true,
        56 => "ANEXO-2", true,
        57 => "007B", true,
        58 => "011", true,
        59 => "054", true,
        60 => "055", true,
        61 => "021", true,
        62 => "028", true,
        41 | 51 | 63 => "DNCSS-MSP-003", true,
        64 => "HFBC-CQX-001", true,
        65 => "TISS-28", true,
        66 => "078", true,
        67 => "123", false,
        68 => "FEMO-CERTIFICADO", false,
        69 => "FEMO-AUTORIZACION", false,
        70 => "FEMO-CONFIDENCIALIDAD", false,
        71 => "016A", false,
        72 => "016B", false,
        73 => "016C", false,
        74 => "SCORE-MAMA", false,
        75 => "CLAVES-OBSTETRICAS", false,
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_catalogo_usa_un_solo_pdf_por_codigo() {
        let mut unicos = std::collections::HashMap::new();
        for ficha in catalogo() {
            let modelo = modelo_pdf(ficha.renglon).expect("ficha con PDF");
            assert!(modelo.contenido.starts_with(b"%PDF-"));
            if let Some(anterior) = unicos.insert(modelo.codigo, modelo.contenido) {
                assert!(std::ptr::eq(anterior, modelo.contenido));
            }
        }
        assert_eq!(unicos.len(), 73);
    }
}

pub(super) const FICHAS: &[Ficha] = &[
    Ficha::nueva(
        1,
        "001",
        "Admisión, alta y egreso",
        "Admisión y hospitalización",
    )
    .registros("001")
    .edicion("001", "Admisión, alta y egreso", COMPRA_RECIENTE),
    Ficha::nueva(
        2,
        "002",
        "Consulta externa: anamnesis y examen físico",
        "Consulta externa",
    ),
    Ficha::nueva(
        3,
        "003",
        "Anamnesis y examen físico de hospitalización",
        "Admisión y hospitalización",
    )
    .registros("003")
    .edicion("003", "Anamnesis y examen físico de hospitalización", COMPRA_ANAMNESIS),
    Ficha::nueva(
        4,
        "005",
        "Evolución y prescripciones",
        "Admisión y hospitalización",
    )
    .registros("005")
    .edicion("005", "Evolución y prescripciones", MAMA),
    Ficha::nueva(5, "006", "Epicrisis", "Admisión y hospitalización")
        .registros("006")
        .edicion("006", "Epicrisis", MAMA),
    Ficha::nueva(
        6,
        "007",
        "Interconsulta: solicitud e informe",
        "Admisión y hospitalización",
    )
    .registros("007")
    .edicion("007", "Interconsulta: solicitud e informe", COMPRA_RECIENTE),
    Ficha::nueva(7, "008", "Emergencia", "Urgencias y transporte")
        .registros("008")
        .edicion("008", "Emergencia", MAMA),
    Ficha::nueva(
        8,
        "010A",
        "Laboratorio clínico: solicitud",
        "Apoyo diagnóstico",
    )
    .registros("010a")
    .edicion("010A", "Laboratorio clínico: solicitud", COMPRA_LAB),
    Ficha::nueva(
        9,
        "010B",
        "Laboratorio clínico: informe",
        "Apoyo diagnóstico",
    )
    .registros("010b"),
    Ficha::nueva(10, "012A–B", "Imagenología: solicitud", "Apoyo diagnóstico")
        .registros("012a")
        .edicion("012A", "Imagenología: solicitud", COMPRA),
    Ficha::nueva(11, "012B", "Imagenología: informe", "Apoyo diagnóstico")
        .registros("012b")
        .edicion("012B", "Imagenología: informe", COMPRA),
    Ficha::nueva(
        12,
        "013A",
        "Anatomía patológica: solicitud",
        "Apoyo diagnóstico",
    ),
    Ficha::nueva(
        13,
        "013B",
        "Anatomía patológica: informe",
        "Apoyo diagnóstico",
    ).edicion("013B", "Anatomía patológica: informe", COMPRA),
    Ficha::nueva(
        14,
        "016",
        "Atención inmediata al recién nacido",
        "Neonatología y pediatría",
    )
    .edicion("016", "Atención inmediata al recién nacido", COMPRA),
    Ficha::nueva(15, "017", "Preanestésico", "Cirugía y anestesia")
        .registros("018")
        .edicion("018", "Valoración preanestésica", COMPRA),
    Ficha::nueva(16, "018", "Protocolo quirúrgico", "Cirugía y anestesia")
        .registros("017-protocolo")
        .edicion("017", "Protocolo quirúrgico", COMPRA),
    Ficha::nueva(
        17,
        "018A",
        "Registro transanestésico",
        "Cirugía y anestesia",
    )
    .edicion("018A", "Registro transanestésico", COMPRA),
    Ficha::nueva(18, "019", "Registro posanestésico", "Cirugía y anestesia").edicion(
        "019",
        "Registro posanestésico",
        COMPRA,
    ),
    Ficha::nueva(19, "020", "Constantes vitales", "Enfermería")
        .registros("020")
        .edicion("020", "Constantes vitales y balance hídrico", COMPRA),
    Ficha::nueva(20, "022", "Administración de medicamentos", "Enfermería")
        .registros("022")
        .edicion("022", "Administración de medicamentos", COMPRA_RECIENTE),
    Ficha::nueva(21, "120", "Intervenciones de enfermería", "Enfermería").registros("120"),
    Ficha::nueva(
        22,
        "024",
        "Consentimiento informado",
        "Certificados y consentimiento",
    ).modelo("024/2016 · Modelo del Acuerdo Ministerial 5316",
        "https://www.hgdc.gob.ec/wp-content/uploads/2025/11/acuerdo-ministerial-5316-modelo-aplicacion-del-consentimiento-informado.pdf#page=63"),
    Ficha::nueva(
        23,
        "028A",
        "Atención de menores de 2 meses",
        "Neonatología y pediatría",
    )
    .edicion("028A", "Atención de menores de 2 meses", COMPRA),
    Ficha::nueva(
        24,
        "028A1",
        "Crecimiento de niñas menores de 5 años",
        "Neonatología y pediatría",
    ),
    Ficha::nueva(
        25,
        "028A2",
        "Crecimiento de niños menores de 5 años",
        "Neonatología y pediatría",
    ),
    Ficha::nueva(
        26,
        "028A3",
        "Crecimiento de niñas de 5 a 9 años",
        "Neonatología y pediatría",
    ),
    Ficha::nueva(
        27,
        "028A4",
        "Crecimiento de niños de 5 a 9 años",
        "Neonatología y pediatría",
    ),
    Ficha::nueva(
        28,
        "028B",
        "Atención de menores de 2 meses y AIEPI",
        "Neonatología y pediatría",
    )
    .edicion(
        "028B",
        "Atención de niñas y niños de 2 meses a 5 años",
        COMPRA,
    ),
    Ficha::nueva(
        29,
        "",
        "Atención de niñas y niños de 2 meses a 9 años",
        "Neonatología y pediatría",
    ).edicion("028C", "Atención de niñas y niños de 5 a 9 años",
        "https://www.htmc.gob.ec/FORMULARIOS/sns-msp_hcu-form.028c_-_2021atenci_n_ni_o_ni_a_5_a_9_a_os.xlsx"),
    Ficha::nueva(
        30,
        "028D",
        "Atención de niñas y niños de 2 meses a 9 años y AIEPI",
        "Neonatología y pediatría",
    ),
    Ficha::nueva(31, "033", "Odontología", "Especialidades").registros("033"),
    Ficha::nueva(32, "038", "Evolución de trabajo social", "Especialidades"),
    Ficha::nueva(
        33,
        "051",
        "Historia clínica materno-perinatal",
        "Obstetricia",
    )
    .edicion("051", "Historia clínica materno-perinatal", MAMA),
    Ficha::nueva(
        34,
        "",
        "Curvas de ganancia de peso de la gestante",
        "Obstetricia",
    ).alias("051A"),
    Ficha::nueva(
        35,
        "053",
        "Referencia, derivación, contrarreferencia y referencia inversa",
        "Urgencias y transporte",
    )
    .edicion(
        "053",
        "Referencia, derivación, contrarreferencia y referencia inversa",
        MAMA,
    ),
    Ficha::nueva(
        36,
        "056",
        "Atención de adolescentes",
        "Neonatología y pediatría",
    ),
    Ficha::nueva(
        37,
        "056A",
        "Atención de adolescentes mujeres: crecimiento y Tanner",
        "Neonatología y pediatría",
    ),
    Ficha::nueva(
        38,
        "056B",
        "Atención de adolescentes varones: crecimiento y Tanner",
        "Neonatología y pediatría",
    ),
    Ficha::nueva(39, "057", "Atención del adulto mayor", "Especialidades"),
    Ficha::nueva(40, "057A", "Escalas geriátricas", "Especialidades"),
    Ficha::nueva(
        41,
        "060",
        "Lista de verificación de cirugía segura",
        "Cirugía y anestesia",
    )
    .edicion(
        "060",
        "Lista de verificación de cirugía segura",
        COMPRA_RECIENTE,
    ),
    Ficha::nueva(
        42,
        "116",
        "Certificado de discapacidades",
        "Certificados y consentimiento",
    ),
    Ficha::nueva(
        43,
        "117",
        "Certificado médico",
        "Certificados y consentimiento",
    ),
    Ficha::nueva(44, "118", "Solicitud de sangre", "Banco de sangre")
        .registros("118")
        .edicion("118", "Solicitud de sangre", COMPRA),
    Ficha::nueva(45, "122", "Transfusión sanguínea", "Banco de sangre"),
    Ficha::nueva(46, "119", "Transporte secundario", "Urgencias y transporte").edicion(
        "119",
        "Transporte secundario",
        COMPRA_LAB,
    ),
    Ficha::nueva(
        47,
        "114",
        "Cuidados intensivos neonatales",
        "Cuidados intensivos",
    )
    .registros("114"),
    Ficha::nueva(
        48,
        "115",
        "Cuidados intensivos pediátricos",
        "Cuidados intensivos",
    ),
    Ficha::nueva(
        49,
        "116",
        "Cuidados intensivos de adultos",
        "Cuidados intensivos",
    )
    .registros("uci-adulto")
    .edicion("113", "Cuidados intensivos de adultos",
        "https://www.htmc.gob.ec/FORMULARIOS/sns-msp_hcu-form.113_-_2021_bitacora_uci_adulto_2021.xlsx"),
    Ficha::nueva(50, "121", "Psicología clínica", "Especialidades"),
    Ficha::nueva(
        51,
        "060",
        "Lista de verificación de cirugía segura",
        "Cirugía y anestesia",
    )
    .edicion(
        "060",
        "Lista de verificación de cirugía segura",
        COMPRA_RECIENTE,
    ),
];

const COMPLEMENTARIOS: &[Ficha] = &[
    Ficha::nueva(52, "052", "Planificación familiar", "Obstetricia"),
    Ficha::nueva(53, "058", "Cuidados paliativos", "Especialidades"),
    Ficha::nueva(54, "058A", "Escalas para cuidados paliativos", "Especialidades"),
    Ficha::nueva(55, "Anexo 1", "Ficha familiar", "Atención familiar"),
    Ficha::nueva(56, "Anexo 2", "Atención prehospitalaria", "Urgencias y transporte"),
    Ficha::nueva(57, "007B", "Interconsulta: informe", "Admisión y hospitalización")
        .registros("007b"),
    Ficha::nueva(58, "011", "Hoja para incorporar resultados de exámenes", "Apoyo diagnóstico"),
    Ficha::nueva(59, "054", "Concentrado de laboratorio", "Apoyo diagnóstico"),
    Ficha::nueva(60, "055", "Concentrado de exámenes especiales", "Apoyo diagnóstico"),
    Ficha::nueva(61, "021", "Notas de enfermería", "Enfermería"),
    Ficha::nueva(62, "028", "Test de Denver II", "Neonatología y pediatría")
        .modelo("Anexo de la guía del MSP",
            "https://www.salud.gob.ec/wp-content/uploads/2014/05/GPC_Trastornos_del_espectro_autista_en_ninos_y_adolescentes.pdf#page=57"),
    Ficha::nueva(63, "DNCSS-MSP-003", "Lista de verificación de cirugía segura", "Cirugía y anestesia").alias("LVCS 2016"),
    Ficha::nueva(64, "HFBC-CQX-001", "Descargo de medicamentos y dispositivos médicos", "Cirugía y anestesia").alias("HDMDM 2025"),
    Ficha::nueva(65, "TISS-28", "Registro de intervenciones terapéuticas", "Cuidados intensivos"),
    Ficha::nueva(66, "078", "Historia clínica ocupacional", "Salud ocupacional").alias("Histórico 2019"),
    Ficha::nueva(67, "123", "Formulario de evaluación médica ocupacional (FEMO)", "Salud ocupacional")
        .modelo("123/2025 · Acuerdo 00025-2025",
            "https://www.salud.gob.ec/wp-content/uploads/2026/01/Formulario_evaluaciones_ocupacionales.xls"),
    Ficha::nueva(68, "FEMO", "Certificado de evaluación médica ocupacional", "Salud ocupacional")
        .modelo("Acuerdo 00025-2025",
            "https://www.salud.gob.ec/wp-content/uploads/2026/01/Certificado-de-Evaluacion-Medica-Ocupacional.xlsx"),
    Ficha::nueva(69, "FEMO", "Autorización para uso de datos y evaluación médica", "Salud ocupacional")
        .modelo("Acuerdo 00025-2025",
            "https://www.salud.gob.ec/wp-content/uploads/2026/01/Autorizacion_uso_de_datos_y_evaluacion_medica.pdf"),
    Ficha::nueva(70, "FEMO", "Acuerdo de confidencialidad ocupacional", "Salud ocupacional")
        .modelo("Acuerdo 00025-2025",
            "https://www.salud.gob.ec/wp-content/uploads/2026/01/Acuerdo_confidencialidad_ocupacional.pdf"),
    Ficha::nueva(71, "016A", "Valoraciones neonatales", "Neonatología y pediatría"),
    Ficha::nueva(72, "016B", "Curvas de Fenton para niños", "Neonatología y pediatría"),
    Ficha::nueva(73, "016C", "Curvas de Fenton para niñas", "Neonatología y pediatría"),
    Ficha::nueva(74, "Score MAMÁ", "Control de signos vitales y valoración del Score MAMÁ", "Obstetricia")
        .alias("Anexo 2")
        .modelo("Protocolo Score MAMÁ 2025 · Anexo 2",
            "https://esacc.corteconstitucional.gob.ec/storage/api/v1/10_DWL_FL/eyJjYXJwZXRhIjoicm8iLCJ1dWlkIjoiNGQzODU2ZWUtOTMzNy00OGRiLTg3MjMtZjExMzRiMDgxYjYxLnBkZiJ9#page=68"),
    Ficha::nueva(75, "Claves obstétricas", "Lista de verificación en la activación y manejo de las claves obstétricas", "Obstetricia")
        .alias("Anexo 22")
        .modelo("Protocolo Score MAMÁ 2025 · Anexo 22",
            "https://esacc.corteconstitucional.gob.ec/storage/api/v1/10_DWL_FL/eyJjYXJwZXRhIjoicm8iLCJ1dWlkIjoiNGQzODU2ZWUtOTMzNy00OGRiLTg3MjMtZjExMzRiMDgxYjYxLnBkZiJ9#page=123"),
];

const MODELOS_IESS: &[(u8, &str)] = &[
    (1, "sns-msp__hcu-form.001_-_2019_admisi_n.xlsx"),
    (
        2,
        "sns-msp__hcu-form.002_-_2021_consulta_externa__anamnesis-ex_fisico_-prescripciones_.xlsx",
    ),
    (3, "form.003anamnesis-examenfisico.xls"),
    (
        4,
        "sns-msp__hcu-form.005_-_2021_evoluci_n_y_prescripciones.xlsx",
    ),
    (5, "sns-msp_hcu-form.006_-_2021_epicrisis.xlsx"),
    (
        6,
        "sns-msp_hcu-form.007_-_2021_interconsulta_-_informe.xlsx",
    ),
    (7, "sns-msp_hcu-form.008_-_2021_emergencia.xlsm"),
    (
        8,
        "sns-msp_hcu-form.010a_2021_laboratorio_clinico_solicitud.xlsx",
    ),
    (
        9,
        "sns-msp_hcu-form.010a_-_2021_laboratorio_clinico_informe.xlsx",
    ),
    (11, "sns-msp_hcu-form.012b_-_2021_imagenologia_informe.xlsx"),
    (
        14,
        "sns-msp_hcu-form.016_-_2021_atenci_n_al_reci_n_nacido.xlsx",
    ),
    (15, "sns-msp_hcu-form.018_-_2021_preanestesico.xlsx"),
    (16, "sns-msp_hcu-form._017_-_2021_protocolo_operatorio.xlsx"),
    (17, "sns-msp_hcu-form.018a_-_2021_transanest_sico.xlsm"),
    (
        18,
        "sns-msp_hcu-form.019_-_2021_cuidados_postanestesicos.xlsm",
    ),
    (
        19,
        "sns-msp_hcu-form.020_-_2021_constantes_vitales_-_balance_h_drico.xlsm",
    ),
    (20, "022_administraci_n_de_medicamentos_2021.xls"),
    (
        21,
        "sns-msp_hcu-form.120_2021_intervenciones_de_enfermeria.xlsm",
    ),
    (
        28,
        "sns-msp_hcu-form.028b_-_2021_atenci_n_2_meses_a_5_a_os.xlsx",
    ),
    (
        29,
        "sns-msp_hcu-form.028c_-_2021atenci_n_ni_o_ni_a_5_a_9_a_os.xlsx",
    ),
    (31, "sns-msp__hcu-form.033_-_2021_odontologia.xlsx"),
    (32, "sns-msp__hcu-form.038_2021_trabajo_social.xlsx"),
    (
        35,
        "sns-msp_hcu-form.053_2021_referencia_-_contrareferencia.xlsx",
    ),
    (36, "sns-msp_hcu-form.056_2021_atenci_n_adolescentes.xlsm"),
    (37, "sns-msp_hcu-form.056a_2021_adolescente_mujer.pdf"),
    (38, "sns-msp_hcu-form.056b_2021_adolescente_hombre.pdf"),
    (
        39,
        "sns-msp_hcu-form.057_-_2021_atenci_n_al_adulto_mayor.xlsm",
    ),
    (
        42,
        "sns-msp_hcu-form.116_-_2021_certificado_discapacidad-_condici_n_discapacitante.xlsx",
    ),
    (43, "sns-msp_hcu-form.117_2021_certificado_medico.xlsx"),
    (44, "sns-msp_hcu-form.118_2021_solicitud_de_sangre.xlsx"),
    (45, "sns-msp_hcu-form.122_2021_transfusi_n_sangu_nea.xlsx"),
    (46, "sns-msp_hcu-form.119_-_2021_transferencia.xlsx"),
    (47, "sns-msp_hcu-form.114_-_2021_bitacora_uci_neonatal.xlsx"),
    (
        48,
        "sns-msp_hcu-form.115_-_2021_bitacora_uci_pediatrica.xlsx",
    ),
    (
        49,
        "sns-msp_hcu-form.113_-_2021_bitacora_uci_adulto_2021.xlsx",
    ),
    (50, "sns-msp_hcu-form.121_2021psicologia_clinica.xlsx"),
    (52, "sns-msp_hcu-form.052_2021_planificacion_familiar.xlsm"),
    (53, "sns-msp__hcu-form.058_-_2021_cuidados_paliativos.xlsx"),
    (
        54,
        "sns-msp__hcu-form.058a_2021_escalas_de_valoraci_n_cuidados_paliativos.xlsx",
    ),
    (55, "sns-msp_hcu-anexo1_-_2021_ficha_familiar.xlsx"),
    (
        56,
        "sns-msp_hcu-anexo2_-_2021_atenci_n_prehospitalaria.xlsx",
    ),
    (
        57,
        "sns-msp_hcu-form.007_-_2021_interconsulta_-_informe.xlsx",
    ),
    (
        71,
        "sns-msp_hcu-form.016_-_2021_atenci_n_al_reci_n_nacido.xlsx",
    ),
    (
        72,
        "sns-msp_hcu-form.016_-_2021_atenci_n_al_reci_n_nacido.xlsx",
    ),
    (
        73,
        "sns-msp_hcu-form.016_-_2021_atenci_n_al_reci_n_nacido.xlsx",
    ),
];
