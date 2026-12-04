use std::{io, time::Duration};

use mysql::{Conn, OptsBuilder, prelude::Queryable};
use serde_json::{Value, json};

pub struct PreferenciasMysql {
    conexion: Conn,
}

impl PreferenciasMysql {
    pub fn conectar(configuracion: &Value) -> io::Result<Self> {
        let opciones = opciones(configuracion)?;
        let conexion = Conn::new(opciones).map_err(error_mysql)?;
        Ok(Self { conexion })
    }

    pub fn leer(&mut self, empresa: u64, usuario: u64) -> io::Result<Value> {
        let registro: Option<(String, String)> = self.conexion.exec_first(
            "SELECT distribucion, grafico FROM dashboard_preferencias WHERE id_empresa = ? AND id_usuario = ?",
            (empresa, usuario),
        ).map_err(error_mysql)?;

        Ok(match registro {
            Some((distribucion, grafico)) => json!({
                "distribucion": serde_json::from_str::<Value>(&distribucion).unwrap_or(Value::Null),
                "grafico": grafico,
            }),
            None => Value::Null,
        })
    }

    pub fn guardar(&mut self, empresa: u64, usuario: u64, preferencias: &Value) -> io::Result<()> {
        let distribucion = serde_json::to_string(&preferencias["distribucion"])?;
        let grafico = preferencias["grafico"]
            .as_str()
            .ok_or_else(configuracion_invalida)?;
        guardar(&mut self.conexion, empresa, usuario, &distribucion, grafico).map_err(error_mysql)
    }
}

pub(crate) fn guardar(
    conexion: &mut Conn,
    empresa: u64,
    usuario: u64,
    distribucion: &str,
    grafico: &str,
) -> mysql::Result<()> {
    conexion.exec_drop(
        "INSERT INTO dashboard_preferencias (id_empresa, id_usuario, distribucion, grafico)
         VALUES (?, ?, ?, ?) ON DUPLICATE KEY UPDATE distribucion = VALUES(distribucion), grafico = VALUES(grafico)",
        (empresa, usuario, distribucion, grafico),
    )
}

pub(crate) fn opciones(configuracion: &Value) -> io::Result<OptsBuilder> {
    let host = configuracion["host"]
        .as_str()
        .ok_or_else(configuracion_invalida)?;
    if !matches!(host, "127.0.0.1" | "::1") {
        return Err(configuracion_invalida());
    }
    let puerto = configuracion["puerto"]
        .as_u64()
        .and_then(|puerto| u16::try_from(puerto).ok())
        .filter(|&puerto| puerto != 0)
        .ok_or_else(configuracion_invalida)?;
    let base = configuracion["base"]
        .as_str()
        .filter(|base| !base.is_empty())
        .ok_or_else(configuracion_invalida)?;
    let usuario = configuracion["usuario"]
        .as_str()
        .filter(|usuario| !usuario.is_empty())
        .ok_or_else(configuracion_invalida)?;
    let clave = configuracion["clave"]
        .as_str()
        .ok_or_else(configuracion_invalida)?;

    Ok(OptsBuilder::new()
        .ip_or_hostname(Some(host))
        .tcp_port(puerto)
        .prefer_socket(false)
        .db_name(Some(base))
        .user(Some(usuario))
        .pass(Some(clave))
        .tcp_connect_timeout(Some(Duration::from_secs(2)))
        .read_timeout(Some(Duration::from_secs(2)))
        .write_timeout(Some(Duration::from_secs(2))))
}

fn configuracion_invalida() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Configuración local de MariaDB inválida",
    )
}

fn error_mysql(_: mysql::Error) -> io::Error {
    io::Error::other("No se pudo acceder a las preferencias del panel en MariaDB")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    #[ignore = "requiere MariaDB local y AITROL_PRUEBA_MYSQL"]
    fn preferencias_mysql_integra_guardado_y_lectura_por_empresa_y_usuario() {
        let configuracion =
            serde_json::from_str(&std::env::var("AITROL_PRUEBA_MYSQL").unwrap()).unwrap();
        let mut repositorio = PreferenciasMysql::conectar(&configuracion).unwrap();
        repositorio
            .conexion
            .query_drop(
                "CREATE TEMPORARY TABLE dashboard_preferencias (
                id_empresa BIGINT UNSIGNED NOT NULL, id_usuario BIGINT UNSIGNED NOT NULL,
                distribucion JSON NOT NULL, grafico VARCHAR(16) NOT NULL,
                PRIMARY KEY (id_empresa, id_usuario)
            )",
            )
            .unwrap();

        let datos = json!({ "distribucion": {"paneles": ["alertas"]}, "grafico": "bar" });
        repositorio.guardar(8, 3, &datos).unwrap();
        assert_eq!(repositorio.leer(8, 3).unwrap(), datos);
        assert!(repositorio.leer(9, 3).unwrap().is_null());
        assert!(repositorio.leer(8, 4).unwrap().is_null());

        let nuevos = json!({ "distribucion": {"paneles": ["productos"]}, "grafico": "line" });
        repositorio.guardar(8, 3, &nuevos).unwrap();
        assert_eq!(repositorio.leer(8, 3).unwrap(), nuevos);
    }
}
