use axum::http::StatusCode;
use serde_json::{Map, Value, json};

pub(super) use super::super::xml_compra::decimal;
use super::super::{compra, dominio, recepcion::compatibilidad};
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Error},
            persistencia::marca,
        },
        contabilidad::transaccion_empresa,
        empresas::insertar_id,
    },
    persistencia::{Conexion, Consulta},
};

pub(super) const ESTADOS: [(&str, &str); 5] = [
    ("pendiente", "Pendiente de revisión"),
    ("reservada", "Aprobada con reserva"),
    ("convertida", "Convertida en orden"),
    ("rechazada", "Rechazada"),
    ("cancelada", "Cancelada"),
];

pub(super) fn etiqueta(estado: &str) -> &str {
    ESTADOS
        .iter()
        .find(|(clave, _)| *clave == estado)
        .map_or("Estado desconocido", |(_, etiqueta)| *etiqueta)
}

#[derive(Clone, Copy)]
pub(in crate::modulos::comercial) struct Ambito {
    pub empresa: u64,
    pub sucursal: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Actor<'a> {
    pub id: u64,
    pub nombre: &'a str,
    pub revisor: bool,
}

pub(super) struct Presupuesto {
    pub id: u64,
    pub anio: u16,
    pub centro_id: u64,
    pub codigo: String,
    pub centro: String,
    pub activo: bool,
    pub monto: u64,
    pub reservado: u64,
    pub comprometido: u64,
}
type FilaPresupuesto = (u64, u16, u64, String, String, bool, u64, u64, u64);

impl From<FilaPresupuesto> for Presupuesto {
    fn from(
        (id,anio,centro_id,codigo,centro,activo,monto,reservado,comprometido):FilaPresupuesto,
    ) -> Self {
        Self {
            id,
            anio,
            centro_id,
            codigo,
            centro,
            activo,
            monto,
            reservado,
            comprometido,
        }
    }
}

impl Presupuesto {
    pub fn disponible(&self) -> Result<u64, Error> {
        self.monto
            .checked_sub(self.reservado)
            .and_then(|v| v.checked_sub(self.comprometido))
            .ok_or(Error::Conflicto(
                "El presupuesto tiene compromisos superiores al monto autorizado.",
            ))
    }
    pub fn presentar(&self) -> Result<Value, Error> {
        Ok(
            json!({"id":self.id,"anio":self.anio,"id_centro_costo":self.centro_id,"codigo_centro":self.codigo,"centro":self.centro,"centro_activo":self.activo,
            "monto":decimal(self.monto,2),"reservado":decimal(self.reservado,2),"comprometido":decimal(self.comprometido,2),"disponible":decimal(self.disponible()?,2)}),
        )
    }
}

fn base_presupuesto(db: &Conexion) -> String {
    let entero = db.sql("UNSIGNED", "BIGINT");
    format!("SELECT p.id,p.anio,p.id_centro_costo,c.codigo,c.nombre,c.activo,p.monto,
        CAST(COALESCE((SELECT SUM(s.total) FROM com_solicitudes_compra s WHERE s.id_empresa=p.id_empresa AND s.id_sucursal=p.id_sucursal AND s.id_presupuesto=p.id AND s.estado='reservada'),0) AS {entero}),
        CAST(COALESCE((SELECT SUM(s.total) FROM com_solicitudes_compra s WHERE s.id_empresa=p.id_empresa AND s.id_sucursal=p.id_sucursal AND s.id_presupuesto=p.id AND s.estado='convertida'),0) AS {entero})
        FROM com_presupuestos_compra p JOIN co_centros_costos c ON c.id_empresa=p.id_empresa AND c.id=p.id_centro_costo WHERE p.id_empresa=? AND p.id_sucursal=?")
}

pub(super) fn presupuesto(db: &mut Conexion, a: Ambito, id: u64) -> Result<Presupuesto, Error> {
    let sql = base_presupuesto(db);
    db.exec_first::<FilaPresupuesto, _>(format!("{sql} AND p.id=?"), (a.empresa, a.sucursal, id))?
        .map(Presupuesto::from)
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

pub(super) fn presupuestos(
    db: &mut Conexion,
    a: Ambito,
    anio: u16,
    p: u64,
) -> Result<(Vec<Presupuesto>, u64), Error> {
    let sql = base_presupuesto(db);
    let base = (a.empresa, a.sucursal, anio);
    let filas = db.exec::<FilaPresupuesto, _>(
        format!("{sql} AND p.anio=? ORDER BY c.codigo,p.id LIMIT 25 OFFSET ?"),
        (base.0, base.1, base.2, (p - 1) * 25),
    )?;
    let total=db.exec_first("SELECT COUNT(*) FROM com_presupuestos_compra WHERE id_empresa=? AND id_sucursal=? AND anio=?",base)?.unwrap_or(0);
    Ok((filas.into_iter().map(Presupuesto::from).collect(), total))
}

pub(super) fn centros(
    db: &mut Conexion,
    empresa: u64,
) -> Result<Vec<(u64, String, String)>, Error> {
    Ok(db.exec("SELECT id,codigo,nombre FROM co_centros_costos WHERE id_empresa=? AND activo ORDER BY codigo,id",(empresa,))?)
}

fn valor_id(datos: &Value, campo: &'static str) -> Result<u64, Error> {
    administracion::entero(&datos[campo])
        .filter(|id| (1..=i64::MAX as u64).contains(id))
        .ok_or(Error::Campo(campo, "Selecciona un registro válido."))
}

fn objeto(v: &Value) -> Result<&Map<String, Value>, Error> {
    v.as_object().ok_or(Error::Campo(
        "datos",
        "Envía un objeto con los datos del registro.",
    ))
}

pub(super) fn guardar_presupuesto(
    db: &mut Conexion,
    a: Ambito,
    actor: Actor<'_>,
    anio: u16,
    entrada: &Value,
) -> Result<Presupuesto, Error> {
    let centro = valor_id(entrada, "id_centro_costo")?;
    let monto = compra::importe(
        objeto(entrada)?,
        "monto",
        2,
        0,
        1_000_000_000_000_000,
        false,
    )
    .map_err(compatibilidad)?
    .unwrap();
    transaccion_empresa(db, a.empresa, |db| {
        if db.exec_first::<u64,_>("SELECT id FROM co_centros_costos WHERE id_empresa=? AND id=? AND activo FOR UPDATE",(a.empresa,centro))?.is_none(){
            return Err(Error::Campo("id_centro_costo","Selecciona un centro de costo activo de tu empresa."));
        }
        let anterior:Option<u64>=db.exec_first("SELECT id FROM com_presupuestos_compra WHERE id_empresa=? AND id_sucursal=? AND id_centro_costo=? AND anio=? FOR UPDATE",(a.empresa,a.sucursal,centro,anio))?;
        let marca = marca(db);
        let id = if let Some(id) = anterior {
            let p = presupuesto(db, a, id)?;
            let ocupado = p.reservado.checked_add(p.comprometido).ok_or(Error::Base)?;
            if monto < ocupado {
                return Err(Error::CampoDetallado(
                    "monto".into(),
                    format!(
                        "El monto debe cubrir las reservas y los compromisos, USD {}.",
                        decimal(ocupado, 2)
                    ),
                ));
            }
            db.exec_drop(&format!("UPDATE com_presupuestos_compra SET monto=?,id_usuario_modificacion=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(monto,actor.id,a.empresa,a.sucursal,id))?;
            id
        } else {
            insertar_id(
                db,
                &format!(
                    "INSERT INTO com_presupuestos_compra(id_empresa,id_sucursal,id_centro_costo,anio,monto,id_usuario_modificacion,created_at,updated_at) VALUES (?,?,?,?,?,?,{marca},{marca})"
                ),
                (a.empresa, a.sucursal, centro, anio, monto, actor.id),
            )?
        };
        presupuesto(db, a, id)
    })
}

pub(super) struct Solicitud {
    pub id: u64,
    pub fecha: String,
    pub estado: String,
    pub(super) presupuesto: u64,
    pub(super) autor: Option<u64>,
    motivo: String,
    subtotal: u64,
    impuesto: u64,
    pub total: u64,
    pub centro: String,
}
type FilaSolicitud = (
    u64,
    String,
    String,
    u64,
    Option<u64>,
    String,
    u64,
    u64,
    u64,
    String,
);
impl From<FilaSolicitud> for Solicitud {
    fn from(
        (id,fecha,estado,presupuesto,autor,motivo,subtotal,impuesto,total,centro):FilaSolicitud,
    ) -> Self {
        Self {
            id,
            fecha,
            estado,
            presupuesto,
            autor,
            motivo,
            subtotal,
            impuesto,
            total,
            centro,
        }
    }
}
impl Solicitud {
    pub fn presentar(&self) -> Value {
        json!({"id":self.id,"numero":format!("SOL-{}",self.id),"fecha":self.fecha,"estado":self.estado,"id_presupuesto":self.presupuesto,
            "id_usuario_creacion":self.autor,"motivo":self.motivo,"subtotal":decimal(self.subtotal,2),"impuesto":decimal(self.impuesto,2),"total":decimal(self.total,2),"centro":self.centro})
    }
}

fn base_solicitud(db: &Conexion) -> String {
    let fecha = db.sql("CAST(s.fecha AS CHAR)", "CAST(s.fecha AS TEXT)");
    format!("SELECT s.id,{fecha},s.estado,s.id_presupuesto,s.id_usuario_creacion,s.motivo,s.subtotal,s.impuesto,s.total,c.nombre
        FROM com_solicitudes_compra s JOIN com_presupuestos_compra p ON p.id_empresa=s.id_empresa AND p.id_sucursal=s.id_sucursal AND p.id=s.id_presupuesto
        JOIN co_centros_costos c ON c.id_empresa=p.id_empresa AND c.id=p.id_centro_costo WHERE s.id_empresa=? AND s.id_sucursal=?")
}

pub(super) fn solicitud(db: &mut Conexion, a: Ambito, id: u64) -> Result<Solicitud, Error> {
    let sql = base_solicitud(db);
    db.exec_first::<FilaSolicitud, _>(format!("{sql} AND s.id=?"), (a.empresa, a.sucursal, id))?
        .map(Solicitud::from)
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

pub(super) fn solicitudes(
    db: &mut Conexion,
    a: Ambito,
    estado: Option<&str>,
    p: u64,
) -> Result<(Vec<Solicitud>, u64), Error> {
    let sql = base_solicitud(db);
    let datos = (a.empresa, a.sucursal, estado);
    let filas = db.exec::<FilaSolicitud, _>(
        format!("{sql} AND s.estado=COALESCE(?,s.estado) ORDER BY s.id DESC LIMIT 25 OFFSET ?"),
        (datos.0, datos.1, datos.2, (p - 1) * 25),
    )?;
    let total=db.exec_first("SELECT COUNT(*) FROM com_solicitudes_compra s WHERE s.id_empresa=? AND s.id_sucursal=? AND s.estado=COALESCE(?,s.estado)",datos)?.unwrap_or(0);
    Ok((filas.into_iter().map(Solicitud::from).collect(), total))
}

fn lineas(db: &mut Conexion, a: Ambito, id: u64) -> Result<Vec<Value>, Error> {
    type Fila = (Option<u64>, String, u64, u64, u64, u64, u64, u64);
    Ok(db.exec::<Fila,_>("SELECT id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total FROM com_lineas_solicitud_compra WHERE id_empresa=? AND id_solicitud=? ORDER BY id",(a.empresa,id))?
        .into_iter().map(|(producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total)|json!({"id_producto":producto,"descripcion":descripcion,
            "cantidad":decimal(cantidad,3),"precio":decimal(precio,4),"tasa":decimal(tasa,2),"subtotal":decimal(subtotal,2),"impuesto":decimal(impuesto,2),"total":decimal(total,2)})).collect())
}

pub(super) fn detalle(db: &mut Conexion, a: Ambito, id: u64) -> Result<Value, Error> {
    let s = solicitud(db, a, id)?;
    let p = presupuesto(db, a, s.presupuesto)?;
    let lineas = lineas(db, a, id)?;
    let marca = db.sql("CAST(created_at AS CHAR)", "CAST(created_at AS TEXT)");
    let historial=db.exec::<(String,Option<String>,Option<u64>,String,String),_>(format!("SELECT estado,motivo,id_usuario,responsable,{marca} FROM com_eventos_solicitud_compra WHERE id_empresa=? AND id_solicitud=? ORDER BY id"),(a.empresa,id))?
        .into_iter().map(|(estado,motivo,usuario,responsable,creado)|json!({"estado":estado,"motivo":motivo,"id_usuario":usuario,"responsable":responsable,"created_at":creado})).collect::<Vec<_>>();
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let anulada = db.sql("CAST(anulado_at AS CHAR)", "CAST(anulado_at AS TEXT)");
    let orden=db.exec_first::<(u64,String,String,Option<String>,Option<String>),_>(format!("SELECT id,numero,{fecha},estado_aprobacion,{anulada} FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id_solicitud_compra=?"),(a.empresa,a.sucursal,id))?
        .map(|(id,numero,fecha,estado,anulado)|json!({"id":id,"numero":numero,"fecha":fecha,"estado_aprobacion":estado,"anulado_at":anulado}));
    Ok(
        json!({"solicitud":s.presentar(),"presupuesto":p.presentar()?,"lineas":lineas,"historial":historial,"orden":orden}),
    )
}

fn evento(
    db: &mut Conexion,
    a: Ambito,
    actor: Actor<'_>,
    id: u64,
    estado: &str,
    motivo: Option<&str>,
) -> Result<(), Error> {
    let marca = marca(db);
    db.exec_drop(&format!("INSERT INTO com_eventos_solicitud_compra(id_empresa,id_solicitud,id_usuario,responsable,estado,motivo,created_at) VALUES (?,?,?,?,?,?,{marca})"),(a.empresa,id,actor.id,actor.nombre,estado,motivo))?;
    Ok(())
}

pub(super) fn transicionar(
    db: &mut Conexion,
    a: Ambito,
    actor: Actor<'_>,
    s: &Solicitud,
    estado: &str,
    motivo: Option<&str>,
) -> Result<(), Error> {
    let marca = marca(db);
    db.exec_drop(&format!("UPDATE com_solicitudes_compra SET estado=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=? AND estado=?"),(estado,a.empresa,a.sucursal,s.id,&s.estado))?;
    evento(db, a, actor, s.id, estado, motivo)
}

pub(super) fn verificar_presupuesto(p: &Presupuesto, fecha: &str) -> Result<(), Error> {
    if !p.activo {
        return Err(Error::Campo(
            "presupuesto",
            "El centro de costo del presupuesto está inactivo.",
        ));
    }
    if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha[..4].parse::<u16>() != Ok(p.anio) {
        return Err(Error::Campo(
            "fecha",
            "La fecha debe pertenecer al año del presupuesto.",
        ));
    }
    Ok(())
}

pub(super) fn requerido<'a>(entrada: &'a Value, campo: &str, max: usize) -> Result<&'a str, Error> {
    compra::requerido(objeto(entrada)?, campo, max).map_err(compatibilidad)
}

pub(super) fn crear(
    db: &mut Conexion,
    a: Ambito,
    actor: Actor<'_>,
    entrada: &Value,
) -> Result<u64, Error> {
    let id_presupuesto = valor_id(entrada, "id_presupuesto")?;
    let fecha = requerido(entrada, "fecha", 10)?;
    let motivo = requerido(entrada, "motivo", 500)?;
    transaccion_empresa(db, a.empresa, |db| {
        let p = presupuesto(db, a, id_presupuesto)?;
        verificar_presupuesto(&p, fecha)?;
        let lineas = compra::preparar_lineas_solicitud(db, a.empresa, objeto(entrada)?)
            .map_err(compatibilidad)?;
        let subtotal: u64 = lineas.iter().map(|l| l.subtotal).sum();
        let impuesto: u64 = lineas.iter().map(|l| l.impuesto).sum();
        let total = subtotal + impuesto;
        let marca = marca(db);
        let id = insertar_id(
            db,
            &format!(
                "INSERT INTO com_solicitudes_compra(id_empresa,id_sucursal,id_presupuesto,id_usuario_creacion,fecha,motivo,estado,subtotal,impuesto,total,created_at,updated_at) VALUES (?,?,?,?,?,?,'pendiente',?,?,?,{marca},{marca})"
            ),
            (
                a.empresa, a.sucursal, p.id, actor.id, fecha, motivo, subtotal, impuesto, total,
            ),
        )?;
        for l in lineas {
            db.exec_drop("INSERT INTO com_lineas_solicitud_compra(id_empresa,id_solicitud,id_producto,descripcion,cantidad,precio,tasa,subtotal,impuesto,total) VALUES (?,?,?,?,?,?,?,?,?,?)",(a.empresa,id,l.producto,l.descripcion,l.cantidad,l.precio,l.tasa,l.subtotal,l.impuesto,l.subtotal+l.impuesto))?;
        }
        evento(db, a, actor, id, "pendiente", None)?;
        Ok(id)
    })
}

pub(super) fn decidir(
    db: &mut Conexion,
    a: Ambito,
    actor: Actor<'_>,
    id: u64,
    entrada: &Value,
) -> Result<u64, Error> {
    if !actor.revisor {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    let decision = entrada["decision"]
        .as_str()
        .filter(|d| matches!(*d, "reservada" | "rechazada"))
        .ok_or(Error::Campo("decision", "Selecciona aprobar o rechazar."))?;
    let motivo = administracion::opcional(&entrada["motivo"], "motivo", 500)?;
    if decision == "rechazada" && motivo.is_none() {
        return Err(Error::Campo("motivo", "Indica el motivo del rechazo."));
    }
    transaccion_empresa(db, a.empresa, |db| {
        let s = solicitud(db, a, id)?;
        if s.estado != "pendiente" {
            return Err(Error::Conflicto("La solicitud ya fue revisada."));
        }
        if s.autor == Some(actor.id) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        if decision == "reservada" {
            if super::ofertas::hay_ofertas(db,a,id)? {
                return Err(Error::Conflicto("Adjudica una oferta vigente para aprobar y reservar esta solicitud."));
            }
            let p = presupuesto(db, a, s.presupuesto)?;
            verificar_presupuesto(&p, &s.fecha)?;
            let disponible = p.disponible()?;
            if s.total > disponible {
                return Err(Error::CampoDetallado(
                    "presupuesto".into(),
                    format!(
                        "El presupuesto disponible es USD {}. Ajusta el presupuesto o libera otra reserva.",
                        decimal(disponible, 2)
                    ),
                ));
            }
        }
        transicionar(db, a, actor, &s, decision, motivo)?;
        Ok(id)
    })
}

pub(super) fn convertir(
    db: &mut Conexion,
    a: Ambito,
    actor: Actor<'_>,
    id: u64,
    entrada: &Value,
) -> Result<u64, Error> {
    let fecha = requerido(entrada, "fecha", 10)?;
    let numero = requerido(entrada, "numero", 60)?;
    let proveedor = valor_id(entrada, "id_tercero")?;
    transaccion_empresa(db, a.empresa, |db| {
        let s = solicitud(db, a, id)?;
        if s.estado != "reservada" {
            return Err(Error::Conflicto(
                "La solicitud debe tener una reserva vigente para generar la orden.",
            ));
        }
        let p = presupuesto(db, a, s.presupuesto)?;
        verificar_presupuesto(&p, fecha)?;
        if fecha < s.fecha.as_str() {
            return Err(Error::Campo(
                "fecha",
                "La orden debe tener una fecha igual o posterior a la solicitud.",
            ));
        }
        super::ofertas::verificar_conversion(db,a,id,proveedor,fecha)?;
        let lineas:Vec<_>=lineas(db,a,id)?.into_iter().map(|l|json!({"id_producto":l["id_producto"],"descripcion":l["descripcion"],"cantidad":l["cantidad"],"precio":l["precio"],"tasa":l["tasa"]})).collect();
        let ambito = dominio::Ambito {
            empresa: a.empresa,
            sucursal: a.sucursal,
            periodo: p.anio,
        };
        compra::bloquear_contexto(db, &ambito).map_err(compatibilidad)?;
        compra::guardar_orden_en_transaccion(db,&ambito,actor.id,actor.nombre,&json!({"id_tercero":proveedor,"numero":numero,"fecha":fecha,"observacion":s.motivo,"lineas":lineas}),Some((id,s.total))).map_err(compatibilidad)?;
        transicionar(db, a, actor, &s, "convertida", None)?;
        Ok(id)
    })
}

pub(super) fn cancelar(
    db: &mut Conexion,
    a: Ambito,
    actor: Actor<'_>,
    id: u64,
    entrada: &Value,
) -> Result<u64, Error> {
    let motivo = requerido(entrada, "motivo", 500)?;
    transaccion_empresa(db, a.empresa, |db| {
        let s = solicitud(db, a, id)?;
        if s.autor != Some(actor.id) && !actor.revisor {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        if !matches!(s.estado.as_str(), "pendiente" | "reservada") {
            return Err(Error::Conflicto(
                "Solo se pueden cancelar solicitudes pendientes o reservadas. Para liberar una orden vinculada, anúlala desde Compras.",
            ));
        }
        transicionar(db, a, actor, &s, "cancelada", Some(motivo))?;
        Ok(id)
    })
}

pub(super) fn anular_orden(
    db: &mut Conexion,
    a: Ambito,
    actor: Actor<'_>,
    id: u64,
    entrada: &Value,
    periodo: Option<u16>,
) -> Result<Value, Error> {
    let motivo = requerido(entrada, "motivo", 500)?;
    transaccion_empresa(db, a.empresa, |db| {
        let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
        let (numero,fecha,anulada,aprobacion,solicitud_id):(String,String,bool,Option<String>,Option<u64>)=db.exec_first(format!(
            "SELECT numero,{fecha},anulado_at IS NOT NULL,estado_aprobacion,id_solicitud_compra FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND modulo='compras' AND tipo='ordenes-compra' FOR UPDATE"),(a.empresa,a.sucursal,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if periodo.is_some_and(|p| fecha.get(..4).and_then(|f| f.parse().ok()) != Some(p)) {
            return Err(Error::Estado(StatusCode::NOT_FOUND));
        }
        if anulada {
            return Err(Error::Conflicto("El documento ya está anulado."));
        }
        let vinculada:Option<u64>=db.exec_first("SELECT id FROM com_documentos WHERE id_empresa=? AND modulo='compras' AND id_documento_origen=? AND anulado_at IS NULL LIMIT 1 FOR UPDATE",(a.empresa,id))?;
        if vinculada.is_some() {
            return Err(Error::Conflicto(
                "Anula primero las recepciones o documentos vigentes vinculados a la orden.",
            ));
        }
        if db.exec_first::<u64,_>("SELECT id FROM com_lineas WHERE id_empresa=? AND id_documento=? AND id_operacion IS NOT NULL LIMIT 1",(a.empresa,id))?.is_some(){return Err(Error::Conflicto("La orden tiene movimientos de inventario propios. Revisa su trazabilidad antes de anularla."));}
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE com_documentos SET anulado_at={marca},motivo_anulacion=?,id_usuario_anulacion=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(motivo,actor.id,a.empresa,a.sucursal,id))?;
        if aprobacion.is_some() {
            db.exec_drop(&format!("INSERT INTO com_decisiones_orden_compra(id_empresa,id_orden,estado,motivo,id_usuario,responsable,created_at) VALUES (?,?,'anulada',?,?,?,{marca})"),(a.empresa,id,motivo,actor.id,actor.nombre))?;
        }
        if let Some(solicitud_id) = solicitud_id {
            let s = solicitud(db, a, solicitud_id)?;
            match s.estado.as_str() {
                "cancelada" => {}
                "convertida" => transicionar(db, a, actor, &s, "cancelada", Some(motivo))?,
                _ => {
                    return Err(Error::Conflicto(
                        "El estado de la solicitud cambió. Consulta su detalle.",
                    ));
                }
            }
        }
        Ok(
            json!({"id":id,"numero":numero,"estado":"anulada","motivo_anulacion":motivo,"id_usuario_anulacion":actor.id}),
        )
    })
}

type FilaOrden = (
    u64,
    String,
    String,
    String,
    u64,
    u64,
    u64,
    Option<u64>,
    String,
);
fn base_orden(db: &Conexion) -> String {
    let fecha = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    format!(
        "SELECT id,numero,{fecha},tercero,subtotal,impuesto,total,id_usuario_creacion,CASE WHEN anulado_at IS NOT NULL THEN 'anulada' ELSE COALESCE(estado_aprobacion,'no_requerida') END FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo='compras' AND tipo='ordenes-compra'"
    )
}

fn presentar_orden(
    (id, numero, fecha, proveedor, subtotal, impuesto, total, autor, estado): FilaOrden,
) -> Value {
    json!({"id":id,"numero":numero,"fecha":fecha,"proveedor":proveedor,"subtotal":decimal(subtotal,2),"impuesto":decimal(impuesto,2),"total":decimal(total,2),"id_usuario_creacion":autor,"estado":estado})
}

pub(super) fn detalle_aprobacion(db: &mut Conexion, a: Ambito, id: u64) -> Result<Value, Error> {
    let sql = base_orden(db);
    let orden = db
        .exec_first::<FilaOrden, _>(format!("{sql} AND id=?"), (a.empresa, a.sucursal, id))?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let lineas=db.exec::<(u64,String,u64,u64,u64,u64,u64),_>("SELECT id,descripcion,cantidad,precio,subtotal,impuesto,total FROM com_lineas WHERE id_empresa=? AND id_documento=? ORDER BY id",(a.empresa,id))?.into_iter()
        .map(|(id,descripcion,cantidad,precio,subtotal,impuesto,total)|json!({"id":id,"descripcion":descripcion,"cantidad":decimal(cantidad,3),"precio":decimal(precio,4),"subtotal":decimal(subtotal,2),"impuesto":decimal(impuesto,2),"total":decimal(total,2)})).collect::<Vec<_>>();
    let fecha = db.sql("CAST(created_at AS CHAR)", "CAST(created_at AS TEXT)");
    let historial=db.exec::<(String,Option<String>,Option<u64>,String,Option<u64>,String),_>(format!("SELECT estado,motivo,id_usuario,responsable,monto_minimo,{fecha} FROM com_decisiones_orden_compra WHERE id_empresa=? AND id_orden=? ORDER BY id"),(a.empresa,id))?.into_iter()
        .map(|(estado,motivo,usuario,responsable,monto,fecha)|json!({"estado":estado,"motivo":motivo,"id_usuario":usuario,"responsable":responsable,"monto_minimo":monto.map(|m|decimal(m,2)),"fecha":fecha})).collect::<Vec<_>>();
    Ok(json!({"orden":presentar_orden(orden),"lineas":lineas,"historial":historial}))
}

pub(super) fn aprobaciones(
    db: &mut Conexion,
    a: Ambito,
    estado: &str,
    q: &str,
    p: u64,
) -> Result<(Vec<Value>, u64), Error> {
    if !matches!(estado, "pendiente" | "aprobada" | "rechazada" | "anulada")
        || q.chars().count() > 120
    {
        return Err(Error::Campo("estado", "Revisa los filtros de aprobación."));
    }
    let sql = base_orden(db);
    let patron = format!(
        "%{}%",
        q.trim().to_lowercase().replace(['%', '_', '\\'], " ")
    );
    let condicion = "AND estado_aprobacion IS NOT NULL AND ((?='anulada' AND anulado_at IS NOT NULL) OR (anulado_at IS NULL AND estado_aprobacion=?)) AND (LOWER(numero) LIKE ? OR LOWER(tercero) LIKE ?)";
    let sentido = if estado == "pendiente" { "ASC" } else { "DESC" };
    let filas = db.exec::<FilaOrden, _>(
        format!("{sql} {condicion} ORDER BY id {sentido} LIMIT 25 OFFSET ?"),
        (
            a.empresa,
            a.sucursal,
            estado,
            estado,
            &patron,
            &patron,
            (p - 1) * 25,
        ),
    )?;
    let total=db.exec_first(format!("SELECT COUNT(*) FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND modulo='compras' AND tipo='ordenes-compra' {condicion}"),(a.empresa,a.sucursal,estado,estado,&patron,&patron))?.unwrap_or(0);
    Ok((filas.into_iter().map(presentar_orden).collect(), total))
}
