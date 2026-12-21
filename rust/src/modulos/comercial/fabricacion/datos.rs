use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::capacidad;
use crate::{
    modulos::{
        comercial::{
            anulacion, compra,
            dominio::Ambito,
            movimientos::{self, Movimiento},
            recepcion::compatibilidad,
        },
        configuracion::{
            administracion::{Error, entero, opcional},
            importaciones::uuid_valido,
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    persistencia::{Conexion, Consulta},
};

pub(super) const NO_ENCONTRADO: Error = Error::Estado(axum::http::StatusCode::NOT_FOUND);
const MAX_CANTIDAD: u64 = 1_000_000_000;
const ORIGEN: &str = "fabricacion.produccion";
const REVERSA: &str = "fabricacion.reversion";

pub(super) type Receta = (u64, u64, String, String, u64, u64, bool);
pub(super) type Componente = (u64, String, u64, u64);
pub(super) type Control = (u64, String, u64, String, String, String);
pub(super) struct Orden {
    pub id: u64,
    pub receta: u64,
    pub producto: u64,
    pub nombre: String,
    pub bodega: u64,
    pub destino: u64,
    pub cuenta_proceso: u64,
    pub cantidad: u64,
    pub estado: String,
    pub prevista: String,
    pub cierre: Option<String>,
    pub producida: Option<u64>,
    pub costo: Option<u64>,
    pub costo_merma: Option<u64>,
    pub unitario: Option<u64>,
    pub entrada: Option<u64>,
    pub asiento: Option<u64>,
    pub reversa: Option<u64>,
    pub observacion: Option<String>,
    pub motivo: Option<String>,
}
pub(super) type Consumo = (
    u64,
    u64,
    String,
    u64,
    u64,
    Option<u64>,
    Option<u64>,
    Option<u64>,
    Option<u64>,
    u64,
    Option<u64>,
);
pub(super) type Necesidad = (u64, u64, String, String, String, u64, u64, u64, Option<u64>);

fn requerido<'a>(d: &'a Value, campo: &'static str, max: usize) -> Result<&'a str, Error> {
    opcional(&d[campo], campo, max)?.ok_or(Error::Campo(campo, "Completa el campo requerido."))
}

fn id(d: &Value, campo: &'static str) -> Result<u64, Error> {
    entero(&d[campo])
        .filter(|id| *id > 0 && *id <= i64::MAX as u64)
        .ok_or(Error::Campo(campo, "Selecciona una opción válida."))
}

fn numero(v: &Value, campo: &'static str, escala: u32, min: u64, max: u64) -> Result<u64, Error> {
    compra::numero(Some(v), escala)
        .filter(|n| *n >= min && *n <= max)
        .ok_or(Error::Campo(
            campo,
            "Revisa el valor, sus límites y decimales.",
        ))
}

fn cantidad(v: &Value, campo: &'static str) -> Result<u64, Error> {
    numero(v, campo, 3, 1, MAX_CANTIDAD)
}

fn clave(d: &Value) -> Result<&str, Error> {
    d["clave_operacion"]
        .as_str()
        .filter(|c| uuid_valido(c))
        .ok_or(Error::Campo(
            "clave_operacion",
            "Abre nuevamente el formulario para registrar la operación.",
        ))
}

fn huella(v: Value) -> String {
    format!("{:x}", Sha256::digest(v.to_string().as_bytes()))
}

pub(super) fn receta(db: &mut Conexion, empresa: u64, id: u64) -> Result<Receta, Error> {
    db.exec_first("SELECT r.id,r.id_producto,CONCAT(p.codigo,' · ',p.nombre),r.nombre,r.version,r.rendimiento,r.activa FROM inv_fabricacion_recetas r JOIN inv_productos p ON p.id_empresa=r.id_empresa AND p.id=r.id_producto WHERE r.id_empresa=? AND r.id=?", (empresa,id))?.ok_or(NO_ENCONTRADO)
}

pub(super) fn componentes(
    db: &mut Conexion,
    empresa: u64,
    receta: u64,
) -> Result<Vec<Componente>, Error> {
    Ok(db.exec("SELECT c.id_producto,CONCAT(p.codigo,' · ',p.nombre),c.cantidad,c.merma FROM inv_fabricacion_componentes c JOIN inv_productos p ON p.id_empresa=c.id_empresa AND p.id=c.id_producto WHERE c.id_empresa=? AND c.id_receta=? ORDER BY c.id",(empresa,receta))?)
}

fn producto_activo(db: &mut Conexion, empresa: u64, producto: u64) -> Result<(), Error> {
    db.exec_first::<u64,_>("SELECT id FROM inv_productos WHERE id_empresa=? AND id=? AND activo AND tipo_producto='producto' FOR UPDATE", (empresa,producto))?
        .map(|_| ()).ok_or(Error::Campo("id_producto", "Selecciona productos inventariables activos de tu empresa."))
}

fn validar_ciclo(
    db: &mut Conexion,
    empresa: u64,
    producto: u64,
    materiales: &BTreeMap<u64, (u64, u64)>,
) -> Result<(), Error> {
    let aristas: Vec<(u64,u64)> = db.exec("SELECT r.id_producto,c.id_producto FROM inv_fabricacion_recetas r JOIN inv_fabricacion_componentes c ON c.id_empresa=r.id_empresa AND c.id_receta=r.id WHERE r.id_empresa=? AND r.activa",(empresa,))?;
    let mut grafo: HashMap<u64, Vec<u64>> = HashMap::new();
    for (origen, destino) in aristas {
        grafo.entry(origen).or_default().push(destino);
    }
    let mut pendientes: Vec<_> = materiales.keys().copied().collect();
    let mut vistos = BTreeSet::new();
    while let Some(material) = pendientes.pop() {
        if material == producto {
            return Err(Error::Campo(
                "componentes",
                "La receta contiene una dependencia circular de fabricación.",
            ));
        }
        if vistos.insert(material) {
            pendientes.extend(grafo.get(&material).into_iter().flatten().copied());
        }
    }
    Ok(())
}

fn materiales(d: &Value) -> Result<BTreeMap<u64, (u64, u64)>, Error> {
    let filas = if let Some(filas) = d["componentes"].as_array() {
        filas.clone()
    } else {
        let campos = |nombre: &str| {
            d[nombre].as_array().ok_or(Error::Campo(
                "componentes",
                "Completa los componentes de la receta.",
            ))
        };
        let ids = campos("materiales")?;
        let cantidades = campos("cantidades")?;
        let mermas = campos("mermas")?;
        if ids.len() != cantidades.len() || ids.len() != mermas.len() {
            return Err(Error::Campo(
                "componentes",
                "Revisa las columnas de materiales.",
            ));
        }
        ids.iter()
            .zip(cantidades)
            .zip(mermas)
            .map(|((p, c), m)| json!({"id_producto":p,"cantidad":c,"merma":m}))
            .collect()
    };
    if filas.is_empty() || filas.len() > 50 {
        return Err(Error::Campo(
            "componentes",
            "Agrega de uno a cincuenta materiales.",
        ));
    }
    let mut materiales = BTreeMap::new();
    for f in filas {
        let producto = id(&f, "id_producto")?;
        let cantidad = cantidad(&f["cantidad"], "cantidad")?;
        let merma = if f["merma"].is_null() {
            0
        } else {
            numero(&f["merma"], "merma", 2, 0, 10_000)?
        };
        if materiales.insert(producto, (cantidad, merma)).is_some() {
            return Err(Error::Campo(
                "componentes",
                "Un material está repetido en la receta.",
            ));
        }
    }
    Ok(materiales)
}

pub(super) fn crear_receta(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    d: &Value,
) -> Result<u64, Error> {
    let producto = id(d, "id_producto")?;
    let nombre = requerido(d, "nombre", 120)?;
    let rendimiento = cantidad(&d["rendimiento"], "rendimiento")?;
    let materiales = materiales(d)?;
    let pasos = capacidad::pasos_datos(d)?;
    let clave = clave(d)?;
    let huella = if pasos.is_empty() {
        huella(json!([producto, nombre, rendimiento, materiales]))
    } else {
        huella(json!([producto, nombre, rendimiento, materiales, pasos]))
    };
    transaccion_empresa(db, a.empresa, |db| {
        if let Some((id,anterior))=db.exec_first::<(u64,String),_>("SELECT id,huella FROM inv_fabricacion_recetas WHERE id_empresa=? AND clave_operacion=?",(a.empresa,clave))? {
            return if anterior==huella {Ok(id)} else {Err(Error::Conflicto("La referencia de operación ya corresponde a otra receta."))};
        }
        producto_activo(db, a.empresa, producto)?;
        for material in materiales.keys() {
            producto_activo(db, a.empresa, *material)?;
        }
        validar_ciclo(db, a.empresa, producto, &materiales)?;
        let version:u64=db.exec_first("SELECT COALESCE(MAX(version),0)+1 FROM inv_fabricacion_recetas WHERE id_empresa=? AND id_producto=?",(a.empresa,producto))?.unwrap_or(1);
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_fabricacion_recetas SET activa=FALSE,updated_at={marca} WHERE id_empresa=? AND id_producto=? AND activa"),(a.empresa,producto))?;
        let receta = insertar_id(
            db,
            &format!(
                "INSERT INTO inv_fabricacion_recetas(id_empresa,id_producto,nombre,version,rendimiento,clave_operacion,huella,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,{marca},{marca})"
            ),
            (
                a.empresa,
                producto,
                nombre,
                version,
                rendimiento,
                clave,
                &huella,
                usuario,
            ),
        )?;
        for (material, (cantidad, merma)) in materiales {
            db.exec_drop("INSERT INTO inv_fabricacion_componentes(id_empresa,id_receta,id_producto,cantidad,merma) VALUES (?,?,?,?,?)",(a.empresa,receta,material,cantidad,merma))?;
        }
        capacidad::guardar_pasos(db, a.empresa, receta, &pasos)?;
        Ok(receta)
    })
}

pub(super) fn requerimiento_total(
    rendimiento: u64,
    cantidad_orden: u64,
    cantidad_receta: u64,
    merma: u64,
) -> Result<(u64, u64), Error> {
    if rendimiento == 0 {
        return Err(Error::Base);
    }
    let base = (u128::from(cantidad_orden) * u128::from(cantidad_receta))
        .div_ceil(u128::from(rendimiento));
    let desperdicio = base
        .checked_mul(u128::from(merma))
        .map(|n| n.div_ceil(10_000));
    if base == 0
        || desperdicio
            .and_then(|n| base.checked_add(n))
            .is_none_or(|n| n > u128::from(u64::MAX))
    {
        return Err(Error::Campo(
            "cantidad",
            "La cantidad de material requerida está fuera del límite admitido.",
        ));
    }
    Ok((base as u64, desperdicio.ok_or(Error::Base)? as u64))
}

fn requerimiento(
    rendimiento: u64,
    cantidad_orden: u64,
    cantidad_receta: u64,
    merma: u64,
) -> Result<(u64, u64), Error> {
    let (base, desperdicio) =
        requerimiento_total(rendimiento, cantidad_orden, cantidad_receta, merma)?;
    if base + desperdicio > MAX_CANTIDAD {
        return Err(Error::Campo(
            "cantidad",
            "La cantidad de material requerida está fuera del límite admitido.",
        ));
    }
    Ok((base, desperdicio))
}

pub(super) fn cuenta_activa(db: &mut Conexion, empresa: u64, cuenta: u64) -> Result<(), Error> {
    db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar AND clase='activo' AND NOT efectivo FOR UPDATE",(empresa,cuenta))?.map(|_|()).ok_or(Error::Campo("contabilidad","Selecciona una cuenta auxiliar activa de inventario o producción en proceso."))
}

pub(super) fn crear_orden(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    d: &Value,
) -> Result<u64, Error> {
    let id_receta = id(d, "id_receta")?;
    let bodega = id(d, "id_bodega")?;
    let destino = id(d, "id_destino")?;
    let cuenta = id(d, "id_cuenta_proceso")?;
    let cantidad_orden = cantidad(&d["cantidad"], "cantidad")?;
    let prevista = requerido(d, "fecha_prevista", 10)?;
    if !aitrol::fiscal::fecha_iso_valida(prevista) {
        return Err(Error::Campo(
            "fecha_prevista",
            "Selecciona una fecha válida.",
        ));
    }
    let observacion = opcional(&d["observacion"], "observacion", 500)?;
    let clave = clave(d)?;
    let huella = huella(json!([
        a.sucursal,
        id_receta,
        bodega,
        destino,
        cuenta,
        cantidad_orden,
        prevista,
        observacion
    ]));
    transaccion_empresa(db, a.empresa, |db| {
        if let Some((orden,anterior))=db.exec_first::<(u64,String),_>("SELECT id,huella FROM inv_fabricacion_ordenes WHERE id_empresa=? AND clave_operacion=?",(a.empresa,clave))?{
            return if anterior==huella {Ok(orden)}else{Err(Error::Conflicto("La referencia de operación ya corresponde a otra orden."))};
        }
        let (hoy, _) = fecha(db)?;
        if prevista < hoy.as_str() {
            return Err(Error::Campo(
                "fecha_prevista",
                "La fecha prevista no puede ser anterior a hoy.",
            ));
        }
        let (_, producto, _, _, _, rendimiento, activa) = receta(db, a.empresa, id_receta)?;
        if !activa {
            return Err(Error::Campo(
                "id_receta",
                "Selecciona la versión vigente de la receta.",
            ));
        }
        movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), producto, destino)
            .map_err(compatibilidad)?;
        cuenta_activa(db, a.empresa, cuenta)?;
        let mut plan = Vec::new();
        for (material, _, cantidad, merma) in componentes(db, a.empresa, id_receta)? {
            movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), material, bodega)
                .map_err(compatibilidad)?;
            let (base, desperdicio) = requerimiento(rendimiento, cantidad_orden, cantidad, merma)?;
            plan.push((material, base, desperdicio, merma));
        }
        if plan.is_empty() {
            return Err(Error::Campo("id_receta", "La receta no tiene componentes."));
        }
        let marca = marca(db);
        let orden = insertar_id(
            db,
            &format!(
                "INSERT INTO inv_fabricacion_ordenes(id_empresa,id_sucursal,id_receta,id_bodega,id_destino,id_cuenta_proceso,clave_operacion,huella,fecha_prevista,cantidad,observacion,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"
            ),
            (
                a.empresa,
                a.sucursal,
                id_receta,
                bodega,
                destino,
                cuenta,
                clave,
                &huella,
                prevista,
                cantidad_orden,
                observacion,
                usuario,
            ),
        )?;
        for (producto, base, merma, tasa) in plan {
            db.exec_drop("INSERT INTO inv_fabricacion_consumos(id_empresa,id_orden,id_producto,cantidad_plan,merma_plan,tasa_merma) VALUES (?,?,?,?,?,?)",(a.empresa,orden,producto,base,merma,tasa))?;
        }
        capacidad::reservar(
            db,
            a,
            orden,
            id_receta,
            rendimiento,
            cantidad_orden,
            &hoy,
            prevista,
        )?;
        Ok(orden)
    })
}

pub(super) fn orden(
    db: &mut Conexion,
    a: &Ambito,
    id: u64,
    bloquear: bool,
) -> Result<Orden, Error> {
    let texto = db.sql("CHAR", "TEXT");
    let lock = if bloquear { " FOR UPDATE" } else { "" };
    let (receta,producto,nombre,bodega,destino,cuenta_proceso,cantidad,estado,prevista,cierre):(u64,u64,String,u64,u64,u64,u64,String,String,Option<String>)=db.exec_first(format!("SELECT o.id_receta,r.id_producto,CONCAT(p.codigo,' · ',p.nombre),o.id_bodega,o.id_destino,o.id_cuenta_proceso,o.cantidad,o.estado,CAST(o.fecha_prevista AS {texto}),CAST(o.fecha_cierre AS {texto}) FROM inv_fabricacion_ordenes o JOIN inv_fabricacion_recetas r ON r.id_empresa=o.id_empresa AND r.id=o.id_receta JOIN inv_productos p ON p.id_empresa=r.id_empresa AND p.id=r.id_producto WHERE o.id_empresa=? AND o.id_sucursal=? AND o.id=?{lock}"),(a.empresa,a.sucursal,id))?.ok_or(NO_ENCONTRADO)?;
    let (producida,costo,costo_merma,unitario,entrada,asiento,reversa,observacion,motivo):(Option<u64>,Option<u64>,Option<u64>,Option<u64>,Option<u64>,Option<u64>,Option<u64>,Option<String>,Option<String>)=db.exec_first("SELECT cantidad_producida,costo_total,costo_merma,costo_unitario,id_operacion_entrada,id_asiento,id_asiento_reversa,observacion,motivo_cierre FROM inv_fabricacion_ordenes WHERE id_empresa=? AND id_sucursal=? AND id=?",(a.empresa,a.sucursal,id))?.ok_or(NO_ENCONTRADO)?;
    Ok(Orden {
        id,
        receta,
        producto,
        nombre,
        bodega,
        destino,
        cuenta_proceso,
        cantidad,
        estado,
        prevista,
        cierre,
        producida,
        costo,
        costo_merma,
        unitario,
        entrada,
        asiento,
        reversa,
        observacion,
        motivo,
    })
}

pub(super) fn consumos(db: &mut Conexion, a: &Ambito, orden: u64) -> Result<Vec<Consumo>, Error> {
    Ok(db.exec("SELECT c.id,c.id_producto,CONCAT(p.codigo,' · ',p.nombre),c.cantidad_plan,c.merma_plan,c.cantidad_real,c.merma_real,c.costo_total,c.id_operacion,c.tasa_merma,c.costo_merma FROM inv_fabricacion_consumos c JOIN inv_productos p ON p.id_empresa=c.id_empresa AND p.id=c.id_producto JOIN inv_fabricacion_ordenes o ON o.id_empresa=c.id_empresa AND o.id=c.id_orden WHERE c.id_empresa=? AND o.id_sucursal=? AND c.id_orden=? ORDER BY c.id_producto",(a.empresa,a.sucursal,orden))?)
}

pub(super) fn controles(db: &mut Conexion, a: &Ambito, orden: u64) -> Result<Vec<Control>, Error> {
    let texto = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT c.id,c.resultado,c.cantidad_aceptada,c.observacion,u.name,CAST(c.created_at AS {texto}) FROM inv_fabricacion_calidad c JOIN users u ON u.id=c.creado_por JOIN inv_fabricacion_ordenes o ON o.id_empresa=c.id_empresa AND o.id=c.id_orden WHERE c.id_empresa=? AND o.id_sucursal=? AND c.id_orden=? ORDER BY c.id DESC LIMIT 50"),(a.empresa,a.sucursal,orden))?)
}

fn abierta(o: &Orden) -> Result<(), Error> {
    if o.estado == "planificada" {
        Ok(())
    } else {
        Err(Error::Conflicto("La orden ya está cerrada."))
    }
}

pub(super) fn controlar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let resultado = d["resultado"]
        .as_str()
        .filter(|r| matches!(*r, "aprobada" | "rechazada"))
        .ok_or(Error::Campo(
            "resultado",
            "Selecciona el resultado de calidad.",
        ))?;
    let cantidad = numero(
        &d["cantidad_aceptada"],
        "cantidad_aceptada",
        3,
        0,
        MAX_CANTIDAD,
    )?;
    if (resultado == "aprobada") != (cantidad > 0) {
        return Err(Error::Campo(
            "cantidad_aceptada",
            "Indica la cantidad aceptada en una aprobación o cero si se rechaza.",
        ));
    }
    let nota = requerido(d, "observacion", 500)?;
    let clave = clave(d)?;
    transaccion_empresa(db, a.empresa, |db| {
        let o = orden(db, a, id, true)?;
        if let Some((anterior,r,c,n))=db.exec_first::<(u64,String,u64,String),_>("SELECT id_orden,resultado,cantidad_aceptada,observacion FROM inv_fabricacion_calidad WHERE id_empresa=? AND clave_operacion=?",(a.empresa,clave))?{
            return if anterior==id && r==resultado && c==cantidad && n==nota {Ok(())}else{Err(Error::Conflicto("La referencia ya corresponde a otra inspección."))};
        }
        abierta(&o)?;
        if cantidad > o.cantidad {
            return Err(Error::Campo(
                "cantidad_aceptada",
                "La cantidad aceptada supera la orden planificada.",
            ));
        }
        if resultado=="aprobada"&&cantidad<o.producida.unwrap_or(0){
            return Err(Error::Campo("cantidad_aceptada","La cantidad aprobada acumulada no puede ser menor que la producción registrada."));
        }
        let marca = marca(db);
        db.exec_drop(&format!("INSERT INTO inv_fabricacion_calidad(id_empresa,id_orden,clave_operacion,resultado,cantidad_aceptada,observacion,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,{marca},{marca})"),(a.empresa,id,clave,resultado,cantidad,nota,usuario))?;
        Ok(())
    })
}

fn reales(d: &Value) -> Result<BTreeMap<u64, (u64, u64)>, Error> {
    let objetos = |campo| {
        d[campo].as_object().ok_or(Error::Campo(
            "consumos",
            "Completa los consumos reales y las mermas de cada componente.",
        ))
    };
    let cantidades = objetos("cantidad_real")?;
    let mermas = objetos("merma_real")?;
    if cantidades.len() != mermas.len() || cantidades.is_empty() || cantidades.len() > 50 {
        return Err(Error::Campo("consumos", "Revisa los consumos reales."));
    }
    let mut reales = BTreeMap::new();
    for (p, cantidad) in cantidades {
        let id = p
            .parse::<u64>()
            .map_err(|_| Error::Campo("consumos", "Componente inválido."))?;
        let cantidad = numero(cantidad, "cantidad_real", 3, 1, MAX_CANTIDAD)?;
        let merma = numero(
            mermas.get(p).ok_or(Error::Campo(
                "merma_real",
                "Completa la merma por material.",
            ))?,
            "merma_real",
            3,
            0,
            MAX_CANTIDAD,
        )?;
        if cantidad + merma == 0 || cantidad + merma > MAX_CANTIDAD {
            return Err(Error::Campo(
                "consumos",
                "El consumo y la merma deben sumar una cantidad positiva dentro del límite.",
            ));
        }
        reales.insert(id, (cantidad, merma));
    }
    Ok(reales)
}

pub(in crate::modulos) fn cuenta_inventario(
    db: &mut Conexion,
    empresa: u64,
    producto: u64,
    reglas: &Value,
) -> Result<u64, Error> {
    let (_,propia):(u64,Option<String>)=db.exec_first("SELECT p.id,COALESCE(t.cuentas,p.cuentas) FROM inv_productos p LEFT JOIN inv_categorias c ON c.id_empresa=p.id_empresa AND c.id=p.id_categoria LEFT JOIN inv_plantillas_contables t ON t.id_empresa=c.id_empresa AND t.id=c.id_plantilla_contable AND t.activo WHERE p.id_empresa=? AND p.id=?",(empresa,producto))?.ok_or(NO_ENCONTRADO)?;
    let cuentas: Value =
        serde_json::from_str(propia.as_deref().unwrap_or("null")).map_err(|_| Error::Base)?;
    let cuenta = compra::id_regla(&cuentas["inventario"])
        .or_else(|| compra::id_regla(&reglas["inventario"]))
        .ok_or(Error::Campo(
            "contabilidad",
            "Configura la cuenta de inventario de la categoría del producto.",
        ))?;
    cuenta_activa(db, empresa, cuenta)?;
    Ok(cuenta)
}

pub(super) fn completar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let reales = reales(d)?;
    let cuenta_merma = if d["id_cuenta_merma"].is_null() || d["id_cuenta_merma"] == "" {
        None
    } else {
        Some(self::id(d, "id_cuenta_merma")?)
    };
    transaccion_empresa(db, a.empresa, |db| {
        let o = orden(db, a, id, true)?;
        if super::parcial::existe_historial(db,a,id)?{
            return Err(Error::Conflicto("Esta orden tiene producción parcial. Utiliza el cierre de producción en proceso."));
        }
        let lineas = consumos(db, a, id)?;
        if reales.len() != lineas.len() || lineas.iter().any(|l| !reales.contains_key(&l.0)) {
            return Err(Error::Campo(
                "consumos",
                "Declara los consumos de todos los materiales de la orden.",
            ));
        }
        if o.estado == "completada" {
            return if lineas.iter().all(|l| Some(reales[&l.0]) == l.5.zip(l.6)) {
                Ok(())
            } else {
                Err(Error::Conflicto(
                    "La orden ya se contabilizó con otras cantidades.",
                ))
            };
        }
        abierta(&o)?;
        if db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_ruta_orden WHERE id_empresa=? AND id_orden=? AND estado<>'completada' LIMIT 1",(a.empresa,id))?.is_some(){
            return Err(Error::Conflicto("Completa las operaciones de fabricación antes de contabilizar la producción."));
        }
        let (hoy, anio) = fecha(db)?;
        if a.periodo != anio {
            return Err(Error::Campo(
                "fecha",
                "Selecciona el período actual para completar la producción.",
            ));
        }
        let (resultado,producida):(String,u64)=db.exec_first("SELECT resultado,cantidad_aceptada FROM inv_fabricacion_calidad WHERE id_empresa=? AND id_orden=? ORDER BY id DESC LIMIT 1",(a.empresa,id))?.ok_or(Error::Conflicto("Registra una inspección de calidad antes de completar la producción."))?;
        if resultado != "aprobada" || producida == 0 || producida > o.cantidad {
            return Err(Error::Conflicto(
                "La última inspección de calidad debe estar aprobada.",
            ));
        }
        let reglas = compra::reglas_contables(db, a.empresa, &hoy).map_err(compatibilidad)?;
        movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), o.producto, o.destino)
            .map_err(compatibilidad)?;
        cuenta_activa(db, a.empresa, o.cuenta_proceso)?;
        let cuenta_terminados = cuenta_inventario(db, a.empresa, o.producto, &reglas)?;
        if cuenta_terminados == o.cuenta_proceso {
            return Err(Error::Campo(
                "contabilidad",
                "La cuenta de producción en proceso debe distinguirse de la cuenta del producto terminado.",
            ));
        }
        let referencia = format!("fabricacion/{id}");
        let motivo = format!("Fabricación OF-{id:06}");
        let mut creditos: BTreeMap<u64, u64> = BTreeMap::new();
        let mut total = 0u64;
        let mut gasto_merma = 0u64;
        for (linea, material, _, _, merma_plan, _, _, _, _, tasa_merma, _) in lineas {
            movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), material, o.bodega)
                .map_err(compatibilidad)?;
            let cuenta = cuenta_inventario(db, a.empresa, material, &reglas)?;
            if cuenta == o.cuenta_proceso {
                return Err(Error::Campo(
                    "contabilidad",
                    "La cuenta de producción en proceso debe distinguirse de las cuentas de los materiales.",
                ));
            }
            let (cantidad, merma) = reales[&linea];
            let (operacion, costo) = movimientos::salida(
                db,
                Movimiento {
                    empresa: a.empresa,
                    usuario,
                    producto: material,
                    bodega: o.bodega,
                    cantidad: cantidad + merma,
                    motivo: &motivo,
                    referencia: &referencia,
                },
            )
            .map_err(compatibilidad)?;
            let merma_normal = merma_plan
                .min((u128::from(cantidad) * u128::from(tasa_merma)).div_ceil(10_000) as u64);
            let exceso = merma.saturating_sub(merma_normal);
            let unitario: u64 = db
                .exec_first(
                    "SELECT costo_unitario FROM inv_operaciones WHERE id_empresa=? AND id=?",
                    (a.empresa, operacion),
                )?
                .ok_or(Error::Base)?;
            let costo_exceso = movimientos::valor(exceso, unitario);
            total = total
                .checked_add(costo - costo_exceso)
                .filter(|t| *t <= 9_000_000_000_000)
                .ok_or(Error::Campo(
                    "contabilidad",
                    "El costo total excede el límite admitido.",
                ))?;
            gasto_merma = gasto_merma
                .checked_add(costo_exceso)
                .filter(|t| *t <= 9_000_000_000_000)
                .ok_or(Error::Campo(
                    "contabilidad",
                    "El costo de la merma excede el límite admitido.",
                ))?;
            if costo > 0 {
                *creditos.entry(cuenta).or_default() += costo;
            }
            db.exec_drop("UPDATE inv_fabricacion_consumos SET cantidad_real=?,merma_real=?,costo_total=?,costo_merma=?,id_operacion=? WHERE id_empresa=? AND id_orden=? AND id=?",(cantidad,merma,costo,costo_exceso,operacion,a.empresa,id,linea))?;
        }
        let unitario = super::super::importaciones_compra_datos::costo_unitario(producida, total)?;
        let ignorar = db.sql(
            "ON DUPLICATE KEY UPDATE id=id",
            "ON CONFLICT (id_empresa,id_producto,id_bodega) DO NOTHING",
        );
        db.exec_drop(&format!("INSERT INTO inv_existencias(id_empresa,id_producto,id_bodega,cantidad,costo_promedio) VALUES (?,?,?,0,0) {ignorar}"),(a.empresa,o.producto,o.destino))?;
        let entrada = movimientos::reponer(
            db,
            Movimiento {
                empresa: a.empresa,
                usuario,
                producto: o.producto,
                bodega: o.destino,
                cantidad: producida,
                motivo: &motivo,
                referencia: &referencia,
            },
            unitario,
        )
        .map_err(compatibilidad)?;
        let mut partidas = vec![(o.cuenta_proceso, total, 0)];
        if gasto_merma > 0 {
            let cuenta = cuenta_merma.ok_or(Error::Campo(
                "id_cuenta_merma",
                "Selecciona una cuenta de gasto para la merma extraordinaria.",
            ))?;
            if db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar AND clase='gasto' AND NOT efectivo",(a.empresa,cuenta))?.is_none(){return Err(Error::Campo("id_cuenta_merma","Selecciona una cuenta auxiliar activa de gasto de la empresa."));}
            partidas.push((cuenta, gasto_merma, 0));
        }
        partidas.extend(
            creditos
                .into_iter()
                .map(|(cuenta, importe)| (cuenta, 0, importe)),
        );
        partidas.extend([(cuenta_terminados, total, 0), (o.cuenta_proceso, 0, total)]);
        let asiento = compra::publicar_asiento_con_origen(
            db, a.empresa, usuario, id, &hoy, &motivo, partidas, ORIGEN,
        )
        .map_err(compatibilidad)?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_fabricacion_ordenes SET estado='completada',fecha_cierre=?,cantidad_producida=?,costo_total=?,costo_merma=?,costo_unitario=?,id_operacion_entrada=?,id_asiento=?,id_cuenta_merma=?,cerrado_por=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),mysql::Params::Positional(vec![hoy.into(),producida.into(),total.into(),gasto_merma.into(),unitario.into(),entrada.into(),asiento.into(),cuenta_merma.filter(|_|gasto_merma>0).into(),usuario.into(),a.empresa.into(),a.sucursal.into(),id.into()]))?;
        Ok(())
    })
}

pub(super) fn cancelar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let motivo = requerido(d, "motivo", 250)?;
    transaccion_empresa(db, a.empresa, |db| {
        let o = orden(db, a, id, true)?;
        if o.estado == "cancelada" {
            return Ok(());
        }
        abierta(&o)?;
        if db.exec_first::<u64,_>("SELECT id FROM inv_fabricacion_ruta_orden WHERE id_empresa=? AND id_orden=? AND estado='ejecutando' LIMIT 1",(a.empresa,id))?.is_some(){
            return Err(Error::Conflicto("Pausa o completa la operación en ejecución antes de cancelar la orden."));
        }
        if super::parcial::existen_activos(db,a,id)?{
            return Err(Error::Conflicto("Revierte los movimientos parciales vigentes antes de cancelar la orden."));
        }
        let (hoy, _) = fecha(db)?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_fabricacion_ordenes SET estado='cancelada',fecha_cierre=?,motivo_cierre=?,cerrado_por=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(hoy,motivo,usuario,a.empresa,a.sucursal,id))?;
        Ok(())
    })
}

pub(super) fn revertir(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let motivo = requerido(d, "motivo", 250)?;
    transaccion_empresa(db, a.empresa, |db| {
        let o = orden(db, a, id, true)?;
        if o.estado == "revertida" {
            return Ok(());
        }
        if o.estado != "completada" {
            return Err(Error::Conflicto(
                "Solo una orden completada se puede revertir.",
            ));
        }
        let (hoy, anio) = fecha(db)?;
        if a.periodo != anio {
            return Err(Error::Campo(
                "fecha",
                "Selecciona el período actual para registrar la reversión.",
            ));
        }
        if super::parcial::existe_historial(db,a,id)?{
            return super::parcial::revertir_orden_en_transaccion(db,a,usuario,&o,&hoy,motivo);
        }
        let producida = o.producida.ok_or(Error::Base)?;
        let total = o.costo.ok_or(Error::Base)?;
        let referencia = format!("fabricacion/{id}/reversion");
        let concepto = format!("Reversión fabricación OF-{id:06}");
        movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), o.producto, o.destino)
            .map_err(compatibilidad)?;
        let (salida, valor) = movimientos::salida_original(
            db,
            Movimiento {
                empresa: a.empresa,
                usuario,
                producto: o.producto,
                bodega: o.destino,
                cantidad: producida,
                motivo: &concepto,
                referencia: &referencia,
            },
            o.entrada.ok_or(Error::Base)?,
        )
        .map_err(compatibilidad)?;
        if valor != total {
            return Err(Error::Conflicto(
                "La valoración del producto terminado cambió. Revisa el kardex y el costo antes de revertir.",
            ));
        }
        for (linea, material, _, _, _, cantidad, merma, valor, operacion, _, _) in
            consumos(db, a, id)?
        {
            let cantidad = cantidad.ok_or(Error::Base)? + merma.ok_or(Error::Base)?;
            let operacion = operacion.ok_or(Error::Base)?;
            let unitario:u64=db.exec_first("SELECT costo_unitario FROM inv_operaciones WHERE id_empresa=? AND id=? AND id_producto=? AND id_bodega=? AND tipo='salida'",(a.empresa,operacion,material,o.bodega))?.ok_or(Error::Base)?;
            if Some(movimientos::valor(cantidad, unitario)) != valor {
                return Err(Error::Base);
            }
            movimientos::verificar_bodega(db, a.empresa, Some(a.sucursal), material, o.bodega)
                .map_err(compatibilidad)?;
            let entrada = movimientos::reponer_original(
                db,
                Movimiento {
                    empresa: a.empresa,
                    usuario,
                    producto: material,
                    bodega: o.bodega,
                    cantidad,
                    motivo: &concepto,
                    referencia: &referencia,
                },
                unitario,
                Some(operacion),
            )
            .map_err(compatibilidad)?;
            db.exec_drop("UPDATE inv_fabricacion_consumos SET id_operacion_reversa=? WHERE id_empresa=? AND id_orden=? AND id=?",(entrada,a.empresa,id,linea))?;
        }
        if !anulacion::revertir_asiento_vinculado(
            db,
            a.empresa,
            usuario,
            &hoy,
            id,
            &concepto,
            (ORIGEN, REVERSA),
            id,
        )
        .map_err(compatibilidad)?
        {
            return Err(Error::Conflicto(
                "No se encontró el asiento de la producción.",
            ));
        }
        let reversa: u64 = db
            .exec_first(
                "SELECT id FROM co_asientos WHERE id_empresa=? AND origen=? AND id_origen=?",
                (a.empresa, REVERSA, id),
            )?
            .ok_or(Error::Base)?;
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_fabricacion_ordenes SET estado='revertida',fecha_reversion=?,motivo_cierre=?,id_operacion_reversa=?,id_asiento_reversa=?,revertido_por=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(hoy,motivo,salida,reversa,usuario,a.empresa,a.sucursal,id))?;
        Ok(())
    })
}

pub(super) fn necesidades(
    db: &mut Conexion,
    a: &Ambito,
    hasta: &str,
) -> Result<Vec<Necesidad>, Error> {
    let disponible=crate::modulos::inventarios::wms::disponibilidad_en_bodega(db,"o.id_empresa","c.id_producto","o.id_bodega","x.cantidad");
    Ok(db.exec(format!("SELECT c.id_producto,o.id_bodega,p.codigo,p.nombre,b.nombre,SUM(CASE WHEN c.cantidad_plan+c.merma_plan>COALESCE(c.cantidad_real,0)+COALESCE(c.merma_real,0) THEN c.cantidad_plan+c.merma_plan-COALESCE(c.cantidad_real,0)-COALESCE(c.merma_real,0) ELSE 0 END),MAX({disponible}),
        COALESCE((SELECT SUM(CASE WHEN pr.cantidad>COALESCE(pr.cantidad_producida,0) THEN pr.cantidad-COALESCE(pr.cantidad_producida,0) ELSE 0 END) FROM inv_fabricacion_ordenes pr JOIN inv_fabricacion_recetas r ON r.id_empresa=pr.id_empresa AND r.id=pr.id_receta WHERE pr.id_empresa=o.id_empresa AND pr.id_sucursal=o.id_sucursal AND pr.id_destino=o.id_bodega AND r.id_producto=c.id_producto AND pr.estado='planificada' AND pr.fecha_prevista<=?),0),
        (SELECT r.id FROM inv_fabricacion_recetas r WHERE r.id_empresa=o.id_empresa AND r.id_producto=c.id_producto AND r.activa ORDER BY r.version DESC LIMIT 1)
        FROM inv_fabricacion_consumos c JOIN inv_fabricacion_ordenes o ON o.id_empresa=c.id_empresa AND o.id=c.id_orden JOIN inv_productos p ON p.id_empresa=c.id_empresa AND p.id=c.id_producto JOIN inv_bodegas b ON b.id_empresa=o.id_empresa AND b.id=o.id_bodega
        LEFT JOIN inv_existencias x ON x.id_empresa=o.id_empresa AND x.id_producto=c.id_producto AND x.id_bodega=o.id_bodega
        WHERE o.id_empresa=? AND o.id_sucursal=? AND o.estado='planificada' AND o.fecha_prevista<=?
        GROUP BY o.id_empresa,o.id_sucursal,c.id_producto,o.id_bodega,p.codigo,p.nombre,b.nombre,x.cantidad ORDER BY b.nombre,p.nombre,c.id_producto LIMIT 500"),(hasta,a.empresa,a.sucursal,hasta))?)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    #[test]
    fn calcula_rendimiento_y_merma_sin_perder_fracciones() {
        assert_eq!(requerimiento(1000, 2500, 3000, 500).unwrap(), (7500, 375));
        assert_eq!(requerimiento(3000, 1000, 1000, 1).unwrap(), (334, 1));
        assert!(requerimiento(1, MAX_CANTIDAD, MAX_CANTIDAD, 10000).is_err());
    }
}
