//! Programación y seguimiento de cuotas sobre los préstamos y anticipos de nómina.
use super::*;
use crate::vista_acceso::escapar as e;
use std::fmt::Write;

const PRESTAMOS: &str = "rrhh.prestamos.index";
const NOVEDADES: &str = "rrhh.novedades.index";
const RUTA: &str = "/rrhh/prestamos/{registro}/cuotas";

#[cfg(test)]
mod pruebas {
    use super::calcular;

    #[test]
    fn diferimiento_por_capacidad_y_capital_exacto() {
        assert_eq!(
            calcular(500000, 0, 25000, 0).ok(),
            Some(vec![(25000, 0); 20])
        );
        assert_eq!(
            calcular(1001, 3, 0, 0).ok(),
            Some(vec![(334, 0), (334, 0), (333, 0)])
        );
        assert_eq!(
            calcular(10000, 0, 5100, 1200).ok(),
            Some(vec![(5000, 100), (5000, 50)])
        );
        assert_eq!(
            calcular(10000, 2, 0, 1200).ok(),
            Some(vec![(5000, 100), (5000, 50)])
        );
        assert!(calcular(10000, 0, 100, 1200).is_err());
        assert!(calcular(500000, 0, 100, 0).is_err());
        assert!(calcular(500000, 1, 100, 0).is_err());
        assert!(calcular(2, 3, 0, 0).is_err());
    }
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA, get(pagina).post(programar_web))
        .route(
            "/rrhh/prestamos/{registro}/desembolso",
            post(asientos::desembolso),
        )
}

struct Resumen {
    importe: u64,
    aplicada: u64,
    programada: u64,
}
impl Resumen {
    fn disponible(&self) -> u64 {
        self.importe
            .saturating_sub(self.aplicada.saturating_add(self.programada))
    }
}

fn resumen(db: &mut Conexion, a: Alcance, id: u64, importe: u64) -> Result<Resumen, Error> {
    let entero = db.sql("UNSIGNED", "BIGINT");
    let(aplicada,programada):(u64,u64)=db.exec_first(format!("SELECT CAST(COALESCE(SUM(CASE WHEN id_nomina IS NOT NULL THEN importe ELSE 0 END),0) AS {entero}),CAST(COALESCE(SUM(CASE WHEN id_nomina IS NULL AND estado IN ('pendiente','aprobado') THEN importe ELSE 0 END),0) AS {entero}) FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND seccion='novedades' AND tipo='cuota' AND id_prestamo=?"),(a.empresa,a.sucursal,id))?.unwrap_or_default();
    Ok(Resumen {
        importe,
        aplicada,
        programada,
    })
}

fn fecha_cuota(db: &mut Conexion, primera: &str, meses: u64) -> Result<String, Error> {
    let anio = primera[..4].parse::<u64>().map_err(|_| Error::Base)?;
    let mes = primera[5..7].parse::<u64>().map_err(|_| Error::Base)?;
    let dia = primera[8..10].parse::<u64>().map_err(|_| Error::Base)?;
    let absoluto = anio * 12 + mes - 1 + meses;
    let inicio = format!("{:04}-{:02}-01", absoluto / 12, absoluto % 12 + 1);
    let fin = nomina::fin_mes(db, &inicio)?;
    let ultimo = fin[8..10].parse::<u64>().map_err(|_| Error::Base)?;
    Ok(format!("{}-{:02}", &inicio[..7], dia.min(ultimo)))
}

fn decimal(v: &Value, campo: &'static str) -> Result<u64, Error> {
    let valor = match &v[campo] {
        Value::Null => return Ok(0),
        Value::String(s) if s.trim().is_empty() => return Ok(0),
        Value::String(s) => s.trim().replace(',', "."),
        otro => otro.to_string(),
    };
    gestion::centavos(&valor)
        .map(|n| n as u64)
        .ok_or(Error::Campo(
            campo,
            "Usa un valor positivo con hasta dos decimales.",
        ))
}

/// Capital en centavos y tasa nominal anual en puntos básicos. Redondeo mensual a centavos.
fn calcular(saldo: u64, plazo: u64, tope: u64, tasa: u64) -> Result<Vec<(u64, u64)>, Error> {
    if (plazo == 0) == (tope == 0) || plazo > 60 || plazo > saldo {
        return Err(Error::Campo(
            "cuotas",
            "Indica solo una opción válida. Usa entre 1 y 60 meses o una cuota máxima que cubra el préstamo en 60 meses.",
        ));
    }
    if tasa > 10000 {
        return Err(Error::Campo("tasa", "Revisa la tasa anual del convenio."));
    }
    let mut restante = saldo;
    let mut filas = Vec::new();
    for i in 0..60 {
        let interes = (restante * tasa + 60000) / 120000;
        let capital = if plazo != 0 {
            saldo / plazo + u64::from(i < saldo % plazo)
        } else {
            tope.saturating_sub(interes).min(restante)
        };
        if capital == 0 {
            return Err(Error::Campo(
                "cuota_maxima",
                "La cuota debe cubrir el interés y reducir el capital.",
            ));
        }
        filas.push((capital, interes));
        restante -= capital;
        if restante == 0 {
            return Ok(filas);
        }
    }
    Err(Error::Campo(
        "cuota_maxima",
        "Con esta cuota se necesitan más de 60 meses. Revisa el acuerdo.",
    ))
}

pub(super) fn verificar_interes(db: &mut Conexion, a: Alcance, cuota: &Value) -> Result<(), Error> {
    let id = administracion::entero(&cuota["id_prestamo"]).ok_or(NO_ENCONTRADO)?;
    let p = registro(db, a, seccion("prestamos").unwrap(), id)?;
    let r = resumen(db, a, id, numero(&p, "importe") as u64)?;
    let anterior=db.exec_first::<u64,_>("SELECT id FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND seccion='novedades'
        AND tipo='cuota' AND id_prestamo=? AND inicio<? AND id_nomina IS NULL AND estado IN ('pendiente','aprobado') LIMIT 1",
        (a.empresa,a.sucursal,id,texto(cuota,"inicio")))?.is_some();
    let saldo = r.importe.saturating_sub(r.aplicada);
    if anterior
        || (saldo * numero(cuota, "tasa_anual_pb") as u64 + 60000) / 120000
            != numero(cuota, "interes_cuota") as u64
    {
        return Err(Error::Campo(
            "estado",
            "Revisa las cuotas anteriores y el saldo antes de aprobar el interés de este mes.",
        ));
    }
    Ok(())
}

fn programar(db: &mut Conexion, a: Alcance, id: u64, entrada: &Value) -> Result<u64, Error> {
    let primera = entrada["inicio"]
        .as_str()
        .filter(|f| aitrol::fiscal::fecha_iso_valida(f))
        .ok_or(Error::Campo(
            "inicio",
            "Selecciona la fecha de la primera cuota.",
        ))?;
    let plazo = if entrada["cuotas"].is_null() || entrada["cuotas"] == "" {
        0
    } else {
        administracion::entero(&entrada["cuotas"])
            .filter(|v| *v > 0)
            .ok_or(Error::Campo("cuotas", "Indica un número de meses válido."))?
    };
    let tope = decimal(entrada, "cuota_maxima")?;
    let tasa = decimal(entrada, "tasa")?;
    transaccion_empresa(db, a.empresa, |db| {
        let prestamo = registro(db, a, seccion("prestamos").unwrap(), id)?;
        if texto(&prestamo, "estado") != "aprobado" {
            return Err(Error::Conflicto(
                "Aprueba el préstamo antes de programar cuotas.",
            ));
        }
        if primera < texto(&prestamo, "inicio") {
            return Err(Error::Campo(
                "inicio",
                "La primera cuota debe ser posterior o igual al desembolso.",
            ));
        }
        let empleado = administracion::entero(&prestamo["id_empleado"]).ok_or(NO_ENCONTRADO)?;
        let titular = registro(db, a, seccion("empleados").unwrap(), empleado)?;
        let r = resumen(db, a, id, numero(&prestamo, "importe") as u64)?;
        let disponible = r.disponible();
        if disponible == 0 {
            return Err(Error::Conflicto(
                "El préstamo ya tiene todas sus cuotas aplicadas o programadas.",
            ));
        }
        if r.programada > 0 {
            return Err(Error::Conflicto(
                "Ya hay cuotas sin aplicar. Revisa el plan antes de volver a programar.",
            ));
        }
        if texto(&prestamo, "tipo") == "anticipo" && tasa != 0 {
            return Err(Error::Campo(
                "tasa",
                "Un anticipo de remuneración no admite intereses.",
            ));
        }
        let autorizacion = gestion::requerido(entrada, "autorizacion", 120)?;
        let plan = calcular(disponible, plazo, tope, tasa)?;
        let cantidad = plan.len() as u64;
        let ultima = fecha_cuota(db, primera, cantidad - 1)?;
        let primer_mes = format!("{}-01", &primera[..7]);
        if db.exec_first::<u64,_>("SELECT id FROM rh_nominas WHERE id_empresa=? AND id_sucursal=? AND periodo BETWEEN ? AND ? AND estado IN ('cerrada','pagada') LIMIT 1",(a.empresa,a.sucursal,primer_mes,&ultima))?.is_some() {
            return Err(Error::Campo("inicio","El plan incluye un mes con nómina cerrada. Elige el primer mes abierto."));
        }
        for (indice, (importe, interes)) in plan.into_iter().enumerate() {
            let fecha = fecha_cuota(db, primera, indice as u64)?;
            if titular["salida"]
                .as_str()
                .is_some_and(|salida| fecha.as_str() > salida)
            {
                return Err(Error::Campo(
                    "inicio",
                    "El plan de cuotas supera la fecha de salida del empleado.",
                ));
            }
            a.insertar(
                db,
                "rh_procesos",
                &[
                    ("seccion", "novedades".into()),
                    ("tipo", "cuota".into()),
                    (
                        "titulo",
                        format!("Cuota {} de {} · préstamo #{id}", indice + 1, cantidad).into(),
                    ),
                    ("id_empleado", empleado.into()),
                    ("id_prestamo", id.into()),
                    ("inicio", fecha.into()),
                    ("importe", importe.into()),
                    ("interes_cuota", interes.into()),
                    ("tasa_anual_pb", tasa.into()),
                    ("autorizacion_descuento", autorizacion.into()),
                    ("detalle", autorizacion.into()),
                ],
            )?;
        }
        Ok(cantidad)
    })
}

async fn pagina(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PRESTAMOS,"leer"),false,move|db,s| {
        let a=Alcance::de(&s)?;
        let prestamo=registro(db,a,seccion("prestamos").unwrap(),id)?;
        let r=resumen(db,a,id,numero(&prestamo,"importe") as u64)?;
        let texto_sql=db.sql("CHAR","TEXT");
        let filas=registros(db,&format!("'id',c.id,'fecha',CAST(c.inicio AS {texto_sql}),'capital',c.importe,'interes',c.interes_cuota,'tasa',c.tasa_anual_pb,'estado',c.estado,'nomina',c.id_nomina,'rol',r.id,'autorizacion',c.autorizacion_descuento"),
            "FROM rh_procesos c LEFT JOIN rh_roles r ON r.id_empresa=c.id_empresa AND r.id_sucursal=c.id_sucursal AND r.id_nomina=c.id_nomina AND r.id_empleado=c.id_empleado
            WHERE c.id_empresa=? AND c.id_sucursal=? AND c.seccion='novedades' AND c.tipo='cuota' AND c.id_prestamo=? ORDER BY c.inicio,c.id",
            (a.empresa,a.sucursal,id))?;
        let datos=|n:u64|super::importe(n as i64);
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
        <header class="factura-cabecera"><div><a href="/rrhh/prestamos" data-workspace-link="rrhh.prestamos.index" data-workspace-label="Préstamos y anticipos" data-workspace-forward><i class="bi bi-arrow-left"></i> Préstamos y anticipos</a>
        <h1>Plan de cuotas · #{id}</h1><p>{} · {} · {}</p></div></header>
        <div class="factura-distribucion"><div class="factura-cuerpo">"#,e(texto(&prestamo,"empleado")),e(texto(&prestamo,"titulo")),e(texto(&prestamo,"estado")));
        if texto(&prestamo,"estado")=="aprobado" {
            asientos::panel_prestamo(db,a,&s,id,&prestamo,&mut html)?;
        }
        if texto(&prestamo,"estado")=="aprobado" && r.disponible()>0 && r.programada==0 && s.cuenta.permiso(NOVEDADES,"escribir") {
            let tasa=if texto(&prestamo,"tipo")=="anticipo" {"readonly"}else{""};
            write!(html,r#"<section class="factura-seccion"><h2>Programar saldo disponible</h2>
            <form method="post" action="/rrhh/prestamos/{id}/cuotas" class="row g-3" data-plan-prestamo="{}">
            <div class="col-md-6"><label for="cuota-inicio" class="form-label">Primera cuota</label><input id="cuota-inicio" name="inicio" type="date" min="{}" class="form-control" required></div>
            <div class="col-md-6"><label class="form-label" for="tasa">Interés nominal anual (%)</label><input class="form-control" name="tasa" id="tasa" type="number" min="0" max="100" step="0.01" value="0" {tasa}></div>
            <div class="col-12 small text-body-secondary">0 % sin interés. Solo para préstamos con tasa pactada y verificada. Se calcula sobre el saldo de cada mes. Los anticipos no generan intereses.</div>
            <div class="col-md-6"><label for="cuotas-numero" class="form-label">Número de meses</label><input id="cuotas-numero" name="cuotas" type="number" min="1" max="60" class="form-control" placeholder="Ej. 20"></div>
            <div class="col-md-6"><label for="tope" class="form-label">O cuota máxima mensual (USD)</label><input id="tope" name="cuota_maxima" type="number" min="0.01" step="0.01" max="9999999.99" class="form-control" placeholder="Ej. 250.00"></div>
            <div class="col-12"><output class="d-block alert alert-info mb-0" aria-live="polite">Indica los meses o el máximo que puede pagar cada mes, incluido el interés.</output></div>
            <div class="col-12"><label class="form-label" for="autorizacion">Referencia de la autorización de descuento del empleado</label><input name="autorizacion" id="autorizacion" class="form-control" maxlength="120" required></div>
            <div class="col-12">Cada cuota debe aprobarse en Novedades de nómina antes de cerrar el rol.</div>
            <div class="col-12"><button class="btn btn-primary" type="submit">Programar cuotas</button></div></form></section><script defer src="/rrhh-prestamos.js"></script>"#,r.disponible(),e(texto(&prestamo,"inicio"))).unwrap();
        }
        html.push_str(r#"<section class="factura-seccion"><h2>Historial de cuotas</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Fecha</th><th class="text-end">Capital</th><th class="text-end">Interés</th><th class="text-end">Total USD</th><th>Estado</th><th>Documento</th></tr></thead><tbody>"#);
        if filas.is_empty(){ html.push_str(r#"<tr><td colspan="6">Sin cuotas registradas.</td></tr>"#); }
        let mut intereses=0;
        for f in filas {
            let n=numero(&f,"id");
            let capital=numero(&f,"capital");
            let interes=numero(&f,"interes");
            let mut estado=match texto(&f,"estado"){"aprobado"=>"Aprobada","rechazado"=>"Rechazada",_=>"Pendiente"};
            if estado!="Rechazada"{intereses+=interes;}
            let mut doc=format!("Cuota #{n}");
            if let Some(nomina)=f["nomina"].as_u64(){
                estado="Aplicada";
                doc=format!("Nómina #{nomina}");
                if let Some(rol)=f["rol"].as_u64().filter(|_|s.cuenta.permiso("rrhh.roles.index","leer")){
                    write!(doc,r#" · <a href="/rrhh/roles/{rol}" data-workspace-link="rrhh.roles.{rol}" data-workspace-label="Rol de pago" data-workspace-forward>Rol #{rol}</a>"#).unwrap();
                }
            }else if s.cuenta.permiso(NOVEDADES,"leer"){
                doc=format!(r#"<a href="/rrhh/novedades/{n}" data-workspace-link="rrhh.novedades.{n}" data-workspace-label="Cuota de préstamo" data-workspace-forward>Ver cuota #{n}</a>"#);
            }
            write!(html,r#"<tr><td>{}<small class="d-block text-body-secondary">{}</small></td><td class="text-end">{}</td><td class="text-end">{}<small class="d-block">{} % anual</small></td><td class="text-end fw-semibold">{}</td><td>{estado}</td><td>{doc}</td></tr>"#,
            e(texto(&f,"fecha")), e(texto(&f,"autorizacion")),importe(capital),importe(interes),importe(numero(&f,"tasa")),importe(capital+interes)).unwrap();
        }
        write!(html,r#"</tbody></table></div></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2>Saldo del préstamo</h2><dl class="factura-totales">
        <div><dt>Importe original</dt><dd>USD {}</dd></div><div><dt>Capital descontado</dt><dd>USD {}</dd></div>
        <div class="factura-total"><dt>Saldo de capital</dt><dd>USD {}</dd></div>
        <div><dt>Capital programado</dt><dd>USD {}</dd></div><div><dt>Por programar</dt><dd>USD {}</dd></div>
        <div><dt>Interés del plan</dt><dd>USD {}</dd></div></dl><p class="small">Solo el cierre de nómina reduce el saldo.</p></section></aside></div></div></main>"#,
        datos(r.importe),datos(r.aplicada),datos(r.importe.saturating_sub(r.aplicada)),datos(r.programada),datos(r.disponible()),importe(intereses)).unwrap();
        s.pagina(db,"Plan de cuotas de préstamo",PRESTAMOS,&html)
    }).await
}

async fn programar_web(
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
        Acceso::Operativo(NOVEDADES, "escribir"),
        true,
        move |db, s| {
            if !s.cuenta.permiso(PRESTAMOS, "leer") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let cuotas = programar(db, Alcance::de(&s)?, id, &entrada)?;
            Ok(if s.json {
                (StatusCode::CREATED, Json(json!({"data":{"cuotas":cuotas}}))).into_response()
            } else {
                Redirect::to(&format!("/rrhh/prestamos/{id}/cuotas")).into_response()
            })
        },
    )
    .await
}
