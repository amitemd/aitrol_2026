use std::collections::HashSet;

use serde_json::{Map, Value, json};

use super::{Error, Sesion};
use crate::persistencia::{Conexion, Consulta};

const LIMITE: u64 = 100;
const LIMITE_SQL: usize = 600;
const INVENTARIO: &[&str] = &[
    "id",
    "codigo",
    "nombre",
    "categoria",
    "unidad",
    "marca",
    "tipo_producto",
];
const CATALOGO: &[&str] = &["id", "codigo", "nombre"];

struct Tabla {
    alias: &'static str,
    fisica: &'static str,
    permiso: &'static str,
    columnas: &'static [&'static str],
}

const TABLAS: &[Tabla] = &[
    Tabla {
        alias: "productos",
        fisica: "inv_productos",
        permiso: "inventarios.productos.index",
        columnas: INVENTARIO,
    },
    Tabla {
        alias: "categorias",
        fisica: "inv_categorias",
        permiso: "inventarios.categorias.index",
        columnas: CATALOGO,
    },
    Tabla {
        alias: "marcas",
        fisica: "inv_marcas",
        permiso: "inventarios.marcas.index",
        columnas: CATALOGO,
    },
    Tabla {
        alias: "unidades",
        fisica: "inv_unidades",
        permiso: "inventarios.unidades.index",
        columnas: CATALOGO,
    },
];

struct ConsultaSql {
    tabla: &'static Tabla,
    columnas: Vec<&'static str>,
    ordenar: &'static str,
    direccion: &'static str,
    limite: u64,
}

fn error(mensaje: &str) -> Error {
    Error::CampoDetallado("consulta_sql".into(), mensaje.into())
}

fn columna(tabla: &Tabla, nombre: &str) -> Result<&'static str, Error> {
    tabla
        .columnas
        .iter()
        .copied()
        .find(|c| *c == nombre)
        .ok_or_else(|| error("Selecciona una columna disponible en esta tabla."))
}

impl ConsultaSql {
    fn leer(sql: &str) -> Result<Self, Error> {
        let texto = sql.trim();
        let texto = texto.strip_suffix(';').unwrap_or(texto).trim();
        if texto.len() > LIMITE_SQL
            || texto.is_empty()
            || !texto.bytes().all(|b| {
                b.is_ascii_alphanumeric() || b.is_ascii_whitespace() || matches!(b, b'_' | b',')
            })
        {
            return Err(error(
                "Usa SELECT con columnas explícitas, una tabla, ORDER BY y LIMIT opcionales.",
            ));
        }
        let limpio = texto.to_ascii_lowercase().replace(',', " , ");
        let tokens: Vec<_> = limpio.split_ascii_whitespace().collect();
        Self::interpretar(&tokens)
    }

    fn interpretar(tokens: &[&str]) -> Result<Self, Error> {
        let formato = || {
            error(
                "Escribe una consulta como SELECT id, nombre FROM productos ORDER BY nombre LIMIT 50.",
            )
        };
        let resto = tokens.strip_prefix(&["select"]).ok_or_else(formato)?;
        let desde = resto
            .iter()
            .position(|palabra| *palabra == "from")
            .ok_or_else(formato)?;
        let (seleccion, resto) = resto.split_at(desde);
        let [_, nombre, siguientes @ ..] = resto else {
            return Err(formato());
        };
        let mut resto = siguientes;
        let tabla = TABLAS
            .iter()
            .find(|t| t.alias == *nombre)
            .ok_or_else(|| error("Elige una tabla habilitada para consultas del diseñador."))?;
        if seleccion.is_empty() || seleccion.len() % 2 == 0 || seleccion.len() > 15 {
            return Err(formato());
        }
        let mut columnas = Vec::new();
        for (indice, nombre) in seleccion.iter().enumerate() {
            if indice % 2 == 1 {
                if *nombre != "," {
                    return Err(formato());
                }
                continue;
            }
            let c = columna(tabla, nombre)?;
            if columnas.contains(&c) {
                return Err(error("Elige cada columna una sola vez."));
            }
            columnas.push(c);
        }
        let mut ordenar = "id";
        let mut direccion = "ASC";
        if let ["order", "by", campo, siguientes @ ..] = resto {
            ordenar = columna(tabla, campo)?;
            resto = siguientes;
            if let [sentido @ ("asc" | "desc"), siguientes @ ..] = resto {
                if *sentido == "desc" {
                    direccion = "DESC";
                }
                resto = siguientes;
            }
        }
        let limite = match resto {
            [] => LIMITE,
            ["limit", valor] => valor
                .parse::<u64>()
                .ok()
                .filter(|n| (1..=LIMITE).contains(n))
                .ok_or_else(|| error("El límite de la consulta puede ser de 1 a 100 filas."))?,
            _ => return Err(formato()),
        };
        Ok(Self {
            tabla,
            columnas,
            ordenar,
            direccion,
            limite,
        })
    }

    fn consultar(&self, db: &mut Conexion, sesion: &Sesion) -> Result<Vec<Vec<Value>>, Error> {
        if !sesion.cuenta.permiso(self.tabla.permiso, "leer") {
            return Err(Error::Estado(axum::http::StatusCode::FORBIDDEN));
        }
        let funcion = db.sql("JSON_ARRAY", "json_build_array");
        let texto = db.sql("CHAR", "TEXT");
        let columnas = self.columnas.join(",");
        let orden = if self.ordenar == "id" { "" } else { ",id" };
        let filas: Vec<String> = db.exec(
            format!(
                "SELECT CAST({funcion}({columnas}) AS {texto}) FROM {}
            WHERE id_empresa=? AND activo=TRUE ORDER BY {} {}{orden} LIMIT ?",
                self.tabla.fisica, self.ordenar, self.direccion
            ),
            (sesion.empresa, self.limite),
        )?;
        filas
            .into_iter()
            .map(|fila| serde_json::from_str(&fila).map_err(|_| Error::Base))
            .collect()
    }
}

pub(super) fn esquema(entrada: &Value) -> Result<Value, Error> {
    let sql = entrada["sql"]
        .as_str()
        .ok_or_else(|| error("Escribe la consulta del selector."))?
        .trim();
    let consulta = ConsultaSql::leer(sql)?;
    let seleccion = |clave| {
        let etiqueta = entrada[clave]
            .as_str()
            .filter(|c| consulta.columnas.contains(c))
            .ok_or_else(|| {
                error("Elige las columnas de valor y etiqueta en los resultados de la consulta.")
            })?;
        Ok::<_, Error>(etiqueta.to_owned())
    };
    let valor = seleccion("valor")?;
    let etiqueta = seleccion("etiqueta")?;
    let mut completar = Map::new();
    if let Some(asignaciones) = entrada.get("completar") {
        let asignaciones = asignaciones
            .as_object()
            .filter(|mapa| mapa.len() <= 12)
            .ok_or_else(|| error("Revisa los campos que completa la consulta."))?;
        for (clave, columna) in asignaciones {
            if !super::datos::clave_valida(clave)
                || !columna
                    .as_str()
                    .is_some_and(|c| consulta.columnas.contains(&c))
            {
                return Err(error(
                    "Selecciona una columna de la consulta para cada campo del formulario.",
                ));
            }
            completar.insert(clave.clone(), columna.clone());
        }
    }
    Ok(json!({"sql":sql,"valor":valor,"etiqueta":etiqueta,"completar":completar}))
}

pub(super) fn validar_campos(campos: &mut [Value]) -> Result<(), Error> {
    let mut vinculados = HashSet::new();
    let mut asignaciones = Vec::new();
    for (indice, campo) in campos.iter().enumerate() {
        let Some(completar) = campo["consulta_sql"]["completar"].as_object() else {
            continue;
        };
        for (clave, columna) in completar {
            let destino = campos
                .iter()
                .position(|c| {
                    c["clave_dato"].as_str() == Some(clave.as_str())
                        && matches!(c["tipo"].as_str(), Some("texto" | "parrafo"))
                        && c["control"].is_null()
                        && c["mascara_captura"].is_null()
                })
                .ok_or_else(|| {
                    error("Asigna una clave a cada campo de texto que completará la consulta.")
                })?;
            if !vinculados.insert(destino) {
                return Err(error(
                    "Cada campo de texto puede tomar su valor de un solo selector SQL.",
                ));
            }
            asignaciones.push((destino, indice, columna.clone()));
        }
    }
    for (destino, indice, columna) in asignaciones {
        campos[destino]["valor_consulta"] = json!({"selector":indice,"columna":columna});
    }
    Ok(())
}

pub(super) fn autorizar(campos: &[Value], sesion: &Sesion) -> Result<(), Error> {
    for campo in campos
        .iter()
        .filter(|campo| campo["consulta_sql"].is_object())
    {
        let consulta =
            ConsultaSql::leer(campo["consulta_sql"]["sql"].as_str().ok_or(Error::Base)?)?;
        if !sesion.cuenta.permiso(consulta.tabla.permiso, "leer") {
            return Err(Error::Estado(axum::http::StatusCode::FORBIDDEN));
        }
    }
    Ok(())
}

pub(super) fn fuentes(sesion: &Sesion) -> Value {
    json!(
        TABLAS
            .iter()
            .filter(|t| sesion.cuenta.permiso(t.permiso, "leer"))
            .map(|t| json!({"tabla":t.alias,"columnas":t.columnas}))
            .collect::<Vec<_>>()
    )
}

pub(super) fn vista_previa(
    db: &mut Conexion,
    sesion: &Sesion,
    entrada: &Value,
) -> Result<Value, Error> {
    let consulta = ConsultaSql::leer(entrada["sql"].as_str().unwrap_or(""))?;
    Ok(json!({"columnas":consulta.columnas,"filas":consulta.consultar(db, sesion)?}))
}

pub(super) fn opciones(
    db: &mut Conexion,
    sesion: &Sesion,
    entrada: &Value,
) -> Result<(Vec<(String, String)>, Value), Error> {
    let esquema = esquema(entrada)?;
    let consulta = ConsultaSql::leer(esquema["sql"].as_str().ok_or(Error::Base)?)?;
    let indice = |clave| {
        consulta
            .columnas
            .iter()
            .position(|c| esquema[clave] == *c)
            .ok_or(Error::Base)
    };
    let valor = indice("valor")?;
    let etiqueta = indice("etiqueta")?;
    let texto = |dato: &Value| -> Option<String> {
        match dato {
            Value::String(s) if !s.trim().is_empty() && s.chars().count() <= 255 => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    };
    let mut datos = Map::new();
    let opciones = consulta
        .consultar(db, sesion)?
        .into_iter()
        .filter_map(|fila| {
            let valor = texto(fila.get(valor)?)?;
            let etiqueta = texto(fila.get(etiqueta)?)?;
            if datos.contains_key(&valor) {
                return None;
            }
            let registro: Map<_, _> = consulta
                .columnas
                .iter()
                .zip(fila.iter())
                .filter_map(|(columna, dato)| Some(((*columna).to_owned(), json!(texto(dato)?))))
                .collect();
            datos.insert(valor.clone(), Value::Object(registro));
            Some((valor, etiqueta))
        })
        .collect();
    Ok((opciones, Value::Object(datos)))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn sql_admite_columnas_visibles_y_una_tabla_del_catalogo() {
        let consulta =
            ConsultaSql::leer("SELECT id, nombre FROM productos ORDER BY nombre DESC LIMIT 20;")
                .unwrap();
        assert_eq!(consulta.columnas, ["id", "nombre"]);
        assert_eq!(
            (
                consulta.tabla.alias,
                consulta.ordenar,
                consulta.direccion,
                consulta.limite
            ),
            ("productos", "nombre", "DESC", 20)
        );
        for sql in [
            "SELECT * FROM productos",
            "SELECT nombre FROM inv_productos",
            "SELECT id_empresa FROM productos",
            "SELECT id FROM productos WHERE activo = 1",
            "SELECT id FROM productos JOIN usuarios",
            "SELECT id FROM productos; DELETE FROM productos",
            "SELECT id FROM productos LIMIT 1000",
            "SELECT id FROM productos -- comentario",
        ] {
            assert!(ConsultaSql::leer(sql).is_err(), "{sql}");
        }
        assert!(
            esquema(&json!({"sql":"SELECT id FROM productos","valor":"id","etiqueta":"nombre"}))
                .is_err()
        );
    }
}
