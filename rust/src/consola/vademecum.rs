use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{self, Read},
    path::Path,
};

use mysql::{Params, Value as Sql};

use super::{entrada, falla_base, transaccion};
use crate::{
    modulos::configuracion::importaciones::archivo::archivos_zip,
    persistencia::{Conexion, Consulta},
};

const LIMITE: usize = 128 * 1024 * 1024;
const LOTE: usize = 120;

pub(super) fn importar(db: &mut Conexion, ruta: &Path) -> io::Result<usize> {
    let mut datos = Vec::new();
    File::open(ruta)?
        .take((LIMITE + 1) as u64)
        .read_to_end(&mut datos)?;
    if datos.len() > LIMITE {
        return Err(entrada("El archivo supera el límite de procesamiento."));
    }
    let [paquetes, productos] =
        archivos_zip(&datos, ["package.txt", "product.txt"], LIMITE).map_err(entrada)?;
    drop(datos);
    importar_tablas(db, &paquetes, &productos)
}

pub(super) fn importar_tablas(
    db: &mut Conexion,
    paquetes: &[u8],
    productos: &[u8],
) -> io::Result<usize> {
    let mut presentaciones = HashMap::<String, BTreeMap<String, String>>::new();
    let paquetes = Tabla::leer(
        paquetes,
        &["productid", "ndcpackagecode", "packagedescription"],
        "package.txt",
    )?;
    for fila in paquetes.filas() {
        let fila = fila?;
        if fila.valor("samplepackage") != "Y" && codigo_ndc(fila.valor("ndcpackagecode")) {
            presentaciones
                .entry(fila.valor("productid").into())
                .or_default()
                .insert(
                    fila.valor("ndcpackagecode").into(),
                    fila.valor("packagedescription").into(),
                );
        }
    }
    if presentaciones.is_empty() {
        return Err(entrada("El directorio NDC no contiene presentaciones."));
    }
    let productos = Tabla::leer(
        productos,
        &[
            "productid",
            "producttypename",
            "proprietaryname",
            "nonproprietaryname",
            "dosageformname",
            "substancename",
        ],
        "product.txt",
    )?;
    transaccion(db, |db| {
        if !matches!(db, Conexion::Maria(_)) {
            db.exec_drop("LOCK TABLE amb_vademecum IN SHARE ROW EXCLUSIVE MODE", ())
                .map_err(|_| falla_base())?;
        }
        db.exec_drop(
            "UPDATE amb_vademecum SET vigente=FALSE WHERE fuente='FDA' AND vigente=TRUE",
            (),
        )
        .map_err(|_| falla_base())?;
        let mut lote = BTreeMap::new();
        let mut total = 0;
        for fila in productos.filas() {
            let fila = fila?;
            if !matches!(
                fila.valor("producttypename").to_ascii_uppercase().as_str(),
                "HUMAN PRESCRIPTION DRUG" | "HUMAN OTC DRUG"
            ) || ["substancename", "dosageformname", "nonproprietaryname"]
                .iter()
                .any(|campo| fila.valor(campo).is_empty())
            {
                continue;
            }
            let Some(paquetes) = presentaciones.get(fila.valor("productid")) else {
                continue;
            };
            let medicamento = Medicamento::desde(&fila)?;
            for (codigo, presentacion) in paquetes {
                lote.insert(
                    codigo.as_str(),
                    medicamento.parametros(codigo, presentacion),
                );
                total += 1;
                if lote.len() == LOTE {
                    guardar(db, std::mem::take(&mut lote))?;
                }
            }
        }
        if total == 0 {
            return Err(entrada(
                "El directorio NDC no contiene medicamentos humanos utilizables.",
            ));
        }
        if !lote.is_empty() {
            guardar(db, lote)?;
        }
        Ok(total)
    })
}

fn guardar(db: &mut Conexion, lote: BTreeMap<&str, Vec<Sql>>) -> io::Result<()> {
    let valores = std::iter::repeat_n(
        "('FDA',?,?,?,?,?,?,?,?,?,?,CAST(? AS DATE),TRUE)",
        lote.len(),
    )
    .collect::<Vec<_>>()
    .join(",");
    let actualizaciones = [
        "nombre",
        "generico",
        "comercial",
        "composicion",
        "presentacion",
        "concentracion",
        "forma",
        "via",
        "laboratorio",
        "fin_comercializacion",
        "vigente",
    ];
    let maria = matches!(db, Conexion::Maria(_));
    let actualizar = actualizaciones
        .iter()
        .map(|campo| {
            if maria {
                format!("{campo}=VALUES({campo})")
            } else {
                format!("{campo}=EXCLUDED.{campo}")
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    let conflicto = db.sql(
        "ON DUPLICATE KEY UPDATE",
        "ON CONFLICT (fuente,referencia) DO UPDATE SET",
    );
    db.exec_drop(
        &format!("INSERT INTO amb_vademecum (fuente,referencia,nombre,generico,comercial,composicion,presentacion,
            concentracion,forma,via,laboratorio,fin_comercializacion,vigente) VALUES {valores} {conflicto} {actualizar}"),
        Params::Positional(lote.into_values().flatten().collect()),
    ).map_err(|_| falla_base())
}

struct Medicamento<'a> {
    comercial: String,
    generico: &'a str,
    composicion: String,
    concentracion: String,
    forma: String,
    via: String,
    laboratorio: String,
    fin: Option<String>,
}

impl<'a> Medicamento<'a> {
    fn desde(fila: &'a Fila<'_>) -> io::Result<Self> {
        let comercial = format!(
            "{} {}",
            fila.valor("proprietaryname"),
            fila.valor("proprietarynamesuffix")
        );
        let comercial = comercial.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut cantidades = fila
            .alternativo("activenumeratorstrength", "strengthnumber")
            .split(';');
        let mut unidades = fila
            .alternativo("activeingredunit", "strengthunit")
            .split(';');
        let mut composicion = Vec::new();
        let mut concentraciones = Vec::new();
        for sustancia in fila.valor("substancename").split(';') {
            let concentracion = format!(
                "{} {}",
                cantidades.next().unwrap_or(""),
                unidades.next().unwrap_or("")
            );
            let concentracion = concentracion.trim();
            composicion.push(format!("{sustancia} {concentracion}").trim().to_owned());
            if !concentracion.is_empty() {
                concentraciones.push(concentracion.to_owned());
            }
        }
        let fin = fila.valor("endmarketingdate");
        let fin = (fin.len() == 8 && fin.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| format!("{}-{}-{}", &fin[..4], &fin[4..6], &fin[6..]));
        if fin
            .as_deref()
            .is_some_and(|fecha| !aitrol::fiscal::fecha_iso_valida(fecha))
        {
            return Err(entrada(
                "El directorio NDC contiene una fecha de comercialización inválida.",
            ));
        }
        Ok(Self {
            comercial: recortar(&comercial, 300),
            generico: fila.valor("nonproprietaryname"),
            composicion: composicion.join("; "),
            concentracion: concentraciones.join("; "),
            forma: recortar(fila.valor("dosageformname"), 120),
            via: recortar(fila.valor("routename"), 180),
            laboratorio: recortar(fila.valor("labelername"), 250),
            fin,
        })
    }

    fn parametros(&self, codigo: &str, presentacion: &str) -> Vec<Sql> {
        let comercial = (!self.comercial.is_empty()).then_some(self.comercial.as_str());
        let nombre = comercial.map_or_else(|| recortar(self.generico, 300), str::to_owned);
        vec![
            codigo.into(),
            nombre.into(),
            self.generico.into(),
            comercial.into(),
            self.composicion.as_str().into(),
            presentacion.into(),
            self.concentracion.as_str().into(),
            self.forma.as_str().into(),
            self.via.as_str().into(),
            self.laboratorio.as_str().into(),
            self.fin.as_deref().into(),
        ]
    }
}

fn recortar(texto: &str, limite: usize) -> String {
    texto.chars().take(limite).collect()
}

fn codigo_ndc(codigo: &str) -> bool {
    let mut partes = codigo.split('-');
    [(4, 6), (2, 4), (1, 3)].into_iter().all(|(min, max)| {
        partes.next().is_some_and(|parte| {
            (min..=max).contains(&parte.len()) && parte.bytes().all(|byte| byte.is_ascii_digit())
        })
    }) && partes.next().is_none()
}

struct Tabla<'a> {
    columnas: HashMap<String, usize>,
    datos: &'a [u8],
    nombre: &'static str,
}

impl<'a> Tabla<'a> {
    fn leer(datos: &'a [u8], requeridas: &[&str], nombre: &'static str) -> io::Result<Self> {
        let mut partes = datos.splitn(2, |byte| *byte == b'\n');
        let encabezado = partes.next().unwrap_or_default();
        let columnas: HashMap<_, _> = encabezado
            .split(|byte| *byte == b'\t')
            .enumerate()
            .map(|(indice, campo)| {
                let parte: String = campo
                    .iter()
                    .filter(|byte| byte.is_ascii_alphanumeric())
                    .map(|byte| char::from(byte.to_ascii_lowercase()))
                    .collect();
                (parte, indice)
            })
            .collect();
        let cantidad = encabezado.iter().filter(|&&byte| byte == b'\t').count() + 1;
        if columnas.len() != cantidad
            || requeridas
                .iter()
                .any(|campo| !columnas.contains_key(*campo))
        {
            return Err(entrada(&format!(
                "El encabezado de {nombre} no corresponde al directorio NDC."
            )));
        }
        Ok(Self {
            columnas,
            datos: partes.next().unwrap_or_default(),
            nombre,
        })
    }

    fn filas(&self) -> impl Iterator<Item = io::Result<Fila<'_>>> {
        self.datos.split(|byte| *byte == b'\n').filter_map(|linea| {
            let linea = linea.strip_suffix(b"\r").unwrap_or(linea);
            if linea.is_empty() {
                return None;
            }
            let campos: Vec<_> = linea
                .split(|byte| *byte == b'\t')
                .map(decodificar)
                .collect();
            if campos.len() != self.columnas.len()
                || campos.iter().any(|campo| campo.contains('\0'))
            {
                return Some(Err(entrada(&format!(
                    "Hay una fila inválida en {}.",
                    self.nombre
                ))));
            }
            Some(Ok(Fila {
                campos,
                columnas: &self.columnas,
            }))
        })
    }
}

struct Fila<'a> {
    campos: Vec<String>,
    columnas: &'a HashMap<String, usize>,
}

impl Fila<'_> {
    fn valor(&self, campo: &str) -> &str {
        self.columnas
            .get(campo)
            .map_or("", |&indice| self.campos[indice].trim())
    }

    fn alternativo(&self, principal: &str, anterior: &str) -> &str {
        self.valor(if self.columnas.contains_key(principal) {
            principal
        } else {
            anterior
        })
    }
}

fn decodificar(datos: &[u8]) -> String {
    const SIGNOS: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    std::str::from_utf8(datos).map_or_else(
        |_| {
            datos
                .iter()
                .map(|&byte| {
                    if (128..=159).contains(&byte) {
                        SIGNOS[usize::from(byte - 128)]
                    } else {
                        char::from(byte)
                    }
                })
                .collect()
        },
        str::to_owned,
    )
}
