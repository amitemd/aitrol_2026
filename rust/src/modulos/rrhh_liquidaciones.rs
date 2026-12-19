//! Preparación y revisión de liquidaciones laborales de salida con rubros confirmados.
use super::*;
use crate::{modulos::comercial::compra, vista_acceso::escapar as e};
use std::fmt::Write;

const PERMISO: &str = "rrhh.incorporacion.index";
const EMPLEADOS: &str = "rrhh.empleados.index";
const RUTA: &str = "/rrhh/liquidaciones";
const INGRESOS: [(&str, &str); 8] = [
    ("remuneracion", "Remuneraciones pendientes"),
    ("decimo_tercero", "Décimo tercero pendiente"),
    ("decimo_cuarto", "Décimo cuarto pendiente"),
    ("vacaciones", "Vacaciones no gozadas"),
    ("fondos_reserva", "Fondos de reserva pendientes"),
    ("desahucio", "Bonificación por desahucio"),
    ("indemnizacion", "Indemnización"),
    ("otros_ingresos", "Otros haberes"),
];
const DEDUCCIONES: [(&str, &str); 2] = [
    ("anticipos", "Anticipos y descuentos conciliados"),
    ("otros_descuentos", "Otras deducciones autorizadas"),
];

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(listado))
        .route(
            "/rrhh/empleados/{registro}/liquidacion",
            get(nueva).post(guardar),
        )
        .route("/rrhh/liquidaciones/{registro}", get(detalle))
        .route("/rrhh/liquidaciones/{registro}/decidir", post(decidir_web))
        .route(
            "/rrhh/liquidaciones/{registro}/contabilizar",
            post(contabilizar_web),
        )
        .route("/rrhh/liquidaciones/{registro}/pagar", post(pagar_web))
}

fn importe_texto(n: u64) -> String {
    super::importe(n as i64)
}

fn rubros(entrada: &Value, campos: &[(&str, &str)]) -> Result<(Value, u64), Error> {
    let mut valores = serde_json::Map::new();
    let mut total = 0;
    for (clave, nombre) in campos {
        let valor = &entrada[*clave];
        let n = if valor.is_null() || valor.as_str() == Some("") {
            0
        } else {
            compra::numero(Some(valor), 2)
                .filter(|n| *n <= 999_999_999)
                .ok_or_else(|| {
                    Error::CampoDetallado(
                        (*clave).into(),
                        format!("Revisa el importe de {nombre}."),
                    )
                })?
        };
        total += n;
        valores.insert((*clave).into(), json!(n));
    }
    Ok((Value::Object(valores), total))
}

fn calcular(entrada: &Value) -> Result<Value, Error> {
    let (haberes, bruto) = rubros(entrada, &INGRESOS)?;
    let (deducciones, descuentos) = rubros(entrada, &DEDUCCIONES)?;
    let neto = bruto.checked_sub(descuentos).ok_or(Error::Campo(
        "deducciones",
        "Las deducciones no pueden superar los haberes.",
    ))?;
    Ok(
        json!({"haberes":haberes,"deducciones":deducciones,"bruto":bruto,"descuentos":descuentos,"neto":neto}),
    )
}

fn preparar(db: &mut Conexion, a: Alcance, empleado: u64, entrada: &Value) -> Result<u64, Error> {
    let salida = entrada["fecha_salida"]
        .as_str()
        .filter(|f| aitrol::fiscal::fecha_iso_valida(f))
        .ok_or(Error::Campo(
            "fecha_salida",
            "Selecciona la fecha de terminación.",
        ))?;
    let motivo =
        administracion::opcional(&entrada["motivo"], "motivo", 500)?.ok_or(Error::Campo(
            "motivo",
            "Indica el motivo de la terminación y las referencias de cálculo.",
        ))?;
    let mut datos = calcular(entrada)?;
    datos["motivo"] = json!(motivo);
    transaccion_empresa(db, a.empresa, |db| {
        let titular = registro(db, a, seccion("empleados").unwrap(), empleado)?;
        if titular["ingreso"].is_null() {
            return Err(Error::Campo(
                "fecha_salida",
                "Completa la fecha de ingreso del empleado antes de preparar su liquidación.",
            ));
        }
        if salida < texto(&titular, "ingreso")
            || titular["salida"].as_str().is_some_and(|f| f != salida)
        {
            return Err(Error::Campo(
                "fecha_salida",
                "La fecha debe corresponder a la relación laboral registrada.",
            ));
        }
        if db.exec_first::<u64,_>("SELECT id FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND id_empleado=? AND seccion='liquidaciones' AND inicio=? AND estado IN ('pendiente','aprobado')",(a.empresa,a.sucursal,empleado,salida))?.is_some(){return Err(Error::Conflicto("El empleado ya tiene una liquidación vigente para esta fecha."));}
        datos["nombre_empleado"] = json!(texto(&titular, "nombre"));
        datos["ingreso"] = json!(texto(&titular, "ingreso"));
        datos["identificacion"] = titular["identificacion"].clone();
        a.insertar(
            db,
            "rh_procesos",
            &[
                ("id_empleado", empleado.into()),
                ("seccion", "liquidaciones".into()),
                ("tipo", "finiquito".into()),
                ("titulo", "Liquidación de empleado".into()),
                ("inicio", salida.into()),
                ("importe", datos["neto"].as_u64().unwrap().into()),
                ("detalle", datos.to_string().into()),
            ],
        )
    })
}

type Fila = (u64, u64, String, String, u64, String, Option<u64>);
fn obtener(db: &mut Conexion, a: Alcance, id: u64) -> Result<Fila, Error> {
    let texto = db.sql("CHAR", "TEXT");
    db.exec_first(format!("SELECT id,id_empleado,CAST(inicio AS {texto}),estado,importe,detalle,creado_por FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND seccion='liquidaciones' AND id=?"),(a.empresa,a.sucursal,id))?.ok_or(NO_ENCONTRADO)
}

const DEVENGO: &str = "rrhh.liquidacion";
const PAGO: &str = "rrhh.liquidacion.pago";

fn devengar(
    db: &mut Conexion,
    a: Alcance,
    id: u64,
    empleado: u64,
    salida: &str,
    datos: &Value,
    entrada: &Value,
) -> Result<Option<u64>, Error> {
    let bruto = datos["bruto"].as_u64().ok_or(Error::Base)?;
    let neto = datos["neto"].as_u64().ok_or(Error::Base)?;
    if bruto == 0 {
        return Ok(None);
    }
    if asientos::buscar(db, a, DEVENGO, id)?.is_some() {
        return Err(Error::Conflicto("La liquidación ya está contabilizada."));
    }
    let mut lineas = Vec::new();
    for (campo, nombre) in INGRESOS {
        let valor = datos["haberes"][campo].as_u64().ok_or(Error::Base)?;
        if valor == 0 {
            continue;
        }
        let cuenta = administracion::entero(&entrada[campo]).unwrap_or_default();
        let cuenta: u64 = db.exec_first("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar AND NOT efectivo AND clase IN ('gasto','pasivo') FOR UPDATE",(a.empresa,cuenta))?
            .ok_or(Error::CampoDetallado(campo.into(),format!("Selecciona una cuenta de gasto o provisión por pagar para {nombre}.")))?;
        lineas.push((cuenta, valor, 0));
    }
    let anticipos = datos["deducciones"]["anticipos"]
        .as_u64()
        .ok_or(Error::Base)?;
    if anticipos > 0 {
        let cuenta = asientos::cuenta(db, a, entrada, "anticipos", "activo", false)?;
        // Los préstamos administrados por RR. HH. requieren su propia aplicación al saldo y plan de cuotas.
        if db.exec_first::<u64,_>("SELECT p.id FROM rh_procesos p JOIN co_asientos j ON j.id_empresa=p.id_empresa AND j.origen='rrhh.prestamo' AND j.id_origen=p.id
            JOIN co_lineas l ON l.id_empresa=j.id_empresa AND l.id_asiento=j.id AND l.debe>0 AND l.id_cuenta=?
            WHERE p.id_empresa=? AND p.id_sucursal=? AND p.id_empleado=? AND p.seccion='prestamos' AND p.estado='aprobado'
              AND p.importe>COALESCE((SELECT SUM(c.importe) FROM rh_procesos c WHERE c.id_empresa=p.id_empresa AND c.id_prestamo=p.id
                 AND (c.seccion='cobros' OR c.id_nomina IS NOT NULL)),0) LIMIT 1",(cuenta,a.empresa,a.sucursal,empleado))?.is_some() {
            return Err(Error::Campo("anticipos","Aplica primero los préstamos o anticipos gestionados en RR. HH. mediante su plan de cuotas. Usa esta deducción para anticipos externos ya conciliados."));
        }
        lineas.push((cuenta, 0, anticipos));
    }
    let otros = datos["deducciones"]["otros_descuentos"]
        .as_u64()
        .ok_or(Error::Base)?;
    if otros > 0 {
        lineas.push((
            asientos::cuenta(db, a, entrada, "otros_descuentos", "pasivo", false)?,
            0,
            otros,
        ));
    }
    if neto > 0 {
        lineas.push((
            asientos::cuenta(db, a, entrada, "neto_por_pagar", "pasivo", false)?,
            0,
            neto,
        ));
    }
    let asiento = compra::asiento_operativo(
        db,
        a.empresa,
        a.usuario,
        id,
        salida,
        &format!("Liquidación laboral #{id} · Empleado #{empleado}"),
        lineas,
        DEVENGO,
        &[],
        None,
        false,
    )
    .map_err(asientos::error_diario)?;
    if neto > 0 {
        let ultimo: u64 = db
            .exec_first(
                "SELECT MAX(id) FROM co_lineas WHERE id_empresa=? AND id_asiento=?",
                (a.empresa, asiento),
            )?
            .ok_or(Error::Base)?;
        db.exec_drop("UPDATE co_lineas SET detalle='Neto de liquidación por pagar' WHERE id_empresa=? AND id_asiento=? AND id=?",(a.empresa,asiento,ultimo))?;
    }
    Ok(Some(asiento))
}

fn decidir(
    db: &mut Conexion,
    a: Alcance,
    s: &Sesion,
    id: u64,
    entrada: &Value,
) -> Result<(), Error> {
    let estado = entrada["estado"]
        .as_str()
        .filter(|s| matches!(*s, "aprobado" | "rechazado"))
        .ok_or(Error::Campo("estado", "Selecciona aprobar o rechazar."))?;
    let motivo = administracion::opcional(&entrada["motivo"], "motivo", 500)?
        .ok_or(Error::Campo("motivo", "Indica el motivo de la decisión."))?;
    transaccion_empresa(db, a.empresa, |db| {
        let (_, empleado, salida, actual, _, detalle, creador) = obtener(db, a, id)?;
        if actual != "pendiente" {
            return Err(Error::Conflicto("La liquidación ya fue revisada."));
        }
        if creador == Some(a.usuario) {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        let mut datos: Value = serde_json::from_str(&detalle).map_err(|_| Error::Base)?;
        if estado == "aprobado" {
            let titular = registro(db, a, seccion("empleados").unwrap(), empleado)?;
            if titular["salida"].as_str() != Some(salida.as_str()) {
                return Err(Error::Campo(
                    "fecha_salida",
                    "Registra primero la fecha de salida del empleado.",
                ));
            }
            let (hoy, _) = crate::modulos::panel::infraestructura::fecha(db)?;
            if salida > hoy {
                return Err(Error::Campo("fecha_salida", "La salida aún es futura."));
            }
            if datos["bruto"].as_u64().unwrap_or(0) > 0 {
                asientos::acceso(s)?;
                devengar(db, a, id, empleado, &salida, &datos, entrada)?;
            }
        }
        datos["motivo_revision"] = json!(motivo);
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE rh_procesos SET estado=?,detalle=?,resuelto_por=?,resuelto_at={marca},updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=? AND estado='pendiente'"),(estado,datos.to_string(),a.usuario,a.empresa,a.sucursal,id))?;
        Ok(())
    })
}

async fn contabilizar_web(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let entrada = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "actualizar"),
        true,
        move |db, s| {
            asientos::acceso(&s)?;
            let a = Alcance::de(&s)?;
            let asiento = transaccion_empresa(db, a.empresa, |db| {
                let (_, empleado, salida, estado, _, detalle, _) = obtener(db, a, id)?;
                if estado != "aprobado" {
                    return Err(Error::Conflicto("Aprueba primero la liquidación."));
                }
                let datos: Value = serde_json::from_str(&detalle).map_err(|_| Error::Base)?;
                devengar(db, a, id, empleado, &salida, &datos, &entrada)
            })?;
            Ok(if s.json {
                Json(json!({"data":{"asiento":asiento}})).into_response()
            } else {
                Redirect::to(&format!("{RUTA}/{id}")).into_response()
            })
        },
    )
    .await
}

async fn pagar_web(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let entrada = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"actualizar"),true,move |db,s| {
        asientos::acceso(&s)?;
        let a=Alcance::de(&s)?;
        let asiento=transaccion_empresa(db,a.empresa,|db| {
            let (_,_,salida,estado,neto,detalle,_)=obtener(db,a,id)?;
            if estado!="aprobado" || neto==0 {return Err(Error::Conflicto("La liquidación debe estar aprobada y tener un neto pendiente de pago."));}
            if asientos::buscar(db,a,PAGO,id)?.is_some() {return Err(Error::Conflicto("El pago ya está contabilizado."));}
            let (devengo,_)=asientos::buscar(db,a,DEVENGO,id)?.ok_or(Error::Conflicto("Contabiliza primero el devengo de la liquidación."))?;
            let pasivo:u64=db.exec_first("SELECT id_cuenta FROM co_lineas WHERE id_empresa=? AND id_asiento=? AND haber=? AND detalle='Neto de liquidación por pagar'",(a.empresa,devengo,neto))?.ok_or(Error::Conflicto("Verifica el neto por pagar del asiento de liquidación."))?;
            let banco=asientos::cuenta(db,a,&entrada,"banco","activo",true)?;
            let fecha=gestion::requerido(&entrada,"fecha_pago",10)?;
            let hoy=crate::modulos::panel::infraestructura::fecha(db)?.0;
            if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha<salida.as_str() || fecha>hoy.as_str() {return Err(Error::Campo("fecha_pago","Indica la fecha de pago efectiva, entre la salida y hoy."));}
            let referencia=gestion::requerido(&entrada,"referencia_pago",80)?;
            let asiento=compra::asiento_operativo(db,a.empresa,a.usuario,id,fecha,&format!("Pago liquidación #{id} · {referencia}"),vec![(pasivo,neto,0),(banco,0,neto)],PAGO,&[banco],Some("operacion"),false).map_err(asientos::error_diario)?;
            let mut datos:Value=serde_json::from_str(&detalle).map_err(|_|Error::Base)?;
            datos["fecha_pago"]=json!(fecha);
            datos["referencia_pago"]=json!(referencia);
            a.actualizar(db,"rh_procesos",id,&[("detalle",datos.to_string().into())])?;
            Ok(asiento)
        })?;
        Ok(if s.json { Json(json!({"data":{"asiento":asiento}})).into_response() } else { Redirect::to(&format!("{RUTA}/{id}")).into_response() })
    }).await
}

async fn listado(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let a=Alcance::de(&s)?;let texto=db.sql("CHAR","TEXT");
        let filas:Vec<(u64,String,String,String,u64)>=db.exec(format!("SELECT l.id,e.nombre,CAST(l.inicio AS {texto}),l.estado,l.importe FROM rh_procesos l JOIN rh_empleados e ON e.id_empresa=l.id_empresa AND e.id_sucursal=l.id_sucursal AND e.id=l.id_empleado WHERE l.id_empresa=? AND l.id_sucursal=? AND l.seccion='liquidaciones' ORDER BY l.inicio DESC,l.id DESC"),(a.empresa,a.sucursal))?;
        let mut html=String::from(r#"<main class="app-content py-3"><div class="container-fluid"><header class="clientes-cabecera d-flex justify-content-between align-items-center mb-3"><div><h1 class="fs-3">Liquidaciones de empleados</h1><p class="text-body-secondary mb-0">Recursos humanos</p></div><a class="btn btn-primary" href="/rrhh/empleados" data-workspace-link="rrhh.empleados.index" data-workspace-label="Empleados" data-workspace-forward>Seleccionar empleado</a></header><section class="card clientes-directorio"><div class="table-responsive"><table class="table align-middle"><thead class="clientes-tabla-cabecera"><tr><th>Empleado</th><th>Fecha de salida</th><th>Estado</th><th class="text-end">Neto USD</th><th></th></tr></thead><tbody>"#);
        for (id,nombre,fecha,estado,total) in filas{write!(html,r#"<tr><th>{}</th><td>{}</td><td>{}</td><td class="text-end">{}</td><td><a class="btn btn-sm btn-outline-primary" href="{RUTA}/{id}" data-workspace-link="rrhh.liquidaciones.{id}" data-workspace-label="Liquidación #{id}" data-workspace-forward>Ver liquidación</a></td></tr>"#,e(&nombre),e(&fecha),e(&estado),importe_texto(total)).unwrap();}
        html.push_str("</tbody></table></div></section></div></main>");s.pagina(db,"Liquidaciones de empleados",PERMISO,&html)
    }).await
}

async fn nueva(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"escribir"),false,move|db,s|{
        if !s.cuenta.permiso(EMPLEADOS,"leer"){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        let a=Alcance::de(&s)?;let titular=registro(db,a,seccion("empleados").unwrap(),id)?;let(hoy,_)=crate::modulos::panel::infraestructura::fecha(db)?;
        if titular["ingreso"].is_null() {return Err(Error::Conflicto("Completa la fecha de ingreso del empleado antes de preparar su liquidación."));}
        let entero=db.sql("SIGNED","BIGINT");
        let deuda:u64=db.exec_first(format!("SELECT CAST(COALESCE(SUM(GREATEST(CAST(p.importe AS {entero})-COALESCE((SELECT SUM(CAST(c.importe AS {entero})) FROM rh_procesos c WHERE c.id_empresa=p.id_empresa AND c.id_sucursal=p.id_sucursal AND c.id_prestamo=p.id AND (c.id_nomina IS NOT NULL OR c.seccion='cobros')),0),0)),0) AS {entero}) FROM rh_procesos p WHERE p.id_empresa=? AND p.id_sucursal=? AND p.id_empleado=? AND p.seccion='prestamos' AND p.estado='aprobado'"),(a.empresa,a.sucursal,id))?.unwrap_or_default();
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}" data-workspace-link="rrhh.liquidaciones.index" data-workspace-label="Liquidaciones" data-workspace-forward><i class="bi bi-arrow-left" aria-hidden="true"></i> Liquidaciones</a><h1>Preparar liquidación laboral</h1><p>{}</p></div></header><form class="factura-distribucion" method="post" action="/rrhh/empleados/{id}/liquidacion" data-liquidacion-rrhh><div class="factura-cuerpo"><section class="factura-seccion"><h2>Terminación laboral</h2><p>Ingreso {} · Saldo de préstamos registrado USD {}.</p><div class="row g-3"><div class="col-md-4"><label for="liq-fecha" class="form-label">Fecha de salida</label><input id="liq-fecha" name="fecha_salida" type="date" min="{}" value="{}" required class="form-control"></div><div class="col-md-8"><label for="liq-motivo" class="form-label">Motivo y referencias de cálculo</label><textarea id="liq-motivo" name="motivo" class="form-control" maxlength="500" required></textarea></div></div></section>"#,e(texto(&titular,"nombre")),e(texto(&titular,"ingreso")),importe_texto(deuda),e(texto(&titular,"ingreso")),e(titular["salida"].as_str().unwrap_or(&hoy)));
        for (titulo,rubros,atributo) in [("Haberes de liquidación",INGRESOS.as_slice(),"data-liq-ingreso"),("Deducciones verificadas",DEDUCCIONES.as_slice(),"data-liq-deduccion")] {
            write!(html,r#"<section class="factura-seccion"><h2>{titulo}</h2><div class="row g-3">"#).unwrap();
            for (campo,nombre) in rubros {write!(html,r#"<div class="col-md-6"><label for="liq-{campo}" class="form-label">{nombre} (USD)</label><input id="liq-{campo}" class="form-control" type="number" min="0" max="9999999.99" step="0.01" name="{campo}" value="0" {atributo}></div>"#).unwrap();}
            html.push_str("</div></section>");
        }
        html.push_str(r#"</div><aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-calculator" aria-hidden="true"></i> Resumen de liquidación</h2><dl class="factura-totales"><div><dt>Haberes</dt><dd data-liq-bruto>$0,00</dd></div><div><dt>Deducciones</dt><dd data-liq-descuento>$0,00</dd></div><div class="factura-total"><dt>Neto estimado</dt><dd data-liq-neto>$0,00</dd></div></dl><p class="small text-body-secondary">Registra los valores confirmados conforme a la causa de terminación. Requiere revisión y registro del acta en el SUT.</p><button class="btn btn-primary w-100" type="submit">Guardar para revisión</button></section></aside></form></div></main>"#);
        s.pagina(db,"Preparar liquidación",PERMISO,&html)
    }).await
}

async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let entrada = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "escribir"),
        true,
        move |db, s| {
            if !s.cuenta.permiso(EMPLEADOS, "leer") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let id = preparar(db, Alcance::de(&s)?, id, &entrada)?;
            Ok(if s.json {
                (StatusCode::CREATED, Json(json!({"data":{"id":id}}))).into_response()
            } else {
                Redirect::to(&format!("{RUTA}/{id}")).into_response()
            })
        },
    )
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PERMISO,"leer"),false,move|db,s|{
        let a=Alcance::de(&s)?;
        let(_,_,salida,estado,neto,datos,creador)=obtener(db,a,id)?;let datos:Value=serde_json::from_str(&datos).map_err(|_|Error::Base)?;
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3"><div class="container-fluid"><header class="factura-cabecera"><div><a href="{RUTA}" data-workspace-link="rrhh.liquidaciones.index" data-workspace-label="Liquidaciones" data-workspace-forward>Liquidaciones</a><h1>Liquidación #{id}</h1><p>{} · Salida {} · {}</p></div></header><div class="factura-distribucion"><div class="factura-cuerpo"><section class="factura-seccion"><h2>Detalle de haberes y deducciones</h2><dl class="factura-totales">"#,e(texto(&datos,"nombre_empleado")),e(&salida),e(&estado));
        for (campo,nombre) in INGRESOS.iter().chain(DEDUCCIONES.iter()) {let monto=datos["haberes"][*campo].as_u64().or_else(||datos["deducciones"][*campo].as_u64()).unwrap_or(0);write!(html,"<div><dt>{nombre}</dt><dd>USD {}</dd></div>",importe_texto(monto)).unwrap();}
        write!(html,r#"</dl><p class="mt-3">{}</p><p>{}</p></section>"#,e(texto(&datos,"motivo")),e(texto(&datos,"motivo_revision"))).unwrap();
        let puede=s.cuenta.permiso(PERMISO,"actualizar") && asientos::acceso(&s).is_ok();
        if estado=="pendiente"&&s.cuenta.permiso(PERMISO,"actualizar")&&creador!=Some(s.cuenta.usuario.id){
            write!(html,r#"<section class="factura-seccion"><h2>Revisión y reconocimiento contable</h2><form method="post" action="{RUTA}/{id}/decidir"><label class="form-label" for="liq-revision">Motivo de decisión</label><textarea id="liq-revision" class="form-control mb-3" name="motivo" maxlength="500" required></textarea>"#).unwrap();
            if datos["bruto"].as_u64().unwrap_or(0)==0 {
                html.push_str(r#"<button class="btn btn-primary" name="estado" value="aprobado">Aprobar liquidación</button> "#);
            } else if puede {
                html.push_str(&campos_devengo(db,a,&datos)?);
                html.push_str(r#"<button class="btn btn-primary" name="estado" value="aprobado">Aprobar y contabilizar</button> "#);
            } else { html.push_str(r#"<p class="alert alert-info">La aprobación con importe requiere permiso para registrar el asiento contable.</p>"#); }
            html.push_str(r#"<button class="btn btn-outline-danger" name="estado" value="rechazado" formnovalidate>Rechazar</button></form></section>"#);
        }
        if estado=="aprobado" {
            html.push_str(r#"<section class="factura-seccion"><h2>Contabilización</h2>"#);
            if let Some(devengo)=asientos::buscar(db,a,DEVENGO,id)? {
                write!(html,"<p>Reconocimiento · {}</p>",asientos::enlace(&s,devengo)).unwrap();
                if let Some(pago)=asientos::buscar(db,a,PAGO,id)? {
                    write!(html,"<p>Pago · {} · {}</p>",asientos::enlace(&s,pago),e(texto(&datos,"fecha_pago"))).unwrap();
                } else if neto>0 && puede {
                    let hoy=crate::modulos::panel::infraestructura::fecha(db)?.0;
                    let cuentas=asientos::catalogo(db,a)?;
                    write!(html,r#"<form class="row g-2" method="post" action="{RUTA}/{id}/pagar"><div class="col-md-6">{}</div><div class="col-md-6"><label class="form-label">Fecha efectiva del pago<input class="form-control" name="fecha_pago" type="date" min="{}" max="{}" value="{}" required></label></div><div class="col-12"><label class="form-label">Referencia del pago efectuado<input class="form-control" name="referencia_pago" maxlength="80" required></label></div><div class="col-12"><button class="btn btn-primary">Registrar pago y asiento</button></div></form>"#,asientos::selector(&cuentas,"banco","Caja o banco de origen","activo",true),e(&salida),e(&hoy),e(&hoy)).unwrap();
                } else if neto>0 { html.push_str("<p>Pago pendiente.</p>"); }
                else { html.push_str("<p>Sin neto por pagar.</p>"); }
            } else if datos["bruto"].as_u64().unwrap_or(0)>0 {
                html.push_str(r#"<p class="alert alert-warning">Liquidación sin asiento vinculado. Verifica primero que no exista un asiento manual en el diario.</p>"#);
                if puede { write!(html,r#"<form method="post" action="{RUTA}/{id}/contabilizar">{}<button class="btn btn-primary">Contabilizar liquidación</button></form>"#,campos_devengo(db,a,&datos)?).unwrap(); }
            } else { html.push_str("<p>Liquidación sin importe contable.</p>"); }
            html.push_str("</section>");
        }
        write!(html,r#"</div><aside class="factura-resumen"><section class="factura-seccion"><h2>Importe de liquidación</h2><dl class="factura-totales"><div><dt>Haberes</dt><dd>USD {}</dd></div><div><dt>Deducciones</dt><dd>USD {}</dd></div><div class="factura-total"><dt>Neto</dt><dd>USD {}</dd></div></dl><p class="small text-body-secondary">Documento de control interno para el acta de finiquito y pago.</p></section></aside></div></div></main>"#,importe_texto(datos["bruto"].as_u64().unwrap_or(0)),importe_texto(datos["descuentos"].as_u64().unwrap_or(0)),importe_texto(datos["neto"].as_u64().unwrap_or(0))).unwrap();
        s.pagina(db,"Detalle de liquidación",PERMISO,&html)
    }).await
}

fn campos_devengo(db: &mut Conexion, a: Alcance, datos: &Value) -> Result<String, Error> {
    let cuentas = asientos::catalogo(db, a)?;
    let mut html = String::from(r#"<div class="row g-2 mb-3">"#);
    for (campo, nombre) in INGRESOS {
        if datos["haberes"][campo].as_u64().unwrap_or(0) == 0 {
            continue;
        }
        write!(html,r#"<div class="col-md-6"><label class="form-label d-block">{nombre}<select class="form-select" name="{campo}" required><option value="">Seleccionar gasto o provisión</option>"#).unwrap();
        for (id, codigo, nombre, clase, efectivo) in &cuentas {
            if !efectivo && matches!(clase.as_str(), "gasto" | "pasivo") {
                write!(
                    html,
                    r#"<option value="{id}">{} · {}</option>"#,
                    e(codigo),
                    e(nombre)
                )
                .unwrap();
            }
        }
        html.push_str("</select></label></div>");
    }
    for (campo, nombre, clase, importe) in [
        (
            "anticipos",
            "Anticipos externos conciliados",
            "activo",
            &datos["deducciones"]["anticipos"],
        ),
        (
            "otros_descuentos",
            "Otras deducciones por pagar",
            "pasivo",
            &datos["deducciones"]["otros_descuentos"],
        ),
        (
            "neto_por_pagar",
            "Liquidación por pagar",
            "pasivo",
            &datos["neto"],
        ),
    ] {
        if importe.as_u64().unwrap_or(0) > 0 {
            write!(
                html,
                r#"<div class="col-md-6">{}</div>"#,
                asientos::selector(&cuentas, campo, nombre, clase, true)
            )
            .unwrap();
        }
    }
    html.push_str("</div>");
    Ok(html)
}

async fn decidir_web(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let entrada = match administracion::datos(r).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(PERMISO, "actualizar"),
        true,
        move |db, s| {
            decidir(db, Alcance::de(&s)?, &s, id, &entrada)?;
            Ok(if s.json {
                Json(json!({"message":"Decisión registrada."})).into_response()
            } else {
                Redirect::to(&format!("{RUTA}/{id}")).into_response()
            })
        },
    )
    .await
}
