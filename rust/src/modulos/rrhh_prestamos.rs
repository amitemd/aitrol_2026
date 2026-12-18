//! Programación y seguimiento de cuotas sobre los préstamos y anticipos de nómina.
use super::*;
use crate::vista_acceso::escapar as e;
use std::fmt::Write;

const PRESTAMOS: &str = "rrhh.prestamos.index";
const NOVEDADES: &str = "rrhh.novedades.index";
const RUTA: &str = "/rrhh/prestamos/{registro}/cuotas";

pub(super) fn rutas() -> Router<Estado> {
    Router::new().route(RUTA, get(pagina).post(programar_web))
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

fn programar(db: &mut Conexion, a: Alcance, id: u64, entrada: &Value) -> Result<u64, Error> {
    let primera = entrada["inicio"]
        .as_str()
        .filter(|f| aitrol::fiscal::fecha_iso_valida(f))
        .ok_or(Error::Campo(
            "inicio",
            "Selecciona la fecha de la primera cuota.",
        ))?;
    let cantidad = administracion::entero(&entrada["cuotas"])
        .filter(|n| (1..=60).contains(n))
        .ok_or(Error::Campo("cuotas", "Selecciona entre 1 y 60 cuotas."))?;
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
        if cantidad > disponible {
            return Err(Error::Campo(
                "cuotas",
                "El saldo es insuficiente para el número de cuotas.",
            ));
        }
        for indice in 0..cantidad {
            let fecha = fecha_cuota(db, primera, indice)?;
            if titular["salida"]
                .as_str()
                .is_some_and(|salida| fecha.as_str() > salida)
            {
                return Err(Error::Campo(
                    "inicio",
                    "El plan de cuotas supera la fecha de salida del empleado.",
                ));
            }
            let importe = disponible / cantidad + u64::from(indice < disponible % cantidad);
            gestion::guardar(
                db,
                a,
                seccion("novedades").unwrap(),
                None,
                &json!({"tipo":"cuota","titulo":format!("Cuota {} de {} · préstamo #{id}",indice+1,cantidad),"id_empleado":empleado,"id_prestamo":id,"inicio":fecha,"importe":super::importe(importe as i64)}),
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
        let filas:Vec<(u64,String,u64,String,Option<u64>)>=db.exec(format!("SELECT id,CAST(inicio AS {texto_sql}),importe,estado,id_nomina FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND seccion='novedades' AND id_prestamo=? ORDER BY inicio,id"),(a.empresa,a.sucursal,id))?;
        let datos=|n:u64|super::importe(n as i64);
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid"><header class="factura-cabecera"><div><a href="/rrhh/prestamos" data-workspace-link="rrhh.prestamos.index" data-workspace-label="Préstamos y anticipos" data-workspace-forward><i class="bi bi-arrow-left" aria-hidden="true"></i> Préstamos y anticipos</a><h1>Plan de cuotas</h1><p>{} · {}</p></div></header><div class="factura-distribucion"><div class="factura-cuerpo"><section class="factura-seccion"><h2>Cuotas del préstamo</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Fecha</th><th class="text-end">USD</th><th>Estado</th><th>Nómina</th></tr></thead><tbody>"#,e(texto(&prestamo,"empleado")),e(texto(&prestamo,"titulo")));
        for (n,fecha,importe,estado,nomina) in filas {write!(html,r#"<tr><td>{}</td><td class="text-end">{}</td><td>{}</td><td>{}</td></tr>"#,e(&fecha),datos(importe),match estado.as_str(){"aprobado"=>"Aprobada","rechazado"=>"Rechazada",_=>"Pendiente"},nomina.map_or_else(||format!(r#"<a href="/rrhh/novedades/{n}" data-workspace-link="rrhh.novedades.{n}" data-workspace-label="Cuota de préstamo" data-workspace-forward>Ver cuota</a>"#),|n|format!("Aplicada a nómina #{n}"))).unwrap();}
        html.push_str("</tbody></table></div></section>");
        if texto(&prestamo,"estado")=="aprobado"&&r.disponible()>0&&s.cuenta.permiso(NOVEDADES,"escribir") {
            write!(html,r#"<section class="factura-seccion"><h2>Programar saldo disponible</h2><p class="small text-body-secondary">Se crean novedades de nómina pendientes de aprobación. La suma del plan coincide con el saldo pendiente de programar.</p><form method="post" action="/rrhh/prestamos/{id}/cuotas" class="row g-3"><div class="col-md-5"><label for="cuota-inicio" class="form-label">Primera cuota</label><input id="cuota-inicio" name="inicio" type="date" min="{}" class="form-control" required></div><div class="col-md-4"><label for="cuotas-numero" class="form-label">Número de cuotas mensuales</label><input id="cuotas-numero" name="cuotas" type="number" min="1" max="60" class="form-control" required></div><div class="col-12"><button class="btn btn-primary" type="submit">Programar cuotas</button></div></form></section>"#,e(texto(&prestamo,"inicio"))).unwrap();
        }
        write!(html,r#"</div><aside class="factura-resumen"><section class="factura-seccion"><h2><i class="bi bi-wallet2" aria-hidden="true"></i> Saldo del préstamo</h2><dl class="factura-totales"><div><dt>Importe original</dt><dd>USD {}</dd></div><div><dt>Aplicado a nómina</dt><dd>USD {}</dd></div><div><dt>Programado</dt><dd>USD {}</dd></div><div class="factura-total"><dt>Por programar</dt><dd>USD {}</dd></div></dl></section></aside></div></div></main>"#,datos(r.importe),datos(r.aplicada),datos(r.programada),datos(r.disponible())).unwrap();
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
