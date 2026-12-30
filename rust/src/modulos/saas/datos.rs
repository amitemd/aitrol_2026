use std::collections::HashMap;

use sha2::{Digest, Sha256};

use crate::{
    credenciales,
    modulos::{
        empresas::{self, insertar_id},
        panel::infraestructura::{existe, fecha},
    },
    persistencia::{Conexion, Consulta},
};

use super::{Error, gateway::Confirmacion, planes::{self, Condiciones}};

pub(super) fn ahora(db: &mut impl Consulta) -> Result<u64, Error> {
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
    let prueba = if existe(db, "saas_pagos", Some("prueba_hasta"))? {
        let ahora = db.sql("UNIX_TIMESTAMP()", "EXTRACT(EPOCH FROM CURRENT_TIMESTAMP)");
        format!("AND NOT EXISTS(SELECT 1 FROM saas_pagos p WHERE p.id_saas_empresa=s.id AND p.modo='transfer' AND p.estado='transferencia' AND p.prueba_hasta>{ahora})")
    } else {
        String::new()
    };
    Ok(!db.exec_first::<bool,_>(format!("SELECT EXISTS(SELECT 1 FROM saas_empresas s WHERE s.id_empresa=? AND (s.vence_el IS NULL OR s.vence_el<={hoy}) {prueba})"),(empresa,))?.unwrap_or(false))
}

pub(crate) fn modulos_vigentes(
    db: &mut impl Consulta,
    empresa: u64,
) -> mysql::Result<Option<Vec<(u64, String)>>> {
    if let Some(prueba) = super::prueba::activa(db, empresa)? {
        return Ok(prueba.modulos());
    }
    Ok(condiciones_pagadas(db, empresa)?.and_then(|condiciones| condiciones.opciones))
}

pub(super) fn condiciones_pagadas(db: &mut impl Consulta, empresa: u64) -> mysql::Result<Option<Condiciones>> {
    if !existe(db, "saas_pagos", Some("condiciones_plan"))? {
        return Ok(None);
    }
    let hoy = db.sql(
        "DATE(UTC_TIMESTAMP() - INTERVAL 5 HOUR)",
        "CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE)",
    );
    // El primer vencimiento identifica el período en curso, incluso si ya se renovó.
    // El pago conserva lo contratado y el catálogo determina los accesos actuales.
    let condiciones = db
        .exec_first::<(Option<String>, Option<String>), _>(
            format!(
                "SELECT p.condiciones_plan, plan.condiciones_plan FROM saas_empresas s
                 JOIN saas_pagos p ON p.id_saas_empresa = s.id
                 LEFT JOIN saas_planes plan ON plan.codigo = p.plan
                 WHERE s.id_empresa = ? AND p.estado = 'aplicado' AND p.vence_el > {hoy}
                 ORDER BY p.vence_el, p.id LIMIT 1"
            ),
            (empresa,),
        )?;
    Ok(condiciones.map(|(pago, catalogo)| {
        Condiciones::leer(pago.as_deref().or(catalogo.as_deref()))
            .con_modulos_del_catalogo(catalogo.as_deref())
    }))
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

pub(crate) fn es_titular_empresa(db: &mut impl Consulta, empresa: u64, usuario: u64) -> mysql::Result<bool> {
    if !existe(db, "saas_empresas", None)? {
        return Ok(false);
    }
    Ok(db.exec_first::<bool, _>(
        "SELECT EXISTS(SELECT 1 FROM saas_empresas WHERE id_empresa=? AND id_usuario_empresa=?)",
        (empresa, usuario),
    )?.unwrap_or(false))
}

#[derive(Clone, Copy)]
pub(super) enum AccesoLimitado {
    Alta,
    Vencido(u64),
}

pub(super) fn acceso_limitado(
    db: &mut impl Consulta,
    usuario: u64,
) -> mysql::Result<Option<AccesoLimitado>> {
    let cuenta = db.exec_first::<(u64, Option<u64>), _>(
        "SELECT id,id_empresa FROM users WHERE id=? AND activo AND NOT debe_cambiar_clave AND NOT (is_admin AND is_admin_global)",
        (usuario,),
    )?;
    Ok(match cuenta {
        None => None,
        Some((_, Some(empresa))) if !empresa_vigente(db, empresa)? => {
            Some(AccesoLimitado::Vencido(empresa))
        }
        Some((_, None)) if es_cuenta(db, usuario)? => Some(AccesoLimitado::Alta),
        _ => None,
    })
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

pub(crate) fn tiene_otra_empresa(db: &mut impl Consulta, titular: u64, usuario: u64) -> mysql::Result<bool> {
    if titular != usuario {
        return Ok(true);
    }
    if !existe(db, "saas_empresas", None)? {
        return Ok(false);
    }
    Ok(db.exec_first::<bool, _>(
        "SELECT EXISTS(SELECT 1 FROM saas_empresas s
         JOIN users u ON u.id=s.id_usuario_empresa AND u.id_empresa=s.id_empresa AND u.activo
         JOIN erp_empresas e ON e.id=s.id_empresa AND e.activo AND e.deleted_at IS NULL
         WHERE s.id_cuenta=? AND s.id_usuario_empresa<>?)",
        (titular, usuario),
    )?.unwrap_or(false))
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
    pub registro_pendiente: bool,
}

impl Cuenta {
    pub(super) fn puede_configurar_acceso(&self) -> bool {
        self.registro_pendiente && self.empresa.is_some() && self.usuario == self.id
    }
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
    let (nombre,correo,empresa,global,verificada,registro_pendiente):(String,String,Option<u64>,bool,bool,bool)=db.exec_first("SELECT u.name,u.email,u.id_empresa,u.is_admin AND u.is_admin_global,COALESCE(c.correo_verificado=LOWER(u.email) AND u.email_verified_at IS NOT NULL,FALSE),COALESCE(c.registro_pendiente,FALSE) FROM users u LEFT JOIN saas_cuentas c ON c.id_usuario=u.id WHERE u.id=? AND u.activo AND NOT u.debe_cambiar_clave",(raiz,))?.ok_or(Error::Sesion)?;
    Ok(Cuenta {
        id: raiz,
        usuario,
        nombre,
        correo: correo.to_ascii_lowercase(),
        empresa,
        verificada,
        global: global && usuario == raiz,
        registro_pendiente,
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
    let (correo, mut raiz) = if let Some(usuario) = usuario {
        let c = cuenta(db, usuario)?;
        (c.correo, Some(c.id))
    } else {
        (leer("email").to_ascii_lowercase(), None)
    };
    if !credenciales::correo_valido(&correo) || correo.ends_with("@aitrol.invalid") {
        return Err(Error::Campo("Ingresa un correo electrónico válido."));
    }
    let id = secreto()?;
    if usuario.is_none() {
        if let Some((id_usuario, pendiente)) = db.exec_first::<(u64,bool),_>(
            "SELECT u.id,COALESCE(c.registro_pendiente AND u.activo AND u.id_empresa IS NULL AND NOT u.is_admin,FALSE) FROM users u LEFT JOIN saas_cuentas c ON c.id_usuario=u.id WHERE LOWER(u.email)=?",
            (&correo,))? {
            if !pendiente {
                return Ok(Desafio { id, correo, codigo: None });
            }
            raiz = Some(id_usuario);
        }
    }
    let mut bytes = [0; 4];
    getrandom::fill(&mut bytes).map_err(|_| Error::Servicio)?;
    let codigo = format!("{:06}", u32::from_le_bytes(bytes) % 1_000_000);
    let codigo_hash = hash(&codigo, 10)?;
    db.escritura(|db|{
        let t=ahora(db)?;
        if db.exec_first::<u64,_>("SELECT COUNT(*) FROM saas_verificaciones WHERE enviado>?",(t.saturating_sub(60),))?.unwrap_or(0)>=60{return Err(Error::Limite);}
        let ins=db.sql("INSERT INTO saas_verificaciones(correo,id_usuario,nombre,clave,desafio,codigo_hash,vence,enviado,ventana) VALUES (?,?,?,?,?,?,?,?,?) ON DUPLICATE KEY UPDATE correo=correo","INSERT INTO saas_verificaciones(correo,id_usuario,nombre,clave,desafio,codigo_hash,vence,enviado,ventana) VALUES (?,?,?,?,?,?,?,?,?) ON CONFLICT (correo) DO NOTHING");
        db.exec_drop(ins,(&correo,raiz,Option::<String>::None,Option::<String>::None,&id,&codigo_hash,t+600,t,t))?;
        let (anterior,enviado,ventana,envios):(String,u64,u64,u16)=db.exec_first("SELECT desafio,enviado,ventana,envios FROM saas_verificaciones WHERE correo=? FOR UPDATE",(&correo,))?.ok_or(Error::Servicio)?;
        if anterior!=id{
            if t<enviado+60||(t<ventana+3600&&envios>=4){return Err(Error::Limite);}
            let nueva_ventana=if t>=ventana+3600{t}else{ventana};
            let cantidad=if nueva_ventana==t{1}else{envios+1};
            db.exec_drop("UPDATE saas_verificaciones SET id_usuario=?,nombre=NULL,clave=NULL,desafio=?,codigo_hash=?,vence=?,enviado=?,ventana=?,envios=?,intentos=0 WHERE correo=?",(raiz,&id,&codigo_hash,t+600,t,nueva_ventana,cantidad,&correo))?;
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
        if vence<=t||intentos>=5{return Ok(None);}
        if esperado!=raiz {
            if raiz.is_some() || esperado.is_none() || !db.exec_first::<bool,_>(
                "SELECT EXISTS(SELECT 1 FROM saas_cuentas c JOIN users u ON u.id=c.id_usuario WHERE c.id_usuario=? AND c.registro_pendiente AND u.activo AND u.id_empresa IS NULL AND NOT u.is_admin AND c.correo_verificado=LOWER(u.email))",
                (esperado,))?.unwrap_or(false) {return Ok(None);}
        }
        if !credenciales::coincide(codigo,&codigo_hash){db.exec_drop("UPDATE saas_verificaciones SET intentos=intentos+1 WHERE desafio=?",(desafio,))?;return Ok(None);}
        let registro_pendiente = esperado.is_none() && clave.is_none();
        let id=if let Some(id)=esperado{
            let correo_actual:Option<String>=db.exec_first("SELECT LOWER(email) FROM users WHERE id=? AND activo AND NOT debe_cambiar_clave FOR UPDATE",(id,))?;
            if correo_actual.as_deref()!=Some(correo.as_str()){return Ok(None);}
            db.exec_drop("UPDATE users SET email_verified_at=CURRENT_TIMESTAMP,updated_at=CURRENT_TIMESTAMP WHERE id=?",(id,))?;id
        }else{
            if db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM users WHERE LOWER(email)=?)",(&correo,))?.unwrap_or(false){return Ok(None);}
            // Las solicitudes anteriores a la actualización aún pueden contener una contraseña válida.
            let nombre = nombre.unwrap_or_else(|| correo.clone());
            let clave = match clave {Some(clave)=>clave,None=>hash(&secreto()?,12)?};
            insertar_id(db,"INSERT INTO users(name,email,password,activo,is_admin,is_admin_global,debe_cambiar_clave,email_verified_at,created_at,updated_at) VALUES (?,?,?,TRUE,FALSE,FALSE,FALSE,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(nombre,&correo,clave))?
        };
        let ins=db.sql("INSERT INTO saas_cuentas(id_usuario,correo_verificado,registro_pendiente,verificado_at,created_at,updated_at) VALUES (?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP) ON DUPLICATE KEY UPDATE correo_verificado=VALUES(correo_verificado),verificado_at=CURRENT_TIMESTAMP,updated_at=CURRENT_TIMESTAMP","INSERT INTO saas_cuentas(id_usuario,correo_verificado,registro_pendiente,verificado_at,created_at,updated_at) VALUES (?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP) ON CONFLICT (id_usuario) DO UPDATE SET correo_verificado=EXCLUDED.correo_verificado,verificado_at=CURRENT_TIMESTAMP,updated_at=CURRENT_TIMESTAMP");
        db.exec_drop(ins,(id,&correo,registro_pendiente))?;
        db.exec_drop("DELETE FROM saas_verificaciones WHERE desafio=?",(desafio,))?;
        Ok(Some(id))
    })
}

pub(crate) fn registrar_credencial_definida(db: &mut impl Consulta, usuario: u64) -> mysql::Result<()> {
    if existe(db, "saas_cuentas", Some("registro_pendiente"))? {
        db.exec_drop("UPDATE saas_cuentas SET registro_pendiente=FALSE,updated_at=CURRENT_TIMESTAMP WHERE id_usuario=? AND registro_pendiente", (usuario,))?;
    }
    Ok(())
}

pub(super) fn configurar_acceso(db: &mut Conexion, c: &Cuenta, d: &HashMap<String, String>) -> Result<(), Error> {
    if !c.verificada || !c.puede_configurar_acceso() {
        return Err(Error::Prohibido);
    }
    let campo = |k| d.get(k).map_or("", String::as_str);
    let nombre = campo("nombre_titular").trim();
    if nombre.is_empty() || nombre.chars().count() > 160 || nombre.chars().any(char::is_control) {
        return Err(Error::Campo("Ingresa tu nombre completo."));
    }
    let clave = campo("password");
    credenciales::validar_nueva(clave, campo("password_confirmation")).map_err(|(_, m)| Error::Campo(m))?;
    let clave = hash(clave, 12)?;
    db.escritura(|db| {
        let correo: String = db.exec_first("SELECT LOWER(email) FROM users WHERE id=? AND activo AND id_empresa IS NOT NULL AND NOT debe_cambiar_clave AND email_verified_at IS NOT NULL FOR UPDATE", (c.id,))?
            .ok_or(Error::Sesion)?;
        let pendiente = db.exec_first::<bool, _>("SELECT registro_pendiente FROM saas_cuentas WHERE id_usuario=? AND correo_verificado=? FOR UPDATE", (c.id, &correo))?
            .ok_or(Error::Prohibido)?;
        if pendiente {
            db.exec_drop("UPDATE users SET name=?,password=?,remember_token=NULL,updated_at=CURRENT_TIMESTAMP WHERE id=?", (nombre, clave, c.id))?;
            db.exec_drop("DELETE FROM password_reset_tokens WHERE LOWER(email)=?", (&correo,))?;
            registrar_credencial_definida(db, c.id)?;
        }
        Ok(())
    })
}

#[derive(Clone)]
pub(super) struct Plan {
    pub detalle: Vec<String>,
    pub codigo: String,
    pub meses: u16,
    pub monto: u64,
    pub gravado: u64,
    pub impuesto: u64,
    pub activo: bool,
    pub condiciones: Condiciones,
}

const SQL_PLANES: &str = "SELECT codigo,meses,monto,gravado,impuesto,activo,condiciones_plan FROM saas_planes";
type FilaPlan = (String, u16, u64, u64, u64, bool, Option<String>);
impl From<FilaPlan> for Plan {
    fn from((codigo, meses, monto, gravado, impuesto, activo, condiciones): FilaPlan) -> Self {
        Self {
            codigo,
            meses,
            monto,
            gravado,
            impuesto,
            activo,
            detalle: Vec::new(),
            condiciones: Condiciones::leer(condiciones.as_deref()),
        }
    }
}

pub(super) fn planes(db: &mut Conexion) -> Result<Vec<Plan>, Error> {
    let catalogo = planes::catalogo(db)?;
    Ok(db
        .exec::<FilaPlan, _>(
            format!("{SQL_PLANES} ORDER BY meses,codigo"),
            (),
        )?
        .into_iter()
        .map(|fila| {
            let mut plan = Plan::from(fila);
            plan.detalle = planes::detalle_modulos(&catalogo, &plan.condiciones);
            plan
        })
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
    let meses = match d.get("meses").map(String::as_str) {
        Some("1") if codigo != "anual" => 1,
        Some("12") if codigo != "mensual" => 12,
        None if codigo == "mensual" => 1,
        None if codigo == "anual" => 12,
        _ => return Err(Error::Campo("Elige la vigencia mensual o anual del plan.")),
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
    let condiciones = if matches!(codigo, "mensual" | "anual") && !d.contains_key("nombre") {
        None
    } else {
        Some(Condiciones::desde_formulario(d, &planes::catalogo(db)?)?.guardar())
    };
    const INSERTAR: &str = "INSERT INTO saas_planes(codigo,meses,monto,gravado,impuesto,activo,actualizado_por,condiciones_plan,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)";
    if codigo.is_empty() {
        let codigo = format!("p-{}", &secreto()?[..14]);
        db.exec_drop(INSERTAR, (&codigo, meses, monto, gravado, impuesto, activo, c.id, condiciones))?;
    } else if matches!(codigo, "mensual" | "anual") {
        let actualizar = db.sql(
            "ON DUPLICATE KEY UPDATE monto=VALUES(monto),gravado=VALUES(gravado),impuesto=VALUES(impuesto),activo=VALUES(activo),actualizado_por=VALUES(actualizado_por),condiciones_plan=COALESCE(VALUES(condiciones_plan),condiciones_plan),updated_at=CURRENT_TIMESTAMP",
            "ON CONFLICT (codigo) DO UPDATE SET monto=EXCLUDED.monto,gravado=EXCLUDED.gravado,impuesto=EXCLUDED.impuesto,activo=EXCLUDED.activo,actualizado_por=EXCLUDED.actualizado_por,condiciones_plan=COALESCE(EXCLUDED.condiciones_plan,saas_planes.condiciones_plan),updated_at=CURRENT_TIMESTAMP",
        );
        db.exec_drop(&format!("{INSERTAR} {actualizar}"), (codigo, meses, monto, gravado, impuesto, activo, c.id, condiciones))?;
    } else {
        let existe = db.exec_first::<bool, _>("SELECT EXISTS(SELECT 1 FROM saas_planes WHERE codigo=?)", (codigo,))?.unwrap_or(false);
        if !existe {
            return Err(Error::Campo("El plan que intentas editar ya no está disponible."));
        }
        db.exec_drop("UPDATE saas_planes SET meses=?,monto=?,gravado=?,impuesto=?,activo=?,actualizado_por=?,condiciones_plan=?,updated_at=CURRENT_TIMESTAMP WHERE codigo=?",
            (meses, monto, gravado, impuesto, activo, c.id, condiciones, codigo))?;
    }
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
    pub pagado: Option<u64>,
    pub transferencia_pendiente: bool,
    pub orden_cerrada: Option<u64>,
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
        Option<u64>,
        bool,
        Option<u64>,
    );
    let filas:Vec<F>=db.exec(format!("SELECT s.id,s.id_empresa,s.id_usuario_empresa,COALESCE(s.ruc,''),COALESCE(s.razon_social,'Empresa por registrar'),CAST(s.vence_el AS {texto}),(SELECT MAX(id) FROM saas_pagos p WHERE p.id_saas_empresa=s.id AND p.estado NOT IN ('aplicado','pagado','rejected','canceled','prueba','cerrado_revision','cobro_en_revision','vencido','vencido_transferencia','cambiado_transferencia')),(SELECT MAX(id) FROM saas_pagos p WHERE p.id_saas_empresa=s.id AND p.estado='pagado'),EXISTS(SELECT 1 FROM saas_pagos p WHERE p.id_saas_empresa=s.id AND p.estado='transferencia'),
        (SELECT CASE WHEN p.estado IN ('cerrado_revision','vencido') AND p.id_pago IS NOT NULL THEN p.id END FROM saas_pagos p WHERE p.id_saas_empresa=s.id ORDER BY p.id DESC LIMIT 1)
        FROM saas_empresas s WHERE s.id_cuenta=? ORDER BY s.id"),(c.id,))?;
    let mut resultado: Vec<Empresa> = filas
        .into_iter()
        .map(
            |(id, empresa, usuario, ruc, nombre, vence, pendiente, pagado, transferencia_pendiente, orden_cerrada)| Empresa {
                id,
                empresa,
                usuario,
                ruc,
                nombre,
                vigente: vence.as_ref().is_some_and(|v| v > &hoy),
                vence,
                pendiente,
                pagado,
                transferencia_pendiente,
                orden_cerrada,
            },
        )
        .collect();
    for e in &mut resultado {
        if let Some(empresa) = e.empresa.filter(|_| !e.vigente && e.pendiente.is_some()) {
            e.vigente = empresa_vigente(db, empresa)?;
        }
    }
    if let Some(id) = c
        .empresa
        .filter(|id| !resultado.iter().any(|e| e.empresa == Some(*id)))
    {
        if let Some((ruc,nombre))=db.exec_first::<(String,String),_>("SELECT ruc,razon_social FROM erp_empresas WHERE id=? AND activo AND deleted_at IS NULL",(id,))?{resultado.insert(0,Empresa{id:0,empresa:Some(id),usuario:Some(c.id),ruc,nombre,vence:None,vigente:true,pendiente:None,pagado:None,transferencia_pendiente:false,orden_cerrada:None});}
    }
    Ok(resultado)
}

pub(super) fn cambiar(db: &mut Conexion, c: &Cuenta, empresa: u64) -> Result<u64, Error> {
    if !c.verificada {
        return Err(Error::Prohibido);
    }
    if !(c.global && c.empresa == Some(empresa)) && !empresa_vigente(db, empresa)? {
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
    pub codigo_plan: String,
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
    pub condiciones: Condiciones,
    pub prueba_hasta: Option<u64>,
}

impl Pago {
    pub(super) fn vencido_por_revisar(&self) -> bool {
        matches!(self.estado.as_str(), "vencido_revision" | "vencido_transferible")
    }

    pub(super) fn admite_seguimiento(&self) -> bool {
        self.modo == "live" && self.id_pago.is_some()
            && (self.vencido_por_revisar() || matches!(self.estado.as_str(), "created" | "preparing" | "pending" | "review"))
    }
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
            contexto,
        ): FilaPago,
    ) -> Self {
        let contexto: serde_json::Value = serde_json::from_str(&contexto).unwrap_or_default();
        let condiciones = Condiciones::leer(contexto["condiciones"].as_str())
            .con_modulos_del_catalogo(contexto["plan_actual"].as_str());
        Self {
            id,
            solicitud,
            codigo_plan: contexto["codigo_plan"].as_str().unwrap_or_default().to_owned(),
            referencia,
            monto,
            gravado,
            impuesto,
            correo,
            modo,
            id_pago,
            estado,
            meses,
            ruc: contexto["documento"].as_str().unwrap_or_default().to_owned(),
            condiciones,
            prueba_hasta: contexto["prueba_hasta"].as_u64(),
        }
    }
}

fn sql_pago(db: &Conexion) -> String {
    let plan_actual = "CASE WHEN p.estado NOT IN ('aplicado','canceled','rejected','prueba') THEN plan.condiciones_plan END";
    let contexto = db.sql(
        "CAST(JSON_OBJECT('codigo_plan',p.plan,'documento',COALESCE(p.documento_pagador,s.ruc,''),'condiciones',p.condiciones_plan,'plan_actual',{plan_actual}) AS CHAR)",
        "json_build_object('codigo_plan',p.plan,'documento',COALESCE(p.documento_pagador,s.ruc,''),'condiciones',p.condiciones_plan,'plan_actual',{plan_actual},'prueba_hasta',p.prueba_hasta)::text",
    );
    let contexto = contexto.replace("{plan_actual}", plan_actual);
    format!("SELECT p.id,p.id_saas_empresa,p.referencia,p.monto,p.gravado,p.impuesto,p.correo,p.modo,p.id_pago,p.estado,p.meses,{contexto}
        FROM saas_pagos p JOIN saas_empresas s ON s.id=p.id_saas_empresa LEFT JOIN saas_planes plan ON plan.codigo=p.plan WHERE s.id_cuenta=?")
}

pub(super) fn pago(db: &mut Conexion, c: &Cuenta, id: u64) -> Result<Pago, Error> {
    db.exec_first::<FilaPago, _>(format!("{} AND p.id=?", sql_pago(db)), (c.id, id))?
        .map(Pago::from)
        .ok_or(Error::Prohibido)
}
pub(super) fn pago_referencia(
    db: &mut Conexion,
    c: &Cuenta,
    referencia: &str,
) -> Result<Pago, Error> {
    db.exec_first::<FilaPago, _>(format!("{} AND p.referencia=?", sql_pago(db)), (c.id, referencia))?
        .map(Pago::from)
        .ok_or(Error::Prohibido)
}
pub(super) fn historial(db: &mut Conexion, c: &Cuenta) -> Result<Vec<Pago>, Error> {
    Ok(db
        .exec::<FilaPago, _>(format!("{} ORDER BY p.id DESC LIMIT 100", sql_pago(db)), (c.id,))?
        .into_iter()
        .map(Pago::from)
        .collect())
}

pub(super) fn nuevo_pago(
    db: &mut Conexion,
    c: &Cuenta,
    solicitud: u64,
    codigo: &str,
    modo: &str,
    documento: Option<&str>,
) -> Result<u64, Error> {
    db.exec_first::<u64, _>(
        "SELECT id FROM saas_empresas WHERE id=? AND id_cuenta=? FOR UPDATE",
        (solicitud, c.id),
    )?
    .ok_or(Error::Prohibido)?;
    if let Some((id, existente, estado)) = db.exec_first::<(u64, String, String), _>(
        "SELECT id,modo,estado FROM saas_pagos WHERE id_saas_empresa=? AND estado NOT IN
         ('aplicado','rejected','canceled','prueba','cerrado_revision','cobro_en_revision','vencido','vencido_transferencia','cambiado_transferencia')
         ORDER BY id DESC LIMIT 1 FOR UPDATE", (solicitud,))?
    {
        if (existente == "transfer") == (modo == "transfer") {
            return Ok(id);
        }
        if modo != "transfer" || estado == "pagado" {
            return Err(Error::Campo("Ya tienes un pago en curso. Consulta ese intento antes de usar otro medio de pago."));
        }
        db.exec_drop("UPDATE saas_pagos SET estado='cambiado_transferencia',updated_at=CURRENT_TIMESTAMP WHERE id=?", (id,))?;
    }
    let fila=db.exec_first::<FilaPlan,_>(format!("{SQL_PLANES} WHERE codigo=? AND activo"),(codigo,))?.ok_or(Error::Campo("Selecciona un plan disponible."))?;
    let (_, meses, monto, gravado, impuesto, _, condiciones) = fila;
    if !(100..=1_000_000).contains(&monto)
        || gravado + impuesto > monto
        || !matches!(meses, 1 | 12)
    {
        return Err(Error::Servicio);
    }
    let ref_pago = secreto()?;
    Ok(insertar_id(
        db,
        "INSERT INTO saas_pagos(id_saas_empresa,referencia,plan,meses,monto,gravado,impuesto,correo,modo,documento_pagador,condiciones_plan,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",
        (
            solicitud, ref_pago, codigo, meses, monto, gravado, impuesto, &c.correo,
            modo, documento, condiciones,
        ),
    )?)
}

pub(super) fn solicitar_compra(
    db: &mut Conexion,
    c: &Cuenta,
    d: &HashMap<String, String>,
    modo: &str,
) -> Result<u64, Error> {
    db.escritura(|db| solicitar_compra_en(db, c, d, modo))
}

pub(super) fn solicitar_compra_en(
    db: &mut Conexion,
    c: &Cuenta,
    d: &HashMap<String, String>,
    modo: &str,
) -> Result<u64, Error> {
    if !c.verificada {
        return Err(Error::Prohibido);
    }
    let documento = d.get("documento").map_or("", String::as_str).trim();
    if !matches!(documento.len(), 10 | 13) || !documento.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Campo(
            "Escribe una cédula de 10 dígitos o un RUC de 13 dígitos.",
        ));
    }
    let codigo = d.get("plan").map_or("", String::as_str);
    db.exec_first::<u64,_>("SELECT id_usuario FROM saas_cuentas WHERE id_usuario=? FOR UPDATE",(c.id,))?.ok_or(Error::Prohibido)?;
    let solicitud = match db.exec_first::<u64,_>("SELECT id FROM saas_empresas WHERE id_cuenta=? AND ruc IS NULL AND id_empresa IS NULL ORDER BY id DESC LIMIT 1",(c.id,))? {
        Some(id)=>id,
        None=>insertar_id(db,"INSERT INTO saas_empresas(id_cuenta,created_at,updated_at) VALUES (?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(c.id,))?,
    };
    nuevo_pago(db,c,solicitud,codigo,modo,Some(documento))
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
    db.escritura(|db| {
        let tiene_ruc = db
            .exec_first::<bool, _>(
                "SELECT ruc IS NOT NULL FROM saas_empresas WHERE id=? AND id_cuenta=? FOR UPDATE",
                (id, c.id),
            )?
            .ok_or(Error::Prohibido)?;
        if !tiene_ruc {
            return Err(Error::Campo(
                "Completa el registro de la empresa para renovar.",
            ));
        }
        nuevo_pago(db, c, id, codigo, modo, None)
    })
}

pub(super) fn reservar_consulta(db: &mut Conexion, c: &Cuenta, id: u64) -> Result<Pago, Error> {
    db.escritura(|db| {
        let p = pago(db, c, id)?;
        if matches!(
            p.estado.as_str(),
            "aplicado" | "pagado" | "prueba" | "rejected" | "canceled"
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

pub(super) fn enlace_vencido(db: &mut Conexion, remoto: &Confirmacion) -> Result<bool, Error> {
    let Some(vence) = remoto.vence_en.as_deref().filter(|v| v.ends_with("+00:00") || v.ends_with('Z')) else {
        return Ok(false);
    };
    if remoto.url.is_some() { return Ok(false); }
    let sql = db.sql("SELECT CAST(REPLACE(LEFT(?,19),'T',' ') AS DATETIME)<=UTC_TIMESTAMP()", "SELECT CAST(? AS timestamptz)<=CURRENT_TIMESTAMP");
    Ok(db.exec_first(sql, (vence,))?.unwrap_or(false))
}

pub(super) fn nuevo_intento_payphone(db: &mut Conexion, c: &Cuenta, anterior: &Pago) -> Result<u64, Error> {
    // La misma orden cerrada produce la misma referencia al reintentar una solicitud interrumpida.
    let referencia = format!("{:x}", Sha256::digest(format!("aitrol-reintento-payphone:{}", anterior.referencia)));
    db.escritura(|db| {
        db.exec_first::<u64, _>("SELECT id FROM saas_empresas WHERE id=? AND id_cuenta=? FOR UPDATE",
            (anterior.solicitud, c.id))?.ok_or(Error::Prohibido)?;
        let (estado, transaccion): (String, Option<u64>) = db.exec_first(
            "SELECT estado,transaccion FROM saas_pagos WHERE id=? AND id_saas_empresa=? AND modo<>'transfer' AND id_pago IS NOT NULL FOR UPDATE",
            (anterior.id, anterior.solicitud),
        )?.ok_or(Error::Prohibido)?;
        let cerrado = matches!(estado.as_str(), "cerrado_revision" | "vencido")
            || (matches!(estado.as_str(), "canceled" | "rejected") && transaccion.is_some());
        if !cerrado {
            return Err(Error::Campo("PayPhone aún no ha confirmado el cierre del pago anterior."));
        }
        let (ultimo, ref_ultimo): (u64, String) = db.exec_first(
            "SELECT id,referencia FROM saas_pagos WHERE id_saas_empresa=? ORDER BY id DESC LIMIT 1",
            (anterior.solicitud,),
        )?.ok_or(Error::Prohibido)?;
        if ultimo != anterior.id {
            return if ref_ultimo == referencia {
                Ok(ultimo)
            } else {
                Err(Error::Campo("Ya existe otro intento. Abre Mis empresas para consultar el pago más reciente."))
            };
        }
        // Los importes y cupos se copian del intento cerrado, aunque se haya editado el plan.
        Ok(insertar_id(db,
            "INSERT INTO saas_pagos(id_saas_empresa,referencia,plan,meses,monto,gravado,impuesto,correo,modo,documento_pagador,condiciones_plan,created_at,updated_at)
             SELECT id_saas_empresa,?,plan,meses,monto,gravado,impuesto,correo,modo,documento_pagador,condiciones_plan,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP
             FROM saas_pagos WHERE id=?", (&referencia, anterior.id))?)
    })
}

pub(super) fn cambiar_plan(
    db: &mut Conexion,
    c: &Cuenta,
    anterior: &Pago,
    elegido: &str,
    verificado: bool,
) -> Result<bool, Error> {
    if anterior.modo == "transfer" {
        return Err(Error::Campo("Consulta tu transferencia en Mis empresas y planes."));
    }
    if elegido == anterior.codigo_plan {
        return Err(Error::Campo("Elige un plan distinto al de esta orden."));
    }
    db.escritura(|db| {
        db.exec_first::<u64, _>("SELECT id FROM saas_empresas WHERE id=? AND id_cuenta=? FOR UPDATE",
            (anterior.solicitud, c.id))?.ok_or(Error::Prohibido)?;
        let (ultimo, plan): (u64, String) = db.exec_first(
            "SELECT id,plan FROM saas_pagos WHERE id_saas_empresa=? ORDER BY id DESC LIMIT 1",
            (anterior.solicitud,),
        )?.ok_or(Error::Prohibido)?;
        if ultimo != anterior.id {
            return if plan == elegido { Ok(true) } else {
                Err(Error::Campo("Ya existe otra orden. Consulta el plan seleccionado en Mis empresas y planes."))
            };
        }
        let (estado, id_pago, transaccion, ultima, documento): (String, Option<String>, Option<u64>, u64, Option<String>) = db.exec_first(
            "SELECT estado,id_pago,transaccion,ultima_consulta,documento_pagador FROM saas_pagos WHERE id=? FOR UPDATE",
            (anterior.id,),
        )?.ok_or(Error::Prohibido)?;
        let sin_iniciar = estado == "pendiente" && id_pago.is_none() && transaccion.is_none() && ultima == 0;
        let cerrado = (verificado && matches!(estado.as_str(), "cerrado_revision" | "vencido"))
            || (matches!(estado.as_str(), "canceled" | "rejected") && id_pago.is_some());
        if !sin_iniciar && !cerrado {
            return Ok(false);
        }
        if sin_iniciar {
            db.exec_drop("UPDATE saas_pagos SET estado='vencido',updated_at=CURRENT_TIMESTAMP WHERE id=?", (anterior.id,))?;
        }
        let nuevo = nuevo_pago(db, c, anterior.solicitud, elegido, &anterior.modo, documento.as_deref())?;
        if nuevo <= anterior.id {
            return Err(Error::Campo("Hay otra orden en curso. Consulta su estado antes de cambiar de plan."));
        }
        Ok(true)
    })
}

pub(super) fn aplicar(
    db: &mut Conexion,
    c: &Cuenta,
    p: &Pago,
    confirmacion: &Confirmacion,
) -> Result<bool, Error> {
    let plazo_agotado = matches!(confirmacion.estado.as_str(), "pending" | "review")
        && enlace_vencido(db, confirmacion)?;
    db.escritura(|db| {
        let (ruc, empresa): (Option<String>, Option<u64>) = db.exec_first(
            "SELECT ruc,id_empresa FROM saas_empresas WHERE id=? AND id_cuenta=? FOR UPDATE",
            (p.solicitud,c.id),
        )?.ok_or(Error::Prohibido)?;
        let (estado,id_pago,transaccion): (String,Option<String>,Option<u64>)=db.exec_first("SELECT estado,id_pago,transaccion FROM saas_pagos WHERE id=? AND id_saas_empresa=? FOR UPDATE",(p.id,p.solicitud))?.ok_or(Error::Prohibido)?;
        if matches!(estado.as_str(),"aplicado"|"pagado"){return Ok(true);}
        if matches!(estado.as_str(),"prueba"|"rejected"|"canceled"|"cobro_en_revision"){return Ok(false);}
        if id_pago.as_ref().is_some_and(|id|id!=&confirmacion.id){return Err(Error::Servicio);}
        if matches!(estado.as_str(), "cerrado_revision" | "vencido" | "vencido_transferencia" | "cambiado_transferencia") {
            if confirmacion.estado != "paid" { return Ok(false); }
            let reemplazado = estado == "cambiado_transferencia" || db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM saas_pagos WHERE id_saas_empresa=? AND id>?)",(p.solicitud,p.id))?.unwrap_or(false);
            if reemplazado {
                db.exec_drop("UPDATE saas_pagos SET estado='cobro_en_revision',id_pago=?,transaccion=?,updated_at=CURRENT_TIMESTAMP WHERE id=?",(&confirmacion.id,confirmacion.transaccion,p.id))?;
                return Ok(false);
            }
        }
        if matches!(confirmacion.estado.as_str(), "pending" | "review")
            && (plazo_agotado || matches!(estado.as_str(), "vencido_revision" | "vencido_transferible"))
        {
            let identificada = transaccion.is_some() || confirmacion.transaccion.is_some();
            let estado = if confirmacion.sin_transaccion && !identificada {
                "vencido"
            } else if !confirmacion.conciliacion_en_curso && !identificada
                && (estado != "vencido_revision" || confirmacion.consulta_inconclusa)
            {
                "vencido_transferible"
            } else {
                "vencido_revision"
            };
            db.exec_drop("UPDATE saas_pagos SET id_pago=?,estado=?,transaccion=COALESCE(?,transaccion),updated_at=CURRENT_TIMESTAMP WHERE id=?",
                (&confirmacion.id, estado, confirmacion.transaccion, p.id))?;
            return Ok(false);
        }
        if matches!(estado.as_str(), "vencido_revision" | "vencido_transferible") && !matches!(confirmacion.estado.as_str(), "paid" | "canceled" | "rejected") {
            return Ok(false);
        }
        if confirmacion.estado!="paid"||p.modo!="live"{
            let estado=if confirmacion.estado=="paid"{"prueba"}else{&confirmacion.estado};
            db.exec_drop("UPDATE saas_pagos SET id_pago=?,estado=?,transaccion=?,updated_at=CURRENT_TIMESTAMP WHERE id=?",(&confirmacion.id,estado,confirmacion.transaccion,p.id))?;
            return Ok(false);
        }
        let tx=confirmacion.transaccion.ok_or(Error::Servicio)?;
        if ruc.is_none() && empresa.is_none() {
            db.exec_drop("UPDATE saas_pagos SET id_pago=?,transaccion=?,estado='pagado',updated_at=CURRENT_TIMESTAMP WHERE id=?",(&confirmacion.id,tx,p.id))?;
            return Ok(true);
        }
        activar_pago(db,c,p,Some(&confirmacion.id),Some(tx))?;
        Ok(true)
    })
}

pub(super) fn completar_empresa(
    db: &mut Conexion,
    c: &Cuenta,
    id: u64,
    d: &HashMap<String, String>,
) -> Result<u64, Error> {
    if !c.verificada {
        return Err(Error::Prohibido);
    }
    empresas::Registro::validar(d).map_err(|(campo, m)| Error::CampoEmpresa(campo, m))?;
    let campo = |k| d.get(k).map_or("", String::as_str).trim();
    let opcional = |k| Some(campo(k)).filter(|s| !s.is_empty());
    let ruc_nuevo = campo("ruc");
    db.escritura(|db| {
        let p=pago(db,c,id)?;
        let (empresa,usuario,ruc):(Option<u64>,Option<u64>,Option<String>)=db.exec_first("SELECT id_empresa,id_usuario_empresa,ruc FROM saas_empresas WHERE id=? AND id_cuenta=? FOR UPDATE",(p.solicitud,c.id))?.ok_or(Error::Prohibido)?;
        let (estado,modo,id_pago,tx):(String,String,Option<String>,Option<u64>)=db.exec_first("SELECT estado,modo,id_pago,transaccion FROM saas_pagos WHERE id=? AND id_saas_empresa=? FOR UPDATE",(p.id,p.solicitud))?.ok_or(Error::Prohibido)?;
        if estado=="aplicado" {return usuario.ok_or(Error::Servicio);}
        let prueba = modo == "transfer" && estado == "transferencia"
            && p.prueba_hasta.unwrap_or(0) > ahora(db)?;
        if (!prueba && (estado!="pagado" || !matches!(modo.as_str(),"live"|"transfer"))) || empresa.is_some() || ruc.is_some() {
            return Err(Error::Campo("Confirma el pago o inicia una prueba vigente antes de registrar la empresa."));
        }
        if ruc_reservado(db,ruc_nuevo)? || db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM erp_empresas WHERE ruc=?)",(ruc_nuevo,))?.unwrap_or(false) {
            return Err(Error::CampoEmpresa("ruc", "Ya existe una empresa con ese RUC. Revisa el dato para completar el registro."));
        }
        db.exec_drop("UPDATE saas_empresas SET ruc=?,razon_social=?,nombre_comercial=?,email=?,telefono=?,direccion=?,updated_at=CURRENT_TIMESTAMP WHERE id=? AND id_cuenta=?",(ruc_nuevo,campo("razon_social"),opcional("nombre_comercial"),opcional("email").unwrap_or(&c.correo),opcional("telefono"),opcional("direccion"),p.solicitud,c.id))?;
        if prueba {
            let (empresa, usuario, _) = aprovisionar_empresa(db, c, &p)?;
            db.exec_drop("UPDATE saas_empresas SET id_empresa=?,id_usuario_empresa=?,updated_at=CURRENT_TIMESTAMP WHERE id=?",
                (empresa, usuario, p.solicitud))?;
            return Ok(usuario);
        }
        if modo == "live" && (id_pago.is_none() || tx.is_none()) {
            return Err(Error::Servicio);
        }
        activar_pago(db,c,&p,id_pago.as_deref(),tx)
    })
}

fn aprovisionar_empresa(
    db: &mut Conexion,
    c: &Cuenta,
    p: &Pago,
) -> Result<(u64, u64, Option<String>), Error> {
    let texto = db.sql("CHAR", "TEXT");
    type F = (
        Option<u64>,
        Option<u64>,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let (empresa,usuario,ruc,nombre,comercial,correo,telefono,direccion,vence)=db.exec_first::<F,_>(format!("SELECT id_empresa,id_usuario_empresa,ruc,razon_social,nombre_comercial,email,telefono,direccion,CAST(vence_el AS {texto}) FROM saas_empresas WHERE id=? AND id_cuenta=? FOR UPDATE"),(p.solicitud,c.id))?.ok_or(Error::Prohibido)?;
    let (empresa, usuario) = if let (Some(empresa), Some(usuario)) = (empresa, usuario) {
        (empresa, usuario)
    } else {
        if empresa.is_some() || usuario.is_some() {
            return Err(Error::Servicio);
        }
        let (raiz_nombre, raiz_empresa, persona): (String, Option<u64>, Option<u64>) = db
            .exec_first(
                "SELECT name,id_empresa,id_persona FROM users WHERE id=? AND activo FOR UPDATE",
                (c.id,),
            )?
            .ok_or(Error::Sesion)?;
        let usuario = if raiz_empresa.is_none() {
            c.id
        } else {
            let alias = format!("empresa-{}@aitrol.invalid", secreto()?);
            let clave = hash(&secreto()?, 12)?;
            insertar_id(
                db,
                "INSERT INTO users(name,email,password,id_persona,activo,is_admin,is_admin_global,debe_cambiar_clave,created_at,updated_at) VALUES (?,?,?,?,TRUE,FALSE,FALSE,FALSE,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",
                (raiz_nombre, alias, clave, persona),
            )?
        };
        let mut datos = HashMap::from([("ruc".into(), ruc), ("razon_social".into(), nombre)]);
        for (campo, valor) in [
            ("nombre_comercial", comercial),
            ("email", correo),
            ("telefono", telefono),
            ("direccion", direccion),
        ] {
            if let Some(valor) = valor {
                datos.insert(campo.into(), valor);
            }
        }
        empresas::registrar_en(
            db,
            usuario,
            empresas::Registro::validar(&datos).map_err(|(_, m)| Error::Campo(m))?,
        )
        .map_err(|_| {
            Error::Campo(
                "La empresa requiere revisión antes de activarse.",
            )
        })?;
        let empresa = db
            .exec_first::<u64, _>("SELECT id_empresa FROM users WHERE id=?", (usuario,))?
            .ok_or(Error::Servicio)?;
        (empresa, usuario)
    };
    Ok((empresa, usuario, vence))
}

pub(super) fn activar_pago(
    db: &mut Conexion,
    c: &Cuenta,
    p: &Pago,
    id_pago: Option<&str>,
    tx: Option<u64>,
) -> Result<u64, Error> {
    let (empresa, usuario, vence) = aprovisionar_empresa(db, c, p)?;
    let (hoy, _) = fecha(db)?;
    let desde = vence.filter(|v| v > &hoy).unwrap_or(hoy);
    let sql = db.sql(
        "SELECT CAST(DATE_ADD(CAST(? AS DATE),INTERVAL ? MONTH) AS CHAR)",
        "SELECT CAST(CAST(? AS DATE)+make_interval(months=>CAST(? AS INTEGER)) AS DATE)::text",
    );
    let nuevo: String = db
        .exec_first(sql, (&desde, p.meses))?
        .ok_or(Error::Servicio)?;
    let condiciones = pago(db, c, p.id)?.condiciones.guardar();
    db.exec_drop("UPDATE saas_empresas SET id_empresa=?,id_usuario_empresa=?,vence_el=CAST(? AS DATE),updated_at=CURRENT_TIMESTAMP WHERE id=?",(empresa,usuario,&nuevo,p.solicitud))?;
    db.exec_drop("UPDATE saas_pagos SET id_pago=?,transaccion=?,estado='aplicado',aplicado_at=CURRENT_TIMESTAMP,vence_el=CAST(? AS DATE),condiciones_plan=?,updated_at=CURRENT_TIMESTAMP WHERE id=?",(id_pago,tx,nuevo,condiciones,p.id))?;
    Ok(usuario)
}
