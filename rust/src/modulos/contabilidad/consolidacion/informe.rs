use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use axum::http::StatusCode;
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::datos::{self, Grupo};
use crate::{
    modulos::{
        configuracion::{administracion::Error, persistencia::marca},
        empresas::insertar_id,
    },
    persistencia::{Conexion, Consulta},
};

#[derive(Clone)]
struct Cuenta {
    codigo: String,
    nombre: String,
    clase: String,
    efectivo: bool,
}

struct Detalle {
    empresa: Option<u64>,
    asiento: Option<u64>,
    linea: Option<u64>,
    partida: Option<u64>,
    cuenta: u64,
    codigo: String,
    nombre: String,
    clase: String,
    efectivo: bool,
    participacion: u64,
    fecha: String,
    tipo: &'static str,
    flujo: Option<String>,
    tasa_apertura: Option<u64>,
    tasa_cierre: Option<u64>,
    tasa_movimiento: Option<u64>,
    saldo_usd: Option<i64>,
    apertura: i64,
    movimiento: i64,
    cierre: i64,
}

impl Detalle {
    fn nuevo(
        cuenta: u64,
        c: &Cuenta,
        empresa: Option<u64>,
        participacion: u64,
        fecha: String,
        tipo: &'static str,
    ) -> Self {
        Self {
            empresa,
            asiento: None,
            linea: None,
            partida: None,
            cuenta,
            codigo: c.codigo.clone(),
            nombre: c.nombre.clone(),
            clase: c.clase.clone(),
            efectivo: c.efectivo,
            participacion,
            fecha,
            tipo,
            flujo: None,
            tasa_apertura: None,
            tasa_cierre: None,
            tasa_movimiento: None,
            saldo_usd: None,
            apertura: 0,
            movimiento: 0,
            cierre: 0,
        }
    }
}

struct Conversion<'a> {
    grupo: &'a Grupo,
    tasas: HashMap<String, u64>,
    desde: &'a str,
    hasta: &'a str,
    apertura: String,
}

impl Conversion<'_> {
    fn tasa(&mut self, db: &mut Conexion, fecha: &str) -> Result<u64, Error> {
        if let Some(tasa) = self.tasas.get(fecha) {
            return Ok(*tasa);
        }
        let tasa = datos::tasa(db, self.grupo, fecha)?;
        self.tasas.insert(fecha.into(), tasa);
        Ok(tasa)
    }
    fn local(
        &mut self,
        db: &mut Conexion,
        d: &mut Detalle,
        saldo: i64,
        fecha_historica: &str,
        fecha_movimiento: &str,
    ) -> Result<(), Error> {
        let balance = matches!(d.clase.as_str(), "activo" | "pasivo");
        let antes = d.fecha.as_str() < self.desde;
        let cierre = if balance { self.hasta } else { fecha_historica };
        let apertura = if balance {
            self.apertura.clone()
        } else {
            fecha_historica.to_owned()
        };
        let tasa = self.tasa(db, cierre)?;
        d.saldo_usd = Some(saldo);
        d.tasa_cierre = Some(tasa);
        d.cierre = datos::convertir(saldo, tasa)?;
        if antes {
            let tasa = self.tasa(db, &apertura)?;
            d.tasa_apertura = Some(tasa);
            d.apertura = datos::convertir(saldo, tasa)?;
        } else {
            let tasa = self.tasa(db, fecha_movimiento)?;
            d.tasa_movimiento = Some(tasa);
            d.movimiento = datos::convertir(saldo, tasa)?;
        }
        Ok(())
    }
}

fn suma(a: i64, b: i64) -> Result<i64, Error> {
    a.checked_add(b).ok_or(Error::Conflicto(
        "El total de consolidación excede el importe admitido.",
    ))
}
fn neto(debe: u64, haber: u64) -> Result<i64, Error> {
    i64::try_from(i128::from(debe) - i128::from(haber)).map_err(|_| Error::Base)
}
fn anterior(db: &mut Conexion, fecha: &str) -> Result<String, Error> {
    db.exec_first(
        db.sql(
            "SELECT CAST(DATE_SUB(CAST(? AS DATE),INTERVAL 1 DAY) AS CHAR)",
            "SELECT CAST(CAST(? AS DATE)-1 AS TEXT)",
        ),
        (fecha,),
    )?
    .ok_or(Error::Base)
}

fn construir(
    db: &mut Conexion,
    g: &Grupo,
    desde: &str,
    hasta: &str,
) -> Result<Vec<Detalle>, Error> {
    let f = db.sql("CAST(desde AS CHAR)", "CAST(desde AS TEXT)");
    let h = db.sql("CAST(hasta AS CHAR)", "CAST(hasta AS TEXT)");
    let entidades:Vec<(u64,u64,String,Option<String>)>=db.exec(format!("SELECT id_empresa,participacion,{f},{h} FROM co_consolidacion_entidades WHERE id_grupo=? ORDER BY id_empresa"),(g.id,))?;
    let mut miembros = BTreeMap::new();
    for (id, p, inicio, fin) in entidades {
        if inicio.as_str() > hasta || fin.as_deref().is_some_and(|f| f < desde) {
            continue;
        }
        if inicio.as_str() > desde || fin.as_deref().is_some_and(|f| f < hasta) {
            return Err(Error::Campo(
                "desde",
                "El perímetro cambia dentro del intervalo. Genera intervalos separados en las fechas de control y registra los ajustes de adquisición o disposición.",
            ));
        }
        // Todas las escrituras contables del sistema adquieren el bloqueo de la empresa.
        db.exec_first::<u64, _>("SELECT id FROM erp_empresas WHERE id=? FOR UPDATE", (id,))?
            .ok_or(Error::Base)?;
        miembros.insert(id, p);
    }
    if !miembros.contains_key(&g.matriz) {
        return Err(Error::Campo(
            "desde",
            "La matriz debe pertenecer al perímetro durante todo el intervalo.",
        ));
    }
    let cuentas:Vec<(u64,String,String,String,bool,bool)>=db.exec("SELECT id,codigo,nombre,clase,efectivo,conversion FROM co_consolidacion_cuentas WHERE id_grupo=? ORDER BY id",(g.id,))?;
    let cta = cuentas
        .iter()
        .find(|c| c.5)
        .map(|c| c.0)
        .ok_or(Error::Base)?;
    let cuentas: HashMap<u64, Cuenta> = cuentas
        .into_iter()
        .map(|(id, codigo, nombre, clase, efectivo, _)| {
            (
                id,
                Cuenta {
                    codigo,
                    nombre,
                    clase,
                    efectivo,
                },
            )
        })
        .collect();
    let mut conv = Conversion {
        grupo: g,
        tasas: HashMap::new(),
        desde,
        hasta,
        apertura: anterior(db, desde)?,
    };
    let mut detalles = Vec::new();
    let fecha = db.sql("CAST(a.fecha AS CHAR)", "CAST(a.fecha AS TEXT)");
    for (&empresa, &participacion) in &miembros {
        let partidas:Vec<(u64,u64,String,Option<String>,Option<u64>,String,u64,u64)>=db.exec(format!("SELECT a.id,l.id,{fecha},a.flujo,m.id_consolidada,c.codigo,l.debe,l.haber FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta LEFT JOIN co_consolidacion_mapeos m ON m.id_grupo=? AND m.id_empresa=l.id_empresa AND m.id_cuenta=l.id_cuenta WHERE l.id_empresa=? AND a.fecha<=? ORDER BY a.fecha,a.id,l.id"),(g.id,empresa,hasta))?;
        let mut neto_asientos = BTreeMap::new();
        let mut totales = [0i64; 3];
        for (asiento, linea, fecha, flujo, mapeo, codigo, debe, haber) in partidas {
            let saldo = neto(debe, haber)?;
            let acumulado = neto_asientos.entry(asiento).or_insert(0i64);
            *acumulado = suma(*acumulado, saldo)?;
            if saldo == 0 {
                continue;
            }
            let mapeo=mapeo.ok_or_else(||Error::CampoDetallado("id_cuenta".into(),format!("Falta el mapeo de la cuenta {codigo} de la empresa #{empresa}, asiento #{asiento}.")))?;
            let cuenta = cuentas.get(&mapeo).ok_or(Error::Base)?;
            let mut d = Detalle::nuevo(
                mapeo,
                cuenta,
                Some(empresa),
                participacion,
                fecha.clone(),
                "local",
            );
            d.asiento = Some(asiento);
            d.linea = Some(linea);
            d.flujo = flujo;
            conv.local(db, &mut d, saldo, &fecha, &fecha)?;
            for (acumulado, valor) in totales.iter_mut().zip([d.apertura, d.movimiento, d.cierre]) {
                *acumulado = suma(*acumulado, valor)?;
            }
            detalles.push(d);
        }
        if neto_asientos.values().any(|v| *v != 0) {
            return Err(Error::Conflicto(
                "El diario de una entidad contiene asientos descuadrados.",
            ));
        }
        let mut d = Detalle::nuevo(
            cta,
            cuentas.get(&cta).ok_or(Error::Base)?,
            Some(empresa),
            participacion,
            hasta.into(),
            "conversion",
        );
        d.apertura = totales[0].checked_neg().ok_or(Error::Base)?;
        d.movimiento = totales[1].checked_neg().ok_or(Error::Base)?;
        d.cierre = totales[2].checked_neg().ok_or(Error::Base)?;
        detalles.push(d);
    }
    comprobar_conciliaciones(db, g, hasta)?;
    let ajustes:Vec<(u64,u64,Option<u64>,String,Option<String>,u64,u64,Option<u64>,String)>=db.exec(format!("SELECT p.id,p.id_cuenta,p.id_empresa,{fecha},a.flujo,p.debe,p.haber,COALESCE(a.id_reversa_de,a.id),a.tipo FROM co_consolidacion_partidas p JOIN co_consolidacion_ajustes a ON a.id_grupo=p.id_grupo AND a.id=p.id_ajuste WHERE p.id_grupo=? AND a.fecha<=? ORDER BY a.fecha,a.id,p.id"),(g.id,hasta))?;
    for (id, cuenta, empresa, fecha, flujo, debe, haber, original, tipo) in ajustes {
        let participacion = match empresa {
            Some(id) => *miembros.get(&id).ok_or(Error::Campo(
                "hasta",
                "Hay ajustes de entidades fuera del perímetro de este intervalo.",
            ))?,
            None => 10_000,
        };
        let cuenta_datos = cuentas.get(&cuenta).ok_or(Error::Base)?;
        let mut d = Detalle::nuevo(
            cuenta,
            cuenta_datos,
            empresa,
            participacion,
            fecha.clone(),
            "ajuste",
        );
        d.partida = Some(id);
        d.flujo = flujo;
        let saldo = neto(debe, haber)?;
        let conciliado = if let Some(original) = original {
            fuente_conciliacion(db, g, original, empresa)?
        } else {
            None
        };
        if let Some((importe, fecha_fuente, flujo_fuente)) = conciliado {
            let importe = i64::try_from(importe).map_err(|_| Error::Base)? * saldo.signum();
            if d.efectivo {
                d.flujo = flujo_fuente;
            }
            let historica = if matches!(d.clase.as_str(), "activo" | "pasivo") && !d.efectivo {
                fecha.as_str()
            } else {
                fecha_fuente.as_str()
            };
            let movimiento = if tipo == "reversion" {
                fecha.as_str()
            } else {
                historica
            };
            conv.local(db, &mut d, importe, historica, movimiento)?;
        } else {
            d.cierre = saldo;
            if fecha.as_str() < desde {
                d.apertura = saldo;
            } else {
                d.movimiento = saldo;
            }
        }
        detalles.push(d);
    }
    let mut totales = [0i64; 3];
    for d in &detalles {
        for (total, valor) in totales.iter_mut().zip([d.apertura, d.movimiento, d.cierre]) {
            *total = suma(*total, valor)?;
        }
    }
    // Las diferencias de redondeo de partidas recíprocas convertidas y las
    // diferencias cambiarias de sus reversiones se registran por separado.
    if totales.iter().any(|t| *t != 0) {
        if g.moneda == "USD" {
            return Err(Error::Conflicto(
                "Las eliminaciones del grupo están descuadradas.",
            ));
        }
        let mut d = Detalle::nuevo(
            cta,
            cuentas.get(&cta).ok_or(Error::Base)?,
            None,
            10_000,
            hasta.into(),
            "conversion",
        );
        d.apertura = totales[0].checked_neg().ok_or(Error::Base)?;
        d.movimiento = totales[1].checked_neg().ok_or(Error::Base)?;
        d.cierre = totales[2].checked_neg().ok_or(Error::Base)?;
        detalles.push(d);
    }
    Ok(detalles)
}

fn fuente_conciliacion(
    db: &mut Conexion,
    g: &Grupo,
    ajuste: u64,
    empresa: Option<u64>,
) -> Result<Option<(u64, String, Option<String>)>, Error> {
    let Some(empresa) = empresa else {
        return Ok(None);
    };
    let f = db.sql("CAST(a.fecha AS CHAR)", "CAST(a.fecha AS TEXT)");
    Ok(db.exec_first(format!("SELECT c.importe_usd,{f},a.flujo FROM co_consolidacion_conciliaciones c JOIN co_lineas l ON l.id=CASE WHEN c.id_empresa_debe=? THEN c.id_linea_debe ELSE c.id_linea_haber END JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento WHERE c.id_grupo=? AND c.id_ajuste=? AND l.id_empresa=?"),(empresa,g.id,ajuste,empresa))?)
}

fn comprobar_conciliaciones(db: &mut Conexion, g: &Grupo, hasta: &str) -> Result<(), Error> {
    let ajuste:Option<u64>=db.exec_first("SELECT c.id_ajuste FROM co_consolidacion_conciliaciones c JOIN co_consolidacion_ajustes a ON a.id_grupo=c.id_grupo AND a.id=c.id_ajuste JOIN co_lineas l ON (l.id=c.id_linea_debe OR l.id=c.id_linea_haber) JOIN co_asientos r ON r.id_empresa=l.id_empresa AND r.id_reversa_de=l.id_asiento WHERE c.id_grupo=? AND a.fecha<=? AND r.fecha<=? AND NOT EXISTS(SELECT 1 FROM co_consolidacion_ajustes v WHERE v.id_grupo=c.id_grupo AND v.id_reversa_de=c.id_ajuste AND v.fecha<=?) LIMIT 1",(g.id,hasta,hasta,hasta))?;
    if let Some(ajuste) = ajuste {
        return Err(Error::CampoDetallado(
            "ajustes".into(),
            format!(
                "La conciliación #{ajuste} tiene una partida de origen revertida. Registra la reversión de la eliminación antes del cierre."
            ),
        ));
    }
    Ok(())
}

fn huella_detalles(detalles: &[Detalle]) -> Result<String, Error> {
    let mut digest = Sha256::new();
    for d in detalles {
        digest.update(
            serde_json::to_vec(&json!([
                d.empresa,
                d.asiento,
                d.linea,
                d.partida,
                d.cuenta,
                d.codigo,
                d.nombre,
                d.clase,
                d.efectivo,
                d.participacion,
                d.fecha,
                d.tipo,
                d.flujo,
                d.tasa_apertura,
                d.tasa_cierre,
                d.tasa_movimiento,
                d.saldo_usd,
                d.apertura,
                d.movimiento,
                d.cierre
            ]))
            .map_err(|_| Error::Base)?,
        );
        digest.update([0]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

pub(super) fn generar(db: &mut Conexion, g: &Grupo, actor: u64, d: &Value) -> Result<u64, Error> {
    let desde = datos::fecha(d, "desde")?;
    let hasta = datos::fecha(d, "hasta")?;
    if desde > hasta {
        return Err(Error::Campo(
            "hasta",
            "La fecha final debe ser posterior o igual a la inicial.",
        ));
    }
    let clave = datos::clave(d)?;
    let huella = datos::huella(d);
    if let Some((id, anterior)) = db.exec_first::<(u64, String), _>(
        "SELECT id,huella FROM co_consolidacion_cierres WHERE id_grupo=? AND clave_operacion=?",
        (g.id, clave),
    )? {
        if huella == anterior {
            return Ok(id);
        }
        return Err(Error::Conflicto(
            "La referencia ya corresponde a otro cierre.",
        ));
    }
    let detalles = construir(db, g, desde, hasta)?;
    let huella_datos = huella_detalles(&detalles)?;
    let m = marca(db);
    let id = insertar_id(
        db,
        &format!(
            "INSERT INTO co_consolidacion_cierres(id_grupo,desde,hasta,moneda,clave_operacion,huella,huella_datos,creado_por,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,{m},{m})"
        ),
        (
            g.id,
            desde,
            hasta,
            &g.moneda,
            clave,
            huella,
            huella_datos,
            actor,
        ),
    )?;
    for lote in detalles.chunks(200) {
        let valores = vec!["(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"; lote.len()].join(",");
        let mut parametros = Vec::<Sql>::new();
        for d in lote {
            parametros.extend([
                g.id.into(),
                id.into(),
                d.empresa.into(),
                d.asiento.into(),
                d.linea.into(),
                d.partida.into(),
                d.cuenta.into(),
                d.codigo.clone().into(),
                d.nombre.clone().into(),
                d.clase.clone().into(),
                d.efectivo.into(),
                d.participacion.into(),
                d.fecha.clone().into(),
                d.tipo.into(),
                d.flujo.clone().into(),
                d.tasa_apertura.into(),
                d.tasa_cierre.into(),
                d.tasa_movimiento.into(),
                d.saldo_usd.into(),
                d.apertura.into(),
                d.movimiento.into(),
                d.cierre.into(),
            ]);
        }
        db.exec_drop(&format!("INSERT INTO co_consolidacion_detalles(id_grupo,id_cierre,id_empresa,id_asiento,id_linea,id_partida,id_cuenta,codigo,nombre,clase,efectivo,participacion,fecha,tipo,flujo,tasa_apertura,tasa_cierre,tasa_movimiento,saldo_usd,apertura,movimiento,cierre) VALUES {valores}"),Params::Positional(parametros))?;
    }
    Ok(id)
}

type Cierre = (String, String, String, String, String);
fn registro(db: &mut Conexion, g: &Grupo, id: u64) -> Result<Cierre, Error> {
    let desde = db.sql("CAST(desde AS CHAR)", "CAST(desde AS TEXT)");
    let hasta = db.sql("CAST(hasta AS CHAR)", "CAST(hasta AS TEXT)");
    db.exec_first(format!("SELECT {desde},{hasta},moneda,estado,huella_datos FROM co_consolidacion_cierres WHERE id_grupo=? AND id=?"),(g.id,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

pub(super) fn publicar(db: &mut Conexion, g: &Grupo, id: u64, actor: u64) -> Result<(), Error> {
    let (desde, hasta, _, estado, huella) = registro(db, g, id)?;
    if estado == "publicado" {
        return Ok(());
    }
    let detalles = construir(db, g, &desde, &hasta)?;
    if huella_detalles(&detalles)? != huella {
        return Err(Error::Conflicto(
            "La información de origen cambió desde la generación. Crea un nuevo cierre para revisarla.",
        ));
    }
    if detalles.iter().any(|d| {
        d.efectivo
            && d.movimiento != 0
            && d.flujo.as_deref().is_none_or(|f| {
                !matches!(
                    f,
                    "operacion" | "inversion" | "financiacion" | "apertura" | "traslado"
                )
            })
    }) {
        return Err(Error::Conflicto(
            "Hay movimientos de efectivo sin clasificación. Revisa el flujo de los asientos de origen antes de publicar.",
        ));
    }
    let m = marca(db);
    db.exec_drop(&format!("UPDATE co_consolidacion_cierres SET estado='publicado',publicado_por=?,publicado_at={m},updated_at={m} WHERE id_grupo=? AND id=?"),(actor,g.id,id))?;
    Ok(())
}

pub(super) fn consultar(db: &mut Conexion, g: &Grupo, id: u64) -> Result<Value, Error> {
    let (desde, hasta, moneda, estado, _) = registro(db, g, id)?;
    type Saldo = (String, String, String, bool, i64, i64, i64, i64, i64, i64);
    let saldos:Vec<Saldo>=db.exec("SELECT codigo,nombre,clase,efectivo,SUM(apertura),SUM(CASE WHEN movimiento>0 THEN movimiento ELSE 0 END),SUM(CASE WHEN movimiento<0 THEN -movimiento ELSE 0 END),SUM(cierre),SUM(CASE WHEN tipo='ajuste' THEN cierre ELSE 0 END),SUM(CASE WHEN tipo='conversion' THEN cierre ELSE 0 END) FROM co_consolidacion_detalles WHERE id_grupo=? AND id_cierre=? GROUP BY codigo,nombre,clase,efectivo ORDER BY codigo",(g.id,id))?;
    let mut activos = 0i64;
    let mut pasivos = 0i64;
    let mut patrimonio = 0i64;
    let mut resultado_acumulado = 0i64;
    let mut saldo_inicial_patrimonio = 0i64;
    let mut ingresos = 0i64;
    let mut gastos = 0i64;
    let mut efectivo_inicio = 0i64;
    let mut efectivo_fin = 0i64;
    let mut conversion_patrimonio = 0i64;
    let mut debe_total = 0i64;
    let mut haber_total = 0i64;
    let mut filas = Vec::new();
    for (codigo, nombre, clase, efectivo, apertura, debe, haber, cierre, eliminacion, conversion) in
        saldos
    {
        let movimiento = suma(debe, haber.checked_neg().ok_or(Error::Base)?)?;
        debe_total = suma(debe_total, debe)?;
        haber_total = suma(haber_total, haber)?;
        match clase.as_str() {
            "activo" => activos = suma(activos, cierre)?,
            "pasivo" => pasivos = suma(pasivos, -cierre)?,
            "patrimonio" => {
                patrimonio = suma(patrimonio, -cierre)?;
                saldo_inicial_patrimonio = suma(saldo_inicial_patrimonio, -apertura)?;
                conversion_patrimonio = suma(conversion_patrimonio, -conversion)?;
            }
            "ingreso" | "gasto" => {
                resultado_acumulado = suma(resultado_acumulado, -cierre)?;
                saldo_inicial_patrimonio = suma(saldo_inicial_patrimonio, -apertura)?;
                if clase == "ingreso" {
                    ingresos = suma(ingresos, -movimiento)?;
                } else {
                    gastos = suma(gastos, movimiento)?;
                }
            }
            _ => return Err(Error::Base),
        }
        if efectivo {
            efectivo_inicio = suma(efectivo_inicio, apertura)?;
            efectivo_fin = suma(efectivo_fin, cierre)?;
        }
        filas.push(json!({"codigo":codigo,"nombre":nombre,"clase":clase,"efectivo":efectivo,"apertura":apertura,"debe":debe,"haber":haber,"movimiento":movimiento,"variacion_conversion":cierre-apertura-movimiento,"cierre":cierre,"eliminacion":eliminacion,"conversion":conversion}));
    }
    let resultado = suma(ingresos, -gastos)?;
    let patrimonio_total = suma(patrimonio, resultado_acumulado)?;
    let diferencia = suma(activos, -suma(pasivos, patrimonio_total)?)?;
    let flujos:Vec<(String,i64,i64,u64)>=db.exec("SELECT COALESCE(flujo,'sin_clasificar'),SUM(CASE WHEN movimiento>0 THEN movimiento ELSE 0 END),SUM(CASE WHEN movimiento<0 THEN -movimiento ELSE 0 END),COUNT(*) FROM co_consolidacion_detalles WHERE id_grupo=? AND id_cierre=? AND efectivo AND movimiento<>0 GROUP BY flujo ORDER BY flujo",(g.id,id))?;
    let mut flujo_neto = 0i64;
    let mut sin_clasificar = 0u64;
    let mut flujo_filas = Vec::new();
    for (tipo, entradas, salidas, registros) in flujos {
        let neto = suma(entradas, -salidas)?;
        flujo_neto = suma(flujo_neto, neto)?;
        if !matches!(
            tipo.as_str(),
            "operacion" | "inversion" | "financiacion" | "traslado" | "apertura"
        ) {
            sin_clasificar += registros;
        }
        flujo_filas.push(json!({"tipo":tipo,"entradas":entradas,"salidas":salidas,"neto":neto,"registros":registros}));
    }
    let efecto_conversion = suma(suma(efectivo_fin, -efectivo_inicio)?, -flujo_neto)?;
    let participantes:Vec<(u64,String,u64,i64,i64,i64,i64,i64)>=db.exec("SELECT d.id_empresa,e.razon_social,d.participacion,SUM(CASE WHEN d.clase IN ('patrimonio','ingreso','gasto') THEN -d.apertura ELSE 0 END),SUM(CASE WHEN d.clase IN ('patrimonio','ingreso','gasto') THEN -d.cierre ELSE 0 END),SUM(CASE WHEN d.clase IN ('ingreso','gasto') THEN -d.movimiento ELSE 0 END),SUM(CASE WHEN d.clase='activo' THEN d.cierre ELSE 0 END),SUM(CASE WHEN d.clase='pasivo' THEN -d.cierre ELSE 0 END) FROM co_consolidacion_detalles d JOIN erp_empresas e ON e.id=d.id_empresa WHERE d.id_grupo=? AND d.id_cierre=? GROUP BY d.id_empresa,e.razon_social,d.participacion ORDER BY d.id_empresa",(g.id,id))?;
    let mut nci_inicio = 0i64;
    let mut nci_cierre = 0i64;
    let mut nci_resultado = 0i64;
    let mut miembros = Vec::new();
    for (empresa, nombre, participacion, apertura, cierre, resultado, activos, pasivos) in
        participantes
    {
        let minoritaria = 10_000u64.checked_sub(participacion).ok_or(Error::Base)?;
        let inicio = datos::convertir(apertura, minoritaria * 100)?;
        let final_ = datos::convertir(cierre, minoritaria * 100)?;
        let resultado_nci = datos::convertir(resultado, minoritaria * 100)?;
        nci_inicio = suma(nci_inicio, inicio)?;
        nci_cierre = suma(nci_cierre, final_)?;
        nci_resultado = suma(nci_resultado, resultado_nci)?;
        miembros.push(json!({"id_empresa":empresa,"nombre":nombre,"participacion":participacion,"activos":activos,"pasivos":pasivos,"patrimonio_apertura":apertura,"patrimonio_cierre":cierre,"resultado":resultado,"nci_apertura":inicio,"nci_cierre":final_,"nci_resultado":resultado_nci}));
    }
    let nci_otros = nci_cierre - nci_inicio - nci_resultado;
    let registros: u64 = db
        .exec_first(
            "SELECT COUNT(*) FROM co_consolidacion_detalles WHERE id_grupo=? AND id_cierre=?",
            (g.id, id),
        )?
        .unwrap_or(0);
    Ok(json!({
        "id":id,"desde":desde,"hasta":hasta,"moneda":moneda,"estado":estado,"registros":registros,"cuentas":filas,"entidades":miembros,
        "comprobacion":{"debe":debe_total,"haber":haber_total,"diferencia":debe_total-haber_total},
        "situacion":{"activos":activos,"pasivos":pasivos,"patrimonio_registrado":patrimonio,"resultado_acumulado":resultado_acumulado,"patrimonio":patrimonio_total,"pasivo_patrimonio":pasivos+patrimonio_total,"diferencia":diferencia,"participacion_no_controladora":nci_cierre,"patrimonio_controladora":patrimonio_total-nci_cierre},
        "resultados":{"ingresos":ingresos,"gastos":gastos,"resultado":resultado,"participacion_no_controladora":nci_resultado,"resultado_controladora":resultado-nci_resultado},
        "flujo":{"apertura":efectivo_inicio,"movimiento":flujo_neto,"conversion":efecto_conversion,"cierre":efectivo_fin,"sin_clasificar":sin_clasificar,"actividades":flujo_filas},
        "patrimonio":{"apertura":saldo_inicial_patrimonio,"resultado":resultado,"otros_movimientos":patrimonio_total-saldo_inicial_patrimonio-resultado,"conversion_acumulada":conversion_patrimonio,"cierre":patrimonio_total,"nci_apertura":nci_inicio,"nci_resultado":nci_resultado,"nci_otros":nci_otros,"nci_cierre":nci_cierre}
    }))
}

pub(super) fn csv(db: &mut Conexion, g: &Grupo, id: u64) -> Result<String, Error> {
    registro(db, g, id)?;
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let asiento = db.sql("CAST(id_asiento AS CHAR)", "CAST(id_asiento AS TEXT)");
    let linea = db.sql("CAST(id_linea AS CHAR)", "CAST(id_linea AS TEXT)");
    let partida = db.sql("CAST(id_partida AS CHAR)", "CAST(id_partida AS TEXT)");
    let tasas = ["tasa_apertura", "tasa_movimiento", "tasa_cierre"]
        .map(|c| format!("COALESCE(CAST({c} AS {}),'')", db.sql("CHAR", "TEXT")));
    let filas:Vec<(Option<u64>,String,String,String,String,Option<String>,Option<i64>,i64,i64,i64,String)>=db.exec(format!("SELECT id_empresa,CONCAT(COALESCE({asiento},''),'/',COALESCE({linea},''),'/',COALESCE({partida},'')),{fecha},codigo,tipo,flujo,saldo_usd,apertura,movimiento,cierre,CONCAT({},'/',{},'/',{}) FROM co_consolidacion_detalles WHERE id_grupo=? AND id_cierre=? ORDER BY id",tasas[0],tasas[1],tasas[2]),(g.id,id))?;
    let mut csv = String::from(
        "\u{feff}Empresa;Asiento/Partida local/Partida de ajuste;Fecha;Cuenta;Tipo;Flujo;Saldo USD;Apertura;Movimiento;Cierre;Tasa apertura/movimiento/cierre (millonésimas)\r\n",
    );
    use super::super::balance::{celda_csv, decimal};
    for (empresa, origen, fecha, codigo, tipo, flujo, usd, apertura, movimiento, cierre, tasas) in
        filas
    {
        let campos = [
            empresa.map_or_else(String::new, |id| id.to_string()),
            origen,
            fecha,
            codigo,
            tipo,
            flujo.unwrap_or_default(),
            usd.map_or_else(String::new, |v| decimal(v.into())),
            decimal(apertura.into()),
            decimal(movimiento.into()),
            decimal(cierre.into()),
            tasas,
        ];
        writeln!(
            csv,
            "{}\r",
            campos
                .iter()
                .map(|v| celda_csv(v))
                .collect::<Vec<_>>()
                .join(";")
        )
        .map_err(|_| Error::Base)?;
    }
    Ok(csv)
}
