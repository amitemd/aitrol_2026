use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::persistencia::{Conexion, Consulta};

use super::{Error, Sesion, datos};

pub(super) fn explorar(db: &mut Conexion, sesion: &Sesion) -> Result<Value, Error> {
    let esquema = db.sql("DATABASE()", "'public'");
    let filas: Vec<(String, String, String)> = db.exec(
        format!("SELECT c.table_name, c.column_name, c.data_type
            FROM information_schema.columns c
            JOIN information_schema.tables t ON t.table_schema=c.table_schema AND t.table_name=c.table_name
            WHERE c.table_schema={esquema} AND t.table_type='BASE TABLE'
            ORDER BY c.table_name, c.ordinal_position"),
        (),
    )?;
    let mut tablas: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for (tabla, columna, tipo) in filas {
        tablas.entry(tabla).or_default().push((columna, tipo));
    }
    let mut objetos = Vec::with_capacity(tablas.len());
    for (indice, (tabla, columnas)) in tablas.into_iter().enumerate() {
        let operaciones: Vec<_> = datos::OPERACIONES
            .iter()
            .filter(|op| op.tabla == tabla && op.permitida(sesion))
            .filter(|op| {
                op.requeridos.iter().all(|alias| {
                    datos::VINCULOS.iter().any(|vinculo| {
                        vinculo.alias == *alias
                            && columnas
                                .iter()
                                .any(|(columna, _)| columna == vinculo.columna)
                    })
                })
            })
            .map(|op| json!({"id":op.id, "etiqueta":op.etiqueta, "requeridos":op.requeridos}))
            .collect();
        let campos: Vec<_> = columnas.iter().enumerate().map(|(posicion, (columna, tipo))| {
            let vinculos: Vec<_> = datos::VINCULOS.iter().filter(|vinculo| vinculo.columna == columna)
                .filter_map(|vinculo| {
                    let destinos: Vec<_> = datos::OPERACIONES.iter()
                        .filter(|op| op.permite(vinculo.alias)
                            && operaciones.iter().any(|operacion| operacion["id"] == op.id))
                        .map(|op| json!({"id":op.id,"origen":datos::origen(op.id, vinculo.alias)})).collect();
                    (!destinos.is_empty()).then(|| json!({
                        "alias":vinculo.alias,"etiqueta":vinculo.etiqueta,"control":vinculo.control,"operaciones":destinos
                    }))
                }).collect();
            let etiqueta = etiqueta_campo(&tabla, columna)
                .map(str::to_owned).unwrap_or_else(|| format!("Campo {:02}", posicion + 1));
            json!({"etiqueta":etiqueta,"tipo":tipo_visible(tipo),"vinculos":vinculos})
        }).collect();
        let etiqueta = etiqueta_tabla(&tabla)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Tabla {:03}", indice + 1));
        objetos.push((
            operaciones.is_empty(),
            etiqueta.clone(),
            json!({"etiqueta":etiqueta,"campos":campos,"operaciones":operaciones}),
        ));
    }
    objetos.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    Ok(json!({"tablas":objetos.into_iter().map(|(_, _, tabla)| tabla).collect::<Vec<_>>()}))
}

fn etiqueta_tabla(tabla: &str) -> Option<&'static str> {
    Some(match tabla {
        "amb_catalogos_agenda" => "Catálogos de Ambulatorio",
        "users" => "Profesionales y usuarios",
        "erp_clientes" => "Clientes",
        "erp_proveedores" => "Proveedores",
        "erp_sucursales" => "Sucursales",
        "erp_empresas" => "Empresas",
        "amb_pacientes" => "Pacientes",
        "amb_turnos" => "Turnos de Ambulatorio",
        "amb_registros" => "Registros de Ambulatorio",
        "hosp_camas" => "Camas",
        "hosp_estancias" => "Estancias hospitalarias",
        "hosp_habitaciones" => "Habitaciones hospitalarias",
        "hosp_pisos" => "Pisos hospitalarios",
        _ => return None,
    })
}

fn etiqueta_campo(tabla: &str, columna: &str) -> Option<&'static str> {
    Some(match (tabla, columna) {
        ("amb_catalogos_agenda", "campo") => "Categoría del catálogo",
        ("amb_catalogos_agenda", "es_quirofano") => "Es quirófano",
        ("users", "id_especialidad_ambulatoria") => "Especialidad asignada",
        (_, "id") => "Registro",
        (_, "nombre" | "name") => "Nombre",
        (_, "activo" | "estado") => "Estado",
        (_, "created_at") => "Fecha de creación",
        (_, "updated_at") => "Última modificación",
        _ => return None,
    })
}

fn tipo_visible(tipo: &str) -> &'static str {
    match tipo {
        "bigint" | "integer" | "smallint" | "int" | "mediumint" | "tinyint" | "decimal"
        | "numeric" | "double precision" | "float" | "double" | "real" => "Número",
        "char" | "varchar" | "character varying" | "character" | "text" | "mediumtext"
        | "longtext" | "tinytext" => "Texto",
        "date" => "Fecha",
        "timestamp" | "datetime" | "timestamp without time zone" | "timestamp with time zone" => {
            "Fecha y hora"
        }
        "boolean" | "bit" => "Sí / No",
        _ => "Otro",
    }
}
