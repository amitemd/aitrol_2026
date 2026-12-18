//! Programación y seguimiento de cuotas sobre los préstamos y anticipos de nómina.
use super::*;
use crate::vista_acceso::escapar as e;
use std::fmt::Write;

const PRESTAMOS: &str = "rrhh.prestamos.index";
const NOVEDADES: &str = "rrhh.novedades.index";
const BENEFICIOS: &str = "rrhh.decimos.index";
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
        .route("/rrhh/prestamos/{registro}/abonos", post(abono_web))
        .route("/rrhh/prestamos/{registro}/cobros", post(asientos::cobro))
        .route(
            "/rrhh/prestamos/{registro}/desembolso",
            post(asientos::desembolso),
        )
        .route("/rrhh/prestamos/{registro}/rectificar-desembolso", post(asientos::rectificar_desembolso))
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
    let(aplicada,programada):(u64,u64)=db.exec_first(format!("SELECT CAST(COALESCE(SUM(CASE WHEN id_nomina IS NOT NULL OR seccion='cobros' THEN importe ELSE 0 END),0) AS {entero}),CAST(COALESCE(SUM(CASE WHEN seccion='novedades' AND id_nomina IS NULL AND estado IN ('pendiente','aprobado') THEN importe ELSE 0 END),0) AS {entero}) FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND seccion IN ('novedades','cobros') AND tipo='cuota' AND id_prestamo=?"),(a.empresa,a.sucursal,id))?.unwrap_or_default();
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

pub(super) fn decimal(v: &Value, campo: &'static str) -> Result<u64, Error> {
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

pub(super) fn verificar_cuota(db: &mut Conexion, a: Alcance, cuota: &Value) -> Result<(), Error> {
    let id = administracion::entero(&cuota["id_prestamo"]).ok_or(NO_ENCONTRADO)?;
    let mes = format!("{}-01", &texto(cuota, "inicio")[..7]);
    if numero(cuota, "tasa_anual_pb") == 0 {
        if db.exec_first::<u64,_>("SELECT id FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND id_prestamo=?
            AND inicio<? AND id_beneficio IS NOT NULL AND id_nomina IS NULL AND estado IN ('pendiente','aprobado') LIMIT 1",
            (a.empresa,a.sucursal,id,&mes))?.is_some() {
            return Err(Error::Campo("estado","Resuelve el abono de un mes anterior antes de aprobar esta cuota."));
        }
        return Ok(());
    }
    let p = registro(db, a, seccion("prestamos").unwrap(), id)?;
    let r = resumen(db, a, id, numero(&p, "importe") as u64)?;
    let anterior=db.exec_first::<u64,_>("SELECT id FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND seccion='novedades'
        AND tipo='cuota' AND id_prestamo=? AND inicio<? AND (id_beneficio IS NULL OR inicio<?)
        AND id_nomina IS NULL AND estado IN ('pendiente','aprobado') LIMIT 1",
        (a.empresa,a.sucursal,id,texto(cuota,"inicio"),&mes))?.is_some();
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
    let modo = texto(entrada, "calcular_por");
    if !matches!(modo, "" | "cuota" | "meses") {
        return Err(Error::Campo("calcular_por", "Elige meses o cuota mensual."));
    }
    let plazo = if modo == "cuota" || entrada["cuotas"].is_null() || entrada["cuotas"] == "" {
        0
    } else {
        administracion::entero(&entrada["cuotas"])
            .filter(|v| *v > 0)
            .ok_or(Error::Campo("cuotas", "Indica un número de meses válido."))?
    };
    let tope = if modo == "meses" {
        0
    } else {
        decimal(entrada, "cuota_maxima")?
    };
    let tasa = decimal(entrada, "tasa")?;
    transaccion_empresa(db, a.empresa, |db| {
        let prestamo = registro(db, a, seccion("prestamos").unwrap(), id)?;
        if texto(&prestamo, "estado") != "aprobado" {
            return Err(Error::Conflicto(
                "Aprueba el préstamo antes de programar cuotas.",
            ));
        }
        let tipo_fecha = db.sql("CHAR", "TEXT");
        let entrega: Option<String> = db.exec_first(format!("SELECT CAST(fecha AS {tipo_fecha}) FROM co_asientos WHERE id_empresa=? AND origen='rrhh.prestamo' AND id_origen=?"), (a.empresa,id))?;
        let fecha_minima = entrega.as_deref().unwrap_or_default().max(texto(&prestamo,"inicio"));
        if primera < fecha_minima {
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
        let tipo = db.sql("CHAR", "TEXT");
        if let Some((periodo,estado))=db.exec_first::<(String,String),_>(format!("SELECT CAST(periodo AS {tipo}),estado FROM rh_nominas WHERE id_empresa=? AND id_sucursal=? AND periodo BETWEEN ? AND ? AND estado IN ('cerrada','pagada') ORDER BY periodo LIMIT 1"),(a.empresa,a.sucursal,primer_mes,&ultima))? {
            return Err(Error::CampoDetallado("inicio".into(),format!("La nómina de {} está {estado}. Elige un mes abierto o revisa la nómina en RR. HH.",&periodo[..7])));
        }
        for (indice, (importe, interes)) in plan.into_iter().enumerate() {
            let fecha = fecha_cuota(db, primera, indice as u64)?;
            if titular["salida"]
                .as_str()
                .is_some_and(|salida| fecha.as_str() > salida)
            {
                return Err(Error::CampoDetallado(
                    "inicio".into(),
                    format!(
                        "La cuota del {fecha} supera la fecha de salida del empleado ({}). Revisa el plazo o la ficha del empleado.",
                        texto(&titular, "salida")
                    ),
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

pub(super) fn nombre_beneficio(tipo: &str) -> Option<&'static str> {
    match tipo {
        "decimo-tercero" => Some("Décimo tercero"),
        "decimo-cuarto" => Some("Décimo cuarto"),
        "utilidades" => Some("Utilidades"),
        "vacaciones-pago" => Some("Vacaciones · importe reconocido"),
        "beneficio" => Some("Otro beneficio"),
        _ => None,
    }
}

pub(super) fn reservado(db: &mut Conexion, a: Alcance, id: u64, fin: String) -> Result<u64, Error> {
    // Reservar el plan hasta el último compromiso, incluso si se solicitan abonos en orden inverso.
    let compromisos=registros(db,"'fecha',inicio,'interes',interes_cuota",
                "FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND id_prestamo=? AND seccion='novedades' AND tipo='cuota'
                 AND id_nomina IS NULL AND inicio>? AND estado IN ('pendiente','aprobado')
                 AND (id_beneficio IS NOT NULL OR estado='aprobado' OR tasa_anual_pb IS NULL) ORDER BY inicio DESC",
                (a.empresa,a.sucursal,id,&fin))?;
    if compromisos.iter().any(|c| numero(c, "interes") > 0) {
        return Err(Error::Campo(
            "abono",
            "El abono cambiaría intereses ya aprobados. Revisa el plan.",
        ));
    }
    let hasta = match compromisos.first() {
        Some(c) => nomina::fin_mes(db, &format!("{}-01", &texto(c, "fecha")[..7]))?,
        None => fin,
    };
    let entero = db.sql("UNSIGNED", "BIGINT");
    let reservado:u64=db.exec_first(format!("SELECT CAST(COALESCE(SUM(importe),0) AS {entero}) FROM rh_procesos
              WHERE id_empresa=? AND id_sucursal=? AND seccion IN ('novedades','cobros') AND tipo='cuota' AND id_prestamo=? AND estado<>'rechazado'
              AND (seccion='cobros' OR id_nomina IS NOT NULL OR inicio<=?)"),(a.empresa,a.sucursal,id,&hasta))?.unwrap_or_default();
    Ok(reservado)
}

async fn abono_web(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    r: Request,
) -> Response {
    let v = match administracion::datos(r).await {
        Ok(v) => v,
        Err(error) => return error,
    };
    administracion::ejecutar(estado,headers,Acceso::Operativo(NOVEDADES,"escribir"),true,move|db,s|{
        if !s.cuenta.permiso(PRESTAMOS,"leer") || !s.cuenta.permiso(BENEFICIOS,"leer") {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        let a=Alcance::de(&s)?;
        let origen=administracion::entero(&v["id_beneficio"]).ok_or(Error::Campo("id_beneficio","Selecciona un beneficio aprobado."))?;
        let monto=decimal(&v,"abono")?;
        let permiso=gestion::requerido(&v,"autorizacion_abono",120)?;
        let cuota=transaccion_empresa(db,a.empresa,|db|{
            let p=registro(db,a,seccion("prestamos").unwrap(),id)?;
            let b=registro(db,a,seccion("decimos").unwrap(),origen)?;
            let concepto=nombre_beneficio(texto(&b,"tipo")).ok_or(NO_ENCONTRADO)?;
            let fecha=texto(&b,"inicio");
            if p["id_empleado"]!=b["id_empleado"] || texto(&p,"tipo")!="prestamo" {return Err(NO_ENCONTRADO);}
            if texto(&p,"estado")!="aprobado" || texto(&b,"estado")!="aprobado" || !b["id_nomina"].is_null() || fecha<texto(&p,"inicio") {
                return Err(Error::Conflicto("Revisa el préstamo y el beneficio aprobado pendiente de pago."));
            }
            let mes=format!("{}-01",&fecha[..7]);
            if db.exec_first::<u64,_>("SELECT id FROM rh_nominas WHERE id_empresa=? AND id_sucursal=? AND periodo=? AND estado IN ('cerrada','pagada')",(a.empresa,a.sucursal,&mes))?.is_some() {
                return Err(Error::Conflicto("La nómina del beneficio ya está cerrada."));
            }
            if db.exec_first::<u64,_>("SELECT id FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND id_beneficio=? AND estado<>'rechazado' LIMIT 1",(a.empresa,a.sucursal,origen))?.is_some(){
                return Err(Error::Conflicto("Este beneficio ya tiene un abono registrado."));
            }
            let fin=nomina::fin_mes(db,&mes)?;
            let reservado=reservado(db,a,id,fin)?;
            if monto==0 || monto>numero(&b,"importe") as u64 || reservado+monto>numero(&p,"importe") as u64 {
                return Err(Error::Campo("abono","Revisa el importe del beneficio y el capital disponible después de las cuotas comprometidas."));
            }
            a.insertar(db,"rh_procesos",&[
                ("seccion","novedades".into()),("tipo","cuota".into()),("id_prestamo",id.into()),
                ("id_empleado",numero(&p,"id_empleado").into()),("id_beneficio",origen.into()),("inicio",fecha.into()),
                ("titulo",format!("Abono · {concepto} #{origen} · préstamo #{id}").into()),
                ("importe",monto.into()),("tasa_anual_pb",0.into()),("autorizacion_descuento",permiso.into()),
            ])
        })?;
        Ok(if s.json {(StatusCode::CREATED,Json(json!({"data":{"abono":cuota}}))).into_response()}
           else {Redirect::to(&format!("/rrhh/prestamos/{id}/cuotas")).into_response()})
    }).await
}

// Se ejecuta dentro de la transacción de cierre. Conserva las cuotas ya aplicadas.
pub(super) fn ajustar_plan(
    db: &mut Conexion,
    a: Alcance,
    id: u64,
    hasta: &str,
) -> Result<Vec<Value>, Error> {
    let mut cambios = Vec::new();
    let p = registro(db, a, seccion("prestamos").unwrap(), id)?;
    let r = resumen(db, a, id, numero(&p, "importe") as u64)?;
    let mut saldo = r.importe.saturating_sub(r.aplicada);
    let futuras = registros(
        db,
        "'id',id,'capital',importe,'tasa',tasa_anual_pb,'interes',interes_cuota,'estado',estado,'beneficio',id_beneficio,'detalle',detalle",
        "FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND seccion='novedades' AND tipo='cuota' AND id_prestamo=? AND estado IN ('pendiente','aprobado') AND id_nomina IS NULL ORDER BY inicio,id",
        (a.empresa, a.sucursal, id),
    )?;
    for f in futuras {
        if !f["beneficio"].is_null() {
            continue;
        }
        let anterior = numero(&f, "capital") as u64;
        let capital = anterior.min(saldo);
        let interes = (saldo * numero(&f, "tasa") as u64 + 60000) / 120000;
        saldo -= capital;
        if capital == anterior && interes == numero(&f, "interes") as u64 {
            continue;
        }
        if texto(&f, "estado") != "pendiente" || f["tasa"].is_null() {
            return Err(Error::Campo(
                "estado",
                "El abono afecta una cuota manual o aprobada. Revisa el plan antes de cerrar.",
            ));
        }
        let cuota = numero(&f, "id") as u64;
        cambios.push(json!({"id":cuota,"capital":anterior,"interes":f["interes"],"detalle":f["detalle"],"nuevo":capital,"interes_nuevo":interes}));
        let nota = format!(
            "Ajuste por abono a capital al {hasta}. Capital anterior USD {} · interés anterior USD {}.",
            importe(anterior as i64),
            importe(numero(&f, "interes"))
        );
        if capital == 0 {
            let marca = marca(db);
            db.exec_drop(&format!("UPDATE rh_procesos SET estado='rechazado',detalle=?,resuelto_por=?,resuelto_at={marca},updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(nota,a.usuario,a.empresa,a.sucursal,cuota))?;
        } else {
            a.actualizar(
                db,
                "rh_procesos",
                cuota,
                &[
                    ("importe", capital.into()),
                    ("interes_cuota", interes.into()),
                    ("detalle", nota.into()),
                ],
            )?;
        }
    }
    Ok(cambios)
}

pub(super) fn estado_cuenta(
    db: &mut Conexion,
    a: Alcance,
    p: &Value,
    html: &mut String,
) -> Result<(), Error> {
    let id = numero(p, "id") as u64;
    let hoy = crate::modulos::panel::infraestructura::fecha(db)?.0;
    let cuotas=registros(db,"'capital',c.importe,'interes',c.interes_cuota,'fecha',c.inicio,'nomina',c.id_nomina,'beneficio',b.tipo,'recibo',c.referencia_cobro",
        "FROM rh_procesos c LEFT JOIN rh_nominas n ON n.id=c.id_nomina AND n.id_empresa=c.id_empresa AND n.id_sucursal=c.id_sucursal
         LEFT JOIN rh_procesos b ON b.id=c.id_beneficio AND b.id_empresa=c.id_empresa AND b.id_sucursal=c.id_sucursal AND b.id_empleado=c.id_empleado
         WHERE c.id_empresa=? AND c.id_sucursal=? AND c.id_prestamo=? AND c.id_empleado=? AND c.seccion IN ('novedades','cobros') AND c.tipo='cuota' AND (c.id_nomina IS NOT NULL OR c.seccion='cobros')
         ORDER BY COALESCE(n.cerrada_at,c.created_at),c.id",(a.empresa,a.sucursal,id,numero(p,"id_empleado")))?;
    let total = numero(p, "importe");
    let mut saldo = total;
    let mut intereses = 0;
    let mut filas = Vec::new();
    for c in cuotas {
        let capital = numero(&c, "capital");
        let interes = numero(&c, "interes");
        saldo -= capital;
        intereses += interes;
        filas.push(format!(r#"<tr><td>{}<small class="d-block text-body-secondary">{}</small></td><td>{}</td><td>{}</td><td class="fw-semibold">{}</td><td>{}</td></tr>"#,
            e(texto(&c,"fecha")),if let Some(ref_pago)=c["recibo"].as_str(){format!("Pago externo · {}",e(ref_pago))}else{format!("{} · Nómina #{}",nombre_beneficio(texto(&c,"beneficio")).unwrap_or("Cuota"),numero(&c,"nomina"))},importe(capital),importe(interes),importe(capital+interes),importe(saldo)));
    }
    let titulo = if texto(p, "tipo") == "anticipo" {
        "Total del anticipo"
    } else {
        "Total del préstamo"
    };
    write!(html,r#"<section class="mt-3 border-top pt-3"><div class="d-flex justify-content-between align-items-center mb-2"><h2 class="h6 mb-0">Estado de cuenta</h2><small class="text-body-secondary">Al {}</small></div><div class="row g-2">"#,e(&hoy)).unwrap();
    for (nombre, valor, color) in [
        (titulo, total, "body"),
        ("Total pagado", total - saldo + intereses, "success"),
        ("Saldo a la fecha", saldo, "primary"),
    ] {
        write!(html,r#"<div class="col-sm-4"><div class="border rounded p-2 h-100 text-end"><small>{nombre}</small><strong class="d-block text-{color}">USD {}</strong></div></div>"#,importe(valor)).unwrap();
    }
    write!(html,r#"</div><p class="small text-body-secondary my-2">Capital pagado USD {} · Interés pagado USD {}. El saldo incluye el capital aplicado por nómina y los pagos externos confirmados.</p>"#,importe(total-saldo),importe(intereses)).unwrap();
    if filas.is_empty() {
        html.push_str("<p class=\"small mb-0\">Sin pagos aplicados.</p>");
    } else {
        html.push_str(r#"<div class="table-responsive"><table class="table table-sm align-middle text-end small mb-0"><caption class="caption-top">Pagos aplicados (USD)</caption><thead><tr><th>Cuota</th><th>Capital</th><th>Interés</th><th>Pagado</th><th>Saldo</th></tr></thead><tbody>"#);
        for fila in filas.iter().rev() {
            html.push_str(fila);
        }
        html.push_str("</tbody></table></div>");
    }
    write!(html,r#"<a class="btn btn-sm btn-outline-primary mt-2" href="/rrhh/prestamos/{id}/cuotas" data-workspace-link="rrhh.prestamos.{id}.cuotas" data-workspace-label="Plan de cuotas" data-workspace-forward>Plan de cuotas</a></section>"#).unwrap();
    Ok(())
}

async fn pagina(State(estado): State<Estado>, headers: HeaderMap, Path(id): Path<u64>) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(PRESTAMOS,"leer"),false,move|db,s| {
        let a=Alcance::de(&s)?;
        let prestamo=registro(db,a,seccion("prestamos").unwrap(),id)?;
        let r=resumen(db,a,id,numero(&prestamo,"importe") as u64)?;
        let texto_sql=db.sql("CHAR","TEXT");
        let filas=registros(db,&format!("'id',c.id,'fecha',CAST(c.inicio AS {texto_sql}),'capital',c.importe,'interes',c.interes_cuota,'tasa',c.tasa_anual_pb,'estado',c.estado,'nomina',c.id_nomina,'rol',r.id,'autorizacion',c.autorizacion_descuento,'beneficio',c.id_beneficio,'titulo',c.titulo,'recibo',c.referencia_cobro,'asiento',j.id,'numero',j.numero"),
            "FROM rh_procesos c LEFT JOIN rh_roles r ON r.id_empresa=c.id_empresa AND r.id_sucursal=c.id_sucursal AND r.id_nomina=c.id_nomina AND r.id_empleado=c.id_empleado
            LEFT JOIN co_asientos j ON j.id_empresa=c.id_empresa AND j.origen='rrhh.cobro' AND j.id_origen=c.id
            WHERE c.id_empresa=? AND c.id_sucursal=? AND c.seccion IN ('novedades','cobros') AND c.tipo='cuota' AND c.id_prestamo=? ORDER BY c.inicio,c.id",
            (a.empresa,a.sucursal,id))?;
        let datos=|n:u64|super::importe(n as i64);
        let mut html=format!(r#"<link rel="stylesheet" href="/factura-venta.css"><main class="app-content factura-venta py-3 py-lg-4"><div class="container-fluid">
        <header class="factura-cabecera"><div><a href="/rrhh/prestamos" data-workspace-link="rrhh.prestamos.index" data-workspace-label="Préstamos y anticipos" data-workspace-forward><i class="bi bi-arrow-left"></i> Préstamos y anticipos</a>
        <h1>Plan de cuotas · #{id}</h1><p>{} · {} · {}</p></div></header>
        <div class="factura-distribucion"><div class="factura-cuerpo">"#,e(texto(&prestamo,"empleado")),e(texto(&prestamo,"titulo")),e(texto(&prestamo,"estado")));
        if texto(&prestamo,"estado")=="aprobado" {
            asientos::panel_prestamo(db,a,&s,id,&prestamo,r.importe.saturating_sub(r.aplicada),&mut html)?;
        }
        if texto(&prestamo,"estado")=="aprobado" && r.disponible()>0 && r.programada==0 && s.cuenta.permiso(NOVEDADES,"escribir") {
            let entrega: Option<String> = db.exec_first(format!("SELECT CAST(fecha AS {texto_sql}) FROM co_asientos WHERE id_empresa=? AND origen='rrhh.prestamo' AND id_origen=?"), (a.empresa,id))?;
            let fecha_minima = entrega.as_deref().unwrap_or_default().max(texto(&prestamo,"inicio"));
            let tasa=if texto(&prestamo,"tipo")=="anticipo" {"readonly"}else{""};
            write!(html,r#"<section class="factura-seccion"><h2>Programar saldo disponible</h2>
            <form method="post" action="/rrhh/prestamos/{id}/cuotas" class="row g-3" data-plan-prestamo="{}">
            <div class="col-md-6"><label for="cuota-inicio" class="form-label">Primera cuota</label><input id="cuota-inicio" name="inicio" type="date" min="{}" class="form-control" required></div>
            <div class="col-md-6"><label class="form-label" for="tasa">Interés nominal anual (%)</label><input class="form-control" name="tasa" id="tasa" type="number" min="0" max="100" step="0.01" value="0" {tasa}></div>
            <div class="col-12 small text-body-secondary">0 % sin interés. Solo para préstamos con tasa pactada y verificada. Se calcula sobre el saldo de cada mes. Los anticipos no generan intereses.</div>
            <input type="hidden" name="calcular_por" value="">
            <div class="col-md-6"><label for="cuotas-numero" class="form-label">Número de meses <small data-auto-meses class="text-primary"></small></label><input id="cuotas-numero" name="cuotas" type="number" min="1" max="60" class="form-control" placeholder="Ej. 20"></div>
            <div class="col-md-6"><label for="tope" class="form-label">Cuota mensual (USD) <small data-auto-cuota class="text-primary"></small></label><input id="tope" name="cuota_maxima" type="number" min="0.01" step="0.01" max="9999999.99" class="form-control" placeholder="Ej. 250.00"></div>
            <div class="col-12"><output class="d-block alert alert-info mb-0" aria-live="polite">Indica los meses o el máximo que puede pagar cada mes, incluido el interés.</output></div>
            <div class="col-12"><label class="form-label" for="autorizacion">Referencia de la autorización de descuento del empleado</label><input name="autorizacion" id="autorizacion" class="form-control" maxlength="120" required></div>
            <div class="col-12">Cada cuota debe aprobarse en Novedades de nómina antes de cerrar el rol.</div>
            <div class="col-12"><button class="btn btn-primary" type="submit">Programar cuotas</button></div></form></section><script defer src="/rrhh-prestamos.js?v=20261218-plan"></script>"#,r.disponible(),e(fecha_minima)).unwrap();
        }
        if texto(&prestamo,"estado")=="aprobado" && texto(&prestamo,"tipo")=="prestamo" && r.aplicada<r.importe && s.cuenta.permiso(NOVEDADES,"escribir") && s.cuenta.permiso(BENEFICIOS,"leer"){
            let beneficios=registros(db,"'id',b.id,'tipo',b.tipo,'importe',b.importe,'fecha',b.inicio",
                "FROM rh_procesos b WHERE b.id_empresa=? AND b.id_sucursal=? AND b.id_empleado=? AND b.inicio>=? AND b.seccion='decimos'
                 AND b.estado='aprobado' AND b.id_nomina IS NULL AND b.tipo IN ('decimo-tercero','decimo-cuarto','utilidades','vacaciones-pago','beneficio')
                 AND NOT EXISTS(SELECT 1 FROM rh_procesos c WHERE c.id_empresa=b.id_empresa AND c.id_sucursal=b.id_sucursal AND c.id_beneficio=b.id AND c.estado<>'rechazado')
                 ORDER BY b.inicio,b.id",(a.empresa,a.sucursal,numero(&prestamo,"id_empleado"),texto(&prestamo,"inicio")))?;
            html.push_str(r#"<section class="factura-seccion"><h2>Cruce con beneficios</h2><p class="small">Puedes aplicar décimos, utilidades, vacaciones ya reconocidas en dinero u otro beneficio. Los días de descanso se conservan.</p>"#);
            if beneficios.is_empty(){
                html.push_str("<p>Registra y aprueba el importe en Décimos y beneficios antes de cerrar la nómina.</p>");
            }else{
                write!(html,r#"<form method="post" action="/rrhh/prestamos/{id}/abonos" class="row g-3"><div class="col-md-8"><label class="form-label d-block">Beneficio aprobado<select class="form-select" name="id_beneficio" required><option value="">Selecciona el beneficio</option>"#).unwrap();
                for b in beneficios {
                    write!(html,r#"<option value="{}">{} #{} · {} · USD {}</option>"#,numero(&b,"id"),nombre_beneficio(texto(&b,"tipo")).unwrap_or_default(),numero(&b,"id"),e(texto(&b,"fecha")),importe(numero(&b,"importe"))).unwrap();
                }
                write!(html,r#"</select></label></div><div class="col-md-4"><label class="form-label d-block">Abono a capital (USD)<input name="abono" type="number" min="0.01" max="{}" step="0.01" class="form-control" required></label></div>
                <div class="col-12"><label class="form-label d-block">Referencia de la autorización expresa del empleado<input class="form-control" name="autorizacion_abono" required maxlength="120"></label></div>
                <div class="col-12 small">Verifica la autorización y la procedencia legal. El abono se suma a la cuota del mes. Apruébalo en Novedades de nómina. Al cerrar se ajustan las cuotas futuras pendientes.</div>
                <div class="col-12"><button type="submit" class="btn btn-primary">Solicitar abono</button></div></form>"#,datos(r.importe-r.aplicada)).unwrap();
            }
            html.push_str("</section>");
        }
        html.push_str(r#"<section class="factura-seccion"><h2>Historial de cuotas</h2><div class="table-responsive"><table class="table align-middle"><thead><tr><th>Fecha</th><th class="text-end">Capital</th><th class="text-end">Interés</th><th class="text-end">Total USD</th><th>Estado</th><th>Documento</th></tr></thead><tbody>"#);
        if filas.is_empty(){ html.push_str(r#"<tr><td colspan="6">Sin cuotas registradas.</td></tr>"#); }
        let mut intereses=0;
        let mut pagados=0;
        for f in filas {
            let n=numero(&f,"id");
            let capital=numero(&f,"capital");
            let interes=numero(&f,"interes");
            let mut estado=match texto(&f,"estado"){"aprobado"=>"Aprobada","rechazado"=>"Rechazada",_=>"Pendiente"};
            if estado!="Rechazada"{intereses+=interes;}
            let mut doc=format!("Cuota #{n}");
            if let Some(recibo)=f["recibo"].as_str(){
                estado="Cobrado";
                doc=format!("Pago externo · {}<br>{}",e(recibo),asientos::enlace(&s,(numero(&f,"asiento") as u64,numero(&f,"numero") as u64)));
            }else if let Some(nomina)=f["nomina"].as_u64(){
                pagados+=interes;
                estado="Aplicada";
                doc=format!("Nómina #{nomina}");
                if let Some(rol)=f["rol"].as_u64().filter(|_|s.cuenta.permiso("rrhh.roles.index","leer")){
                    write!(doc,r#" · <a href="/rrhh/roles/{rol}" data-workspace-link="rrhh.roles.{rol}" data-workspace-label="Rol de pago" data-workspace-forward>Rol #{rol}</a>"#).unwrap();
                }
            }else if s.cuenta.permiso(NOVEDADES,"leer"){
                doc=format!(r#"<a href="/rrhh/novedades/{n}" data-workspace-link="rrhh.novedades.{n}" data-workspace-label="Cuota de préstamo" data-workspace-forward>Ver cuota #{n}</a>"#);
            }
            if !f["beneficio"].is_null(){doc=format!("{}<br>{doc}",e(texto(&f,"titulo")));}
            write!(html,r#"<tr><td>{}<small class="d-block text-body-secondary">{}</small></td><td class="text-end">{}</td><td class="text-end">{}<small class="d-block">{} % anual</small></td><td class="text-end fw-semibold">{}</td><td>{estado}</td><td>{doc}</td></tr>"#,
            e(texto(&f,"fecha")), e(texto(&f,"autorizacion")),importe(capital),importe(interes),importe(numero(&f,"tasa")),importe(capital+interes)).unwrap();
        }
        write!(html,r#"</tbody></table></div></section></div><aside class="factura-resumen"><section class="factura-seccion"><h2>Saldo del préstamo</h2><dl class="factura-totales">
        <div><dt>Importe original</dt><dd>USD {}</dd></div><div><dt>Capital pagado</dt><dd>USD {}</dd></div>
        <div><dt>Interés pagado</dt><dd>USD {}</dd></div><div><dt>Total pagado</dt><dd>USD {}</dd></div>
        <div class="factura-total"><dt>Saldo a la fecha</dt><dd>USD {}</dd></div>
        <div><dt>Capital programado</dt><dd>USD {}</dd></div><div><dt>Por programar</dt><dd>USD {}</dd></div>
        <div><dt>Interés del plan</dt><dd>USD {}</dd></div></dl><p class="small">El saldo baja al cerrar la nómina o confirmar un pago externo.</p></section></aside></div></div></main>"#,
        datos(r.importe),datos(r.aplicada),importe(pagados),importe(r.aplicada as i64+pagados),datos(r.importe.saturating_sub(r.aplicada)),datos(r.programada.min(r.importe.saturating_sub(r.aplicada))),datos(r.disponible()),importe(intereses)).unwrap();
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
