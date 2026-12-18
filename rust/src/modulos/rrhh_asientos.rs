//! Los tres comprobantes se identifican por origen e ID en el diario de la misma empresa.
use super::*;
use crate::modulos::comercial::compra::asiento_operativo;
use crate::vista_acceso::escapar as e;
use std::{collections::BTreeMap, fmt::Write};

const DIARIO: &str = "contabilidad.asientos.index";
const PRESTAMO: &str = "rrhh.prestamo";
const ROL: &str = "rrhh.nomina";
const PAGO: &str = "rrhh.pago";
type Cuenta = (u64, String, String, String, bool);
type Asiento = (u64, u64);

fn error_diario(error: crate::modulos::comercial::compra::Error) -> Error {
    use crate::modulos::comercial::compra::Error as Diario;
    match error {
        Diario::Campo(k, m) => Error::CampoDetallado(k, m),
        Diario::Conflicto(m) => Error::Conflicto(m),
        Diario::SinPermiso => Error::Estado(StatusCode::FORBIDDEN),
        Diario::Base(e) => e.into(),
    }
}

fn origen_devengo(db: &mut Conexion, a: Alcance, id: u64) -> Result<(&'static str, u64), Error> {
    let previo=db.exec_first::<u64,_>("SELECT id FROM rh_reaperturas WHERE id_empresa=? AND id_sucursal=? AND id_nomina=? ORDER BY id DESC LIMIT 1",(a.empresa,a.sucursal,id))?;
    Ok(previo
        .map(|rev| ("rrhh.recierre", rev))
        .unwrap_or((ROL, id)))
}

fn buscar(db: &mut Conexion, a: Alcance, origen: &str, id: u64) -> Result<Option<Asiento>, Error> {
    let (origen, id) = if origen == ROL {
        origen_devengo(db, a, id)?
    } else {
        (origen, id)
    };
    Ok(db.exec_first(
        "SELECT id,numero FROM co_asientos WHERE id_empresa=? AND origen=? AND id_origen=?",
        (a.empresa, origen, id),
    )?)
}

fn activa(db: &mut Conexion, a: Alcance, fecha: &str) -> Result<bool, Error> {
    Ok(db
        .exec_first::<u64, _>(
            "SELECT id FROM co_integraciones WHERE id_empresa=? AND activa AND fecha_inicio<=?",
            (a.empresa, fecha),
        )?
        .is_some())
}

fn cuenta(
    db: &mut Conexion,
    a: Alcance,
    v: &Value,
    campo: &'static str,
    clase: &str,
    efectivo: bool,
) -> Result<u64, Error> {
    let id = administracion::entero(&v[campo]).unwrap_or_default();
    db.exec_first("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND clase=? AND efectivo=? AND auxiliar AND activo FOR UPDATE",
       (a.empresa,id,clase,efectivo))?.ok_or(Error::Campo(campo,"Selecciona una cuenta auxiliar activa de la clase correspondiente."))
}

fn acceso(s: &Sesion) -> Result<(), Error> {
    if !s.cuenta.permiso(DIARIO, "escribir") {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(())
}

pub(super) async fn cobro(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let v = match administracion::datos(r).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo("rrhh.prestamos.index","actualizar"),true,move |db,s|{
        acceso(&s)?;
        let a=Alcance::de(&s)?;
        let referencia=gestion::requerido(&v,"referencia_cobro",80)?.to_uppercase();
        if referencia.chars().count()>80 {return Err(Error::Campo("referencia_cobro","La referencia admite hasta 80 caracteres."));}
        let fecha=gestion::requerido(&v,"fecha_cobro",10)?;
        let hoy=crate::modulos::panel::infraestructura::fecha(db)?.0;
        if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha>hoy.as_str(){return Err(Error::Campo("fecha_cobro","Indica la fecha real del cobro, hasta hoy."));}
        let monto=prestamos::decimal(&v,"importe")?;
        let (cobro,asiento)=transaccion_empresa(db,a.empresa,|db|{
            let p=registro(db,a,seccion("prestamos").unwrap(),id)?;
            if texto(&p,"tipo")!="prestamo" || texto(&p,"estado")!="aprobado"{
                return Err(Error::Conflicto("Revisa la aprobación y la fecha de desembolso del préstamo."));
            }
            if db.exec_first::<u64,_>("SELECT id FROM rh_procesos WHERE id_empresa=? AND referencia_cobro=? LIMIT 1",(a.empresa,&referencia))?.is_some(){
                return Err(Error::Conflicto("Ya se registró un cobro con esa referencia."));
            }
            let tipo_fecha=db.sql("CHAR","TEXT");
            let (cartera, entrega):(u64,String)=db.exec_first(format!("SELECT l.id_cuenta,CAST(j.fecha AS {tipo_fecha}) FROM co_asientos j JOIN co_lineas l ON l.id_empresa=j.id_empresa AND l.id_asiento=j.id AND l.debe>0
                WHERE j.id_empresa=? AND j.origen='rrhh.prestamo' AND j.id_origen=? AND NOT EXISTS (SELECT 1 FROM co_asientos rev WHERE rev.id_empresa=j.id_empresa AND rev.id_reversa_de=j.id)"),(a.empresa,id))?
                .ok_or(Error::Conflicto("Contabiliza primero el desembolso del préstamo."))?;
            if fecha < entrega.as_str() { return Err(Error::Conflicto("La fecha del cobro debe ser igual o posterior a la entrega efectiva del préstamo.")); }
            let banco=cuenta(db,a,&v,"banco","activo",true)?;
            let disponible=(numero(&p,"importe") as u64).saturating_sub(prestamos::reservado(db,a,id,"1000-01-01".into())?);
            if monto==0 || monto>disponible {return Err(Error::Campo("importe","Revisa el saldo y los descuentos ya comprometidos. El cobro debe ser positivo."));}
            let cobro=a.insertar(db,"rh_procesos",&[("seccion","cobros".into()),("tipo","cuota".into()),("estado","aprobado".into()),
                ("id_empleado",numero(&p,"id_empleado").into()),("id_prestamo",id.into()),("inicio",fecha.into()),("importe",monto.into()),
                ("titulo",format!("Pago externo · préstamo #{id}").into()),("referencia_cobro",referencia.clone().into())])?;
            let asiento=asiento_operativo(db,a.empresa,a.usuario,cobro,fecha,&format!("Cobro de préstamo #{id} · {referencia}"),
                vec![(banco,monto,0),(cartera,0,monto)],"rrhh.cobro",&[banco],Some("inversion"),true).map_err(error_diario)?;
            prestamos::ajustar_plan(db,a,id,fecha)?;
            Ok((cobro,asiento))
        })?;
        Ok(if s.json{(StatusCode::CREATED,Json(json!({"data":{"cobro":cobro,"asiento":asiento}}))).into_response()}else{Redirect::to(&format!("/rrhh/prestamos/{id}/cuotas")).into_response()})
    }).await
}

pub(super) async fn desembolso(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let datos = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo("rrhh.prestamos.index", "actualizar"),
        true,
        move |db, s| {
            acceso(&s)?;
            let a = Alcance::de(&s)?;
            let asiento = transaccion_empresa(db, a.empresa, |db| {
                let p = registro(db, a, seccion("prestamos").unwrap(), id)?;
                if texto(&p, "estado") != "aprobado" {
                    return Err(Error::Conflicto("Primero aprueba el préstamo."));
                }
                if buscar(db, a, PRESTAMO, id)?.is_some() {
                    return Err(Error::Conflicto("El desembolso ya está contabilizado."));
                }
                let hoy = crate::modulos::panel::infraestructura::fecha(db)?.0;
                let fecha = match &datos["fecha_desembolso"] {
                    Value::Null => texto(&p, "inicio"),
                    Value::String(fecha) if fecha.is_empty() => texto(&p, "inicio"),
                    Value::String(fecha) => fecha.as_str(),
                    _ => return Err(Error::Campo("fecha_desembolso", "Indica la fecha efectiva de entrega del dinero, hasta hoy.")),
                };
                if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha > hoy.as_str() {
                    return Err(Error::Campo("fecha_desembolso", "Indica la fecha efectiva de entrega del dinero, hasta hoy."));
                }
                if db.exec_first::<u64,_>("SELECT id FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND id_prestamo=? AND estado<>'rechazado' AND inicio<CAST(? AS DATE) LIMIT 1", (a.empresa,a.sucursal,id,fecha))?.is_some() {
                    return Err(Error::Campo("fecha_desembolso", "La fecha de entrega no puede ser posterior a una cuota o cobro vigente."));
                }
                let referencia = gestion::requerido(&datos, "referencia", 80)?;
                let cartera = cuenta(db, a, &datos, "cartera", "activo", false)?;
                let banco = cuenta(db, a, &datos, "banco", "activo", true)?;
                let valor = numero(&p, "importe") as u64;
                let concepto = format!(
                    "Desembolso {} #{id} · Empleado #{} · {referencia}",
                    texto(&p, "tipo"),
                    numero(&p, "id_empleado")
                );
                asiento_operativo(
                    db,
                    a.empresa,
                    a.usuario,
                    id,
                    fecha,
                    &concepto,
                    vec![(cartera, valor, 0), (banco, 0, valor)],
                    PRESTAMO,
                    &[banco],
                    Some(if texto(&p,"tipo")=="prestamo" { "inversion" } else { "operacion" }),
                    true,
                )
                .map_err(error_diario)
            })?;
            Ok(if s.json {
                (
                    StatusCode::CREATED,
                    Json(json!({"data":{"asiento":asiento}})),
                )
                    .into_response()
            } else {
                Redirect::to(&format!("/rrhh/prestamos/{id}/cuotas")).into_response()
            })
        },
    )
    .await
}

pub(super) async fn rectificar_desembolso(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let datos = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado, headers, Acceso::Operativo("rrhh.prestamos.index", "actualizar"), true, move |db, s| {
        acceso(&s)?;
        let a = Alcance::de(&s)?;
        let fecha = gestion::requerido(&datos, "fecha_desembolso", 10)?;
        let hoy = crate::modulos::panel::infraestructura::fecha(db)?.0;
        if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha > hoy.as_str() {
            return Err(Error::Campo("fecha_desembolso", "Indica la fecha efectiva de entrega del dinero, hasta hoy."));
        }
        let motivo = gestion::requerido(&datos, "motivo", 120)?;
        let esperado = administracion::entero(&datos["asiento_original"]).ok_or(Error::Campo("asiento_original", "Actualiza el plan de cuotas."))?;
        let asiento = transaccion_empresa(db, a.empresa, |db| {
            let p = registro(db, a, seccion("prestamos").unwrap(), id)?;
            if texto(&p, "estado") != "aprobado" {
                return Err(Error::Conflicto("El préstamo debe estar aprobado."));
            }
            let tipo_fecha = db.sql("CHAR", "TEXT");
            let (original, numero_asiento, fecha_original, flujo_original): (u64, u64, String, Option<String>) = db.exec_first(
                format!("SELECT id,numero,CAST(fecha AS {tipo_fecha}),flujo FROM co_asientos WHERE id_empresa=? AND origen=? AND id_origen=? AND id_reversa_de IS NULL FOR UPDATE"), (a.empresa, PRESTAMO, id))?
                .ok_or(Error::Conflicto("No se encontró el desembolso contabilizado."))?;
            if original != esperado || fecha == fecha_original || db.exec_first::<u64,_>("SELECT id FROM co_asientos WHERE id_empresa=? AND id_reversa_de=?", (a.empresa, original))?.is_some() {
                return Err(Error::Conflicto("El asiento cambió o la fecha coincide. Actualiza el plan de cuotas."));
            }
            if db.exec_first::<u64,_>("SELECT id FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND id_prestamo=? AND (id_nomina IS NOT NULL OR seccion='cobros') LIMIT 1", (a.empresa,a.sucursal,id))?.is_some() {
                return Err(Error::Conflicto("El préstamo tiene cobros o cuotas aplicadas. Revisa sus movimientos antes de rectificar."));
            }
            if db.exec_first::<u64,_>("SELECT id FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND id_prestamo=? AND estado<>'rechazado' AND inicio<CAST(? AS DATE) LIMIT 1", (a.empresa,a.sucursal,id,fecha))?.is_some() {
                return Err(Error::Campo("fecha_desembolso", "La fecha de entrega no puede ser posterior a una cuota vigente."));
            }
            let lineas: Vec<(u64,u64,u64,bool)> = db.exec("SELECT l.id_cuenta,l.debe,l.haber,c.efectivo FROM co_lineas l JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta WHERE l.id_empresa=? AND l.id_asiento=? ORDER BY l.id", (a.empresa,original))?;
            let valor = numero(&p,"importe") as u64;
            if lineas.iter().map(|l| l.1).sum::<u64>() != valor || lineas.iter().map(|l| l.2).sum::<u64>() != valor {
                return Err(Error::Conflicto("Verifica el valor del asiento original y del préstamo."));
            }
            let efectivo: Vec<u64> = lineas.iter().filter(|l| l.3).map(|l| l.0).collect();
            let reversal = lineas.iter().map(|l| (l.0,l.2,l.1)).collect();
            let concepto = format!("Rectificación fecha préstamo #{id} · asiento {numero_asiento} · {motivo}");
            let reversion = asiento_operativo(db,a.empresa,a.usuario,original,&fecha_original,&concepto,reversal,"rrhh.prestamo.reversion",&efectivo,flujo_original.as_deref(),true).map_err(error_diario)?;
            db.exec_drop("UPDATE co_asientos SET id_reversa_de=? WHERE id_empresa=? AND id=?", (original,a.empresa,reversion))?;
            db.exec_drop("UPDATE co_asientos SET origen='rrhh.prestamo.historial',id_origen=id,id_usuario_modificacion=?,updated_at=CURRENT_TIMESTAMP WHERE id_empresa=? AND id=?", (a.usuario,a.empresa,original))?;
            asiento_operativo(db,a.empresa,a.usuario,id,fecha,&concepto,lineas.into_iter().map(|l| (l.0,l.1,l.2)).collect(),PRESTAMO,&efectivo,Some(if texto(&p,"tipo")=="prestamo"{"inversion"}else{"operacion"}),true).map_err(error_diario)
        })?;
        Ok(if s.json { (StatusCode::CREATED, Json(json!({"data":{"asiento":asiento}}))).into_response() } else { Redirect::to(&format!("/rrhh/prestamos/{id}/cuotas")).into_response() })
    }).await
}

fn totales(db: &mut Conexion, a: Alcance, id: u64) -> Result<(u64, u64), Error> {
    let tipo = db.sql("UNSIGNED", "BIGINT");
    Ok(db.exec_first(format!("SELECT CAST(COALESCE(SUM(ingresos),0) AS {tipo}),CAST(COALESCE(SUM(neto),0) AS {tipo}) FROM rh_roles WHERE id_empresa=? AND id_sucursal=? AND id_nomina=?"),(a.empresa,a.sucursal,id))?.unwrap_or_default())
}

fn devengar(db: &mut Conexion, a: Alcance, id: u64, fecha: &str, v: &Value) -> Result<(), Error> {
    let (bruto, neto) = totales(db, a, id)?;
    let gasto = cuenta(db, a, v, "gasto", "gasto", false)?;
    let mut partidas = vec![(gasto, bruto, 0)];
    let mut capitales = BTreeMap::<u64, u64>::new();
    let mut intereses = 0;
    let mut otros = bruto.checked_sub(neto).ok_or(Error::Base)?;
    let cuotas:Vec<(u64,u64,Option<u64>)>=db.exec(
        "SELECT c.importe,c.interes_cuota,l.id_cuenta FROM rh_procesos c
        LEFT JOIN co_asientos j ON j.id_empresa=c.id_empresa AND j.origen='rrhh.prestamo' AND j.id_origen=c.id_prestamo
        LEFT JOIN co_lineas l ON l.id_empresa=c.id_empresa AND l.id_asiento=j.id AND l.debe>0
        WHERE c.id_empresa=? AND c.id_sucursal=? AND c.id_nomina=? AND c.seccion='novedades' AND c.tipo='cuota' ORDER BY c.id",
        (a.empresa,a.sucursal,id))?;
    for (capital, interes, cartera) in cuotas {
        let cartera=cartera.ok_or(Error::Campo("estado","Contabiliza primero el desembolso de cada préstamo del rol en Préstamos y anticipos → Cuotas."))?;
        *capitales.entry(cartera).or_default() += capital;
        intereses += interes;
        otros = otros
            .checked_sub(capital + interes)
            .ok_or(Error::Conflicto("Las cuotas no coinciden con los roles."))?;
    }
    for (cartera, capital) in capitales {
        partidas.push((cartera, 0, capital));
    }
    if intereses > 0 {
        partidas.push((
            cuenta(db, a, v, "intereses", "ingreso", false)?,
            0,
            intereses,
        ));
    }
    if otros > 0 {
        partidas.push((cuenta(db, a, v, "otros", "pasivo", false)?, 0, otros));
    }
    // Única línea identificada para cancelar exactamente el neto al registrar el pago.
    if neto > 0 {
        partidas.push((cuenta(db, a, v, "sueldos", "pasivo", false)?, 0, neto));
    }
    let (origen, documento) = origen_devengo(db, a, id)?;
    let asiento = asiento_operativo(
        db,
        a.empresa,
        a.usuario,
        documento,
        fecha,
        &format!("Devengo de nómina #{id} · {}", nomina::mes(fecha)),
        partidas,
        origen,
        &[],
        None,
        false,
    )
    .map_err(error_diario)?;
    if neto > 0 {
        let ultimo: u64 = db
            .exec_first(
                "SELECT MAX(id) FROM co_lineas WHERE id_empresa=? AND id_asiento=?",
                (a.empresa, asiento),
            )?
            .ok_or(Error::Base)?;
        db.exec_drop("UPDATE co_lineas SET detalle='Neto de nómina por pagar' WHERE id_empresa=? AND id_asiento=? AND id=?",(a.empresa,asiento,ultimo))?;
    }
    Ok(())
}

// Las cuotas manuales anteriores, sin un asiento de origen, conservan el flujo no integrado.
fn obligatorio(db: &mut Conexion, a: Alcance, desde: &str, hasta: &str) -> Result<bool, Error> {
    let recierre=db.exec_first::<u64,_>("SELECT j.id FROM rh_nominas n JOIN rh_reaperturas r ON r.id_empresa=n.id_empresa AND r.id_sucursal=n.id_sucursal AND r.id_nomina=n.id
        JOIN co_asientos j ON j.id_empresa=r.id_empresa AND j.origen='rrhh.reapertura' AND j.id_origen=r.id
        WHERE n.id_empresa=? AND n.id_sucursal=? AND n.periodo=? LIMIT 1",(a.empresa,a.sucursal,desde))?.is_some();
    Ok(recierre || activa(db,a,hasta)? || db.exec_first::<u64,_>(
        "SELECT c.id FROM rh_procesos c WHERE c.id_empresa=? AND c.id_sucursal=? AND c.seccion='novedades'
          AND c.tipo='cuota' AND c.estado='aprobado' AND c.inicio BETWEEN ? AND ?
          AND (c.tasa_anual_pb IS NOT NULL OR EXISTS (SELECT 1 FROM co_asientos j WHERE j.id_empresa=c.id_empresa
            AND j.origen='rrhh.prestamo' AND j.id_origen=c.id_prestamo)) LIMIT 1",
        (a.empresa,a.sucursal,desde,hasta))?.is_some())
}

// Se llama dentro de la misma transacción de empresa que genera los roles y aplica las cuotas.
pub(super) fn procesar_nomina(
    db: &mut Conexion,
    a: Alcance,
    s: &Sesion,
    id: u64,
    v: &Value,
) -> Result<(), Error> {
    let fila = registro(db, a, seccion("nomina").unwrap(), id)?;
    let fecha = nomina::fin_mes(db, texto(&fila, "periodo"))?;
    let estado = texto(&fila, "estado");
    let accion = texto(v, "estado");
    let previo = buscar(db, a, ROL, id)?;
    let integrada = obligatorio(db, a, texto(&fila, "periodo"), &fecha)?;
    match accion {
        "reabrir" => {
            acceso(s)?;
            if estado != "cerrada" || buscar(db, a, PAGO, id)?.is_some() {
                return Err(Error::Conflicto(
                    "Solo puedes reabrir una nómina cerrada y sin pago. Corrige diferencias pagadas con una novedad en un mes abierto.",
                ));
            }
            let motivo = gestion::requerido(v, "motivo", 160)?;
            let (origen, documento) = origen_devengo(db, a, id)?;
            let revision = nomina::reabrir(db, a, id, texto(&fila, "periodo"), &fecha, motivo)?;
            if previo.is_some() {
                let revertido = crate::modulos::comercial::revertir_asiento_vinculado(
                    db,
                    a.empresa,
                    a.usuario,
                    &fecha,
                    documento,
                    &format!("Reapertura de nómina #{id} · {motivo}"),
                    (origen, "rrhh.reapertura"),
                    revision,
                )
                .map_err(error_diario)?;
                if !revertido {
                    return Err(Error::Conflicto("No se encontró el devengo original."));
                }
            }
            Ok(())
        }
        "cerrar" | "devengar" => {
            if previo.is_some() {
                return Err(Error::Conflicto("El rol ya tiene un asiento contable."));
            }
            if accion == "cerrar" {
                nomina::cambiar_estado(db, a, id, v)?;
                let selecciono_cuentas = ["gasto", "sueldos", "otros", "intereses"]
                    .iter()
                    .any(|campo| administracion::entero(&v[*campo]).is_some());
                if !integrada && !selecciono_cuentas {
                    return Ok(());
                }
            } else if !matches!(estado, "cerrada" | "pagada") {
                return Err(Error::Conflicto("Primero cierra la nómina."));
            }
            acceso(s)?;
            devengar(db, a, id, &fecha, v)
        }
        "pagar" | "contabilizar_pago" => {
            if accion == "pagar" {
                nomina::cambiar_estado(db, a, id, v)?;
            } else if estado != "pagada" {
                return Err(Error::Conflicto("El pago aún no está registrado."));
            }
            let Some((devengo, _)) = previo else {
                if !integrada && accion == "pagar" && administracion::entero(&v["banco"]).is_none()
                {
                    return Ok(());
                }
                return Err(Error::Conflicto(
                    "Contabiliza primero el devengo de nómina.",
                ));
            };
            if buscar(db, a, PAGO, id)?.is_some() {
                return Err(Error::Conflicto("El pago ya está contabilizado."));
            }
            let (_, neto) = totales(db, a, id)?;
            if neto == 0 {
                return Ok(());
            }
            acceso(s)?;
            let pasivo:u64=db.exec_first("SELECT id_cuenta FROM co_lineas WHERE id_empresa=? AND id_asiento=? AND detalle='Neto de nómina por pagar' AND haber=?",(a.empresa,devengo,neto))?.ok_or(Error::Conflicto("Verifica el neto del asiento de nómina."))?;
            let banco = cuenta(db, a, v, "banco", "activo", true)?;
            let dia = gestion::requerido(v, "fecha_pago", 10)?;
            if !aitrol::fiscal::fecha_iso_valida(dia) {
                return Err(Error::Campo("fecha_pago", "Indica la fecha real del pago."));
            }
            let referencia = if accion == "pagar" {
                texto(v, "referencia")
            } else {
                texto(&fila, "referencia_pago")
            };
            asiento_operativo(
                db,
                a.empresa,
                a.usuario,
                id,
                dia,
                &format!("Pago nómina #{id} · {referencia}"),
                vec![(pasivo, neto, 0), (banco, 0, neto)],
                PAGO,
                &[banco],
                Some("operacion"),
                false,
            )
            .map_err(error_diario)?;
            Ok(())
        }
        _ => Err(Error::Campo("estado", "Selecciona una acción válida.")),
    }
}

fn catalogo(db: &mut Conexion, a: Alcance) -> Result<Vec<Cuenta>, Error> {
    Ok(db.exec("SELECT id,codigo,nombre,clase,efectivo FROM co_cuentas WHERE id_empresa=? AND auxiliar AND activo ORDER BY codigo",(a.empresa,))?)
}
fn selector(
    cuentas: &[Cuenta],
    campo: &str,
    nombre: &str,
    clase: &str,
    obligatorio: bool,
) -> String {
    let req = if obligatorio { "required" } else { "" };
    let mut html = format!(
        r#"<label class="form-label d-block">{nombre}<select class="form-select" name="{campo}" {req}><option value="">Seleccionar cuenta</option>"#
    );
    for (id, codigo, etiqueta, tipo, efectivo) in cuentas {
        if tipo == clase && *efectivo == (campo == "banco") {
            write!(
                html,
                r#"<option value="{id}">{} · {}</option>"#,
                e(codigo),
                e(etiqueta)
            )
            .unwrap();
        }
    }
    html.push_str("</select></label>");
    html
}
pub(super) fn enlace(s: &Sesion, (id, n): Asiento) -> String {
    if s.cuenta.permiso(DIARIO, "leer") {
        format!(
            r#"<a href="/contabilidad/asientos/{id}" data-workspace-link="contabilidad.asientos.{id}" data-workspace-label="Asiento {n}" data-workspace-forward>Asiento N.º {n}</a>"#
        )
    } else {
        "Contabilizado".to_owned()
    }
}
pub(super) fn panel_prestamo(
    db: &mut Conexion,
    a: Alcance,
    s: &Sesion,
    id: u64,
    p: &Value,
    saldo: u64,
    html: &mut String,
) -> Result<(), Error> {
    html.push_str(r#"<section class="factura-seccion"><h2>Desembolso</h2>"#);
    if let Some(j) = buscar(db, a, PRESTAMO, id)? {
        html.push_str(&enlace(s, j));
        let hoy = crate::modulos::panel::infraestructura::fecha(db)?.0;
        let tipo_fecha = db.sql("CHAR", "TEXT");
        let fecha_entrega: String = db.exec_first(format!("SELECT CAST(fecha AS {tipo_fecha}) FROM co_asientos WHERE id_empresa=? AND id=?",), (a.empresa,j.0))?.ok_or(Error::Conflicto("No se encontró el asiento de desembolso."))?;
        write!(html, "<p class=\"small mt-2\">Fecha contable del desembolso: {}</p>", e(&fecha_entrega)).unwrap();
        if saldo == numero(p,"importe") as u64 && acceso(s).is_ok() && s.cuenta.permiso("rrhh.prestamos.index", "actualizar") {
            write!(html,r#"<details class="mt-2"><summary>Rectificar fecha del desembolso</summary>
            <form method="post" action="/rrhh/prestamos/{id}/rectificar-desembolso" class="mt-3">
            <input type="hidden" name="asiento_original" value="{}">
            <label class="form-label d-block">Fecha real del desembolso<input class="form-control" type="date" name="fecha_desembolso" max="{}" value="{}" required></label>
            <label class="form-label d-block">Motivo de la rectificación<input class="form-control" name="motivo" maxlength="120" required></label>
            <p class="small">Se conservará el comprobante original, se registrará su reversión y se generará el asiento con la fecha correcta.</p>
            <button class="btn btn-primary">Confirmar rectificación contable</button></form></details>"#,j.0,e(&hoy),e(&hoy)).unwrap();
        }
        if saldo > 0
            && texto(p, "tipo") == "prestamo"
            && acceso(s).is_ok()
            && s.cuenta.permiso("rrhh.prestamos.index", "actualizar")
        {
            let cuentas = catalogo(db, a)?;
            write!(html,r#"</section><section class="factura-seccion"><h2>Pago externo del empleado</h2>
            <p class="small">Registra solo dinero ya recibido. El abono reduce el capital de inmediato y ajusta las cuotas automáticas pendientes. No se descuenta por nómina.</p>
            <form class="row g-3" method="post" action="/rrhh/prestamos/{id}/cobros">
            <div class="col-md-6"><label class="form-label d-block">Fecha de cobro<input class="form-control" type="date" name="fecha_cobro" min="{}" max="{}" required></label></div>
            <div class="col-md-6"><label class="form-label d-block">Abono a capital (USD)<input class="form-control" type="number" name="importe" min="0.01" step="0.01" max="{}" required></label></div>
            <div class="col-md-6">{}</div>
            <div class="col-md-6"><label class="form-label d-block">Recibo o referencia de transferencia<input class="form-control" name="referencia_cobro" maxlength="80" required></label></div>
            <div class="col-12"><button class="btn btn-primary">Confirmar pago y contabilizar</button></div></form>"#,e(&fecha_entrega),e(&hoy),importe(saldo as i64),selector(&cuentas,"banco","Caja o banco receptor","activo",true)).unwrap();
        }
    } else {
        write!(html,"<p>Sin asiento vinculado. Confirma la entrega efectiva de USD {} (fecha prevista: {}) y revisa el diario para evitar duplicados. Esta acción registra el asiento.</p>",importe(numero(p,"importe")),e(texto(p,"inicio"))).unwrap();
        if saldo > 0 && texto(p, "tipo") == "prestamo" {
            html.push_str("<p class=\"small\">Para registrar un pago externo del empleado, primero contabiliza el desembolso.</p>");
        }
        if acceso(s).is_ok() && s.cuenta.permiso("rrhh.prestamos.index", "actualizar") {
            let cuentas = catalogo(db, a)?;
            let hoy = crate::modulos::panel::infraestructura::fecha(db)?.0;
            write!(html,r#"<details><summary>Contabilizar desembolso</summary><form class="mt-3" method="post" action="/rrhh/prestamos/{id}/desembolso">{}{}
            <label class="form-label d-block">Fecha real del desembolso<input class="form-control" type="date" name="fecha_desembolso" max="{}" value="{}" required></label>
            <label class="form-label d-block">Referencia de la entrega efectuada<input class="form-control" name="referencia" maxlength="80" required></label>
            <button class="btn btn-primary">Confirmar asiento de desembolso</button></form></details>"#,
            selector(&cuentas,"cartera","Cuenta por cobrar al empleado","activo",true),selector(&cuentas,"banco","Caja o banco de origen","activo",true),e(&hoy),e(&hoy)).unwrap();
        }
    }
    html.push_str("</section>");
    Ok(())
}
pub(super) fn panel_nomina(
    db: &mut Conexion,
    a: Alcance,
    s: &Sesion,
    fila: &Value,
) -> Result<(String, String, String), Error> {
    let id = numero(fila, "id") as u64;
    let estado = texto(fila, "estado");
    let ruta = format!("/rrhh/nomina/{id}");
    let devengo = buscar(db, a, ROL, id)?;
    let pago = buscar(db, a, PAGO, id)?;
    let puede = acceso(s).is_ok() && s.cuenta.permiso("rrhh.nomina.index", "actualizar");
    let mut aviso = String::new();
    let mut cierre = String::new();
    let mut pagar = String::new();
    let cuentas = if puede { catalogo(db, a)? } else { vec![] };
    if let Some(j) = devengo {
        write!(aviso, "Devengo · {} ", enlace(s, j)).unwrap();
        if let Some(j) = pago {
            write!(aviso, " · Pago · {}", enlace(s, j)).unwrap();
        } else if totales(db, a, id)?.1 > 0 {
            aviso.push_str(" · Sin asiento de pago");
            if puede {
                pagar = format!(
                    r#"{}<label class="form-label">Fecha del pago<input type="date" class="form-control" name="fecha_pago" required></label>"#,
                    selector(&cuentas, "banco", "Caja o banco", "activo", true)
                );
            }
        } else {
            aviso.push_str(" · Sin neto por pagar");
        }
    } else {
        let desde = texto(fila, "periodo");
        let hasta = nomina::fin_mes(db, desde)?;
        let obligatorio = obligatorio(db, a, desde, &hasta)?;
        aviso.push_str(if obligatorio {
            "Sin asiento de devengo. Contabiliza los desembolsos antes de registrar el rol."
        } else {
            "Sin asiento de devengo. Selecciona las cuentas para contabilizar el rol."
        });
        if puede {
            cierre = r#"<fieldset class="row g-2 my-2"><legend class="fs-6">Contabilidad del rol</legend>"#.to_owned();
            for (campo, nombre, clase, req) in [
                ("gasto", "Gasto de remuneraciones", "gasto", true),
                ("sueldos", "Sueldos por pagar", "pasivo", false),
                (
                    "otros",
                    "Otras deducciones por pagar, si aplican",
                    "pasivo",
                    false,
                ),
                (
                    "intereses",
                    "Ingreso por intereses, si aplica",
                    "ingreso",
                    false,
                ),
            ] {
                write!(
                    cierre,
                    r#"<div class="col-md-6">{}</div>"#,
                    selector(
                        &cuentas,
                        campo,
                        nombre,
                        clase,
                        req && (obligatorio || estado != "borrador")
                    )
                )
                .unwrap();
            }
            cierre.push_str("</fieldset>");
        }
    }
    if estado != "borrador"
        && puede
        && (!cierre.is_empty() || estado == "pagada" && !pagar.is_empty())
    {
        let (accion, boton, campos) = if devengo.is_none() {
            ("devengar", "Contabilizar roles emitidos", &cierre)
        } else {
            ("contabilizar_pago", "Contabilizar pago registrado", &pagar)
        };
        write!(aviso,r#"<details><summary>{boton}</summary><p>Verifica primero que el movimiento no se haya contabilizado manualmente.</p><form method="post" action="{ruta}/estado" data-ajax-form data-ajax-urlencoded data-ajax-destino="{ruta}" data-ajax-mantener-modal><input type="hidden" name="estado" value="{accion}">{campos}<button class="btn btn-primary">{boton}</button></form></details>"#).unwrap();
    }
    if estado == "cerrada" && puede && pago.is_none() {
        write!(aviso,r#"<details class="mt-3"><summary>Reabrir nómina</summary>
        <p>Solo para una nómina sin pagar. Se archivarán los roles, se revertirá el devengo si existe y las novedades y beneficios volverán a revisión. Aprueba primero los beneficios corregidos y después sus abonos.</p>
        <form method="post" action="{ruta}/estado" data-ajax-form data-ajax-urlencoded data-ajax-destino="{ruta}" data-ajax-mantener-modal data-accion-confirmar="¿Reabrir la nómina y revertir el devengo?">
        <input type="hidden" name="estado" value="reabrir"><label class="form-label d-block">Motivo de la corrección<input name="motivo" class="form-control" maxlength="160" required></label>
        <button class="btn btn-outline-danger">Reabrir nómina</button></form></details>"#).unwrap();
    } else if estado == "pagada" {
        aviso.push_str("<p class=\"mt-2 mb-0\">Nómina pagada. Registra las diferencias autorizadas en Novedades de nómina de un período abierto.</p>");
    }
    let historial = registros(
        db,
        "'id',r.id,'fecha',r.created_at,'usuario',r.creado_por,'motivo',r.motivo,'asiento',j.id,'numero',j.numero",
        "FROM rh_reaperturas r LEFT JOIN co_asientos j ON j.id_empresa=r.id_empresa AND j.origen='rrhh.reapertura' AND j.id_origen=r.id WHERE r.id_empresa=? AND r.id_sucursal=? AND r.id_nomina=? ORDER BY r.id DESC",
        (a.empresa, a.sucursal, id),
    )?;
    for h in historial {
        write!(
            aviso,
            "<p class=\"small mt-2 mb-0\">Reapertura #{} · {} · Usuario #{} · {} {}</p>",
            numero(&h, "id"),
            e(texto(&h, "fecha")),
            numero(&h, "usuario"),
            e(texto(&h, "motivo")),
            if let Some(j) = h["asiento"].as_u64() {
                enlace(s, (j, numero(&h, "numero") as u64))
            } else {
                String::new()
            }
        )
        .unwrap();
    }
    Ok((aviso, cierre, pagar))
}
