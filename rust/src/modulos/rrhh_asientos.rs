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

fn buscar(db: &mut Conexion, a: Alcance, origen: &str, id: u64) -> Result<Option<Asiento>, Error> {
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
                    texto(&p, "inicio"),
                    &concepto,
                    vec![(cartera, valor, 0), (banco, 0, valor)],
                    PRESTAMO,
                    &[banco],
                    Some("operacion"),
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
    let asiento = asiento_operativo(
        db,
        a.empresa,
        a.usuario,
        id,
        fecha,
        &format!("Devengo de nómina #{id} · {}", nomina::mes(fecha)),
        partidas,
        ROL,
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
    Ok(activa(db,a,hasta)? || db.exec_first::<u64,_>(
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
fn enlace(s: &Sesion, (id, n): Asiento) -> String {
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
    html: &mut String,
) -> Result<(), Error> {
    html.push_str(r#"<section class="factura-seccion"><h2>Desembolso</h2>"#);
    if let Some(j) = buscar(db, a, PRESTAMO, id)? {
        html.push_str(&enlace(s, j));
    } else {
        write!(html,"<p>Sin asiento vinculado. Confirma la entrega de USD {} del {} y revisa el diario para evitar duplicados. Esta acción solo registra el asiento.</p>",importe(numero(p,"importe")),e(texto(p,"inicio"))).unwrap();
        if acceso(s).is_ok() && s.cuenta.permiso("rrhh.prestamos.index", "actualizar") {
            let cuentas = catalogo(db, a)?;
            write!(html,r#"<details><summary>Contabilizar desembolso</summary><form class="mt-3" method="post" action="/rrhh/prestamos/{id}/desembolso">{}{}
            <label class="form-label d-block">Referencia de la entrega efectuada<input class="form-control" name="referencia" maxlength="80" required></label>
            <button class="btn btn-primary">Confirmar asiento de desembolso</button></form></details>"#,
            selector(&cuentas,"cartera","Cuenta por cobrar al empleado","activo",true),selector(&cuentas,"banco","Caja o banco de origen","activo",true)).unwrap();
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
    Ok((aviso, cierre, pagar))
}
