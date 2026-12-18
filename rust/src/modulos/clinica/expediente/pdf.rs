use std::io::Write;

use crate::modulos::inventarios::guia_pdf::{literal, paginas_pdf, win_ansi};

#[derive(Default)]
pub(super) struct Contenido {
    bloques: Vec<Bloque>,
    prescripciones: bool,
}

#[derive(Default)]
struct Bloque {
    titulo: String,
    filas: Vec<(String, String)>,
    fecha: String,
    prescripcion: bool,
    areas_examen: Vec<&'static str>,
}

impl Contenido {
    pub(super) fn seccion(&mut self, titulo: impl Into<String>) {
        self.bloques.push(Bloque {
            titulo: titulo.into(),
            prescripcion: self.prescripciones,
            ..Bloque::default()
        });
    }

    pub(super) fn fila(&mut self, etiqueta: impl Into<String>, valor: impl Into<String>) {
        if self.bloques.is_empty() {
            self.seccion("Registro clínico");
        }
        self.bloques
            .last_mut()
            .unwrap()
            .filas
            .push((etiqueta.into(), valor.into()));
    }

    pub(super) fn registro(&mut self, titulo: &str, fecha: &str) {
        self.seccion(titulo);
        self.bloques.last_mut().unwrap().fecha = fecha.to_owned();
    }

    pub(super) fn examen_fisico(&mut self, areas: Vec<&'static str>, texto: &str, autor: &str, fecha: &str) {
        self.seccion("H. Examen físico");
        self.bloques.last_mut().unwrap().areas_examen = areas;
        self.fila("", format!("{autor} · {fecha}"));
        if !texto.is_empty() {
            self.fila("Hallazgos", texto);
        }
    }

    pub(super) fn prescripciones(&mut self) {
        self.prescripciones = true;
    }

    pub(super) fn notas_de_evolucion(&mut self) {
        self.prescripciones = false;
    }
}

#[derive(Default)]
pub(super) struct Paciente {
    pub empresa: String,
    pub identificacion: String,
    pub nombres: String,
    pub apellidos: String,
    pub nacimiento: String,
    pub sexo: String,
    pub estancia: Option<u64>,
}

pub(super) fn generar(
    codigo: &str,
    titulo: &str,
    paciente: &Paciente,
    contenido: &Contenido,
) -> Vec<u8> {
    let mut hoja = Hoja {
        paginas: Vec::new(),
        pagina: Vec::new(),
        y: 0.0,
        codigo,
        titulo,
        paciente,
    };
    hoja.pagina_nueva();
    match codigo {
        "005" => hoja.evolucion(contenido),
        "008" => hoja.emergencia(contenido),
        _ => {
            for (indice, bloque) in contenido.bloques.iter().enumerate() {
                if codigo == "003" && indice == 0 {
                    hoja.seccion("B. REGISTRO DE HOSPITALIZACIÓN");
                }
                hoja.seccion(&bloque.titulo);
                hoja.filas_bloque(bloque);
            }
            hoja.seccion("DATOS DEL PROFESIONAL RESPONSABLE");
            hoja.campos(&[("Firma", ""), ("Sello", "")], 29.0);
        }
    }
    hoja.cerrar_pagina();
    paginas_pdf((595, 842), hoja.paginas, true)
}

const IZQUIERDA: f32 = 21.0;
const ANCHO: f32 = 553.0;
const PIE: f32 = 43.0;
const FUENTE: f32 = 8.5;
const RENGLON: f32 = 11.0;
const COLUMNAS_005: &[&str] = &[
    "Fecha",
    "Hora",
    "1. Notas de evolución",
    "2. Prescripciones e indicaciones",
    "Administración / firma",
];

struct Hoja<'a> {
    paginas: Vec<Vec<u8>>,
    pagina: Vec<u8>,
    y: f32,
    codigo: &'a str,
    titulo: &'a str,
    paciente: &'a Paciente,
}

impl Hoja<'_> {
    fn cerrar_pagina(&mut self) {
        let folio = self.paginas.len() + 1;
        self.texto(
            IZQUIERDA,
            25.0,
            8.0,
            true,
            &format!("Aitrol · Expediente clínico · {}", self.codigo),
        );
        self.texto(510.0, 25.0, 8.0, true, &format!("Hoja {folio}"));
        self.paginas.push(std::mem::take(&mut self.pagina));
    }

    fn pagina_nueva(&mut self) {
        if !self.pagina.is_empty() {
            self.cerrar_pagina();
        }
        self.y = 822.0;
        let titulo = format!(
            "{} · {}",
            self.codigo.to_uppercase(),
            self.titulo.to_uppercase()
        );
        let lineas = envolver(&titulo, ANCHO - 14.0, 12.0);
        let alto = 10.0 + lineas.len() as f32 * 14.0;
        self.celda(IZQUIERDA, self.y, ANCHO, alto, &lineas, Estilo::Titulo);
        self.y -= alto + 7.0;
        self.seccion("A. DATOS DEL ESTABLECIMIENTO Y DEL PACIENTE");
        let estancia = self
            .paciente
            .estancia
            .map(|id| id.to_string())
            .unwrap_or_default();
        self.campos(
            &[
                ("Establecimiento de salud", &self.paciente.empresa),
                ("Identificación del paciente", &self.paciente.identificacion),
                ("Estancia Aitrol", &estancia),
            ],
            17.0,
        );
        self.campos(
            &[
                ("Apellidos", &self.paciente.apellidos),
                ("Nombres", &self.paciente.nombres),
                ("Sexo registrado", &self.paciente.sexo),
                ("Fecha de nacimiento", &self.paciente.nacimiento),
            ],
            17.0,
        );
        self.y -= 5.0;
    }

    fn espacio(&mut self, alto: f32) -> bool {
        if self.y - alto >= PIE {
            return false;
        }
        self.pagina_nueva();
        true
    }

    fn texto(&mut self, x: f32, y: f32, tam: f32, negrita: bool, texto: &str) {
        let fuente = if negrita { "F2" } else { "F1" };
        write!(
            self.pagina,
            "0.08 0.12 0.16 rg BT /{fuente} {tam} Tf {x:.2} {y:.2} Td "
        )
        .unwrap();
        literal(
            &mut self.pagina,
            &texto.chars().map(win_ansi).collect::<Vec<_>>(),
        );
        self.pagina.extend_from_slice(b" Tj ET\n");
    }

    fn celda(&mut self, x: f32, y: f32, ancho: f32, alto: f32, lineas: &[String], estilo: Estilo) {
        let base = y - alto;
        let (fondo, tam) = match estilo {
            Estilo::Titulo => ("0.88 0.88 0.96", 12.0),
            Estilo::Seccion => ("0.84 0.85 0.96", 9.5),
            Estilo::Etiqueta => ("0.89 0.95 0.89", 8.0),
            Estilo::Dato => ("1 1 1", FUENTE),
        };
        writeln!(
            self.pagina,
            "{fondo} rg 0.16 0.20 0.26 RG 0.48 w {x:.2} {base:.2} {ancho:.2} {alto:.2} re B"
        )
        .unwrap();
        for (n, linea) in lineas.iter().enumerate() {
            self.texto(
                x + 5.0,
                y - tam - 3.0 - n as f32 * (tam + 2.5),
                tam,
                !matches!(estilo, Estilo::Dato),
                linea,
            );
        }
    }

    fn seccion(&mut self, titulo: &str) {
        let lineas = envolver(titulo, ANCHO - 10.0, 9.5);
        let alto = 7.0 + lineas.len() as f32 * 12.0;
        self.espacio(alto + 36.0);
        self.y -= 3.0;
        self.celda(IZQUIERDA, self.y, ANCHO, alto, &lineas, Estilo::Seccion);
        self.y -= alto;
    }

    fn campos(&mut self, campos: &[(&str, &str)], minimo: f32) {
        let anchuras = vec![ANCHO / campos.len() as f32; campos.len()];
        let (etiquetas, valores): (Vec<_>, Vec<_>) = campos.iter().copied().unzip();
        self.filas_tabla(&anchuras, Some(&etiquetas), &valores, minimo);
    }

    fn etiquetas(&mut self, anchos: &[f32], etiquetas: &[&str]) {
        let lineas: Vec<_> = etiquetas
            .iter()
            .zip(anchos)
            .map(|(v, a)| envolver(v, *a - 10.0, 8.0))
            .collect();
        let alto = 7.0 + lineas.iter().map(Vec::len).max().unwrap_or(1) as f32 * 10.5;
        let mut x = IZQUIERDA;
        for (linea, ancho) in lineas.iter().zip(anchos) {
            self.celda(x, self.y, *ancho, alto, linea, Estilo::Etiqueta);
            x += ancho;
        }
        self.y -= alto;
    }

    fn filas_tabla(
        &mut self,
        anchos: &[f32],
        etiquetas: Option<&[&str]>,
        valores: &[&str],
        minimo: f32,
    ) {
        let lineas: Vec<_> = valores
            .iter()
            .zip(anchos)
            .map(|(v, a)| envolver(v, *a - 10.0, FUENTE))
            .collect();
        let maximo = lineas.iter().map(Vec::len).max().unwrap_or(1);
        for inicio in (0..maximo).step_by(14) {
            let alto = minimo.max(7.0 + (maximo - inicio).min(14) as f32 * RENGLON);
            let pagina_nueva = self.espacio(alto + if etiquetas.is_some() { 65.0 } else { 0.0 });
            if let Some(etiquetas) = etiquetas {
                self.etiquetas(anchos, etiquetas);
            } else if self.codigo == "005" && pagina_nueva {
                self.etiquetas(anchos, COLUMNAS_005);
            }
            let mut x = IZQUIERDA;
            for (linea, ancho) in lineas.iter().zip(anchos) {
                let fin = linea.len().min(inicio + 14);
                self.celda(
                    x,
                    self.y,
                    *ancho,
                    alto,
                    linea.get(inicio..fin).unwrap_or_default(),
                    Estilo::Dato,
                );
                x += ancho;
            }
            self.y -= alto;
        }
    }

    fn filas_bloque(&mut self, bloque: &Bloque) {
        if bloque.filas.is_empty() {
            let alto = if self.paciente.estancia.is_none() {
                52.0
            } else {
                17.0
            };
            self.filas_tabla(&[ANCHO], None, &[""], alto);
            return;
        }
        for grupo in bloque.filas.chunks(2) {
            if grupo.len() == 2
                && grupo
                    .iter()
                    .all(|(nombre, valor)| !nombre.is_empty() && valor.chars().count() <= 70)
            {
                self.campos(
                    &[(&grupo[0].0, &grupo[0].1), (&grupo[1].0, &grupo[1].1)],
                    17.0,
                );
            } else {
                for (nombre, valor) in grupo {
                    if nombre.is_empty() {
                        self.filas_tabla(&[ANCHO], None, &[valor], 17.0);
                    } else {
                        self.campos(&[(nombre, valor)], 17.0);
                    }
                }
            }
        }
    }

    fn evolucion(&mut self, contenido: &Contenido) {
        let mut filas = std::collections::BTreeMap::<&str, (String, String)>::new();
        for prescripciones in [false, true] {
            for (fecha, texto) in agrupar_registros(contenido, prescripciones) {
                let (nota, indicacion) = filas.entry(fecha).or_default();
                let destino = if prescripciones { indicacion } else { nota };
                if !destino.is_empty() {
                    destino.push('\n');
                }
                destino.push_str(&texto);
            }
        }
        let anchos = [70.0, 42.0, 188.0, 171.0, 82.0];
        self.seccion("B. EVOLUCIÓN Y PRESCRIPCIONES");
        self.etiquetas(&anchos, COLUMNAS_005);
        let faltantes = 10_usize.saturating_sub(filas.len());
        for (momento, (nota, prescripcion)) in filas.into_iter().chain(std::iter::repeat_n(
            ("", (String::new(), String::new())),
            faltantes,
        )) {
            let (fecha, hora) = momento.split_once([' ', 'T']).unwrap_or((momento, ""));
            self.filas_tabla(
                &anchos,
                None,
                &[
                    fecha,
                    hora.get(..5).unwrap_or(hora),
                    &nota,
                    &prescripcion,
                    "",
                ],
                29.0,
            );
        }
    }

    fn examen_fisico(&mut self, bloque: &Bloque) {
        // Conservar las marcas y su procedencia juntas al cambiar de página.
        self.espacio(238.0);
        self.etiquetas(&[ANCHO], &[&bloque.filas[0].1]);
        for (titulo, grupo) in super::super::examen_fisico::GRUPOS {
            self.etiquetas(&[ANCHO], &[titulo]);
            for fila in grupo.chunks(4) {
                let mut celdas = [String::new(), String::new(), String::new(), String::new()];
                for (celda, &(codigo, nombre)) in celdas.iter_mut().zip(fila) {
                    let marca = if bloque.areas_examen.contains(&codigo) { "[X]" } else { "[ ]" };
                    *celda = format!("{marca} {codigo} {nombre}");
                }
                self.filas_tabla(&[ANCHO / 4.0; 4], None, &celdas.each_ref().map(String::as_str), 17.0);
            }
        }
        for (nombre, valor) in &bloque.filas[1..] {
            self.campos(&[(nombre, valor)], 17.0);
        }
    }

    fn emergencia(&mut self, contenido: &Contenido) {
        fn literal_de(b: &Bloque) -> Option<char> {
            if b.prescripcion {
                return Some('N');
            }
            match b.titulo.as_bytes() {
                [letra @ (b'B'..=b'P'), b'.', ..] => Some(*letra as char),
                _ => match b.titulo.as_str() {
                    "Triaje" => Some('G'),
                    "Alergias registradas" => Some('E'),
                    _ => None,
                },
            }
        }
        let secciones = [
            ('B', "REGISTRO DE ADMISIÓN"),
            ('C', "INICIO DE ATENCIÓN"),
            ('D', "ACCIDENTE, VIOLENCIA, INTOXICACIÓN"),
            ('E', "ANTECEDENTES PERSONALES Y FAMILIARES"),
            ('F', "ENFERMEDAD O PROBLEMA ACTUAL"),
            ('G', "CONSTANTES VITALES Y ANTROPOMETRÍA"),
            ('H', "EXAMEN FÍSICO"),
            ('I', "EXAMEN FÍSICO DE TRAUMA O CRÍTICO"),
            ('J', "EMBARAZO Y PARTO"),
            ('K', "EXÁMENES COMPLEMENTARIOS"),
            ('L', "DIAGNÓSTICOS PRESUNTIVOS"),
            ('M', "DIAGNÓSTICOS DEFINITIVOS"),
            ('N', "PLAN DE TRATAMIENTO"),
            ('O', "CONDICIÓN AL EGRESO"),
            ('P', "DATOS DEL PROFESIONAL RESPONSABLE"),
        ];
        for (letra, titulo) in secciones {
            if letra == 'G' {
                self.pagina_nueva();
            }
            self.seccion(&format!("{letra}. {titulo}"));
            let mut bloques = contenido
                .bloques
                .iter()
                .filter(|b| literal_de(b) == Some(letra))
                .peekable();
            if bloques.peek().is_none() {
                match letra {
                    'G' => self.campos(
                        &[
                            ("Presión arterial", ""),
                            ("Pulso", ""),
                            ("Frecuencia respiratoria", ""),
                            ("Temperatura", ""),
                            ("SpO2", ""),
                        ],
                        17.0,
                    ),
                    'P' => self.campos(&[("Profesional", ""), ("Firma", ""), ("Sello", "")], 24.0),
                    _ => self.filas_tabla(
                        &[ANCHO],
                        None,
                        &[""],
                        if matches!(letra, 'D' | 'E' | 'F' | 'H' | 'N') {
                            36.0
                        } else {
                            17.0
                        },
                    ),
                }
            }
            for bloque in bloques {
                if letra == 'H' && !bloque.areas_examen.is_empty() {
                    self.examen_fisico(bloque);
                } else {
                    self.filas_bloque(bloque);
                }
            }
        }
        for bloque in contenido.bloques.iter().filter(|b| literal_de(b).is_none()) {
            self.seccion(&bloque.titulo);
            self.filas_bloque(bloque);
        }
    }
}

#[derive(Clone, Copy)]
enum Estilo {
    Titulo,
    Seccion,
    Etiqueta,
    Dato,
}

fn agrupar_registros(contenido: &Contenido, prescripciones: bool) -> Vec<(&str, String)> {
    let mut filas: Vec<(&str, String)> = Vec::new();
    for bloque in contenido
        .bloques
        .iter()
        .filter(|b| b.prescripcion == prescripciones)
    {
        let texto = texto_bloque(bloque, prescripciones);
        if bloque.fecha.is_empty()
            && let Some((_, anterior)) = filas.last_mut()
        {
            anterior.push('\n');
            anterior.push_str(&texto);
        } else {
            filas.push((&bloque.fecha, texto));
        }
    }
    filas.sort_by_key(|(fecha, _)| *fecha);
    filas
}

fn texto_bloque(bloque: &Bloque, fecha: bool) -> String {
    let mut lineas = Vec::new();
    if fecha && !bloque.fecha.is_empty() {
        lineas.push(bloque.fecha.clone());
    }
    lineas.push(bloque.titulo.clone());
    for (nombre, valor) in &bloque.filas {
        lineas.push(if nombre.is_empty() {
            valor.clone()
        } else {
            format!("{nombre}: {valor}")
        });
    }
    lineas.join("\n")
}

pub(super) fn envolver(texto: &str, ancho: f32, tam: f32) -> Vec<String> {
    let medir = |c: char| match c {
        ' ' | '.' | ',' | ':' | 'i' | 'l' | 'I' => 0.32,
        'm' | 'w' | 'M' | 'W' | '@' => 0.96,
        c if c.is_uppercase() => 0.75,
        _ => 0.62,
    } * tam;
    let mut salida = Vec::new();
    for parrafo in texto.split('\n') {
        let mut actual = String::new();
        let mut usado = 0.0;
        for palabra in parrafo.split_whitespace() {
            let espacio = if actual.is_empty() { 0.0 } else { medir(' ') };
            let ancho_palabra: f32 = palabra.chars().map(medir).sum();
            if usado + espacio + ancho_palabra > ancho && !actual.is_empty() {
                salida.push(std::mem::take(&mut actual));
                usado = 0.0;
            } else if espacio > 0.0 {
                actual.push(' ');
                usado += espacio;
            }
            for letra in palabra.chars() {
                let medida = medir(letra);
                if usado + medida > ancho && !actual.is_empty() {
                    salida.push(std::mem::take(&mut actual));
                    usado = 0.0;
                }
                actual.push(letra);
                usado += medida;
            }
        }
        salida.push(actual);
    }
    salida
}
