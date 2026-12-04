use serde_json::{Value, json};

use super::{
    Clase,
    archivo::{Fila, normalizar},
};
use crate::persistencia::{Conexion, Consulta};

pub struct Tarea {
    pub id: String,
    pub archivo: String,
    pub estado: String,
    pub total: u64,
    pub procesadas: u64,
    pub nuevas: u64,
    pub existentes: u64,
    pub omitidas: u64,
    pub error: Option<String>,
    pub creada: Option<String>,
    pub segundos: Option<i64>,
}

fn id_sql(db: &impl Consulta) -> &str {
    db.sql("CAST(id AS CHAR)", "CAST(id AS TEXT)")
}

pub fn historial(db: &mut Conexion, clase: Clase, ambito: u64) -> mysql::Result<Vec<Tarea>> {
    let id = id_sql(db);
    let fecha = db.sql("CAST(created_at AS CHAR)", "CAST(created_at AS TEXT)");
    let segundos = db.sql(
        "TIMESTAMPDIFF(SECOND, inicio_progreso, updated_at)",
        "CAST(EXTRACT(EPOCH FROM (updated_at - inicio_progreso)) AS BIGINT)",
    );
    let llave = clase.ambito();
    let tabla = clase.tabla();
    let filas = db.exec::<(String, String, String, u64, u64, u64, u64, u64, Option<String>, Option<String>, Option<i64>), _>(
        format!("SELECT {id}, archivo, estado, COALESCE(total,0), COALESCE(procesadas,0), COALESCE(importadas,0),
            COALESCE(existentes,0), COALESCE(omitidas,0), error, {fecha}, {segundos}
            FROM {tabla} WHERE {llave} = ? ORDER BY CASE WHEN estado IN ('pendiente','preparando','procesando','por_confirmar') THEN 0 ELSE 1 END, created_at DESC LIMIT 30"),
        (ambito,),
    )?;
    Ok(filas
        .into_iter()
        .map(
            |(
                id,
                archivo,
                estado,
                total,
                procesadas,
                nuevas,
                existentes,
                omitidas,
                error,
                creada,
                segundos,
            )| Tarea {
                id,
                archivo,
                estado,
                total,
                procesadas,
                nuevas,
                existentes,
                omitidas,
                error,
                creada,
                segundos,
            },
        )
        .collect())
}

pub fn crear(
    db: &mut Conexion,
    clase: Clase,
    ambito: u64,
    usuario: u64,
    id: &str,
    archivo: &str,
    excel: bool,
) -> mysql::Result<()> {
    let marca = super::super::persistencia::marca(db);
    match clase {
        Clase::Productos => db.exec_drop(&format!("INSERT INTO inv_importaciones (id,id_empresa,id_usuario,archivo,formato,estado,created_at,updated_at)
            VALUES (?,?,?,?,?,'preparando',{marca},{marca})"), (id, ambito, usuario, archivo, if excel { "xlsx" } else { "csv" })),
        Clase::Personas => db.exec_drop(&format!("INSERT INTO personas_importaciones (id,id_usuario,archivo,estado,created_at,updated_at)
            VALUES (?,?,?,'preparando',{marca},{marca})"), (id, usuario, archivo)),
    }
}

pub fn preparar(db: &mut Conexion, ambito: u64, id: &str, filas: &[Fila]) -> mysql::Result<()> {
    let marca = super::super::persistencia::marca(db);
    let stock = filas.iter().filter(|fila| tiene_existencias(fila)).count();
    let json = json!({"rust_filas": filas, "filas_existencias": stock}).to_string();
    db.exec_drop(&format!("UPDATE inv_importaciones SET preparacion = ?, total = ?, estado = 'por_confirmar', updated_at = {marca}
        WHERE id = ? AND id_empresa = ? AND estado = 'preparando'"), (json, filas.len(), id, ambito))
}

fn tiene_existencias(fila: &Fila) -> bool {
    fila.get("cantidad_inicial").is_some_and(|s| {
        let valor = s.replace(',', ".");
        valor
            .parse::<f64>()
            .map_or(true, |n| !n.is_finite() || n > 0.0)
    })
}

pub fn preparada(
    db: &mut Conexion,
    ambito: u64,
    id: &str,
) -> mysql::Result<Option<(String, Value)>> {
    let fila: Option<(String, Option<String>)> = db.exec_first(
        "SELECT archivo, preparacion FROM inv_importaciones WHERE id = ? AND id_empresa = ? AND estado = 'por_confirmar'",
        (id, ambito),
    )?;
    Ok(fila.and_then(|(nombre, json)| {
        let datos: Value = serde_json::from_str(&json?).ok()?;
        datos["rust_filas"].is_array().then_some((nombre, datos))
    }))
}

pub fn confirmar(db: &mut Conexion, ambito: u64, id: &str) -> mysql::Result<Option<Vec<Fila>>> {
    db.escritura(|db| {
        if db
            .exec_first::<String, _>(
                "SELECT estado FROM inv_importaciones WHERE id = ? AND id_empresa = ? FOR UPDATE",
                (id, ambito),
            )?
            .as_deref()
            != Some("por_confirmar")
        {
            return Ok(None);
        }
        let Some((_, datos)) = preparada(db, ambito, id)? else {
            return Ok(None);
        };
        let filas: Vec<Fila> = serde_json::from_value(datos["rust_filas"].clone())
            .map_err(|_| mysql::Error::IoError(std::io::Error::other("Preparación inválida")))?;
        if filas.iter().any(tiene_existencias) {
            return Ok(None);
        }
        let marca = super::super::persistencia::marca(db);
        db.exec_drop(
            &format!(
                "UPDATE inv_importaciones SET estado = 'procesando', inicio_progreso = {marca},
            confirmada_en = {marca}, updated_at = {marca} WHERE id = ? AND id_empresa = ?"
            ),
            (id, ambito),
        )?;
        Ok(Some(filas))
    })
}

pub fn fallar(
    db: &mut Conexion,
    clase: Clase,
    ambito: u64,
    id: &str,
    error: &str,
) -> mysql::Result<()> {
    let marca = super::super::persistencia::marca(db);
    db.exec_drop(
        &format!(
            "UPDATE {} SET estado = 'fallida', error = ?, updated_at = {marca}
        WHERE id = ? AND {} = ? AND estado IN ('preparando','procesando')",
            clase.tabla(),
            clase.ambito()
        ),
        (error, id, ambito),
    )
}

pub fn procesar(
    db: &mut Conexion,
    clase: Clase,
    ambito: u64,
    usuario: u64,
    id: &str,
    filas: &[Fila],
) -> mysql::Result<()> {
    let tabla = clase.tabla();
    let llave = clase.ambito();
    let marca = super::super::persistencia::marca(db);
    db.exec_drop(&format!("UPDATE {tabla} SET estado = 'procesando', total = ?, inicio_progreso = {marca}, updated_at = {marca}
        WHERE id = ? AND {llave} = ? AND estado IN ('preparando','procesando')"), (filas.len(), id, ambito))?;
    let mut catalogos = Catalogos::default();
    for lote in filas.chunks(100) {
        db.escritura(|db| -> mysql::Result<()> {
            let (mut nuevas, mut existentes, mut omitidas) = (0, 0, 0);
            for fila in lote {
                let resultado = match clase {
                    Clase::Productos => producto(db, ambito, usuario, fila, &mut catalogos)?,
                    Clase::Personas => persona(db, usuario, fila)?,
                };
                match resultado {
                    FilaGuardada::Nueva => nuevas += 1,
                    FilaGuardada::Existente => existentes += 1,
                    FilaGuardada::Omitida => omitidas += 1,
                }
            }
            db.exec_drop(
                &format!(
                    "UPDATE {tabla} SET procesadas = procesadas + ?, importadas = importadas + ?,
              existentes = existentes + ?, omitidas = omitidas + ?, updated_at = {marca}
              WHERE id = ? AND {llave} = ? AND estado = 'procesando'"
                ),
                (lote.len(), nuevas, existentes, omitidas, id, ambito),
            )
        })?;
    }
    let limpiar = if clase == Clase::Productos {
        ", preparacion = NULL"
    } else {
        ""
    };
    db.exec_drop(
        &format!(
            "UPDATE {tabla} SET estado = 'completada', updated_at = {marca}{limpiar}
        WHERE id = ? AND {llave} = ? AND estado = 'procesando'"
        ),
        (id, ambito),
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum FilaGuardada {
    Nueva,
    Existente,
    Omitida,
}

fn campo(fila: &Fila, clave: &str, max: usize) -> Option<String> {
    let campo = fila.get(clave)?;
    (!campo.is_empty() && !campo.contains('\0')).then(|| campo.chars().take(max).collect())
}

fn fecha(texto: Option<String>) -> Option<String> {
    let texto = texto?;
    let normal = if let Some((d, resto)) = texto.split_once('/') {
        let (m, a) = resto.split_once('/')?;
        format!("{a}-{m:0>2}-{d:0>2}")
    } else if texto.bytes().all(|b| b.is_ascii_digit()) {
        // Calendario habitual de Excel de Windows, incluido el ajuste por 1900.
        let dias = texto.parse::<u32>().ok()?;
        if !(1..=100_000).contains(&dias) || dias == 60 {
            return None;
        }
        let mut dias = dias - 1 - u32::from(dias > 60);
        let mut a = 1900;
        while dias >= if bisiesto(a) { 366 } else { 365 } {
            dias -= if bisiesto(a) { 366 } else { 365 };
            a += 1;
        }
        let mut m = 1;
        while dias >= dias_mes(a, m) {
            dias -= dias_mes(a, m);
            m += 1;
        }
        format!("{a:04}-{m:02}-{:02}", dias + 1)
    } else {
        texto
    };
    let (a, resto) = normal.split_once('-')?;
    let (m, d) = resto.split_once('-')?;
    let (a, m, d) = (
        a.parse::<u32>().ok()?,
        m.parse::<u32>().ok()?,
        d.parse::<u32>().ok()?,
    );
    (a >= 1900 && a <= 9999 && (1..=dias_mes(a, m)).contains(&d))
        .then(|| format!("{a:04}-{m:02}-{d:02}"))
}

fn bisiesto(a: u32) -> bool {
    a % 4 == 0 && (a % 100 != 0 || a % 400 == 0)
}

fn dias_mes(a: u32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(bisiesto(a)),
        _ => 0,
    }
}

fn persona(db: &mut Conexion, usuario: u64, fila: &Fila) -> mysql::Result<FilaGuardada> {
    let Some(mut identificacion) = campo(fila, "identificacion", 60).map(|s| s.to_uppercase())
    else {
        return Ok(FilaGuardada::Omitida);
    };
    let digitos = identificacion.bytes().all(|b| b.is_ascii_digit());
    let tipo = match normalizar(fila.get("tipo").map_or("", String::as_str)).as_str() {
        "1" | "c" | "05" | "cedula" => 1_u64,
        "2" | "r" | "04" | "ruc" => 2,
        "3" | "p" | "06" | "pasaporte" => 3,
        "" if digitos && matches!(identificacion.len(), 9 | 10) => 1,
        "" if digitos && matches!(identificacion.len(), 12 | 13) => 2,
        "" if identificacion.bytes().any(|b| b.is_ascii_digit())
            && identificacion.bytes().any(|b| b.is_ascii_alphabetic()) =>
        {
            3
        }
        _ => return Ok(FilaGuardada::Omitida),
    };
    let largo = if tipo == 1 { 10 } else { 13 };
    if tipo != 3 {
        if digitos && identificacion.len() + 1 == largo {
            identificacion.insert(0, '0');
        }
        if !digitos || identificacion.len() != largo || identificacion.bytes().all(|b| b == b'0') {
            return Ok(FilaGuardada::Omitida);
        }
    } else if identificacion.len() > 30
        || !identificacion.as_bytes()[0].is_ascii_alphanumeric()
        || !identificacion
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"./-".contains(&b))
    {
        return Ok(FilaGuardada::Omitida);
    }
    let partes = [
        ("primer_nombre", 80),
        ("segundo_nombre", 80),
        ("primer_apellido", 50),
        ("segundo_apellido", 50),
    ]
    .map(|(clave, max)| campo(fila, clave, max));
    let juntar = |par: &[Option<String>]| {
        let nombre = par
            .iter()
            .filter_map(Option::as_deref)
            .collect::<Vec<_>>()
            .join(" ");
        (!nombre.is_empty()).then_some(nombre)
    };
    let Some(nombre) = juntar(&partes[..2]).or_else(|| campo(fila, "nombre", 255)) else {
        return Ok(FilaGuardada::Omitida);
    };
    let apellido = juntar(&partes[2..]).or_else(|| campo(fila, "apellido", 100));
    let marca = super::super::persistencia::marca(db);
    let sql = format!("INSERT INTO personas (id_tipo_identificacion,identificacion,nombre,apellido,primer_nombre,segundo_nombre,primer_apellido,segundo_apellido,
        telefono,celular,direccion,email,fecha_nacimiento,urbanizacion,etapa,manzana,villa,referencia,id_usuario_creacion,id_usuario_modificacion,created_at,updated_at)
        VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})");
    let valores = vec![
        mysql::Value::from(tipo),
        identificacion.into(),
        nombre.into(),
        apellido.into(),
        partes[0].clone().into(),
        partes[1].clone().into(),
        partes[2].clone().into(),
        partes[3].clone().into(),
        campo(fila, "telefono", 100).into(),
        campo(fila, "celular", 100).into(),
        campo(fila, "direccion", 255).into(),
        campo(fila, "email", 500).into(),
        fecha(campo(fila, "fecha_nacimiento", 30)).into(),
        campo(fila, "urbanizacion", 100).into(),
        campo(fila, "etapa", 100).into(),
        campo(fila, "manzana", 100).into(),
        campo(fila, "villa", 100).into(),
        campo(fila, "referencia", 1000).into(),
        usuario.into(),
        usuario.into(),
    ];
    insertar(db, &sql, valores)
}

#[derive(Default)]
struct Catalogos(std::collections::HashMap<(&'static str, String), (u64, String)>);

impl Catalogos {
    fn obtener(
        &mut self,
        db: &mut Conexion,
        empresa: u64,
        usuario: u64,
        tabla: &'static str,
        nombre: &str,
    ) -> mysql::Result<(u64, String)> {
        let palabra = nombre.split_whitespace().collect::<Vec<_>>().join(" ");
        let clave = (tabla, palabra.to_lowercase());
        if let Some(registro) = self.0.get(&clave) {
            return Ok(registro.clone());
        }
        let sql = format!(
            "SELECT id, nombre FROM {tabla} WHERE id_empresa = ? AND (LOWER(nombre) = ? OR LOWER(codigo) = ?) ORDER BY id LIMIT 1"
        );
        let existente: Option<(u64, String)> =
            db.exec_first(&sql, (empresa, &clave.1, &clave.1))?;
        let valor = if let Some(valor) = existente {
            valor
        } else {
            let marca = super::super::persistencia::marca(db);
            let codigo = format!(
                "IMP-{}",
                super::identificador().ok_or_else(|| mysql::Error::IoError(
                    std::io::Error::other("No se pudo crear código")
                ))?
            );
            db.exec_drop(&format!("INSERT INTO {tabla} (id_empresa,codigo,nombre,id_usuario_creacion,created_at,updated_at)
                VALUES (?,?,?,?,{marca},{marca})"), (empresa, &codigo, &palabra, usuario))?;
            db.exec_first(
                format!("SELECT id,nombre FROM {tabla} WHERE id_empresa = ? AND codigo = ?"),
                (empresa, &codigo),
            )?
            .ok_or_else(|| mysql::Error::IoError(std::io::Error::other("Catálogo no registrado")))?
        };
        self.0.insert(clave, valor.clone());
        Ok(valor)
    }
}

fn producto(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    fila: &Fila,
    catalogos: &mut Catalogos,
) -> mysql::Result<FilaGuardada> {
    let (Some(codigo), Some(nombre), Some(unidad)) = (
        campo(fila, "codigo", 61),
        campo(fila, "nombre", 256),
        campo(fila, "unidad", 31),
    ) else {
        return Ok(FilaGuardada::Omitida);
    };
    let codigo = codigo.to_uppercase();
    if codigo.chars().count() > 60
        || nombre.chars().count() > 255
        || unidad.chars().count() > 30
        || tiene_existencias(fila)
    {
        return Ok(FilaGuardada::Omitida);
    }
    let tipo = fila.get("tipo_producto").map_or("producto", String::as_str);
    if !matches!(tipo, "producto" | "no_inventariable" | "servicio") {
        return Ok(FilaGuardada::Omitida);
    }
    let precio = fila
        .get("precio_venta")
        .map(|valor| valor.replace(',', "."));
    if precio.as_ref().is_some_and(|valor| {
        let decimales = valor
            .split_once('.')
            .map_or("", |(_, d)| d)
            .trim_end_matches('0');
        decimales.len() > 2
            || !valor
                .parse::<f64>()
                .is_ok_and(|n| (0.0..=1_000_000.0).contains(&n))
    }) {
        return Ok(FilaGuardada::Omitida);
    }
    let barras = campo(fila, "codigo_barras", 80);
    if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM inv_productos WHERE id_empresa = ? AND (codigo = ? OR codigo_barras = ?))",
        (empresa, &codigo, &barras))? == Some(true) { return Ok(FilaGuardada::Existente); }
    let (id_unidad, unidad) = catalogos.obtener(db, empresa, usuario, "inv_unidades", &unidad)?;
    let categoria = campo(fila, "categoria", 100)
        .map(|nombre| catalogos.obtener(db, empresa, usuario, "inv_categorias", &nombre))
        .transpose()?;
    let marca = campo(fila, "marca", 100)
        .map(|nombre| catalogos.obtener(db, empresa, usuario, "inv_marcas", &nombre))
        .transpose()?;
    let tiempo = super::super::persistencia::marca(db);
    let sql = format!("INSERT INTO inv_productos (id_empresa,codigo,nombre,unidad,id_unidad,categoria,id_categoria,marca,id_marca,tipo_producto,precio_venta,codigo_barras,
        descripcion,fecha_vencimiento,registro_sanitario,fabricante,codigo_externo,id_producto_externo,sistema_externo,codigo_qr,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,{tiempo},{tiempo})");
    let valores = vec![
        empresa.into(),
        codigo.into(),
        nombre.into(),
        unidad.into(),
        id_unidad.into(),
        categoria.as_ref().map(|(_, n)| n.as_str()).into(),
        categoria.map(|(id, _)| id).into(),
        marca.as_ref().map(|(_, n)| n.as_str()).into(),
        marca.map(|(id, _)| id).into(),
        tipo.into(),
        precio.into(),
        barras.into(),
        campo(fila, "descripcion", 500).into(),
        fecha(campo(fila, "fecha_vencimiento", 30)).into(),
        campo(fila, "registro_sanitario", 120).into(),
        campo(fila, "fabricante", 160).into(),
        campo(fila, "codigo_externo", 120).into(),
        campo(fila, "id_producto_externo", 120).into(),
        campo(fila, "sistema_externo", 100).into(),
        campo(fila, "codigo_qr", 1024).into(),
        usuario.into(),
    ];
    insertar(db, &sql, valores)
}

fn insertar(
    db: &mut Conexion,
    sql: &str,
    valores: Vec<mysql::Value>,
) -> mysql::Result<FilaGuardada> {
    let valores = mysql::Params::Positional(valores);
    let nueva = if matches!(db, Conexion::Maria(_)) {
        match db.exec_drop(sql, valores) {
            Ok(()) => true,
            Err(mysql::Error::MySqlError(error)) if error.code == 1062 => false,
            Err(error) => return Err(error),
        }
    } else {
        db.exec_first::<u64, _>(
            format!("{sql} ON CONFLICT DO NOTHING RETURNING id"),
            valores,
        )?
        .is_some()
    };
    Ok(if nueva {
        FilaGuardada::Nueva
    } else {
        FilaGuardada::Existente
    })
}

#[cfg(all(test, windows))]
mod pruebas {
    use super::*;
    use crate::{persistencia::Base, postgresql::Configuracion};

    #[test]
    #[ignore = "requiere el perfil local de PostgreSQL para aitrol_pruebas"]
    fn importa_catalogos_en_postgresql_y_no_duplica_registros() {
        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores: std::collections::HashMap<_, _> = dotenvy::from_path_iter(perfil)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(Base::Postgres(Configuracion {
            biblioteca: valores["AITROL_LIBPQ"].clone().into(),
            host: valores["DB_HOST"].clone(),
            puerto: valores["DB_PORT"].parse().unwrap(),
            base: valores["DB_DATABASE"].clone(),
            usuario: valores["DB_USERNAME"].clone(),
            clave: valores["DB_PASSWORD"].clone(),
            ssl: valores
                .get("DB_SSLMODE")
                .cloned()
                .unwrap_or_else(|| "prefer".into()),
        }))
        .unwrap();
        db.exec_drop("CREATE TEMP SEQUENCE importacion_prueba", ())
            .unwrap();
        for tabla in [
            "inv_importaciones",
            "personas_importaciones",
            "personas",
            "inv_productos",
            "inv_categorias",
            "inv_marcas",
            "inv_unidades",
            "personal_access_tokens",
        ] {
            db.exec_drop(
                &format!("CREATE TEMP TABLE {tabla} (LIKE public.{tabla} INCLUDING ALL)"),
                (),
            )
            .unwrap();
            if !tabla.ends_with("_importaciones") {
                db.exec_drop(&format!("ALTER TABLE pg_temp.{tabla} ALTER COLUMN id SET DEFAULT nextval('pg_temp.importacion_prueba')"), ()).unwrap();
            }
        }
        let productos = super::super::archivo::leer(
            "Código;Nombre;Unidad;Categoría;Marca;Precio de venta\nA1;Producto;Caja;Instrumental;Marca de prueba;12,25\nA1;Repetido;Caja;Instrumental;Marca de prueba;1".as_bytes(),
            false, false).unwrap();
        let id = super::super::identificador().unwrap();
        crear(
            &mut db,
            Clase::Productos,
            1001,
            2001,
            &id,
            "productos.csv",
            false,
        )
        .unwrap();
        preparar(&mut db, 1001, &id, &productos).unwrap();
        assert!(
            historial(&mut db, Clase::Productos, 1002)
                .unwrap()
                .is_empty()
        );
        assert!(confirmar(&mut db, 1002, &id).unwrap().is_none());
        let filas = confirmar(&mut db, 1001, &id).unwrap().unwrap();
        assert!(confirmar(&mut db, 1001, &id).unwrap().is_none());
        procesar(&mut db, Clase::Productos, 1001, 2001, &id, &filas).unwrap();
        let tarea = historial(&mut db, Clase::Productos, 1001)
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(
            (tarea.estado.as_str(), tarea.nuevas, tarea.existentes),
            ("completada", 1, 1)
        );
        let guardado: Option<(String, String)> = db
            .exec_first(
                "SELECT nombre, CAST(precio_venta AS TEXT) FROM pg_temp.inv_productos",
                (),
            )
            .unwrap();
        assert_eq!(guardado, Some(("Producto".into(), "12.25".into())));

        let id = super::super::identificador().unwrap();
        let personas = [
            [
                ("identificacion".into(), "123456789".into()),
                ("nombre".into(), "Persona de prueba".into()),
                ("fecha_nacimiento".into(), "29/2/2000".into()),
            ]
            .into(),
            [
                ("identificacion".into(), "0123456789".into()),
                ("nombre".into(), "Duplicada".into()),
            ]
            .into(),
            [("identificacion".into(), "1".into())].into(),
        ];
        crear(
            &mut db,
            Clase::Personas,
            2001,
            2001,
            &id,
            "personas.xlsx",
            true,
        )
        .unwrap();
        procesar(&mut db, Clase::Personas, 2001, 2001, &id, &personas).unwrap();
        let tarea = historial(&mut db, Clase::Personas, 2001)
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!((tarea.nuevas, tarea.existentes, tarea.omitidas), (1, 1, 1));
        let guardada: Option<(String, String)> = db
            .exec_first(
                "SELECT identificacion, CAST(fecha_nacimiento AS TEXT) FROM pg_temp.personas",
                (),
            )
            .unwrap();
        assert_eq!(guardada, Some(("0123456789".into(), "2000-02-29".into())));
        let token =
            super::super::api::emitir_en(&mut db, 2001, 1001, "Integración de prueba").unwrap();
        let (id_token, secreto) = token.split_once('|').unwrap();
        let (empresa, hash, permisos, vigente): (u64, String, String, bool) = db.exec_first(
            "SELECT id_empresa, token, abilities, expires_at > (CURRENT_TIMESTAMP AT TIME ZONE 'UTC')
             FROM pg_temp.personal_access_tokens WHERE id = ?", (id_token,)
        ).unwrap().unwrap();
        use sha2::{Digest, Sha256};
        assert_eq!(hash, format!("{:x}", Sha256::digest(secreto.as_bytes())));
        assert_eq!(
            (empresa, permisos.as_str(), vigente),
            (1001, r#"["personas:leer"]"#, true)
        );

        let id = super::super::identificador().unwrap();
        let stock = [[("cantidad_inicial".into(), "8".into())].into()];
        crear(
            &mut db,
            Clase::Productos,
            1001,
            2001,
            &id,
            "stock.xlsx",
            true,
        )
        .unwrap();
        preparar(&mut db, 1001, &id, &stock).unwrap();
        assert!(confirmar(&mut db, 1001, &id).unwrap().is_none());
    }
}
