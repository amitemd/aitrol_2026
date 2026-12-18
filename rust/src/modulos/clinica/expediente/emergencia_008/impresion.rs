//! Retícula A4 del SNS-MSP / HCU-form.008 / 2021, con texto seleccionable.
//! El texto que exceda una casilla continúa en un anexo del mismo ingreso.
use super::super::super::datos_008::indice;
use super::super::pdf::envolver;
use super::{Admision, Evento, Ingreso, Value, campo, examen_fisico};
use crate::modulos::inventarios::guia_pdf::{literal, paginas_pdf, win_ansi};
use std::io::Write;

const X: f32 = 28.;
const W: f32 = 539.;
const BLANCO: &str = "1 1 1";
const VERDE: &str = "0.61 0.93 0.78";
const CELESTE: &str = "0.36 0.75 0.87";
const ARENA: &str = "0.99 0.94 0.86";

struct Hoja {
    paginas: Vec<Vec<u8>>,
    pagina: Vec<u8>,
    y: f32,
    anexo: Vec<String>,
}

pub(super) fn generar(a: &Admision, ingresos: &[Ingreso]) -> Vec<u8> {
    let mut h = Hoja { paginas: Vec::new(), pagina: Vec::new(), y: 0., anexo: Vec::new() };
    for i in ingresos.iter().rev() {
        let v = i.valoracion.as_ref();
        let datos = v.map_or(&Value::Null, |d| &d.datos);
        h.y = 27.;
        h.rotulo(X, W, 24., &a.empresa, 11., true, false);
        h.y += 25.;
        h.identidad(a, i);
        h.y += 13.;
        h.admision(a, i, &datos["campos"]);
        h.antecedentes(datos);
        h.titulo(
            "F. ENFERMEDAD O PROBLEMA ACTUAL",
            "CRONOLOGÍA - LOCALIZACIÓN - CARACTERÍSTICAS - INTENSIDAD - FRECUENCIA - FACTORES AGRAVANTES",
        );
        h.nota("F", campo(&datos["campos"], "problema"), 6, 10);
        h.fin(1);
        h.identidad(a, i);
        h.y += 12.;
        h.constantes(i.triaje.as_ref(), &datos["campos"]);
        h.examen(datos);
        h.complementarios(i, datos);
        h.tratamiento(i, datos);
        h.salida(i, v);
        h.fin(2);
        h.anexo.extend(i.previos.iter().cloned());
        let textos = std::mem::take(&mut h.anexo);
        let mut n = 3;
        for texto in textos {
            for linea in envolver(&texto, W - 9., 8.) {
                if h.y >= 780. {
                    h.fin(n);
                    n += 1;
                }
                if h.pagina.is_empty() {
                    h.identidad(a, i);
                    h.y += 15.;
                    h.titulo("CONTINUACIÓN DEL FORMULARIO 008", "EMERGENCIA");
                }
                h.rotulo(X + 3., W - 6., 11., &linea, 8., false, false);
                h.y += 11.;
            }
            h.y += 4.;
        }
        if !h.pagina.is_empty() {
            h.fin(n);
        }
    }
    paginas_pdf((595, 842), h.paginas, true)
}

fn fecha(s: &str) -> &str {
    s.get(..10).unwrap_or_default()
}
fn hora(s: &str) -> &str {
    s.get(11..16).unwrap_or_default()
}
fn marca(b: bool) -> &'static str {
    if b { "X" } else { "" }
}
fn valor(v: &Value) -> String {
    match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}
pub(super) fn edad(nacimiento: &str, ingreso: &str) -> (String, &'static str) {
    let (a, b) = (fecha(nacimiento), fecha(ingreso));
    if !aitrol::fiscal::fecha_iso_valida(a) || !aitrol::fiscal::fecha_iso_valida(b) || a > b {
        return (String::new(), "");
    }
    let partes = |s: &str| {
        (s[..4].parse::<i32>().unwrap(), s[5..7].parse::<i32>().unwrap(), s[8..10].parse::<i32>().unwrap())
    };
    let (a1, m1, d1) = partes(a);
    let (a2, m2, d2) = partes(b);
    let meses = (a2 - a1) * 12 + m2 - m1 - i32::from(d2 < d1);
    if meses >= 12 {
        return ((meses / 12).to_string(), "A");
    }
    if meses > 0 {
        return (meses.to_string(), "M");
    }
    let dias = if m1 == m2 {
        d2 - d1
    } else {
        let dias_mes = match m1 {
            2 if a1 % 400 == 0 || (a1 % 4 == 0 && a1 % 100 != 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        dias_mes - d1 + d2
    };
    (dias.to_string(), "D")
}

impl Hoja {
    fn identidad(&mut self, a: &Admision, i: &Ingreso) {
        let paciente = format!(
            "{} · {} · Estancia #{} · {}",
            a.nombres.join(" ").split_whitespace().collect::<Vec<_>>().join(" "),
            a.identificacion,
            a.estancia,
            i.fecha
        );
        self.rotulo(X, W, 10., &paciente, 6.7, false, false);
    }
    fn fin(&mut self, numero: usize) {
        debug_assert!(self.y <= 793., "Contenido del 008 fuera del margen: {}", self.y);
        self.y = 795.;
        writeln!(self.pagina, "0.4 G 0.4 w 28 47 m 567 47 l S").unwrap();
        self.rotulo(X, 390., 14., "SNS-MSP / HCU-form.008 / 2021", 7.5, true, false);
        self.rotulo(489., 78., 14., &format!("EMERGENCIA ({numero})"), 7.5, true, true);
        self.paginas.push(std::mem::take(&mut self.pagina));
        self.y = 22.;
    }
    fn rotulo(&mut self, x: f32, w: f32, alto: f32, texto: &str, tam: f32, negrita: bool, centrar: bool) {
        if texto.is_empty() {
            return;
        }
        let lineas = texto.lines().collect::<Vec<_>>();
        let tam = tam.min((alto - 1.) / lineas.len() as f32 / 1.08);
        let mut y = 842. - self.y - alto / 2. + (lineas.len() as f32 - 1.) * tam * 0.55;
        for linea in lineas {
            let ancho: f32 = linea
                .chars()
                .map(|c| match c {
                    'I' | 'i' | 'l' | 'j' | ' ' | '.' | ',' | ':' | '-' | '/' | '|' => 0.32,
                    'M' | 'W' | 'm' | 'w' | '@' => 0.91,
                    'A'..='Z' | 'Á' | 'É' | 'Í' | 'Ó' | 'Ú' | 'Ñ' => 0.706,
                    _ => 0.565,
                })
                .sum();
            let f = tam.min((w - 3.) / ancho.max(1.));
            let pos = if centrar { x + (w - ancho * f) * 0.5 } else { x + 2. };
            let fuente = if negrita { "F2" } else { "F1" };
            write!(self.pagina, "0 g BT /{fuente} {f:.2} Tf {pos:.2} {:.2} Td ", y - 0.34 * f).unwrap();
            literal(&mut self.pagina, &linea.chars().map(win_ansi).collect::<Vec<_>>());
            self.pagina.extend_from_slice(b" Tj ET\n");
            y -= tam * 1.1;
        }
    }
    fn celda(&mut self, x: f32, w: f32, alto: f32, t: &str, fondo: &str, tam: f32, centro: bool) {
        writeln!(self.pagina, "{fondo} rg 0 G 0.38 w {x:.2} {:.2} {w:.2} {alto:.2} re B", 842. - self.y - alto)
            .unwrap();
        self.rotulo(x, w, alto, t, tam, fondo != BLANCO && fondo != ARENA || t == "X", centro);
    }
    fn fila(&mut self, alto: f32, tam: f32, partes: &[(u16, &str, &str)]) {
        let total = partes.iter().map(|p| p.0).sum::<u16>() as f32;
        let mut x = X;
        for &(p, t, color) in partes {
            let w = W * p as f32 / total;
            let f = if color == VERDE { tam.min(5.2) } else { tam };
            self.celda(x, w, alto, t, color, f, true);
            x += w;
        }
        self.y += alto;
    }
    fn banda(&mut self, alto: f32, tam: f32, fondo: &str, anchos: &[u16], datos: &[&str]) {
        assert_eq!(anchos.len(), datos.len());
        self.fila(alto, tam, &anchos.iter().zip(datos).map(|(&p, &t)| (p, t, fondo)).collect::<Vec<_>>());
    }
    fn titulo(&mut self, t: &str, extra: &str) {
        self.y += 5.;
        let sep = if extra.is_empty() {
            W
        } else if extra == "NO APLICA" {
            W - 45.
        } else {
            W * 0.46
        };
        self.celda(X, sep, 10., t, CELESTE, 6.9, false);
        if sep < W {
            let ancho = W - sep;
            if extra == "NO APLICA" {
                self.celda(X + sep, ancho - 10., 10., extra, CELESTE, 4.6, true);
                self.celda(X + W - 10., 10., 10., "", BLANCO, 6., true);
            } else {
                self.celda(X + sep, ancho, 10., extra, CELESTE, 4.5, true);
            }
        }
        self.y += 10.;
    }
    fn nota(&mut self, letra: &str, texto: &str, minimo: usize, maximo: usize) {
        let mut lineas = envolver(texto.trim(), W - 10., 6.6);
        if lineas.len() > maximo {
            self.anexo.push(format!("{letra}. {}", lineas.split_off(maximo - 1).join("\n")));
            lineas.push(format!("Continúa en anexo · {letra}"));
        }
        lineas.resize(lineas.len().max(minimo), String::new());
        for linea in lineas {
            self.celda(X, W, 9., &linea, BLANCO, 6.6, false);
            self.y += 9.;
        }
    }
    fn opciones(&mut self, alto: f32, seleccion: &[usize], items: &[(usize, &str)]) {
        let ancho = W / items.len() as f32;
        for (idx, &(n, t)) in items.iter().enumerate() {
            let x = X + idx as f32 * ancho;
            self.celda(x, ancho - 10., alto, t, VERDE, 5.1, true);
            self.celda(x + ancho - 10., 10., alto, marca(seleccion.contains(&n)), BLANCO, 6.3, true);
        }
        self.y += alto;
    }
    fn admision(&mut self, a: &Admision, i: &Ingreso, c: &Value) {
        let campo008 = |k: &str| campo(c, k);
        let marcado = |k: &str, n| marca(indice(c, k) == Some(n));
        let b = BLANCO;
        let v = VERDE;
        self.titulo("A. DATOS DEL ESTABLECIMIENTO", "");
        let anchos = [21, 10, 23, 29, 17];
        self.banda(
            9.,
            5.,
            v,
            &anchos,
            &[
                "INSTITUCIÓN DEL SISTEMA",
                "UNICÓDIGO",
                "ESTABLECIMIENTO DE SALUD",
                "NÚMERO DE HISTORIA CLÍNICA ÚNICA",
                "NÚMERO DE ARCHIVO",
            ],
        );
        self.banda(12., 6.4, b, &anchos, &[&a.institucion, "", &a.empresa, &a.identificacion, ""]);
        self.titulo("B. REGISTRO DE ADMISIÓN", "");
        self.banda(
            13.,
            5.,
            v,
            &[42, 36, 22],
            &[
                "FECHA DE ADMISIÓN\n(aaaa-mm-dd)",
                "NOMBRE Y APELLIDO DEL ADMISIONISTA",
                "HISTORIA CLÍNICA EN ESTABLECIMIENTO",
            ],
        );
        self.fila(
            11.,
            6.4,
            &[
                (42, fecha(&a.fecha), b),
                (36, &a.admisionista, b),
                (5, "SÍ", v),
                (6, "", b),
                (5, "NO", v),
                (6, "", b),
            ],
        );
        self.banda(
            10.,
            5.,
            v,
            &[20, 22, 14, 20, 24],
            &[
                "PRIMER APELLIDO",
                "SEGUNDO APELLIDO",
                "PRIMER NOMBRE",
                "SEGUNDO NOMBRE",
                "TIPO DE DOCUMENTO DE IDENTIFICACIÓN",
            ],
        );
        self.fila(
            12.,
            6.4,
            &[
                (20, &a.nombres[0], b),
                (22, &a.nombres[1], b),
                (14, &a.nombres[2], b),
                (20, &a.nombres[3], b),
                (4, "CC/CI", v),
                (2, marca(a.tipo == 1), b),
                (4, "PAS.", v),
                (2, marca(a.tipo == 3), b),
                (4, "CARNÉ", v),
                (2, "", b),
                (4, "S/D", v),
                (2, "", b),
            ],
        );
        self.banda(
            10.,
            5.,
            v,
            &[19, 8, 17, 20, 36],
            &["ESTADO CIVIL", "SEXO", "N° TELÉFONO FIJO", "N° TELÉFONO CELULAR", "FECHA DE NACIMIENTO"],
        );
        self.banda(
            7.,
            4.5,
            v,
            &[3, 3, 3, 3, 2, 3, 2, 8, 17, 20, 36],
            &["SOL", "CAS", "DIV", "VIU", "UN", "U-H", "NA", "", "", "", "(aaaa-mm-dd)"],
        );
        self.banda(
            11.,
            6.3,
            b,
            &[3, 3, 3, 3, 2, 3, 2, 8, 17, 20, 36],
            &["", "", "", "", "", "", "", &a.sexo, &a.telefono, &a.celular, &a.nacimiento],
        );
        let (valor, unidad) = edad(&a.nacimiento, &i.fecha);
        self.fila(
            10.,
            5.1,
            &[
                (22, "LUGAR DE NACIMIENTO", v),
                (22, "NACIONALIDAD", v),
                (5, "EDAD", v),
                (16, "CONDICIÓN EDAD (MARCAR)", v),
                (17, "GRUPO PRIORITARIO", v),
                (5, "SÍ", v),
                (4, "", b),
                (5, "NO", v),
                (4, "", b),
            ],
        );
        self.fila(
            10.,
            6.2,
            &[
                (22, "", b),
                (22, "", b),
                (5, &valor, b),
                (2, "H", v),
                (2, "", b),
                (2, "D", v),
                (2, marca(unidad == "D"), b),
                (2, "M", v),
                (2, marca(unidad == "M"), b),
                (2, "A", v),
                (2, marca(unidad == "A"), b),
                (11, "ESPECIFIQUE", v),
                (24, "", b),
            ],
        );
        self.banda(
            8.,
            4.9,
            v,
            &[23, 23, 23, 31],
            &["AUTOIDENTIFICACIÓN ÉTNICA", "NACIONALIDAD ÉTNICA", "PUEBLOS", "NIVEL DE EDUCACIÓN"],
        );
        self.banda(9., 6., b, &[23, 23, 23, 31], &["", "", "", ""]);
        self.banda(
            9.,
            4.9,
            v,
            &[20, 24, 25, 31],
            &[
                "ESTADO DEL NIVEL DE EDUCACIÓN",
                "TIPO DE EMPRESA DE TRABAJO",
                "OCUPACIÓN / PROFESIÓN",
                "SEGURO DE SALUD PRINCIPAL",
            ],
        );
        self.banda(
            7.,
            4.5,
            v,
            &[20, 24, 25, 5, 6, 5, 5, 5, 5],
            &["", "", "", "IESS", "IESS-C", "ISSPOL", "ISSFA", "PRIV.", "NING."],
        );
        self.banda(9., 6., b, &[20, 24, 25, 5, 6, 5, 5, 5, 5], &["", "", "", "", "", "", "", "", ""]);
        self.banda(
            8.,
            4.9,
            v,
            &[10, 24, 14, 16, 36],
            &["RESIDENCIA", "PROVINCIA", "CANTÓN", "PARROQUIA", "BARRIO O SECTOR"],
        );
        self.banda(10., 6., b, &[10, 24, 14, 16, 36], &["", &a.provincia, &a.ciudad, "", ""]);
        self.banda(8., 4.9, v, &[40, 24, 36], &["CALLE PRINCIPAL", "CALLE SECUNDARIA", "REFERENCIA"]);
        self.banda(10., 6., b, &[40, 24, 36], &[&a.direccion, "", ""]);
        self.banda(
            8.,
            4.9,
            v,
            &[32, 12, 32, 24],
            &["EN CASO NECESARIO LLAMAR A", "PARENTESCO", "DIRECCIÓN", "N° TELÉFONO"],
        );
        self.banda(
            12.,
            6.,
            b,
            &[32, 12, 32, 24],
            &[
                campo008("contacto"),
                campo008("parentesco"),
                campo008("direccion_contacto"),
                campo008("tel_contacto"),
            ],
        );
        self.banda(
            9.,
            5.,
            v,
            &[34, 15, 28, 23],
            &[
                "FORMA DE LLEGADA",
                "FUENTES DE INFORMACIÓN",
                "INSTITUCIÓN O PERSONA QUE ENTREGA AL PACIENTE",
                "N° TELÉFONO",
            ],
        );
        self.fila(
            12.,
            6.,
            &[
                (10, "AMBULATORIO", v),
                (2, marcado("llegada", 1), b),
                (9, "AMBULANCIA", v),
                (2, marcado("llegada", 2), b),
                (9, "OTRO TRANSPORTE", v),
                (2, marcado("llegada", 3), b),
                (15, campo008("fuente"), b),
                (28, campo008("entrega"), b),
                (23, campo008("tel_entrega"), b),
            ],
        );
        self.titulo("C. INICIO DE ATENCIÓN", "");
        let inicio = &i.inicio;
        self.fila(
            13.,
            6.4,
            &[
                (9, "FECHA\n(aaaa-mm-dd)", v),
                (13, fecha(inicio), b),
                (8, "HORA\n(hh:mm)", v),
                (9, hora(inicio), b),
                (25, "CONDICIÓN DE LLEGADA", v),
                (9, "ESTABLE", v),
                (3, marcado("condicion", 1), b),
                (9, "INESTABLE", v),
                (3, marcado("condicion", 2), b),
                (9, "FALLECIDO", v),
                (3, marcado("condicion", 3), b),
            ],
        );
        let mut motivo = envolver(if i.movimiento == 0 { "" } else { &a.motivo }, W * 0.85 - 7., 6.5);
        if motivo.len() > 4 {
            self.anexo.push(format!("C. Motivo de atención · {}", motivo.split_off(3).join("\n")));
            motivo.push("Continúa en anexo · C".into());
        }
        self.fila(
            (motivo.len() as f32 * 9.).max(13.),
            6.5,
            &[(15, "MOTIVO DE ATENCIÓN", v), (85, &motivo.join("\n"), b)],
        );
        self.titulo("D. ACCIDENTE, VIOLENCIA, INTOXICACIÓN", "");
        self.banda(
            13.,
            5.,
            v,
            &[13, 14, 22, 35, 16],
            &[
                "FECHA\n(aaaa-mm-dd)",
                "HORA\n(hh:mm)",
                "LUGAR DEL EVENTO",
                "DIRECCIÓN DEL EVENTO",
                "CUSTODIA POLICIAL",
            ],
        );
        let momento = campo008("evento_fecha");
        self.fila(
            12.,
            6.,
            &[
                (13, fecha(momento), b),
                (14, hora(momento), b),
                (22, campo008("evento_lugar"), b),
                (35, campo008("evento_direccion"), b),
                (4, "SÍ", v),
                (4, marcado("custodia", 1), b),
                (4, "NO", v),
                (4, marcado("custodia", 2), b),
            ],
        );
        self.opciones(
            13.,
            &[indice(c, "accidente").unwrap_or(0)],
            &[
                (1, "ACCIDENTE DE\nTRÁNSITO"),
                (2, "CAÍDA"),
                (3, "QUEMADURA"),
                (4, "MORDEDURA"),
                (5, "AHOGAMIENTO"),
                (6, "CUERPO EXTRAÑO"),
                (7, "APLASTAMIENTO"),
                (8, "OTRO ACCIDENTE"),
            ],
        );
        self.opciones(
            17.,
            &[indice(c, "violencia").unwrap_or(0)],
            &[
                (1, "VIOLENCIA POR\nARMA DE FUEGO"),
                (2, "VIOLENCIA POR ARMA\nC. PUNZANTE"),
                (3, "VIOLENCIA\nPOR RIÑA"),
                (4, "VIOLENCIA\nFAMILIAR"),
                (5, "PRESUNTA VIOLENCIA\nFÍSICA"),
                (6, "PRESUNTA VIOLENCIA\nPSICOLÓGICA"),
                (7, "PRESUNTA VIOLENCIA\nSEXUAL"),
                (8, "NOTIFICACIÓN"),
            ],
        );
        self.y -= 17.;
        self.celda(X + W - W / 8., W / 8., 8., "NOTIFICACIÓN", v, 5., true);
        self.y += 8.;
        for (n, opcion) in ["SÍ", "NO"].iter().enumerate() {
            let x = X + W - W / 8. + W / 16. * n as f32;
            self.celda(x, W / 16. - 11., 9., opcion, v, 5., true);
            self.celda(x + W / 16. - 11., 11., 9., marcado("notificacion", n + 1), b, 6., true);
        }
        self.y += 9.;
        self.opciones(
            15.,
            &[indice(c, "intoxicacion").unwrap_or(0)],
            &[
                (1, "INTOXICACIÓN\nALCOHÓLICA"),
                (2, "INTOXICACIÓN\nALIMENTARIA"),
                (3, "INTOXICACIÓN\nPOR DROGAS"),
                (4, "INHALACIÓN\nDE GASES"),
                (5, "OTRA INTOXICACIÓN"),
                (6, "PICADURA"),
                (7, "ENVENENAMIENTO"),
                (8, "ANAFILAXIA"),
            ],
        );
        self.fila(
            15.,
            6.,
            &[
                (14, "OBSERVACIONES", v),
                (60, "", b),
                (19, "SUGESTIVO DE ALIENTO\nALCOHÓLICO", v),
                (7, campo008("aliento"), b),
            ],
        );
        if !campo008("evento_nota").is_empty() {
            self.nota("D", campo008("evento_nota"), 1, 3);
        }
    }

    fn antecedentes(&mut self, d: &Value) {
        self.y += 5.;
        self.celda(X, 270., 10., "E. ANTECEDENTES PATOLÓGICOS PERSONALES Y FAMILIARES", CELESTE, 6.9, false);
        self.celda(
            X + 270.,
            W - 308.,
            10.,
            "MARCAR CON X EL NÚMERO CORRESPONDIENTE Y DESCRIBIR SEÑALANDO EL NÚMERO",
            CELESTE,
            4.5,
            true,
        );
        self.celda(X + W - 38., 28., 10., "NO APLICA", CELESTE, 4.4, true);
        self.celda(X + W - 10., 10., 10., "", BLANCO, 6., true);
        self.y += 10.;
        let a = &d["antecedentes"];
        let alergias = d["alergias"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let clinicos = [campo(a, "patologicos"), campo(a, "clinicos")]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let valores = [
            &alergias[..],
            &clinicos[..],
            campo(a, "ginecologicos"),
            campo(a, "traumatologicos"),
            campo(a, "pediatricos"),
            campo(a, "quirurgicos"),
            campo(a, "farmacologicos"),
            campo(a, "habitos"),
            campo(a, "familiares"),
            campo(a, "otros"),
        ];
        let nombres = [
            "ALÉRGICOS",
            "CLÍNICOS",
            "GINECOLÓGICOS",
            "TRAUMATOLÓGICOS",
            "PEDIÁTRICOS",
            "QUIRÚRGICOS",
            "FARMACOLÓGICOS",
            "HÁBITOS",
            "FAMILIARES",
            "OTROS",
        ];
        let mut marcas = Vec::new();
        let mut notas = Vec::new();
        for (k, v) in valores.iter().enumerate() {
            if !v.is_empty() {
                marcas.push(k + 1);
                notas.push(format!("{}. ANTECEDENTES {}: {v}", k + 1, nombres[k]));
            }
        }
        let extra = campo(&d["campos"], "antecedentes");
        if !extra.is_empty() {
            notas.push(extra.into());
        }
        self.opciones(
            9.,
            &marcas,
            &[
                (1, "1. ALÉRGICOS"),
                (3, "3. GINECOLÓGICOS"),
                (5, "5. PEDIÁTRICOS"),
                (7, "7. FARMACOLÓGICOS"),
                (9, "9. FAMILIARES"),
            ],
        );
        self.opciones(
            9.,
            &marcas,
            &[
                (2, "2. CLÍNICOS"),
                (4, "4. TRAUMATOLÓGICOS"),
                (6, "6. QUIRÚRGICOS"),
                (8, "8. HÁBITOS"),
                (10, "10. OTROS"),
            ],
        );
        self.nota("E", &notas.join("\n"), 5, 13);
    }
    fn constantes(&mut self, t: Option<&Evento>, otros: &Value) {
        let d = t.map_or(&Value::Null, |v| &v.datos);
        let c = &d["campos"];
        let g = &d["glasgow"];
        let v = VERDE;
        let b = BLANCO;
        self.titulo("G. CONSTANTES VITALES Y ANTROPOMETRÍA", "");
        self.fila(
            13.,
            6.4,
            &[
                (21, "SIN CONSTANTES VITALES", v),
                (3, "", b),
                (17, "PRESIÓN\nARTERIAL (mmHg)", v),
                (11, campo(c, "pa"), b),
                (12, "PULSO/min", v),
                (7, campo(c, "fc"), b),
                (21, "FRECUENCIA RESPIRATORIA/min", v),
                (8, campo(c, "fr"), b),
            ],
        );
        self.fila(
            13.,
            6.4,
            &[
                (19, "PULSIOXIMETRÍA (%)", v),
                (5, campo(c, "spo2"), b),
                (20, "PERÍMETRO CEFÁLICO (cm)", v),
                (6, campo(otros, "perimetro"), b),
                (7, "PESO (kg)", v),
                (6, campo(otros, "peso"), b),
                (6, "TALLA\n(m)", v),
                (6, campo(otros, "talla"), b),
                (18, "GLICEMIA CAPILAR (mg/dl)", v),
                (7, campo(otros, "glicemia"), b),
            ],
        );
        self.fila(
            13.,
            6.3,
            &[
                (12, "GLASGOW INICIAL", v),
                (4, &valor(&g["total"]), b),
                (8, "OCULAR (4)", v),
                (5, &valor(&g["ocular"]), b),
                (9, "VERBAL (5)", v),
                (5, &valor(&g["verbal"]), b),
                (9, "MOTORA (6)", v),
                (5, &valor(&g["motora"]), b),
                (10, "REACCIÓN\nPUPILA DER.", v),
                (5, campo(otros, "pupila_der"), b),
                (10, "REACCIÓN\nPUPILA IZQ.", v),
                (5, campo(otros, "pupila_izq"), b),
                (9, "T. LLENADO\nCAPILAR", v),
                (4, campo(otros, "capilar"), b),
            ],
        );
        let mut resumen = Vec::new();
        if let Some(t) = t {
            resumen.push(format!("Triaje · {} · {}", t.fecha, t.autor));
            if let Some(n) = t.nivel {
                resumen.push(format!("Nivel {n}"));
            }
            for (k, r) in [("temp", "Temperatura (°C)"), ("toma", "Toma")] {
                if !campo(c, k).is_empty() {
                    resumen.push(format!("{r}: {}", campo(c, k)));
                }
            }
            for (k, r) in [("dolor", "Dolor"), ("inicio", "Inicio"), ("justificacion", "Justificación")] {
                let valor = valor(&d["clasificacion"][k]);
                if !valor.is_empty() {
                    resumen.push(format!("{r}: {valor}"));
                }
            }
            if !campo(d, "nota").is_empty() {
                resumen.push(campo(d, "nota").into());
            }
        }
        self.nota("G", &resumen.join(" · "), 1, 3);
    }
    fn examen(&mut self, d: &Value) {
        self.titulo("H. EXAMEN FÍSICO", "MARCAR \"X\" CUANDO PRESENTE PATOLOGÍA Y DESCRIBA");
        self.banda(9., 5., VERDE, &[3, 2], &["REGIONAL", "SISTÉMICO"]);
        let seleccion = examen_fisico::marcadas(d);
        let catalogo = examen_fisico::GRUPOS;
        let ancho = W / 5.;
        for fila in 0..5 {
            for col in 0..5 {
                let x = X + col as f32 * ancho;
                let (codigo, nombre) =
                    if col < 3 { catalogo[0].1[col * 5 + fila] } else { catalogo[1].1[(col - 3) * 5 + fila] };
                self.celda(x, 14., 8., codigo, VERDE, 5.1, true);
                self.celda(x + 14., ancho - 25., 8., &nombre.to_uppercase(), VERDE, 5., true);
                self.celda(x + ancho - 11., 11., 8., marca(seleccion.contains(&codigo)), BLANCO, 6.4, true);
            }
            self.y += 8.;
        }
        self.nota("H", &examen_fisico::hallazgos(d), 2, 6);
        self.titulo("I. EXAMEN FÍSICO DE TRAUMA / CRÍTICO", "");
        self.nota("I", campo(&d["campos"], "trauma"), 1, 2);
        self.titulo("J. EMBARAZO - PARTO", "NO APLICA");
        let j = |k: &str| campo(&d["campos"], k);
        self.fila(
            12.,
            6.,
            &[
                (10, "NÚMERO GESTAS", VERDE),
                (4, j("gestas"), BLANCO),
                (10, "NÚMERO PARTOS", VERDE),
                (4, j("partos"), BLANCO),
                (10, "NÚMERO ABORTOS", VERDE),
                (4, j("abortos"), BLANCO),
                (10, "NÚMERO CESÁREAS", VERDE),
                (4, j("cesareas"), BLANCO),
                (5, "FUM", VERDE),
                (10, j("fum"), BLANCO),
                (8, "SEMANAS\nGESTACIÓN", VERDE),
                (7, j("semanas"), BLANCO),
                (10, "MOVIMIENTO FETAL", VERDE),
                (4, j("movimiento_fetal"), BLANCO),
            ],
        );
        self.fila(
            9.,
            6.,
            &[
                (16, "FRECUENCIA CARDIACA FETAL", VERDE),
                (5, j("fcf"), BLANCO),
                (14, "RUPTURA DE MEMBRANAS", VERDE),
                (4, j("ruptura"), BLANCO),
                (8, "TIEMPO", VERDE),
                (10, j("tiempo"), BLANCO),
                (5, "AFU", VERDE),
                (6, j("afu"), BLANCO),
                (11, "PRESENTACIÓN", VERDE),
                (21, j("presentacion"), BLANCO),
            ],
        );
        self.fila(
            9.,
            6.,
            &[
                (8, "DILATACIÓN", VERDE),
                (9, j("dilatacion"), BLANCO),
                (8, "BORRAMIENTO", VERDE),
                (9, j("borramiento"), BLANCO),
                (7, "PLANO", VERDE),
                (9, j("plano"), BLANCO),
                (10, "PELVIS VIABLE", VERDE),
                (5, j("pelvis"), BLANCO),
                (10, "SANGRADO VAGINAL", VERDE),
                (5, j("sangrado"), BLANCO),
                (10, "CONTRACCIONES", VERDE),
                (10, j("contracciones"), BLANCO),
            ],
        );
        self.fila(9., 6., &[(15, "SCORE MAMÁ", VERDE), (85, j("score_mama"), BLANCO)]);
        self.nota("J", campo(&d["campos"], "embarazo"), 2, 2);
    }
    fn complementarios(&mut self, i: &Ingreso, d: &Value) {
        self.titulo("K. EXÁMENES COMPLEMENTARIOS", "NO APLICA");
        self.opciones(
            13.,
            &i.examenes,
            &[
                (1, "1. BIOMETRÍA"),
                (3, "3. QUÍMICA SANGUÍNEA"),
                (5, "5. GASOMETRÍA"),
                (7, "7. ENDOSCOPIA"),
                (9, "9. RX ABDOMEN"),
                (11, "11. ECOGRAFÍA\nABDOMEN"),
                (13, "13. TOMOGRAFÍA"),
                (15, "15. INTERCONSULTA"),
            ],
        );
        self.opciones(
            10.,
            &i.examenes,
            &[
                (2, "2. UROANÁLISIS"),
                (4, "4. ELECTROLITOS"),
                (6, "6. ELECTROCARDIOGRAMA"),
                (8, "8. RX TÓRAX"),
                (10, "10. RX ÓSEA"),
                (12, "12. ECOGRAFÍA PÉLVICA"),
                (14, "14. RESONANCIA"),
                (16, "16. OTROS"),
            ],
        );
        self.nota("K", &format!("OBSERVACIONES   {}", i.complementarios.join("\n")), 3, 5);
        self.y += 5.;
        self.banda(
            10.,
            6.5,
            CELESTE,
            &[44, 6, 44, 6],
            &["L. DIAGNÓSTICOS PRESUNTIVOS", "CIE", "M. DIAGNÓSTICOS DEFINITIVOS", "CIE"],
        );
        let dx = |tipo: &str| {
            let mut lista: Vec<_> = d["diagnosticos"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|dx| dx["tipo"] == tipo)
                .map(|dx| (campo(dx, "descripcion"), campo(dx, "codigo")))
                .collect();
            let nota = campo(&d["campos"], tipo);
            if !nota.is_empty() {
                lista.push((nota, ""));
            }
            lista
        };
        let pres = dx("presuntivo");
        let def = dx("definitivo");
        let total = pres.len().max(def.len()).max(3);
        for k in 0..total {
            let (p, pc) = pres.get(k).copied().unwrap_or_default();
            let (m, mc) = def.get(k).copied().unwrap_or_default();
            if k >= 4 {
                self.anexo.push(format!("L. {p} {pc}     M. {m} {mc}"));
                continue;
            }
            let n = (k + 1).to_string();
            let mut ajustar = |l: &str, s: &str| {
                if s.chars().count() > 62 {
                    self.anexo.push(format!("{l}. {n}. {s}"));
                    format!("{}… (ver anexo)", s.chars().take(43).collect::<String>())
                } else {
                    s.to_owned()
                }
            };
            let p = ajustar("L", p);
            let m = ajustar("M", m);
            self.fila(
                10.,
                6.3,
                &[
                    (2, &n, VERDE),
                    (42, &p, ARENA),
                    (6, pc, ARENA),
                    (2, &n, VERDE),
                    (42, &m, ARENA),
                    (6, mc, ARENA),
                ],
            );
        }
    }
    fn tratamiento(&mut self, i: &Ingreso, d: &Value) {
        self.titulo("N. PLAN DE TRATAMIENTO", "");
        self.banda(9., 5.1, VERDE, &[40, 10, 14, 26, 10], &["MEDICAMENTOS", "VÍA", "DOSIS", "POSOLOGÍA", "DÍAS"]);
        let vacio: [String; 5] = Default::default();
        for k in 0..i.tratamiento.len().max(1) {
            let receta = i.tratamiento.get(k).unwrap_or(&vacio);
            let n = (k + 1).to_string();
            if k >= 3 || receta.iter().zip([96, 22, 32, 60, 10]).any(|(v, max)| v.chars().count() > max) {
                self.anexo.push(format!("N. {n}. {}", receta.join(" · ")));
                if k >= 3 {
                    continue;
                }
                self.banda(12., 6., BLANCO, &[1], &[&format!("{n}. Ver prescripción completa en el anexo")]);
                continue;
            }
            let anchos = [37, 10, 14, 26, 10];
            let mut x = X;
            let alto = 17.;
            self.celda(x, W * 0.03, alto, &n, VERDE, 5.5, true);
            x += W * 0.03;
            for (valor, p) in receta.iter().zip(anchos) {
                let ancho = W * p as f32 / 100.;
                let lineas = envolver(valor, ancho - 5., 6.);
                self.celda(x, ancho, alto, &lineas.join("\n"), BLANCO, 6., true);
                x += ancho;
            }
            self.y += alto;
        }
        let mut notas = Vec::new();
        for (valor, rotulo) in [
            (campo(&d["campos"], "diagnostico"), "Impresión diagnóstica"),
            (campo(d, "nota"), "Valoración"),
            (campo(&d["campos"], "plan"), "Plan e indicaciones"),
        ] {
            if !valor.is_empty() {
                notas.push(format!("{rotulo} · {valor}"));
            }
        }
        notas.extend(i.notas.iter().cloned());
        self.nota("N", &notas.join("\n"), 2, 7);
    }
    fn salida(&mut self, i: &Ingreso, v: Option<&Evento>) {
        self.titulo("O. CONDICIÓN AL EGRESO DE EMERGENCIA", "");
        let alta = match i.egreso.as_str() {
            "alta" => vec![5],
            "defuncion" => vec![4],
            _ => vec![],
        };
        self.opciones(
            13.,
            &alta,
            &[
                (1, "VIVO"),
                (2, "ESTABLE"),
                (3, "INESTABLE"),
                (4, "FALLECIDO"),
                (5, "ALTA DEFINITIVA"),
                (6, "CONSULTA EXTERNA"),
                (7, "OBSERVACIÓN DE\nEMERGENCIA"),
            ],
        );
        self.fila(
            10.,
            6.,
            &[
                (13, "HOSPITALIZACIÓN", VERDE),
                (2, marca(i.destino == "hospitalizacion"), BLANCO),
                (11, "REFERENCIA", VERDE),
                (2, "", BLANCO),
                (15, "REFERENCIA INVERSA", VERDE),
                (2, "", BLANCO),
                (10, "DERIVACIÓN", VERDE),
                (2, "", BLANCO),
                (16, "ESTABLECIMIENTO", VERDE),
                (27, "", BLANCO),
            ],
        );
        self.fila(
            9.,
            5.,
            &[(14, "OBSERVACIONES", VERDE), (75, "", BLANCO), (8, "DÍAS REPOSO", VERDE), (3, "", BLANCO)],
        );
        self.nota("O", &i.observaciones.join("\n"), 1, 3);
        self.titulo("P. DATOS DEL PROFESIONAL RESPONSABLE", "");
        let anchos = [26, 18, 19, 19, 18];
        self.banda(
            13.,
            5.,
            VERDE,
            &anchos,
            &["FECHA\n(aaaa-mm-dd)", "HORA\n(hh:mm)", "PRIMER NOMBRE", "PRIMER APELLIDO", "SEGUNDO APELLIDO"],
        );
        let vacio = Evento::default();
        let v = v.unwrap_or(&vacio);
        let nombres = if v.nombre.is_empty() && v.apellido.is_empty() { &v.autor } else { &v.nombre };
        self.banda(
            11.,
            6.5,
            BLANCO,
            &anchos,
            &[fecha(&v.fecha), hora(&v.fecha), nombres, &v.apellido, &v.segundo_apellido],
        );
        self.banda(9., 5., VERDE, &[44, 23, 33], &["NÚMERO DE DOCUMENTO DE IDENTIFICACIÓN", "FIRMA", "SELLO"]);
        self.banda(42., 6.5, BLANCO, &[44, 23, 33], &[&v.documento, "", ""]);
        if !self.anexo.is_empty() || !i.previos.is_empty() {
            self.rotulo(X, W, 10., "Ver continuación del registro en el anexo.", 6., true, false);
        }
    }
}
