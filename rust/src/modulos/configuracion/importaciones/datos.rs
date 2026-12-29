use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

use super::{
    Clase,
    apertura::{self, Apertura, Error, Seleccion},
    archivo::{Fila, LibroPersonas, normalizar},
};
use crate::persistencia::{Conexion, Consulta};

pub(super) fn revision_vigente(datos: &Value) -> bool {
    datos["rust_revision"] == true && datos["version"] == 5
}

pub struct Tarea {
    pub id: String,
    pub archivo: String,
    pub estado: String,
    pub total: u64,
    pub procesadas: u64,
    pub nuevas: u64,
    pub existentes: u64,
    pub omitidas: u64,
    pub ingresos: u64,
    pub error: Option<String>,
    pub creada: Option<String>,
    pub segundos_etapa: Option<i64>,
}

fn id_sql(db: &impl Consulta) -> &str {
    db.sql("CAST(id AS CHAR)", "CAST(id AS TEXT)")
}

pub fn historial(db: &mut Conexion, clase: Clase, ambito: u64) -> mysql::Result<Vec<Tarea>> {
    let id = id_sql(db);
    let fecha = db.sql("CAST(created_at AS CHAR)", "CAST(created_at AS TEXT)");
    let segundos_etapa = db.sql(
        "CASE WHEN estado = 'pendiente' THEN TIMESTAMPDIFF(SECOND, updated_at, UTC_TIMESTAMP())
            ELSE TIMESTAMPDIFF(SECOND, inicio_progreso, updated_at) END",
        "CAST(EXTRACT(EPOCH FROM CASE WHEN estado = 'pendiente' THEN (CURRENT_TIMESTAMP AT TIME ZONE 'UTC') - updated_at
            ELSE updated_at - inicio_progreso END) AS BIGINT)",
    );
    let llave = clase.ambito();
    let tabla = clase.tabla();
    let ingresos = if clase == Clase::Productos {
        "COALESCE(ingresos_iniciales,0)"
    } else {
        "0"
    };
    let filas = db.exec::<(String, String, String, u64, u64, u64, u64, u64, u64, Option<String>, Option<String>, Option<i64>), _>(
        format!("SELECT {id}, archivo, estado, COALESCE(total,0), COALESCE(procesadas,0), COALESCE(importadas,0),
            COALESCE(existentes,0), COALESCE(omitidas,0), {ingresos}, error, {fecha}, {segundos_etapa}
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
                ingresos,
                error,
                creada,
                segundos_etapa,
            )| Tarea {
                id,
                archivo,
                estado,
                total,
                procesadas,
                nuevas,
                existentes,
                omitidas,
                ingresos,
                error,
                creada,
                segundos_etapa,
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
            VALUES (?,?,?,?,?,'pendiente',{marca},{marca})"), (id, ambito, usuario, archivo, if excel { "xlsx" } else { "csv" })),
        Clase::Personas => db.exec_drop(&format!("INSERT INTO personas_importaciones (id,id_usuario,archivo,estado,created_at,updated_at)
            VALUES (?,?,?,'pendiente',{marca},{marca})"), (id, usuario, archivo)),
    }
}

pub fn preparar(
    db: &mut Conexion,
    ambito: u64,
    usuario: u64,
    id: &str,
    filas: &[Fila],
) -> Result<(), Error> {
    db.escritura(|db| {
        bloquear_empresa(db, ambito)?;
        preparar_en(db, ambito, usuario, id, filas)
    })
}

pub(super) fn recuperar_preparacion(
    db: &mut Conexion,
    ambito: u64,
    usuario: u64,
    id: &str,
    filas: &[Fila],
) -> Result<(), Error> {
    db.escritura(|db| {
        bloquear_empresa(db, ambito)?;
        let marca = super::super::persistencia::marca(db);
        db.exec_drop(&format!("UPDATE inv_importaciones SET estado='preparando',updated_at={marca} WHERE id=? AND id_empresa=? AND estado='procesando'"),(id,ambito))?;
        preparar_en(db, ambito, usuario, id, filas)?;
        db.exec_drop(&format!("UPDATE inv_importaciones SET estado='procesando',updated_at={marca} WHERE id=? AND id_empresa=? AND estado='por_confirmar'"),(id,ambito))?;
        Ok(())
    })
}

fn bloquear_empresa(db: &mut Conexion, empresa: u64) -> Result<(), Error> {
    db.exec_first::<u64, _>(
        "SELECT id FROM erp_empresas WHERE id = ? AND deleted_at IS NULL FOR UPDATE",
        (empresa,),
    )?
    .ok_or(Error::Datos(
        "No se encontró la empresa de esta importación.",
    ))?;
    Ok(())
}

fn preparar_en(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    id: &str,
    filas: &[Fila],
) -> Result<(), Error> {
    let mut catalogos = Catalogos::cargar(db, empresa)?;
    let mut categorias = BTreeMap::new();
    let mut stock = 0;
    let mut invalidas = 0;
    let mut iva_pendiente = 0;
    let mut iva_por_completar = 0;
    let tarifas = tarifas_importacion(db, empresa)?;
    let mut incidencias = Vec::new();
    // Cuenta todo el archivo, pero conserva solo una muestra de registros para el detalle.
    let mut motivos = BTreeMap::new();
    let mut observar = |indice: usize, motivo: &'static str| {
        invalidas += 1;
        *motivos.entry(motivo).or_insert(0usize) += 1;
        if incidencias.len() < 15 {
            incidencias.push(json!({"fila": indice + 1, "motivo": motivo}));
        }
    };
    for (indice, fila) in filas.iter().enumerate() {
        let apertura = match validar_fila(fila) {
            Ok(datos) => datos,
            Err(error) => {
                observar(indice, error);
                continue;
            }
        };
        let iva = match super::iva::resolver(fila, &tarifas) {
            Ok(iva) => iva,
            Err(error) => {
                observar(indice, error);
                continue;
            }
        };
        let codigo = fila["codigo"].to_uppercase();
        if let Some((_, iva_actual)) = producto_por_codigo(db, empresa, &codigo)? {
            if iva_actual.is_none() && iva.is_some() { iva_por_completar += 1; }
            if iva_actual.is_none() && iva.is_none() { iva_pendiente += 1; }
            continue;
        }
        if iva.is_none() {
            observar(indice, super::iva::FALTA);
            continue;
        }
        let con_stock = apertura.0 > 0;
        stock += usize::from(con_stock);
        for (campo, tabla) in [
            ("unidad", "inv_unidades"),
            ("marca", "inv_marcas"),
            ("categoria", "inv_categorias"),
        ] {
            if let Some(nombre) = fila.get(campo) {
                let (id, _, _) = catalogos.obtener(db, empresa, usuario, tabla, nombre)?;
                if campo == "categoria" {
                    categorias
                        .entry(id)
                        .and_modify(|valor| *valor |= con_stock)
                        .or_insert(con_stock);
                }
            }
        }
    }
    let marca = super::super::persistencia::marca(db);
    let con_apertura_anterior = db.exec_first::<bool,_>("SELECT procesadas>0 AND id_bodega_apertura IS NOT NULL FROM inv_importaciones WHERE id=? AND id_empresa=?",(id,empresa))?.unwrap_or(false);
    if con_apertura_anterior {
        stock = stock.max(1);
    }
    let datos = json!({"rust_filas":filas, "rust_revision":true, "categorias":categorias, "filas_existencias":stock,
        "filas_invalidas":invalidas,"motivos":motivos,"incidencias":incidencias,"iva_pendiente":iva_pendiente,"iva_por_completar":iva_por_completar,"version":5}).to_string();
    db.exec_drop(&format!("UPDATE inv_importaciones SET preparacion = ?, total = ?, estado = 'por_confirmar', updated_at = {marca}
        WHERE id = ? AND id_empresa = ? AND estado IN ('pendiente','preparando','por_confirmar')"), (datos, filas.len(), id, empresa))?;
    Ok(())
}

pub fn preparada(
    db: &mut Conexion,
    ambito: u64,
    id: &str,
) -> mysql::Result<Option<(String, Value)>> {
    let fila: Option<(String, Option<String>, u64, Option<u64>, Option<u64>)> = db.exec_first(
        "SELECT archivo, preparacion, procesadas, id_bodega_apertura, id_cuenta_apertura FROM inv_importaciones WHERE id = ? AND id_empresa = ? AND estado = 'por_confirmar'",
        (id, ambito),
    )?;
    Ok(fila.and_then(|(nombre, json, procesadas, bodega, cuenta)| {
        let mut datos: Value = serde_json::from_str(&json?).ok()?;
        if procesadas > 0 {
            datos["bodega_original"] = json!(bodega);
            datos["cuenta_original"] = json!(cuenta);
        }
        datos["rust_filas"].is_array().then_some((nombre, datos))
    }))
}

pub enum Confirmacion {
    Importar(Vec<Fila>, Option<Seleccion>),
    Revalidada,
}

#[cfg(test)]
pub fn confirmar(
    db: &mut Conexion,
    ambito: u64,
    usuario: u64,
    id: &str,
    formulario: &HashMap<String, String>,
) -> Result<Option<Confirmacion>, Error> {
    db.escritura(|db| confirmar_en(db, ambito, usuario, id, formulario))
}

pub(super) fn confirmar_en(
    db: &mut Conexion,
    ambito: u64,
    usuario: u64,
    id: &str,
    formulario: &HashMap<String, String>,
) -> Result<Option<Confirmacion>, Error> {
        bloquear_empresa(db, ambito)?;
        let Some((procesadas, bodega_original, cuenta_original)) = db.exec_first::<(u64, Option<u64>, Option<u64>), _>(
            "SELECT procesadas,id_bodega_apertura,id_cuenta_apertura FROM inv_importaciones WHERE id = ? AND id_empresa = ? AND estado='por_confirmar' FOR UPDATE", (id, ambito),
        )? else {
            return Ok(None);
        };
        let Some((_, mut datos)) = preparada(db, ambito, id)? else {
            return Ok(None);
        };
        let filas: Vec<Fila> = serde_json::from_value(datos["rust_filas"].clone())
            .map_err(|_| mysql::Error::IoError(std::io::Error::other("Preparación inválida")))?;
        if !revision_vigente(&datos) || formulario.get("revalidar").is_some_and(|s| s == "1") {
            preparar_en(db, ambito, usuario, id, &filas)?;
            return Ok(Some(Confirmacion::Revalidada));
        }
        if procesadas == 0 && !filas.is_empty() && datos["filas_invalidas"].as_u64() == Some(filas.len() as u64) {
            return Err(Error::Datos("Corrige las observaciones del archivo y vuelve a subirlo. Ninguna fila está lista para importar."));
        }
        let seleccion = if datos["filas_existencias"].as_u64().unwrap_or(0) > 0 || procesadas > 0 && bodega_original.is_some() {
            let opcion = |nombre| formulario.get(nombre).and_then(|s| s.parse().ok());
            let seleccion = Seleccion {
                bodega: opcion("id_bodega_apertura").ok_or(Error::Datos("Selecciona una bodega activa de tu empresa."))?,
                cuenta: opcion("id_cuenta_apertura").ok_or(Error::Datos("Selecciona una cuenta auxiliar activa de patrimonio."))?,
            };
            if procesadas > 0 && (Some(seleccion.bodega) != bodega_original || Some(seleccion.cuenta) != cuenta_original) {
                return Err(Error::Datos("Conserva la bodega y la cuenta originales para continuar los lotes ya contabilizados."));
            }
            if procesadas == 0 {
                apertura::validar(db, ambito, seleccion)?;
            }
            Some(seleccion)
        } else {
            None
        };
        let marca = super::super::persistencia::marca(db);
        for categoria in revision(db, ambito, &datos)?.categorias {
            let campo = format!("plantillas[{}]", categoria.id);
            if let Some(plantilla) = formulario.get(&campo).filter(|s| !s.is_empty()) {
                let plantilla: u64 = plantilla.parse().map_err(|_| Error::Datos("Selecciona una plantilla activa."))?;
                if db.exec_first::<u64,_>("SELECT id FROM inv_plantillas_contables WHERE id_empresa = ? AND id = ? AND activo", (ambito, plantilla))?.is_none() {
                    return Err(Error::Datos("Selecciona una plantilla activa de tu empresa."));
                }
                db.exec_drop(&format!("UPDATE inv_categorias SET id_plantilla_contable = ?, id_usuario_modificacion = ?, updated_at = {marca} WHERE id_empresa = ? AND id = ?"),
                    (plantilla, usuario, ambito, categoria.id))?;
            }
        }
        if revision(db, ambito, &datos)?.categorias.iter().any(|c| !c.lista) {
            return Err(Error::Datos("Completa las plantillas pendientes. Las categorías con existencias requieren una cuenta de inventario activa."));
        }
        datos["rust_confirmador"] = json!(usuario);
        db.exec_drop(
            &format!(
                "UPDATE inv_importaciones SET estado = 'procesando', inicio_progreso = {marca},
            id_bodega_apertura = ?, id_cuenta_apertura = ?, preparacion = ?, confirmada_en = CASE WHEN procesadas>0 THEN COALESCE(confirmada_en,{marca}) ELSE {marca} END, error = NULL, updated_at = {marca} WHERE id = ? AND id_empresa = ?"
            ),
            (seleccion.map(|s| s.bodega), seleccion.map(|s| s.cuenta), datos.to_string(), id, ambito),
        )?;
        Ok(Some(Confirmacion::Importar(filas, seleccion)))
}

pub struct Categoria {
    pub id: u64,
    pub nombre: String,
    pub activa: bool,
    pub requiere_inventario: bool,
    pub plantilla: Option<String>,
    pub lista: bool,
}

pub struct Revision {
    pub categorias: Vec<Categoria>,
}

pub fn revision(db: &mut Conexion, empresa: u64, datos: &Value) -> mysql::Result<Revision> {
    let mut categorias = Vec::new();
    if let Some(referencias) = datos["categorias"].as_object() {
        for (id, stock) in referencias {
            let Ok(id) = id.parse::<u64>() else { continue };
            let requiere_inventario = stock.as_bool() == Some(true);
            let fila: Option<(String, bool, Option<String>, Option<String>)> = db.exec_first(
                "SELECT c.nombre,c.activo,p.nombre,p.cuentas FROM inv_categorias c LEFT JOIN inv_plantillas_contables p
                ON p.id = c.id_plantilla_contable AND p.id_empresa = c.id_empresa AND p.activo WHERE c.id_empresa = ? AND c.id = ?", (empresa,id),
            )?;
            let (nombre, activa, plantilla, cuentas) =
                fila.unwrap_or_else(|| ("Categoría no disponible".into(), false, None, None));
            let inventario = apertura::cuenta_inventario(cuentas.as_deref());
            let lista = activa
                && plantilla.is_some()
                && (!requiere_inventario
                    || if let Some(cuenta) = inventario {
                        apertura::cuenta_valida(db, empresa, cuenta, "activo")?
                    } else {
                        false
                    });
            categorias.push(Categoria {
                id,
                nombre,
                activa,
                requiere_inventario,
                plantilla,
                lista,
            });
        }
    }
    categorias.sort_by(|a, b| a.nombre.cmp(&b.nombre));
    Ok(Revision { categorias })
}

pub fn selecciones(
    db: &mut Conexion,
    empresa: u64,
    revision: &Revision,
    datos: &Value,
    formulario: &HashMap<String, String>,
) -> mysql::Result<HashMap<String, (u64, String)>> {
    let mut elegidas = HashMap::new();
    let id = |campo: &str| {
        formulario
            .get(campo)
            .and_then(|valor| valor.parse::<u64>().ok())
    };
    for categoria in revision
        .categorias
        .iter()
        .filter(|categoria| categoria.activa && !categoria.lista)
    {
        let campo = format!("plantillas[{}]", categoria.id);
        if let Some(id) = id(&campo) {
            if let Some(fila) = db.exec_first(
                "SELECT id,nombre FROM inv_plantillas_contables
                WHERE id_empresa = ? AND id = ? AND activo",
                (empresa, id),
            )? {
                elegidas.insert(campo, fila);
            }
        }
    }
    if datos["filas_existencias"].as_u64().unwrap_or_default() > 0 && revision_vigente(datos)
    {
        let campo = "id_bodega_apertura";
        let bodega = id(campo).or_else(|| datos["bodega_original"].as_u64());
        let filtro = if formulario.contains_key(campo) || bodega.is_some() {
            "b.id = ?"
        } else {
            "b.es_principal"
        };
        let mut parametros = vec![mysql::Value::from(empresa)];
        if formulario.contains_key(campo) || bodega.is_some() {
            parametros.push(bodega.into());
        }
        let fila = db.exec_first(
            format!(
                "SELECT b.id,CONCAT(s.nombre,' · ',b.nombre) FROM inv_bodegas b
            JOIN erp_sucursales s ON s.id = b.id_sucursal AND s.id_empresa = b.id_empresa
            WHERE b.id_empresa = ? AND b.activo AND {filtro} ORDER BY b.id LIMIT 1"
            ),
            mysql::Params::Positional(parametros),
        )?;
        if let Some(fila) = fila {
            elegidas.insert(campo.into(), fila);
        }
        let campo = "id_cuenta_apertura";
        if let Some(id) = id(campo).or_else(|| datos["cuenta_original"].as_u64()) {
            if let Some(fila) = db.exec_first("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas
                WHERE id_empresa = ? AND id = ? AND activo AND auxiliar AND NOT efectivo AND clase = 'patrimonio'",
                (empresa,id))? {
                elegidas.insert(campo.into(),fila);
            }
        }
    }
    Ok(elegidas)
}

#[cfg(test)]
pub fn procesar(
    db: &mut Conexion,
    clase: Clase,
    ambito: u64,
    usuario: u64,
    id: &str,
    filas: &[Fila],
    seleccion: Option<Seleccion>,
) -> Result<(), Error> {
    procesar_validando(db, clase, ambito, usuario, id, filas, seleccion, |_| Ok(()))
}

pub(super) fn procesar_validando(
    db: &mut Conexion,
    clase: Clase,
    ambito: u64,
    usuario: u64,
    id: &str,
    filas: &[Fila],
    seleccion: Option<Seleccion>,
    mut revalidar: impl FnMut(&mut Conexion) -> Result<(), Error>,
) -> Result<(), Error> {
    let tabla = clase.tabla();
    let llave = clase.ambito();
    let marca = super::super::persistencia::marca(db);
    if clase == Clase::Personas {
        db.exec_drop(&format!("UPDATE {tabla} SET estado = 'procesando', total = ?, inicio_progreso = {marca}, updated_at = {marca}
            WHERE id = ? AND {llave} = ? AND estado IN ('pendiente','preparando') AND (procesadas = 0 OR total = ?)"), (filas.len(), id, ambito, filas.len()))?;
    }
    loop {
        let continuar = db.escritura(|db| -> Result<bool, Error> {
            if clase == Clase::Productos {
                bloquear_empresa(db, ambito)?;
            }
            let Some((procesadas,total)) = db.exec_first::<(u64,u64),_>(format!("SELECT procesadas,total FROM {tabla} WHERE id = ? AND {llave} = ?
                AND estado = 'procesando' FOR UPDATE"), (id, ambito))? else { return Ok(false); };
            if total != filas.len() as u64 || procesadas > total {
                return Err(Error::Datos("El archivo recuperado no coincide con el avance de la importación."));
            }
            if procesadas == total {
                let limpiar = if clase == Clase::Productos { ", preparacion = NULL" } else { "" };
                db.exec_drop(&format!("UPDATE {tabla} SET estado = 'completada', error = NULL, updated_at = {marca}{limpiar}
                    WHERE id = ? AND {llave} = ? AND estado = 'procesando' AND procesadas = total"), (id, ambito))?;
                return Ok(false);
            }
            revalidar(db)?;
            let inicio = procesadas as usize;
            let lote = &filas[inicio..(inicio + 100).min(filas.len())];
            let apertura = if let Some(seleccion) = seleccion {
                let fecha = db.sql("DATE_FORMAT(confirmada_en - INTERVAL 5 HOUR, '%Y-%m-%d')", "to_char(confirmada_en AT TIME ZONE 'UTC' AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD')");
                let dia: Option<String> = db.exec_first(format!("SELECT COALESCE({fecha},'') FROM inv_importaciones WHERE id = ? AND id_empresa = ?"), (id, ambito))?;
                let dia = dia.filter(|d| !d.is_empty()).ok_or(Error::Datos("Confirma la fecha de apertura de la importación."))?;
                Some(apertura::validar_fecha(db, ambito, seleccion, &dia)?)
            } else { None };
            let catalogos = if clase == Clase::Productos { Catalogos::cargar(db, ambito)? } else { Catalogos::default() };
            let tarifas = if clase == Clase::Productos { tarifas_importacion(db, ambito)? } else { BTreeMap::new() };
            let (mut nuevas, mut existentes, mut omitidas, mut ingresos) = (0, 0, 0, 0);
            for (indice, fila) in lote.iter().enumerate() {
                let resultado = match clase {
                    Clase::Productos => producto(db, ambito, usuario, fila, &catalogos, &tarifas, apertura.as_ref(), id, inicio + indice + 1)?,
                    Clase::Personas => persona(db, usuario, fila)?,
                };
                match resultado {
                    FilaGuardada::Nueva => nuevas += 1,
                    FilaGuardada::IngresoInicial => { nuevas += 1; ingresos += 1; }
                    FilaGuardada::Existente => existentes += 1,
                    FilaGuardada::Omitida => omitidas += 1,
                }
            }
            let mut parametros = vec![lote.len().into(), nuevas.into(), existentes.into(), omitidas.into()];
            let stock = if clase == Clase::Productos {
                parametros.push(ingresos.into());
                ", ingresos_iniciales = ingresos_iniciales + ?"
            } else { "" };
            parametros.extend([mysql::Value::from(id), ambito.into()]);
            db.exec_drop(&format!("UPDATE {tabla} SET procesadas = procesadas + ?, importadas = importadas + ?,
                existentes = existentes + ?, omitidas = omitidas + ?{stock}, updated_at = {marca} WHERE id = ? AND {llave} = ?"),
                mysql::Params::Positional(parametros))?;
            Ok(true)
        })?;
        if !continuar { break; }
    }
    Ok(())
}

pub(super) fn procesar_personas_validando(
    db: &mut Conexion,
    ambito: u64,
    usuario: u64,
    id: &str,
    libro: &LibroPersonas,
    mut revalidar: impl FnMut(&mut Conexion) -> Result<(), Error>,
) -> Result<(), Error> {
    let total = libro.total as u64;
    let marca = super::super::persistencia::marca(db);
    db.exec_drop(&format!("UPDATE personas_importaciones SET estado='procesando',total=?,inicio_progreso={marca},updated_at={marca}
        WHERE id=? AND id_usuario=? AND estado IN ('pendiente','preparando') AND (procesadas=0 OR total=?)"), (total,id,ambito,total))?;
    let Some((procesadas,total_guardado)) = db.exec_first::<(u64,u64),_>(
        "SELECT procesadas,total FROM personas_importaciones WHERE id=? AND id_usuario=? AND estado='procesando'",
        (id,ambito),
    )? else { return Ok(()); };
    if total != total_guardado || procesadas > total {
        return Err(Error::Datos("El archivo recuperado no coincide con el avance de la importación."));
    }
    let mut recibidas = 0_u64;
    let mut lote = Vec::with_capacity(100);
    let mut error_lote = None;
    let lectura = libro.recorrer(|fila| {
        recibidas += 1;
        if recibidas <= procesadas {
            return Ok(());
        }
        lote.push(fila);
        if lote.len() == 100 {
            let inicio = recibidas - lote.len() as u64;
            if let Err(error) = guardar_lote_personas(db, id, ambito, usuario, inicio, total, &lote, &mut revalidar) {
                error_lote = Some(error);
                return Err("No se pudo guardar el lote de personas.");
            }
            lote.clear();
        }
        Ok(())
    });
    if let Some(error) = error_lote {
        return Err(error);
    }
    lectura.map_err(Error::Datos)?;
    if !lote.is_empty() {
        guardar_lote_personas(db, id, ambito, usuario, recibidas - lote.len() as u64, total, &lote, &mut revalidar)?;
    }
    db.exec_drop(&format!("UPDATE personas_importaciones SET estado='completada',error=NULL,updated_at={marca}
        WHERE id=? AND id_usuario=? AND estado='procesando' AND procesadas=total AND total=?"), (id,ambito,total))?;
    Ok(())
}

fn guardar_lote_personas(
    db: &mut Conexion,
    id: &str,
    ambito: u64,
    usuario: u64,
    inicio: u64,
    total: u64,
    lote: &[Fila],
    revalidar: &mut impl FnMut(&mut Conexion) -> Result<(), Error>,
) -> Result<(), Error> {
    db.escritura(|db| -> Result<(), Error> {
        let avance = db.exec_first::<(u64,u64),_>(
            "SELECT procesadas,total FROM personas_importaciones WHERE id=? AND id_usuario=? AND estado='procesando' FOR UPDATE",
            (id,ambito),
        )?;
        if avance != Some((inicio,total)) {
            return Err(Error::Datos("El archivo recuperado no coincide con el avance de la importación."));
        }
        revalidar(db)?;
        let (mut nuevas, mut existentes, mut omitidas) = (0_u64, 0_u64, 0_u64);
        for fila in lote {
            match persona(db, usuario, fila)? {
                FilaGuardada::Nueva | FilaGuardada::IngresoInicial => nuevas += 1,
                FilaGuardada::Existente => existentes += 1,
                FilaGuardada::Omitida => omitidas += 1,
            }
        }
        let marca = super::super::persistencia::marca(db);
        db.exec_drop(&format!("UPDATE personas_importaciones SET procesadas=procesadas+?, importadas=importadas+?,
            existentes=existentes+?, omitidas=omitidas+?,updated_at={marca} WHERE id=? AND id_usuario=?"),
            (lote.len(),nuevas,existentes,omitidas,id,ambito))?;
        Ok(())
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum FilaGuardada {
    Nueva,
    IngresoInicial,
    Existente,
    Omitida,
}

fn decimal(
    texto: Option<&String>,
    escala: u32,
    max: i64,
    negativo_cero: bool,
    redondear: bool,
) -> Option<i64> {
    let Some(texto) = texto else { return Some(0) };
    let texto = texto.replace(',', ".");
    let sin_signo = texto.trim_start_matches(['+', '-']);
    if texto.len() - sin_signo.len() > 1 {
        return None;
    }
    let (entero, fraccion) = sin_signo.split_once('.').unwrap_or((sin_signo, ""));
    if sin_signo.is_empty()
        || entero.is_empty() && fraccion.is_empty()
        || !entero
            .bytes()
            .chain(fraccion.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    if texto.starts_with('-') {
        return (negativo_cero || entero.bytes().chain(fraccion.bytes()).all(|b| b == b'0'))
            .then_some(0);
    }
    let entero = if entero.is_empty() {
        0
    } else {
        entero.parse::<i64>().ok()?
    };
    let fraccion = fraccion.trim_end_matches('0');
    if entero > max
        || entero == max && !fraccion.is_empty()
        || !redondear && fraccion.len() > escala as usize
    {
        return None;
    }
    let mut valor = entero * 10_i64.pow(escala);
    for (pos, b) in fraccion.bytes().take(escala as usize).enumerate() {
        valor += i64::from(b - b'0') * 10_i64.pow(escala - pos as u32 - 1);
    }
    if redondear
        && fraccion
            .as_bytes()
            .get(escala as usize)
            .is_some_and(|b| *b >= b'5')
    {
        valor += 1;
    }
    Some(valor)
}

fn validar_fila(fila: &Fila) -> Result<(i64, i64), &'static str> {
    for (clave, max, error) in [
        ("codigo", 60, "Revisa los campos de la fila: codigo."),
        ("nombre", 255, "Revisa los campos de la fila: nombre."),
        ("unidad", 30, "Revisa los campos de la fila: unidad."),
        ("marca", 100, "Revisa los campos de la fila: marca."),
        ("categoria", 100, "Revisa los campos de la fila: categoria."),
        (
            "codigo_barras",
            80,
            "Revisa los campos de la fila: codigo_barras.",
        ),
        (
            "descripcion",
            500,
            "Revisa los campos de la fila: descripcion.",
        ),
        (
            "registro_sanitario",
            120,
            "Revisa los campos de la fila: registro_sanitario.",
        ),
        (
            "fabricante",
            160,
            "Revisa los campos de la fila: fabricante.",
        ),
        (
            "codigo_externo",
            120,
            "Revisa los campos de la fila: codigo_externo.",
        ),
        (
            "id_producto_externo",
            120,
            "Revisa los campos de la fila: id_producto_externo.",
        ),
        (
            "sistema_externo",
            100,
            "Revisa los campos de la fila: sistema_externo.",
        ),
        (
            "codigo_qr",
            1024,
            "Revisa los campos de la fila: codigo_qr.",
        ),
    ] {
        if fila
            .get(clave)
            .map_or(matches!(clave, "codigo" | "nombre" | "unidad"), |s| {
                s.contains('\0')
                    || s.is_empty()
                    || match clave {
                        "codigo" => s.to_uppercase().chars().count() > max,
                        "unidad" | "marca" | "categoria" => {
                            s.split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" ")
                                .chars()
                                .count()
                                > max
                        }
                        _ => s.chars().count() > max,
                    }
            })
        {
            return Err(error);
        }
    }
    let tipo = fila.get("tipo_producto").map_or("producto", String::as_str);
    if !matches!(tipo, "producto" | "no_inventariable" | "servicio") {
        return Err("Revisa los campos de la fila: tipo_producto.");
    }
    if fila.contains_key("fecha_vencimiento")
        && fecha(campo(fila, "fecha_vencimiento", 30)).is_none()
    {
        return Err("Revisa los campos de la fila: fecha_vencimiento.");
    }
    decimal(fila.get("precio_venta"), 2, 1_000_000, false, false)
        .ok_or("Revisa los campos de la fila: precio_venta.")?;
    let cantidad = decimal(fila.get("cantidad_inicial"), 3, 1_000_000, true, false)
        .ok_or("Revisa los campos de la fila: cantidad_inicial.")?;
    let costo = decimal(fila.get("costo_unitario_inicial"), 2, 100_000, false, true)
        .ok_or("Revisa los campos de la fila: costo_unitario_inicial.")?
        * 100;
    if cantidad > 0 {
        if tipo != "producto" || !fila.contains_key("categoria") {
            return Err("La cantidad inicial requiere un producto inventariable con categoría.");
        }
        if (cantidad * costo + 50_000) / 100_000 < 1 {
            return Err("Indica un costo unitario que dé un valor inicial de al menos USD 0,01.");
        }
    }
    Ok((cantidad, costo))
}

fn id_producto_por_codigo(
    db: &mut Conexion,
    empresa: u64,
    codigo: &str,
) -> mysql::Result<Option<u64>> {
    db.exec_first(
        "SELECT id FROM inv_productos WHERE id_empresa = ? AND codigo = ?",
        (empresa, codigo),
    )
}

fn producto_por_codigo(db: &mut Conexion, empresa: u64, codigo: &str) -> mysql::Result<Option<(u64, Option<u64>)>> {
    db.exec_first("SELECT id,iva_codigo FROM inv_productos WHERE id_empresa = ? AND codigo = ?", (empresa,codigo))
}

pub(super) fn tarifas_importacion(db: &mut Conexion, empresa: u64) -> Result<BTreeMap<u64, u64>, Error> {
    let (hoy, _) = crate::modulos::panel::infraestructura::fecha(db)?;
    crate::modulos::comercial::venta::tarifas(db, empresa, &hoy).map_err(|_| Error::Base)
}

fn campo(fila: &Fila, clave: &str, max: usize) -> Option<String> {
    let campo = fila.get(clave)?;
    (!campo.is_empty() && !campo.contains('\0')).then(|| campo.chars().take(max).collect())
}

pub(super) fn fecha(texto: Option<String>) -> Option<String> {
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

type Catalogo = (u64, String, bool);

#[derive(Default)]
struct Catalogos(HashMap<(&'static str, String), Catalogo>);

impl Catalogos {
    fn cargar(db: &mut Conexion, empresa: u64) -> mysql::Result<Self> {
        let mut registros = HashMap::new();
        for tabla in ["inv_unidades", "inv_marcas", "inv_categorias"] {
            for registro in db.exec::<Catalogo,_>(
                format!("SELECT id,nombre,activo FROM {tabla} WHERE id_empresa = ? ORDER BY activo, id DESC"),
                (empresa,),
            )? {
                registros.insert((tabla, Self::clave(&registro.1)), registro);
            }
        }
        Ok(Self(registros))
    }

    fn clave(nombre: &str) -> String {
        nombre
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    }

    fn buscar(&self, tabla: &'static str, nombre: &str) -> Option<Catalogo> {
        self.0.get(&(tabla, Self::clave(nombre))).cloned()
    }

    fn obtener(
        &mut self,
        db: &mut Conexion,
        empresa: u64,
        usuario: u64,
        tabla: &'static str,
        nombre: &str,
    ) -> mysql::Result<Catalogo> {
        if let Some(registro) = self.buscar(tabla, nombre) {
            return Ok(registro);
        }
        let palabra = nombre.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut base: String = normalizar(&palabra)
            .replace('_', "-")
            .to_uppercase()
            .chars()
            .take(45)
            .collect();
        if base.is_empty() {
            use sha2::{Digest, Sha256};
            let huella = format!("{:x}", Sha256::digest(palabra.as_bytes()));
            base = format!("IMP-{}", &huella[..16]);
        }
        let mut codigo = base.clone();
        let mut sufijo = 2;
        while db
            .exec_first::<u64, _>(
                format!("SELECT id FROM {tabla} WHERE id_empresa = ? AND codigo = ?"),
                (empresa, &codigo),
            )?
            .is_some()
        {
            codigo = format!("{base}-{sufijo}");
            sufijo += 1;
        }
        let marca = super::super::persistencia::marca(db);
        let id = crate::modulos::empresas::insertar_id(db,
            &format!("INSERT INTO {tabla} (id_empresa,codigo,nombre,activo,id_usuario_creacion,created_at,updated_at)
            VALUES (?,?,?,TRUE,?,{marca},{marca})"), (empresa,&codigo,&palabra,usuario))?;
        let registro = (id, palabra.clone(), true);
        self.0
            .insert((tabla, palabra.to_lowercase()), registro.clone());
        Ok(registro)
    }
}

fn producto(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    fila: &Fila,
    catalogos: &Catalogos,
    tarifas: &BTreeMap<u64, u64>,
    apertura: Option<&Apertura>,
    importacion: &str,
    indice: usize,
) -> Result<FilaGuardada, Error> {
    let Ok((cantidad, costo)) = validar_fila(fila) else {
        return Ok(FilaGuardada::Omitida);
    };
    let Ok(iva) = super::iva::resolver(fila, tarifas) else {
        return Ok(FilaGuardada::Omitida);
    };
    let codigo = fila["codigo"].to_uppercase();
    if let Some((id, iva_actual)) = producto_por_codigo(db, empresa, &codigo)? {
        if let Some(iva) = iva.filter(|_| iva_actual.is_none()) {
            let tiempo = super::super::persistencia::marca(db);
            db.exec_drop(&format!("UPDATE inv_productos SET iva_codigo=?,id_usuario_modificacion=?,updated_at={tiempo} WHERE id_empresa=? AND id=? AND iva_codigo IS NULL"), (iva,usuario,empresa,id))?;
        }
        return Ok(FilaGuardada::Existente);
    }
    let Some(iva) = iva else {
        return Ok(FilaGuardada::Omitida);
    };
    let nombre = &fila["nombre"];
    let tipo = fila.get("tipo_producto").map_or("producto", String::as_str);
    let precio = fila
        .get("precio_venta")
        .map(|valor| valor.replace(',', "."));
    let barras = campo(fila, "codigo_barras", 80);
    if let Some(barras) = &barras {
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM inv_productos WHERE id_empresa = ? AND codigo_barras = ?",
                (empresa, barras),
            )?
            .is_some()
        {
            return Ok(FilaGuardada::Omitida);
        }
    }
    let mut relaciones = Vec::new();
    for (campo, tabla) in [
        ("unidad", "inv_unidades"),
        ("categoria", "inv_categorias"),
        ("marca", "inv_marcas"),
    ] {
        let registro = if let Some(nombre) = fila.get(campo) {
            let registro = catalogos.buscar(tabla, nombre).filter(|r| r.2);
            if registro.is_none() {
                return if cantidad > 0 {
                    Err(Error::Datos(
                        "Activa la unidad, categoría y marca de los productos con ingreso inicial.",
                    ))
                } else {
                    Ok(FilaGuardada::Omitida)
                };
            }
            registro
        } else {
            None
        };
        relaciones.push(registro);
    }
    let [Some((id_unidad, unidad, _)), categoria, marca]: [Option<Catalogo>; 3] =
        relaciones.try_into().map_err(|_| Error::Base)?
    else {
        return Err(Error::Base);
    };
    let id_categoria = categoria.as_ref().map(|(id, _, _)| *id);
    let tiempo = super::super::persistencia::marca(db);
    let sql = format!("INSERT INTO inv_productos (id_empresa,codigo,nombre,unidad,id_unidad,categoria,id_categoria,marca,id_marca,tipo_producto,precio_venta,codigo_barras,
        descripcion,fecha_vencimiento,registro_sanitario,fabricante,codigo_externo,id_producto_externo,sistema_externo,codigo_qr,iva_codigo,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,{tiempo},{tiempo})");
    let valores = vec![
        empresa.into(),
        (&codigo).into(),
        nombre.into(),
        unidad.into(),
        id_unidad.into(),
        categoria.as_ref().map(|(_, n, _)| n.as_str()).into(),
        id_categoria.into(),
        marca.as_ref().map(|(_, n, _)| n.as_str()).into(),
        marca.map(|(id, _, _)| id).into(),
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
        iva.into(),
        usuario.into(),
    ];
    let resultado = insertar(db, &sql, valores)?;
    if resultado != FilaGuardada::Nueva || cantidad == 0 {
        return Ok(resultado);
    }
    let apertura = apertura.ok_or(Error::Datos(
        "Confirma los datos del ingreso inicial de inventario.",
    ))?;
    let producto = id_producto_por_codigo(db, empresa, &codigo)?.ok_or(Error::Base)?;
    apertura::registrar(
        db,
        empresa,
        usuario,
        apertura,
        producto,
        id_categoria.ok_or(Error::Base)?,
        &codigo,
        importacion,
        indice,
        cantidad,
        costo,
    )?;
    Ok(FilaGuardada::IngresoInicial)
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
            "erp_empresas",
            "erp_sucursales",
            "erp_parametros_fiscales",
            "inv_plantillas_contables",
            "inv_bodegas",
            "co_cuentas",
            "co_periodos",
            "co_integraciones",
            "inv_operaciones",
            "inv_existencias",
            "inv_kardex",
            "co_asientos",
            "co_lineas",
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
        db.exec_drop("INSERT INTO pg_temp.erp_empresas (id,ruc,razon_social) VALUES (1001,'1111111111001','Prueba'),(1002,'2222222222001','Otra')", ()).unwrap();
        // La tarifa de la otra empresa no resuelve el IVA, ni siquiera al revalidar.
        db.exec_drop("INSERT INTO pg_temp.erp_parametros_fiscales (id_empresa,concepto,codigo,nombre,unidad,valor,vigente_desde,activo) VALUES (1002,'iva','4','IVA general','porcentaje',15,'2020-01-01',TRUE)", ()).unwrap();
        db.exec_drop("INSERT INTO pg_temp.inv_plantillas_contables (id,id_empresa,codigo,nombre,cuentas) VALUES (10,1001,'P','Prueba','{}')", ()).unwrap();
        let productos = super::super::archivo::leer(
            "Código;Nombre;Unidad;Categoría;Marca;Precio de venta;Tiene IVA\nA1;Producto;Caja;Instrumental;Marca de prueba;12,25;Sí\nA1;Repetido;Caja;Instrumental;Marca de prueba;1;Sí\nIVA2;Producto gravado;Caja;Instrumental;Marca de prueba;20;Sí\nIVA3;Producto sin gravar;Caja;Instrumental;Marca de prueba;20;No\nIVA4;Producto inválido;Caja;Instrumental;Marca de prueba;20;desconocido\nIVA5;Falta definir;Caja;Instrumental;Marca de prueba;20;".as_bytes(),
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
        preparar(&mut db, 1001, 2001, &id, &productos).unwrap();
        let antes = preparada(&mut db, 1001, &id).unwrap().unwrap().1;
        assert_eq!(antes["motivos"][super::super::iva::GENERAL], 3);
        assert!(super::super::vista::requiere_tarifa_general(&antes));
        db.exec_drop("INSERT INTO pg_temp.erp_parametros_fiscales (id_empresa,concepto,codigo,nombre,unidad,valor,vigente_desde,activo) VALUES (1001,'iva','IVA-001','IVA general','porcentaje',15,'2020-01-01',TRUE)", ()).unwrap();
        let revalidar = [("revalidar".into(), "1".into())].into();
        assert!(matches!(confirmar(&mut db, 1001, 2001, &id, &revalidar).unwrap(), Some(Confirmacion::Revalidada)));
        assert_eq!(db.exec_first::<u64, _>("SELECT COUNT(*) FROM pg_temp.inv_productos", ()).unwrap(), Some(0));
        let vista_previa = preparada(&mut db, 1001, &id).unwrap().unwrap().1;
        assert!(!super::super::vista::requiere_tarifa_general(&vista_previa));
        assert_eq!(vista_previa["filas_invalidas"], 2);
        assert!(vista_previa["incidencias"][1]["motivo"].as_str().unwrap().contains("Completa la columna IVA"));
        assert!(
            historial(&mut db, Clase::Productos, 1002)
                .unwrap()
                .is_empty()
        );
        assert!(
            confirmar(&mut db, 1002, 2001, &id, &HashMap::new())
                .unwrap()
                .is_none()
        );
        let categoria: u64 = db
            .exec_first("SELECT id FROM pg_temp.inv_categorias", ())
            .unwrap()
            .unwrap();
        let formulario = [(format!("plantillas[{categoria}]"), "10".to_owned())].into();
        let Some(Confirmacion::Importar(filas, seleccion)) =
            confirmar(&mut db, 1001, 2001, &id, &formulario).unwrap()
        else {
            panic!("Confirmación pendiente")
        };
        assert!(
            confirmar(&mut db, 1001, 2001, &id, &formulario)
                .unwrap()
                .is_none()
        );
        procesar(
            &mut db,
            Clase::Productos,
            1001,
            2001,
            &id,
            &filas,
            seleccion,
        )
        .unwrap();
        let tarea = historial(&mut db, Clase::Productos, 1001)
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(
            (tarea.estado.as_str(), tarea.nuevas, tarea.existentes),
            ("completada", 3, 1)
        );
        assert_eq!(tarea.omitidas, 2);
        let guardado: Option<(String, String)> = db
            .exec_first(
                "SELECT nombre, CAST(precio_venta AS TEXT) FROM pg_temp.inv_productos WHERE codigo='A1'",
                (),
            )
            .unwrap();
        assert_eq!(guardado, Some(("Producto".into(), "12.25".into())));
        let codigos: Vec<(String, Option<u64>)> = db.exec("SELECT codigo,iva_codigo FROM pg_temp.inv_productos WHERE id_empresa=1001 ORDER BY codigo", ()).unwrap();
        assert_eq!(codigos, vec![("A1".into(),Some(4)),("IVA2".into(),Some(4)),("IVA3".into(),Some(0))]);

        // Simula un producto anterior al requisito de IVA.
        db.exec_drop("UPDATE pg_temp.inv_productos SET iva_codigo=NULL WHERE codigo='A1'", ()).unwrap();
        let correccion = super::super::archivo::leer("Código;Nombre;Unidad;Precio de venta;IVA\nA1;Cambio ignorado;Caja;99;No\nIVA2;Cambio ignorado;Caja;99;No".as_bytes(), false, false).unwrap();
        let nuevo = super::super::identificador().unwrap();
        crear(&mut db, Clase::Productos, 1001, 2001, &nuevo, "iva.csv", false).unwrap();
        preparar(&mut db, 1001, 2001, &nuevo, &correccion).unwrap();
        assert_eq!(preparada(&mut db, 1001, &nuevo).unwrap().unwrap().1["iva_por_completar"], 1);
        let Some(Confirmacion::Importar(filas, seleccion)) = confirmar(&mut db, 1001, 2001, &nuevo, &HashMap::new()).unwrap() else { panic!("Corrección pendiente") };
        procesar(&mut db, Clase::Productos, 1001, 2001, &nuevo, &filas, seleccion).unwrap();
        let guardados: Vec<(String, String, Option<u64>)> = db.exec("SELECT codigo,CAST(precio_venta AS TEXT),iva_codigo FROM pg_temp.inv_productos WHERE id_empresa=1001 ORDER BY codigo", ()).unwrap();
        assert_eq!(guardados, vec![("A1".into(),"12.25".into(),Some(0)),("IVA2".into(),"20.00".into(),Some(4)),("IVA3".into(),"20.00".into(),Some(0))]);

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
        procesar(&mut db, Clase::Personas, 2001, 2001, &id, &personas, None).unwrap();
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

        for sql in [
            "INSERT INTO pg_temp.erp_sucursales (id,id_empresa,codigo,nombre) VALUES (20,1001,'01','Matriz')",
            "INSERT INTO pg_temp.inv_bodegas (id,id_empresa,id_sucursal,codigo,nombre,es_principal) VALUES (30,1001,20,'01','Principal',TRUE), (31,1001,20,'02','Secundaria',NULL)",
            "INSERT INTO pg_temp.co_cuentas (id,id_empresa,codigo,nombre,clase) VALUES (40,1001,'1','Inventario','activo'), (41,1001,'3','Apertura','patrimonio'), (42,1002,'3','Otra empresa','patrimonio')",
            "INSERT INTO pg_temp.co_periodos (id,id_empresa,nombre,desde,hasta) VALUES (50,1001,'Apertura','2000-01-01','2099-12-31')",
            "INSERT INTO pg_temp.co_integraciones (id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (1001,TRUE,'2000-01-01','{}','{}')",
            "UPDATE pg_temp.inv_plantillas_contables SET cuentas = '{\"inventario\":40}' WHERE id = 10",
        ] {
            db.exec_drop(sql, ()).unwrap();
        }
        let id = super::super::identificador().unwrap();
        let buscar = super::super::super::persistencia::buscar_opciones;
        assert_eq!(
            buscar(&mut db, 1001, None, "categorias", &HashMap::new(), "%%", 0).unwrap(),
            Some(vec![(categoria, "Instrumental".into())])
        );
        assert_eq!(
            buscar(&mut db, 1001, None, "plantillas", &HashMap::new(), "%%", 0).unwrap(),
            Some(vec![(10, "Prueba".into())])
        );
        let clase = [("clase".into(), "patrimonio".into())].into();
        assert_eq!(
            buscar(&mut db, 1001, None, "cuentas", &clase, "%3%", 0).unwrap(),
            Some(vec![(41, "3 · Apertura".into())])
        );
        assert_eq!(
            buscar(&mut db, 1001, None, "cuentas", &clase, "%inventario%", 0).unwrap(),
            Some(vec![])
        );
        assert_eq!(
            buscar(
                &mut db,
                1001,
                None,
                "bodegas",
                &HashMap::new(),
                "%matriz%",
                0
            )
            .unwrap()
            .unwrap()
            .len(),
            2
        );
        assert_eq!(
            buscar(
                &mut db,
                1001,
                None,
                "plantillas",
                &HashMap::new(),
                "%prueba%",
                20
            )
            .unwrap(),
            Some(vec![])
        );
        let stock = super::super::archivo::leer(
            "Código;Nombre;Unidad;Categoría;Cantidad inicial;Costo unitario inicial;IVA
A2;Producto con stock;CÁPSULA;Instrumental;8;2,75;No"
                .as_bytes(),
            false,
            false,
        )
        .unwrap();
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
        preparar(&mut db, 1001, 2001, &id, &stock).unwrap();
        assert!(matches!(
            confirmar(&mut db, 1001, 2001, &id, &HashMap::new()),
            Err(Error::Datos(_))
        ));
        let mut formulario: HashMap<_, _> = [
            ("id_bodega_apertura".into(), "30".into()),
            ("id_cuenta_apertura".into(), "42".into()),
        ]
        .into();
        assert!(matches!(
            confirmar(&mut db, 1001, 2001, &id, &formulario),
            Err(Error::Datos(_))
        ));
        let (nombre, datos) = preparada(&mut db, 1001, &id).unwrap().unwrap();
        let configuracion = revision(&mut db, 1001, &datos).unwrap();
        let elegidas = selecciones(&mut db, 1001, &configuracion, &datos, &HashMap::new()).unwrap();
        assert_eq!(elegidas.len(), 1);
        let html =
            super::super::vista::revision(&id, &nombre, &datos, &configuracion, None, &elegidas, Default::default());
        assert!(html.contains("Plantillas contables por categoría"));
        assert!(html.contains(r#"value="30" selected"#));
        assert!(html.contains("Confirmar e importar"));
        formulario.insert("id_cuenta_apertura".into(), "41".into());
        let Some(Confirmacion::Importar(filas, seleccion)) =
            confirmar(&mut db, 1001, 2001, &id, &formulario).unwrap()
        else {
            panic!("Confirmación pendiente");
        };
        db.exec_drop(
            "ALTER TABLE pg_temp.co_lineas ADD CONSTRAINT fallo_linea CHECK (debe = 0)",
            (),
        )
        .unwrap();
        assert!(
            procesar(
                &mut db,
                Clase::Productos,
                1001,
                2001,
                &id,
                &filas,
                seleccion
            )
            .is_err()
        );
        assert!(
            id_producto_por_codigo(&mut db, 1001, "A2")
                .unwrap()
                .is_none()
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT COUNT(*) FROM pg_temp.inv_existencias", ())
                .unwrap(),
            Some(0)
        );
        db.exec_drop(
            "ALTER TABLE pg_temp.co_lineas DROP CONSTRAINT fallo_linea",
            (),
        )
        .unwrap();
        procesar(
            &mut db,
            Clase::Productos,
            1001,
            2001,
            &id,
            &filas,
            seleccion,
        )
        .unwrap();
        procesar(
            &mut db,
            Clase::Productos,
            1001,
            2001,
            &id,
            &filas,
            seleccion,
        )
        .unwrap();
        let tarea = historial(&mut db, Clase::Productos, 1001)
            .unwrap()
            .into_iter()
            .find(|t| t.id == id)
            .unwrap();
        assert_eq!(
            (tarea.estado.as_str(), tarea.nuevas, tarea.ingresos),
            ("completada", 1, 1)
        );
        assert_eq!(
            db.exec_first::<(u64, u64), _>(
                "SELECT cantidad,costo_promedio FROM pg_temp.inv_existencias",
                ()
            )
            .unwrap(),
            Some((8000, 27500))
        );
        assert_eq!(
            db.exec_first::<(u64, u64), _>(
                "SELECT saldo_anterior,saldo FROM pg_temp.inv_kardex",
                ()
            )
            .unwrap(),
            Some((0, 8000))
        );
        assert_eq!(db.exec_first::<(String,u64),_>("SELECT a.flujo,a.total FROM pg_temp.co_asientos a JOIN pg_temp.inv_operaciones o ON a.id_origen = o.id", ()).unwrap(),
            Some(("apertura".into(),2200)));
        assert_eq!(
            db.exec::<(u64, u64, u64), _>(
                "SELECT id_cuenta,debe,haber FROM pg_temp.co_lineas ORDER BY id_cuenta",
                ()
            )
            .unwrap(),
            vec![(40, 2200, 0), (41, 0, 2200)]
        );
    }
}
