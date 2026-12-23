use std::collections::HashMap;

use crate::{
    credenciales,
    modulos::{
        empresas::{self, insertar_id},
        panel::infraestructura::{existe, fecha},
    },
    persistencia::{Conexion, Consulta},
};

use super::{Error, gateway::Confirmacion};

fn ahora(db: &mut impl Consulta) -> Result<u64, Error> {
    let sql = db.sql(
        "SELECT UNIX_TIMESTAMP()",
        "SELECT CAST(EXTRACT(EPOCH FROM CURRENT_TIMESTAMP) AS BIGINT)",
    );
    db.exec_first(sql, ())?.ok_or(Error::Servicio)
}

fn secreto() -> Result<String, Error> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error::Servicio)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn hash(clave: &str, costo: u32) -> Result<String, Error> {
    bcrypt::hash_with_result(clave, costo)
        .map(|h| h.format_for_version(bcrypt::Version::TwoY))
        .map_err(|_| Error::Servicio)
}

pub(crate) fn empresa_vigente(db: &mut impl Consulta, empresa: u64) -> mysql::Result<bool> {
    if !existe(db, "saas_empresas", None)? {
        return Ok(true);
    }
    let hoy = db.sql(
        "DATE(UTC_TIMESTAMP() - INTERVAL 5 HOUR)",
        "CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE)",
    );
    Ok(!db.exec_first::<bool,_>(format!("SELECT EXISTS(SELECT 1 FROM saas_empresas WHERE id_empresa=? AND (vence_el IS NULL OR vence_el<={hoy}))"),(empresa,))?.unwrap_or(false))
}

pub(crate) fn es_cuenta(db: &mut impl Consulta, usuario: u64) -> mysql::Result<bool> {
    if !existe(db, "saas_cuentas", None)? {
        return Ok(false);
    }
    Ok(db
        .exec_first::<bool, _>(
            "SELECT EXISTS(SELECT 1 FROM saas_cuentas WHERE id_usuario=?)",
            (usuario,),
        )?
        .unwrap_or(false))
}

pub(crate) fn ruc_reservado(db: &mut impl Consulta, ruc: &str) -> mysql::Result<bool> {
    if !existe(db, "saas_empresas", None)? {
        return Ok(false);
    }
    Ok(db
        .exec_first::<bool, _>(
            "SELECT EXISTS(SELECT 1 FROM saas_empresas WHERE ruc=?)",
            (ruc,),
        )?
        .unwrap_or(false))
}

pub(crate) fn titular_secundario(
    db: &mut impl Consulta,
    usuario: u64,
) -> mysql::Result<Option<(u64, String, String)>> {
    if !existe(db, "saas_empresas", None)? {
        return Ok(None);
    }
    db.exec_first("SELECT u.id,u.name,u.email FROM saas_empresas s JOIN users u ON u.id=s.id_cuenta AND u.activo AND NOT u.debe_cambiar_clave WHERE s.id_usuario_empresa=? AND s.id_cuenta<>?",(usuario,usuario))
}

pub(crate) fn es_secundaria(db: &mut impl Consulta, usuario: u64) -> mysql::Result<bool> {
    if !existe(db, "saas_empresas", None)? {
        return Ok(false);
    }
    Ok(db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM saas_empresas WHERE id_usuario_empresa=? AND id_cuenta<>?)",(usuario,usuario))?.unwrap_or(false))
}

pub(super) struct Cuenta {
    pub id: u64,
    pub usuario: u64,
    pub nombre: String,
    pub correo: String,
    pub empresa: Option<u64>,
    pub verificada: bool,
    pub global: bool,
}

pub(super) fn cuenta(db: &mut Conexion, usuario: u64) -> Result<Cuenta, Error> {
    let secundario = titular_secundario(db, usuario)?;
    if secundario.is_none() && es_secundaria(db, usuario)? {
        return Err(Error::Sesion);
    }
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM users WHERE id=? AND activo AND NOT debe_cambiar_clave",
            (usuario,),
        )?
        .is_none()
    {
        return Err(Error::Sesion);
    }
    let raiz = secundario.map_or(usuario, |(id, _, _)| id);
    let (nombre,correo,empresa,global,verificada):(String,String,Option<u64>,bool,bool)=db.exec_first("SELECT u.name,u.email,u.id_empresa,u.is_admin AND u.is_admin_global,COALESCE(c.correo_verificado=LOWER(u.email) AND u.email_verified_at IS NOT NULL,FALSE) FROM users u LEFT JOIN saas_cuentas c ON c.id_usuario=u.id WHERE u.id=? AND u.activo AND NOT u.debe_cambiar_clave",(raiz,))?.ok_or(Error::Sesion)?;
    Ok(Cuenta {
        id: raiz,
        usuario,
        nombre,
        correo: correo.to_ascii_lowercase(),
        empresa,
        verificada,
        global,
    })
}

pub(super) struct Desafio {
    pub id: String,
    pub correo: String,
    pub codigo: Option<String>,
}

pub(super) fn solicitar(
    db: &mut Conexion,
    usuario: Option<u64>,
    d: &HashMap<String, String>,
) -> Result<Desafio, Error> {
    let leer = |k| d.get(k).map_or("", String::as_str).trim();
    let (correo, nombre, clave) = if let Some(usuario) = usuario {
        let c = cuenta(db, usuario)?;
        (c.correo, None, None)
    } else {
        let correo = leer("email").to_ascii_lowercase();
        let nombre = leer("nombre");
        if nombre.is_empty() || nombre.chars().count() > 160 || nombre.chars().any(char::is_control)
        {
            return Err(Error::Campo("Ingresa tu nombre completo."));
        }
        let clave = d.get("password").map_or("", String::as_str);
        credenciales::validar_nueva(
            clave,
            d.get("password_confirmation").map_or("", String::as_str),
        )
        .map_err(|(_, m)| Error::Campo(m))?;
        (correo, Some(nombre.to_owned()), Some(hash(clave, 12)?))
    };
    if !credenciales::correo_valido(&correo) || correo.ends_with("@aitrol.invalid") {
        return Err(Error::Campo("Ingresa un correo electrónico válido."));
    }
    let id = secreto()?;
    if usuario.is_none()
        && db
            .exec_first::<bool, _>(
                "SELECT EXISTS(SELECT 1 FROM users WHERE LOWER(email)=?)",
                (&correo,),
            )?
            .unwrap_or(false)
    {
        return Ok(Desafio {
            id,
            correo,
            codigo: None,
        });
    }
    let mut bytes = [0; 4];
    getrandom::fill(&mut bytes).map_err(|_| Error::Servicio)?;
    let codigo = format!("{:06}", u32::from_le_bytes(bytes) % 1_000_000);
    let codigo_hash = hash(&codigo, 10)?;
    let raiz = usuario.map(|u| cuenta(db, u).map(|c| c.id)).transpose()?;
    db.escritura(|db|{
        let t=ahora(db)?;
        if db.exec_first::<u64,_>("SELECT COUNT(*) FROM saas_verificaciones WHERE enviado>?",(t.saturating_sub(60),))?.unwrap_or(0)>=60{return Err(Error::Limite);}
        let ins=db.sql("INSERT INTO saas_verificaciones(correo,id_usuario,nombre,clave,desafio,codigo_hash,vence,enviado,ventana) VALUES (?,?,?,?,?,?,?,?,?) ON DUPLICATE KEY UPDATE correo=correo","INSERT INTO saas_verificaciones(correo,id_usuario,nombre,clave,desafio,codigo_hash,vence,enviado,ventana) VALUES (?,?,?,?,?,?,?,?,?) ON CONFLICT (correo) DO NOTHING");
        db.exec_drop(ins,(&correo,raiz,&nombre,&clave,&id,&codigo_hash,t+600,t,t))?;
        let (anterior,enviado,ventana,envios):(String,u64,u64,u16)=db.exec_first("SELECT desafio,enviado,ventana,envios FROM saas_verificaciones WHERE correo=? FOR UPDATE",(&correo,))?.ok_or(Error::Servicio)?;
        if anterior!=id{
            if t<enviado+60||(t<ventana+3600&&envios>=4){return Err(Error::Limite);}
            let nueva_ventana=if t>=ventana+3600{t}else{ventana};
            let cantidad=if nueva_ventana==t{1}else{envios+1};
            db.exec_drop("UPDATE saas_verificaciones SET id_usuario=?,nombre=?,clave=?,desafio=?,codigo_hash=?,vence=?,enviado=?,ventana=?,envios=?,intentos=0 WHERE correo=?",(raiz,&nombre,&clave,&id,&codigo_hash,t+600,t,nueva_ventana,cantidad,&correo))?;
        }
        Ok(())
    })?;
    Ok(Desafio {
        id,
        correo,
        codigo: Some(codigo),
    })
}

pub(super) fn confirmar(
    db: &mut Conexion,
    usuario: Option<u64>,
    desafio: &str,
    codigo: &str,
) -> Result<Option<u64>, Error> {
    if desafio.len() != 64
        || !desafio.bytes().all(|b| b.is_ascii_hexdigit())
        || codigo.len() != 6
        || !codigo.bytes().all(|b| b.is_ascii_digit())
    {
        return Ok(None);
    }
    let raiz = usuario.map(|u| cuenta(db, u).map(|c| c.id)).transpose()?;
    db.escritura(|db|{
        let t=ahora(db)?;
        type Fila=(String,Option<u64>,Option<String>,Option<String>,String,u64,u16);
        let Some((correo,esperado,nombre,clave,codigo_hash,vence,intentos))=db.exec_first::<Fila,_>("SELECT correo,id_usuario,nombre,clave,codigo_hash,vence,intentos FROM saas_verificaciones WHERE desafio=? FOR UPDATE",(desafio,))? else{return Ok(None);};
        if esperado!=raiz||vence<=t||intentos>=5{return Ok(None);}
        if !credenciales::coincide(codigo,&codigo_hash){db.exec_drop("UPDATE saas_verificaciones SET intentos=intentos+1 WHERE desafio=?",(desafio,))?;return Ok(None);}
        let id=if let Some(id)=esperado{
            let correo_actual:Option<String>=db.exec_first("SELECT LOWER(email) FROM users WHERE id=? AND activo AND NOT debe_cambiar_clave FOR UPDATE",(id,))?;
            if correo_actual.as_deref()!=Some(correo.as_str()){return Ok(None);}
            db.exec_drop("UPDATE users SET email_verified_at=CURRENT_TIMESTAMP,updated_at=CURRENT_TIMESTAMP WHERE id=?",(id,))?;id
        }else{
            if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM users WHERE LOWER(email)=?)",(&correo,))?.unwrap_or(false){return Ok(None);}
            insertar_id(db,"INSERT INTO users(name,email,password,activo,is_admin,is_admin_global,debe_cambiar_clave,email_verified_at,created_at,updated_at) VALUES (?,?,?,TRUE,FALSE,FALSE,FALSE,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(nombre.ok_or(Error::Servicio)?,&correo,clave.ok_or(Error::Servicio)?))?
        };
        let ins=db.sql("INSERT INTO saas_cuentas(id_usuario,correo_verificado,verificado_at,created_at,updated_at) VALUES (?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP) ON DUPLICATE KEY UPDATE correo_verificado=VALUES(correo_verificado),verificado_at=CURRENT_TIMESTAMP,updated_at=CURRENT_TIMESTAMP","INSERT INTO saas_cuentas(id_usuario,correo_verificado,verificado_at,created_at,updated_at) VALUES (?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP) ON CONFLICT (id_usuario) DO UPDATE SET correo_verificado=EXCLUDED.correo_verificado,verificado_at=CURRENT_TIMESTAMP,updated_at=CURRENT_TIMESTAMP");
        db.exec_drop(ins,(id,&correo))?;
        db.exec_drop("DELETE FROM saas_verificaciones WHERE desafio=?",(desafio,))?;
        Ok(Some(id))
    })
}

#[derive(Clone)]
pub(super) struct Plan {
    pub codigo: String,
    pub meses: u16,
    pub monto: u64,
    pub gravado: u64,
    pub impuesto: u64,
    pub activo: bool,
}

type FilaPlan = (String, u16, u64, u64, u64, bool);
impl From<FilaPlan> for Plan {
    fn from((codigo, meses, monto, gravado, impuesto, activo): FilaPlan) -> Self {
        Self {
            codigo,
            meses,
            monto,
            gravado,
            impuesto,
            activo,
        }
    }
}

pub(super) fn planes(db: &mut Conexion) -> Result<Vec<Plan>, Error> {
    Ok(db
        .exec::<FilaPlan, _>(
            "SELECT codigo,meses,monto,gravado,impuesto,activo FROM saas_planes ORDER BY meses",
            (),
        )?
        .into_iter()
        .map(Plan::from)
        .collect())
}

pub(super) fn guardar_plan(
    db: &mut Conexion,
    usuario: u64,
    d: &HashMap<String, String>,
) -> Result<(), Error> {
    let c = cuenta(db, usuario)?;
    if !c.global {
        return Err(Error::Prohibido);
    }
    let codigo = d.get("codigo").map(String::as_str).unwrap_or("");
    let meses = match codigo {
        "mensual" => 1,
        "anual" => 12,
        _ => return Err(Error::Campo("Selecciona un plan válido.")),
    };
    let valor = |k: &str| {
        crate::modulos::comercial::compra::numero(
            d.get(k).map(|s| serde_json::json!(s)).as_ref(),
            2,
        )
        .filter(|n| *n <= 1_000_000)
        .ok_or(Error::Campo("Ingresa importes válidos en USD."))
    };
    let monto = valor("monto")?;
    let gravado = valor("gravado")?;
    let impuesto = valor("impuesto")?;
    let activo = d.get("activo").is_some_and(|v| v == "1");
    if (activo && monto < 100) || gravado + impuesto > monto || ((impuesto > 0) != (gravado > 0)) {
        return Err(Error::Campo(
            "El total debe cubrir la base gravada y el impuesto. El mínimo de un plan activo es USD 1,00.",
        ));
    }
    let sql=db.sql("INSERT INTO saas_planes(codigo,meses,monto,gravado,impuesto,activo,actualizado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP) ON DUPLICATE KEY UPDATE monto=VALUES(monto),gravado=VALUES(gravado),impuesto=VALUES(impuesto),activo=VALUES(activo),actualizado_por=VALUES(actualizado_por),updated_at=CURRENT_TIMESTAMP","INSERT INTO saas_planes(codigo,meses,monto,gravado,impuesto,activo,actualizado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP) ON CONFLICT (codigo) DO UPDATE SET monto=EXCLUDED.monto,gravado=EXCLUDED.gravado,impuesto=EXCLUDED.impuesto,activo=EXCLUDED.activo,actualizado_por=EXCLUDED.actualizado_por,updated_at=CURRENT_TIMESTAMP");
    db.exec_drop(sql, (codigo, meses, monto, gravado, impuesto, activo, c.id))?;
    Ok(())
}

pub(super) struct Empresa {
    pub id: u64,
    pub empresa: Option<u64>,
    pub usuario: Option<u64>,
    pub ruc: String,
    pub nombre: String,
    pub vence: Option<String>,
    pub vigente: bool,
    pub pendiente: Option<u64>,
}

pub(super) fn empresas(db: &mut Conexion, c: &Cuenta) -> Result<Vec<Empresa>, Error> {
    let texto = db.sql("CHAR", "TEXT");
    let (hoy, _) = fecha(db)?;
    type F = (
        u64,
        Option<u64>,
        Option<u64>,
        String,
        String,
        Option<String>,
        Option<u64>,
    );
    let filas:Vec<F>=db.exec(format!("SELECT s.id,s.id_empresa,s.id_usuario_empresa,s.ruc,s.razon_social,CAST(s.vence_el AS {texto}),(SELECT MAX(id) FROM saas_pagos p WHERE p.id_saas_empresa=s.id AND p.estado NOT IN ('aplicado','rejected','canceled','prueba')) FROM saas_empresas s WHERE s.id_cuenta=? ORDER BY s.id"),(c.id,))?;
    let mut resultado: Vec<Empresa> = filas
        .into_iter()
        .map(
            |(id, empresa, usuario, ruc, nombre, vence, pendiente)| Empresa {
                id,
                empresa,
                usuario,
                ruc,
                nombre,
                vigente: vence.as_ref().is_some_and(|v| v > &hoy),
                vence,
                pendiente,
            },
        )
        .collect();
    if let Some(id) = c
        .empresa
        .filter(|id| !resultado.iter().any(|e| e.empresa == Some(*id)))
    {
        if let Some((ruc,nombre))=db.exec_first::<(String,String),_>("SELECT ruc,razon_social FROM erp_empresas WHERE id=? AND activo AND deleted_at IS NULL",(id,))?{resultado.insert(0,Empresa{id:0,empresa:Some(id),usuario:Some(c.id),ruc,nombre,vence:None,vigente:true,pendiente:None});}
    }
    Ok(resultado)
}

pub(super) fn cambiar(db: &mut Conexion, c: &Cuenta, empresa: u64) -> Result<u64, Error> {
    if !c.verificada {
        return Err(Error::Prohibido);
    }
    if !empresa_vigente(db, empresa)? {
        return Err(Error::Campo(
            "Renueva la suscripción para abrir esta empresa.",
        ));
    }
    let id=if c.empresa==Some(empresa){Some(c.id)}else{db.exec_first::<u64,_>("SELECT id_usuario_empresa FROM saas_empresas WHERE id_cuenta=? AND id_empresa=? AND id_usuario_empresa IS NOT NULL",(c.id,empresa))?}.ok_or(Error::Prohibido)?;
    if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM users u JOIN erp_empresas e ON e.id=u.id_empresa WHERE u.id=? AND u.id_empresa=? AND u.activo AND NOT u.debe_cambiar_clave AND e.activo AND e.deleted_at IS NULL)",(id,empresa))?.unwrap_or(false){Ok(id)}else{Err(Error::Prohibido)}
}

#[derive(Clone)]
pub(super) struct Pago {
    pub id: u64,
    pub solicitud: u64,
    pub referencia: String,
    pub monto: u64,
    pub gravado: u64,
    pub impuesto: u64,
    pub correo: String,
    pub modo: String,
    pub id_pago: Option<String>,
    pub estado: String,
    pub meses: u16,
    pub ruc: String,
}
type FilaPago = (
    u64,
    u64,
    String,
    u64,
    u64,
    u64,
    String,
    String,
    Option<String>,
    String,
    u16,
    String,
);
impl From<FilaPago> for Pago {
    fn from(
        (
            id,
            solicitud,
            referencia,
            monto,
            gravado,
            impuesto,
            correo,
            modo,
            id_pago,
            estado,
            meses,
            ruc,
        ): FilaPago,
    ) -> Self {
        Self {
            id,
            solicitud,
            referencia,
            monto,
            gravado,
            impuesto,
            correo,
            modo,
            id_pago,
            estado,
            meses,
            ruc,
        }
    }
}

const SQL_PAGO: &str = "SELECT p.id,p.id_saas_empresa,p.referencia,p.monto,p.gravado,p.impuesto,p.correo,p.modo,p.id_pago,p.estado,p.meses,s.ruc FROM saas_pagos p JOIN saas_empresas s ON s.id=p.id_saas_empresa WHERE s.id_cuenta=?";

pub(super) fn pago(db: &mut Conexion, c: &Cuenta, id: u64) -> Result<Pago, Error> {
    db.exec_first::<FilaPago, _>(format!("{SQL_PAGO} AND p.id=?"), (c.id, id))?
        .map(Pago::from)
        .ok_or(Error::Prohibido)
}
pub(super) fn pago_referencia(
    db: &mut Conexion,
    c: &Cuenta,
    referencia: &str,
) -> Result<Pago, Error> {
    db.exec_first::<FilaPago, _>(format!("{SQL_PAGO} AND p.referencia=?"), (c.id, referencia))?
        .map(Pago::from)
        .ok_or(Error::Prohibido)
}
pub(super) fn historial(db: &mut Conexion, c: &Cuenta) -> Result<Vec<Pago>, Error> {
    Ok(db
        .exec::<FilaPago, _>(format!("{SQL_PAGO} ORDER BY p.id DESC LIMIT 100"), (c.id,))?
        .into_iter()
        .map(Pago::from)
        .collect())
}

fn nuevo_pago(
    db: &mut Conexion,
    c: &Cuenta,
    solicitud: u64,
    codigo: &str,
    modo: &str,
) -> Result<u64, Error> {
    db.exec_first::<u64, _>(
        "SELECT id FROM saas_empresas WHERE id=? AND id_cuenta=? FOR UPDATE",
        (solicitud, c.id),
    )?
    .ok_or(Error::Prohibido)?;
    if let Some(id)=db.exec_first::<u64,_>("SELECT id FROM saas_pagos WHERE id_saas_empresa=? AND estado NOT IN ('aplicado','rejected','canceled','prueba') ORDER BY id DESC LIMIT 1",(solicitud,))?{return Ok(id);}
    let p=db.exec_first::<FilaPlan,_>("SELECT codigo,meses,monto,gravado,impuesto,activo FROM saas_planes WHERE codigo=? AND activo",(codigo,))?.map(Plan::from).ok_or(Error::Campo("Selecciona un plan disponible."))?;
    if !(100..=1_000_000).contains(&p.monto)
        || p.gravado + p.impuesto > p.monto
        || !matches!(p.meses, 1 | 12)
    {
        return Err(Error::Servicio);
    }
    let ref_pago = secreto()?;
    Ok(insertar_id(
        db,
        "INSERT INTO saas_pagos(id_saas_empresa,referencia,plan,meses,monto,gravado,impuesto,correo,modo,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",
        (
            solicitud, ref_pago, &p.codigo, p.meses, p.monto, p.gravado, p.impuesto, &c.correo,
            modo,
        ),
    )?)
}

pub(super) fn solicitar_empresa(
    db: &mut Conexion,
    c: &Cuenta,
    d: &HashMap<String, String>,
    modo: &str,
) -> Result<u64, Error> {
    if !c.verificada {
        return Err(Error::Prohibido);
    }
    empresas::Registro::validar(d).map_err(|(_, m)| Error::Campo(m))?;
    let campo = |k| d.get(k).map_or("", String::as_str).trim();
    let ruc = campo("ruc");
    let codigo = campo("plan");
    db.escritura(|db|{
        db.exec_first::<u64,_>("SELECT id_usuario FROM saas_cuentas WHERE id_usuario=? FOR UPDATE",(c.id,))?.ok_or(Error::Prohibido)?;
        if let Some((id,cuenta,empresa))=db.exec_first::<(u64,u64,Option<u64>),_>("SELECT id,id_cuenta,id_empresa FROM saas_empresas WHERE ruc=? FOR UPDATE",(ruc,))?{
            if cuenta!=c.id||empresa.is_some(){return Err(Error::Campo("Ya existe un registro asociado a ese RUC."));}
            return nuevo_pago(db,c,id,codigo,modo);
        }
        if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM erp_empresas WHERE ruc=?)",(ruc,))?.unwrap_or(false){return Err(Error::Campo("Ya existe una empresa con ese RUC."));}
        let opcional=|k|Some(campo(k)).filter(|s|!s.is_empty());
        let id=insertar_id(db,"INSERT INTO saas_empresas(id_cuenta,ruc,razon_social,nombre_comercial,email,telefono,direccion,created_at,updated_at) VALUES (?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(c.id,ruc,campo("razon_social"),opcional("nombre_comercial"),opcional("email"),opcional("telefono"),opcional("direccion")))?;
        nuevo_pago(db,c,id,codigo,modo)
    })
}

pub(super) fn renovar(
    db: &mut Conexion,
    c: &Cuenta,
    id: u64,
    codigo: &str,
    modo: &str,
) -> Result<u64, Error> {
    if !c.verificada {
        return Err(Error::Prohibido);
    }
    db.escritura(|db| nuevo_pago(db, c, id, codigo, modo))
}

pub(super) fn reservar_consulta(db: &mut Conexion, c: &Cuenta, id: u64) -> Result<Pago, Error> {
    db.escritura(|db| {
        let p = pago(db, c, id)?;
        if matches!(
            p.estado.as_str(),
            "aplicado" | "prueba" | "rejected" | "canceled"
        ) {
            return Ok(p);
        }
        let t = ahora(db)?;
        let ultima: u64 = db
            .exec_first(
                "SELECT ultima_consulta FROM saas_pagos WHERE id=? FOR UPDATE",
                (id,),
            )?
            .ok_or(Error::Prohibido)?;
        if t < ultima + 3 {
            return Err(Error::Limite);
        }
        db.exec_drop(
            "UPDATE saas_pagos SET ultima_consulta=? WHERE id=?",
            (t, id),
        )?;
        pago(db, c, id)
    })
}

pub(super) fn aplicar(
    db: &mut Conexion,
    c: &Cuenta,
    p: &Pago,
    confirmacion: &Confirmacion,
) -> Result<bool, Error> {
    db.escritura(|db|{
        let texto=db.sql("CHAR","TEXT");
        type F=(Option<u64>,Option<u64>,String,String,Option<String>,Option<String>,Option<String>,Option<String>,Option<String>);
        let (empresa,usuario,ruc,nombre,comercial,correo,telefono,direccion,vence)=db.exec_first::<F,_>(format!("SELECT id_empresa,id_usuario_empresa,ruc,razon_social,nombre_comercial,email,telefono,direccion,CAST(vence_el AS {texto}) FROM saas_empresas WHERE id=? AND id_cuenta=? FOR UPDATE"),(p.solicitud,c.id))?.ok_or(Error::Prohibido)?;
        let (estado,id_pago): (String,Option<String>)=db.exec_first("SELECT estado,id_pago FROM saas_pagos WHERE id=? AND id_saas_empresa=? FOR UPDATE",(p.id,p.solicitud))?.ok_or(Error::Prohibido)?;
        if estado=="aplicado"{return Ok(true);}
        if matches!(estado.as_str(),"prueba"|"rejected"|"canceled"){return Ok(false);}
        if id_pago.as_ref().is_some_and(|id|id!=&confirmacion.id){return Err(Error::Servicio);}
        if confirmacion.estado!="paid"||p.modo!="live"{
            let estado=if confirmacion.estado=="paid"{"prueba"}else{&confirmacion.estado};
            db.exec_drop("UPDATE saas_pagos SET id_pago=?,estado=?,transaccion=?,updated_at=CURRENT_TIMESTAMP WHERE id=?",(&confirmacion.id,estado,confirmacion.transaccion,p.id))?;
            return Ok(false);
        }
        let tx=confirmacion.transaccion.ok_or(Error::Servicio)?;
        let (empresa,usuario)=if let (Some(empresa),Some(usuario))=(empresa,usuario){(empresa,usuario)}else{
            if empresa.is_some()||usuario.is_some(){return Err(Error::Servicio);}
            let (raiz_nombre,raiz_empresa,persona):(String,Option<u64>,Option<u64>)=db.exec_first("SELECT name,id_empresa,id_persona FROM users WHERE id=? AND activo FOR UPDATE",(c.id,))?.ok_or(Error::Sesion)?;
            let usuario=if raiz_empresa.is_none(){c.id}else{
                let alias=format!("empresa-{}@aitrol.invalid",secreto()?);
                let clave=hash(&secreto()?,12)?;
                insertar_id(db,"INSERT INTO users(name,email,password,id_persona,activo,is_admin,is_admin_global,debe_cambiar_clave,created_at,updated_at) VALUES (?,?,?,?,TRUE,FALSE,FALSE,FALSE,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(raiz_nombre,alias,clave,persona))?
            };
            let mut datos=HashMap::from([("ruc".into(),ruc),("razon_social".into(),nombre)]);
            for (campo,valor) in [("nombre_comercial",comercial),("email",correo),("telefono",telefono),("direccion",direccion)]{if let Some(valor)=valor{datos.insert(campo.into(),valor);}}
            empresas::registrar_en(db,usuario,empresas::Registro::validar(&datos).map_err(|(_,m)|Error::Campo(m))?).map_err(|_|Error::Campo("El pago está confirmado, pero la empresa requiere revisión antes de activarse."))?;
            let empresa=db.exec_first::<u64,_>("SELECT id_empresa FROM users WHERE id=?",(usuario,))?.ok_or(Error::Servicio)?;
            (empresa,usuario)
        };
        let (hoy,_)=fecha(db)?;let desde=vence.filter(|v|v>&hoy).unwrap_or(hoy);
        let sql=db.sql("SELECT CAST(DATE_ADD(CAST(? AS DATE),INTERVAL ? MONTH) AS CHAR)","SELECT CAST(CAST(? AS DATE)+make_interval(months=>CAST(? AS INTEGER)) AS DATE)::text");
        let nuevo:String=db.exec_first(sql,(&desde,p.meses))?.ok_or(Error::Servicio)?;
        db.exec_drop("UPDATE saas_empresas SET id_empresa=?,id_usuario_empresa=?,vence_el=CAST(? AS DATE),updated_at=CURRENT_TIMESTAMP WHERE id=?",(empresa,usuario,&nuevo,p.solicitud))?;
        db.exec_drop("UPDATE saas_pagos SET id_pago=?,transaccion=?,estado='aplicado',aplicado_at=CURRENT_TIMESTAMP,vence_el=CAST(? AS DATE),updated_at=CURRENT_TIMESTAMP WHERE id=?",(&confirmacion.id,tx,nuevo,p.id))?;
        Ok(true)
    })
}
