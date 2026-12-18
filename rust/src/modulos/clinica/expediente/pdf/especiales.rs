//! Modelos con anverso/reverso, gráficos o cuadriculados propios de cada servicio.
//! Cotas en puntos desde el borde superior izquierdo del original.
use super::super::msp::Modelo;
use super::{Contenido, Paciente, agrupar_registros, borja::Lienzo, envolver, paginas, plantilla};

pub(super) fn imprimir(m: &Modelo, p: &Paciente, c: &Contenido) -> Option<Vec<u8>> {
    let (cantidad, altura, ancho) = match m.codigo {
        "113" | "114" => (5, 842., 1191.),
        "115" => (4, 842., 1191.),
        "018A" | "019" => (2, 595., 842.),
        "FEMO-CERTIFICADO" => (1, 595., 842.),
        "003" | "HFBC-CQX-001" => (2, 792., 612.),
        "005" => (1, 1008., 612.),
        "058A" | "123" => (3, 842., 595.),
        "FEMO-CONFIDENCIALIDAD" => (4, 842., 595.),
        "001" | "006" | "017" | "018" | "020" | "022" | "024" | "052" | "058" | "119" | "122"
        | "CLAVES-OBSTETRICAS" | "FEMO-AUTORIZACION" => (2, 842., 595.),
        "016A" | "016B" | "016C" | "118" | "DNCSS-MSP-003" | "SCORE-MAMA" | "TISS-28" => {
            (1, 842., 595.)
        }
        _ => return None,
    };
    let mut hojas = Vec::new();
    let mut nueva = |indice: usize, mut l: Lienzo| {
        // La franja se imprime fuera del contenido del modelo, también en los reversos.
        l.bytes.extend_from_slice(b"Q\n");
        let id = p.estancia.unwrap_or_default();
        l.linea(
            16.,
            altura - 4.,
            ancho - 30.,
            6.4,
            &format!(
                "{}  |  {} {}  |  HC {}  |  Estancia {id}  |  Ingreso {}  |  {}  |  Hoja {}",
                p.empresa,
                p.apellidos,
                p.nombres,
                p.identificacion,
                p.ingreso,
                m.codigo,
                hojas.len() + 1
            ),
        );
        hojas.push((indice, l.bytes));
    };
    let hoja = |i: usize| {
        let mut l = Lienzo::nuevo(altura, true);
        filiacion(&mut l, m.codigo, i, p);
        l
    };
    if m.codigo == "005" {
        for l in evolucion(c, || hoja(0)) {
            nueva(0, l);
        }
    } else if m.codigo == "022" {
        let mut tomas = administraciones(c);
        tomas.sort_by(|a, b| a.1.cmp(&b.1));
        let dia = |toma: &(String, String, String)| {
            toma.1
                .split_once(['T', ' '])
                .map_or(String::new(), |(d, _)| d.to_owned())
        };
        let mut pagina = 0;
        // Una fecha por página. Nunca trasladar la hora del asiento a la hora de administración.
        for grupo in tomas.chunk_by(|a, b| dia(a) == dia(b)) {
            for lote in grupo.chunks(6) {
                let indice = pagina.min(1);
                let mut l = hoja(indice);
                let inicio = if indice == 0 { 192. } else { 150. };
                l.linea(134., inicio - 18., 104., 6.5, &dia(&lote[0]));
                for (r, (medicamento, fecha, autor)) in lote.iter().enumerate() {
                    let y = inicio + 81. * r as f32;
                    let hora = fecha
                        .split_once(['T', ' '])
                        .map_or(fecha.as_str(), |(_, h)| h);
                    l.bloque(23., y + 2., 104., 72., medicamento);
                    l.linea(133., y + 7., 24., 6.5, hora.get(..5).unwrap_or(hora));
                    l.linea(162., y + 7., 77., 6.5, autor);
                }
                nueva(indice, l);
                pagina += 1;
            }
        }
        for i in pagina..2 {
            nueva(i, hoja(i));
        }
    } else if matches!(m.codigo, "003" | "017" | "118") {
        for orden in 0..c.ordenes.len().max(1) {
            for i in 0..cantidad {
                let mut l = hoja(i);
                if let Some(o) = c.ordenes.get(orden) {
                    solicitud(&mut l, m.codigo, i, o);
                }
                nueva(i, l);
            }
        }
    } else {
        for i in 0..cantidad {
            let mut l = hoja(i);
            match m.codigo {
                "001" if i == 1 => {
                    l.linea(44., 111., 30., 5., p.ingreso.get(..10).unwrap_or_default());
                    if let Some(b) = c.bloques.iter().find(|b| b.titulo == "Egreso") {
                        l.linea(44., 119., 30., 5., b.fecha.get(..10).unwrap_or_default());
                    }
                }
                "006" => epicrisis(&mut l, c, i),
                "020" => constantes(&mut l, c, i),
                "018" if i == 1 => {
                    let planes = c
                        .bloques
                        .iter()
                        .flat_map(|b| &b.filas)
                        .filter(|(k, _)| k == "plan")
                        .map(|(_, v)| v.as_str())
                        .collect::<Vec<_>>();
                    if planes.len() == 1 {
                        l.bloque(26., 444., 540., 42., planes[0]);
                    }
                }
                _ => {}
            }
            nueva(i, l);
        }
    }
    let anexos = if m.codigo == "005" || c.bloques.is_empty() {
        vec![]
    } else {
        paginas(m.codigo, "Anexo de registros del episodio", p, c)
    };
    plantilla::componer(m, hojas, anexos)
}

impl Lienzo {
    fn bloque(&mut self, x: f32, y: f32, w: f32, h: f32, valor: &str) {
        let lineas = envolver(valor, w, 7.);
        let max = (h / 9.) as usize;
        for (i, linea) in lineas.iter().take(max).enumerate() {
            let texto = if i + 1 == max && lineas.len() > max {
                "Ver anexo"
            } else {
                linea
            };
            self.texto(x, y + 7. + 9. * i as f32, 7., false, texto);
        }
    }
    fn reemplazar(&mut self, x: f32, y: f32, w: f32, h: f32, valor: &str) {
        self.caja(x, y, w, h, "1", false);
        self.linea(x + 1., y + h * 0.75, w - 2., (h * 0.65).min(8.), valor);
    }
}

fn filiacion(l: &mut Lienzo, k: &str, i: usize, p: &Paciente) {
    let hc = &p.identificacion;
    let empresa = &p.empresa;
    let [a, b, n, s] = &p.partes;
    let nombre = format!("{} {}", p.apellidos, p.nombres);
    let edades = p.edad.split_once(' ').unwrap_or(("", ""));
    let sexo = &p.sexo;
    let edad = &p.edad;
    let datos = [a, b, n, s, sexo, edad];
    let nombres = |l: &mut Lienzo, xs: &[f32], y: f32, tam: f32| {
        for (ancho, dato) in xs.windows(2).zip(datos) {
            l.linea(ancho[0] + 2., y, ancho[1] - ancho[0] - 4., tam, dato);
        }
    };
    if i != 0 {
        match (k, i) {
            ("003", 1) => {
                l.linea(45., 74., 147., 7., a);
                l.linea(199., 74., 96., 7., n);
                l.linea(325., 74., 166., 7., hc);
            }
            ("006", 1) => {
                l.linea(19., 55., 94., 7., a);
                l.linea(119., 55., 86., 7., n);
                l.linea(213., 55., 39., 7., edad);
                l.linea(261., 55., 192., 7., hc);
            }
            ("020", 1) => {
                l.caja(281., 381., 15., 9., "1", false);
                l.caja(559., 381., 15., 9., "1", false);
                l.reemplazar(21., 29., 551., 26., empresa);
                l.linea(115., 94., 180., 6.7, &nombre);
                l.linea(393., 94., 85., 6.7, hc);
            }
            ("022", 1) => {
                l.linea(23., 60., 104., 6.5, a);
                l.linea(134., 60., 104., 6.5, n);
                l.linea(245., 60., 104., 6.5, edad);
                l.linea(356., 60., 105., 6.5, hc);
            }
            _ => {}
        }
        return;
    }
    match k {
        "001" => {
            l.reemplazar(11., 22., 550., 25., empresa);
            l.caja(10., 110., 116., 12., "1", false);
            l.linea(132., 119., 128., 7., empresa);
            l.linea(325., 119., 156., 7., hc);
            l.linea(12., 162., 184., 7., p.ingreso.get(..10).unwrap_or_default());
            l.linea(207., 162., 376., 7., &p.admisionista);
            nombres(l, &[8., 127., 208., 283., 396.], 216., 7.);
            l.linea(90., 242., 33., 7., sexo);
            l.linea(130., 242., 116., 7., &p.contacto[0]);
            l.linea(253., 242., 139., 7., &p.contacto[1]);
            l.linea(12., 281., 145., 7., &p.nacimiento);
            l.linea(341., 281., 50., 7., edades.0);
            l.caja(555., 272., 15., 11., "1", false);
            for (cond, x) in [("H", 416.), ("D", 462.), ("M", 507.), ("A", 561.)] {
                if edades.1 == cond {
                    l.texto(x, 281., 7., true, "X");
                }
            }
            l.linea(90., 307., 68., 6., &p.contacto[2]);
            l.linea(165., 307., 115., 6., &p.contacto[3]);
            l.linea(91., 333., 155., 6., &p.contacto[4]);
        }
        "003" => {
            l.linea(230., 74., 125., 7., empresa);
            l.linea(365., 74., 122., 7., hc);
            nombres(l, &[23., 197., 310., 383., 475., 493., 529.], 111., 7.);
        }
        "005" => {
            l.reemplazar(15., 21., 580., 31., empresa);
            l.reemplazar(16., 116., 112., 17., "");
            l.linea(192., 128., 110., 7., empresa);
            l.linea(310., 128., 136., 7., hc);
            nombres(l, &[14., 130., 218., 306., 393., 452., 481.], 181., 7.5);
        }
        "006" => {
            l.reemplazar(15., 29., 563., 25., empresa);
            for (x, w, v) in [
                (17., 98., ""),
                (118., 93., ""),
                (215., 116., empresa.as_str()),
                (335., 131., hc.as_str()),
                (471., 72., ""),
            ] {
                l.reemplazar(x, 103., w, 11., v);
            }
            nombres(l, &[16., 116., 191., 264., 334., 401., 469.], 155., 7.);
        }
        "017" => {
            l.reemplazar(23., 22., 540., 24., empresa);
            l.reemplazar(24., 81., 111., 14., "");
            l.reemplazar(208., 81., 134., 14., empresa);
            l.linea(347., 92., 130., 7., hc);
            nombres(l, &[23., 138., 229., 321., 412., 458., 503.], 119., 7.);
            l.caja(23., 127., 549., 11., "1", false);
        }
        "018" | "018A" | "019" => {
            let (xs, y, tam, x, y0, w, h) = match k {
                "018A" => (
                    [7., 145., 284., 422., 560., 629., 698.],
                    90.,
                    4.8,
                    215.,
                    62.5,
                    205.,
                    5.5,
                ),
                "019" => (
                    [23., 156., 289., 422., 554., 620., 687.],
                    104.,
                    5.,
                    223.,
                    72.5,
                    197.,
                    6.,
                ),
                _ => (
                    [23., 115., 206., 298., 390., 435., 481.],
                    165.,
                    7.,
                    162.,
                    103.,
                    134.,
                    14.,
                ),
            };
            if k == "018" {
                l.caja(22., 60., 551., 19., "1", false);
                l.caja(24., 103., 89., 14., "1", false);
                l.caja(23., 63., 549., 16., "0.816 0.8 1", true);
                l.texto(
                    26.,
                    73.,
                    6.5,
                    true,
                    "A. DATOS DEL ESTABLECIMIENTO Y USUARIO / PACIENTE",
                );
            } else if k == "018A" {
                l.reemplazar(7., 20., 450., 24., empresa);
                l.caja(8., 62.5, 135., 5.5, "1", false);
            } else {
                l.reemplazar(23., 27., 427., 27., empresa);
                l.caja(24., 72.5, 130., 6., "1", false);
            }
            l.reemplazar(x, y0, w, h, empresa);
            l.linea(x + w + 4., y0 + h - 1., w, tam, hc);
            nombres(l, &xs, y, tam);
        }
        "020" => {
            l.reemplazar(21., 29., 551., 26., empresa);
            l.reemplazar(21., 99., 136., 18., "");
            l.reemplazar(230., 99., 135., 18., empresa);
            l.linea(369., 111., 65., 6., hc);
            nombres(l, &[20., 89., 159., 228., 298., 367., 437.], 145., 7.);
            for (x, w) in [(145., 58.), (330., 58.), (515., 58.)] {
                l.caja(x, 588., w, 20., "1", false);
            }
        }
        "022" => {
            l.linea(184., 64., 134., 7., empresa);
            l.linea(323., 64., 133., 7., hc);
            nombres(l, &[20., 113., 205., 298., 390., 437., 482.], 101., 6.);
        }
        "024" => {
            l.reemplazar(28., 27., 540., 23., empresa);
            l.reemplazar(139., 85., 176., 13., empresa);
            l.linea(32., 149., 115., 7., a);
            l.linea(153., 149., 115., 7., b);
            l.linea(275., 149., 230., 7., &p.nombres);
            l.linea(516., 149., 47., 7., edad);
        }
        "113" | "114" | "115" => {
            l.linea(222., 44., 180., 6., empresa);
            l.linea(600., 44., 177., 6., hc);
            l.linea(976., 44., 178., 6., a);
            for (j, v) in [b, n, s, edad, sexo].iter().enumerate() {
                l.linea(32. + j as f32 * 189., 69., 180., 7., v);
            }
        }
        "118" => {
            l.reemplazar(24., 93., 135., 10., "");
            l.linea(210., 101., 130., 6., empresa);
            l.linea(346., 101., 130., 6., hc);
            nombres(l, &[23., 115., 206., 297., 389., 435., 481.], 124., 6.);
        }
        "119" => {
            l.caja(299., 141., 134., 9., "1", false);
            l.reemplazar(23., 27., 540., 25., empresa);
            l.linea(25., 129., 106., 6., hc);
            nombres(l, &[133., 243., 353., 463., 572.], 129., 6.);
            l.linea(26., 149., 130., 6., sexo);
            l.linea(165., 149., 126., 6., edades.0);
            l.linea(302., 149., 126., 6., edades.1);
        }
        "122" => {
            l.reemplazar(23., 27., 540., 25., empresa);
            l.reemplazar(24., 92., 271., 12., empresa);
            l.linea(439., 101., 128., 7., hc);
            nombres(l, &[23., 161., 298., 435., 572.], 130., 7.);
            l.linea(26., 159., 130., 7., sexo);
            l.linea(164., 159., 130., 7., edad);
        }
        "052" => {
            l.linea(197., 67., 123., 7., empresa);
            l.linea(330., 67., 138., 7., hc);
            nombres(l, &[4., 151., 280., 410., 522., 557.], 126., 7.);
            if edades.1 == "A" {
                l.linea(560., 126., 29., 7., edades.0);
            }
        }
        "058" => {
            l.linea(162., 66., 111., 7., empresa);
            l.linea(328., 66., 136., 7., hc);
            nombres(l, &[40., 159., 270., 365., 460.], 126., 7.);
        }
        "058A" => {
            l.linea(195., 34., 108., 7., empresa);
            l.linea(308., 34., 116., 7., hc);
            nombres(l, &[3., 131., 283., 396., 517., 547.], 56., 6.);
        }
        "016A" => {
            l.linea(169., 37., 131., 6., empresa);
            l.linea(309., 37., 106., 6., hc);
            nombres(l, &[6., 138., 264., 376., 470., 497., 523.], 64., 6.);
        }
        "016B" | "016C" => {
            l.linea(60., 35., 109., 6., a);
            l.linea(175., 35., 119., 6., n);
            l.linea(333., 35., 121., 6., hc);
        }
        "123" => {
            nombres(l, &[20., 176., 352., 473., 575.], 130., 6.);
        }
        "FEMO-CERTIFICADO" => {
            nombres(l, &[52., 219., 353., 470., 565.], 133., 7.);
        }
        "HFBC-CQX-001" => {
            l.linea(184., 54., 247., 6., &nombre);
            l.linea(48., 57., 41., 5., hc);
        }
        "DNCSS-MSP-003" => {
            l.caja(25., 17., 545., 97., "1", false);
            l.texto(
                69.,
                51.,
                10.,
                true,
                "LISTA DE VERIFICACIÓN DE CIRUGÍA SEGURA",
            );
            l.linea(69., 70., 455., 9., empresa);
            l.linea(69., 88., 455., 8., &format!("{nombre} · HC {hc}"));
        }
        "TISS-28" => {
            l.linea(26., 125., 258., 7., &nombre);
            l.linea(303., 125., 254., 7., hc);
        }
        // Actas, listas de verificación y acuerdos sin casillero de paciente.
        _ => {}
    }
}

fn solicitud(l: &mut Lienzo, k: &str, i: usize, o: &super::Orden) {
    let titulo = o.datos["titulo"].as_str().unwrap_or("");
    let campos = &o.datos["campos"];
    match (k, i) {
        ("003", 0) => l.bloque(39., 151., 287., 22., titulo),
        ("003", 1) => l.bloque(
            50.,
            503.,
            208.,
            30.,
            campos["diagnostico"].as_str().unwrap_or(""),
        ),
        ("017", 0) => {
            if let Some((_, _, _, v)) = &o.informe {
                l.bloque(
                    121.,
                    251.,
                    440.,
                    21.,
                    v["procedimiento"].as_str().unwrap_or(""),
                );
                l.bloque(184., 441., 374., 26., v["hallazgos"].as_str().unwrap_or(""));
            }
        }
        ("017", 1) => {
            if let Some((fecha, autor, _, v)) = &o.informe {
                l.bloque(26., 34., 540., 31., v["incidentes"].as_str().unwrap_or(""));
                let (dia, hora) = fecha.split_once(' ').unwrap_or((fecha, ""));
                l.linea(26., 329., 83., 7., dia);
                l.linea(118., 329., 81., 7., hora);
                l.linea(210., 329., 355., 7., autor);
            }
        }
        _ => {}
    }
}

fn epicrisis(l: &mut Lienzo, c: &Contenido, i: usize) {
    for b in &c.bloques {
        let Some((_, valor)) = b
            .filas
            .iter()
            .find(|(e, _)| e.is_empty() || e == "Registro clínico")
        else {
            continue;
        };
        match (i, b.titulo.as_str()) {
            (0, "B. Resumen del cuadro clínico") => l.bloque(20., 175., 554., 142., valor),
            (0, "C. Evolución y complicaciones") => l.bloque(20., 357., 273., 25., valor),
            (0, "D. Hallazgos relevantes de exámenes") => l.bloque(75., 403., 500., 43., valor),
            (1, "E. Tratamiento y procedimientos terapéuticos") => {
                l.bloque(20., 74., 554., 73., valor)
            }
            (1, "F. Indicaciones de alta") => l.bloque(20., 173., 554., 32., valor),
            (1, "G. Diagnósticos de egreso") => {
                // El renglón superior del reverso está reservado a causa externa.
                l.caja(16., 299., 564., 9., "1", true);
                l.linea(
                    20.,
                    306.,
                    556.,
                    6.,
                    &format!("Diagnósticos · {}", valor.replace('\n', " · ")),
                );
            }
            (1, "H. Condición de alta o egreso") => l.linea(71., 257., 170., 6.5, valor),
            _ => {}
        }
    }
}

fn constantes(l: &mut Lienzo, c: &Contenido, i: usize) {
    if i != 0 {
        if let Some((_, a, b)) = &c.balance {
            l.linea(238., 389., 56., 6.5, &a.to_string());
            l.linea(513., 389., 56., 6.5, &b.to_string());
        }
        return;
    }
    for (j, b) in c
        .bloques
        .iter()
        .filter(|b| b.titulo == "Mediciones de triaje")
        .take(21)
        .enumerate()
    {
        let x = 47. + 25.2 * j as f32;
        for (nombre, valor) in &b.filas {
            match nombre.as_str() {
                "Presión arterial (mmHg)" => {
                    if let Some((s, d)) = valor.split_once('/') {
                        l.linea(x, 423., 21., 6., s);
                        l.linea(x, 466., 21., 6., d);
                    }
                }
                "Frecuencia cardíaca (lpm)" => l.linea(x, 303., 21., 6., valor),
                "Frecuencia respiratoria (rpm)" => l.linea(x, 358., 21., 6., valor),
                "Temperatura (°C)" => l.linea(x, 326., 21., 6., valor),
                "Saturación de oxígeno (%)" => l.linea(x, 393., 21., 6., valor),
                "Hora de toma" => {
                    let (dia, hora) = valor.split_once([' ', 'T']).unwrap_or(("", valor));
                    l.linea(x, 184., 21., 5., dia);
                    l.linea(x, 282., 21., 6., hora);
                }
                _ => {}
            }
        }
    }
    if let Some((fecha, a, b)) = &c.balance {
        l.linea(145., 603., 55., 7., &a.to_string());
        l.linea(331., 603., 54., 7., &b.to_string());
        l.linea(516., 603., 55., 7., &(a - b).to_string());
        l.linea(425., 569., 145., 6., &format!("Balance del {fecha}"));
    }
}

fn administraciones(c: &Contenido) -> Vec<(String, String, String)> {
    let mut filas: Vec<(String, String, String)> = Vec::new();
    for bloque in &c.bloques {
        if !bloque.fecha.is_empty() {
            let autor = bloque
                .filas
                .iter()
                .find(|(e, _)| e == "Profesional y fecha")
                .and_then(|(_, v)| v.rsplit_once(" · "))
                .map_or("", |(a, _)| a);
            filas.push((bloque.titulo.clone(), String::new(), autor.into()));
        } else if bloque.titulo == "Administración registrada"
            && let Some((texto, hora, _)) = filas.last_mut()
        {
            for (e, v) in &bloque.filas {
                if e == "Fecha y hora de administración" {
                    *hora = v.clone();
                } else if matches!(e.as_str(), "Dosis y unidad" | "Vía") {
                    texto.push('\n');
                    texto.push_str(v);
                }
            }
        }
    }
    filas
}

fn evolucion(c: &Contenido, nueva: impl Fn() -> Lienzo) -> Vec<Lienzo> {
    let mut registros = std::collections::BTreeMap::new();
    for columna in [false, true] {
        for (fecha, valor) in agrupar_registros(c, columna) {
            let par = registros
                .entry(fecha)
                .or_insert_with(|| [String::new(), String::new()]);
            let texto = &mut par[columna as usize];
            if !texto.is_empty() {
                texto.push('\n');
            }
            texto.push_str(&valor);
        }
    }
    let mut hoja = nueva();
    let mut hojas = Vec::new();
    let mut y = 275.;
    for (fecha, [nota, prescripcion]) in registros {
        let (dia, hora) = fecha.split_once([' ', 'T']).unwrap_or((fecha, ""));
        let nota = envolver(&nota, 235., 8.);
        let receta = envolver(&prescripcion, 247., 8.);
        let mut pos = 0;
        let total = nota.len().max(receta.len());
        while pos < total {
            if y > 576. {
                hojas.push(hoja);
                hoja = nueva();
                y = 275.;
            }
            hoja.linea(16., y, 43., 6.2, dia);
            hoja.linea(63., y, 24., 6.2, hora.get(..5).unwrap_or(hora));
            while pos < total && y <= 576. {
                if let Some(t) = nota.get(pos) {
                    hoja.texto(94., y, 8., false, t);
                }
                if let Some(t) = receta.get(pos) {
                    hoja.texto(345., y, 8., false, t);
                }
                y += 10.;
                pos += 1;
            }
            y += 5.;
        }
    }
    hojas.push(hoja);
    hojas
}
