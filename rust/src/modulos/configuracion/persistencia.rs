use std::{
    collections::{BTreeSet, HashMap},
    io,
};

use serde_json::{Map, Value};

use super::{EstadoInicial, Paso};
use crate::persistencia::Consulta;

pub type Opciones = Vec<(u64, String)>;
pub type Cuenta = (u64, String, String, bool);
pub const CUENTAS_PRODUCTO: [(&str, &str, &str); 6] = [
    ("inventario", "Inventario", "activo"),
    ("compras", "Compras o gasto", "gasto"),
    ("ventas", "Ingresos por ventas", "ingreso"),
    ("costo_ventas", "Costo de ventas", "gasto"),
    ("devolucion", "Devoluciones de ventas", "ingreso"),
    ("ajustes_inventario", "Ajustes de inventario", "gasto"),
];
const CODIGO_BIENES: &str = "AITROL-BIENES";
const CODIGO_SERVICIOS: &str = "AITROL-SERVICIOS";

#[derive(Default)]
pub struct Ficha {
    pub registros: Opciones,
    pub categorias_inactivas: Vec<u64>,
    pub cuentas_elegidas: Opciones,
    pub reglas: Vec<(String, Option<String>)>,
    pub integracion: Integracion,
    pub categoria_sugerida: Option<(u64, String)>,
    pub categoria_servicio: Option<(u64, String)>,
    pub unidad_sugerida: Option<(u64, String)>,
}

#[derive(Clone, Default)]
pub struct Integracion {
    pub activa: bool,
    pub fecha: Option<String>,
    pub reglas: Map<String, Value>,
    pub tesoreria: Map<String, Value>,
}

fn error(mensaje: &str) -> mysql::Error {
    mysql::Error::IoError(io::Error::new(io::ErrorKind::InvalidData, mensaje))
}

pub fn reglas() -> mysql::Result<Vec<(String, Option<String>)>> {
    let catalogo: Value = serde_json::from_str(include_str!("../empresa-inicial.json"))
        .map_err(|_| error("Catálogo contable inválido"))?;
    Ok(catalogo["reglas"]
        .as_object()
        .ok_or_else(|| error("Faltan las reglas contables"))?
        .iter()
        .map(|(nombre, regla)| (nombre.clone(), regla[1].as_str().map(str::to_owned)))
        .collect())
}

fn cuenta_id(valor: Option<&Value>) -> Option<u64> {
    valor.and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
}

pub fn integracion(db: &mut impl Consulta, empresa: u64) -> mysql::Result<Integracion> {
    let fecha = db.sql("CAST(fecha_inicio AS CHAR)", "CAST(fecha_inicio AS TEXT)");
    let fila: Option<(bool, Option<String>, String, String)> = db.exec_first(
        format!(
            "SELECT activa, {fecha}, reglas, tesoreria FROM co_integraciones WHERE id_empresa = ?"
        ),
        (empresa,),
    )?;
    let Some((activa, fecha, reglas, tesoreria)) = fila else {
        return Ok(Integracion::default());
    };
    let leer = |json: String| -> mysql::Result<Map<String, Value>> {
        match serde_json::from_str::<Value>(&json) {
            Ok(Value::Object(datos)) => Ok(datos),
            Ok(Value::Array(datos)) if datos.is_empty() => Ok(Map::new()),
            _ => Err(error("Mapeo contable inválido")),
        }
    };
    Ok(Integracion {
        activa,
        fecha,
        reglas: leer(reglas)?,
        tesoreria: leer(tesoreria)?,
    })
}

fn cuentas(db: &mut impl Consulta, empresa: u64) -> mysql::Result<Vec<Cuenta>> {
    db.exec("SELECT id, CONCAT(codigo, ' · ', nombre), clase, efectivo FROM co_cuentas WHERE id_empresa = ? AND activo AND auxiliar ORDER BY codigo", (empresa,))
}

pub fn buscar_opciones(
    db: &mut impl Consulta,
    empresa: u64,
    sucursal: Option<u64>,
    catalogo: &str,
    parametros: &HashMap<String, String>,
    patron: &str,
    salto: u64,
) -> mysql::Result<Option<Opciones>> {
    let (origen, nombre, codigo, filtro) = match catalogo {
        "categorias" => ("inv_categorias c", "c.nombre", "c.codigo", "AND c.activo"),
        "categorias-sin-plantilla" => ("inv_categorias c", "c.nombre", "c.codigo",
            "AND c.activo AND c.id_plantilla_contable IS NULL"),
        "plantillas" => ("inv_plantillas_contables c", "c.nombre", "c.codigo", "AND c.activo"),
        "unidades" => ("inv_unidades c", "c.nombre", "c.codigo", "AND c.activo"),
        "sucursales" => ("erp_sucursales c", "c.nombre", "c.codigo", ""),
        "bodegas" => ("inv_bodegas c JOIN erp_sucursales s ON s.id = c.id_sucursal AND s.id_empresa = c.id_empresa",
            "CONCAT(s.nombre, ' · ', c.nombre)", "c.codigo", "AND c.activo"),
        "tesoreria" => ("cb_cuentas c", "c.nombre", "c.codigo",
            "AND c.activo AND c.moneda = 'USD' AND c.tipo IN ('caja','banco') AND c.id_sucursal = COALESCE(
                (SELECT id FROM erp_sucursales WHERE id = ? AND id_empresa = c.id_empresa),
                (SELECT MIN(id) FROM erp_sucursales WHERE id_empresa = c.id_empresa HAVING COUNT(*) = 1))"),
        "cuentas" => ("co_cuentas c", "CONCAT(c.codigo, ' · ', c.nombre)", "c.codigo",
            "AND c.activo AND c.auxiliar AND c.efectivo = ? AND (? = '' OR c.clase = ?)"),
        _ => return Ok(None),
    };
    let mut valores = vec![empresa.into()];
    if catalogo == "cuentas" {
        let clase = parametros.get("clase").map_or("", String::as_str);
        let efectivo = parametros.get("efectivo").is_some_and(|valor| valor == "1");
        let efectivo = db.sql(
            if efectivo { "1" } else { "0" },
            if efectivo { "true" } else { "false" },
        );
        valores.extend([efectivo.into(), clase.into(), clase.into()]);
    }
    if catalogo == "tesoreria" {
        valores.push(sucursal.into());
    }
    valores.extend([patron.into(), patron.into(), salto.into()]);
    let limite = super::super::selectores::LIMITE + 1;
    let sql = format!(
        "SELECT c.id, {nombre} FROM {origen} WHERE c.id_empresa = ? {filtro}
        AND (LOWER({nombre}) LIKE ? ESCAPE '!' OR LOWER({codigo}) LIKE ? ESCAPE '!')
        ORDER BY {nombre}, c.id LIMIT {limite} OFFSET ?"
    );
    db.exec(sql, mysql::Params::Positional(valores)).map(Some)
}

pub fn consultar(
    db: &mut impl Consulta,
    empresa: u64,
    sucursal: Option<u64>,
    sucursales: usize,
    nombre_sucursal: Option<&str>,
    hoy: &str,
    mostrar_personas: bool,
) -> mysql::Result<EstadoInicial> {
    let productos = db
        .exec_first::<u64, _>(
            "SELECT COUNT(*) FROM inv_productos WHERE id_empresa = ? AND activo",
            (empresa,),
        )?
        .unwrap_or(0);
    let categorias = db
        .exec_first::<u64, _>(
            "SELECT COUNT(*) FROM inv_categorias WHERE id_empresa = ? AND activo",
            (empresa,),
        )?
        .unwrap_or(0);
    let categorias_configuradas = db.exec_first::<u64,_>(
        "SELECT COUNT(*) FROM inv_categorias c JOIN inv_plantillas_contables t ON t.id=c.id_plantilla_contable AND t.id_empresa=c.id_empresa AND t.activo WHERE c.id_empresa=? AND c.activo",
        (empresa,),
    )?.unwrap_or(0);
    let personas = if mostrar_personas {
        db.exec_first(
            "SELECT EXISTS(SELECT 1 FROM personas WHERE identificacion IS NOT NULL)",
            (),
        )?
    } else {
        None
    };
    let bodegas: u64 = db
        .exec_first(
            "SELECT COUNT(*) FROM inv_bodegas WHERE id_empresa = ? AND id_sucursal = ? AND activo",
            (empresa, sucursal),
        )?
        .unwrap_or(0);
    let periodo = db.exec_first::<bool, _>(
        "SELECT EXISTS(SELECT 1 FROM co_periodos WHERE id_empresa = ? AND cerrado_at IS NULL AND desde <= ? AND hasta >= ?)",
        (empresa, hoy, hoy),
    )? == Some(true);
    let sin_plantilla: Vec<String> = db.exec(
        "SELECT c.nombre FROM inv_categorias c
         LEFT JOIN inv_plantillas_contables t ON t.id = c.id_plantilla_contable AND t.id_empresa = c.id_empresa AND t.activo
         WHERE c.id_empresa = ? AND c.activo AND t.id IS NULL
           AND EXISTS(SELECT 1 FROM inv_productos p WHERE p.id_empresa = c.id_empresa AND p.id_categoria = c.id AND p.activo)
         ORDER BY c.nombre", (empresa,),
    )?;
    let integracion = integracion(db, empresa)?;
    let cuentas: HashMap<_, _> = cuentas(db, empresa)?
        .into_iter()
        .map(|(id, _, clase, efectivo)| (id, (clase, efectivo)))
        .collect();
    let reglas = reglas()?;
    let validas = reglas
        .iter()
        .filter(|(nombre, esperada)| {
            cuenta_id(integracion.reglas.get(nombre))
                .and_then(|id| cuentas.get(&id))
                .is_some_and(|(clase, efectivo)| {
                    !efectivo && esperada.as_ref().is_none_or(|c| c == clase)
                })
        })
        .count();
    let duplicada = cuenta_id(integracion.reglas.get("proveedores")).is_some_and(|id| {
        Some(id) == cuenta_id(integracion.reglas.get("recepciones_por_facturar"))
            && cuentas
                .get(&id)
                .is_some_and(|(clase, efectivo)| clase == "pasivo" && !efectivo)
    });
    let validas = validas - usize::from(duplicada);
    let fecha_vigente = integracion
        .fecha
        .as_deref()
        .is_some_and(|fecha| fecha <= hoy);
    let cajas: Vec<u64> = db.exec("SELECT id FROM cb_cuentas WHERE id_empresa = ? AND id_sucursal = ? AND activo AND moneda = 'USD' AND tipo IN ('caja','banco')", (empresa, sucursal))?;
    let caja =
        cajas
            .into_iter()
            .map(|id| id.to_string())
            .fold((false, false), |(_, alguna), id| {
                let vinculada = cuenta_id(integracion.tesoreria.get(&id))
                    .and_then(|id| cuentas.get(&id))
                    .is_some_and(|(clase, efectivo)| clase == "activo" && *efectivo);
                (true, alguna || vinculada)
            });
    let sucursal_texto = match (sucursales, sucursal) {
        (0, _) => "Registra la matriz o tu primer establecimiento.".into(),
        (_, None) => "Selecciona la sucursal con la que vas a iniciar.".into(),
        (1, _) => "1 sucursal registrada.".into(),
        _ => format!("{sucursales} sucursales registradas."),
    };
    let bodega_texto = match (bodegas, nombre_sucursal) {
        (_, None) => "Selecciona una sucursal para revisar sus bodegas.".into(),
        (0, Some(s)) => format!("Registra una bodega activa en {s}."),
        (1, Some(s)) => format!("1 bodega activa en {s}."),
        (_, Some(s)) => format!("{bodegas} bodegas activas en {s}."),
    };
    let plantillas_texto = if categorias == 0 {
        "Crea una categoría antes de asignarle una plantilla.".into()
    } else if !sin_plantilla.is_empty() {
        let nombres = sin_plantilla[..sin_plantilla.len().min(5)].join(", ");
        let resto = sin_plantilla.len().saturating_sub(5);
        if resto == 0 {
            format!("Asigna una plantilla activa a {nombres}.")
        } else {
            format!("Asigna una plantilla activa a {nombres} y {resto} más.")
        }
    } else if categorias_configuradas == 0 {
        "Asigna una plantilla a tu primera categoría o usa la configuración recomendada.".into()
    } else if productos == 0 {
        "Ya puedes registrar productos y servicios con las cuentas preparadas.".into()
    } else {
        "Las categorías en uso tienen una plantilla activa.".into()
    };
    let integracion_texto = if !integracion.activa {
        "Activa la contabilización automática y vincula las cuentas.".to_owned()
    } else if !fecha_vigente {
        "Indica una fecha de inicio vigente para contabilizar las operaciones.".into()
    } else {
        format!("{validas} de {} reglas con cuenta válida.", reglas.len())
    };
    Ok(EstadoInicial {
        pasos: [
            (sucursal.is_some(), sucursal_texto),
            (bodegas > 0, bodega_texto),
            (
                periodo,
                if periodo {
                    "Hay un período abierto para operar hoy."
                } else {
                    "Revisa si el período de hoy está cerrado o falta registrarlo."
                }
                .into(),
            ),
            (
                categorias > 0,
                match categorias {
                    0 => "Crea tu primera categoría para organizar los productos.".into(),
                    1 => "1 categoría activa.".into(),
                    _ => format!("{categorias} categorías activas."),
                },
            ),
            (categorias_configuradas > 0 && sin_plantilla.is_empty(), plantillas_texto),
            (
                productos > 0,
                if productos > 0 {
                    "El catálogo tiene registros activos."
                } else {
                    "Puedes registrar tu primer producto o servicio cuando lo necesites."
                }
                .into(),
            ),
            (
                integracion.activa && fecha_vigente && validas == reglas.len(),
                integracion_texto,
            ),
            (
                caja.1,
                match caja {
                    (_, true) => "Hay una caja o un banco en USD con su cuenta de efectivo.",
                    (true, false) => "Vincula una cuenta de efectivo a una caja o banco en USD.",
                    _ => "Registra una caja o un banco en USD en tu sucursal.",
                }
                .into(),
            ),
        ],
        productos,
        personas,
    })
}

pub fn ficha(db: &mut impl Consulta, empresa: u64, paso: Paso) -> mysql::Result<Ficha> {
    let mut ficha = Ficha::default();
    let tabla = match paso {
        Paso::Sucursales => "erp_sucursales",
        Paso::Bodegas => "inv_bodegas",
        Paso::Periodos => "co_periodos",
        Paso::Categorias => "inv_categorias",
        Paso::Plantillas => "inv_plantillas_contables",
        Paso::Productos => "inv_productos",
        Paso::Integracion => "",
        Paso::Tesoreria => "cb_cuentas",
        Paso::Marcas => "inv_marcas",
        Paso::Unidades => "inv_unidades",
    };
    if !tabla.is_empty() {
        ficha.registros = db.exec(
            format!(
                "SELECT id, nombre FROM {tabla} WHERE id_empresa = ? ORDER BY nombre, id LIMIT 50"
            ),
            (empresa,),
        )?;
    }
    if paso == Paso::Categorias {
        ficha.categorias_inactivas = db.exec(
            "SELECT id FROM inv_categorias WHERE id_empresa = ? AND NOT activo",
            (empresa,),
        )?;
    }
    if paso == Paso::Productos {
        ficha.categoria_sugerida = db.exec_first(
            "SELECT c.id,c.nombre FROM inv_categorias c JOIN inv_plantillas_contables t ON t.id_empresa=c.id_empresa AND t.id=c.id_plantilla_contable AND t.activo WHERE c.id_empresa=? AND c.activo AND c.codigo=?",
            (empresa, CODIGO_BIENES),
        )?;
        ficha.categoria_servicio = db.exec_first(
            "SELECT c.id,c.nombre FROM inv_categorias c JOIN inv_plantillas_contables t ON t.id_empresa=c.id_empresa AND t.id=c.id_plantilla_contable AND t.activo WHERE c.id_empresa=? AND c.activo AND c.codigo=?",
            (empresa, CODIGO_SERVICIOS),
        )?;
        ficha.unidad_sugerida = db.exec_first(
            "SELECT id,nombre FROM inv_unidades WHERE id_empresa=? AND activo ORDER BY CASE WHEN codigo='UND' THEN 0 ELSE 1 END,id LIMIT 1",
            (empresa,),
        )?;
    }
    if matches!(paso, Paso::Integracion | Paso::Tesoreria) {
        ficha.integracion = integracion(db, empresa)?;
    }
    if paso == Paso::Integracion {
        ficha.reglas = reglas()?;
        let ids: std::collections::BTreeSet<_> = ficha
            .integracion
            .reglas
            .values()
            .filter_map(|valor| cuenta_id(Some(valor)))
            .collect();
        if !ids.is_empty() {
            let marcas = vec!["?"; ids.len()].join(",");
            let parametros = std::iter::once(empresa)
                .chain(ids)
                .map(mysql::Value::from)
                .collect();
            ficha.cuentas_elegidas = db.exec(format!("SELECT id,CONCAT(codigo,' · ',nombre)
                FROM co_cuentas WHERE id_empresa = ? AND activo AND auxiliar AND NOT efectivo AND id IN ({marcas})"),
                mysql::Params::Positional(parametros))?;
        }
    }
    Ok(ficha)
}

#[derive(Debug)]
pub enum Error {
    Datos(&'static str),
    Base,
}

impl From<mysql::Error> for Error {
    fn from(_: mysql::Error) -> Self {
        Self::Base
    }
}

pub fn marca(db: &impl Consulta) -> &'static str {
    db.sql("UTC_TIMESTAMP()", "(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')")
}

pub fn finalizar(
    db: &mut impl Consulta,
    empresa: u64,
    estado: &EstadoInicial,
) -> Result<(), Error> {
    if !estado.listo_para_operar() {
        return Err(Error::Datos(
            "Todavía hay tareas necesarias. Revisa las marcadas como pendientes en el asistente.",
        ));
    }
    let marca = marca(db);
    db.exec_drop(&format!("UPDATE erp_empresas SET configuracion_inicial_pendiente = FALSE, updated_at = {marca} WHERE id = ?"), (empresa,))?;
    Ok(())
}

/// Completa el catálogo mínimo usando el plan de cuentas de la propia empresa.
/// Las categorías y plantillas existentes se mantienen, incluida su configuración.
pub fn preparar_recomendada(
    db: &mut impl Consulta,
    empresa: u64,
    usuario: u64,
) -> Result<(), Error> {
    let integracion = integracion(db, empresa)?;
    let disponibles = cuentas(db, empresa)?;
    let cuenta_regla = |clave: &str, clase: &str| {
        cuenta_id(integracion.reglas.get(clave))
            .filter(|id| disponibles.iter().any(|c| c.0 == *id && c.2 == clase && !c.3))
            .ok_or(Error::Datos("Revisa la configuración de cuentas recomendadas antes de continuar."))
    };
    let devolucion = db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND codigo='4.01.03' AND clase='ingreso' AND activo AND auxiliar AND NOT efectivo",(empresa,))?
        .ok_or(Error::Datos("Falta la cuenta de devoluciones sobre ventas en el plan de cuentas."))?;
    let ingresos_servicios = db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND codigo='4.01.02' AND clase='ingreso' AND activo AND auxiliar AND NOT efectivo",(empresa,))?
        .ok_or(Error::Datos("Falta la cuenta de ingresos por servicios en el plan de cuentas."))?;
    let costos_servicios = db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND codigo='5.01.02' AND clase='gasto' AND activo AND auxiliar AND NOT efectivo",(empresa,))?
        .ok_or(Error::Datos("Falta la cuenta de costo de servicios en el plan de cuentas."))?;
    let compras = cuenta_regla("compras", "gasto")?;
    let bienes = vec![
        ("inventario", cuenta_regla("inventario", "activo")?),
        ("compras", compras),
        ("ventas", cuenta_regla("ventas", "ingreso")?),
        ("costo_ventas", cuenta_regla("costo_ventas", "gasto")?),
        ("devolucion", devolucion),
        ("ajustes_inventario", cuenta_regla("ajustes_inventario", "gasto")?),
    ];
    let servicios = vec![
        ("compras", compras),
        ("ventas", ingresos_servicios),
        ("costo_ventas", costos_servicios),
        ("devolucion", devolucion),
    ];
    for (codigo, nombre, mapeo) in [
        (CODIGO_BIENES, "Productos y mercancías", bienes),
        (CODIGO_SERVICIOS, "Servicios", servicios),
    ] {
        let categoria: Option<(u64,bool,Option<u64>)> = db.exec_first(
            "SELECT id,activo,id_plantilla_contable FROM inv_categorias WHERE id_empresa=? AND codigo=? FOR UPDATE", (empresa,codigo),
        )?;
        if categoria.is_some_and(|(_, activa, plantilla)| !activa || plantilla.is_some()) {
            continue;
        }
        let categoria = if let Some((id,_,_)) = categoria { id } else {
            let datos = [("codigo".into(),codigo.into()),("nombre".into(),nombre.into())].into();
            guardar(db,empresa,None,usuario,Paso::Categorias,&datos,&[])?;
            db.exec_first::<u64,_>("SELECT id FROM inv_categorias WHERE id_empresa=? AND codigo=?",(empresa,codigo))?.ok_or(Error::Base)?
        };
        let plantilla: Option<(u64,bool)> = db.exec_first(
            "SELECT id,activo FROM inv_plantillas_contables WHERE id_empresa=? AND codigo=? FOR UPDATE",(empresa,codigo),
        )?;
        let mut datos: HashMap<String,String> = [("codigo".into(),codigo.into()),("nombre".into(),nombre.into())].into();
        if let Some((id,true)) = plantilla {
            datos.insert("plantilla".into(),id.to_string());
        } else if plantilla.is_some() {
            return Err(Error::Datos("Una plantilla recomendada está desactivada. Revísala desde la configuración detallada."));
        } else {
            datos.extend(mapeo.into_iter().map(|(clave,id)|(clave.to_owned(),id.to_string())));
        }
        guardar(db,empresa,None,usuario,Paso::Plantillas,&datos,&[categoria.to_string()])?;
    }
    Ok(())
}

pub fn guardar(
    db: &mut impl Consulta,
    empresa: u64,
    sucursal: Option<u64>,
    usuario: u64,
    paso: Paso,
    datos: &HashMap<String, String>,
    categorias: &[String],
) -> Result<(), Error> {
    let leer = |campo| datos.get(campo).map_or("", |valor| valor.trim());
    let texto = |campo, max| {
        let valor = leer(campo);
        if valor.is_empty() || valor.chars().count() > max || valor.chars().any(char::is_control) {
            return Err(Error::Datos(
                "Revisa los campos obligatorios y su longitud.",
            ));
        }
        Ok(valor)
    };
    let id = |campo| {
        leer(campo)
            .parse::<u64>()
            .ok()
            .filter(|id| *id > 0)
            .ok_or(Error::Datos("Selecciona una opción válida."))
    };
    let sucursal = || sucursal.ok_or(Error::Datos("Selecciona una sucursal para continuar."));
    let marca = marca(db);
    let auditoria = format!("{marca}, {marca}");
    match paso {
        Paso::Marcas | Paso::Unidades => {
            let (tabla, max) = if paso == Paso::Marcas { ("inv_marcas", 100) } else { ("inv_unidades", 30) };
            db.exec_drop(&format!("INSERT INTO {tabla} (id_empresa,codigo,nombre,id_usuario_creacion,created_at,updated_at)
                VALUES (?,?,?,?,{auditoria})"), (empresa, texto("codigo", 30)?, texto("nombre", max)?, usuario))?;
        }
        Paso::Sucursales => {
            let codigo = texto("codigo", 30)?.to_ascii_uppercase();
            if !codigo.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
                return Err(Error::Datos("Ingresa un código de sucursal válido."));
            }
            let direccion = if leer("direccion").is_empty() { None } else { Some(texto("direccion", 255)?) };
            if db.exec_first::<u64,_>("SELECT id FROM erp_sucursales WHERE id_empresa = ? AND codigo = ?", (empresa, &codigo))?.is_some() {
                return Err(Error::Datos("El código ya existe en esta empresa."));
            }
            db.exec_drop(&format!("INSERT INTO erp_sucursales (id_empresa,codigo,nombre,direccion,id_usuario_creacion,created_at,updated_at)
                VALUES (?,?,?,?,?,{auditoria})"), (empresa, codigo, texto("nombre", 120)?, direccion, usuario))?;
        }
        Paso::Bodegas => db.exec_drop(&format!("INSERT INTO inv_bodegas (id_empresa,id_sucursal,codigo,nombre,id_usuario_creacion,created_at,updated_at)
            VALUES (?,?,?,?,?,{auditoria})"), (empresa, sucursal()?, texto("codigo", 60)?, texto("nombre", 160)?, usuario))?,
        Paso::Periodos => {
            let desde = leer("desde");
            let hasta = leer("hasta");
            if !fecha_valida(desde) || !fecha_valida(hasta) || desde > hasta {
                return Err(Error::Datos("Indica un rango de fechas válido."));
            }
            if db.exec_first::<bool, _>("SELECT EXISTS(SELECT 1 FROM co_periodos WHERE id_empresa = ? AND desde <= ? AND hasta >= ?)", (empresa, hasta, desde))? == Some(true) {
                return Err(Error::Datos("Ya existe un período que coincide con ese rango."));
            }
            db.exec_drop(&format!("INSERT INTO co_periodos (id_empresa,nombre,desde,hasta,id_usuario_creacion,created_at,updated_at)
                VALUES (?,?,?,?,?,{auditoria})"), (empresa, texto("nombre", 100)?, desde, hasta, usuario))?;
        }
        Paso::Categorias => {
            if datos.contains_key("activar") {
                db.exec_drop(&format!("UPDATE inv_categorias SET activo = TRUE, id_usuario_modificacion = ?, updated_at = {marca}
                    WHERE id_empresa = ? AND id = ? AND NOT activo"), (usuario, empresa, id("activar")?))?;
                return Ok(());
            }

            let plantilla = if leer("plantilla").is_empty() { None } else {
                Some(elegir(db, empresa, "inv_plantillas_contables", id("plantilla")?)?.0)
            };
            db.exec_drop(&format!("INSERT INTO inv_categorias (id_empresa,codigo,nombre,id_plantilla_contable,id_usuario_creacion,created_at,updated_at)
                VALUES (?,?,?,?,?,{auditoria})"), (empresa, texto("codigo", 60)?, texto("nombre", 100)?, plantilla, usuario))?;
        }
        Paso::Plantillas => {
            let (categorias, marcas) =
                categorias_plantilla(db, empresa, categorias, leer("categoria"))?;
            let plantilla = if leer("plantilla").is_empty() {
                let cuentas = cuentas(db, empresa)?;
                let mut mapa = Map::new();
                for (clave, _, clase) in CUENTAS_PRODUCTO {
                    if leer(clave).is_empty() { continue; }
                    let cuenta = id(clave)?;
                    if !cuentas.iter().any(|c| c.0 == cuenta && c.2 == clase && !c.3) {
                        return Err(Error::Datos("Selecciona una cuenta auxiliar activa de la clase indicada."));
                    }
                    mapa.insert(clave.into(), Value::from(cuenta));
                }
                if mapa.is_empty() {
                    return Err(Error::Datos("Selecciona al menos una cuenta para crear la plantilla."));
                }
                let codigo = texto("codigo", 60)?;
                db.exec_drop(&format!("INSERT INTO inv_plantillas_contables (id_empresa,codigo,nombre,cuentas,id_usuario_creacion,created_at,updated_at)
                    VALUES (?,?,?,?,?,{auditoria})"), (empresa, codigo, texto("nombre", 160)?, Value::Object(mapa).to_string(), usuario))?;
                db.exec_first::<u64, _>("SELECT id FROM inv_plantillas_contables WHERE id_empresa = ? AND codigo = ?", (empresa, codigo))?
                    .ok_or(Error::Base)?
            } else {
                elegir(db, empresa, "inv_plantillas_contables", id("plantilla")?)?.0
            };
            let parametros = [plantilla, usuario, empresa]
                .into_iter()
                .chain(categorias)
                .map(mysql::Value::from)
                .collect();
            db.exec_drop(&format!("UPDATE inv_categorias SET id_plantilla_contable = ?, id_usuario_modificacion = ?, updated_at = {marca}
                WHERE id_empresa = ? AND id_plantilla_contable IS NULL AND id IN ({marcas})"), mysql::Params::Positional(parametros))?;
        }
        Paso::Productos => {
            let tipo = leer("tipo");
            if !matches!(tipo, "producto" | "no_inventariable" | "servicio") {
                return Err(Error::Datos("Selecciona un tipo de producto válido."));
            }
            let categoria = if leer("categoria").is_empty() {
                let sugerencias = ficha(db, empresa, Paso::Productos)?;
                if tipo == "servicio" { sugerencias.categoria_servicio } else { sugerencias.categoria_sugerida }
                    .ok_or(Error::Datos("Selecciona una categoría de productos o servicios."))?.0
            } else { id("categoria")? };
            let (categoria, nombre_categoria) = elegir(db, empresa, "inv_categorias", categoria)?;
            let (unidad, nombre_unidad) = elegir(db, empresa, "inv_unidades", id("unidad")?)?;
            let codigo = if leer("codigo").is_empty() {
                let mut siguiente = db.exec_first::<u64,_>("SELECT COALESCE(MAX(id),0) FROM inv_productos WHERE id_empresa=?",(empresa,))?.unwrap_or(0);
                loop {
                    siguiente = siguiente.checked_add(1).ok_or(Error::Base)?;
                    let codigo = format!("P-{siguiente:06}");
                    if db.exec_first::<u64,_>("SELECT id FROM inv_productos WHERE id_empresa=? AND codigo=?",(empresa,&codigo))?.is_none() {
                        break codigo;
                    }
                }
            } else { texto("codigo",60)?.to_owned() };
            let precio = leer("precio").replace(',', ".");
            let (entero, decimales) = precio.split_once('.').unwrap_or((&precio, ""));
            if !entero.bytes().all(|b| b.is_ascii_digit()) || entero.parse::<u32>().is_err()
                || decimales.len() > 2 || !decimales.bytes().all(|b| b.is_ascii_digit())
                || precio.parse::<f64>().map_or(true, |valor| valor > 1_000_000.0)
            {
                return Err(Error::Datos("Indica un precio válido de hasta dos decimales."));
            }
            db.exec_drop(&format!("INSERT INTO inv_productos (id_empresa,codigo,nombre,id_categoria,categoria,id_unidad,unidad,tipo_producto,
                precio_venta,id_usuario_creacion,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,{auditoria})"),
                (empresa, &codigo, texto("nombre", 160)?, categoria, nombre_categoria, unidad, nombre_unidad, tipo, precio, usuario))?;
        }
        Paso::Integracion => {
            let cuentas = cuentas(db, empresa)?;
            let mut reglas_nuevas = Map::new();
            for (regla, clase) in reglas()? {
                if let Some(id) = datos.get(&regla).and_then(|valor| valor.trim().parse::<u64>().ok()) {
                    if !cuentas.iter().any(|c| c.0 == id && !c.3 && clase.as_ref().is_none_or(|clase| &c.2 == clase)) {
                        return Err(Error::Datos("Selecciona cuentas activas de la clase indicada."));
                    }
                    reglas_nuevas.insert(regla, Value::from(id));
                }
            }
            if reglas_nuevas.get("proveedores").is_some_and(|id| Some(id) == reglas_nuevas.get("recepciones_por_facturar")) {
                return Err(Error::Datos("Usa cuentas distintas para proveedores y mercadería recibida por facturar."));
            }
            let activa = leer("activa") == "1";
            let fecha = leer("desde");
            if (!fecha.is_empty() || activa) && !fecha_valida(fecha) {
                return Err(Error::Datos("Indica una fecha de inicio válida."));
            }
            let mut integracion = integracion(db, empresa)?;
            integracion.activa = activa;
            integracion.fecha = (!fecha.is_empty()).then(|| fecha.to_owned());
            integracion.reglas = reglas_nuevas;
            guardar_integracion(db, empresa, usuario, integracion)?;
        }
        Paso::Tesoreria => {
            let cuenta = id("cuenta")?;
            if !cuentas(db, empresa)?.iter().any(|c| c.0 == cuenta && c.2 == "activo" && c.3) {
                return Err(Error::Datos("Elige una cuenta de efectivo activa de esta empresa."));
            }
            let sucursal = sucursal()?;
            let caja = if leer("caja").is_empty() {
                let tipo = leer("tipo");
                if !matches!(tipo, "caja" | "banco") {
                    return Err(Error::Datos("Selecciona caja o banco."));
                }
                let codigo = texto("codigo", 30)?;
                db.exec_drop(&format!("INSERT INTO cb_cuentas (id_empresa,id_sucursal,codigo,nombre,tipo,moneda,id_usuario_creacion,created_at,updated_at)
                    VALUES (?,?,?,?,?,'USD',?,{auditoria})"), (empresa, sucursal, codigo, texto("nombre", 100)?, tipo, usuario))?;
                db.exec_first::<u64, _>("SELECT id FROM cb_cuentas WHERE id_empresa = ? AND id_sucursal = ? AND codigo = ?", (empresa, sucursal, codigo))?
                    .ok_or(Error::Base)?
            } else {
                db.exec_first::<u64, _>("SELECT id FROM cb_cuentas WHERE id_empresa = ? AND id_sucursal = ? AND id = ? AND activo AND moneda = 'USD' AND tipo IN ('caja','banco')", (empresa, sucursal, id("caja")?))?
                    .ok_or(Error::Datos("Elige una caja o banco en USD de la sucursal activa."))?
            };
            let mut integracion = integracion(db, empresa)?;
            integracion.tesoreria.insert(caja.to_string(), Value::from(cuenta));
            guardar_integracion(db, empresa, usuario, integracion)?;
        }
    }
    Ok(())
}

fn categorias_plantilla(
    db: &mut impl Consulta,
    empresa: u64,
    elegidas: &[String],
    categoria_anterior: &str,
) -> Result<(BTreeSet<u64>, String), Error> {
    let leer_id = |valor: &str| {
        valor
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|id| *id > 0)
            .ok_or(Error::Datos("Selecciona una o varias categorías válidas."))
    };
    let mut categorias = elegidas
        .iter()
        .map(|valor| leer_id(valor))
        .collect::<Result<BTreeSet<_>, _>>()?;
    if categorias.is_empty() {
        categorias.insert(leer_id(categoria_anterior)?);
    }
    let marcas = vec!["?"; categorias.len()].join(",");
    let parametros = std::iter::once(empresa)
        .chain(categorias.iter().copied())
        .map(mysql::Value::from)
        .collect();
    let pendientes: Vec<u64> = db.exec(
        format!("SELECT id FROM inv_categorias WHERE id_empresa = ? AND activo
            AND id_plantilla_contable IS NULL AND id IN ({marcas}) ORDER BY id FOR UPDATE"),
        mysql::Params::Positional(parametros),
    )?;
    if pendientes.len() != categorias.len() {
        return Err(Error::Datos(
            "Elige categorías activas de tu empresa que todavía no tengan plantilla. Actualiza la lista e inténtalo de nuevo.",
        ));
    }
    Ok((categorias, marcas))
}

fn elegir(
    db: &mut impl Consulta,
    empresa: u64,
    tabla: &str,
    id: u64,
) -> Result<(u64, String), Error> {
    db.exec_first(
        format!("SELECT id, nombre FROM {tabla} WHERE id_empresa = ? AND id = ? AND activo"),
        (empresa, id),
    )?
    .ok_or(Error::Datos("Selecciona un registro activo de tu empresa."))
}

pub fn guardar_integracion(
    db: &mut impl Consulta,
    empresa: u64,
    usuario: u64,
    datos: Integracion,
) -> mysql::Result<()> {
    let logico = db.sql("?", "CAST(? AS boolean)");
    let fecha = marca(db);
    let actualizar = db.sql(
        "ON DUPLICATE KEY UPDATE activa=VALUES(activa), fecha_inicio=VALUES(fecha_inicio), reglas=VALUES(reglas),
         tesoreria=VALUES(tesoreria), id_usuario_modificacion=VALUES(id_usuario_creacion), updated_at=VALUES(updated_at)",
        "ON CONFLICT (id_empresa) DO UPDATE SET activa=EXCLUDED.activa, fecha_inicio=EXCLUDED.fecha_inicio, reglas=EXCLUDED.reglas,
         tesoreria=EXCLUDED.tesoreria, id_usuario_modificacion=EXCLUDED.id_usuario_creacion, updated_at=EXCLUDED.updated_at");
    db.exec_drop(&format!("INSERT INTO co_integraciones (id_empresa,activa,fecha_inicio,reglas,tesoreria,id_usuario_creacion,created_at,updated_at)
        VALUES (?,{logico},?,?,?,?,{fecha},{fecha}) {actualizar}"),
        (empresa, datos.activa, datos.fecha, Value::Object(datos.reglas).to_string(), Value::Object(datos.tesoreria).to_string(), usuario))
}

fn fecha_valida(texto: &str) -> bool {
    let pedazos: Vec<_> = texto.split('-').collect();
    let [a, m, d] = pedazos.as_slice() else {
        return false;
    };
    if [a.len(), m.len(), d.len()] != [4, 2, 2]
        || ![a, m, d]
            .iter()
            .all(|s| s.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    let (Ok(anio), Ok(mes), Ok(dia)) = (a.parse::<u16>(), m.parse::<u8>(), d.parse::<u8>()) else {
        return false;
    };
    let dias = match mes {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if anio % 4 == 0 && (anio % 100 != 0 || anio % 400 == 0) => 29,
        2 => 28,
        _ => return false,
    };
    anio >= 1900 && (1..=dias).contains(&dia)
}
