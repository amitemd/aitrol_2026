use axum::http::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    modulos::{
        comercial::{compra, dominio::Ambito},
        configuracion::{
            administracion::{Error, bandera, entero, opcional},
            importaciones::uuid_valido,
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    persistencia::{Conexion, Consulta},
};

pub(super) const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);
const MAX_IMPORTE: u64 = 9_000_000_000_000;

pub(super) fn requerido<'a>(
    d: &'a Value,
    campo: &'static str,
    max: usize,
) -> Result<&'a str, Error> {
    opcional(&d[campo], campo, max)?.ok_or(Error::Campo(campo, "Completa este campo."))
}

pub(super) fn identificador(d: &Value, campo: &'static str) -> Result<Option<u64>, Error> {
    let v = &d[campo];
    if v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()) {
        return Ok(None);
    }
    entero(v)
        .filter(|id| *id > 0 && *id <= i64::MAX as u64)
        .map(Some)
        .ok_or(Error::Campo(campo, "Selecciona una opción válida."))
}

pub(super) fn id(d: &Value, campo: &'static str) -> Result<u64, Error> {
    identificador(d, campo)?.ok_or(Error::Campo(campo, "Selecciona una opción."))
}

fn dia<'a>(d: &'a Value, campo: &'static str, obligatorio: bool) -> Result<Option<&'a str>, Error> {
    let valor = opcional(&d[campo], campo, 10)?;
    match valor {
        Some(s) if aitrol::fiscal::fecha_iso_valida(s) => Ok(Some(s)),
        None if !obligatorio => Ok(None),
        _ => Err(Error::Campo(campo, "Indica una fecha válida.")),
    }
}

pub(super) fn importe(d: &Value, campo: &'static str) -> Result<u64, Error> {
    let v = &d[campo];
    if v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()) {
        return Ok(0);
    }
    compra::numero(Some(v), 2)
        .filter(|n| *n <= MAX_IMPORTE)
        .ok_or(Error::Campo(campo, "Indica un importe válido."))
}

fn minutos(d: &Value, campo: &'static str, min: u64, max: u64) -> Result<u64, Error> {
    entero(&d[campo])
        .filter(|n| *n >= min && *n <= max)
        .ok_or(Error::Campo(
            campo,
            "Indica una cantidad válida de minutos.",
        ))
}

pub(super) fn clave(d: &Value) -> Result<&str, Error> {
    requerido(d, "clave_operacion", 36).and_then(|v| {
        if uuid_valido(v) {
            Ok(v)
        } else {
            Err(Error::Campo(
                "clave_operacion",
                "Abre nuevamente el formulario.",
            ))
        }
    })
}

pub(super) fn huella(v: Value) -> String {
    format!("{:x}", Sha256::digest(v.to_string().as_bytes()))
}

pub(super) fn previo(
    db: &mut Conexion,
    empresa: u64,
    tabla: &str,
    clave: &str,
    huella: &str,
) -> Result<Option<u64>, Error> {
    let fila: Option<(u64, String)> = db.exec_first(
        format!("SELECT id,huella FROM {tabla} WHERE id_empresa=? AND clave_operacion=?"),
        (empresa, clave),
    )?;
    match fila {
        Some((id, h)) if h == huella => Ok(Some(id)),
        Some(_) => Err(Error::Conflicto(
            "La referencia corresponde a otra operación.",
        )),
        None => Ok(None),
    }
}

pub(super) fn evento(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto: u64,
    entidad: &str,
    id: u64,
    accion: &str,
    motivo: Option<&str>,
    datos: Value,
) -> Result<(), Error> {
    let marca = marca(db);
    db.exec_drop(&format!("INSERT INTO pr_eventos(id_empresa,id_proyecto,entidad,id_entidad,accion,motivo,datos,id_usuario,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,{marca},{marca})"),(a.empresa,proyecto,entidad,id,accion,motivo,datos.to_string(),usuario))?;
    Ok(())
}

pub(super) struct Proyecto {
    pub id: u64,
    pub codigo: String,
    pub nombre: String,
    pub descripcion: Option<String>,
    pub cliente: Option<u64>,
    pub responsable: Option<u64>,
    pub centro: u64,
    pub inicio: String,
    pub fin: Option<String>,
    pub estado: String,
}

impl Proyecto {
    pub fn json(&self) -> Value {
        json!({"id":self.id,"codigo":self.codigo,"nombre":self.nombre,"descripcion":self.descripcion,"cliente":self.cliente,"responsable":self.responsable,"centro":self.centro,"inicio":self.inicio,"fin":self.fin,"estado":self.estado})
    }
}

pub(super) fn proyecto(
    db: &mut Conexion,
    a: &Ambito,
    id: u64,
    bloquear: bool,
) -> Result<Proyecto, Error> {
    let texto = db.sql("CHAR", "TEXT");
    let lock = if bloquear { " FOR UPDATE" } else { "" };
    let (codigo,nombre,descripcion,cliente,responsable,centro,inicio,fin,estado):(String,String,Option<String>,Option<u64>,Option<u64>,u64,String,Option<String>,String)=db.exec_first(format!("SELECT codigo,nombre,descripcion,id_cliente,id_responsable,id_centro_costo,CAST(inicio AS {texto}),CAST(fin AS {texto}),estado FROM pr_proyectos WHERE id_empresa=? AND id_sucursal=? AND id=?{lock}"),(a.empresa,a.sucursal,id))?.ok_or(NO_ENCONTRADO)?;
    Ok(Proyecto {
        id,
        codigo,
        nombre,
        descripcion,
        cliente,
        responsable,
        centro,
        inicio,
        fin,
        estado,
    })
}

fn editable(p: &Proyecto) -> Result<(), Error> {
    if matches!(p.estado.as_str(), "borrador" | "activo") {
        Ok(())
    } else {
        Err(Error::Conflicto("El proyecto está cerrado o cancelado."))
    }
}

pub(super) fn activo(p: &Proyecto) -> Result<(), Error> {
    if p.estado == "activo" {
        Ok(())
    } else {
        Err(Error::Conflicto(
            "Activa el proyecto para registrar su ejecución.",
        ))
    }
}

fn referencias(
    db: &mut Conexion,
    a: &Ambito,
    cliente: Option<u64>,
    responsable: Option<u64>,
) -> Result<(), Error> {
    if let Some(cliente) = cliente {
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM erp_clientes WHERE id_empresa=? AND id=? AND activo AND deleted_at IS NULL",
                (a.empresa, cliente),
            )?
            .is_none()
        {
            return Err(Error::Campo(
                "id_cliente",
                "Selecciona un cliente activo de la empresa.",
            ));
        }
    }
    if let Some(usuario) = responsable {
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM users WHERE id_empresa=? AND id=? AND activo",
                (a.empresa, usuario),
            )?
            .is_none()
        {
            return Err(Error::Campo(
                "id_responsable",
                "Selecciona un responsable activo de la empresa.",
            ));
        }
    }
    Ok(())
}

pub(super) type Listado = (
    u64,
    String,
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    u64,
    u64,
);

pub(super) fn listado(
    db: &mut Conexion,
    a: &Ambito,
    patron: &str,
    estado: &str,
    salto: u64,
) -> Result<(u64, Vec<Listado>), Error> {
    let texto = db.sql("CHAR", "TEXT");
    let filtro = "FROM pr_proyectos p WHERE p.id_empresa=? AND p.id_sucursal=? AND (?='' OR p.estado=?) AND (LOWER(p.codigo) LIKE ? ESCAPE '!' OR LOWER(p.nombre) LIKE ? ESCAPE '!')";
    let params = (a.empresa, a.sucursal, estado, estado, patron, patron);
    let total = db
        .exec_first(format!("SELECT COUNT(*) {filtro}"), params)?
        .unwrap_or(0);
    let filas=db.exec(format!("SELECT p.id,p.codigo,p.nombre,CAST(p.inicio AS {texto}),CAST(p.fin AS {texto}),p.estado,(SELECT name FROM users WHERE id=p.id_responsable), (SELECT COUNT(*) FROM pr_tareas t WHERE t.id_empresa=p.id_empresa AND t.id_proyecto=p.id), (SELECT COUNT(*) FROM pr_tareas t WHERE t.id_empresa=p.id_empresa AND t.id_proyecto=p.id AND t.estado='completada') {filtro} ORDER BY p.id DESC LIMIT 50 OFFSET ?"),(a.empresa,a.sucursal,estado,estado,patron,patron,salto))?;
    Ok((total, filas))
}

pub(super) fn crear(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let clave = clave(d)?;
    let codigo = opcional(&d["codigo"], "codigo", 30)?
        .map(str::to_uppercase)
        .unwrap_or_else(|| format!("PRY-{}", clave[..8].to_uppercase()));
    if !codigo
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(Error::Campo(
            "codigo",
            "Usa letras, números, guiones o guiones bajos.",
        ));
    }
    let nombre = requerido(d, "nombre", 160)?;
    let descripcion = opcional(&d["descripcion"], "descripcion", 500)?;
    let inicio = dia(d, "inicio", true)?.unwrap();
    let fin = dia(d, "fin", false)?;
    if fin.is_some_and(|f| f < inicio) {
        return Err(Error::Campo(
            "fin",
            "La fecha final debe ser igual o posterior al inicio.",
        ));
    }
    let cliente = identificador(d, "id_cliente")?;
    let responsable = identificador(d, "id_responsable")?;
    let centro = identificador(d, "id_centro_costo")?;
    let huella = huella(json!([
        a.sucursal,
        codigo,
        nombre,
        descripcion,
        inicio,
        fin,
        cliente,
        responsable,
        centro
    ]));
    transaccion_empresa(db, a.empresa, |db| {
        if let Some(id) = previo(db, a.empresa, "pr_proyectos", clave, &huella)? {
            return Ok((id, false));
        }
        referencias(db, a, cliente, responsable)?;
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM pr_proyectos WHERE id_empresa=? AND codigo=?",
                (a.empresa, &codigo),
            )?
            .is_some()
        {
            return Err(Error::Campo(
                "codigo",
                "Ya existe un proyecto con este código.",
            ));
        }
        let marca = marca(db);
        let centro = if let Some(centro) = centro {
            if db.exec_first::<u64,_>("SELECT id FROM co_centros_costos WHERE id_empresa=? AND id=? AND activo AND NOT EXISTS (SELECT 1 FROM pr_proyectos p WHERE p.id_empresa=co_centros_costos.id_empresa AND p.id_centro_costo=co_centros_costos.id)",(a.empresa,centro))?.is_none(){return Err(Error::Campo("id_centro_costo","Selecciona un centro de costo activo sin proyecto asociado."));}
            centro
        } else {
            let cod = format!("PROY-{codigo}");
            if db
                .exec_first::<u64, _>(
                    "SELECT id FROM co_centros_costos WHERE id_empresa=? AND codigo=?",
                    (a.empresa, &cod),
                )?
                .is_some()
            {
                return Err(Error::Campo(
                    "id_centro_costo",
                    "Ya existe un centro con este código. Selecciónalo o modifica el código del proyecto.",
                ));
            }
            insertar_id(
                db,
                &format!(
                    "INSERT INTO co_centros_costos(id_empresa,codigo,nombre,id_usuario_creacion,created_at,updated_at) VALUES (?,?,?,?,{marca},{marca})"
                ),
                (a.empresa, &cod, nombre, usuario),
            )?
        };
        let id = insertar_id(
            db,
            &format!(
                "INSERT INTO pr_proyectos(id_empresa,id_sucursal,id_cliente,id_centro_costo,id_responsable,codigo,nombre,descripcion,inicio,fin,clave_operacion,huella,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"
            ),
            mysql::Params::Positional(vec![
                a.empresa.into(),
                a.sucursal.into(),
                cliente.into(),
                centro.into(),
                responsable.into(),
                codigo.into(),
                nombre.into(),
                descripcion.into(),
                inicio.into(),
                fin.into(),
                clave.into(),
                huella.into(),
                usuario.into(),
            ]),
        )?;
        evento(
            db,
            a,
            usuario,
            id,
            "proyecto",
            id,
            "crear",
            None,
            json!({"centro":centro}),
        )?;
        Ok((id, true))
    })
}

pub(super) fn actualizar(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let nombre = requerido(d, "nombre", 160)?;
    let descripcion = opcional(&d["descripcion"], "descripcion", 500)?;
    let inicio = dia(d, "inicio", true)?.unwrap();
    let fin = dia(d, "fin", false)?;
    if fin.is_some_and(|f| f < inicio) {
        return Err(Error::Campo(
            "fin",
            "La fecha final debe ser igual o posterior al inicio.",
        ));
    }
    let cliente = identificador(d, "id_cliente")?;
    let responsable = identificador(d, "id_responsable")?;
    transaccion_empresa(db, a.empresa, |db| {
        let p = proyecto(db, a, id, true)?;
        editable(&p)?;
        referencias(db, a, cliente, responsable)?;
        if db.exec_first::<u64,_>("SELECT id FROM pr_tareas WHERE id_empresa=? AND id_proyecto=? AND (inicio<? OR (?<>'' AND fin>CAST(NULLIF(?,'') AS DATE))) LIMIT 1",(a.empresa,id,inicio,fin.unwrap_or(""),fin.unwrap_or("")))?.is_some(){return Err(Error::Campo("inicio","Las fechas deben incluir todas las tareas existentes."));}
        if cliente!=p.cliente&&db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND id_proyecto=? AND modulo='ventas' LIMIT 1",(a.empresa,id))?.is_some(){return Err(Error::Conflicto("El proyecto ya tiene documentos de venta vinculados."));}
        if p.nombre == nombre
            && p.descripcion.as_deref() == descripcion
            && p.inicio == inicio
            && p.fin.as_deref() == fin
            && p.cliente == cliente
            && p.responsable == responsable
        {
            return Ok(());
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE pr_proyectos SET nombre=?,descripcion=?,inicio=?,fin=?,id_cliente=?,id_responsable=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(nombre,descripcion,inicio,fin,cliente,responsable,a.empresa,id))?;
        evento(
            db,
            a,
            usuario,
            id,
            "proyecto",
            id,
            "actualizar",
            None,
            json!({"anterior":p.json()}),
        )
    })
}

pub(super) fn cambiar_estado(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let destino = requerido(d, "estado", 20)?;
    let motivo = requerido(d, "motivo", 250)?;
    transaccion_empresa(db, a.empresa, |db| {
        let p = proyecto(db, a, id, true)?;
        if p.estado == destino {
            return Ok(());
        }
        match (p.estado.as_str(),destino){
            ("borrador"|"cerrado","activo")=>{},
            ("activo","cerrado")=>{
                if db.exec_first::<u64,_>("SELECT id FROM pr_tareas WHERE id_empresa=? AND id_proyecto=? AND estado NOT IN ('completada','cancelada') LIMIT 1",(a.empresa,id))?.is_some(){return Err(Error::Conflicto("Completa o cancela las tareas pendientes."));}
                if db.exec_first::<u64,_>("SELECT id FROM pr_tiempos WHERE id_empresa=? AND id_proyecto=? AND estado='pendiente' LIMIT 1",(a.empresa,id))?.is_some(){return Err(Error::Conflicto("Resuelve los registros de tiempo pendientes."));}
                if compromisos(db,a,id,"9999-12-31")?.1>0||db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND id_proyecto=? AND tipo='ordenes-compra' AND anulado_at IS NULL AND estado_aprobacion='pendiente' LIMIT 1",(a.empresa,id))?.is_some(){return Err(Error::Conflicto("Revisa las órdenes de compra abiertas del proyecto."));}
            },
            ("borrador"|"activo","cancelado")=>{
                if db.exec_first::<u64,_>("SELECT id FROM co_lineas WHERE id_empresa=? AND id_centro_costo=? LIMIT 1",(a.empresa,p.centro))?.is_some()||db.exec_first::<u64,_>("SELECT id FROM com_documentos WHERE id_empresa=? AND id_proyecto=? AND anulado_at IS NULL LIMIT 1",(a.empresa,id))?.is_some()||db.exec_first::<u64,_>("SELECT id FROM pr_tiempos WHERE id_empresa=? AND id_proyecto=? AND estado IN ('pendiente','aprobado') LIMIT 1",(a.empresa,id))?.is_some(){return Err(Error::Conflicto("El proyecto tiene movimientos o tiempos vigentes. Revisa su ejecución antes de cancelar."));}
            },
            _=>return Err(Error::Campo("estado","Selecciona una transición válida.")),
        }
        let marca = marca(db);
        db.exec_drop(
            &format!(
                "UPDATE pr_proyectos SET estado=?,updated_at={marca} WHERE id_empresa=? AND id=?"
            ),
            (destino, a.empresa, id),
        )?;
        evento(
            db,
            a,
            usuario,
            id,
            "proyecto",
            id,
            "estado",
            Some(motivo),
            json!({"anterior":p.estado,"nuevo":destino}),
        )
    })
}

pub(super) type Recurso = (u64, u64, String, u64, u64, u64, bool);
pub(super) fn recursos(db: &mut Conexion, a: &Ambito, id: u64) -> Result<Vec<Recurso>, Error> {
    Ok(db.exec("SELECT r.id,r.id_empleado,e.nombre,r.costo_hora,r.tarifa_hora,r.minutos_dia,r.activo FROM pr_recursos r JOIN rh_empleados e ON e.id_empresa=r.id_empresa AND e.id_sucursal=r.id_sucursal AND e.id=r.id_empleado WHERE r.id_empresa=? AND r.id_proyecto=? ORDER BY e.nombre,r.id",(a.empresa,id))?)
}

pub(super) fn recurso(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let empleado = id(d, "id_empleado")?;
    let costo = importe(d, "costo_hora")?;
    let tarifa = importe(d, "tarifa_hora")?;
    let capacidad = minutos(d, "minutos_dia", 1, 1440)?;
    let vigente = bandera(&d["activo"]).unwrap_or(true);
    transaccion_empresa(db, a.empresa, |db| {
        let p = proyecto(db, a, proyecto_id, true)?;
        editable(&p)?;
        let (hoy, _) = fecha(db)?;
        if vigente&&db.exec_first::<u64,_>("SELECT id FROM rh_empleados WHERE id_empresa=? AND id_sucursal=? AND id=? AND (ingreso IS NULL OR ingreso<=?) AND (salida IS NULL OR salida>=?)",(a.empresa,a.sucursal,empleado,&hoy,&hoy))?.is_none(){return Err(Error::Campo("id_empleado","Selecciona un empleado vigente de la sucursal."));}
        let anterior:Option<(u64,u64,u64,u64,bool)>=db.exec_first("SELECT id,costo_hora,tarifa_hora,minutos_dia,activo FROM pr_recursos WHERE id_empresa=? AND id_proyecto=? AND id_empleado=?",(a.empresa,proyecto_id,empleado))?;
        let marca = marca(db);
        let (id, nuevo) = if let Some((id, c, t, m, ac)) = anterior {
            if (c, t, m, ac) == (costo, tarifa, capacidad, vigente) {
                return Ok((id, false));
            }
            if !vigente&&db.exec_first::<u64,_>("SELECT id FROM pr_tareas WHERE id_empresa=? AND id_proyecto=? AND id_recurso=? AND estado NOT IN ('completada','cancelada') LIMIT 1",(a.empresa,proyecto_id,id))?.is_some(){return Err(Error::Conflicto("Reasigna las tareas pendientes antes de desactivar el recurso."));}
            db.exec_drop(&format!("UPDATE pr_recursos SET costo_hora=?,tarifa_hora=?,minutos_dia=?,activo=?,updated_at={marca} WHERE id_empresa=? AND id=?"),(costo,tarifa,capacidad,vigente,a.empresa,id))?;
            (id, false)
        } else {
            if !vigente {
                return Err(Error::Campo(
                    "activo",
                    "El nuevo recurso debe estar activo.",
                ));
            }
            let id = insertar_id(
                db,
                &format!(
                    "INSERT INTO pr_recursos(id_empresa,id_sucursal,id_proyecto,id_empleado,costo_hora,tarifa_hora,minutos_dia,activo,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,{marca},{marca})"
                ),
                (
                    a.empresa,
                    a.sucursal,
                    proyecto_id,
                    empleado,
                    costo,
                    tarifa,
                    capacidad,
                    vigente,
                    usuario,
                ),
            )?;
            (id, true)
        };
        evento(
            db,
            a,
            usuario,
            proyecto_id,
            "recurso",
            id,
            if nuevo { "asignar" } else { "actualizar" },
            None,
            json!({"costo_hora":costo,"tarifa_hora":tarifa,"minutos_dia":capacidad,"activo":vigente,"anterior":anterior}),
        )?;
        Ok((id, nuevo))
    })
}

pub(super) type Presupuesto = (
    u64,
    u64,
    u64,
    u64,
    u64,
    u64,
    u64,
    String,
    Option<String>,
    Option<String>,
);
pub(super) fn presupuestos(
    db: &mut Conexion,
    a: &Ambito,
    id: u64,
) -> Result<Vec<Presupuesto>, Error> {
    let texto = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT id,version,ingresos,materiales,mano_obra,servicios,otros,estado,observacion,CAST(aprobado_at AS {texto}) FROM pr_presupuestos WHERE id_empresa=? AND id_proyecto=? ORDER BY version DESC LIMIT 100"),(a.empresa,id))?)
}

pub(super) fn presupuesto(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let clave = clave(d)?;
    let ingresos = importe(d, "ingresos")?;
    let materiales = importe(d, "materiales")?;
    let mano_obra = importe(d, "mano_obra")?;
    let servicios = importe(d, "servicios")?;
    let otros = importe(d, "otros")?;
    let nota = opcional(&d["observacion"], "observacion", 500)?;
    let huella = huella(json!([
        proyecto_id,
        ingresos,
        materiales,
        mano_obra,
        servicios,
        otros,
        nota
    ]));
    transaccion_empresa(db, a.empresa, |db| {
        let p = proyecto(db, a, proyecto_id, true)?;
        if let Some(id) = previo(db, a.empresa, "pr_presupuestos", clave, &huella)? {
            return Ok((id, false));
        }
        editable(&p)?;
        if db.exec_first::<u64,_>("SELECT id FROM pr_presupuestos WHERE id_empresa=? AND id_proyecto=? AND estado='borrador'",(a.empresa,proyecto_id))?.is_some(){return Err(Error::Conflicto("Aprueba o descarta el presupuesto pendiente antes de crear otra versión."));}
        let version:u64=db.exec_first("SELECT COALESCE(MAX(version),0)+1 FROM pr_presupuestos WHERE id_empresa=? AND id_proyecto=?",(a.empresa,proyecto_id))?.ok_or(Error::Base)?;
        let marca = marca(db);
        let id = insertar_id(
            db,
            &format!(
                "INSERT INTO pr_presupuestos(id_empresa,id_proyecto,version,ingresos,materiales,mano_obra,servicios,otros,observacion,clave_operacion,huella,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"
            ),
            (
                a.empresa,
                proyecto_id,
                version,
                ingresos,
                materiales,
                mano_obra,
                servicios,
                otros,
                nota,
                clave,
                &huella,
                usuario,
            ),
        )?;
        evento(
            db,
            a,
            usuario,
            proyecto_id,
            "presupuesto",
            id,
            "crear",
            None,
            json!({"version":version}),
        )?;
        Ok((id, true))
    })
}

pub(super) fn revisar_presupuesto(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let accion = requerido(d, "accion", 20)?;
    let estado = match accion {
        "aprobar" => "aprobado",
        "descartar" => "descartado",
        _ => return Err(Error::Campo("accion", "Selecciona una decisión válida.")),
    };
    let motivo = requerido(d, "motivo", 250)?;
    transaccion_empresa(db, a.empresa, |db| {
        let p = proyecto(db, a, proyecto_id, true)?;
        editable(&p)?;
        let anterior:String=db.exec_first("SELECT estado FROM pr_presupuestos WHERE id_empresa=? AND id_proyecto=? AND id=? FOR UPDATE",(a.empresa,proyecto_id,id))?.ok_or(NO_ENCONTRADO)?;
        if anterior == estado {
            return Ok(());
        }
        if anterior != "borrador" {
            return Err(Error::Conflicto("La versión ya fue resuelta."));
        }
        let marca = marca(db);
        if accion == "aprobar" {
            db.exec_drop(&format!("UPDATE pr_presupuestos SET estado='sustituido',updated_at={marca} WHERE id_empresa=? AND id_proyecto=? AND estado='aprobado'"),(a.empresa,proyecto_id))?;
            db.exec_drop(&format!("UPDATE pr_presupuestos SET estado='aprobado',aprobado_por=?,aprobado_at={marca},updated_at={marca} WHERE id_empresa=? AND id=?"),(usuario,a.empresa,id))?;
        } else {
            db.exec_drop(&format!("UPDATE pr_presupuestos SET estado='descartado',updated_at={marca} WHERE id_empresa=? AND id=?"),(a.empresa,id))?;
        }
        evento(
            db,
            a,
            usuario,
            proyecto_id,
            "presupuesto",
            id,
            accion,
            Some(motivo),
            json!({"anterior":anterior,"nuevo":estado}),
        )
    })
}

pub(super) type Tarea = (
    u64,
    String,
    Option<String>,
    String,
    String,
    u64,
    u64,
    String,
    Option<u64>,
    Option<String>,
    Option<u64>,
);
pub(super) fn tareas(db: &mut Conexion, a: &Ambito, id: u64) -> Result<Vec<Tarea>, Error> {
    let t = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT t.id,t.nombre,t.descripcion,CAST(t.inicio AS {t}),CAST(t.fin AS {t}),t.minutos_previstos,t.avance,t.estado,t.id_recurso,e.nombre,t.id_predecesora FROM pr_tareas t LEFT JOIN pr_recursos r ON r.id_empresa=t.id_empresa AND r.id_proyecto=t.id_proyecto AND r.id=t.id_recurso LEFT JOIN rh_empleados e ON e.id_empresa=r.id_empresa AND e.id=r.id_empleado WHERE t.id_empresa=? AND t.id_proyecto=? ORDER BY t.inicio,t.id"),(a.empresa,id))?)
}

fn validar_tarea(
    db: &mut Conexion,
    a: &Ambito,
    p: &Proyecto,
    inicio: &str,
    fin: &str,
    recurso: Option<u64>,
    predecesora: Option<u64>,
    tarea: Option<u64>,
) -> Result<(), Error> {
    if inicio < p.inicio.as_str() || fin < inicio || p.fin.as_deref().is_some_and(|f| fin > f) {
        return Err(Error::Campo(
            "fin",
            "Las fechas deben estar dentro del plazo del proyecto.",
        ));
    }
    if let Some(recurso) = recurso {
        if db.exec_first::<u64,_>("SELECT id FROM pr_recursos WHERE id_empresa=? AND id_proyecto=? AND id=? AND activo",(a.empresa,p.id,recurso))?.is_none(){return Err(Error::Campo("id_recurso","Selecciona un recurso activo del proyecto."));}
    }
    if let Some(anterior) = predecesora {
        let texto = db.sql("CHAR", "TEXT");
        let (termina,estado):(String,String)=db.exec_first(format!("SELECT CAST(fin AS {texto}),estado FROM pr_tareas WHERE id_empresa=? AND id_proyecto=? AND id=?"),(a.empresa,p.id,anterior))?.ok_or(Error::Campo("id_predecesora","Selecciona una tarea del proyecto."))?;
        if termina.as_str() > inicio || estado == "cancelada" {
            return Err(Error::Campo(
                "id_predecesora",
                "La tarea previa debe terminar antes del inicio y estar vigente.",
            ));
        }
        let mut siguiente = Some(anterior);
        let mut visitadas = std::collections::HashSet::new();
        while let Some(id) = siguiente {
            if Some(id) == tarea || !visitadas.insert(id) {
                return Err(Error::Campo(
                    "id_predecesora",
                    "Las dependencias de tareas forman un ciclo.",
                ));
            }
            siguiente=db.exec_first::<u64,_>("SELECT id_predecesora FROM pr_tareas WHERE id_empresa=? AND id_proyecto=? AND id=? AND id_predecesora IS NOT NULL",(a.empresa,p.id,id))?;
        }
    }
    if let Some(tarea) = tarea {
        if db.exec_first::<u64,_>("SELECT id FROM pr_tareas WHERE id_empresa=? AND id_proyecto=? AND id_predecesora=? AND inicio<? AND estado<>'cancelada' LIMIT 1",(a.empresa,p.id,tarea,fin))?.is_some(){return Err(Error::Campo("fin","La fecha final supera el inicio de una tarea dependiente."));}
        if db.exec_first::<u64,_>("SELECT id FROM pr_tiempos WHERE id_empresa=? AND id_proyecto=? AND id_tarea=? AND estado IN ('pendiente','aprobado') AND (fecha<? OR fecha>?) LIMIT 1",(a.empresa,p.id,tarea,inicio,fin))?.is_some(){return Err(Error::Campo("inicio","Las fechas deben incluir las horas registradas."));}
    }
    Ok(())
}

pub(super) fn crear_tarea(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let nombre = requerido(d, "nombre", 160)?;
    let nota = opcional(&d["descripcion"], "descripcion", 500)?;
    let inicio = dia(d, "inicio", true)?.unwrap();
    let fin = dia(d, "fin", true)?.unwrap();
    let recurso = identificador(d, "id_recurso")?;
    let anterior = identificador(d, "id_predecesora")?;
    let previstos = minutos(d, "minutos_previstos", 0, 10_000_000)?;
    let clave = clave(d)?;
    let huella = huella(json!([
        proyecto_id,
        nombre,
        nota,
        inicio,
        fin,
        recurso,
        anterior,
        previstos
    ]));
    transaccion_empresa(db, a.empresa, |db| {
        let p = proyecto(db, a, proyecto_id, true)?;
        if let Some(id) = previo(db, a.empresa, "pr_tareas", clave, &huella)? {
            return Ok((id, false));
        }
        editable(&p)?;
        validar_tarea(db, a, &p, inicio, fin, recurso, anterior, None)?;
        let marca = marca(db);
        let id = insertar_id(
            db,
            &format!(
                "INSERT INTO pr_tareas(id_empresa,id_proyecto,nombre,descripcion,inicio,fin,id_recurso,id_predecesora,minutos_previstos,clave_operacion,huella,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"
            ),
            (
                a.empresa,
                proyecto_id,
                nombre,
                nota,
                inicio,
                fin,
                recurso,
                anterior,
                previstos,
                clave,
                &huella,
                usuario,
            ),
        )?;
        evento(
            db,
            a,
            usuario,
            proyecto_id,
            "tarea",
            id,
            "crear",
            None,
            json!({"nombre":nombre,"recurso":recurso,"predecesora":anterior}),
        )?;
        Ok((id, true))
    })
}

pub(super) fn actualizar_tarea(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let nombre = requerido(d, "nombre", 160)?;
    let nota = opcional(&d["descripcion"], "descripcion", 500)?;
    let inicio = dia(d, "inicio", true)?.unwrap();
    let fin = dia(d, "fin", true)?.unwrap();
    let recurso = identificador(d, "id_recurso")?;
    let anterior = identificador(d, "id_predecesora")?;
    let previstos = minutos(d, "minutos_previstos", 0, 10_000_000)?;
    transaccion_empresa(db, a.empresa, |db| {
        let p = proyecto(db, a, proyecto_id, true)?;
        editable(&p)?;
        let t = tareas(db, a, proyecto_id)?
            .into_iter()
            .find(|t| t.0 == id)
            .ok_or(NO_ENCONTRADO)?;
        if !matches!(t.7.as_str(), "pendiente" | "en_curso") {
            return Err(Error::Conflicto("La tarea ya está cerrada."));
        }
        validar_tarea(db, a, &p, inicio, fin, recurso, anterior, Some(id))?;
        if t.1 == nombre
            && t.2.as_deref() == nota
            && t.3 == inicio
            && t.4 == fin
            && t.5 == previstos
            && t.8 == recurso
            && t.10 == anterior
        {
            return Ok(());
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE pr_tareas SET nombre=?,descripcion=?,inicio=?,fin=?,id_recurso=?,id_predecesora=?,minutos_previstos=?,updated_at={marca} WHERE id_empresa=? AND id_proyecto=? AND id=?"),(nombre,nota,inicio,fin,recurso,anterior,previstos,a.empresa,proyecto_id,id))?;
        evento(
            db,
            a,
            usuario,
            proyecto_id,
            "tarea",
            id,
            "actualizar",
            None,
            json!({"anterior":t}),
        )
    })
}

pub(super) fn estado_tarea(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let destino = requerido(d, "estado", 20)?;
    let avance = minutos(d, "avance", 0, 100)?;
    let motivo = requerido(d, "motivo", 250)?;
    if (destino == "completada") != (avance == 100)
        || (destino == "pendiente" || destino == "cancelada") && avance != 0
    {
        return Err(Error::Campo(
            "avance",
            "El avance debe corresponder al estado seleccionado.",
        ));
    }
    transaccion_empresa(db, a.empresa, |db| {
        let p = proyecto(db, a, proyecto_id, true)?;
        editable(&p)?;
        let (estado,progreso,anterior):(String,u64,Option<u64>)=db.exec_first("SELECT estado,avance,id_predecesora FROM pr_tareas WHERE id_empresa=? AND id_proyecto=? AND id=? FOR UPDATE",(a.empresa,proyecto_id,id))?.ok_or(NO_ENCONTRADO)?;
        if estado == destino && progreso == avance {
            return Ok(());
        }
        match (estado.as_str(), destino) {
            ("pendiente" | "en_curso", "en_curso" | "completada") => {
                activo(&p)?;
                if let Some(anterior) = anterior {
                    if db.exec_first::<u64,_>("SELECT id FROM pr_tareas WHERE id_empresa=? AND id_proyecto=? AND id=? AND estado='completada'",(a.empresa,proyecto_id,anterior))?.is_none(){return Err(Error::Conflicto("Completa la tarea predecesora primero."));}
                }
            }
            ("pendiente" | "en_curso", "cancelada") => {
                if db.exec_first::<u64,_>("SELECT id FROM pr_tareas WHERE id_empresa=? AND id_proyecto=? AND id_predecesora=? AND estado<>'cancelada' LIMIT 1",(a.empresa,proyecto_id,id))?.is_some(){return Err(Error::Conflicto("Revisa las tareas que dependen de esta actividad."));}
                if db.exec_first::<u64,_>("SELECT id FROM pr_tiempos WHERE id_empresa=? AND id_proyecto=? AND id_tarea=? AND estado IN ('pendiente','aprobado') LIMIT 1",(a.empresa,proyecto_id,id))?.is_some(){return Err(Error::Conflicto("La tarea tiene registros de tiempo vigentes."));}
            }
            _ => return Err(Error::Campo("estado", "Selecciona una transición válida.")),
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE pr_tareas SET estado=?,avance=?,updated_at={marca} WHERE id_empresa=? AND id_proyecto=? AND id=?"),(destino,avance,a.empresa,proyecto_id,id))?;
        evento(
            db,
            a,
            usuario,
            proyecto_id,
            "tarea",
            id,
            "estado",
            Some(motivo),
            json!({"anterior":estado,"avance_anterior":progreso,"nuevo":destino,"avance":avance}),
        )
    })
}

pub(super) type Tiempo = (
    u64,
    u64,
    String,
    u64,
    String,
    String,
    u64,
    u64,
    u64,
    String,
    bool,
    u64,
);
pub(super) fn tiempos(db: &mut Conexion, a: &Ambito, id: u64) -> Result<Vec<Tiempo>, Error> {
    let t = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT h.id,t.id,t.nombre,r.id,e.nombre,CAST(h.fecha AS {t}),h.minutos,h.costo,h.importe_facturable,h.estado,h.facturable,h.costo_hora FROM pr_tiempos h JOIN pr_tareas t ON t.id_empresa=h.id_empresa AND t.id_proyecto=h.id_proyecto AND t.id=h.id_tarea JOIN pr_recursos r ON r.id_empresa=h.id_empresa AND r.id_proyecto=h.id_proyecto AND r.id=h.id_recurso JOIN rh_empleados e ON e.id_empresa=r.id_empresa AND e.id=r.id_empleado WHERE h.id_empresa=? AND h.id_proyecto=? ORDER BY h.fecha DESC,h.id DESC LIMIT 200"),(a.empresa,id))?)
}

pub(super) fn registrar_tiempo(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    d: &Value,
) -> Result<(u64, bool), Error> {
    let tarea = id(d, "id_tarea")?;
    let recurso = id(d, "id_recurso")?;
    let dia = dia(d, "fecha", true)?.unwrap();
    let duracion = minutos(d, "minutos", 1, 1440)?;
    let nota = requerido(d, "descripcion", 500)?;
    let facturable = bandera(&d["facturable"]).unwrap_or(false);
    let clave = clave(d)?;
    let huella = huella(json!([
        proyecto_id,
        tarea,
        recurso,
        dia,
        duracion,
        nota,
        facturable
    ]));
    transaccion_empresa(db, a.empresa, |db| {
        let p = proyecto(db, a, proyecto_id, true)?;
        if let Some(id) = previo(db, a.empresa, "pr_tiempos", clave, &huella)? {
            return Ok((id, false));
        }
        activo(&p)?;
        let (hoy, _) = fecha(db)?;
        if dia > hoy.as_str() {
            return Err(Error::Campo("fecha", "Registra las horas ya trabajadas."));
        }
        let t = db.sql("CHAR", "TEXT");
        let (estado,inicio,fin):(String,String,String)=db.exec_first(format!("SELECT estado,CAST(inicio AS {t}),CAST(fin AS {t}) FROM pr_tareas WHERE id_empresa=? AND id_proyecto=? AND id=?"),(a.empresa,proyecto_id,tarea))?.ok_or(Error::Campo("id_tarea","Selecciona una tarea del proyecto."))?;
        if !matches!(estado.as_str(), "en_curso" | "completada")
            || dia < inicio.as_str()
            || dia > fin.as_str()
        {
            return Err(Error::Campo(
                "id_tarea",
                "Registra horas dentro del plazo de una tarea iniciada.",
            ));
        }
        let (empleado,costo,tarifa,capacidad):(u64,u64,u64,u64)=db.exec_first("SELECT r.id_empleado,r.costo_hora,r.tarifa_hora,r.minutos_dia FROM pr_recursos r JOIN rh_empleados e ON e.id_empresa=r.id_empresa AND e.id_sucursal=r.id_sucursal AND e.id=r.id_empleado WHERE r.id_empresa=? AND r.id_proyecto=? AND r.id=? AND r.activo AND (e.ingreso IS NULL OR e.ingreso<=?) AND (e.salida IS NULL OR e.salida>=?)",(a.empresa,proyecto_id,recurso,dia,dia))?.ok_or(Error::Campo("id_recurso","Selecciona un recurso vigente en la fecha."))?;
        let (total,local):(u64,u64)=db.exec_first("SELECT COALESCE(SUM(h.minutos),0),COALESCE(SUM(CASE WHEN h.id_recurso=? THEN h.minutos ELSE 0 END),0) FROM pr_tiempos h JOIN pr_recursos r ON r.id_empresa=h.id_empresa AND r.id_proyecto=h.id_proyecto AND r.id=h.id_recurso WHERE h.id_empresa=? AND r.id_empleado=? AND h.fecha=? AND h.estado IN ('pendiente','aprobado')",(recurso,a.empresa,empleado,dia))?.ok_or(Error::Base)?;
        if total + duracion > 1440 || local + duracion > capacidad {
            return Err(Error::Campo(
                "minutos",
                "La duración supera la capacidad diaria del recurso.",
            ));
        }
        let valor = (u128::from(costo) * u128::from(duracion) + 30) / 60;
        let facturar = if facturable {
            (u128::from(tarifa) * u128::from(duracion) + 30) / 60
        } else {
            0
        };
        let valor = u64::try_from(valor)
            .ok()
            .filter(|v| *v <= MAX_IMPORTE)
            .ok_or(Error::Campo(
                "minutos",
                "El costo del tiempo supera el límite.",
            ))?;
        let facturar = u64::try_from(facturar)
            .ok()
            .filter(|v| *v <= MAX_IMPORTE)
            .ok_or(Error::Campo(
                "minutos",
                "El valor facturable supera el límite.",
            ))?;
        let marca = marca(db);
        let id = insertar_id(
            db,
            &format!(
                "INSERT INTO pr_tiempos(id_empresa,id_proyecto,id_tarea,id_recurso,fecha,minutos,costo_hora,tarifa_hora,costo,facturable,importe_facturable,descripcion,clave_operacion,huella,creado_por,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"
            ),
            mysql::Params::Positional(vec![
                a.empresa.into(),
                proyecto_id.into(),
                tarea.into(),
                recurso.into(),
                dia.into(),
                duracion.into(),
                costo.into(),
                tarifa.into(),
                valor.into(),
                facturable.into(),
                facturar.into(),
                nota.into(),
                clave.into(),
                huella.into(),
                usuario.into(),
            ]),
        )?;
        evento(
            db,
            a,
            usuario,
            proyecto_id,
            "tiempo",
            id,
            "registrar",
            None,
            json!({"minutos":duracion,"costo":valor,"facturable":facturar}),
        )?;
        Ok((id, true))
    })
}

pub(super) struct Resumen {
    pub ingresos: i64,
    pub costos: i64,
    pub utilidad: i64,
    pub horas: u64,
    pub costo_estimado: u64,
    pub facturable: u64,
    pub presupuesto_ingresos: u64,
    pub presupuesto_costos: u64,
    pub compromiso: u64,
    pub ordenes_pendientes: u64,
}

impl Resumen {
    pub fn json(&self) -> Value {
        json!({"ingresos":self.ingresos,"costos":self.costos,"utilidad":self.utilidad,"minutos_aprobados":self.horas,"costo_estimado":self.costo_estimado,"facturable":self.facturable,"presupuesto_ingresos":self.presupuesto_ingresos,"presupuesto_costos":self.presupuesto_costos,"compromiso":self.compromiso,"ordenes_pendientes":self.ordenes_pendientes})
    }
}

pub(super) fn resumen(
    db: &mut Conexion,
    a: &Ambito,
    p: &Proyecto,
    hasta: &str,
) -> Result<Resumen, Error> {
    let (ingresos,costos):(i64,i64)=db.exec_first("SELECT COALESCE(SUM(CASE WHEN c.clase='ingreso' THEN l.haber-l.debe ELSE 0 END),0),COALESCE(SUM(CASE WHEN c.clase='gasto' THEN l.debe-l.haber ELSE 0 END),0) FROM co_lineas l JOIN co_asientos s ON s.id_empresa=l.id_empresa AND s.id=l.id_asiento JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta WHERE l.id_empresa=? AND l.id_centro_costo=? AND s.fecha>=? AND s.fecha<=?",(a.empresa,p.centro,&p.inicio,hasta))?.ok_or(Error::Base)?;
    let (horas,costo_estimado,facturable):(u64,u64,u64)=db.exec_first("SELECT COALESCE(SUM(minutos),0),COALESCE(SUM(costo),0),COALESCE(SUM(importe_facturable),0) FROM pr_tiempos WHERE id_empresa=? AND id_proyecto=? AND estado='aprobado' AND fecha<=?",(a.empresa,p.id,hasta))?.ok_or(Error::Base)?;
    let (presupuesto_ingresos,presupuesto_costos):(u64,u64)=db.exec_first("SELECT ingresos,materiales+mano_obra+servicios+otros FROM pr_presupuestos WHERE id_empresa=? AND id_proyecto=? AND estado='aprobado' ORDER BY version DESC LIMIT 1",(a.empresa,p.id))?.unwrap_or_default();
    let (compromiso, ordenes_pendientes) = compromisos(db, a, p.id, hasta)?;
    Ok(Resumen {
        ingresos,
        costos,
        utilidad: ingresos - costos,
        horas,
        costo_estimado,
        facturable,
        presupuesto_ingresos,
        presupuesto_costos,
        compromiso,
        ordenes_pendientes,
    })
}

fn compromisos(db: &mut Conexion, a: &Ambito, id: u64, hasta: &str) -> Result<(u64, u64), Error> {
    let filas:Vec<(u64,u64,u64,u64)>=db.exec("SELECT o.id,l.cantidad,l.subtotal,COALESCE(SUM(CASE WHEN f.id IS NOT NULL THEN fl.cantidad ELSE 0 END),0) FROM com_documentos o JOIN com_lineas l ON l.id_empresa=o.id_empresa AND l.id_documento=o.id LEFT JOIN com_lineas fl ON fl.id_empresa=l.id_empresa AND fl.id_linea_orden=l.id LEFT JOIN com_documentos f ON f.id_empresa=fl.id_empresa AND f.id=fl.id_documento AND f.modulo='compras' AND f.tipo='documentos' AND f.anulado_at IS NULL AND f.fecha<=? WHERE o.id_empresa=? AND o.id_proyecto=? AND o.modulo='compras' AND o.tipo='ordenes-compra' AND o.anulado_at IS NULL AND (o.estado_aprobacion IS NULL OR o.estado_aprobacion='aprobada') AND o.fecha<=? GROUP BY o.id,l.id,l.cantidad,l.subtotal",(hasta,a.empresa,id,hasta))?;
    let mut pendientes = std::collections::BTreeSet::new();
    let mut total = 0u64;
    for (orden, ordenada, base, facturada) in filas {
        if ordenada == 0 || facturada >= ordenada {
            continue;
        }
        pendientes.insert(orden);
        let restante = ordenada - facturada;
        let prorrateado = (u128::from(base) * u128::from(restante) + u128::from(ordenada / 2))
            / u128::from(ordenada);
        total = total
            .checked_add(u64::try_from(prorrateado).map_err(|_| Error::Base)?)
            .ok_or(Error::Base)?;
    }
    Ok((total, pendientes.len() as u64))
}

pub(super) type Documento = (u64, String, String, String, String, u64, u64, bool);
pub(super) fn documentos(db: &mut Conexion, a: &Ambito, id: u64) -> Result<Vec<Documento>, Error> {
    let t = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT id,modulo,tipo,numero,CAST(fecha AS {t}),subtotal,total,anulado_at IS NOT NULL FROM com_documentos WHERE id_empresa=? AND id_proyecto=? ORDER BY fecha DESC,id DESC LIMIT 200"),(a.empresa,id))?)
}

pub(super) type Evento = (String, u64, String, Option<String>, String, String);
pub(super) fn eventos(db: &mut Conexion, a: &Ambito, id: u64) -> Result<Vec<Evento>, Error> {
    let t = db.sql("CHAR", "TEXT");
    Ok(db.exec(format!("SELECT p.entidad,p.id_entidad,p.accion,p.motivo,u.name,CAST(p.created_at AS {t}) FROM pr_eventos p JOIN users u ON u.id=p.id_usuario WHERE p.id_empresa=? AND p.id_proyecto=? ORDER BY p.id DESC LIMIT 100"),(a.empresa,id))?)
}

pub(super) fn opciones(
    db: &mut Conexion,
    a: &Ambito,
    catalogo: &str,
    patron: &str,
    salto: u64,
) -> Result<Vec<(u64, String)>, Error> {
    let sql = match catalogo {
        "clientes" => {
            "SELECT c.id,CONCAT(p.identificacion,' · ',p.nombre) FROM erp_clientes c JOIN personas p ON p.id=c.id_persona WHERE c.id_empresa=? AND c.activo AND c.deleted_at IS NULL AND (LOWER(p.nombre) LIKE ? ESCAPE '!' OR LOWER(p.identificacion) LIKE ? ESCAPE '!') ORDER BY p.nombre,c.id LIMIT 21 OFFSET ?"
        }
        "responsables" => {
            "SELECT id,CONCAT(name,' · ',email) FROM users WHERE id_empresa=? AND activo AND (LOWER(name) LIKE ? ESCAPE '!' OR LOWER(email) LIKE ? ESCAPE '!') ORDER BY name,id LIMIT 21 OFFSET ?"
        }
        "centros-costos" => {
            "SELECT c.id,CONCAT(c.codigo,' · ',c.nombre) FROM co_centros_costos c WHERE c.id_empresa=? AND c.activo AND NOT EXISTS(SELECT 1 FROM pr_proyectos p WHERE p.id_empresa=c.id_empresa AND p.id_centro_costo=c.id) AND (LOWER(c.codigo) LIKE ? ESCAPE '!' OR LOWER(c.nombre) LIKE ? ESCAPE '!') ORDER BY c.codigo,c.id LIMIT 21 OFFSET ?"
        }
        "asignables"=>return Ok(db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM pr_proyectos WHERE id_empresa=? AND id_sucursal=? AND estado='activo' AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",(a.empresa,a.sucursal,patron,patron,salto))?),
        "empleados" => {
            let (hoy, _) = fecha(db)?;
            return Ok(db.exec("SELECT id,CONCAT(codigo,' · ',nombre) FROM rh_empleados WHERE id_empresa=? AND id_sucursal=? AND (ingreso IS NULL OR ingreso<=?) AND (salida IS NULL OR salida>=?) AND (LOWER(codigo) LIKE ? ESCAPE '!' OR LOWER(nombre) LIKE ? ESCAPE '!') ORDER BY nombre,id LIMIT 21 OFFSET ?",(a.empresa,a.sucursal,&hoy,&hoy,patron,patron,salto))?);
        }
        _ => return Err(NO_ENCONTRADO),
    };
    Ok(db.exec(sql, (a.empresa, patron, patron, salto))?)
}

pub(super) fn revisar_tiempo(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    proyecto_id: u64,
    id: u64,
    d: &Value,
) -> Result<(), Error> {
    let accion = requerido(d, "accion", 20)?;
    let motivo = requerido(d, "motivo", 250)?;
    let destino = match accion {
        "aprobar" => "aprobado",
        "rechazar" => "rechazado",
        "anular" => "anulado",
        _ => return Err(Error::Campo("accion", "Selecciona una decisión válida.")),
    };
    transaccion_empresa(db, a.empresa, |db| {
        let p = proyecto(db, a, proyecto_id, true)?;
        activo(&p)?;
        let estado:String=db.exec_first("SELECT estado FROM pr_tiempos WHERE id_empresa=? AND id_proyecto=? AND id=? FOR UPDATE",(a.empresa,proyecto_id,id))?.ok_or(NO_ENCONTRADO)?;
        if estado == destino {
            return Ok(());
        }
        if !matches!(
            (estado.as_str(), accion),
            ("pendiente", "aprobar" | "rechazar" | "anular") | ("aprobado", "anular")
        ) {
            return Err(Error::Conflicto("El registro ya fue resuelto."));
        }
        if accion == "anular"
            && (super::facturacion::vinculado(db, a.empresa, id)?
                || super::costos::tiempo_asignado(db, a.empresa, id)?)
        {
            return Err(Error::Conflicto(
                "Revierte los costos asignados y libera la facturación antes de anular las horas.",
            ));
        }
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE pr_tiempos SET estado=?,updated_at={marca} WHERE id_empresa=? AND id_proyecto=? AND id=?"),(destino,a.empresa,proyecto_id,id))?;
        evento(
            db,
            a,
            usuario,
            proyecto_id,
            "tiempo",
            id,
            accion,
            Some(motivo),
            json!({"anterior":estado,"nuevo":destino}),
        )
    })
}
