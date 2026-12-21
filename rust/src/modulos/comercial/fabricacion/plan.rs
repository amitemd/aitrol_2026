use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::datos::requerimiento_total;
use crate::{
    modulos::{comercial::dominio::Ambito, configuracion::administracion::Error},
    persistencia::{Conexion, Consulta},
};

type Producto = u64;
type Bodega = u64;
type Fecha = String;
type Calendario = BTreeMap<(Bodega, Fecha), Movimientos>;
type Calendarios = BTreeMap<Producto, Calendario>;
type Existencias = BTreeMap<(Producto, Bodega), u64>;

#[derive(Default)]
struct Movimientos {
    directa: u64,
    dependiente: u64,
    prevista: u64,
    compras: u64,
}

struct RecetaPlan {
    id: u64,
    rendimiento: u64,
    componentes: Vec<(Producto, u64, u64)>,
}

type Recetas = BTreeMap<Producto, RecetaPlan>;

pub(super) struct Fila {
    pub producto: Producto,
    pub bodega: Bodega,
    pub fecha: Fecha,
    pub codigo: String,
    pub nombre: String,
    pub ubicacion: String,
    pub activo: bool,
    pub directa: u64,
    pub dependiente: u64,
    pub disponible: u64,
    pub prevista: u64,
    pub compras: u64,
    pub propuesta: u64,
    pub saldo: u64,
    pub receta: Option<u64>,
}

impl Fila {
    pub fn json(&self) -> Value {
        json!({
            "id_producto": self.producto, "id_bodega": self.bodega, "fecha": self.fecha,
            "codigo": self.codigo, "nombre": self.nombre, "bodega": self.ubicacion,
            "activo": self.activo, "demanda_directa": self.directa,
            "demanda_dependiente": self.dependiente, "disponible_anterior": self.disponible,
            "produccion_prevista": self.prevista, "compras_previstas": self.compras,
            "cantidad_propuesta": self.propuesta,
            "saldo_proyectado": self.saldo, "id_receta": self.receta,
            "accion": if self.propuesta == 0 { "cubierta" }
                else if !self.activo { "revisar" }
                else if self.receta.is_some() { "fabricar" } else { "comprar" }
        })
    }
}

fn sumar(a: u64, b: u64) -> Result<u64, Error> {
    a.checked_add(b).ok_or(Error::Campo(
        "cantidad",
        "La demanda acumulada excede el límite de planificación.",
    ))
}

// El orden topológico garantiza que todas las demandas de productos padres se
// agreguen antes de netear un componente que también puede tener demanda directa.
fn secuencia(recetas: &Recetas, raices: &BTreeSet<Producto>) -> Result<Vec<Producto>, Error> {
    let mut alcanzables = raices.clone();
    let mut pendientes: Vec<_> = raices.iter().copied().collect();
    while let Some(producto) = pendientes.pop() {
        if let Some(receta) = recetas.get(&producto) {
            for (componente, _, _) in &receta.componentes {
                if alcanzables.insert(*componente) {
                    pendientes.push(*componente);
                }
            }
        }
    }
    let mut entradas: BTreeMap<_, _> = alcanzables.iter().map(|p| (*p, 0usize)).collect();
    for producto in &alcanzables {
        if let Some(receta) = recetas.get(producto) {
            for (componente, _, _) in &receta.componentes {
                *entradas.get_mut(componente).ok_or(Error::Base)? += 1;
            }
        }
    }
    let mut disponibles: BTreeSet<_> = entradas
        .iter()
        .filter(|(_, n)| **n == 0)
        .map(|(p, _)| *p)
        .collect();
    let mut orden = Vec::with_capacity(alcanzables.len());
    while let Some(producto) = disponibles.pop_first() {
        orden.push(producto);
        if let Some(receta) = recetas.get(&producto) {
            for (componente, _, _) in &receta.componentes {
                let entradas = entradas.get_mut(componente).ok_or(Error::Base)?;
                *entradas -= 1;
                if *entradas == 0 {
                    disponibles.insert(*componente);
                }
            }
        }
    }
    if orden.len() != alcanzables.len() {
        return Err(Error::Conflicto(
            "Existe un ciclo en las listas de materiales vigentes. Revisa las recetas antes de planificar.",
        ));
    }
    Ok(orden)
}

fn planificar(
    mut calendarios: Calendarios,
    mut existencias: Existencias,
    recetas: &Recetas,
    productos: &BTreeMap<Producto, (String, String, bool)>,
    bodegas: &BTreeMap<Bodega, (String, bool)>,
    raices: &BTreeSet<Producto>,
) -> Result<Vec<Fila>, Error> {
    let mut filas = Vec::new();
    for producto in secuencia(recetas, raices)? {
        let Some(calendario) = calendarios.remove(&producto) else {
            continue;
        };
        let (codigo, nombre, activo) = productos.get(&producto).ok_or(Error::Base)?;
        let receta = recetas.get(&producto);
        for ((bodega, fecha), movimientos) in calendario {
            let disponible = existencias.entry((producto, bodega)).or_default();
            let anterior = *disponible;
            let oferta = sumar(sumar(anterior, movimientos.prevista)?, movimientos.compras)?;
            let demanda = sumar(movimientos.directa, movimientos.dependiente)?;
            let propuesta = demanda.saturating_sub(oferta);
            *disponible = oferta.saturating_sub(demanda);
            // Una propuesta cubre únicamente el déficit de esta fecha. Las
            // recepciones posteriores siguen disponibles para demandas posteriores.
            if propuesta > 0 {
                if let Some(receta) = receta {
                    for (componente, cantidad, merma) in &receta.componentes {
                        let (base, desperdicio) =
                            requerimiento_total(receta.rendimiento, propuesta, *cantidad, *merma)?;
                        let futuro = calendarios
                            .entry(*componente)
                            .or_default()
                            .entry((bodega, fecha.clone()))
                            .or_default();
                        futuro.dependiente = sumar(futuro.dependiente, sumar(base, desperdicio)?)?;
                    }
                }
            }
            let (ubicacion, bodega_activa) = bodegas.get(&bodega).ok_or(Error::Base)?;
            filas.push(Fila {
                producto,
                bodega,
                fecha,
                codigo: codigo.clone(),
                nombre: nombre.clone(),
                ubicacion: ubicacion.clone(),
                activo: *activo && *bodega_activa,
                directa: movimientos.directa,
                dependiente: movimientos.dependiente,
                disponible: anterior,
                prevista: movimientos.prevista,
                compras: movimientos.compras,
                propuesta,
                saldo: *disponible,
                receta: receta.map(|r| r.id),
            });
        }
    }
    filas.sort_by(|a, b| {
        (&a.fecha, &a.ubicacion, &a.codigo, a.bodega, a.producto).cmp(&(
            &b.fecha,
            &b.ubicacion,
            &b.codigo,
            b.bodega,
            b.producto,
        ))
    });
    Ok(filas)
}

pub(super) fn calcular(db: &mut Conexion, a: &Ambito, hasta: &str) -> Result<Vec<Fila>, Error> {
    let texto = db.sql("CHAR", "TEXT");
    let inicio_local = db.sql(
        "DATE(inicio_real - INTERVAL 5 HOUR)",
        "CAST(inicio_real - INTERVAL '5 hours' AS DATE)",
    );
    let mut calendarios = Calendarios::new();
    let mut raices = BTreeSet::new();
    let demandas: Vec<(u64, u64, String, u64)> = db.exec(format!(
        "WITH reservas AS (
            SELECT id_orden,MIN(fecha) AS inicio FROM inv_fabricacion_reservas
            WHERE id_empresa=? AND id_sucursal=? AND vigente GROUP BY id_orden
         ), ejecucion AS (
            SELECT id_orden,MIN({inicio_local}) AS inicio FROM inv_fabricacion_ruta_orden
            WHERE id_empresa=? AND inicio_real IS NOT NULL GROUP BY id_orden
         )
         SELECT c.id_producto,o.id_bodega,CAST(COALESCE(e.inicio,r.inicio,o.fecha_prevista) AS {texto}),SUM(CASE WHEN c.cantidad_plan+c.merma_plan>COALESCE(c.cantidad_real,0)+COALESCE(c.merma_real,0) THEN c.cantidad_plan+c.merma_plan-COALESCE(c.cantidad_real,0)-COALESCE(c.merma_real,0) ELSE 0 END)
         FROM inv_fabricacion_consumos c JOIN inv_fabricacion_ordenes o ON o.id_empresa=c.id_empresa AND o.id=c.id_orden
         LEFT JOIN reservas r ON r.id_orden=o.id
         LEFT JOIN ejecucion e ON e.id_orden=o.id
         WHERE o.id_empresa=? AND o.id_sucursal=? AND o.estado='planificada' AND COALESCE(e.inicio,r.inicio,o.fecha_prevista)<=?
         GROUP BY c.id_producto,o.id_bodega,COALESCE(e.inicio,r.inicio,o.fecha_prevista)"), (a.empresa,a.sucursal,a.empresa,a.empresa,a.sucursal,hasta))?;
    for (producto, bodega, fecha, cantidad) in demandas {
        raices.insert(producto);
        calendarios
            .entry(producto)
            .or_default()
            .entry((bodega, fecha))
            .or_default()
            .directa = cantidad;
    }
    if raices.is_empty() {
        return Ok(Vec::new());
    }
    let produccion: Vec<(u64, u64, String, u64)> = db.exec(format!(
        "WITH reservas AS (
            SELECT id_orden,MAX(fecha) AS fin FROM inv_fabricacion_reservas
            WHERE id_empresa=? AND id_sucursal=? AND vigente GROUP BY id_orden
         )
         SELECT r.id_producto,o.id_destino,CAST(COALESCE(t.fin,o.fecha_prevista) AS {texto}),SUM(CASE WHEN o.cantidad>COALESCE(o.cantidad_producida,0) THEN o.cantidad-COALESCE(o.cantidad_producida,0) ELSE 0 END)
         FROM inv_fabricacion_ordenes o JOIN inv_fabricacion_recetas r ON r.id_empresa=o.id_empresa AND r.id=o.id_receta
         LEFT JOIN reservas t ON t.id_orden=o.id
         WHERE o.id_empresa=? AND o.id_sucursal=? AND o.estado='planificada' AND COALESCE(t.fin,o.fecha_prevista)<=?
         GROUP BY r.id_producto,o.id_destino,COALESCE(t.fin,o.fecha_prevista)"), (a.empresa,a.sucursal,a.empresa,a.sucursal,hasta))?;
    for (producto, bodega, fecha, cantidad) in produccion {
        calendarios
            .entry(producto)
            .or_default()
            .entry((bodega, fecha))
            .or_default()
            .prevista = cantidad;
    }
    // Solo las cantidades pendientes de órdenes confirmadas con fecha y destino
    // programados pueden cubrir una necesidad de esa bodega.
    let compras: Vec<(u64,u64,String,u64)> = db.exec(
        "WITH recibidas AS (
            SELECT l.id_linea_orden,d.id_documento_origen,SUM(l.cantidad) AS cantidad
            FROM com_lineas l JOIN com_documentos d ON d.id_empresa=l.id_empresa AND d.id=l.id_documento
            WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='compras' AND d.tipo='recepciones'
                AND d.anulado_at IS NULL AND l.id_linea_orden IS NOT NULL
            GROUP BY l.id_linea_orden,d.id_documento_origen
         )
         SELECT l.id_producto,d.id_bodega,d.datos_factura,l.cantidad-COALESCE(r.cantidad,0)
         FROM com_documentos d JOIN com_lineas l ON l.id_empresa=d.id_empresa AND l.id_documento=d.id
         JOIN inv_productos p ON p.id_empresa=l.id_empresa AND p.id=l.id_producto AND p.tipo_producto='producto'
         JOIN inv_bodegas b ON b.id_empresa=d.id_empresa AND b.id=d.id_bodega AND b.id_sucursal=d.id_sucursal AND b.activo
         LEFT JOIN recibidas r ON r.id_linea_orden=l.id AND r.id_documento_origen=d.id
         WHERE d.id_empresa=? AND d.id_sucursal=? AND d.modulo='compras' AND d.tipo='ordenes-compra'
            AND d.anulado_at IS NULL AND (d.estado_aprobacion IS NULL OR d.estado_aprobacion='aprobada')
            AND d.datos_factura IS NOT NULL AND l.cantidad>COALESCE(r.cantidad,0)
            AND d.fecha<=?
            AND NOT EXISTS (SELECT 1 FROM com_importaciones_compra i WHERE i.id_empresa=d.id_empresa AND i.id_orden=d.id AND i.estado='liquidada')",
        (a.empresa,a.sucursal,a.empresa,a.sucursal,hasta))?;
    for (producto, bodega, metadata, cantidad) in compras {
        let Ok(datos) = serde_json::from_str::<Value>(&metadata) else {
            continue;
        };
        let Some(fecha) = datos["fecha_entrega_prevista"]
            .as_str()
            .filter(|f| aitrol::fiscal::fecha_iso_valida(f) && *f <= hasta)
        else {
            continue;
        };
        let movimiento = calendarios
            .entry(producto)
            .or_default()
            .entry((bodega, fecha.to_owned()))
            .or_default();
        movimiento.compras = sumar(movimiento.compras, cantidad)?;
    }
    let mut recetas = Recetas::new();
    let componentes: Vec<(u64, u64, u64, u64, u64, u64)> = db.exec(
        "SELECT r.id_producto,r.id,r.rendimiento,c.id_producto,c.cantidad,c.merma
         FROM inv_fabricacion_recetas r JOIN inv_fabricacion_componentes c ON c.id_empresa=r.id_empresa AND c.id_receta=r.id
         JOIN inv_productos p ON p.id_empresa=r.id_empresa AND p.id=r.id_producto
         WHERE r.id_empresa=? AND r.activa AND p.activo AND p.tipo_producto='producto'
         ORDER BY r.id_producto,r.version DESC,c.id", (a.empresa,))?;
    for (producto, id, rendimiento, componente, cantidad, merma) in componentes {
        let receta = recetas.entry(producto).or_insert_with(|| RecetaPlan {
            id,
            rendimiento,
            componentes: Vec::new(),
        });
        if receta.id == id {
            receta.componentes.push((componente, cantidad, merma));
        }
    }
    let disponible=crate::modulos::inventarios::wms::disponibilidad_en_bodega(db,"x.id_empresa","x.id_producto","x.id_bodega","x.cantidad");
    let existencias: Vec<(u64, u64, u64)> = db.exec(
        format!("SELECT x.id_producto,x.id_bodega,{disponible} FROM inv_existencias x JOIN inv_bodegas b
         ON b.id_empresa=x.id_empresa AND b.id=x.id_bodega WHERE x.id_empresa=? AND b.id_sucursal=?"),
        (a.empresa, a.sucursal))?;
    let existencias = existencias
        .into_iter()
        .map(|(p, b, c)| ((p, b), c))
        .collect();
    let productos: Vec<(u64, String, String, bool)> = db.exec(
        "SELECT id,codigo,nombre,activo FROM inv_productos WHERE id_empresa=?",
        (a.empresa,),
    )?;
    let productos = productos
        .into_iter()
        .map(|(id, c, n, a)| (id, (c, n, a)))
        .collect();
    let bodegas: Vec<(u64, String, bool)> = db.exec(
        "SELECT id,nombre,activo FROM inv_bodegas WHERE id_empresa=? AND id_sucursal=?",
        (a.empresa, a.sucursal),
    )?;
    let bodegas = bodegas
        .into_iter()
        .map(|(id, nombre, activo)| (id, (nombre, activo)))
        .collect();
    planificar(
        calendarios,
        existencias,
        &recetas,
        &productos,
        &bodegas,
        &raices,
    )
}
