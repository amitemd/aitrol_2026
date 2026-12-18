//! Revisión incremental de los PDF internos del catálogo. Sólo admite los modelos
//! versionados (xref clásico, páginas directas y un flujo por hoja), nunca adjuntos.
use std::io::Write;

use super::super::msp::Modelo;

struct Original<'a> {
    bytes: &'a [u8],
    xref: usize,
    offsets: Vec<usize>,
    hojas: Vec<usize>,
}

fn referencia(objeto: &str, clave: &str) -> Option<usize> {
    let (_, valor) = objeto.split_once(clave)?;
    valor.split_whitespace().next()?.parse().ok()
}

impl<'a> Original<'a> {
    fn leer(modelo: &'a Modelo) -> Option<Self> {
        let bytes = modelo.contenido;
        let marca = bytes.windows(9).rposition(|s| s == b"startxref")?;
        let xref = referencia(std::str::from_utf8(&bytes[marca..]).ok()?, "startxref")?;
        let (tabla, trailer) = std::str::from_utf8(bytes.get(xref..)?)
            .ok()?
            .split_once("trailer")?;
        let mut filas = tabla.lines();
        if filas.next()? != "xref" {
            return None;
        }
        let total = referencia(trailer, "/Size ")?;
        if filas.next()?.trim() != format!("0 {total}") {
            return None;
        }
        let offsets = filas
            .take(total)
            .map(|s| s.get(..10)?.parse().ok())
            .collect::<Option<Vec<usize>>>()?;
        if offsets.len() != total {
            return None;
        }
        let mut original = Self {
            bytes,
            xref,
            offsets,
            hojas: vec![],
        };
        let catalogo = original.objeto(referencia(trailer, "/Root ")?)?;
        let paginas = original.objeto(referencia(catalogo, "/Pages ")?)?;
        let hijos = paginas
            .split_once("/Kids")?
            .1
            .split_once('[')?
            .1
            .split_once(']')?
            .0;
        let ids: Vec<_> = hijos
            .split_whitespace()
            .step_by(3)
            .map(str::parse::<usize>)
            .collect::<Result<_, _>>()
            .ok()?;
        if ids.len() != referencia(paginas, "/Count ")? || ids.is_empty() {
            return None;
        }
        original.hojas = ids;
        Some(original)
    }

    fn objeto(&self, id: usize) -> Option<&'a str> {
        let inicio = *self.offsets.get(id)?;
        let datos = self.bytes.get(inicio..)?;
        let fin = datos.windows(6).position(|s| s == b"endobj")?;
        std::str::from_utf8(&datos[..fin])
            .ok()?
            .strip_prefix(&format!("{id} 0 obj"))
    }

    fn pagina(&self, indice: usize, raiz: usize, capa: usize) -> Option<String> {
        let original = self.objeto(*self.hojas.get(indice)?)?;
        let padre = referencia(original, "/Parent ")?;
        let flujo = referencia(original, "/Contents ")?;
        let mut hoja = original
            .replace(
                &format!("/Parent {padre} 0 R"),
                &format!("/Parent {raiz} 0 R"),
            )
            .replace(
                &format!("/Contents {flujo} 0 R"),
                &format!("/Contents [{} 0 R {flujo} 0 R {capa} 0 R]", raiz + 3),
            );
        if !hoja.contains("/Resources <<") {
            let id = referencia(&hoja, "/Resources ")?;
            hoja = hoja.replace(
                &format!("/Resources {id} 0 R"),
                &format!("/Resources {}", self.objeto(id)?.trim()),
            );
        }
        let fuentes = format!("/AT {} 0 R /AN {} 0 R", raiz + 1, raiz + 2);
        Some(if hoja.contains("/Font <<") {
            hoja.replacen("/Font <<", &format!("/Font << {fuentes} "), 1)
        } else {
            hoja.replacen(
                "/Resources <<",
                &format!("/Resources << /Font << {fuentes} >> "),
                1,
            )
        })
    }
}

pub(super) fn componer(
    modelo: &Modelo,
    capas: Vec<(usize, Vec<u8>)>,
    anexos: Vec<Vec<u8>>,
) -> Option<Vec<u8>> {
    let original = Original::leer(modelo)?;
    let inicio = original.offsets.len();
    let raiz = inicio + 1;
    let cantidad = capas.len() + anexos.len();
    let hijos = (0..cantidad)
        .map(|i| format!("{} 0 R", inicio + 5 + 2 * i))
        .collect::<Vec<_>>()
        .join(" ");
    let mut pdf = original.bytes.to_vec();
    pdf.push(b'\n');
    let mut posiciones = Vec::new();
    let mut agregar = |datos: &[u8]| {
        let id = inicio + posiciones.len();
        posiciones.push(pdf.len());
        writeln!(pdf, "{id} 0 obj").unwrap();
        pdf.extend_from_slice(datos);
        pdf.extend_from_slice(b"\nendobj\n");
    };
    agregar(format!("<< /Type /Catalog /Pages {raiz} 0 R >>").as_bytes());
    agregar(format!("<< /Type /Pages /Count {cantidad} /Kids [{hijos}] >>").as_bytes());
    for nombre in ["Helvetica", "Helvetica-Bold"] {
        agregar(
            format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{nombre} /Encoding /WinAnsiEncoding >>"
            )
            .as_bytes(),
        );
    }
    // Aislar la matriz de transformación y el recorte que usa la plantilla.
    let matriz = "q 0.975 0 0 0.975 7 13 cm\n";
    agregar(format!("<< /Length {} >>\nstream\n{matriz}endstream", matriz.len()).as_bytes());
    let hojas = capas
        .into_iter()
        .map(|(id, datos)| (Some(id), datos))
        .chain(anexos.into_iter().map(|datos| (None, datos)));
    for (i, (id, datos)) in hojas.enumerate() {
        let capa = inicio + 6 + 2 * i;
        let pagina = if let Some(id) = id {
            original.pagina(id, raiz, capa)?
        } else {
            format!(
                "<< /Type /Page /Parent {raiz} 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 {} 0 R /F2 {} 0 R >> >> /Contents {capa} 0 R >>",
                raiz + 1,
                raiz + 2
            )
        };
        agregar(pagina.as_bytes());
        let prefijo = if id.is_some() {
            "\nQ\nq 0.975 0 0 0.975 7 13 cm\n"
        } else {
            ""
        };
        let mut flujo = format!(
            "<< /Length {} >>\nstream\n{prefijo}",
            datos.len() + prefijo.len()
        )
        .into_bytes();
        flujo.extend_from_slice(&datos);
        flujo.extend_from_slice(b"\nendstream");
        agregar(&flujo);
    }
    let xref = pdf.len();
    let total = inicio + posiciones.len();
    writeln!(pdf, "xref\n{inicio} {}", posiciones.len()).unwrap();
    for pos in posiciones {
        writeln!(pdf, "{pos:010} 00000 n ").unwrap();
    }
    writeln!(
        pdf,
        "trailer\n<< /Size {total} /Root {inicio} 0 R /Prev {} >>\nstartxref\n{xref}\n%%EOF",
        original.xref
    )
    .unwrap();
    Some(pdf)
}
