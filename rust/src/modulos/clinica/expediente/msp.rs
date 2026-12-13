//! Índice del Anexo 1 del Acuerdo 00115-2021, con ediciones posteriores documentadas.
pub(super) const ANEXO: &str =
    "https://enlace.17d07.mspz9.gob.ec/biblioteca/estad/AC-00115-2021%20ENE%2010.pdf";
const MAMA: &str = "https://esacc.corteconstitucional.gob.ec/storage/api/v1/10_DWL_FL/eyJjYXJwZXRhIjoicm8iLCJ1dWlkIjoiNGQzODU2ZWUtOTMzNy00OGRiLTg3MjMtZjExMzRiMDgxYjYxLnBkZiJ9#page=22";
const COMPRA: &str = "https://www.compraspublicas.gob.ec/ProcesoContratacion/compras/NCO/NCORegistroDetalle.cpe?id=faqxbD13Z9pkBlz2xECJYdUp03qsCGSzNUZommzmAwg%2C&op=0";
const COMPRA_RECIENTE: &str = "https://www.compraspublicas.gob.ec/ProcesoContratacion/compras/NCO/NCORegistroDetalle.cpe?id=w1Z0lw6iGVem895Nw3EgFHkr8vktgMPSORiM57F8lt4%2C&op=0";
const COMPRA_LAB: &str = "https://www.compraspublicas.gob.ec/ProcesoContratacion/compras/NCO/NCORegistroDetalle.cpe?id=kJQ5dPnBwEgVhgzA0Ydl8FUiKkLDmdSZ1qEUenKxkvU%2C&op=0";

pub(super) struct Ficha {
    pub(super) renglon: u8,
    pub(super) codigo: &'static str,
    pub(super) titulo: &'static str,
    pub(super) grupo: &'static str,
    pub(super) registros: Option<&'static str>,
    pub(super) edicion: Option<(&'static str, &'static str, &'static str)>,
    pub(super) modelo: Option<(&'static str, &'static str)>,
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
    .registros("003"),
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
    ),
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
        .registros("balance")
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
    ).modelo("024/2016 · Anexo del manual MSP de 2024",
        "https://www.salud.gob.ec/wp-content/uploads/2024/09/Manual-de-apoyos-y-ajustes-razonables-en-la-aplicacion-del-CI-en-PCD-31-7-24-1.pdf#page=39"),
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
    ),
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
    ),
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
    .registros("uci-adulto"),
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
