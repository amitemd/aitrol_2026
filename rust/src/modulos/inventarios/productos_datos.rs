use std::{collections::HashMap, path::Path};

use axum::http::StatusCode;
use mysql::{Params, Value as Sql};
use serde_json::{Map, Value, json};

use super::galeria;
use crate::{
    modulos::{
        configuracion::{
            administracion::{Error, bandera, entero, opcional},
            persistencia::{CUENTAS_PRODUCTO, marca},
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
    },
    persistencia::{Conexion, Consulta},
};

pub(super) const TEXTOS: &[(&str, &str, usize)] = &[
    ("nombre", "Nombre", 255),
    ("descripcion", "Descripción", 500),
    ("codigo_barras", "Código de barras", 80),
    ("modelo", "Modelo", 100),
    ("registro_sanitario", "Registro sanitario", 120),
    ("fabricante", "Fabricante", 160),
    ("codigo_externo", "Código externo", 120),
    ("id_producto_externo", "Identificador externo", 120),
    ("sistema_externo", "Sistema externo", 100),
    ("codigo_qr", "Código QR", 1024),
    ("ficha_tecnica_url", "Enlace a la ficha técnica", 500),
];
pub(super) const PRECIOS: &[(&str, &str, usize, u64)] = &[
    ("precio_venta", "Precio de venta", 2, 1_000_000),
    ("precio_venta_2", "Precio de venta 2", 2, 1_000_000),
    ("precio_venta_3", "Precio de venta 3", 2, 1_000_000),
    ("precio_venta_4", "Precio de venta 4", 2, 1_000_000),
    (
        "costo_unitario_referencia",
        "Costo unitario de referencia",
        4,
        1_000_000,
    ),
    ("costo_reposicion", "Costo de reposición", 4, 1_000_000),
    ("descuento_comercial", "Descuento comercial (%)", 2, 100),
    ("descuento_financiero", "Descuento financiero (%)", 2, 100),
];
pub(super) const RELACIONES: &[(&str, &str, &str, &str)] = &[
    ("id_categoria", "categoria", "inv_categorias", "Categoría"),
    ("id_marca", "marca", "inv_marcas", "Marca"),
    ("id_unidad", "unidad", "inv_unidades", "Unidad"),
];
pub(super) const TIPOS: &[(&str, &str)] = &[
    ("producto", "Producto inventariable"),
    ("no_inventariable", "Producto no inventariable"),
    ("servicio", "Servicio"),
];
pub(super) const IVA: &[(u64, &str)] = &[
    (0, "0 %"),
    (2, "12 %"),
    (3, "14 %"),
    (4, "15 %"),
    (5, "5 %"),
    (6, "No objeto de IVA"),
    (7, "Exento de IVA"),
    (10, "13 %"),
];
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
const FICHA: &[&str] = &[
    "id",
    "codigo",
    "nombre",
    "descripcion",
    "activo",
    "tipo_producto",
    "id_categoria",
    "id_marca",
    "id_unidad",
    "categoria",
    "marca",
    "unidad",
    "modelo",
    "codigo_barras",
    "codigo_qr",
    "stock_minimo",
    "cuentas",
    "iva_codigo",
    "iva_turistico",
    "precio_venta",
    "precio_venta_2",
    "precio_venta_3",
    "precio_venta_4",
    "costo_reposicion",
    "costo_unitario_referencia",
    "descuento_comercial",
    "descuento_financiero",
    "fecha_vencimiento",
    "registro_sanitario",
    "fabricante",
    "codigo_externo",
    "id_producto_externo",
    "sistema_externo",
    "ficha_tecnica_url",
    "id_vademecum",
    "created_at",
    "updated_at",
    "id_usuario_creacion",
    "id_usuario_modificacion",
];
const VADEMECUM: &[&str] = &[
    "generico",
    "comercial",
    "composicion",
    "concentracion",
    "presentacion",
    "forma",
    "via",
    "laboratorio",
    "atc",
    "fuente",
    "referencia",
];

pub(super) fn texto(valor: &Value) -> &str {
    valor.as_str().unwrap_or("")
}

pub(super) fn presentar_valor(valor: &Value) -> String {
    match valor {
        Value::String(t) => t.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn campo(clave: &str, mensaje: &str) -> Error {
    Error::CampoDetallado(clave.into(), mensaje.into())
}

fn fecha_valida(fecha: &str) -> bool {
    let [anio, mes, dia] = *fecha.split('-').collect::<Vec<_>>().as_slice() else {
        return false;
    };
    if (anio.len(), mes.len(), dia.len()) != (4, 2, 2)
        || ![anio, mes, dia]
            .into_iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    let (Ok(anio), Ok(mes), Ok(dia)) =
        (anio.parse::<u16>(), mes.parse::<usize>(), dia.parse::<u8>())
    else {
        return false;
    };
    let bisiesto = anio % 4 == 0 && (anio % 100 != 0 || anio % 400 == 0);
    let dias = [
        31,
        if bisiesto { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    (1900..=9999).contains(&anio) && (1..=12).contains(&mes) && (1..=dias[mes - 1]).contains(&dia)
}

pub(super) struct Filtros<'a> {
    pub pagina: u64,
    pub por_pagina: u64,
    q: &'a str,
    activo: Option<bool>,
    vencimiento: Option<&'a str>,
}

pub(super) fn numero(
    q: &HashMap<String, String>,
    nombre: &str,
    defecto: u64,
    maximo: u64,
) -> Result<u64, Error> {
    q.get(nombre)
        .filter(|v| !v.is_empty())
        .map(|v| {
            v.parse()
                .ok()
                .filter(|n| (1..=maximo).contains(n))
                .ok_or_else(|| campo(nombre, "Selecciona un valor dentro del rango permitido."))
        })
        .transpose()
        .map(|valor| valor.unwrap_or(defecto))
}

impl<'a> Filtros<'a> {
    pub(super) fn nuevo(q: &'a HashMap<String, String>) -> Result<Self, Error> {
        let texto = q.get("q").map(|v| v.trim()).unwrap_or_default();
        if texto.chars().count() > 1024 || texto.contains('\0') {
            return Err(Error::Campo(
                "q",
                "Escribe hasta 1024 caracteres para buscar.",
            ));
        }
        let activo = match q.get("activo").map(String::as_str) {
            None | Some("") => None,
            Some("1" | "true") => Some(true),
            Some("0" | "false") => Some(false),
            _ => return Err(Error::Campo("activo", "Selecciona un estado válido.")),
        };
        let vencimiento = q
            .get("vencimiento_hasta")
            .map(String::as_str)
            .filter(|v| !v.is_empty());
        if vencimiento.is_some_and(|v| !fecha_valida(v)) {
            return Err(Error::Campo(
                "vencimiento_hasta",
                "Selecciona una fecha válida.",
            ));
        }
        Ok(Self {
            pagina: numero(q, "page", 1, 100_000)?,
            por_pagina: numero(q, "per_page", 25, 100)?,
            q: texto,
            activo,
            vencimiento,
        })
    }
}

fn patron(q: &str) -> String {
    format!(
        "%{}%",
        q.to_lowercase()
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    )
}

fn objeto(db: &Conexion, alias: &str, campos: &[&str], extras: &[(&str, &str)]) -> String {
    let funcion = db.sql("JSON_OBJECT", "json_build_object");
    let texto = db.sql("CHAR", "TEXT");
    let pares = campos
        .iter()
        .map(|campo| format!("'{campo}',{alias}.{campo}"))
        .chain(
            extras
                .iter()
                .map(|(campo, expresion)| format!("'{campo}',{expresion}")),
        )
        .collect::<Vec<_>>()
        .join(",");
    format!("CAST({funcion}({pares}) AS {texto})")
}

fn leer_objeto(cadena: &str) -> Result<Value, Error> {
    let mut datos: Value = serde_json::from_str(cadena).map_err(|_| Error::Base)?;
    for clave in ["cuentas", "cuentas_efectivas", "vademecum"] {
        if let Some(valor) = datos.get_mut(clave) {
            if let Some(texto) = valor.as_str() {
                *valor = serde_json::from_str(texto).map_err(|_| Error::Base)?;
            }
        }
    }
    if let Some(valor) = datos.get_mut("activo") {
        if let Some(activo) = bandera(valor) {
            *valor = json!(activo);
        }
    }
    Ok(datos)
}

pub(super) fn listado(
    db: &mut Conexion,
    empresa: u64,
    sucursal: Option<u64>,
    filtros: &Filtros<'_>,
) -> Result<(Vec<Value>, u64), Error> {
    let mut sql = String::from(" FROM inv_productos p WHERE p.id_empresa=?");
    let mut params = vec![Sql::from(empresa)];
    if !filtros.q.is_empty() {
        let patron = patron(filtros.q);
        sql.push_str(" AND (p.codigo_qr=?");
        params.push(filtros.q.into());
        for columna in [
            "codigo",
            "nombre",
            "codigo_barras",
            "categoria",
            "codigo_externo",
            "id_producto_externo",
            "registro_sanitario",
        ] {
            sql.push_str(&format!(" OR LOWER(p.{columna}) LIKE ? ESCAPE '!'"));
            params.push(patron.clone().into());
        }
        sql.push(')');
    }
    if let Some(activo) = filtros.activo {
        sql.push_str(" AND p.activo=?");
        params.push(activo.into());
    }
    if let Some(vence) = filtros.vencimiento {
        sql.push_str(" AND p.fecha_vencimiento<=CAST(? AS DATE)");
        params.push(vence.into());
    }
    let total = db
        .exec_first(
            format!("SELECT COUNT(*){sql}"),
            Params::Positional(params.clone()),
        )?
        .unwrap_or(0);
    let expresion = "(SELECT COALESCE(SUM(x.cantidad),0) FROM inv_existencias x
        JOIN inv_bodegas b ON b.id_empresa=x.id_empresa AND b.id=x.id_bodega
        WHERE x.id_empresa=p.id_empresa AND x.id_producto=p.id AND b.id_sucursal=?)";
    let mut extras = Vec::new();
    if let Some(sucursal) = sucursal {
        params.insert(0, sucursal.into());
        extras.push(("existencia_sucursal", expresion));
        extras.push((
            "portada",
            "(SELECT f.id FROM inv_producto_imagenes f
            WHERE f.id_empresa=p.id_empresa AND f.id_producto=p.id ORDER BY f.orden,f.id LIMIT 1)",
        ));
        extras.push(("creado_por", "(SELECT u.name FROM users u WHERE u.id=p.id_usuario_creacion AND u.id_empresa=p.id_empresa)"));
        extras.push(("modificado_por", "(SELECT u.name FROM users u WHERE u.id=p.id_usuario_modificacion AND u.id_empresa=p.id_empresa)"));
    }
    let ficha = objeto(db, "p", FICHA, &extras);
    params.extend([
        Sql::from(filtros.por_pagina),
        Sql::from((filtros.pagina - 1) * filtros.por_pagina),
    ]);
    let filas = db.exec::<String, _>(
        format!("SELECT {ficha}{sql} ORDER BY LOWER(p.nombre),p.id LIMIT ? OFFSET ?"),
        Params::Positional(params),
    )?;
    Ok((
        filas
            .iter()
            .map(|fila| leer_objeto(fila))
            .collect::<Result<_, _>>()?,
        total,
    ))
}

pub(super) fn producto(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
    bloquear: bool,
) -> Result<Value, Error> {
    let ficha = objeto(db, "p", FICHA, &[]);
    let bloqueo = if bloquear { " FOR UPDATE" } else { "" };
    let fila = db
        .exec_first::<String, _>(
            format!("SELECT {ficha} FROM inv_productos p WHERE p.id_empresa=? AND p.id=?{bloqueo}"),
            (empresa, id),
        )?
        .ok_or(NO_ENCONTRADO)?;
    leer_objeto(&fila)
}

pub(super) fn detalle(db: &mut Conexion, empresa: u64, id: u64) -> Result<Value, Error> {
    let mut ficha = producto(db, empresa, id, false)?;
    let plantilla: Option<(String, Option<String>)> = if let Some(categoria) =
        entero(&ficha["id_categoria"])
    {
        let tipo = db.sql("CHAR", "TEXT");
        db.exec_first(format!("SELECT t.nombre,CAST(t.cuentas AS {tipo}) FROM inv_categorias c
            JOIN inv_plantillas_contables t ON t.id_empresa=c.id_empresa AND t.id=c.id_plantilla_contable
            WHERE c.id_empresa=? AND c.id=?"), (empresa, categoria))?
    } else {
        None
    };
    ficha["plantilla_contable"] = json!(plantilla.as_ref().map(|(nombre, _)| nombre));
    ficha["cuentas_efectivas"] = if let Some((_, cuentas)) = plantilla {
        cuentas
            .map(|c| serde_json::from_str(&c))
            .transpose()
            .map_err(|_| Error::Base)?
            .unwrap_or(json!({}))
    } else {
        ficha
            .get("cuentas")
            .filter(|v| v.is_object())
            .cloned()
            .unwrap_or(json!({}))
    };
    if let Some(id) = entero(&ficha["id_vademecum"]) {
        let vademecum = objeto(db, "m", VADEMECUM, &[]);
        if let Some(dato) = db.exec_first::<String, _>(
            format!("SELECT {vademecum} FROM amb_vademecum m WHERE m.id=?"),
            (id,),
        )? {
            ficha["vademecum"] = leer_objeto(&dato)?;
        }
    }
    Ok(ficha)
}

pub(super) fn opciones(
    db: &mut Conexion,
    empresa: u64,
    catalogo: &str,
    filtros: &Filtros<'_>,
) -> Result<Vec<(u64, String)>, Error> {
    let tabla = match catalogo {
        "categorias" => "inv_categorias",
        "marcas" => "inv_marcas",
        "unidades" => "inv_unidades",
        "plantillas-contables" => "inv_plantillas_contables",
        "bodegas" => "inv_bodegas",
        _ => return Err(NO_ENCONTRADO),
    };
    let mut sql = format!("SELECT id,CONCAT(codigo,' · ',nombre) FROM {tabla} WHERE id_empresa=?");
    let mut params = vec![Sql::from(empresa)];
    if let Some(activo) = filtros.activo {
        sql.push_str(" AND activo=?");
        params.push(activo.into());
    }
    if !filtros.q.is_empty() {
        let p = patron(filtros.q);
        sql.push_str(" AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!')");
        params.extend([p.clone().into(), p.into()]);
    }
    sql.push_str(" ORDER BY nombre,id LIMIT ? OFFSET ?");
    params.extend([
        Sql::from(filtros.por_pagina + 1),
        Sql::from((filtros.pagina - 1) * filtros.por_pagina),
    ]);
    Ok(db.exec(sql, Params::Positional(params))?)
}

pub(super) fn sugerir_codigo(db: &mut Conexion, empresa: u64) -> Result<String, Error> {
    let nombre: String = db
        .exec_first(
            "SELECT COALESCE(NULLIF(nombre_comercial,''),razon_social)
        FROM erp_empresas WHERE id=?",
            (empresa,),
        )?
        .ok_or(NO_ENCONTRADO)?;
    let iniciales: String = nombre
        .split(|c: char| !c.is_alphabetic())
        .filter_map(|palabra| palabra.chars().next())
        .take(4)
        .map(|c| match c.to_ascii_uppercase() {
            'á' | 'Á' => 'A',
            'é' | 'É' => 'E',
            'í' | 'Í' => 'I',
            'ó' | 'Ó' => 'O',
            'ú' | 'Ú' | 'ü' | 'Ü' => 'U',
            'ñ' | 'Ñ' => 'N',
            inicial => inicial,
        })
        .filter(char::is_ascii_uppercase)
        .collect();
    let prefijo = if iniciales.is_empty() {
        "PRD"
    } else {
        &iniciales
    };
    let codigos: Vec<String> = db.exec(
        "SELECT codigo FROM inv_productos WHERE id_empresa=? AND codigo LIKE ?",
        (empresa, format!("{prefijo}-%")),
    )?;
    let siguiente = codigos
        .iter()
        .filter_map(|c| {
            let sufijo = c.strip_prefix(prefijo)?.strip_prefix('-')?;
            (sufijo.len() >= 6)
                .then(|| sufijo.parse::<u64>().ok())
                .flatten()
        })
        .max()
        .unwrap_or_default()
        .checked_add(1)
        .ok_or(Error::Base)?;
    Ok(format!("{prefijo}-{siguiente:06}"))
}

fn decimal(
    valor: &Value,
    clave: &str,
    precision: usize,
    maximo: u64,
) -> Result<Option<u64>, Error> {
    let valor = presentar_valor(valor);
    let valor = valor.trim();
    if valor.is_empty() {
        return Ok(None);
    }
    let (entera, fraccion) = valor.split_once(['.', ',']).unwrap_or((valor, ""));
    let factor = 10_u64.pow(precision as u32);
    if entera.is_empty()
        || !entera
            .bytes()
            .chain(fraccion.bytes())
            .all(|b| b.is_ascii_digit())
        || fraccion.len() > precision
    {
        return Err(campo(clave, "Revisa el formato decimal del campo."));
    }
    let entero = entera
        .parse::<u64>()
        .ok()
        .filter(|n| *n <= maximo)
        .ok_or_else(|| campo(clave, "El importe supera el límite permitido."))?;
    let fraccion = fraccion.parse::<u64>().unwrap_or_default()
        * 10_u64.pow((precision - fraccion.len()) as u32);
    let total = entero * factor + fraccion;
    if total > maximo * factor {
        return Err(campo(clave, "El importe supera el límite permitido."));
    }
    Ok(Some(total))
}

fn relaciones(
    db: &mut Conexion,
    empresa: u64,
    anterior: &Value,
    datos: &Value,
    cambios: &mut Map<String, Value>,
) -> Result<bool, Error> {
    let mut hereda = false;
    for &(llave, campo_texto, tabla, _) in RELACIONES {
        let nueva = datos.get(llave);
        let id = if let Some(valor) = nueva {
            if valor.is_null() || valor.as_str() == Some("") {
                None
            } else {
                Some(
                    entero(valor)
                        .filter(|id| *id > 0 && *id <= i64::MAX as u64)
                        .ok_or_else(|| campo(llave, "Selecciona un registro válido."))?,
                )
            }
        } else if datos
            .get(campo_texto)
            .is_some_and(|v| v != &anterior[campo_texto])
            && llave != "id_categoria"
        {
            None
        } else {
            entero(&anterior[llave])
        };
        if let Some(id) = id {
            let plantilla = if llave == "id_categoria" {
                "id_plantilla_contable"
            } else {
                "NULL"
            };
            let fila: Option<(String, bool, Option<u64>)> = db.exec_first(
                format!(
                    "SELECT nombre,activo,{plantilla} FROM {tabla} WHERE id_empresa=? AND id=?"
                ),
                (empresa, id),
            )?;
            let (nombre, activo, plantilla) =
                fila.ok_or_else(|| campo(llave, "Selecciona un registro de esta empresa."))?;
            if !activo && entero(&anterior[llave]) != Some(id) {
                return Err(campo(llave, "Selecciona un registro activo."));
            }
            cambios.insert(campo_texto.into(), json!(nombre));
            hereda |= plantilla.is_some();
        } else if let Some(valor) = datos.get(campo_texto) {
            let maximo = if campo_texto == "unidad" { 30 } else { 100 };
            cambios.insert(
                campo_texto.into(),
                json!(opcional(valor, campo_texto, maximo)?),
            );
        } else if nueva.is_some() && !anterior[llave].is_null() {
            cambios.insert(campo_texto.into(), Value::Null);
        }
        if nueva.is_some() || id != entero(&anterior[llave]) {
            cambios.insert(llave.into(), json!(id));
        }
    }
    let unidad = cambios.get("unidad").unwrap_or(&anterior["unidad"]);
    if texto(unidad).is_empty() {
        return Err(Error::Campo(
            "id_unidad",
            "Selecciona o escribe la unidad de medida.",
        ));
    }
    Ok(hereda)
}

fn cuentas(db: &mut Conexion, empresa: u64, entrada: &Value) -> Result<Value, Error> {
    if entrada.is_null() {
        return Ok(Value::Null);
    }
    let objeto = entrada
        .as_object()
        .ok_or(Error::Campo("cuentas", "Revisa las cuentas contables."))?;
    let mut resultado = Map::new();
    for (rol, valor) in objeto {
        let Some(&(_, _, clase)) = CUENTAS_PRODUCTO.iter().find(|(clave, _, _)| rol == clave)
        else {
            return Err(Error::Campo(
                "cuentas",
                "Selecciona un tipo de cuenta válido.",
            ));
        };
        if valor.is_null() || valor.as_str() == Some("") {
            continue;
        }
        let llave = format!("cuentas.{rol}");
        let mensaje =
            "Selecciona una cuenta auxiliar activa de esta empresa y de la clase indicada.";
        let id = entero(valor)
            .filter(|id| *id <= i64::MAX as u64)
            .ok_or_else(|| campo(&llave, mensaje))?;
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND clase=?
            AND auxiliar=TRUE AND activo=TRUE",
                (empresa, id, clase),
            )?
            .is_none()
        {
            return Err(campo(&llave, mensaje));
        }
        resultado.insert(rol.clone(), json!(id));
    }
    Ok(json!(resultado))
}

fn validar(
    db: &mut Conexion,
    empresa: u64,
    id: Option<u64>,
    anterior: &Value,
    datos: &Value,
    solo_estado: bool,
) -> Result<Map<String, Value>, Error> {
    let mut cambios = Map::new();
    if let Some(valor) = datos.get("activo") {
        cambios.insert(
            "activo".into(),
            json!(
                bandera(valor)
                    .or_else(|| match valor.as_str() {
                        Some("true") => Some(true),
                        Some("false") => Some(false),
                        _ => None,
                    })
                    .ok_or(Error::Campo("activo", "Selecciona un estado válido."))?
            ),
        );
    } else if solo_estado {
        return Err(Error::Campo("activo", "Selecciona un estado válido."));
    }
    if !solo_estado {
        let codigo = opcional(&datos["codigo"], "codigo", 60)?.map(str::to_uppercase);
        if id.is_some() {
            if codigo
                .as_ref()
                .is_some_and(|c| c != &texto(&anterior["codigo"]).to_uppercase())
            {
                return Err(Error::Campo(
                    "codigo",
                    "El código del producto no se puede modificar.",
                ));
            }
        } else {
            let codigo = codigo.ok_or(Error::Campo("codigo", "Escribe el código del producto."))?;
            if codigo.chars().count() > 60
                || db
                    .exec_first::<u64, _>(
                        "SELECT id FROM inv_productos WHERE id_empresa=? AND UPPER(codigo)=?",
                        (empresa, &codigo),
                    )?
                    .is_some()
            {
                return Err(Error::Campo(
                    "codigo",
                    "Usa un código de hasta 60 caracteres que esté disponible en esta empresa.",
                ));
            }
            cambios.insert("codigo".into(), json!(codigo));
        }
        for &(clave, _, maximo) in TEXTOS {
            if let Some(valor) = datos.get(clave) {
                let valor = if clave == "descripcion" {
                    match valor {
                        Value::String(v)
                            if v.trim().chars().count() <= maximo && !v.contains('\0') =>
                        {
                            Some(v.trim()).filter(|s| !s.is_empty())
                        }
                        Value::Null => None,
                        _ => {
                            return Err(Error::Campo(
                                "descripcion",
                                "La descripción admite hasta 500 caracteres.",
                            ));
                        }
                    }
                } else {
                    opcional(valor, clave, maximo)?
                };
                cambios.insert(clave.into(), json!(valor));
            }
        }
        if texto(cambios.get("nombre").unwrap_or(&anterior["nombre"])).is_empty() {
            return Err(Error::Campo("nombre", "Escribe el nombre del producto."));
        }
        if let Some(barra) = cambios.get("codigo_barras").and_then(Value::as_str) {
            if db
                .exec_first::<u64, _>(
                    "SELECT id FROM inv_productos WHERE id_empresa=? AND codigo_barras=? AND id<>?",
                    (empresa, barra, id.unwrap_or(0)),
                )?
                .is_some()
            {
                return Err(Error::Campo(
                    "codigo_barras",
                    "El código de barras ya está registrado en esta empresa.",
                ));
            }
        }
        if let Some(url) = cambios.get("ficha_tecnica_url").and_then(Value::as_str) {
            if !url.parse::<axum::http::Uri>().is_ok_and(|ruta| {
                ruta.scheme_str() == Some("https")
                    && ruta
                        .host()
                        .is_some_and(|host| !host.is_empty() && !host.contains('@'))
            }) {
                return Err(Error::Campo(
                    "ficha_tecnica_url",
                    "Usa un enlace HTTPS válido.",
                ));
            }
        }
        for &(clave, _, precision, maximo) in PRECIOS {
            if let Some(valor) = datos.get(clave) {
                let escala = 10_u64.pow(precision as u32);
                let calculado = decimal(valor, clave, precision, maximo)?
                    .map(|n| format!("{}.{:0precision$}", n / escala, n % escala));
                cambios.insert(clave.into(), json!(calculado));
            }
        }
        if let Some(valor) = datos.get("stock_minimo") {
            cambios.insert(
                "stock_minimo".into(),
                json!(decimal(valor, "stock_minimo", 3, 1_000_000)?.unwrap_or_default()),
            );
        }
        if let Some(valor) = datos.get("fecha_vencimiento") {
            let fecha = opcional(valor, "fecha_vencimiento", 10)?;
            if fecha.is_some_and(|f| !fecha_valida(f)) {
                return Err(Error::Campo(
                    "fecha_vencimiento",
                    "Selecciona una fecha válida.",
                ));
            }
            cambios.insert("fecha_vencimiento".into(), json!(fecha));
        }
        if let Some(valor) = datos.get("tipo_producto") {
            if !TIPOS.iter().any(|(tipo, _)| valor == tipo) {
                return Err(Error::Campo(
                    "tipo_producto",
                    "Selecciona un tipo de producto válido.",
                ));
            }
            cambios.insert("tipo_producto".into(), valor.clone());
        }
        if let Some(valor) = datos.get("iva_codigo") {
            let codigo = if valor.is_null() || valor.as_str() == Some("") {
                None
            } else {
                Some(
                    entero(valor)
                        .filter(|id| IVA.iter().any(|(tarifa, _)| *tarifa == *id))
                        .ok_or(Error::Campo("iva_codigo", "Selecciona una tarifa válida."))?,
                )
            };
            cambios.insert("iva_codigo".into(), json!(codigo));
        }
        if let Some(valor) = datos.get("iva_turistico") {
            let elegible = bandera(valor).ok_or(Error::Campo(
                "iva_turistico", "Indica si el servicio es elegible para el IVA turístico.",
            ))?;
            cambios.insert("iva_turistico".into(), json!(elegible));
        }
        if relaciones(db, empresa, anterior, datos, &mut cambios)? {
            cambios.insert("cuentas".into(), Value::Null);
        } else if let Some(mapa) = datos.get("cuentas") {
            cambios.insert("cuentas".into(), cuentas(db, empresa, mapa)?);
        }
    }
    let activo = cambios
        .get("activo")
        .or_else(|| anterior.get("activo"))
        .and_then(bandera)
        .unwrap_or(true);
    let tipo = cambios
        .get("tipo_producto")
        .or_else(|| anterior.get("tipo_producto"))
        .and_then(Value::as_str)
        .unwrap_or("producto");
    if let Some(id) = id {
        if (!activo || tipo != "producto") && db.exec_first::<u64, _>(
            "SELECT id FROM inv_existencias WHERE id_empresa=? AND id_producto=? AND cantidad>0 LIMIT 1",
            (empresa, id))?.is_some() {
            return Err(Error::Campo(if !activo { "activo" } else { "tipo_producto" },
                "Lleva la existencia a cero en todas las bodegas antes de cambiar este campo."));
        }
    }
    let inventariable = tipo == "producto";
    let servicio = tipo == "servicio";
    if !inventariable && !solo_estado {
        cambios.insert("stock_minimo".into(), json!(0));
    }
    if !servicio && !solo_estado {
        cambios.insert("iva_turistico".into(), json!(false));
    }
    Ok(cambios)
}

fn escribir(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    id: Option<u64>,
    cambios: &Map<String, Value>,
) -> Result<u64, Error> {
    let ahora = marca(db);
    let mut params: Vec<Sql> = cambios
        .values()
        .map(|valor| match valor {
            Value::Null => Sql::NULL,
            Value::Bool(v) => Sql::from(*v),
            Value::Number(v) => v.as_u64().map_or(Sql::NULL, Sql::from),
            Value::String(v) => Sql::from(v.as_str()),
            otro => Sql::from(otro.to_string()),
        })
        .collect();
    let marcador = |campo: &str| match campo {
        "cuentas" => db.sql("?", "CAST(? AS JSON)"),
        "fecha_vencimiento" => "CAST(? AS DATE)",
        _ => "?",
    };
    if let Some(id) = id {
        let campos = cambios
            .keys()
            .map(|c| format!("{c}={},", marcador(c)))
            .collect::<String>();
        params.extend([actor.into(), empresa.into(), id.into()]);
        db.exec_drop(
            &format!(
                "UPDATE inv_productos SET {campos}id_usuario_modificacion=?,updated_at={ahora}
            WHERE id_empresa=? AND id=?"
            ),
            Params::Positional(params),
        )?;
        Ok(id)
    } else {
        let campos = cambios
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(",");
        let valores = cambios
            .keys()
            .map(|c| marcador(c))
            .collect::<Vec<_>>()
            .join(",");
        params.extend([empresa.into(), actor.into()]);
        Ok(insertar_id(db, &format!("INSERT INTO inv_productos ({campos},id_empresa,id_usuario_creacion,created_at,updated_at)
            VALUES ({valores},?,?,{ahora},{ahora})"), Params::Positional(params))?)
    }
}

pub(in crate::modulos) fn guardar_vinculado(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    id: Option<u64>,
    datos: &Value,
) -> Result<(), Error> {
    db.exec_first::<u64, _>(
        "SELECT id FROM erp_empresas WHERE id=? AND deleted_at IS NULL FOR UPDATE",
        (empresa,),
    )?
    .ok_or(Error::Estado(StatusCode::FORBIDDEN))?;
    let anterior = id
        .map(|id| producto(db, empresa, id, true))
        .transpose()?
        .unwrap_or(Value::Null);
    let cambios = validar(db, empresa, id, &anterior, datos, false)?;
    escribir(db, empresa, actor, id, &cambios).map(|_| ())
}

pub(super) fn guardar(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    id: Option<u64>,
    solo_estado: bool,
    documento: &Value,
    raiz: &Path,
) -> Result<u64, Error> {
    let datos = documento
        .as_object()
        .ok_or(Error::Campo("producto", "Envía los datos del producto."))?;
    let mut datos = datos.clone();
    let cuentas_json: Map<String, Value> = datos
        .iter()
        .filter_map(|(k, v)| {
            Some((
                k.strip_prefix("cuentas[")?.strip_suffix(']')?.into(),
                v.clone(),
            ))
        })
        .collect();
    if !cuentas_json.is_empty() {
        datos.insert("cuentas".into(), json!(cuentas_json));
    }
    if !datos.contains_key("imagenes") {
        if let Some(imagenes) = datos.remove("imagenes[]") {
            datos.insert("imagenes".into(), imagenes);
        }
    }
    let datos = Value::Object(datos);
    let mut galeria = if solo_estado {
        None
    } else {
        galeria::Cambio::desde(&datos)?
    };
    let resultado = transaccion_empresa(db, empresa, |db| {
        let anterior = id
            .map(|id| producto(db, empresa, id, true))
            .transpose()?
            .unwrap_or(Value::Null);
        let cambios = validar(db, empresa, id, &anterior, &datos, solo_estado)?;
        let id = escribir(db, empresa, actor, id, &cambios)?;
        if let Some(galeria) = &mut galeria {
            galeria.aplicar(db, raiz, empresa, id)?;
        }
        Ok(id)
    });
    if let Some(galeria) = galeria {
        galeria.limpiar(raiz, empresa, resultado.is_ok());
    }
    resultado
}

pub(super) type Existencia = (u64, String, u64);
pub(super) fn existencias(
    db: &mut Conexion,
    empresa: u64,
    producto: u64,
) -> Result<Vec<Existencia>, Error> {
    let tipo = db.sql("UNSIGNED", "BIGINT");
    Ok(db.exec(format!("SELECT s.id,s.nombre,CAST(COALESCE(SUM(x.cantidad),0) AS {tipo})
        FROM erp_sucursales s LEFT JOIN inv_bodegas b ON b.id_empresa=s.id_empresa AND b.id_sucursal=s.id
        LEFT JOIN inv_existencias x ON x.id_empresa=b.id_empresa AND x.id_bodega=b.id AND x.id_producto=?
        WHERE s.id_empresa=? GROUP BY s.id,s.nombre ORDER BY s.nombre,s.id"),
        (producto, empresa))?)
}

pub(super) type Movimiento = (u64, String, String, String, String, String, u64);
pub(super) fn historial(
    db: &mut Conexion,
    empresa: u64,
    sucursal: u64,
    producto: u64,
    periodo: u16,
    pagina: u64,
) -> Result<Vec<Movimiento>, Error> {
    let texto = db.sql("CHAR", "TEXT");
    let desde = format!("{periodo}-01-01");
    let hasta = format!("{}-01-01", periodo + 1);
    let aplicada = crate::modulos::comercial::nota_credito::aplicada_sql(db, "d");
    Ok(db.exec(
        format!(
            "SELECT d.id,d.modulo,d.tipo,COALESCE(d.numero,''),CAST(d.fecha AS {texto}),
        CASE WHEN d.anulado_at IS NOT NULL THEN 'Anulado'
             WHEN d.tipo='notas-credito' AND NOT ({aplicada}) THEN 'Pendiente de aplicación'
             WHEN d.tipo='notas-credito' AND l.id_operacion IS NOT NULL THEN 'Devuelto al inventario'
             WHEN d.tipo='notas-credito' THEN 'Aplicada sin reingreso'
             ELSE 'Vigente' END,l.cantidad
        FROM com_lineas l JOIN com_documentos d ON d.id_empresa=l.id_empresa AND d.id=l.id_documento
        WHERE l.id_empresa=? AND d.id_sucursal=? AND l.id_producto=?
        AND (d.tipo='documentos' OR (d.modulo='ventas' AND d.tipo='notas-credito'))
        AND d.fecha>=CAST(? AS DATE) AND d.fecha<CAST(? AS DATE)
        ORDER BY d.fecha DESC,l.id DESC LIMIT 26 OFFSET ?"
        ),
        (empresa, sucursal, producto, desde, hasta, (pagina - 1) * 25),
    )?)
}

pub(super) type Kardex = (u64, String, String, String, i64, u64);
pub(super) fn kardex(
    db: &mut Conexion,
    empresa: u64,
    sucursal: u64,
    producto: u64,
) -> Result<Vec<Kardex>, Error> {
    let tipo = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT o.id,CAST(o.created_at AS {tipo}),b.nombre,o.tipo,k.variacion,k.saldo
        FROM inv_kardex k JOIN inv_operaciones o ON o.id_empresa=k.id_empresa AND o.id=k.id_operacion
        JOIN inv_bodegas b ON b.id_empresa=k.id_empresa AND b.id=k.id_bodega
        WHERE k.id_empresa=? AND b.id_sucursal=? AND k.id_producto=?
        ORDER BY k.id DESC LIMIT 10"), (empresa, sucursal, producto))?)
}
