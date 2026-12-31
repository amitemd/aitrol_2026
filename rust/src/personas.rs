use std::io::{self, Read, Write};

use mysql::Conn;
use serde_json::{Value, json};

use crate::persistencia::Consulta;

pub fn consultar(entrada: impl Read, salida: impl Write) -> io::Result<()> {
    let mut datos = Vec::new();
    entrada.take(8193).read_to_end(&mut datos)?;
    if datos.len() > 8192 {
        return Err(entrada_invalida());
    }
    let solicitud: Value = serde_json::from_slice(&datos).map_err(|_| entrada_invalida())?;
    let cedula = cedula(&solicitud)?;
    let mut conexion = Conn::new(crate::preferencias_mysql::opciones(&solicitud["base"])?)
        .map_err(error_consulta)?;
    let persona = buscar(&mut conexion, cedula).map_err(error_consulta)?;
    serde_json::to_writer(salida, &json!({"data": persona}))?;
    Ok(())
}

pub(crate) fn buscar(conexion: &mut impl Consulta, cedula: &str) -> mysql::Result<Option<Value>> {
    let objeto = conexion.sql("JSON_OBJECT", "json_build_object");
    let fecha = conexion.sql("DATE_FORMAT(p.fecha_nacimiento, '%Y-%m-%d')", "CAST(p.fecha_nacimiento AS TEXT)");
    let resultado: Option<String> = conexion.exec_first(
        format!("SELECT {objeto}(
            'identificacion', p.identificacion, 'tipo_identificacion', 'cedula',
            'nombres', p.nombre, 'apellidos', p.apellido,
            'primer_nombre', p.primer_nombre, 'segundo_nombre', p.segundo_nombre,
            'primer_apellido', p.primer_apellido, 'segundo_apellido', p.segundo_apellido,
            'direccion', p.direccion, 'ciudad', c.nombre, 'fecha_nacimiento', {fecha},
            'email', p.email, 'telefono', p.telefono, 'celular', p.celular
        ) FROM personas p LEFT JOIN ciudades c ON c.id = p.id_ciudad
        WHERE p.identificacion = ? AND p.id_tipo_identificacion = 1"),
        (cedula,),
    )?;

    resultado
        .map(|fila| serde_json::from_str(&fila))
        .transpose()
        .map_err(|error| mysql::Error::IoError(io::Error::from(error)))
}

fn cedula(solicitud: &Value) -> io::Result<&str> {
    solicitud["identificacion"]
        .as_str()
        .filter(|numero| numero.len() == 10 && numero.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or_else(entrada_invalida)
}

fn entrada_invalida() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "Entrada de consulta inválida")
}

fn error_consulta(_: mysql::Error) -> io::Error {
    io::Error::other("No se pudo consultar el catálogo de personas")
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use mysql::prelude::Queryable;

    #[test]
    fn exige_una_cedula_en_texto_y_conserva_el_cero_inicial() {
        assert_eq!(
            cedula(&json!({"identificacion": "0123456789"})).unwrap(),
            "0123456789"
        );
        for invalida in [
            json!(1234567890),
            json!("123456789"),
            json!("１２３４５６７８９０"),
        ] {
            assert!(cedula(&json!({"identificacion": invalida})).is_err());
        }
    }

    #[test]
    #[ignore = "requiere MariaDB aislada y AITROL_PRUEBA_MYSQL"]
    fn personas_mysql_devuelve_el_contrato_y_excluye_otros_documentos() {
        let config = serde_json::from_str(&std::env::var("AITROL_PRUEBA_MYSQL").unwrap()).unwrap();
        let mut conexion =
            Conn::new(crate::preferencias_mysql::opciones(&config).unwrap()).unwrap();
        conexion
            .query_drop(
                "CREATE TEMPORARY TABLE personas (
            id_tipo_identificacion INT, identificacion VARCHAR(30), nombre VARCHAR(50),
            apellido VARCHAR(50), primer_nombre VARCHAR(50), segundo_nombre VARCHAR(50),
            primer_apellido VARCHAR(50), segundo_apellido VARCHAR(50), direccion VARCHAR(50),
            fecha_nacimiento DATE, email VARCHAR(50), telefono VARCHAR(30), celular VARCHAR(30), id_ciudad BIGINT
        )",
            )
            .unwrap();
        conexion.query_drop("CREATE TEMPORARY TABLE ciudades (id BIGINT PRIMARY KEY, nombre VARCHAR(120))").unwrap();
        conexion.query_drop("INSERT INTO ciudades (id, nombre) VALUES (3, 'Cuenca')").unwrap();
        conexion.query_drop("INSERT INTO personas (id_tipo_identificacion, identificacion, nombre, fecha_nacimiento, id_ciudad)
            VALUES (1, '0123456789', 'Ana', '2000-01-02', 3), (3, '1234567890', 'Otro', NULL, NULL)").unwrap();
        let persona = buscar(&mut conexion, "0123456789").unwrap().unwrap();
        assert_eq!(
            persona,
            json!({
                "identificacion": "0123456789", "tipo_identificacion": "cedula",
                "nombres": "Ana", "apellidos": null, "primer_nombre": null, "segundo_nombre": null,
                "primer_apellido": null, "segundo_apellido": null, "direccion": null, "ciudad": "Cuenca",
                "fecha_nacimiento": "2000-01-02", "email": null, "telefono": null, "celular": null
            })
        );
        assert!(buscar(&mut conexion, "1234567890").unwrap().is_none());
    }
}
