use std::collections::HashSet;

use serde_json::{Map, Value, json};

use super::{Error, Sesion};
use crate::{
    modulos::panel::infraestructura::Cuenta,
    persistencia::{Conexion, Consulta},
};

const LIMITE: u64 = 100;
const LIMITE_SQL: usize = 2400;
const INVENTARIO: &[&str] = &[
    "id",
    "codigo",
    "nombre",
    "categoria",
    "unidad",
    "marca",
    "tipo_producto",
    "id_categoria",
    "id_marca",
    "id_unidad",
];
const CATALOGO: &[&str] = &["id", "codigo", "nombre"];

struct Tabla {
    alias: &'static str,
    fisica: &'static str,
    permiso: &'static str,
    columnas: &'static [&'static str],
    filtro: &'static str,
}

const TABLAS: &[Tabla] = &[
    Tabla {
        alias: "productos",
        fisica: "inv_productos",
        permiso: "inventarios.productos.index",
        columnas: INVENTARIO,
        filtro: "activo=TRUE",
    },
    Tabla {
        alias: "categorias",
        fisica: "inv_categorias",
        permiso: "inventarios.categorias.index",
        columnas: CATALOGO,
        filtro: "activo=TRUE",
    },
    Tabla {
        alias: "marcas",
        fisica: "inv_marcas",
        permiso: "inventarios.marcas.index",
        columnas: CATALOGO,
        filtro: "activo=TRUE",
    },
    Tabla {
        alias: "unidades",
        fisica: "inv_unidades",
        permiso: "inventarios.unidades.index",
        columnas: CATALOGO,
        filtro: "activo=TRUE",
    },
    Tabla {
        alias: "bodegas",
        fisica: "inv_bodegas",
        permiso: "inventarios.bodegas.index",
        columnas: &["id", "nombre"],
        filtro: "activo=TRUE",
    },
    Tabla {
        alias: "proveedores",
        fisica: "erp_proveedores",
        permiso: "proveedores.index",
        columnas: &["id", "identificacion", "nombre"],
        filtro: "activo=TRUE AND deleted_at IS NULL",
    },
    Tabla {
        alias: "catalogos_agenda",
        fisica: "amb_catalogos_agenda",
        permiso: "configuracion.catalogos-ambulatorio.index",
        columnas: &["id", "campo", "nombre", "es_quirofano"],
        filtro: "TRUE",
    },
];

pub(super) fn alias_disponible(tabla: &str, cuenta: &Cuenta) -> Option<&'static str> {
    TABLAS
        .iter()
        .find(|t| t.fisica == tabla && cuenta.permiso(t.permiso, "leer"))
        .map(|t| t.alias)
}

pub(super) fn columna_disponible(alias: &str, columna: &str) -> bool {
    TABLAS
        .iter()
        .any(|t| t.alias == alias && t.columnas.contains(&columna))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CampoSql(usize, &'static str);

impl CampoSql {
    fn sql(self) -> String {
        format!("t{}.{}", self.0, self.1)
    }
}

struct ConsultaSql {
    tablas: Vec<&'static Tabla>,
    uniones: Vec<(bool, CampoSql, CampoSql)>,
    columnas: Vec<String>,
    seleccion: Vec<CampoSql>,
    ordenar: CampoSql,
    direccion: &'static str,
    limite: u64,
}

fn error(mensaje: &str) -> Error {
    Error::CampoDetallado("consulta_sql".into(), mensaje.into())
}

fn formato() -> Error {
    error(
        "Usa SELECT con columnas explícitas, JOIN o LEFT JOIN con ON, ORDER BY y LIMIT opcionales.",
    )
}

fn identificador(texto: &str) -> bool {
    !texto.is_empty()
        && texto.len() <= 48
        && texto.as_bytes()[0].is_ascii_alphabetic()
        && texto
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn tabla<'a>(tokens: &mut &'a [&'a str]) -> Result<(&'static Tabla, &'a str), Error> {
    let [nombre, resto @ ..] = *tokens else {
        return Err(formato());
    };
    let tabla = TABLAS
        .iter()
        .find(|t| t.alias == *nombre)
        .ok_or_else(|| error("Elige una tabla habilitada para consultas del diseñador."))?;
    *tokens = resto;
    let mut alias = *nombre;
    if let ["as", elegido, resto @ ..] = *tokens {
        alias = elegido;
        *tokens = resto;
    } else if let [elegido, resto @ ..] = *tokens
        && !matches!(
            *elegido,
            "on" | "join" | "inner" | "left" | "order" | "limit"
        )
    {
        alias = elegido;
        *tokens = resto;
    }
    if !identificador(alias) {
        return Err(formato());
    }
    Ok((tabla, alias))
}

fn campo_sql(tablas: &[(&Tabla, &str)], referencia: &str) -> Result<CampoSql, Error> {
    let (alias, nombre) = referencia
        .split_once('.')
        .map_or((None, referencia), |(a, n)| (Some(a), n));
    let mut coincidencias = tablas
        .iter()
        .enumerate()
        .filter(|(_, (_, a))| alias.is_none_or(|buscado| buscado == *a))
        .filter_map(|(i, (tabla, _))| {
            tabla
                .columnas
                .iter()
                .find(|&&c| c == nombre)
                .map(|c| CampoSql(i, c))
        });
    let campo = coincidencias
        .next()
        .ok_or_else(|| error("Selecciona una columna disponible en esta tabla."))?;
    if coincidencias.next().is_some() {
        return Err(error(
            "Usa el alias de la tabla para identificar la columna repetida.",
        ));
    }
    Ok(campo)
}

impl ConsultaSql {
    fn leer(sql: &str) -> Result<Self, Error> {
        let texto = sql.trim();
        let texto = texto.strip_suffix(';').unwrap_or(texto).trim();
        if texto.is_empty()
            || texto.len() > LIMITE_SQL
            || !texto.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || b.is_ascii_whitespace()
                    || matches!(b, b'_' | b',' | b'.' | b'=')
            })
        {
            return Err(formato());
        }
        let limpio = texto
            .to_ascii_lowercase()
            .replace(',', " , ")
            .replace('=', " = ");
        let tokens: Vec<_> = limpio.split_ascii_whitespace().collect();
        let resto = tokens.strip_prefix(&["select"]).ok_or_else(formato)?;
        let desde = resto
            .iter()
            .position(|t| *t == "from")
            .ok_or_else(formato)?;
        let proyecciones = &resto[..desde];
        let mut resto = &resto[desde + 1..];
        let mut tablas = vec![tabla(&mut resto)?];
        let mut uniones = Vec::new();
        loop {
            let (izquierda, siguiente) = match resto {
                ["left", "join", siguiente @ ..] => (true, siguiente),
                ["inner", "join", siguiente @ ..] | ["join", siguiente @ ..] => (false, siguiente),
                _ => break,
            };
            if tablas.len() >= 5 {
                return Err(error("Combina hasta cinco tablas por consulta."));
            }
            resto = siguiente;
            let nueva = tabla(&mut resto)?;
            if tablas.iter().any(|(_, alias)| *alias == nueva.1) {
                return Err(error("Usa un alias distinto para cada tabla."));
            }
            let indice = tablas.len();
            tablas.push(nueva);
            let ["on", origen, "=", destino, siguiente @ ..] = resto else {
                return Err(formato());
            };
            let a = campo_sql(&tablas, origen)?;
            let b = campo_sql(&tablas, destino)?;
            let (existente, nuevo) = if a.0 == indice { (b, a) } else { (a, b) };
            if existente.0 == indice || nuevo != CampoSql(indice, "id") {
                return Err(error(
                    "Relaciona una columna de la consulta con el id de la tabla que estás agregando.",
                ));
            }
            uniones.push((izquierda, existente, nuevo));
            resto = siguiente;
        }
        let mut columnas = Vec::new();
        let mut seleccion = Vec::new();
        for parte in proyecciones.split(|t| *t == ",") {
            let (referencia, nombre) = match parte {
                [c] => (*c, c.rsplit('.').next().unwrap_or(c)),
                [c, "as", nombre] => (*c, *nombre),
                _ => return Err(formato()),
            };
            if !identificador(nombre) || columnas.iter().any(|c| c == nombre) {
                return Err(error(
                    "Asigna con AS un nombre distinto a cada columna del resultado.",
                ));
            }
            columnas.push(nombre.to_owned());
            seleccion.push(campo_sql(&tablas, referencia)?);
        }
        if columnas.len() > 16 {
            return Err(error("Selecciona hasta 16 columnas por consulta."));
        }
        let mut ordenar = CampoSql(0, "id");
        let mut direccion = "ASC";
        if let ["order", "by", nombre, siguientes @ ..] = resto {
            ordenar = if let Some(i) = columnas.iter().position(|c| c == nombre) {
                seleccion[i]
            } else {
                campo_sql(&tablas, nombre)?
            };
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
            tablas: tablas.into_iter().map(|(tabla, _)| tabla).collect(),
            uniones,
            columnas,
            seleccion,
            ordenar,
            direccion,
            limite,
        })
    }

    fn autorizar(&self, cuenta: &Cuenta) -> Result<(), Error> {
        if self
            .tablas
            .iter()
            .any(|tabla| !cuenta.permiso(tabla.permiso, "leer"))
        {
            return Err(Error::Estado(axum::http::StatusCode::FORBIDDEN));
        }
        Ok(())
    }

    fn consultar(&self, db: &mut Conexion, sesion: &Sesion) -> Result<Vec<Vec<Value>>, Error> {
        self.filas(db, sesion.empresa, &sesion.cuenta, None, self.limite, 0)
    }

    fn indice(&self, nombre: &str) -> Option<usize> {
        self.columnas.iter().position(|c| c == nombre)
    }

    fn filas(
        &self,
        db: &mut Conexion,
        empresa: u64,
        cuenta: &Cuenta,
        filtro: Option<(&str, Option<&[String]>, &str)>,
        limite: u64,
        salto: u64,
    ) -> Result<Vec<Vec<Value>>, Error> {
        use std::fmt::Write as _;
        self.autorizar(cuenta)?;
        let funcion = db.sql("JSON_ARRAY", "json_build_array");
        let texto = db.sql("CHAR", "TEXT");
        let columnas = self
            .seleccion
            .iter()
            .map(|c| c.sql())
            .collect::<Vec<_>>()
            .join(",");
        let orden = if self.ordenar == CampoSql(0, "id") {
            ""
        } else {
            ",t0.id"
        };
        let origen = |i: usize| {
            let tabla = self.tablas[i];
            let columnas = [CampoSql(i, "id"), self.ordenar]
                .into_iter()
                .chain(self.seleccion.iter().copied())
                .chain(self.uniones.iter().flat_map(|(_, a, b)| [*a, *b]))
                .filter(|c| c.0 == i)
                .map(|c| c.1)
                .collect::<std::collections::BTreeSet<_>>();
            format!(
                "(SELECT {} FROM {} WHERE id_empresa=? AND {}) t{i}",
                columnas.into_iter().collect::<Vec<_>>().join(","),
                tabla.fisica,
                tabla.filtro
            )
        };
        let mut desde = origen(0);
        for (i, (izquierda, a, b)) in self.uniones.iter().enumerate() {
            let tipo = if *izquierda { "LEFT" } else { "INNER" };
            write!(
                desde,
                " {tipo} JOIN {} ON {}={}",
                origen(i + 1),
                a.sql(),
                b.sql()
            )
            .unwrap();
        }
        let mut parametros = vec![mysql::Value::from(empresa); self.tablas.len()];
        let expresion = |nombre: &str| {
            self.indice(nombre)
                .map(|i| self.seleccion[i].sql())
                .ok_or(Error::Base)
        };
        let condicion = match filtro {
            Some((valor, Some(etiquetas), termino)) => {
                let patron = format!(
                    "%{}%",
                    termino
                        .to_lowercase()
                        .replace('!', "!!")
                        .replace('%', "!%")
                        .replace('_', "!_")
                );
                let expresiones = etiquetas
                    .iter()
                    .map(String::as_str)
                    .chain([valor])
                    .map(|nombre| {
                        parametros.push(patron.clone().into());
                        Ok(format!(
                            "LOWER(CAST({} AS {texto})) LIKE ? ESCAPE '!'",
                            expresion(nombre)?
                        ))
                    })
                    .collect::<Result<Vec<_>, Error>>()?;
                format!(" WHERE {}", expresiones.join(" OR "))
            }
            Some((valor, None, exacto)) => {
                parametros.push(exacto.into());
                format!(" WHERE CAST({} AS {texto})=?", expresion(valor)?)
            }
            None => String::new(),
        };
        parametros.extend([limite.into(), salto.into()]);
        let filas: Vec<String> = db.exec(
            format!(
                "SELECT CAST({funcion}({columnas}) AS {texto}) FROM {desde}{condicion}
                ORDER BY {} {}{orden} LIMIT ? OFFSET ?",
                self.ordenar.sql(),
                self.direccion
            ),
            mysql::Params::Positional(parametros),
        )?;
        filas
            .into_iter()
            .map(|fila| serde_json::from_str(&fila).map_err(|_| Error::Base))
            .collect()
    }
}

fn etiquetas(entrada: &Value) -> Result<Vec<String>, Error> {
    let error_etiqueta = || error("Elige de una a cinco columnas para la etiqueta del selector.");
    if let Some(columnas) = entrada["etiqueta"]
        .as_array()
        .filter(|c| (1..=5).contains(&c.len()))
    {
        return columnas
            .iter()
            .map(|c| c.as_str().map(str::to_owned).ok_or_else(error_etiqueta))
            .collect();
    }
    entrada["etiqueta"]
        .as_str()
        .map(|c| vec![c.to_owned()])
        .ok_or_else(error_etiqueta)
}

pub(super) fn esquema(entrada: &Value) -> Result<Value, Error> {
    let sql = entrada["sql"]
        .as_str()
        .ok_or_else(|| error("Escribe la consulta del selector."))?
        .trim();
    let consulta = ConsultaSql::leer(sql)?;
    let valor = entrada["valor"]
        .as_str()
        .filter(|c| consulta.indice(c).is_some())
        .ok_or_else(|| error("Elige la columna que guarda el selector."))?;
    let etiqueta = etiquetas(entrada)?;
    if etiqueta.iter().any(|c| consulta.indice(c).is_none())
        || etiqueta.iter().collect::<HashSet<_>>().len() != etiqueta.len()
    {
        return Err(error(
            "Elige columnas distintas del resultado para la etiqueta del selector.",
        ));
    }
    let buscar = entrada["buscar"].as_bool() == Some(true);
    if buscar && consulta.indice(valor).map(|i| consulta.seleccion[i]) != Some(CampoSql(0, "id")) {
        return Err(error(
            "Para buscar mientras escribes, guarda el id de la primera tabla.",
        ));
    }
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
                    .is_some_and(|c| consulta.indice(c).is_some())
            {
                return Err(error(
                    "Selecciona una columna de la consulta para cada campo del formulario.",
                ));
            }
            completar.insert(clave.clone(), columna.clone());
        }
    }
    Ok(json!({"sql":sql,"valor":valor,"etiqueta":etiqueta,"completar":completar,"buscar":buscar}))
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
    autorizar_cuenta(campos, &sesion.cuenta)
}

fn autorizar_cuenta(campos: &[Value], cuenta: &Cuenta) -> Result<(), Error> {
    for campo in campos
        .iter()
        .filter(|campo| campo["consulta_sql"].is_object())
    {
        let consulta =
            ConsultaSql::leer(campo["consulta_sql"]["sql"].as_str().ok_or(Error::Base)?)?;
        consulta.autorizar(cuenta)?;
    }
    Ok(())
}

pub(super) fn cargar_predefinidas(
    db: &mut Conexion,
    empresa: u64,
    cuenta: &Cuenta,
    campos: &mut [Value],
) -> Result<(), Error> {
    autorizar_cuenta(campos, cuenta)?;
    for campo in campos
        .iter_mut()
        .filter(|c| c["consulta_sql"].is_object() && !remoto(c))
    {
        let esquema = esquema(&campo["consulta_sql"])?;
        let consulta = ConsultaSql::leer(esquema["sql"].as_str().ok_or(Error::Base)?)?;
        let filas = consulta.filas(db, empresa, cuenta, None, consulta.limite, 0)?;
        let (opciones, datos) = organizar(&esquema, &consulta, filas)?;
        campo["filas_consulta"] = datos;
        super::datos::incorporar_opciones(campo, opciones);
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
    let id = consulta
        .seleccion
        .iter()
        .position(|c| *c == CampoSql(0, "id"))
        .map(|i| &consulta.columnas[i]);
    Ok(json!({"columnas":consulta.columnas,"filas":consulta.consultar(db, sesion)?,"id":id}))
}

pub(super) fn opciones(
    db: &mut Conexion,
    sesion: &Sesion,
    entrada: &Value,
) -> Result<(Vec<(String, String)>, Value), Error> {
    let esquema = esquema(entrada)?;
    let consulta = ConsultaSql::leer(esquema["sql"].as_str().ok_or(Error::Base)?)?;
    let filas = consulta.consultar(db, sesion)?;
    organizar(&esquema, &consulta, filas)
}

pub(super) fn remoto(campo: &Value) -> bool {
    campo["consulta_sql"]["buscar"].as_bool() == Some(true)
}

pub(super) fn buscar(
    db: &mut Conexion,
    empresa: u64,
    cuenta: &Cuenta,
    campo: &Value,
    q: &str,
    pagina: u64,
) -> Result<Value, Error> {
    if !remoto(campo) {
        return Err(Error::Estado(axum::http::StatusCode::NOT_FOUND));
    }
    if q.chars().count() > 120 || q.contains('\0') || !(1..=10000).contains(&pagina) {
        return Err(error("Revisa el término de búsqueda."));
    }
    let esquema = esquema(&campo["consulta_sql"])?;
    let consulta = ConsultaSql::leer(esquema["sql"].as_str().ok_or(Error::Base)?)?;
    let etiquetas = etiquetas(&esquema)?;
    let valor = esquema["valor"].as_str().ok_or(Error::Base)?;
    let por_pagina = consulta.limite.min(20);
    let mut filas = consulta.filas(
        db,
        empresa,
        cuenta,
        Some((valor, Some(&etiquetas), q.trim())),
        por_pagina + 1,
        (pagina - 1) * por_pagina,
    )?;
    let mas = filas.len() as u64 > por_pagina;
    filas.truncate(por_pagina as usize);
    let (opciones, datos) = organizar(&esquema, &consulta, filas)?;
    let results: Vec<_> = opciones
        .iter()
        .map(|(id, texto)| json!({"id":id,"text":texto,"fila":datos[id]}))
        .collect();
    Ok(json!({"results":results,"pagination":{"more":mas}}))
}

pub(super) fn recuperar(
    db: &mut Conexion,
    empresa: u64,
    cuenta: &Cuenta,
    campos: &mut [Value],
    respuestas: &Value,
) -> Result<(), Error> {
    for (indice, campo) in campos
        .iter_mut()
        .enumerate()
        .filter(|(_, campo)| remoto(campo))
    {
        let Some(valor) = respuestas
            .get(indice)
            .or_else(|| respuestas.get(indice.to_string()))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        let esquema = esquema(&campo["consulta_sql"])?;
        let consulta = ConsultaSql::leer(esquema["sql"].as_str().ok_or(Error::Base)?)?;
        let identificador = esquema["valor"].as_str().ok_or(Error::Base)?;
        let filas = consulta.filas(
            db,
            empresa,
            cuenta,
            Some((identificador, None, valor)),
            1,
            0,
        )?;
        let (opciones, datos) = organizar(&esquema, &consulta, filas)?;
        campo["filas_consulta"] = datos;
        super::datos::incorporar_opciones(campo, opciones);
    }
    Ok(())
}

fn organizar(
    esquema: &Value,
    consulta: &ConsultaSql,
    filas: Vec<Vec<Value>>,
) -> Result<(Vec<(String, String)>, Value), Error> {
    let valor = esquema["valor"]
        .as_str()
        .and_then(|c| consulta.indice(c))
        .ok_or(Error::Base)?;
    let etiquetas = etiquetas(esquema)?
        .iter()
        .map(|c| consulta.indice(c).ok_or(Error::Base))
        .collect::<Result<Vec<_>, _>>()?;
    let texto = |dato: &Value| -> Option<String> {
        match dato {
            Value::String(s) if !s.trim().is_empty() && s.chars().count() <= 255 => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    };
    let mut datos = Map::new();
    let opciones = filas
        .into_iter()
        .filter_map(|fila| {
            let valor = texto(fila.get(valor)?)?;
            let etiqueta = etiquetas
                .iter()
                .filter_map(|&i| texto(fila.get(i)?))
                .collect::<Vec<_>>()
                .join(" | ");
            let etiqueta = if etiqueta.is_empty() {
                valor.clone()
            } else {
                etiqueta.chars().take(255).collect()
            };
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
                consulta.tablas[0].alias,
                consulta.ordenar.sql(),
                consulta.direccion,
                consulta.limite
            ),
            ("productos", "t0.nombre".into(), "DESC", 20)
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

    #[test]
    fn une_por_id_y_conserva_el_orden_de_las_etiquetas() {
        let sql = "SELECT p.id AS producto, c.nombre AS categoria, p.nombre FROM productos p LEFT JOIN categorias c ON p.id_categoria=c.id ORDER BY categoria";
        let consulta = ConsultaSql::leer(sql).unwrap();
        assert_eq!(consulta.columnas, ["producto", "categoria", "nombre"]);
        assert_eq!(consulta.uniones.len(), 1);
        let esquema = esquema(
            &json!({"sql":sql,"valor":"producto","etiqueta":["nombre","categoria"],"buscar":true}),
        )
        .unwrap();
        let (opciones, _) = organizar(
            &esquema,
            &consulta,
            vec![
                vec![json!(3), json!("Insumos"), json!("Guantes")],
                vec![json!(4), Value::Null, json!("Gasas")],
            ],
        )
        .unwrap();
        assert_eq!(
            opciones,
            [
                ("3".into(), "Guantes | Insumos".into()),
                ("4".into(), "Gasas".into())
            ]
        );
        assert!(
            ConsultaSql::leer(
                "SELECT id FROM productos p JOIN categorias c ON p.id_categoria=c.id"
            )
            .is_err()
        );
        assert!(
            ConsultaSql::leer(
                "SELECT p.id FROM productos p JOIN categorias c ON p.id_categoria=c.codigo"
            )
            .is_err()
        );
    }
}
