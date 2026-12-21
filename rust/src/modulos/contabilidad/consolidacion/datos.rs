use std::collections::HashMap;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    modulos::{
        comercial::compra::numero,
        configuracion::{
            administracion::{Error, bandera, entero, opcional},
            importaciones::uuid_valido,
            persistencia::marca,
        },
        empresas::insertar_id,
    },
    persistencia::{Conexion, Consulta},
};

pub(super) const TASA_UNIDAD: u64 = 1_000_000;
const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
const CLASES: &[&str] = &["activo", "pasivo", "patrimonio", "ingreso", "gasto"];

pub(super) struct Grupo {
    pub id: u64,
    pub matriz: u64,
    pub codigo: String,
    pub nombre: String,
    pub moneda: String,
}

pub(super) fn grupo(db: &mut Conexion, id: u64, bloquear: bool) -> Result<Grupo, Error> {
    let sql = format!(
        "SELECT id,id_matriz,codigo,nombre,moneda FROM co_consolidaciones WHERE id=? {}",
        if bloquear { "FOR UPDATE" } else { "" }
    );
    let (id, matriz, codigo, nombre, moneda) = db
        .exec_first::<(u64, u64, String, String, String), _>(sql, (id,))?
        .ok_or(NO_ENCONTRADO)?;
    Ok(Grupo {
        id,
        matriz,
        codigo,
        nombre,
        moneda,
    })
}

pub(super) fn id(d: &Value, campo: &'static str) -> Result<u64, Error> {
    entero(&d[campo])
        .filter(|i| *i > 0 && *i <= i64::MAX as u64)
        .ok_or(Error::Campo(campo, "Selecciona un registro válido."))
}
pub(super) fn requerido<'a>(
    d: &'a Value,
    campo: &'static str,
    max: usize,
) -> Result<&'a str, Error> {
    opcional(&d[campo], campo, max)?.ok_or(Error::Campo(campo, "Completa este campo."))
}
pub(super) fn fecha<'a>(d: &'a Value, campo: &'static str) -> Result<&'a str, Error> {
    let f = requerido(d, campo, 10)?;
    if !aitrol::fiscal::fecha_iso_valida(f) {
        return Err(Error::Campo(campo, "Introduce una fecha válida."));
    }
    Ok(f)
}
pub(super) fn clave(d: &Value) -> Result<&str, Error> {
    let clave = requerido(d, "clave_operacion", 36)?;
    if !uuid_valido(clave) {
        return Err(Error::Campo(
            "clave_operacion",
            "Abre de nuevo el formulario.",
        ));
    }
    Ok(clave)
}
pub(super) fn huella(d: &Value) -> String {
    format!("{:x}", Sha256::digest(d.to_string().as_bytes()))
}
pub(super) fn importe(d: &Value, campo: &'static str) -> Result<u64, Error> {
    numero(d.get(campo), 2)
        .filter(|i| *i <= 100_000_000_000_000)
        .ok_or(Error::Campo(
            campo,
            "Ingresa un valor válido de hasta dos decimales.",
        ))
}

pub(super) fn empresas(db: &mut Conexion) -> Result<Vec<(u64, String)>, Error> {
    Ok(db.exec("SELECT id,CONCAT(ruc,' · ',razon_social) FROM erp_empresas WHERE activo AND deleted_at IS NULL ORDER BY razon_social,id",())?)
}
fn empresa(db: &mut Conexion, id: u64) -> Result<(), Error> {
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM erp_empresas WHERE id=? AND activo AND deleted_at IS NULL",
            (id,),
        )?
        .is_none()
    {
        return Err(Error::Campo("id_empresa", "Selecciona una empresa activa."));
    }
    Ok(())
}

pub(super) fn crear(db: &mut Conexion, actor: u64, d: &Value) -> Result<u64, Error> {
    let matriz = id(d, "id_matriz")?;
    let codigo = requerido(d, "codigo", 40)?.to_uppercase();
    let nombre = requerido(d, "nombre", 160)?;
    let moneda = requerido(d, "moneda", 3)?.to_uppercase();
    let desde = fecha(d, "desde")?;
    if !matches!(
        moneda.as_str(),
        "USD" | "EUR" | "GBP" | "CAD" | "COP" | "PEN" | "MXN" | "BRL" | "CHF" | "JPY" | "CNY"
    ) {
        return Err(Error::Campo(
            "moneda",
            "Selecciona una moneda de presentación admitida.",
        ));
    }
    db.escritura(|db|{
        empresa(db,matriz)?;
        if let Some((id,ma,no,mo))=db.exec_first::<(u64,u64,String,String),_>("SELECT id,id_matriz,nombre,moneda FROM co_consolidaciones WHERE codigo=? FOR UPDATE",(&codigo,))?{
            let fecha=db.exec_first::<String,_>(format!("SELECT {} FROM co_consolidacion_entidades WHERE id_grupo=? AND id_empresa=?",db.sql("CAST(desde AS CHAR)","CAST(desde AS TEXT)")),(id,matriz))?;
            if ma==matriz&&no==nombre&&mo==moneda&&fecha.as_deref()==Some(desde){return Ok(id);}
            return Err(Error::Conflicto("Ya existe un grupo con ese código."));
        }
        let m=marca(db);
        let id=insertar_id(db,&format!("INSERT INTO co_consolidaciones(id_matriz,codigo,nombre,moneda,creado_por,created_at,updated_at) VALUES(?,?,?,?,?,{m},{m})"),(matriz,&codigo,nombre,&moneda,actor))?;
        db.exec_drop(&format!("INSERT INTO co_consolidacion_entidades(id_grupo,id_empresa,participacion,desde,creado_por,created_at,updated_at) VALUES(?,?,10000,?,?,{m},{m})"),(id,matriz,desde,actor))?;
        let g=grupo(db,id,false)?;
        db.exec_drop(&format!("INSERT INTO co_consolidacion_cuentas(id_grupo,codigo,nombre,clase,efectivo,created_at,updated_at) SELECT ?,codigo,nombre,clase,efectivo,{m},{m} FROM co_cuentas WHERE id_empresa=? AND auxiliar"),(id,matriz))?;
        db.exec_drop(&format!("INSERT INTO co_consolidacion_cuentas(id_grupo,codigo,nombre,clase,efectivo,conversion,created_at,updated_at) VALUES(?,'CONSOL-CTA','Diferencias de conversión','patrimonio',FALSE,TRUE,{m},{m})"),(id,))?;
        mapear_codigos(db,&g,actor,matriz)?;
        Ok(id)
    })
}

pub(super) fn entidad(db: &mut Conexion, g: &Grupo, actor: u64, d: &Value) -> Result<u64, Error> {
    let empresa_id = id(d, "id_empresa")?;
    empresa(db, empresa_id)?;
    let participacion = numero(d.get("participacion"), 2)
        .filter(|p| *p > 0 && *p <= 10_000)
        .ok_or(Error::Campo(
            "participacion",
            "Indica el porcentaje de participación entre 0,01 y 100.",
        ))?;
    if empresa_id == g.matriz && participacion != 10_000 {
        return Err(Error::Campo(
            "participacion",
            "La matriz debe tener participación del 100 %.",
        ));
    }
    let desde = fecha(d, "desde")?;
    let hasta = opcional(&d["hasta"], "hasta", 10)?;
    if hasta.is_some_and(|h| !aitrol::fiscal::fecha_iso_valida(h) || h < desde) {
        return Err(Error::Campo(
            "hasta",
            "La fecha final debe ser igual o posterior al inicio.",
        ));
    }
    let fecha_text = db.sql("CAST(desde AS CHAR)", "CAST(desde AS TEXT)");
    let hasta_text = db.sql("CAST(hasta AS CHAR)", "CAST(hasta AS TEXT)");
    if let Some((actual,p,f,h))=db.exec_first::<(u64,u64,String,Option<String>),_>(format!("SELECT id,participacion,{fecha_text},{hasta_text} FROM co_consolidacion_entidades WHERE id_grupo=? AND id_empresa=?"),(g.id,empresa_id))?{
        if p==participacion&&f==desde&&h.as_deref()==hasta{return Ok(actual);}
        return Err(Error::Conflicto("La entidad ya pertenece al perímetro. Crea un grupo nuevo para un perímetro diferente."));
    }
    let m = marca(db);
    let registro = insertar_id(
        db,
        &format!(
            "INSERT INTO co_consolidacion_entidades(id_grupo,id_empresa,participacion,desde,hasta,creado_por,created_at,updated_at) VALUES(?,?,?,?,?,?,{m},{m})"
        ),
        (g.id, empresa_id, participacion, desde, hasta, actor),
    )?;
    mapear_codigos(db, g, actor, empresa_id)?;
    Ok(registro)
}

pub(super) fn cuenta(db: &mut Conexion, g: &Grupo, d: &Value) -> Result<u64, Error> {
    let codigo = requerido(d, "codigo", 40)?.to_uppercase();
    let nombre = requerido(d, "nombre", 160)?;
    let clase = requerido(d, "clase", 15)?;
    let efectivo = bandera(&d["efectivo"]).unwrap_or(false);
    if !CLASES.contains(&clase) || (efectivo && clase != "activo") {
        return Err(Error::Campo(
            "clase",
            "Selecciona una clasificación y naturaleza válidas.",
        ));
    }
    if let Some((id,no,cl,ef))=db.exec_first::<(u64,String,String,bool),_>("SELECT id,nombre,clase,efectivo FROM co_consolidacion_cuentas WHERE id_grupo=? AND codigo=?",(g.id,&codigo))?{
        if no==nombre&&cl==clase&&ef==efectivo{return Ok(id);}
        return Err(Error::Conflicto("Ya existe una cuenta consolidada con ese código."));
    }
    let m = marca(db);
    Ok(insertar_id(
        db,
        &format!(
            "INSERT INTO co_consolidacion_cuentas(id_grupo,codigo,nombre,clase,efectivo,created_at,updated_at) VALUES(?,?,?,?,?,{m},{m})"
        ),
        (g.id, &codigo, nombre, clase, efectivo),
    )?)
}

pub(super) fn relacion(db: &mut Conexion, g: &Grupo, empresa: u64) -> Result<(), Error> {
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM co_consolidacion_entidades WHERE id_grupo=? AND id_empresa=?",
            (g.id, empresa),
        )?
        .is_none()
    {
        return Err(Error::Campo(
            "id_empresa",
            "La empresa no pertenece al grupo.",
        ));
    }
    Ok(())
}
pub(super) fn mapear_codigos(
    db: &mut Conexion,
    g: &Grupo,
    actor: u64,
    empresa: u64,
) -> Result<u64, Error> {
    relacion(db, g, empresa)?;
    let m = marca(db);
    db.exec_drop(&format!("INSERT INTO co_consolidacion_mapeos(id_grupo,id_empresa,id_cuenta,id_consolidada,creado_por,created_at,updated_at) SELECT ?,c.id_empresa,c.id,v.id,?,{m},{m} FROM co_cuentas c JOIN co_consolidacion_cuentas v ON v.id_grupo=? AND v.codigo=c.codigo AND v.clase=c.clase AND v.efectivo=c.efectivo AND NOT v.conversion LEFT JOIN co_consolidacion_mapeos m ON m.id_grupo=v.id_grupo AND m.id_empresa=c.id_empresa AND m.id_cuenta=c.id WHERE c.id_empresa=? AND c.auxiliar AND m.id IS NULL"),(g.id,actor,g.id,empresa))?;
    Ok(empresa)
}
pub(super) fn mapear(db: &mut Conexion, g: &Grupo, actor: u64, d: &Value) -> Result<u64, Error> {
    let empresa = id(d, "id_empresa")?;
    let cuenta = id(d, "id_cuenta")?;
    let consolidada = id(d, "id_consolidada")?;
    relacion(db, g, empresa)?;
    if db.exec_first::<u64,_>("SELECT c.id FROM co_cuentas c JOIN co_consolidacion_cuentas v ON v.id_grupo=? AND v.id=? AND v.clase=c.clase AND v.efectivo=c.efectivo AND NOT v.conversion WHERE c.id_empresa=? AND c.id=? AND c.auxiliar",(g.id,consolidada,empresa,cuenta))?.is_none(){return Err(Error::Campo("id_consolidada","La naturaleza y clasificación deben coincidir con la cuenta local."));}
    let m = marca(db);
    if let Some((registro,anterior))=db.exec_first::<(u64,u64),_>("SELECT id,id_consolidada FROM co_consolidacion_mapeos WHERE id_grupo=? AND id_empresa=? AND id_cuenta=?",(g.id,empresa,cuenta))?{
        if anterior!=consolidada{
            let usado:Option<u64>=db.exec_first("SELECT x.id FROM co_consolidacion_conciliaciones x JOIN co_lineas l ON (l.id=x.id_linea_debe OR l.id=x.id_linea_haber) WHERE x.id_grupo=? AND l.id_empresa=? AND l.id_cuenta=? LIMIT 1",(g.id,empresa,cuenta))?;
            if usado.is_some(){return Err(Error::Conflicto("La cuenta tiene conciliaciones intercompañía. Conserva el mapeo histórico."));}
            db.exec_drop(&format!("UPDATE co_consolidacion_mapeos SET id_consolidada=?,creado_por=?,updated_at={m} WHERE id_grupo=? AND id=?"),(consolidada,actor,g.id,registro))?;
        }
        return Ok(registro);
    }
    Ok(insertar_id(
        db,
        &format!(
            "INSERT INTO co_consolidacion_mapeos(id_grupo,id_empresa,id_cuenta,id_consolidada,creado_por,created_at,updated_at) VALUES(?,?,?,?,?,{m},{m})"
        ),
        (g.id, empresa, cuenta, consolidada, actor),
    )?)
}

pub(super) fn guardar_tasa(
    db: &mut Conexion,
    g: &Grupo,
    actor: u64,
    d: &Value,
) -> Result<u64, Error> {
    if g.moneda == "USD" {
        return Err(Error::Conflicto(
            "La moneda de presentación USD utiliza la tasa 1.",
        ));
    }
    let fecha = fecha(d, "fecha")?;
    let tasa = numero(d.get("tasa"), 6)
        .filter(|t| *t > 0 && *t <= 1_000_000_000_000)
        .ok_or(Error::Campo(
            "tasa",
            "Indica unidades de la moneda de presentación por USD, con hasta seis decimales.",
        ))?;
    let fuente = requerido(d, "fuente", 160)?;
    if let Some((id, anterior)) = db.exec_first::<(u64, u64), _>(
        "SELECT id,tasa FROM co_consolidacion_tasas WHERE id_grupo=? AND fecha=?",
        (g.id, fecha),
    )? {
        if tasa == anterior {
            return Ok(id);
        }
        return Err(Error::Conflicto(
            "Ya existe una tasa histórica para esa fecha.",
        ));
    }
    let m = marca(db);
    Ok(insertar_id(
        db,
        &format!(
            "INSERT INTO co_consolidacion_tasas(id_grupo,fecha,tasa,fuente,creado_por,created_at,updated_at) VALUES(?,?,?,?,?,{m},{m})"
        ),
        (g.id, fecha, tasa, fuente, actor),
    )?)
}
pub(super) fn tasa(db: &mut Conexion, g: &Grupo, fecha: &str) -> Result<u64, Error> {
    if g.moneda == "USD" {
        return Ok(TASA_UNIDAD);
    }
    db.exec_first::<u64, _>(
        "SELECT tasa FROM co_consolidacion_tasas WHERE id_grupo=? AND fecha=?",
        (g.id, fecha),
    )?
    .ok_or_else(|| {
        Error::CampoDetallado(
            "tasa".into(),
            format!("Falta la tasa {} por USD del {fecha}.", g.moneda),
        )
    })
}
pub(super) fn convertir(importe: i64, tasa: u64) -> Result<i64, Error> {
    let producto = i128::from(importe) * i128::from(tasa);
    let redondeado = (producto.abs() + i128::from(TASA_UNIDAD / 2)) / i128::from(TASA_UNIDAD)
        * producto.signum();
    i64::try_from(redondeado)
        .map_err(|_| Error::Conflicto("La conversión excede el importe admitido."))
}

pub(super) fn detalle(db: &mut Conexion, g: &Grupo) -> Result<Value, Error> {
    let fecha = db.sql("CAST(e.desde AS CHAR)", "CAST(e.desde AS TEXT)");
    let hasta = db.sql("CAST(e.hasta AS CHAR)", "CAST(e.hasta AS TEXT)");
    let entidades:Vec<(u64,String,u64,String,Option<String>,u64)>=db.exec(format!("SELECT e.id_empresa,c.razon_social,e.participacion,{fecha},{hasta},(SELECT COUNT(*) FROM co_cuentas l WHERE l.id_empresa=e.id_empresa AND l.auxiliar AND NOT EXISTS(SELECT 1 FROM co_consolidacion_mapeos m WHERE m.id_grupo=e.id_grupo AND m.id_empresa=e.id_empresa AND m.id_cuenta=l.id)) FROM co_consolidacion_entidades e JOIN erp_empresas c ON c.id=e.id_empresa WHERE e.id_grupo=? ORDER BY e.id"),(g.id,))?;
    let cuentas:Vec<(u64,String,String,String,bool,bool)>=db.exec("SELECT id,codigo,nombre,clase,efectivo,conversion FROM co_consolidacion_cuentas WHERE id_grupo=? ORDER BY codigo",(g.id,))?;
    let fechas = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let tasas:Vec<(String,u64,String)>=db.exec(format!("SELECT {fechas},tasa,fuente FROM co_consolidacion_tasas WHERE id_grupo=? ORDER BY fecha DESC LIMIT 100"),(g.id,))?;
    let ajustes:Vec<(u64,String,String,String,u64,Option<u64>)>=db.exec(format!("SELECT id,{fechas},concepto,tipo,total,id_reversa_de FROM co_consolidacion_ajustes WHERE id_grupo=? ORDER BY fecha DESC,id DESC LIMIT 100"),(g.id,))?;
    let desde = db.sql("CAST(desde AS CHAR)", "CAST(desde AS TEXT)");
    let hasta = db.sql("CAST(hasta AS CHAR)", "CAST(hasta AS TEXT)");
    let cierres:Vec<(u64,String,String,String,String)>=db.exec(format!("SELECT id,{desde},{hasta},moneda,estado FROM co_consolidacion_cierres WHERE id_grupo=? ORDER BY id DESC LIMIT 100"),(g.id,))?;
    let (hoy, _) = crate::modulos::panel::infraestructura::fecha(db)?;
    Ok(
        json!({"id":g.id,"codigo":g.codigo,"nombre":g.nombre,"moneda":g.moneda,"matriz":g.matriz,"hoy":hoy,"empresas":empresas(db)?,"entidades":entidades,"cuentas":cuentas,"tasas":tasas,"ajustes":ajustes,"cierres":cierres}),
    )
}

pub(super) fn opciones(
    db: &mut Conexion,
    g: &Grupo,
    catalogo: &str,
    patron: &str,
    salto: u64,
    q: &HashMap<String, String>,
) -> Result<Vec<(u64, String)>, Error> {
    let empresa = q.get("id_empresa").and_then(|x| x.parse::<u64>().ok());
    match catalogo{
        "cuentas"=>Ok(db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_consolidacion_cuentas WHERE id_grupo=? AND NOT conversion AND LOWER(CONCAT(codigo,' ',nombre)) LIKE ? ESCAPE '!' ORDER BY codigo LIMIT 21 OFFSET ?",(g.id,patron,salto))?),
        "locales"=>{
            let empresa=empresa.ok_or(Error::Campo("id_empresa","Selecciona una entidad."))?;
            relacion(db,g,empresa)?;
            Ok(db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND auxiliar AND LOWER(CONCAT(codigo,' ',nombre)) LIKE ? ESCAPE '!' ORDER BY codigo LIMIT 21 OFFSET ?",(empresa,patron,salto))?)
        }
        "partidas-debe"|"partidas-haber"=>{
            let no=db.sql("CAST(a.numero AS CHAR)","CAST(a.numero AS TEXT)");
            let f=db.sql("CAST(a.fecha AS CHAR)","CAST(a.fecha AS TEXT)");
            let de=db.sql("CAST(l.debe AS CHAR)","CAST(l.debe AS TEXT)");
            let ha=db.sql("CAST(l.haber AS CHAR)","CAST(l.haber AS TEXT)");
            let filtro=if catalogo=="partidas-debe"{"l.debe>0 AND l.haber=0"}else{"l.haber>0 AND l.debe=0"};
            let rotulo=format!("CONCAT(e.razon_social,' · ',{no},' · ',{f},' · ',c.codigo,' · ',a.concepto,' · Debe/Haber (centavos): ',{de},' / ',{ha})");
            Ok(db.exec(format!("SELECT l.id,{rotulo} FROM co_lineas l JOIN co_consolidacion_mapeos m ON m.id_grupo=? AND m.id_empresa=l.id_empresa AND m.id_cuenta=l.id_cuenta JOIN erp_empresas e ON e.id=l.id_empresa JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta WHERE {filtro} AND a.id_reversa_de IS NULL AND LOWER({rotulo}) LIKE ? ESCAPE '!' ORDER BY a.fecha DESC,l.id DESC LIMIT 21 OFFSET ?"),(g.id,patron,salto))?)
        }
        _=>Err(NO_ENCONTRADO),
    }
}

#[derive(Clone)]
pub(super) struct Partida {
    pub cuenta: u64,
    pub empresa: Option<u64>,
    pub debe: u64,
    pub haber: u64,
}

fn cuenta_ajuste(db: &mut Conexion, g: &Grupo, id: u64) -> Result<(String, bool), Error> {
    db.exec_first("SELECT clase,efectivo FROM co_consolidacion_cuentas WHERE id_grupo=? AND id=? AND NOT conversion",(g.id,id))?.ok_or(Error::Campo("id_cuenta","Selecciona una cuenta consolidada válida."))
}

fn existente(
    db: &mut Conexion,
    g: &Grupo,
    clave: &str,
    huella: &str,
) -> Result<Option<u64>, Error> {
    let anterior = db.exec_first::<(u64, String), _>(
        "SELECT id,huella FROM co_consolidacion_ajustes WHERE id_grupo=? AND clave_operacion=?",
        (g.id, clave),
    )?;
    match anterior {
        Some((id, h)) if h == huella => Ok(Some(id)),
        Some(_) => Err(Error::Conflicto(
            "Esta referencia ya corresponde a otra operación.",
        )),
        None => Ok(None),
    }
}

fn guardar_ajuste(
    db: &mut Conexion,
    g: &Grupo,
    actor: u64,
    d: &Value,
    tipo: &str,
    concepto: &str,
    flujo: Option<&str>,
    reversa: Option<u64>,
    partidas: &[Partida],
) -> Result<u64, Error> {
    let fecha = fecha(d, "fecha")?;
    let clave = clave(d)?;
    let huella = huella(d);
    let mut debe = 0u64;
    let mut haber = 0u64;
    if !(2..=100).contains(&partidas.len()) {
        return Err(Error::Campo(
            "partidas",
            "Registra entre dos y cien partidas.",
        ));
    }
    for p in partidas {
        if (p.debe == 0) == (p.haber == 0) {
            return Err(Error::Campo(
                "partidas",
                "Cada partida debe tener un único importe positivo.",
            ));
        }
        let (_, efectivo) = cuenta_ajuste(db, g, p.cuenta)?;
        if efectivo && flujo.is_none() {
            return Err(Error::Campo(
                "flujo",
                "Selecciona el tipo de flujo de las partidas de efectivo.",
            ));
        }
        let empresa = p.empresa.unwrap_or(g.matriz);
        if db.exec_first::<u64,_>("SELECT id FROM co_consolidacion_entidades WHERE id_grupo=? AND id_empresa=? AND desde<=? AND (hasta IS NULL OR hasta>=?)",(g.id,empresa,fecha,fecha))?.is_none(){
            return Err(Error::Campo("fecha","La entidad atribuida debe pertenecer al perímetro en la fecha del ajuste."));
        }
        debe = debe.checked_add(p.debe).ok_or(Error::Base)?;
        haber = haber.checked_add(p.haber).ok_or(Error::Base)?;
    }
    if debe != haber || debe == 0 || debe > i64::MAX as u64 {
        return Err(Error::Campo(
            "partidas",
            "La suma de debe y haber debe coincidir.",
        ));
    }
    let m = marca(db);
    let id = insertar_id(
        db,
        &format!(
            "INSERT INTO co_consolidacion_ajustes(id_grupo,fecha,concepto,tipo,flujo,total,id_reversa_de,clave_operacion,huella,creado_por,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,{m},{m})"
        ),
        (
            g.id, fecha, concepto, tipo, flujo, debe, reversa, clave, huella, actor,
        ),
    )?;
    for p in partidas {
        db.exec_drop("INSERT INTO co_consolidacion_partidas(id_grupo,id_ajuste,id_cuenta,id_empresa,debe,haber) VALUES(?,?,?,?,?,?)",(g.id,id,p.cuenta,p.empresa,p.debe,p.haber))?;
    }
    Ok(id)
}

fn partidas_manual(d: &Value) -> Result<Vec<Partida>, Error> {
    if let Some(partidas) = d["partidas"].as_array() {
        return partidas
            .iter()
            .map(|p| {
                Ok(Partida {
                    cuenta: id(p, "id_cuenta")?,
                    empresa: entero(&p["id_empresa"]).filter(|i| *i > 0),
                    debe: importe(p, "debe")?,
                    haber: importe(p, "haber")?,
                })
            })
            .collect();
    }
    let cuentas = d["cuenta"]
        .as_array()
        .ok_or(Error::Campo("partidas", "Agrega las partidas del ajuste."))?;
    let empresas = d["empresa"].as_array().ok_or(Error::Campo(
        "partidas",
        "Revisa las entidades de las partidas.",
    ))?;
    let debe = d["debe"]
        .as_array()
        .ok_or(Error::Campo("partidas", "Revisa el debe."))?;
    let haber = d["haber"]
        .as_array()
        .ok_or(Error::Campo("partidas", "Revisa el haber."))?;
    if !(cuentas.len() == empresas.len()
        && cuentas.len() == debe.len()
        && cuentas.len() == haber.len())
    {
        return Err(Error::Campo("partidas", "Las partidas están incompletas."));
    }
    let mut partidas = Vec::new();
    for (((c, e), d), h) in cuentas.iter().zip(empresas).zip(debe).zip(haber) {
        let debe = numero(Some(d), 2)
            .filter(|n| *n <= 100_000_000_000_000)
            .ok_or(Error::Campo("debe", "Revisa el debe."))?;
        let haber = numero(Some(h), 2)
            .filter(|n| *n <= 100_000_000_000_000)
            .ok_or(Error::Campo("haber", "Revisa el haber."))?;
        let empresa = entero(e).filter(|i| *i > 0);
        let cuenta = entero(c).filter(|i| *i > 0);
        if cuenta.is_none() && debe == 0 && haber == 0 && empresa.is_none() {
            continue;
        }
        partidas.push(Partida {
            cuenta: cuenta.ok_or(Error::Campo(
                "partidas",
                "Selecciona la cuenta de todas las partidas con información.",
            ))?,
            empresa,
            debe,
            haber,
        });
    }
    Ok(partidas)
}

pub(super) fn ajuste(db: &mut Conexion, g: &Grupo, actor: u64, d: &Value) -> Result<u64, Error> {
    if let Some(id) = existente(db, g, clave(d)?, &huella(d))? {
        return Ok(id);
    }
    let tipo = requerido(d, "tipo", 30)?;
    if !matches!(
        tipo,
        "eliminacion" | "inversion" | "utilidad_no_realizada" | "reclasificacion" | "adquisicion"
    ) {
        return Err(Error::Campo(
            "tipo",
            "Selecciona el tipo de ajuste de consolidación.",
        ));
    }
    let concepto = requerido(d, "concepto", 250)?;
    let flujo = opcional(&d["flujo"], "flujo", 20)?;
    if flujo.is_some_and(|f| {
        !matches!(
            f,
            "operacion" | "inversion" | "financiacion" | "apertura" | "traslado"
        )
    }) {
        return Err(Error::Campo("flujo", "Selecciona un flujo válido."));
    }
    guardar_ajuste(
        db,
        g,
        actor,
        d,
        tipo,
        concepto,
        flujo,
        None,
        &partidas_manual(d)?,
    )
}

struct Origen {
    empresa: u64,
    cuenta: u64,
    clase: String,
    efectivo: bool,
    fecha: String,
    debe: u64,
    haber: u64,
}

fn origen(db: &mut Conexion, g: &Grupo, linea: u64, fecha: &str) -> Result<Origen, Error> {
    let f = db.sql("CAST(a.fecha AS CHAR)", "CAST(a.fecha AS TEXT)");
    let (empresa,cuenta,clase,efectivo,fecha_origen,debe,haber)=db.exec_first::<(u64,u64,String,bool,String,u64,u64),_>(format!("SELECT l.id_empresa,v.id,v.clase,v.efectivo,{f},l.debe,l.haber FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento JOIN co_consolidacion_mapeos m ON m.id_grupo=? AND m.id_empresa=l.id_empresa AND m.id_cuenta=l.id_cuenta JOIN co_consolidacion_cuentas v ON v.id_grupo=m.id_grupo AND v.id=m.id_consolidada JOIN co_consolidacion_entidades e ON e.id_grupo=m.id_grupo AND e.id_empresa=m.id_empresa WHERE l.id=? AND a.fecha<=? AND e.desde<=? AND (e.hasta IS NULL OR e.hasta>=?) AND a.id_reversa_de IS NULL AND NOT EXISTS(SELECT 1 FROM co_asientos r WHERE r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id AND r.fecha<=?)"),(g.id,linea,fecha,fecha,fecha,fecha))?.ok_or(Error::Campo("linea","La partida debe estar vigente, mapeada y pertenecer a una entidad del grupo."))?;
    Ok(Origen {
        empresa,
        cuenta,
        clase,
        efectivo,
        fecha: fecha_origen,
        debe,
        haber,
    })
}

fn disponible(
    db: &mut Conexion,
    g: &Grupo,
    linea: u64,
    fecha: &str,
    total: u64,
) -> Result<u64, Error> {
    let f = db.sql("CAST(MAX(a.fecha) AS CHAR)", "CAST(MAX(a.fecha) AS TEXT)");
    let anterior:String=db.exec_first(format!("SELECT COALESCE({f},'') FROM co_consolidacion_conciliaciones c JOIN co_consolidacion_ajustes a ON a.id_grupo=c.id_grupo AND (a.id=c.id_ajuste OR a.id_reversa_de=c.id_ajuste) WHERE c.id_grupo=? AND (c.id_linea_debe=? OR c.id_linea_haber=?)"),(g.id,linea,linea))?.unwrap_or_default();
    if anterior.as_str() > fecha {
        return Err(Error::Campo(
            "fecha",
            "La fecha debe ser posterior o igual al último evento de conciliación de esa partida.",
        ));
    }
    let usado:u64=db.exec_first("SELECT COALESCE(SUM(c.importe_usd),0) FROM co_consolidacion_conciliaciones c WHERE c.id_grupo=? AND (c.id_linea_debe=? OR c.id_linea_haber=?) AND NOT EXISTS(SELECT 1 FROM co_consolidacion_ajustes r WHERE r.id_grupo=c.id_grupo AND r.id_reversa_de=c.id_ajuste)",(g.id,linea,linea))?.unwrap_or(0);
    total.checked_sub(usado).ok_or(Error::Base)
}

pub(super) fn conciliar(db: &mut Conexion, g: &Grupo, actor: u64, d: &Value) -> Result<u64, Error> {
    if let Some(id) = existente(db, g, clave(d)?, &huella(d))? {
        return Ok(id);
    }
    let fecha = fecha(d, "fecha")?;
    let linea_debe = id(d, "id_linea_debe")?;
    let linea_haber = id(d, "id_linea_haber")?;
    let importe = importe(d, "importe_usd")?;
    let de = origen(db, g, linea_debe, fecha)?;
    let ha = origen(db, g, linea_haber, fecha)?;
    if de.empresa == ha.empresa || de.debe == 0 || de.haber != 0 || ha.haber == 0 || ha.debe != 0 {
        return Err(Error::Campo(
            "id_linea_haber",
            "Selecciona partidas opuestas de dos entidades distintas.",
        ));
    }
    let balance = de.clase == "activo" && ha.clase == "pasivo" && !de.efectivo && !ha.efectivo;
    let transferencia = de.efectivo && ha.efectivo;
    let resultado = de.clase == "gasto" && ha.clase == "ingreso";
    if !(balance || transferencia || resultado) {
        return Err(Error::Campo(
            "id_linea_haber",
            "Selecciona saldos recíprocos, transferencias internas o ingresos y gastos correlativos.",
        ));
    }
    if importe == 0
        || importe > disponible(db, g, linea_debe, fecha, de.debe)?
        || importe > disponible(db, g, linea_haber, fecha, ha.haber)?
    {
        return Err(Error::Campo(
            "importe_usd",
            "El importe supera el saldo disponible de alguna partida.",
        ));
    }
    let cambio = if resultado || transferencia {
        let tasa_de = tasa(db, g, &de.fecha)?;
        if tasa_de != tasa(db, g, &ha.fecha)? {
            return Err(Error::Conflicto(
                "Las partidas tienen tasas históricas diferentes. Registra una eliminación manual con la diferencia de conversión sustentada.",
            ));
        }
        tasa_de
    } else {
        tasa(db, g, fecha)?
    };
    let valor = convertir(i64::try_from(importe).map_err(|_| Error::Base)?, cambio)? as u64;
    if valor == 0 {
        return Err(Error::Campo(
            "importe_usd",
            "El importe convertido debe ser positivo.",
        ));
    }
    let concepto = requerido(d, "concepto", 250)?;
    let registro = guardar_ajuste(
        db,
        g,
        actor,
        d,
        "intercompania",
        concepto,
        transferencia.then_some("traslado"),
        None,
        &[
            Partida {
                cuenta: de.cuenta,
                empresa: Some(de.empresa),
                debe: 0,
                haber: valor,
            },
            Partida {
                cuenta: ha.cuenta,
                empresa: Some(ha.empresa),
                debe: valor,
                haber: 0,
            },
        ],
    )?;
    db.exec_drop("INSERT INTO co_consolidacion_conciliaciones(id_grupo,id_ajuste,id_empresa_debe,id_empresa_haber,id_linea_debe,id_linea_haber,importe_usd) VALUES(?,?,?,?,?,?,?)",(g.id,registro,de.empresa,ha.empresa,linea_debe,linea_haber,importe))?;
    Ok(registro)
}

pub(super) fn revertir(db: &mut Conexion, g: &Grupo, actor: u64, d: &Value) -> Result<u64, Error> {
    if let Some(id) = existente(db, g, clave(d)?, &huella(d))? {
        return Ok(id);
    }
    let registro = id(d, "id_ajuste")?;
    let fecha = fecha(d, "fecha")?;
    let f = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let (original,concepto,flujo,reversa)=db.exec_first::<(String,String,Option<String>,Option<u64>),_>(format!("SELECT {f},concepto,flujo,id_reversa_de FROM co_consolidacion_ajustes WHERE id_grupo=? AND id=?"),(g.id,registro))?.ok_or(NO_ENCONTRADO)?;
    if reversa.is_some() || fecha < original.as_str() {
        return Err(Error::Campo(
            "fecha",
            "Selecciona un ajuste original con una fecha de reversión válida.",
        ));
    }
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM co_consolidacion_ajustes WHERE id_grupo=? AND id_reversa_de=?",
            (g.id, registro),
        )?
        .is_some()
    {
        return Err(Error::Conflicto("El ajuste ya fue revertido."));
    }
    let partidas:Vec<(u64,Option<u64>,u64,u64)>=db.exec("SELECT id_cuenta,id_empresa,haber,debe FROM co_consolidacion_partidas WHERE id_grupo=? AND id_ajuste=? ORDER BY id",(g.id,registro))?;
    let partidas: Vec<Partida> = partidas
        .into_iter()
        .map(|(cuenta, empresa, debe, haber)| Partida {
            cuenta,
            empresa,
            debe,
            haber,
        })
        .collect();
    let motivo = requerido(d, "concepto", 160)?;
    let concepto = format!("Reversión de ajuste #{registro}: {motivo} · {concepto}")
        .chars()
        .take(250)
        .collect::<String>();
    guardar_ajuste(
        db,
        g,
        actor,
        d,
        "reversion",
        &concepto,
        flujo.as_deref(),
        Some(registro),
        &partidas,
    )
}
