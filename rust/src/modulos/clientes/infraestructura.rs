use std::collections::HashMap;

use mysql::{Params, Value};

use crate::{
    modulos::configuracion::persistencia::marca,
    persistencia::{Conexion, Consulta},
};

use super::dominio::{
    COMPONENTES, DatosCliente, Edicion, ErrorEscritura, EscrituraClientes, PERFIL_PERSONA,
};
use super::dominio::{Cliente, ErrorRepositorio, Filtros, Pagina, RepositorioClientes};

pub struct ClientesSql<'a>(pub &'a mut Conexion);
pub struct ClientesLectura<'a, D>(pub &'a mut D);

type Fila = (
    u64,
    String,
    u64,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    bool,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn campos(db: &impl crate::persistencia::Consulta) -> String {
    let creado = db.sql(
        "DATE_FORMAT(DATE_SUB(c.created_at, INTERVAL 5 HOUR), '%d/%m/%Y')",
        "to_char(c.created_at - INTERVAL '5 hours', 'DD/MM/YYYY')",
    );
    let actualizado = db.sql(
        "DATE_FORMAT(DATE_SUB(c.updated_at, INTERVAL 5 HOUR), '%d/%m/%Y')",
        "to_char(c.updated_at - INTERVAL '5 hours', 'DD/MM/YYYY')",
    );
    format!("c.id, TRIM(CONCAT(p.nombre, ' ', COALESCE(p.apellido, ''))),
        p.id_tipo_identificacion, p.identificacion, p.email, p.telefono, p.direccion, c.activo,
        creador.name, {creado}, editor.name, CASE WHEN editor.id IS NULL AND c.updated_at = c.created_at
        THEN NULL ELSE {actualizado} END")
}
const TABLAS: &str = "FROM erp_clientes c JOIN personas p ON p.id = c.id_persona";
const AUDITORIA: &str = "LEFT JOIN users creador ON creador.id = c.id_usuario_creacion AND creador.id_empresa = c.id_empresa
    LEFT JOIN users editor ON editor.id = c.id_usuario_modificacion AND editor.id_empresa = c.id_empresa";
const ALCANCE: &str = "c.id_empresa = ? AND c.deleted_at IS NULL";
const BUSQUEDA: &str =
    "LOWER(p.nombre) LIKE LOWER(?) OR LOWER(p.apellido) LIKE LOWER(?) OR LOWER(p.identificacion) LIKE LOWER(?) OR LOWER(p.email) LIKE LOWER(?)
    OR LOWER(CONCAT(p.nombre, ' ', COALESCE(p.apellido, ''))) LIKE LOWER(?)";

impl ClientesSql<'_> {
    pub fn editar(&mut self, empresa: u64, id: u64) -> mysql::Result<Option<Edicion>> {
        edicion(self.0, empresa, id, false)
    }
}

impl<D: crate::persistencia::Consulta> ClientesLectura<'_, D> {
    pub fn tiene_foto(&mut self, empresa: u64, id: u64) -> mysql::Result<bool> {
        self.0
            .exec_first::<bool, _>(
                format!(
                    "SELECT COALESCE(p.foto LIKE 'clientes/fotos/%', FALSE)
            {TABLAS} WHERE {ALCANCE} AND c.id = ?"
                ),
                (empresa, id),
            )
            .map(|resultado| resultado.unwrap_or(false))
    }
}

pub(in crate::modulos) fn edicion(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
    proveedor: bool,
) -> mysql::Result<Option<Edicion>> {
    let columnas: Vec<_> = COMPONENTES
        .into_iter()
        .chain(PERFIL_PERSONA)
        .map(|(clave, _, _)| clave)
        .chain(["id_ciudad"])
        .chain([
            "nombres",
            "apellidos",
            "email",
            "telefono",
            "tipo_identificacion",
            "identificacion",
            "activo",
            "perfil",
            "foto",
            "documentos",
        ])
        .collect();
    let texto = db.sql("CHAR", "TEXT");
    let arreglo = db.sql("JSON_ARRAY", "json_build_array");
    let foto = if proveedor { "c.foto" } else { "p.foto" };
    let (tablas, campos) = if proveedor {
        ("FROM erp_proveedores c LEFT JOIN personas p ON p.id = c.id_persona",
        "COALESCE(p.nombre,c.nombre), p.apellido, COALESCE(p.email,c.email), COALESCE(p.telefono,c.telefono),
         CASE c.tipo_identificacion WHEN 'cedula' THEN '1' WHEN 'ruc' THEN '2' ELSE '3' END, c.identificacion".to_owned())
    } else {
        (
            TABLAS,
            format!(
                "p.nombre, p.apellido, p.email, p.telefono, CAST(p.id_tipo_identificacion AS {texto}), p.identificacion"
            ),
        )
    };
    let sql = format!(
        "SELECT {arreglo}({}, {campos}, CASE WHEN c.activo THEN '1' ELSE '0' END,
            CAST(c.perfil AS {texto}), {foto}, CAST(c.documentos AS {texto}))
            {tablas} WHERE {ALCANCE} AND c.id = ?",
        columnas[..COMPONENTES.len() + PERFIL_PERSONA.len() + 1]
            .iter()
            .map(|clave| format!("CAST(p.{clave} AS {texto})"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    db.exec_first::<String, _>(sql, (empresa, id))?
        .map(|fila| {
            let valores: Vec<Option<String>> =
                serde_json::from_str(&fila).map_err(|_| ErrorRepositorio)?;
            let mut edicion = Edicion::default();
            for (clave, valor) in columnas.iter().zip(valores) {
                if let Some(mut valor) = valor {
                    if *clave == "tipo_identificacion" {
                        valor = match valor.as_str() {
                            "1" => "cedula",
                            "2" => "ruc",
                            _ => "pasaporte",
                        }
                        .to_owned();
                    }
                    edicion.campos.insert((*clave).to_owned(), valor);
                }
            }
            if let Ok(perfil) = serde_json::from_str::<serde_json::Value>(edicion.valor("perfil")) {
                for clave in ["zona", "latitud", "longitud", "ciudad", "provincia"] {
                    let valor = match &perfil[clave] {
                        serde_json::Value::String(valor) => valor.clone(),
                        serde_json::Value::Number(valor) => valor.to_string(),
                        _ => continue,
                    };
                    edicion.campos.insert(clave.to_owned(), valor);
                }
            }
            Ok(edicion)
        })
        .transpose()
        .map_err(|_: ErrorRepositorio| {
            mysql::Error::DriverError(mysql::DriverError::UnexpectedPacket)
        })
}

impl EscrituraClientes for ClientesSql<'_> {
    fn guardar(
        &mut self,
        empresa: u64,
        usuario: u64,
        id: Option<u64>,
        datos: DatosCliente,
    ) -> Result<(), ErrorEscritura> {
        self.0
            .escritura(|tx| guardar(tx, empresa, usuario, id, datos).map(|_| ()))
    }

    fn eliminar(&mut self, empresa: u64, id: u64) -> Result<(), ErrorEscritura> {
        eliminar(self.0, empresa, id, false)
    }
}

pub(in crate::modulos) fn eliminar(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
    proveedor: bool,
) -> Result<(), ErrorEscritura> {
    let tabla = if proveedor {
        "erp_proveedores"
    } else {
        "erp_clientes"
    };
    db.escritura(|tx| {
            let existe: Option<u64> = tx.exec_first(
                format!("SELECT id FROM {tabla} WHERE id_empresa = ? AND id = ? AND deleted_at IS NULL FOR UPDATE"),
                (empresa, id),
            )?;
            existe.ok_or(ErrorEscritura::NoExiste)?;
            let marca = marca(tx);
            tx.exec_drop(&format!("UPDATE {tabla} SET deleted_at = {marca}, updated_at = {marca} WHERE id_empresa = ? AND id = ?"),
                (empresa, id))?;
            Ok(())
        })
}

pub(in crate::modulos) fn guardar(
    tx: &mut Conexion,
    empresa: u64,
    usuario: u64,
    id: Option<u64>,
    mut datos: DatosCliente,
) -> Result<(u64, u64), ErrorEscritura> {
    validar_ciudad(tx, &datos)?;
    let marca = marca(tx);
    let perfil = if let Some(id) = id {
        let fila: Option<(u64, Option<String>)> = tx.exec_first(
                "SELECT id, perfil FROM erp_clientes WHERE id_empresa = ? AND id = ? AND deleted_at IS NULL FOR UPDATE",
                (empresa, id),
            ).map_err(error_escritura)?;
        let (_, perfil) = fila.ok_or(ErrorEscritura::NoExiste)?;
        perfil
    } else {
        None
    };
    let mut perfil = match perfil {
        Some(perfil) => serde_json::from_str::<serde_json::Value>(&perfil)
            .map_err(|_| ErrorEscritura::Almacenamiento)?,
        None => serde_json::json!({}),
    };
    if perfil.as_array().is_some_and(Vec::is_empty) || perfil.is_null() {
        perfil = serde_json::json!({});
    }
    perfil
        .as_object_mut()
        .ok_or(ErrorEscritura::Almacenamiento)?
        .extend(datos.perfil.as_object().expect("perfil validado").clone());
    let persona = persona_por_identificacion(
        tx,
        datos.tipo,
        &datos.identificacion,
        datos.persona[0].1.as_deref().unwrap_or_default(),
        usuario,
    )?;
    if datos.nombre_simple {
        let (nombre,apellido):(String,Option<String>)=tx.exec_first("SELECT nombre,apellido FROM personas WHERE id=?",(persona,))?.ok_or(ErrorEscritura::Almacenamiento)?;
        let completo=format!("{nombre} {}",apellido.as_deref().unwrap_or("")).trim_end().to_owned();
        if datos.persona[0].1.as_deref()==Some(&completo) {
            datos.persona[0].1=Some(nombre);
            datos.persona[1].1=apellido;
        }
    }
    let duplicado: Option<u64> = tx
        .exec_first(
            "SELECT id FROM erp_clientes WHERE id_empresa = ? AND id_persona = ?
             AND id <> ? LIMIT 1 FOR UPDATE",
            (empresa, persona, id.unwrap_or(0)),
        )
        .map_err(error_escritura)?;
    if duplicado.is_some() {
        return Err(ErrorEscritura::Duplicado);
    }
    if id.is_none() {
        datos.persona.retain(|(_,valor)|valor.is_some());
    }
    let perfil = perfil.to_string();
    let id = if let Some(id) = id {
        tx.exec_drop(
                &format!("UPDATE erp_clientes SET id_persona = ?, activo = ?, perfil = ?, id_usuario_modificacion = ?,
                    updated_at = {marca} WHERE id_empresa = ? AND id = ?"),
                (persona, datos.activo, &perfil, usuario, empresa, id),
            ).map_err(error_escritura)?;
        id
    } else {
        super::super::empresas::insertar_id(tx,
                &format!("INSERT INTO erp_clientes (id_empresa, id_persona, activo, perfil, id_usuario_creacion, created_at, updated_at)
                    VALUES (?, ?, ?, ?, ?, {marca}, {marca})"),
                (empresa, persona, datos.activo, &perfil, usuario),
            ).map_err(error_escritura)?
    };
    actualizar_persona(tx, persona, usuario, datos.persona)?;
    Ok((id, persona))
}

pub(in crate::modulos) fn actualizar_persona(
    tx: &mut Conexion,
    persona: u64,
    usuario: u64,
    campos: Vec<(&'static str, Option<String>)>,
) -> mysql::Result<()> {
    let marca = marca(tx);
    let asignaciones = campos
        .iter()
        .map(|(clave, _)| format!("{clave} = ?"))
        .collect::<Vec<_>>()
        .join(", ");
    let parametros = campos
        .into_iter()
        .map(|(_, valor)| Value::from(valor))
        .chain([Value::from(usuario), Value::from(persona)])
        .collect();
    tx.exec_drop(
            &format!("UPDATE personas SET {asignaciones}, id_usuario_modificacion = ?, updated_at = {marca} WHERE id = ?"),
            Params::Positional(parametros),
        )
}

pub(in crate::modulos) fn persona_por_identificacion(
    db: &mut Conexion,
    tipo: u64,
    identificacion: &str,
    nombre: &str,
    usuario: u64,
) -> mysql::Result<u64> {
    asegurar_persona(db, tipo, identificacion, usuario, &[("nombre", Some(nombre))])
}

fn asegurar_persona(
    db: &mut Conexion,
    tipo: u64,
    identificacion: &str,
    usuario: u64,
    campos: &[(&'static str, Option<&str>)],
) -> mysql::Result<u64> {
    let marca = marca(db);
    let conflicto = db.sql(
        "ON DUPLICATE KEY UPDATE id = id",
        "ON CONFLICT (id_tipo_identificacion, identificacion) DO NOTHING",
    );
    let columnas = campos.iter().map(|(columna, _)| *columna).collect::<Vec<_>>().join(",");
    let valores = vec!["?"; campos.len()].join(",");
    let parametros = [tipo.into(), identificacion.into(), usuario.into(), usuario.into()]
        .into_iter().chain(campos.iter().map(|(_, valor)| Value::from(*valor))).collect();
    db.exec_drop(
        &format!(
            "INSERT INTO personas (id_tipo_identificacion,identificacion,id_usuario_creacion,id_usuario_modificacion,
        {columnas},created_at,updated_at)
        VALUES (?,?,?,?,{valores},{marca},{marca}) {conflicto}"
        ),
        Params::Positional(parametros),
    )?;
    db.exec_first("SELECT id FROM personas WHERE id_tipo_identificacion = ? AND identificacion = ? FOR UPDATE",
        (tipo, identificacion))?.ok_or(mysql::Error::DriverError(mysql::DriverError::UnexpectedPacket))
}

pub(in crate::modulos) enum ErrorVinculo {
    Campo(&'static str, &'static str),
    Escritura(ErrorEscritura),
}

impl From<mysql::Error> for ErrorVinculo {
    fn from(error: mysql::Error) -> Self {
        Self::Escritura(error.into())
    }
}

pub(in crate::modulos) fn vincular_para_factura(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    entrada: &HashMap<String, String>,
    mut datos_validados: Option<DatosCliente>,
) -> Result<(u64, String), ErrorVinculo> {
    use super::aplicacion::{validar, validar_identificacion, validar_perfil};
    let campo = |(clave, mensaje)| ErrorVinculo::Campo(clave, mensaje);
    let (tipo, identificacion) = validar_identificacion(entrada).map_err(campo)?;
    db.escritura(|tx| {
        let existente: Option<(u64, bool, String)> = tx.exec_first(
            "SELECT c.id, c.activo AND c.deleted_at IS NULL,
                    TRIM(CONCAT(COALESCE(p.nombre,''),' ',COALESCE(p.apellido,'')))
             FROM erp_clientes c JOIN personas p ON p.id = c.id_persona
             WHERE c.id_empresa = ? AND p.id_tipo_identificacion = ? AND p.identificacion = ?",
            (empresa, tipo, &identificacion),
        )?;
        if let Some((cliente, activo, nombre)) = existente {
            return if activo {
                Ok((cliente, format!("{identificacion} · {nombre}")))
            } else {
                Err(ErrorVinculo::Escritura(ErrorEscritura::Duplicado))
            };
        }

        let persona: Option<u64> = tx.exec_first(
            "SELECT id FROM personas WHERE id_tipo_identificacion = ? AND identificacion = ?",
            (tipo, &identificacion),
        )?;
        let (persona, perfil) = if let Some(persona) = persona {
            let bloqueada: Option<u64> = tx.exec_first(
                "SELECT id FROM personas WHERE id = ? AND id_tipo_identificacion = ? AND identificacion = ? FOR UPDATE",
                (persona, tipo, &identificacion),
            )?;
            (bloqueada.ok_or(ErrorVinculo::Escritura(ErrorEscritura::NoExiste))?, None)
        } else {
            let datos = match datos_validados.take() {
                Some(datos) => datos,
                None => validar(entrada).map_err(campo)?,
            };
            validar_ciudad(tx, &datos).map_err(ErrorVinculo::Escritura)?;
            let campos: Vec<_> = datos.persona.iter()
                .map(|(campo, valor)| (*campo, valor.as_deref()))
                .collect();
            let persona = asegurar_persona(tx, tipo, &identificacion, usuario, &campos)?;
            (persona, Some(datos.perfil))
        };
        // La persona queda bloqueada antes de comprobar si otra solicitud ya vinculó al cliente.
        let existente: Option<(u64, bool)> = tx.exec_first(
            "SELECT id, activo AND deleted_at IS NULL FROM erp_clientes
             WHERE id_empresa = ? AND id_persona = ? FOR UPDATE", (empresa, persona))?;
        let cliente = match existente {
            Some((id, true)) => id,
            Some((_, false)) => return Err(ErrorVinculo::Escritura(ErrorEscritura::Duplicado)),
            None => {
                let marca = marca(tx);
                let perfil = match perfil {
                    Some(perfil) => perfil,
                    None => match datos_validados.take() {
                        Some(datos) => datos.perfil,
                        None => validar_perfil(entrada).map_err(campo)?,
                    },
                };
                super::super::empresas::insertar_id(tx, &format!(
                    "INSERT INTO erp_clientes (id_empresa,id_persona,activo,perfil,id_usuario_creacion,created_at,updated_at)
                     VALUES (?,?,TRUE,?,?,{marca},{marca})"), (empresa, persona, perfil.to_string(), usuario))?
            }
        };
        let nombre: String = tx.exec_first(
            "SELECT TRIM(CONCAT(COALESCE(nombre,''),' ',COALESCE(apellido,''))) FROM personas WHERE id = ? FOR UPDATE",
            (persona,),
        )?.ok_or(ErrorVinculo::Escritura(ErrorEscritura::NoExiste))?;
        Ok((cliente, format!("{identificacion} · {nombre}")))
    })
}

pub(in crate::modulos) fn validar_ciudad(db: &mut Conexion, datos: &DatosCliente) -> Result<(), ErrorEscritura> {
    let ciudad = datos.persona.iter().find(|(campo, _)| *campo == "id_ciudad")
        .and_then(|(_, valor)| valor.as_deref()).and_then(|valor| valor.parse::<u64>().ok());
    if let Some(id) = ciudad
        && db.exec_first::<u64, _>("SELECT id FROM ciudades WHERE id = ?", (id,))?.is_none() {
        return Err(ErrorEscritura::Ubicacion);
    }
    Ok(())
}

impl From<mysql::Error> for ErrorEscritura {
    fn from(error: mysql::Error) -> Self {
        error_escritura(error)
    }
}

fn error_escritura(error: mysql::Error) -> ErrorEscritura {
    match error {
        mysql::Error::MySqlError(error) if error.code == 1062 || error.state == "23505" => {
            ErrorEscritura::Duplicado
        }
        _ => ErrorEscritura::Almacenamiento,
    }
}

impl RepositorioClientes for ClientesSql<'_> {
    fn listar(&mut self, empresa: u64, filtros: &Filtros) -> Result<Pagina, ErrorRepositorio> {
        ClientesLectura(self.0).listar(empresa, filtros)
    }

    fn buscar(&mut self, empresa: u64, id: u64) -> Result<Option<Cliente>, ErrorRepositorio> {
        ClientesLectura(self.0).buscar(empresa, id)
    }
}

impl<D: crate::persistencia::Consulta> RepositorioClientes for ClientesLectura<'_, D> {
    fn listar(&mut self, empresa: u64, filtros: &Filtros) -> Result<Pagina, ErrorRepositorio> {
        let patron = format!("%{}%", filtros.busqueda);
        let aplicar = !filtros.busqueda.is_empty();
        let where_sql = if aplicar {
            format!("{ALCANCE} AND ({BUSQUEDA})")
        } else {
            ALCANCE.to_owned()
        };
        let contar = format!("SELECT COUNT(*) {TABLAS} WHERE {where_sql}");
        let campos = campos(self.0);
        let orden = self.0.sql(
            "p.nombre, p.apellido, c.id",
            "p.nombre, p.apellido NULLS FIRST, c.id",
        );
        let listar = format!(
            "SELECT {campos} {TABLAS} {AUDITORIA} WHERE {where_sql} ORDER BY {orden} LIMIT ? OFFSET ?"
        );
        let limite = filtros.por_pagina;
        let offset = filtros.desplazamiento();
        let (total, filas): (Option<u64>, Vec<Fila>) = if aplicar {
            let params = (
                empresa,
                patron.as_str(),
                patron.as_str(),
                patron.as_str(),
                patron.as_str(),
                patron.as_str(),
            );
            (
                self.0
                    .exec_first(&contar, params)
                    .map_err(|_| ErrorRepositorio)?,
                self.0
                    .exec(
                        &listar,
                        (
                            params.0, params.1, params.2, params.3, params.4, params.5, limite,
                            offset,
                        ),
                    )
                    .map_err(|_| ErrorRepositorio)?,
            )
        } else {
            (
                self.0
                    .exec_first(&contar, (empresa,))
                    .map_err(|_| ErrorRepositorio)?,
                self.0
                    .exec(&listar, (empresa, limite, offset))
                    .map_err(|_| ErrorRepositorio)?,
            )
        };
        Ok(Pagina {
            clientes: filas.into_iter().map(cliente).collect(),
            total: total.unwrap_or(0),
        })
    }

    fn buscar(&mut self, empresa: u64, id: u64) -> Result<Option<Cliente>, ErrorRepositorio> {
        let campos = campos(self.0);
        let sql = format!("SELECT {campos} {TABLAS} {AUDITORIA} WHERE {ALCANCE} AND c.id = ?");
        let fila: Option<Fila> = self
            .0
            .exec_first(sql, (empresa, id))
            .map_err(|_| ErrorRepositorio)?;
        Ok(fila.map(cliente))
    }
}

fn cliente(fila: Fila) -> Cliente {
    let (
        id,
        nombre,
        tipo,
        identificacion,
        correo,
        telefono,
        direccion,
        activo,
        creado_por,
        creado_el,
        modificado_por,
        modificado_el,
    ) = fila;
    Cliente {
        id,
        nombre,
        tipo,
        identificacion,
        correo,
        telefono,
        direccion,
        activo,
        creado_por,
        creado_el,
        modificado_por,
        modificado_el,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use mysql::{Conn, prelude::Queryable};

    #[test]
    #[ignore = "requiere una instancia de MariaDB aislada"]
    fn clientes_mysql_filtra_empresa_bajas_busqueda_y_paginas() {
        let configuracion: serde_json::Value =
            serde_json::from_str(&std::env::var("AITROL_PRUEBA_MYSQL").unwrap()).unwrap();
        assert_eq!(configuracion["base"], "aitrol_rust_clientes_prueba");
        let mut conexion =
            Conn::new(crate::preferencias_mysql::opciones(&configuracion).unwrap()).unwrap();
        for instruccion in [
            "CREATE TABLE users (id BIGINT, name VARCHAR(80), id_empresa BIGINT)",
            "CREATE TABLE personas (id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY, nombre VARCHAR(80), apellido VARCHAR(80),
                id_tipo_identificacion INT, identificacion VARCHAR(30), email VARCHAR(80), telefono VARCHAR(30), direccion VARCHAR(80),
                UNIQUE(id_tipo_identificacion, identificacion), primer_nombre VARCHAR(80), segundo_nombre VARCHAR(80),
                primer_apellido VARCHAR(50), segundo_apellido VARCHAR(50), fecha_nacimiento DATE, observacion TEXT,
                celular VARCHAR(100), urbanizacion VARCHAR(100), etapa VARCHAR(100), manzana VARCHAR(100),
                villa VARCHAR(100), referencia VARCHAR(1000), id_ciudad BIGINT, id_usuario_creacion BIGINT, id_usuario_modificacion BIGINT,
                created_at DATETIME, updated_at DATETIME, foto VARCHAR(255))",
            "CREATE TABLE erp_clientes (id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY, id_empresa BIGINT, id_persona BIGINT, activo TINYINT,
                deleted_at DATETIME, created_at DATETIME, updated_at DATETIME, id_usuario_creacion BIGINT, id_usuario_modificacion BIGINT,
                perfil JSON, documentos JSON)",
            "INSERT INTO personas (id, nombre, apellido, id_tipo_identificacion, identificacion, email, telefono, direccion)
                VALUES (1, 'Ana', 'Paz', 1, '0123456789', 'ana@example.invalid', NULL, NULL),
                (2, 'Beto', 'Paz', 1, '0123456788', NULL, NULL, NULL)",
            "INSERT INTO erp_clientes (id, id_empresa, id_persona, activo, deleted_at, created_at, updated_at, id_usuario_creacion, id_usuario_modificacion)
                VALUES (10, 7, 1, 1, NULL, NULL, NULL, NULL, NULL),
                (11, 7, 2, 0, NULL, NULL, NULL, NULL, NULL),
                (12, 8, 1, 1, NULL, NULL, NULL, NULL, NULL),
                (13, 8, 2, 1, '2026-01-01', NULL, NULL, NULL, NULL)",
        ] {
            conexion.query_drop(instruccion).unwrap();
        }
        let pagina = Filtros::nuevos("", 2, 1).unwrap();
        let mut conexion = Conexion::Maria(conexion);
        let mut repositorio = ClientesSql(&mut conexion);
        let listado = repositorio.listar(7, &pagina).unwrap();
        assert_eq!(listado.total, 2);
        assert_eq!(listado.clientes[0].id, 11);
        assert_eq!(
            repositorio
                .listar(7, &Filtros::nuevos("ana paz", 1, 20).unwrap())
                .unwrap()
                .total,
            1
        );
        assert_eq!(
            repositorio.buscar(7, 10).unwrap().unwrap().identificacion,
            "0123456789"
        );
        assert!(repositorio.buscar(7, 12).unwrap().is_none());
        assert!(repositorio.buscar(8, 13).unwrap().is_none());
        let formulario = |documento: &str, nombre: &str| {
            crate::modulos::clientes::aplicacion::validar(&std::collections::HashMap::from([
                ("tipo_identificacion".to_owned(), "cedula".to_owned()),
                ("identificacion".to_owned(), documento.to_owned()),
                ("nombres".to_owned(), nombre.to_owned()),
                ("apellidos".to_owned(), "Paz".to_owned()),
                ("activo".to_owned(), "1".to_owned()),
            ]))
            .unwrap()
        };
        assert!(matches!(
            repositorio.guardar(7, 1, Some(12), formulario("0123456789", "Otra empresa")),
            Err(ErrorEscritura::NoExiste)
        ));
        repositorio
            .guardar(7, 1, Some(10), formulario("0123456789", "Ana María"))
            .unwrap();
        assert_eq!(
            repositorio.editar(7, 10).unwrap().unwrap().valor("nombres"),
            "Ana María"
        );
        assert!(matches!(
            repositorio.guardar(7, 1, None, formulario("0123456789", "Nombre duplicado")),
            Err(ErrorEscritura::Duplicado)
        ));
        assert_eq!(
            repositorio.buscar(7, 10).unwrap().unwrap().nombre,
            "Ana María Paz"
        );
        repositorio
            .guardar(7, 1, None, formulario("0123456787", "Cristina"))
            .unwrap();
        let nuevos = repositorio
            .listar(7, &Filtros::nuevos("Cristina", 1, 20).unwrap())
            .unwrap();
        assert_eq!(nuevos.total, 1);
        repositorio.eliminar(7, nuevos.clientes[0].id).unwrap();
        assert!(
            repositorio
                .buscar(7, nuevos.clientes[0].id)
                .unwrap()
                .is_none()
        );
        let db = repositorio.0;
        for sql in [
            "CREATE TABLE erp_sucursales (id BIGINT, id_empresa BIGINT, nombre VARCHAR(80))",
            "INSERT INTO erp_sucursales VALUES (1, 7, 'Matriz')",
            "CREATE TABLE com_documentos (id BIGINT, id_empresa BIGINT, id_sucursal BIGINT, id_cliente BIGINT,
                id_documento_origen BIGINT, numero VARCHAR(30), fecha DATE, total BIGINT, datos_factura JSON,
                anulado_at DATETIME, modulo VARCHAR(20), tipo VARCHAR(20), tercero VARCHAR(100))",
            "CREATE TABLE cb_operaciones (id BIGINT, id_empresa BIGINT, id_sucursal BIGINT, id_factura_venta BIGINT,
                id_reversa_de BIGINT, fecha DATE, tipo VARCHAR(20), importe BIGINT, referencia VARCHAR(100), concepto VARCHAR(100))",
            r#"INSERT INTO com_documentos VALUES
                (1,7,1,10,NULL,'001-001-0001','2026-01-01',10000,'{"plazo_dias":2}',NULL,'ventas','documentos','Ana'),
                (2,7,1,10,1,'RET-1','2026-01-02',500,NULL,NULL,'ventas','retenciones','Ana'),
                (3,7,1,10,1,'NC-1','2026-01-02',1000,NULL,NULL,'ventas','notas-credito','Ana'),
                (4,7,1,10,1,'ND-1','2026-01-02',200,NULL,'2026-01-03 03:00:00','ventas','notas-debito','Ana'),
                (5,7,2,10,NULL,'OTRA-SUCURSAL','2026-01-01',99999,NULL,NULL,'ventas','documentos','Ana')"#,
            "INSERT INTO cb_operaciones VALUES (1,7,1,1,NULL,'2026-01-03','ingreso',3000,'REF-1','Cobro'),
                (2,7,1,1,NULL,'2026-01-03','ingreso',2500,'REF-2','Cobro'), (3,7,1,1,2,'2026-01-04','reversa',2500,NULL,'Reversa')",
        ] {
            db.exec_drop(sql, ()).unwrap();
        }
        let reporte = super::super::cartera::reporte(
            db,
            7,
            1, 2026, "Matriz",
            super::super::cartera::Reporte::Estado(10),
            &std::collections::HashMap::from([("corte".into(), "2026-02-01".into())]),
            true, false,
        )
        .unwrap();
        assert!(reporte.contains("USD 55.00"));
        assert!(reporte.contains("001-001-0001"));
        assert!(!reporte.contains("OTRA-SUCURSAL"));
    }
}
