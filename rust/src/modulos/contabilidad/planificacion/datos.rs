use std::collections::{BTreeMap, HashMap};

use mysql::{Params, Value as Sql};
use serde_json::{Value, json};

use crate::{
    modulos::{
        comercial::compra::numero,
        configuracion::{
            administracion::{Error, entero, opcional},
            importaciones::uuid_valido,
            persistencia::marca,
        },
        empresas::insertar_id,
    },
    persistencia::{Conexion, Consulta},
};

use super::super::balance::decimal;
use super::NO_ENCONTRADO;

#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub id: u64,
    pub anio: u16,
    pub centro: Option<u64>,
    pub nombre: String,
    pub estado: String,
    pub revision: u64,
    pub origen: Option<u64>,
    pub creador: String,
    pub aprobador: Option<String>,
    pub aprobado: Option<String>,
}

type FilaPlan = (
    u64,
    u16,
    Option<u64>,
    String,
    String,
    u64,
    Option<u64>,
    String,
    Option<String>,
    Option<String>,
);

impl From<FilaPlan> for Plan {
    fn from(
        (id, anio, centro, nombre, estado, revision, origen, creador, aprobador, aprobado): FilaPlan,
    ) -> Self {
        Self {
            id,
            anio,
            centro,
            nombre,
            estado,
            revision,
            origen,
            creador,
            aprobador,
            aprobado,
        }
    }
}

impl Plan {
    pub fn json(&self) -> Value {
        json!({"id":self.id,"anio":self.anio,"id_centro_costo":self.centro,"nombre":self.nombre,"estado":self.estado,
            "revision":self.revision,"id_revision_de":self.origen,"creado_por":self.creador,"aprobado_por":self.aprobador,"aprobado_at":self.aprobado})
    }
}

fn sql_plan(db: &Conexion) -> String {
    let texto = db.sql("CHAR", "TEXT");
    format!("SELECT p.id,p.anio,p.id_centro_costo,p.nombre,p.estado,p.revision,p.id_revision_de,
        u.name,v.name,CAST(p.aprobado_at AS {texto}) FROM co_presupuestos_financieros p
        JOIN users u ON u.id=p.creado_por LEFT JOIN users v ON v.id=p.aprobado_por WHERE p.id_empresa=?")
}

pub(super) fn plan(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
    bloquear: bool,
) -> Result<Plan, Error> {
    if bloquear {
        db.exec_first::<u64, _>(
            "SELECT id FROM co_presupuestos_financieros WHERE id_empresa=? AND id=? FOR UPDATE",
            (empresa, id),
        )?
        .ok_or(NO_ENCONTRADO)?;
    }
    let sql = sql_plan(db);
    db.exec_first::<FilaPlan, _>(format!("{sql} AND p.id=?"), (empresa, id))?
        .map(Plan::from)
        .ok_or(NO_ENCONTRADO)
}

pub(super) fn planes(db: &mut Conexion, empresa: u64, anio: u16) -> Result<Vec<Plan>, Error> {
    let sql = sql_plan(db);
    Ok(db
        .exec::<FilaPlan, _>(
            format!("{sql} AND p.anio=? ORDER BY p.id DESC"),
            (empresa, anio),
        )?
        .into_iter()
        .map(Plan::from)
        .collect())
}

pub(super) type Opcion = (u64, String);

pub(super) fn centros(db: &mut Conexion, empresa: u64) -> Result<Vec<Opcion>, Error> {
    Ok(db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_centros_costos WHERE id_empresa=? ORDER BY codigo,id", (empresa,))?)
}

pub(super) fn cuentas(db: &mut Conexion, empresa: u64) -> Result<Vec<Opcion>, Error> {
    Ok(db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND activo AND auxiliar AND clase IN ('ingreso','gasto') ORDER BY codigo,id", (empresa,))?)
}

fn entero_opcional(d: &Value, campo: &'static str) -> Result<Option<u64>, Error> {
    if d[campo].is_null() || d[campo].as_str().is_some_and(|s| s.trim().is_empty()) {
        return Ok(None);
    }
    entero(&d[campo])
        .filter(|n| *n > 0 && *n <= i64::MAX as u64)
        .map(Some)
        .ok_or(Error::Campo(campo, "Selecciona un registro válido."))
}

pub(super) fn id_filtro(
    q: &HashMap<String, String>,
    campo: &'static str,
) -> Result<Option<u64>, Error> {
    q.get(campo)
        .filter(|v| !v.trim().is_empty())
        .map(|v| {
            v.parse::<u64>()
                .ok()
                .filter(|id| *id > 0 && *id <= i64::MAX as u64)
                .ok_or(Error::Campo(campo, "Selecciona un registro válido."))
        })
        .transpose()
}

fn centro_valido(
    db: &mut Conexion,
    empresa: u64,
    centro: Option<u64>,
    activo: bool,
) -> Result<(), Error> {
    if let Some(centro) = centro {
        let condicion = if activo { " AND activo" } else { "" };
        if db
            .exec_first::<u64, _>(
                format!("SELECT id FROM co_centros_costos WHERE id_empresa=? AND id=?{condicion}"),
                (empresa, centro),
            )?
            .is_none()
        {
            return Err(Error::Campo(
                "id_centro_costo",
                "Selecciona un centro de costos de tu empresa.",
            ));
        }
    }
    Ok(())
}

pub(super) fn crear(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    d: &Value,
) -> Result<u64, Error> {
    let nombre = opcional(&d["nombre"], "nombre", 160)?.ok_or(Error::Campo(
        "nombre",
        "Ingresa el nombre del escenario presupuestario.",
    ))?;
    let anio = entero(&d["anio"])
        .filter(|n| (1901..=9998).contains(n))
        .ok_or(Error::Campo("anio", "Ingresa un año válido."))? as u16;
    let centro = entero_opcional(d, "id_centro_costo")?;
    let origen = entero_opcional(d, "id_revision_de")?;
    let clave = opcional(&d["clave_operacion"], "clave_operacion", 36)?
        .filter(|s| uuid_valido(s))
        .ok_or(Error::Campo(
            "clave_operacion",
            "Abre de nuevo el formulario.",
        ))?;
    db.escritura(|db| {
        db.exec_first::<u64,_>("SELECT id FROM erp_empresas WHERE id=? FOR UPDATE",(empresa,))?.ok_or(NO_ENCONTRADO)?;
        let anterior:Option<(u64,String,u16,Option<u64>,Option<u64>)> = db.exec_first("SELECT id,nombre,anio,id_centro_costo,id_revision_de FROM co_presupuestos_financieros WHERE id_empresa=? AND clave_operacion=?",(empresa,clave))?;
        if let Some((id,n,a,c,o)) = anterior {
            if n == nombre && a == anio && c == centro && o == origen { return Ok(id); }
            return Err(Error::Conflicto("Esta solicitud ya se utilizó con otros datos."));
        }
        centro_valido(db,empresa,centro,true)?;
        if let Some(id) = origen {
            let previo = plan(db,empresa,id,true)?;
            if previo.estado != "aprobado" || previo.anio != anio || previo.centro != centro {
                return Err(Error::Campo("id_revision_de","La revisión debe proceder de un presupuesto aprobado del mismo año y centro."));
            }
        }
        let m = marca(db);
        let id = insertar_id(db,&format!("INSERT INTO co_presupuestos_financieros(id_empresa,id_centro_costo,id_revision_de,anio,nombre,clave_operacion,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,{m},{m})"),(empresa,centro,origen,anio,nombre,clave,usuario))?;
        if let Some(origen) = origen {
            db.exec_drop("INSERT INTO co_presupuesto_financiero_lineas(id_empresa,id_presupuesto,id_cuenta,mes,monto) SELECT id_empresa,?,id_cuenta,mes,monto FROM co_presupuesto_financiero_lineas WHERE id_empresa=? AND id_presupuesto=?",(id,empresa,origen))?;
        }
        Ok(id)
    })
}

#[derive(Debug)]
pub(super) struct Linea {
    pub id: u64,
    pub codigo: String,
    pub nombre: String,
    pub clase: String,
    pub meses: [u64; 12],
}

impl Linea {
    pub fn total(&self) -> i128 {
        self.meses.iter().map(|v| i128::from(*v)).sum()
    }
    pub fn json(&self) -> Value {
        json!({"id_cuenta":self.id,"codigo":self.codigo,"cuenta":self.nombre,"clase":self.clase,"meses":self.meses.map(|v|decimal(i128::from(v))),"total":decimal(self.total())})
    }
}

pub(super) fn lineas(db: &mut Conexion, empresa: u64, id: u64) -> Result<Vec<Linea>, Error> {
    let filas:Vec<(u64,String,String,String,u16,u64)> = db.exec("SELECT c.id,c.codigo,c.nombre,c.clase,l.mes,l.monto FROM co_presupuesto_financiero_lineas l JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta WHERE l.id_empresa=? AND l.id_presupuesto=? ORDER BY c.codigo,c.id,l.mes",(empresa,id))?;
    let mut resultado: Vec<Linea> = Vec::new();
    for (id, codigo, nombre, clase, mes, monto) in filas {
        if !(1..=12).contains(&mes) || !matches!(clase.as_str(), "ingreso" | "gasto") {
            return Err(Error::Base);
        }
        if resultado.last().is_none_or(|l| l.id != id) {
            resultado.push(Linea {
                id,
                codigo,
                nombre,
                clase,
                meses: [0; 12],
            });
        }
        resultado.last_mut().unwrap().meses[usize::from(mes - 1)] = monto;
    }
    Ok(resultado)
}

fn revision(d: &Value) -> Result<u64, Error> {
    entero(&d["revision"]).ok_or(Error::Campo(
        "revision",
        "Actualiza la página antes de guardar.",
    ))
}

pub(super) fn guardar_cuenta(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let cuenta = entero_opcional(d, "id_cuenta")?.ok_or(Error::Campo(
        "id_cuenta",
        "Selecciona una cuenta de resultados.",
    ))?;
    let esperada = revision(d)?;
    let mut montos = [0; 12];
    for (indice, monto) in montos.iter_mut().enumerate() {
        let campo = format!("mes_{}", indice + 1);
        let dato = d.get(&campo).ok_or(Error::Campo(
            "meses",
            "Completa los doce valores mensuales.",
        ))?;
        *monto = if dato.as_str().is_some_and(|s| s.trim().is_empty()) {
            0
        } else {
            numero(Some(dato), 2)
                .filter(|n| *n <= 100_000_000_000_000)
                .ok_or(Error::Campo(
                    "meses",
                    "Ingresa importes positivos de hasta dos decimales.",
                ))?
        };
    }
    db.escritura(|db| {
        let p = plan(db,empresa,id,true)?;
        if p.estado != "borrador" { return Err(Error::Conflicto("El presupuesto aprobado es permanente. Crea una revisión para modificarlo.")); }
        let previas:Vec<(u16,u64)> = db.exec("SELECT mes,monto FROM co_presupuesto_financiero_lineas WHERE id_empresa=? AND id_presupuesto=? AND id_cuenta=? ORDER BY mes",(empresa,id,cuenta))?;
        if previas.len()==12 && previas.iter().enumerate().all(|(i,(mes,monto))| usize::from(*mes)==i+1 && *monto==montos[i]) { return Ok(()); }
        if p.revision != esperada { return Err(Error::Conflicto("El presupuesto cambió mientras lo editabas. Actualiza la página.")); }
        if db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar AND clase IN ('ingreso','gasto')",(empresa,cuenta))?.is_none() {
            return Err(Error::Campo("id_cuenta","Selecciona una cuenta auxiliar activa de ingresos o gastos de tu empresa."));
        }
        db.exec_drop("DELETE FROM co_presupuesto_financiero_lineas WHERE id_empresa=? AND id_presupuesto=? AND id_cuenta=?",(empresa,id,cuenta))?;
        for (i,monto) in montos.iter().enumerate() {
            db.exec_drop("INSERT INTO co_presupuesto_financiero_lineas(id_empresa,id_presupuesto,id_cuenta,mes,monto) VALUES (?,?,?,?,?)",(empresa,id,cuenta,i+1,*monto))?;
        }
        let marca=marca(db);
        db.exec_drop(&format!("UPDATE co_presupuestos_financieros SET revision=revision+1,updated_at={marca} WHERE id_empresa=? AND id=?"),(empresa,id))?;
        Ok(())
    })
}

pub(super) fn quitar_cuenta(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
    cuenta: u64,
    d: &Value,
) -> Result<(), Error> {
    let esperada = revision(d)?;
    db.escritura(|db| {
        let p=plan(db,empresa,id,true)?;
        if p.estado!="borrador" {return Err(Error::Conflicto("El presupuesto aprobado es permanente. Crea una revisión para modificarlo."));}
        if db.exec_first::<u64,_>("SELECT id FROM co_presupuesto_financiero_lineas WHERE id_empresa=? AND id_presupuesto=? AND id_cuenta=? LIMIT 1",(empresa,id,cuenta))?.is_none() {return Ok(());}
        if p.revision!=esperada {return Err(Error::Conflicto("El presupuesto cambió mientras lo editabas. Actualiza la página."));}
        db.exec_drop("DELETE FROM co_presupuesto_financiero_lineas WHERE id_empresa=? AND id_presupuesto=? AND id_cuenta=?",(empresa,id,cuenta))?;
        let m=marca(db);
        db.exec_drop(&format!("UPDATE co_presupuestos_financieros SET revision=revision+1,updated_at={m} WHERE id_empresa=? AND id=?"),(empresa,id))?;
        Ok(())
    })
}

pub(super) fn aprobar(
    db: &mut Conexion,
    empresa: u64,
    id: u64,
    usuario: u64,
    d: &Value,
) -> Result<(), Error> {
    let esperada = revision(d)?;
    db.escritura(|db| {
        let p=plan(db,empresa,id,true)?;
        if p.estado=="aprobado" {return Ok(());}
        if p.estado!="borrador" || p.revision!=esperada {return Err(Error::Conflicto("Actualiza la página antes de aprobar el presupuesto."));}
        let filas:u64=db.exec_first("SELECT COUNT(*) FROM co_presupuesto_financiero_lineas WHERE id_empresa=? AND id_presupuesto=?",(empresa,id))?.unwrap_or(0);
        if filas==0 {return Err(Error::Campo("presupuesto","Agrega al menos una cuenta antes de aprobar."));}
        let m=marca(db);
        db.exec_drop(&format!("UPDATE co_presupuestos_financieros SET estado='aprobado',aprobado_por=?,aprobado_at={m},updated_at={m},revision=revision+1 WHERE id_empresa=? AND id=?"),(usuario,empresa,id))?;
        Ok(())
    })
}

pub(super) struct Filtros {
    pub anio: u16,
    pub mes: u16,
    pub centro: Option<u64>,
    pub plan: Option<Plan>,
}

impl Filtros {
    pub fn leer(
        db: &mut Conexion,
        empresa: u64,
        q: &HashMap<String, String>,
        predeterminado: u16,
        actual: u16,
        hoy: &str,
    ) -> Result<Self, Error> {
        let elegido = id_filtro(q, "id_presupuesto")?
            .map(|id| plan(db, empresa, id, false))
            .transpose()?;
        let anio = q
            .get("anio")
            .filter(|v| !v.is_empty())
            .map(|v| v.parse::<u16>().ok())
            .unwrap_or(Some(elegido.as_ref().map_or(predeterminado, |p| p.anio)))
            .filter(|a| (1901..=9998).contains(a))
            .ok_or(Error::Campo("anio", "Selecciona un ejercicio válido."))?;
        let mes_predeterminado = if anio == actual {
            hoy.get(5..7).and_then(|v| v.parse().ok()).unwrap_or(12)
        } else {
            12
        };
        let mes = q
            .get("mes_hasta")
            .filter(|v| !v.is_empty())
            .map(|v| v.parse::<u16>().ok())
            .unwrap_or(Some(mes_predeterminado))
            .filter(|m| (1..=12).contains(m))
            .ok_or(Error::Campo("mes_hasta", "Selecciona un mes válido."))?;
        let centro = if q.contains_key("id_centro_costo") {
            id_filtro(q, "id_centro_costo")?
        } else {
            elegido.as_ref().and_then(|p| p.centro)
        };
        centro_valido(db, empresa, centro, false)?;
        if elegido
            .as_ref()
            .is_some_and(|p| p.anio != anio || p.centro != centro)
        {
            return Err(Error::Campo(
                "id_presupuesto",
                "El escenario debe corresponder al ejercicio y centro seleccionados.",
            ));
        }
        Ok(Self {
            anio,
            mes,
            centro,
            plan: elegido,
        })
    }

    pub fn consulta(&self) -> String {
        format!(
            "anio={}&mes_hasta={}&id_centro_costo={}&id_presupuesto={}",
            self.anio,
            self.mes,
            self.centro.map(|id| id.to_string()).unwrap_or_default(),
            self.plan
                .as_ref()
                .map(|p| p.id.to_string())
                .unwrap_or_default()
        )
    }

    pub fn hasta(&self) -> String {
        let dia = match self.mes {
            4 | 6 | 9 | 11 => 30,
            2 if self.anio % 4 == 0 && (self.anio % 100 != 0 || self.anio % 400 == 0) => 29,
            2 => 28,
            _ => 31,
        };
        format!("{}-{:02}-{dia:02}", self.anio, self.mes)
    }
}

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
pub(super) struct Importes {
    pub ingresos: i128,
    pub gastos: i128,
}

impl Importes {
    pub fn incluir(&mut self, clase: &str, monto: i128) {
        if clase == "ingreso" {
            self.ingresos += monto;
        } else {
            self.gastos += monto;
        }
    }
    pub fn resultado(self) -> i128 {
        self.ingresos - self.gastos
    }
    pub fn json(self) -> Value {
        json!({"ingresos":decimal(self.ingresos),"gastos":decimal(self.gastos),"resultado":decimal(self.resultado())})
    }
}

#[derive(Default, Copy, Clone, Debug)]
pub(super) struct Comparacion {
    pub real: Importes,
    pub anterior: Importes,
    pub presupuesto: Importes,
}

pub(super) struct ResultadoCuenta {
    pub id: u64,
    pub codigo: String,
    pub nombre: String,
    pub clase: String,
    pub real: i128,
    pub anterior: i128,
    pub presupuesto: Option<i128>,
    pub anual: Option<i128>,
}

impl ResultadoCuenta {
    fn nuevo(id: u64, codigo: String, nombre: String, clase: String) -> Self {
        Self {
            id,
            codigo,
            nombre,
            clase,
            real: 0,
            anterior: 0,
            presupuesto: None,
            anual: None,
        }
    }
    pub fn desviacion(&self) -> i128 {
        let diferencia = self.real - self.presupuesto.unwrap_or(0);
        if self.clase == "gasto" {
            -diferencia
        } else {
            diferencia
        }
    }
}

pub(super) struct Informe {
    pub meses: [Comparacion; 12],
    pub total: Comparacion,
    pub anual: Importes,
    pub cuentas: Vec<ResultadoCuenta>,
}

impl Informe {
    pub fn json(&self, f: &Filtros) -> Value {
        json!({"anio":f.anio,"mes_hasta":f.mes,"id_centro_costo":f.centro,"presupuesto":f.plan.as_ref().map(Plan::json),
            "totales":{"real":self.total.real.json(),"anterior":self.total.anterior.json(),"presupuesto":f.plan.as_ref().map(|_|self.total.presupuesto.json()),"presupuesto_anual":f.plan.as_ref().map(|_|self.anual.json())},
            "meses":self.meses[..usize::from(f.mes)].iter().enumerate().map(|(i,m)|json!({"mes":i+1,"real":m.real.json(),"anterior":m.anterior.json(),"presupuesto":f.plan.as_ref().map(|_|m.presupuesto.json())})).collect::<Vec<_>>(),
            "cuentas":self.cuentas.iter().map(|c|json!({"id_cuenta":c.id,"codigo":c.codigo,"cuenta":c.nombre,"clase":c.clase,"real":decimal(c.real),"anterior":decimal(c.anterior),"presupuesto":c.presupuesto.map(decimal),"presupuesto_anual":c.anual.map(decimal),"desviacion_favorable":f.plan.as_ref().map(|_|decimal(c.desviacion()))})).collect::<Vec<_>>()})
    }
}

fn limite(anio: u16, mes: u16) -> String {
    if mes == 12 {
        format!("{}-01-01", anio + 1)
    } else {
        format!("{anio}-{:02}-01", mes + 1)
    }
}

pub(super) fn informe(db: &mut Conexion, empresa: u64, f: &Filtros) -> Result<Informe, Error> {
    let mut meses = [Comparacion::default(); 12];
    let mut total = Comparacion::default();
    let mut anual = Importes::default();
    let mut cuentas: BTreeMap<u64, ResultadoCuenta> = BTreeMap::new();
    let texto = db.sql("CHAR", "TEXT");
    let entero = db.sql("UNSIGNED", "BIGINT");
    let previo = f.anio - 1;
    let mut parametros = vec![
        Sql::from(empresa),
        Sql::from(format!("{}-01-01", f.anio)),
        Sql::from(limite(f.anio, f.mes)),
        Sql::from(format!("{previo}-01-01")),
        Sql::from(limite(previo, f.mes)),
    ];
    let mut filtro = String::new();
    if let Some(centro) = f.centro {
        filtro.push_str(" AND l.id_centro_costo=?");
        parametros.push(Sql::from(centro));
    }
    type Real = (u64, String, String, String, u16, u16, String);
    let reales:Vec<Real>=db.exec(format!("SELECT c.id,c.codigo,c.nombre,c.clase,CAST(EXTRACT(YEAR FROM a.fecha) AS {entero}),CAST(EXTRACT(MONTH FROM a.fecha) AS {entero}),
        CAST(SUM(CASE WHEN c.clase='ingreso' THEN CAST(l.haber AS DECIMAL(30,0))-l.debe ELSE CAST(l.debe AS DECIMAL(30,0))-l.haber END) AS {texto})
        FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta
        WHERE l.id_empresa=? AND ((a.fecha>=CAST(? AS DATE) AND a.fecha<CAST(? AS DATE)) OR (a.fecha>=CAST(? AS DATE) AND a.fecha<CAST(? AS DATE))) AND c.clase IN ('ingreso','gasto'){filtro}
        GROUP BY c.id,c.codigo,c.nombre,c.clase,EXTRACT(YEAR FROM a.fecha),EXTRACT(MONTH FROM a.fecha)"),Params::Positional(parametros))?;
    for (id, codigo, nombre, clase, anio, mes, monto) in reales {
        let importe = monto.parse::<i128>().map_err(|_| Error::Base)?;
        let cuenta = cuentas
            .entry(id)
            .or_insert_with(|| ResultadoCuenta::nuevo(id, codigo, nombre, clase.clone()));
        let m = meses
            .get_mut(usize::from(mes.checked_sub(1).ok_or(Error::Base)?))
            .ok_or(Error::Base)?;
        if anio == f.anio {
            cuenta.real += importe;
            m.real.incluir(&clase, importe);
            total.real.incluir(&clase, importe);
        } else if anio == previo {
            cuenta.anterior += importe;
            m.anterior.incluir(&clase, importe);
            total.anterior.incluir(&clase, importe);
        } else {
            return Err(Error::Base);
        }
    }
    if let Some(plan) = &f.plan {
        for l in lineas(db, empresa, plan.id)? {
            let cuenta = cuentas.entry(l.id).or_insert_with(|| {
                ResultadoCuenta::nuevo(l.id, l.codigo.clone(), l.nombre.clone(), l.clase.clone())
            });
            cuenta.anual = Some(l.total());
            anual.incluir(&l.clase, l.total());
            let mut acumulado = 0;
            for (m, monto) in meses.iter_mut().zip(l.meses).take(usize::from(f.mes)) {
                let monto = i128::from(monto);
                acumulado += monto;
                m.presupuesto.incluir(&l.clase, monto);
                total.presupuesto.incluir(&l.clase, monto);
            }
            cuenta.presupuesto = Some(acumulado);
        }
    }
    let mut cuentas: Vec<_> = cuentas.into_values().collect();
    cuentas.sort_by(|a, b| a.codigo.cmp(&b.codigo).then(a.id.cmp(&b.id)));
    Ok(Informe {
        meses,
        total,
        anual,
        cuentas,
    })
}
