use crate::{
    modulos::{empresas::insertar_id, panel::infraestructura::fecha},
    persistencia::{Conexion, Consulta},
};
use serde_json::json;
use sha2::{Digest, Sha256};

pub type Error = super::super::persistencia::Error;

#[derive(Clone, Copy)]
pub struct Seleccion {
    pub bodega: u64,
    pub cuenta: u64,
}

pub struct Apertura {
    seleccion: Seleccion,
    hoy: String,
    periodo: u64,
}

pub fn validar(db: &mut Conexion, empresa: u64, seleccion: Seleccion) -> Result<Apertura, Error> {
    let (hoy, _) = fecha(db)?;
    validar_fecha(db, empresa, seleccion, &hoy)
}

pub(super) fn validar_fecha(db: &mut Conexion, empresa: u64, seleccion: Seleccion, hoy: &str) -> Result<Apertura, Error> {
    if db.exec_first::<u64,_>(
        "SELECT id FROM co_integraciones WHERE id_empresa = ? AND activa AND fecha_inicio <= ? FOR UPDATE",
        (empresa, hoy),
    )?.is_none() {
        return Err(Error::Datos("Activa la contabilización automática con una fecha de inicio vigente."));
    }
    let periodo = db.exec_first::<u64,_>(
        "SELECT id FROM co_periodos WHERE id_empresa = ? AND cerrado_at IS NULL AND desde <= ? AND hasta >= ? ORDER BY desde LIMIT 1 FOR UPDATE",
        (empresa, hoy, hoy),
    )?.ok_or(Error::Datos("Abre un período contable que incluya la fecha de hoy."))?;
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM inv_bodegas WHERE id_empresa = ? AND id = ? AND activo FOR UPDATE",
            (empresa, seleccion.bodega),
        )?
        .is_none()
    {
        return Err(Error::Datos("Selecciona una bodega activa de tu empresa."));
    }
    if !cuenta_valida(db, empresa, seleccion.cuenta, "patrimonio")? {
        return Err(Error::Datos(
            "Selecciona una cuenta auxiliar activa de patrimonio.",
        ));
    }
    Ok(Apertura {
        seleccion,
        hoy: hoy.to_owned(),
        periodo,
    })
}

pub fn cuenta_valida(db: &mut Conexion, empresa: u64, id: u64, clase: &str) -> mysql::Result<bool> {
    Ok(db.exec_first::<u64,_>(
        "SELECT id FROM co_cuentas WHERE id_empresa = ? AND id = ? AND clase = ? AND activo AND auxiliar AND NOT efectivo",
        (empresa, id, clase),
    )?.is_some())
}

pub fn cuenta_inventario(json: Option<&str>) -> Option<u64> {
    let cuentas: serde_json::Value = serde_json::from_str(json?).ok()?;
    let valor = cuentas.get("inventario")?;
    valor.as_u64().or_else(|| valor.as_str()?.parse().ok())
}

pub fn registrar(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    apertura: &Apertura,
    producto: u64,
    categoria: u64,
    codigo: &str,
    importacion: &str,
    indice: usize,
    cantidad: i64,
    costo: i64,
) -> Result<(), Error> {
    let valor = (cantidad * costo + 50_000) / 100_000;
    if valor < 1 {
        return Err(Error::Datos(
            "El ingreso inicial debe tener un valor de al menos USD 0,01.",
        ));
    }
    let plantilla: Option<String> = db.exec_first(
        "SELECT p.cuentas FROM inv_categorias c JOIN inv_plantillas_contables p
         ON p.id = c.id_plantilla_contable AND p.id_empresa = c.id_empresa
         WHERE c.id_empresa = ? AND c.id = ? AND c.activo AND p.activo",
        (empresa, categoria),
    )?;
    let inventario = cuenta_inventario(plantilla.as_deref()).ok_or(Error::Datos(
        "La categoría requiere una plantilla activa con cuenta de inventario.",
    ))?;
    if !cuenta_valida(db, empresa, inventario, "activo")? {
        return Err(Error::Datos(
            "La cuenta de inventario debe ser auxiliar y activa.",
        ));
    }
    let bodega = apertura.seleccion.bodega;
    let contrapartida = apertura.seleccion.cuenta;
    // Solo se abre inventario para productos recién creados dentro de esta transacción.
    let motivo = format!("Ingreso inicial de inventario · {codigo}");
    let marca = super::super::persistencia::marca(db);
    let mut bytes = Sha256::digest(format!("{importacion}:{indice}").as_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = format!("{bytes:x}");
    let clave = format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    );
    let huella = format!("{:x}", Sha256::digest(json!({
        "tipo":"entrada", "id_producto":producto, "id_bodega":bodega, "id_bodega_destino":null,
        "cantidad":cantidad, "costo_unitario":costo, "motivo":motivo, "referencia":importacion,
        "cuenta_apertura":contrapartida,
    }).to_string().as_bytes()));
    let operacion = insertar_id(db, &format!(
        "INSERT INTO inv_operaciones (id_empresa,id_usuario,id_producto,id_bodega,tipo,cantidad,costo_unitario,
        motivo,referencia,clave_operacion,huella,created_at) VALUES (?,?,?,?,'entrada',?,?,?,?,?,?,{marca})"),
        (empresa, usuario, producto, bodega, cantidad, costo, &motivo, importacion, clave, huella))?;
    db.exec_drop(
        "INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega,cantidad,costo_promedio)
        VALUES (?,?,?,?,?)",
        (empresa, producto, bodega, cantidad, costo),
    )?;
    db.exec_drop("INSERT INTO inv_kardex (id_empresa,id_operacion,id_producto,id_bodega,variacion,saldo_anterior,saldo,costo_unitario,costo_promedio)
        VALUES (?,?,?,?,?,0,?,?,?)", (empresa, operacion, producto, bodega, cantidad, cantidad, costo, costo))?;
    let numero = db
        .exec_first::<u64, _>(
            "SELECT COALESCE(MAX(numero), 0) + 1 FROM co_asientos WHERE id_empresa = ?",
            (empresa,),
        )?
        .ok_or(Error::Base)?;
    let referencia = format!("inventario.movimiento/{operacion}");
    let asiento = insertar_id(db, &format!(
        "INSERT INTO co_asientos (id_empresa,id_periodo,numero,fecha,concepto,referencia,flujo,total,origen,id_origen,
        id_usuario_creacion,created_at,updated_at) VALUES (?,?,?,?,?,?,'apertura',?,'inventario.movimiento',?,?,{marca},{marca})"),
        (empresa, apertura.periodo, numero, &apertura.hoy, motivo, referencia, valor, operacion, usuario))?;
    db.exec_drop(
        "INSERT INTO co_lineas (id_empresa,id_asiento,id_cuenta,debe,haber,movimiento_patrimonio)
        VALUES (?,?,?,?,0,NULL),(?,?,?,0,?,'apertura')",
        (
            empresa,
            asiento,
            inventario,
            valor,
            empresa,
            asiento,
            contrapartida,
            valor,
        ),
    )?;
    Ok(())
}
