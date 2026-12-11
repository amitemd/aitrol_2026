use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::persistencia::{Conexion, Consulta};

use super::{Error, Sesion, datos};

mod nombres;

pub(super) fn explorar(db: &mut Conexion, sesion: &Sesion) -> Result<Value, Error> {
    let esquema = db.sql("DATABASE()", "'public'");
    let objetos = db.sql(
        "t.table_type='BASE TABLE'",
        "(t.table_type='BASE TABLE' OR (t.table_type='VIEW' AND t.is_insertable_into='YES'
            AND obj_description(to_regclass(format('%I.%I', t.table_schema, t.table_name)), 'pg_class')
                = 'Aitrol: nombres fisicos v1'))",
    );
    let filas: Vec<(String, String, String)> = db.exec(
        format!("SELECT c.table_name, c.column_name, c.data_type
            FROM information_schema.columns c
            JOIN information_schema.tables t ON t.table_schema=c.table_schema AND t.table_name=c.table_name
            WHERE c.table_schema={esquema} AND {objetos}
            ORDER BY c.table_name, c.ordinal_position"),
        (),
    )?;
    let mut tablas: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for (tabla, columna, tipo) in filas {
        tablas.entry(tabla).or_default().push((columna, tipo));
    }
    let relaciones = relaciones(db)?;
    let mut objetos = Vec::with_capacity(tablas.len());
    for (tabla, columnas) in tablas {
        let origen_sql = super::consultas::alias_disponible(&tabla, &sesion.cuenta);
        let disponibles: Vec<_> = datos::OPERACIONES
            .iter()
            .filter(|op| op.tabla == tabla)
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
            .collect();
        let autorizadas: Vec<_> = disponibles
            .iter()
            .copied()
            .filter(|op| op.permitida(sesion))
            .collect();
        let operaciones: Vec<_> = autorizadas
            .iter()
            .map(|op| json!({"id":op.id, "etiqueta":op.etiqueta, "categoria":op.categoria,
                "modificar":op.modificar,"requeridos":op.requeridos}))
            .collect();
        let campos: Vec<_> = columnas.iter().map(|(columna, tipo)| {
            let vinculos: Vec<_> = datos::VINCULOS.iter().filter(|vinculo| vinculo.columna == columna)
                .filter_map(|vinculo| {
                    let destinos: Vec<_> = autorizadas.iter().filter(|op| op.permite(vinculo.alias))
                        .map(|op| json!({
                            "id":op.id,"origen":datos::origen(op.id, vinculo.alias),
                            "etiqueta": etiqueta_del_vinculo(op, vinculo),
                        })).collect();
                    (!destinos.is_empty()).then(|| json!({
                        "alias":vinculo.alias,"etiqueta":vinculo.etiqueta,"control":vinculo.control,"operaciones":destinos
                    }))
                }).collect();
            let tipo = tipo_visible(tipo);
            let (etiqueta, descripcion, interno) = nombres::campo(&tabla, columna, tipo);
            let relacion = (!interno).then(|| relaciones.get(&(tabla.clone(), columna.clone())))
                .flatten().map(|(destino, campo, obligatoria)| {
                    let etiqueta = nombres::tabla(destino);
                    json!({"tabla":nombres::alias_tabla(destino, &etiqueta),
                        "etiqueta":etiqueta, "referencia":nombres::referencia(destino, Some(campo)),
                        "obligatoria":obligatoria})
                });
            let sql = origen_sql.filter(|alias| super::consultas::columna_disponible(alias, columna)).map(|_| columna);
            json!({"etiqueta":etiqueta,"descripcion":descripcion,"referencia":nombres::referencia(&tabla, Some(columna)),"sql":sql,
                "tipo":tipo,"interno":interno,"vinculos":vinculos,"relacion":relacion})
        }).collect();
        let etiqueta = nombres::tabla(&tabla);
        let alias = nombres::alias_tabla(&tabla, &etiqueta);
        let disponibilidad = if disponibles.is_empty() {
            "consulta"
        } else if autorizadas.is_empty() {
            "permiso"
        } else {
            "vinculable"
        };
        objetos.push((
            operaciones.is_empty(),
            etiqueta.clone(),
            json!({"alias":alias,"etiqueta":etiqueta,"modulo":nombres::modulo(&tabla),
                "descripcion":nombres::descripcion(&tabla),"referencia":nombres::referencia(&tabla, None),
                "disponibilidad":disponibilidad,"campos":campos,"operaciones":operaciones,"sql":origen_sql}),
        ));
    }
    objetos.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    Ok(json!({"tablas":objetos.into_iter().map(|(_, _, tabla)| tabla).collect::<Vec<_>>()}))
}

type Relaciones = BTreeMap<(String, String), (String, String, bool)>;

fn relaciones(db: &mut Conexion) -> Result<Relaciones, Error> {
    let filas: Vec<(String, String, String, String, bool)> = if db.sql("maria", "pg") == "maria" {
        db.exec("SELECT k.table_name,k.column_name,k.referenced_table_name,k.referenced_column_name,c.is_nullable='NO'
            FROM information_schema.key_column_usage k JOIN information_schema.columns c
              ON c.table_schema=k.table_schema AND c.table_name=k.table_name AND c.column_name=k.column_name
            WHERE k.table_schema=DATABASE() AND k.referenced_table_schema=DATABASE()
              AND k.referenced_table_name IS NOT NULL ORDER BY k.constraint_name,k.ordinal_position", ())?
    } else {
        let mapa: Option<bool> = db.exec_first("SELECT CASE WHEN to_regclass('aitrol_datos.sis_mapa_nombres') IS NULL THEN FALSE
            ELSE has_table_privilege(to_regclass('aitrol_datos.sis_mapa_nombres'), 'SELECT') END", ())?;
        let alias = if mapa == Some(true) {
            "SELECT 'aitrol_datos',m.sis_tabla_fisica,c.fisico,m.sis_tabla_logica,c.logico
             FROM aitrol_datos.sis_mapa_nombres m
             CROSS JOIN LATERAL jsonb_to_recordset(m.sis_columnas) AS c(logico text,fisico text)
             UNION ALL "
        } else { "" };
        db.exec(format!("WITH aliases(esquema,tabla,columna,logica,campo) AS ({alias}
            SELECT table_schema,table_name,column_name,table_name,column_name
            FROM information_schema.columns WHERE table_schema='public')
            SELECT origen.logica,origen.campo,destino.logica,destino.campo,a.attnotnull
            FROM pg_constraint fk JOIN pg_class t ON t.oid=fk.conrelid
            JOIN pg_namespace nt ON nt.oid=t.relnamespace JOIN pg_class ot ON ot.oid=fk.confrelid
            JOIN pg_namespace no ON no.oid=ot.relnamespace
            CROSS JOIN LATERAL generate_subscripts(fk.conkey,1) AS pos(i)
            JOIN pg_attribute a ON a.attrelid=t.oid AND a.attnum=fk.conkey[pos.i]
            JOIN pg_attribute o ON o.attrelid=ot.oid AND o.attnum=fk.confkey[pos.i]
            JOIN aliases origen ON origen.esquema=nt.nspname AND origen.tabla=t.relname AND origen.columna=a.attname
            JOIN aliases destino ON destino.esquema=no.nspname AND destino.tabla=ot.relname AND destino.columna=o.attname
            WHERE fk.contype='f' ORDER BY fk.conname,pos.i"), ())?
    };
    let mut resultado: Relaciones = filas.into_iter().map(|(tabla, columna, destino, campo, obligatoria)|
        ((tabla, columna), (destino, campo, obligatoria))).collect();
    resultado.entry(("users".into(), "id_especialidad_ambulatoria".into()))
        .or_insert_with(|| ("amb_catalogos_agenda".into(), "id".into(), false));
    Ok(resultado)
}

fn etiqueta_del_vinculo(operacion: &datos::Operacion, vinculo: &datos::Vinculo) -> &'static str {
    match (operacion.categoria, vinculo.alias) {
        ("especialidad", datos::NOMBRE) => "Nombre de la especialidad",
        ("consultorio", datos::NOMBRE) => "Nombre del consultorio o quirófano",
        ("seguro", datos::NOMBRE) => "Nombre del seguro o convenio",
        ("especialidad", datos::REGISTRO) => "Especialidad a modificar",
        ("consultorio", datos::REGISTRO) => "Consultorio o quirófano a modificar",
        ("seguro", datos::REGISTRO) => "Seguro o convenio a modificar",
        _ => vinculo.etiqueta,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn usa_alias_sin_prefijo_y_distingue_tablas_de_modulos_distintos() {
        let alias = |tabla| nombres::alias_tabla(tabla, &nombres::tabla(tabla));
        assert_eq!(alias("af_activos"), "activos");
        assert_eq!(alias("amb_catalogos_agenda"), "catalogos_agenda");
        assert_eq!(alias("personas"), "personas");
        assert_eq!(alias("users"), "usuarios");
        assert_eq!(alias("cb_asientos"), alias("co_asientos"));
        assert_ne!(nombres::modulo("cb_asientos"), nombres::modulo("co_asientos"));
        assert_ne!(nombres::referencia("cb_asientos", None), nombres::referencia("co_asientos", None));
        assert_eq!(alias("zzxyz_xqxq"), nombres::referencia("zzxyz_xqxq", None));
    }

    #[test]
    fn presenta_pistas_utiles_y_oculta_identificadores_tecnicos() {
        assert_eq!(nombres::tabla("amb_registros"), "Registros de Ambulatorio");
        assert_eq!(
            nombres::campo("amb_registros", "id_turno", "Número").0,
            "Turno relacionado"
        );
        assert_eq!(
            nombres::campo("personas", "apellido", "Texto").0,
            "Apellidos de la persona"
        );
        assert!(nombres::campo("users", "password", "Texto").2);
        assert_eq!(
            nombres::campo("users", "password", "Texto").0,
            "Dato protegido"
        );
        assert!(nombres::tabla("zzxyz_xqxq").starts_with("Objeto de datos T-"));
        let campo = nombres::campo("zzxyz_xqxq", "xxzzqq", "Texto").0;
        assert!(campo.starts_with("Dato de texto · C-") && !campo.contains("xxzzqq"));
        assert_ne!(
            nombres::referencia("personas", Some("id")),
            nombres::referencia("erp_clientes", Some("id"))
        );
    }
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
