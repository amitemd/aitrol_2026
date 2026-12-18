//! Formularios por episodio. Los títulos, el orden, las columnas y las alturas
//! de formularios.json proceden de HospitalEpisodeFormCatalog y FormLayout de
//! Borja y de sus modelos impresos. Las alturas están en puntos PDF.
use super::super::msp;
use super::{Contenido, Orden, Paciente, envolver, especiales, literal, paginas_pdf, win_ansi};
use serde_json::Value;
use std::{collections::BTreeMap, io::Write, sync::LazyLock};

pub(in crate::modulos::clinica::expediente) static FORMATOS: LazyLock<Value> =
    LazyLock::new(|| {
        serde_json::from_str(include_str!("formularios.json")).expect("esquemas de impresión")
    });
type Campos = BTreeMap<&'static str, String>;
const IZQ: f32 = 23.;
const ANCHO: f32 = 549.;
const LILA: &str = "0.816 0.8 1";
const VERDE: &str = "0.804 1 0.804";

pub(in crate::modulos::clinica::expediente) fn del_episodio(
    ficha: &msp::Ficha,
    p: &Paciente,
    c: &Contenido,
) -> Option<Vec<u8>> {
    let modelo = msp::modelo_pdf(ficha.renglon)?;
    if let Some(formato) = FORMATOS.get(modelo.codigo) {
        let mut hojas = Vec::new();
        let mut registros: Vec<_> = c
            .ordenes
            .iter()
            .map(|o| valores(modelo.codigo, o))
            .collect();
        for (fecha, autor, datos) in &c.fichas {
            let mut campos = Campos::new();
            for clave in super::super::captura::claves(formato) {
                if let Some(v) = datos[clave].as_str() {
                    campos.insert(clave, v.into());
                }
            }
            campos.insert("fecha", fecha.clone());
            campos.insert("autor", autor.clone());
            registros.push(campos);
        }
        if registros.is_empty() {
            registros.push(Campos::new());
        }
        for datos in registros {
            imprimir(&mut hojas, p, formato, &datos, modelo.codigo)?;
        }
        return Some(paginas_pdf((595, 842), hojas, true));
    }
    especiales::imprimir(&modelo, p, c)
}

fn valores(codigo: &str, o: &Orden) -> Campos {
    let mut d = Campos::new();
    let campo = |clave: &str| o.datos["campos"][clave].as_str().unwrap_or_default();
    let titulo = o.datos["titulo"].as_str().unwrap_or_default();
    let detalle = o.datos["detalle"].as_str().unwrap_or_default();
    let estudios = o.datos["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["nombre"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let pedido = if estudios.is_empty() {
        titulo
    } else {
        &estudios
    };
    let (fecha, autor, nota, datos) = match &o.informe {
        Some((f, a, n, v)) if codigo != "007" => (f, a, n.as_str(), v),
        _ => (&o.fecha, &o.autor, "", &Value::Null),
    };
    let informe = |k: &str| datos[k].as_str().unwrap_or_default();
    let juntar = |valores: &[&str]| {
        valores
            .iter()
            .copied()
            .filter(|v| !v.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    };
    d.insert("fecha", fecha.clone());
    d.insert("estado", o.estado.replace('_', " ").to_uppercase());
    d.insert("autor", autor.clone());
    match codigo {
        "007" => {
            if o.area == "interconsultas" {
                d.insert("especialidad_solicitada", titulo.into());
            }
            d.insert(
                "motivo",
                if o.area == "oncologia" {
                    juntar(&[titulo, detalle])
                } else {
                    detalle.into()
                },
            );
            d.insert("pregunta_clinica", campo("pregunta").into());
            d.insert("diagnostico", campo("diagnostico").into());
            if let Some((f, a, n, _)) = &o.informe {
                d.insert(
                    "adicional",
                    format!("Informe de interconsulta · {f} · {a}\n{n}"),
                );
            }
        }
        "007B" => {
            d.insert("criterio_clinico", nota.into());
            d.insert("adicional", format!("Solicitud de origen · {titulo}"));
        }
        "010A" => {
            d.insert("servicio", format!("Laboratorio · {}", o.prioridad));
            d.insert("examenes", pedido.into());
            d.insert(
                "adicional",
                juntar(&[detalle, campo("muestra"), campo("referencia")]),
            );
        }
        "010B" | "054" => {
            d.insert("servicio", format!("Laboratorio · {}", o.prioridad));
            d.insert("examenes", informe("prueba").into());
            d.insert(
                "resultados",
                juntar(&[informe("prueba"), informe("resultado")]),
            );
            d.insert(
                if codigo == "054" {
                    "unidades_referencias"
                } else {
                    "unidades"
                },
                juntar(&[informe("unidad"), informe("intervalo")]),
            );
            d.insert(
                if codigo == "054" {
                    "observaciones"
                } else {
                    "conclusion"
                },
                nota.into(),
            );
            d.insert("adicional", format!("Solicitud de origen · {titulo}"));
        }
        "012A" => {
            d.insert("prioridad", o.prioridad.clone());
            d.insert("estudio", juntar(&[pedido, campo("modalidad")]));
            d.insert("indicacion", detalle.into());
            let embarazo = campo("embarazo");
            d.insert(
                "adicional",
                juntar(&[
                    campo("referencia"),
                    &if embarazo.is_empty() {
                        String::new()
                    } else {
                        format!("Embarazo declarado · {embarazo}")
                    },
                ]),
            );
        }
        "012B" => {
            d.insert("estudio", informe("estudio_realizado").into());
            d.insert("hallazgos", informe("hallazgos").into());
            d.insert("conclusion", informe("conclusiones").into());
            d.insert(
                "adicional",
                juntar(&[&format!("Solicitud de origen · {titulo}"), nota]),
            );
        }
        "011" | "055" => {
            d.insert("tipo_examen", titulo.into());
            d.insert("examenes", titulo.into());
            d.insert("profesional", autor.clone());
            d.insert(
                if codigo == "011" {
                    "resultado"
                } else {
                    "resultados"
                },
                juntar(&[
                    nota,
                    informe("prueba"),
                    informe("resultado"),
                    informe("unidad"),
                    informe("intervalo"),
                    informe("estudio_realizado"),
                    informe("hallazgos"),
                    informe("conclusiones"),
                ]),
            );
        }
        "021" | "120" => {
            d.insert("fecha_hora", campo("momento").into());
            d.insert("pendientes", campo("pendientes").into());
            if o.informe.is_some() {
                d.insert("intervenciones", nota.into());
                d.insert("responsable", autor.clone());
            }
            d.insert(
                "adicional",
                juntar(&[
                    &format!("Indicación · {} · {} · {titulo}", o.fecha, o.autor),
                    detalle,
                    campo("categoria"),
                    campo("turno"),
                ]),
            );
        }
        "033" => {
            d.insert("motivo", juntar(&[titulo, detalle]));
            d.insert("odontograma", juntar(&[campo("pieza"), campo("hallazgo")]));
            d.insert("evolucion", nota.into());
        }
        _ => {}
    }
    d
}

pub(super) struct Lienzo {
    pub bytes: Vec<u8>,
    alto: f32,
    capa: bool,
}
impl Lienzo {
    pub fn nuevo(alto: f32, capa: bool) -> Self {
        Self {
            bytes: Vec::new(),
            alto,
            capa,
        }
    }
    pub fn caja(&mut self, x: f32, y: f32, w: f32, h: f32, color: &str, borde: bool) {
        let op = if borde { "B" } else { "f" };
        let color = if color == "1" { "1 1 1" } else { color };
        writeln!(
            self.bytes,
            "{color} rg 0.32 G 0.6 w {x:.2} {:.2} {w:.2} {h:.2} re {op}",
            self.alto - y - h
        )
        .unwrap();
    }
    pub fn texto(&mut self, x: f32, y: f32, tam: f32, negrita: bool, s: &str) {
        if s.is_empty() {
            return;
        }
        let fuente = match (self.capa, negrita) {
            (true, true) => "AN",
            (true, false) => "AT",
            (false, true) => "F2",
            _ => "F1",
        };
        write!(
            self.bytes,
            "0 g BT /{fuente} {tam:.2} Tf {x:.2} {:.2} Td ",
            self.alto - y
        )
        .unwrap();
        literal(
            &mut self.bytes,
            &s.chars().map(win_ansi).collect::<Vec<_>>(),
        );
        self.bytes.extend_from_slice(b" Tj ET\n");
    }
    pub fn linea(&mut self, x: f32, y: f32, w: f32, tam: f32, s: &str) {
        if s.is_empty() {
            return;
        }
        let mut fuente = tam;
        while fuente > 4. && envolver(s, w, fuente).len() > 1 {
            fuente -= 0.25;
        }
        let renglones = envolver(s, w, fuente);
        if renglones.len() > 1 {
            let mut corto = renglones[0].clone();
            corto.pop();
            corto.pop();
            corto.push_str("...");
            self.texto(x, y, fuente, false, &corto);
        } else {
            self.texto(x, y, fuente, false, s);
        }
    }
    fn banda(&mut self, y: f32, titulo: &str) {
        self.caja(IZQ, y, ANCHO, 14., LILA, true);
        self.texto(IZQ + 2., y + 9.7, 6.5, true, titulo);
    }
    fn fila(&mut self, y: f32, datos: &[(&str, &str, f32)]) {
        let mut x = IZQ;
        for &(etiqueta, valor, w) in datos {
            self.caja(x, y, w, 12.8, VERDE, true);
            self.texto(x + 2., y + 8.5, 5.4, false, etiqueta);
            self.caja(x, y + 12.8, w, 17.4, "1", true);
            self.linea(x + 3., y + 24., w - 6., 7.4, valor);
            x += w;
        }
    }
    fn encabezado(p: &Paciente, registro: &str, clave: &str) -> Self {
        let mut l = Self::nuevo(842., false);
        l.linea(IZQ + 2., 44., ANCHO - 4., 9., &p.empresa);
        l.banda(64., "A. DATOS DEL USUARIO / PACIENTE");
        let [ap1, ap2, n1, n2] = &p.partes;
        l.fila(
            78.,
            &[
                ("PRIMER APELLIDO", ap1, 137.25),
                ("SEGUNDO APELLIDO", ap2, 137.25),
                ("PRIMER NOMBRE", n1, 137.25),
                ("SEGUNDO NOMBRE", n2, 137.25),
            ],
        );
        l.fila(
            108.2,
            &[
                (
                    "IDENTIFICACIÓN / HISTORIA CLÍNICA",
                    &p.identificacion,
                    274.5,
                ),
                (
                    "EPISODIO",
                    &p.estancia.unwrap_or_default().to_string(),
                    137.25,
                ),
                ("REGISTRO", registro, 137.25),
            ],
        );
        if clave == "078" {
            l.texto(
                IZQ,
                148.,
                6.4,
                true,
                "REFERENCIA HISTÓRICA · Para evaluación médica ocupacional consultar 123 / FEMO.",
            );
        }
        l
    }
}

fn imprimir(
    hojas: &mut Vec<Vec<u8>>,
    p: &Paciente,
    f: &Value,
    d: &Campos,
    codigo: &str,
) -> Option<()> {
    let valor = |k: &str| d.get(k).map(String::as_str).unwrap_or_default();
    let fecha = valor("fecha");
    let registro = if fecha.is_empty() {
        format!("Ingreso · {}", p.ingreso)
    } else if valor("estado").is_empty() {
        fecha.to_owned()
    } else {
        format!("{fecha} · {}", valor("estado"))
    };
    let nueva = || Lienzo::encabezado(p, &registro, codigo);
    let mut l = nueva();
    let cerrar = |hoja: &mut Lienzo, n: usize| {
        hoja.texto(IZQ, 831., 6.4, true, f["pie"].as_str().unwrap_or_default());
        let titulo = format!("{} ({n})", f["nombre"].as_str().unwrap_or_default());
        hoja.linea(280., 831., 292., 6.5, &titulo);
        std::mem::take(&mut hoja.bytes)
    };
    let mut y = 153.;
    let mut filas: Vec<(&str, Vec<(&str, &str)>, f32)> = Vec::new();
    for sec in f["secciones"].as_array()? {
        for (i, fila) in sec[1].as_array()?.iter().enumerate() {
            let celdas = fila
                .as_array()?
                .iter()
                .skip(1)
                .map(|par| Some((par[1].as_str()?, valor(par[0].as_str()?))))
                .collect::<Option<Vec<_>>>()?;
            filas.push((
                if i == 0 { sec[0].as_str()? } else { "" },
                celdas,
                fila[0].as_f64()? as f32,
            ));
        }
    }
    if !valor("adicional").is_empty() {
        filas.push((
            "INFORMACIÓN DEL REGISTRO DE ORIGEN",
            vec![("Detalle", valor("adicional"))],
            30.,
        ));
    }
    for (titulo, celdas, minimo) in filas {
        let w = ANCHO / celdas.len() as f32;
        let textos: Vec<_> = celdas
            .iter()
            .map(|(_, v)| envolver(v, w - 8., 7.5))
            .collect();
        let total = textos.iter().map(Vec::len).max()?;
        for desde in (0..total).step_by(48) {
            let n = (total - desde).min(48);
            let h = minimo.max(15. + 10. * n as f32);
            if y + h + 14. > 810. {
                hojas.push(cerrar(&mut l, hojas.len() + 1));
                l = nueva();
                y = 153.;
            }
            if !titulo.is_empty() {
                l.banda(y, titulo);
                y += 14.;
            }
            for (i, (etiqueta, _)) in celdas.iter().enumerate() {
                let x = IZQ + w * i as f32;
                l.caja(x, y, w, h - 3., "1", true);
                l.texto(x + 2., y + 7., 5.4, false, etiqueta);
                for (j, t) in textos[i].iter().skip(desde).take(n).enumerate() {
                    l.texto(x + 3., y + 17. + j as f32 * 10., 7.5, false, t);
                }
            }
            y += h;
        }
    }
    if y + 132. > 814. {
        hojas.push(cerrar(&mut l, hojas.len() + 1));
        l = nueva();
        y = 153.;
    }
    l.banda(y, "DATOS DEL PROFESIONAL RESPONSABLE");
    y += 14.;
    let (dia, hora) = fecha.split_once([' ', 'T']).unwrap_or((fecha, ""));
    l.fila(
        y,
        &[
            ("FECHA", dia, 91.5),
            ("HORA", hora.get(..5).unwrap_or(hora), 91.5),
            ("NOMBRES Y APELLIDOS", valor("autor"), 366.),
        ],
    );
    y += 30.2;
    let mut x = IZQ;
    for (etiqueta, w) in [
        ("DOCUMENTO DE IDENTIFICACIÓN", 137.25),
        ("FIRMA", 183.),
        ("SELLO", 228.75),
    ] {
        l.caja(x, y, w, 20., VERDE, true);
        l.texto(x + 3., y + 12., 5.4, true, etiqueta);
        l.caja(x, y + 20., w, 60., "1", true);
        x += w;
    }
    hojas.push(cerrar(&mut l, hojas.len() + 1));
    Some(())
}
