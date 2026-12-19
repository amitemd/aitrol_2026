use std::io::{self, Read, Write};

use crate::persistencia::{Conexion, Consulta as _};
use mysql::{Conn, Value as Sql};
use serde_json::{Value, json};

pub(crate) enum Directorio {
    Clientes,
    Proveedores,
}

pub(crate) struct Consulta<'a> {
    pub directorio: Directorio,
    pub empresa: u64,
    pub busqueda: Option<&'a str>,
    pub pagina: u64,
    pub por_pagina: u64,
}

impl<'a> Consulta<'a> {
    fn leer(datos: &'a Value) -> Option<Self> {
        let directorio = match datos["directorio"].as_str()? {
            "clientes" => Directorio::Clientes,
            "proveedores" => Directorio::Proveedores,
            _ => return None,
        };
        let busqueda = match &datos["busqueda"] {
            Value::Null => None,
            Value::String(texto) if texto.chars().count() <= 160 => {
                Some(texto.as_str()).filter(|texto| !texto.is_empty())
            }
            _ => return None,
        };
        Some(Self {
            directorio,
            empresa: datos["empresa"].as_u64().filter(|id| *id > 0)?,
            busqueda,
            pagina: datos["pagina"]
                .as_u64()
                .filter(|p| (1..=1_000_000).contains(p))?,
            por_pagina: datos["por_pagina"]
                .as_u64()
                .filter(|p| (1..=100).contains(p))?,
        })
    }
}

pub fn ejecutar(entrada: impl Read, salida: impl Write) -> io::Result<()> {
    let mut bytes = Vec::new();
    entrada.take(8193).read_to_end(&mut bytes)?;
    if bytes.len() > 8192 {
        return Err(invalida());
    }
    let datos = serde_json::from_slice(&bytes).map_err(|_| invalida())?;
    let consulta = Consulta::leer(&datos).ok_or_else(invalida)?;
    let mut db = Conexion::Maria(
        Conn::new(crate::preferencias_mysql::opciones(&datos["base"])?).map_err(error_db)?,
    );
    let (total, ids) = paginar(&mut db, &consulta).map_err(error_db)?;
    serde_json::to_writer(salida, &json!({ "total": total, "ids": ids }))?;
    Ok(())
}

pub(crate) fn paginar(
    db: &mut Conexion,
    consulta: &Consulta<'_>,
) -> mysql::Result<(u64, Vec<u64>)> {
    db.lectura(|db| paginar_en_consulta(db,consulta))
}

pub(super) fn paginar_en_consulta(db:&mut Conexion,consulta:&Consulta<'_>)->mysql::Result<(u64,Vec<u64>)>{
    let (tablas, orden, filtro, coincidencias) = match consulta.directorio {
        Directorio::Clientes => (
            "erp_clientes d JOIN personas p ON p.id = d.id_persona",
            "p.nombre, p.apellido, d.id",
            " AND (LOWER(p.nombre) LIKE LOWER(?) OR LOWER(p.apellido) LIKE LOWER(?) OR p.identificacion LIKE ? OR LOWER(p.email) LIKE LOWER(?)
               OR LOWER(CONCAT(p.nombre, ' ', COALESCE(p.apellido, ''))) LIKE LOWER(?))",
            5,
        ),
        Directorio::Proveedores => (
            "erp_proveedores d", "d.nombre, d.id",
            " AND (LOWER(d.nombre) LIKE LOWER(?) OR LOWER(d.identificacion) LIKE LOWER(?) OR LOWER(d.email) LIKE LOWER(?))", 3,
        ),
    };
    let mut parametros = vec![Sql::from(consulta.empresa)];
    let condicion = if let Some(busqueda) = consulta.busqueda {
        let patron = Sql::from(format!("%{busqueda}%"));
        parametros.extend(std::iter::repeat_n(patron, coincidencias));
        filtro
    } else {
        ""
    };
    let alcance =
        format!("FROM {tablas} WHERE d.id_empresa = ? AND d.deleted_at IS NULL{condicion}");
        let total: Option<u64> = db.exec_first(
            format!("SELECT COUNT(*) {alcance}"),
            mysql::Params::Positional(parametros.clone()),
        )?;
        parametros.push(consulta.por_pagina.into());
        parametros.push(((consulta.pagina - 1) * consulta.por_pagina).into());
        let ids = db.exec(
            format!("SELECT d.id {alcance} ORDER BY {orden} LIMIT ? OFFSET ?"),
            mysql::Params::Positional(parametros),
        )?;
        Ok((total.unwrap_or(0), ids))
}

fn invalida() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Consulta de directorio inválida",
    )
}

fn error_db(_: mysql::Error) -> io::Error {
    io::Error::other("No se pudo consultar el directorio")
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use mysql::prelude::Queryable;

    #[test]
    fn acepta_solo_catalogos_conocidos_y_limites_del_listado() {
        let mut datos = json!({"directorio":"clientes", "empresa":7, "busqueda":"  nombre ", "pagina":2, "por_pagina":20});
        assert_eq!(Consulta::leer(&datos).unwrap().busqueda, Some("  nombre "));
        for (clave, invalido) in [
            ("empresa", json!(0)),
            ("pagina", json!(0)),
            ("por_pagina", json!(101)),
            ("directorio", json!("personas")),
            ("busqueda", json!(true)),
        ] {
            let anterior = std::mem::replace(&mut datos[clave], invalido);
            assert!(Consulta::leer(&datos).is_none(), "{clave}");
            datos[clave] = anterior;
        }
    }

    #[test]
    #[ignore = "requiere MariaDB aislada y AITROL_PRUEBA_MYSQL"]
    fn pagina_ambos_catalogos_con_orden_y_alcance_de_empresa() {
        let config = serde_json::from_str(&std::env::var("AITROL_PRUEBA_MYSQL").unwrap()).unwrap();
        let mut db = Conn::new(crate::preferencias_mysql::opciones(&config).unwrap()).unwrap();
        for sql in [
            "CREATE TEMPORARY TABLE personas (id BIGINT, nombre VARCHAR(30), apellido VARCHAR(30), identificacion VARCHAR(20), email VARCHAR(80))",
            "CREATE TEMPORARY TABLE erp_clientes (id BIGINT, id_persona BIGINT, id_empresa BIGINT, deleted_at DATETIME)",
            "CREATE TEMPORARY TABLE erp_proveedores (id BIGINT, nombre VARCHAR(30), identificacion VARCHAR(20), email VARCHAR(80), id_empresa BIGINT, deleted_at DATETIME)",
            "INSERT INTO personas VALUES (1,'Ana','Alba','010',NULL),(2,'Ana','Zamora','020',NULL)",
            "INSERT INTO erp_clientes VALUES (4,2,7,NULL),(6,1,7,NULL),(7,1,8,NULL),(8,1,7,NOW())",
            "INSERT INTO erp_proveedores VALUES (3,'Ana Alba','010',NULL,7,NULL),(5,'Ana Zamora','020',NULL,7,NULL),(6,'Ana Zamora','020',NULL,8,NULL),(7,'Ana Zamora','020',NULL,7,NOW())",
        ] {
            db.query_drop(sql).unwrap();
        }
        let mut db = Conexion::Maria(db);
        let mut consulta = Consulta {
            directorio: Directorio::Clientes,
            empresa: 7,
            busqueda: Some("Ana"),
            pagina: 2,
            por_pagina: 1,
        };
        assert_eq!(paginar(&mut db, &consulta).unwrap(), (2, vec![4]));
        consulta.busqueda = Some("Ana Zamora");
        consulta.pagina = 1;
        assert_eq!(paginar(&mut db, &consulta).unwrap(), (1, vec![4]));
        consulta.directorio = Directorio::Proveedores;
        assert_eq!(paginar(&mut db, &consulta).unwrap(), (1, vec![5]));
    }
}
