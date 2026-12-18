use std::{collections::BTreeMap, fmt::Write};

use axum::{
    http::header,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::{
    Alcance, Error, NO_ENCONTRADO,
    gestion::{centavos, requerido},
    importe, numero, registro, registros, seccion, texto,
};
use crate::{
    modulos::configuracion::persistencia::marca,
    persistencia::{Conexion, Consulta},
};

pub(super) fn abrir(db: &mut Conexion, a: Alcance, datos: &Value) -> Result<u64, Error> {
    let mes = requerido(datos, "periodo", 7)?;
    let periodo = format!("{mes}-01");
    if !mes.starts_with("20") || !aitrol::fiscal::fecha_iso_valida(&periodo) {
        return Err(Error::Campo("periodo", "Selecciona un mes válido."));
    }
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM rh_nominas WHERE id_empresa = ? AND id_sucursal = ? AND periodo = ?",
            (a.empresa, a.sucursal, &periodo),
        )?
        .is_some()
    {
        return Err(Error::Campo(
            "periodo",
            "Ya existe una nómina para ese mes y sucursal.",
        ));
    }
    a.insertar(db, "rh_nominas", &[("periodo", periodo.into())])
}

pub(super) fn cambiar_estado(
    db: &mut Conexion,
    a: Alcance,
    id: u64,
    datos: &Value,
) -> Result<(), Error> {
    let accion = requerido(datos, "estado", 10)?;
    let nomina = registro(db, a, seccion("nomina").unwrap(), id)?;
    match (accion, texto(&nomina, "estado")) {
        ("cerrar", "borrador") => cerrar(db, a, id, texto(&nomina, "periodo")),
        ("pagar", "cerrada") => {
            let referencia = requerido(datos, "referencia", 80)?;
            let marca = marca(db);
            db.exec_drop(&format!("UPDATE rh_nominas SET estado = 'pagada', pagada_por = ?, pagada_at = {marca}, referencia_pago = ?, updated_at = {marca}
                WHERE id_empresa = ? AND id_sucursal = ? AND id = ?"), (a.usuario, referencia, a.empresa, a.sucursal, id))?;
            Ok(())
        }
        ("cerrar", _) => Err(Error::Conflicto("Esta nómina ya fue cerrada.")),
        ("pagar", _) => Err(Error::Conflicto(
            "Solo se puede confirmar el pago de una nómina cerrada.",
        )),
        _ => Err(Error::Campo("estado", "Selecciona un estado válido.")),
    }
}

pub(super) fn mes(periodo: &str) -> &str {
    periodo.get(..7).unwrap_or_default()
}

pub(super) fn fin_mes(db: &mut Conexion, fecha: &str) -> Result<String, Error> {
    let sql = db.sql(
        "SELECT CAST(LAST_DAY(?) AS CHAR)",
        "SELECT CAST((DATE_TRUNC('month',CAST(? AS DATE)) + INTERVAL '1 month - 1 day')::date AS TEXT)",
    );
    db.exec_first(sql, (fecha,))?.ok_or(Error::Base)
}

const SIN_CONTRATOS: Error = Error::Campo(
    "estado",
    "Verifica que los empleados con novedades tengan contrato vigente durante el mes.",
);

fn cerrar(db: &mut Conexion, a: Alcance, id: u64, desde: &str) -> Result<(), Error> {
    let hasta = fin_mes(db, desde)?;
    let consulta = "FROM rh_procesos WHERE id_empresa = ? AND id_sucursal = ? AND seccion IN ('novedades','decimos')
        AND inicio BETWEEN ? AND ? AND id_nomina IS NULL";
    if db
        .exec_first::<u64, _>(
            format!("SELECT id {consulta} AND estado = 'pendiente' LIMIT 1"),
            (a.empresa, a.sucursal, desde, &hasta),
        )?
        .is_some()
    {
        return Err(Error::Campo(
            "estado",
            "Resuelve las novedades y beneficios pendientes del mes antes de cerrar.",
        ));
    }
    let incidencias = registros(
        db,
        "'id',id,'id_empleado',id_empleado,'id_prestamo',id_prestamo,'id_beneficio',id_beneficio,'fecha',inicio,'autorizacion',autorizacion_descuento,
        'tipo',tipo,'titulo',titulo,'importe',importe,'interes',interes_cuota,'tasa',tasa_anual_pb,
        'anticipo',CASE WHEN tipo='cuota' AND EXISTS (SELECT 1 FROM rh_procesos p WHERE p.id=rh_procesos.id_prestamo AND p.id_empresa=rh_procesos.id_empresa AND p.id_sucursal=rh_procesos.id_sucursal AND p.tipo='anticipo') THEN 1 ELSE 0 END",
        &format!("{consulta} AND estado = 'aprobado' ORDER BY id"),
        (a.empresa, a.sucursal, desde, &hasta),
    )?;
    validar_cuotas(db, a, &incidencias)?;

    let contratos = registros(db, "'id_empleado',c.id_empleado,'inicio',c.inicio,'fin',c.fin,'sueldo',c.sueldo,
        'nombre',e.nombre,'ingreso',e.ingreso,'salida',e.salida",
        "FROM rh_contratos c JOIN rh_empleados e ON e.id = c.id_empleado AND e.id_empresa = c.id_empresa AND e.id_sucursal = c.id_sucursal
        WHERE c.id_empresa = ? AND c.id_sucursal = ? AND c.inicio <= ? AND (c.fin IS NULL OR c.fin >= ?)
            AND e.ingreso <= ? AND (e.salida IS NULL OR e.salida >= ?) ORDER BY c.id",
        (a.empresa, a.sucursal, &hasta, desde, &hasta, desde))?;
    let tramos = agrupar(&contratos);
    let novedades = agrupar(&incidencias);
    if tramos.is_empty()
        || novedades
            .keys()
            .any(|empleado| !tramos.contains_key(empleado))
    {
        return Err(SIN_CONTRATOS);
    }
    let conceptos = registros(db, "'id',id,'id_empleado',id_empleado,'tipo',tipo,'titulo',titulo,'importe',importe,'cantidad',cantidad",
        "FROM rh_procesos WHERE id_empresa = ? AND id_sucursal = ? AND seccion = 'conceptos' AND estado = 'aprobado'
         AND activo = TRUE AND inicio <= ? AND (fin IS NULL OR fin >= ?) ORDER BY id",
        (a.empresa, a.sucursal, &hasta, &hasta))?;
    let recurrentes = agrupar(&conceptos);

    let dias_mes = dia(&hasta)?;
    for (empleado, tramos) in tramos {
        let mut base = 0;
        for tramo in &tramos {
            let inicio = desde
                .max(texto(tramo, "inicio"))
                .max(texto(tramo, "ingreso"));
            let fin = hasta
                .as_str()
                .min(tramo["fin"].as_str().unwrap_or(&hasta))
                .min(tramo["salida"].as_str().unwrap_or(&hasta));
            if fin >= inicio {
                base += numero(tramo, "sueldo") * (dia(fin)? - dia(inicio)? + 1);
            }
        }
        let sueldo = (base + dias_mes / 2) / dias_mes;
        let anticipos:i64=novedades.get(&empleado).into_iter().flatten().filter(|i|numero(i,"anticipo")==1).map(|i|numero(i,"importe")).sum();
        if anticipos > sueldo / 10 {
            return Err(Error::Campo("estado","Los anticipos superan el 10 % del sueldo del mes. Revisa las cuotas antes de cerrar."));
        }
        let lineas = lineas(sueldo, recurrentes.get(&empleado), novedades.get(&empleado))?;
        let ingresos = lineas
            .iter()
            .filter(|r| texto(r, "tipo") == "ingreso")
            .map(|r| numero(r, "importe"))
            .sum::<i64>();
        let descuentos = lineas
            .iter()
            .filter(|r| texto(r, "tipo") == "descuento")
            .map(|r| numero(r, "importe"))
            .sum::<i64>();
        if descuentos > ingresos {
            return Err(Error::Campo(
                "estado",
                "Hay un rol de pago con descuentos mayores a los ingresos.",
            ));
        }
        a.insertar(
            db,
            "rh_roles",
            &[
                ("id_nomina", id.into()),
                ("id_empleado", empleado.into()),
                ("empleado", texto(tramos[0], "nombre").into()),
                ("ingresos", ingresos.into()),
                ("descuentos", descuentos.into()),
                ("neto", (ingresos - descuentos).into()),
                ("lineas", Value::Array(lineas).to_string().into()),
            ],
        )?;
    }
    let marca = marca(db);
    db.exec_drop(
        &format!(
            "UPDATE rh_procesos SET id_nomina = ?, updated_at = {marca}
        WHERE id_empresa = ? AND id_sucursal = ? AND seccion IN ('novedades','decimos')
          AND inicio BETWEEN ? AND ? AND id_nomina IS NULL AND estado = 'aprobado'"
        ),
        (id, a.empresa, a.sucursal, desde, &hasta),
    )?;
    db.exec_drop(&format!("UPDATE rh_nominas SET estado = 'cerrada', cerrada_por = ?, cerrada_at = {marca}, updated_at = {marca}
        WHERE id_empresa = ? AND id_sucursal = ? AND id = ?"), (a.usuario, a.empresa, a.sucursal, id))?;
    let prestamos:std::collections::BTreeSet<u64>=incidencias.iter().filter(|c|!c["id_beneficio"].is_null())
        .filter_map(|c|c["id_prestamo"].as_u64()).collect();
    let mut ajustes=Vec::new();
    for prestamo in prestamos {
        ajustes.extend(super::prestamos::ajustar_plan(db,a,prestamo,&hasta)?);
    }
    let ultimo:u64=db.exec_first("SELECT COALESCE(MAX(id),0) FROM rh_procesos WHERE id_empresa=? AND id_sucursal=?",(a.empresa,a.sucursal))?.unwrap_or_default();
    a.actualizar(db,"rh_nominas",id,&[("ajustes_prestamos",Value::Array(ajustes).to_string().into()),("ultimo_proceso",ultimo.into())])?;
    Ok(())
}

// Dentro de la transacción del devengo. Se retiran únicamente las proyecciones archivadas.
pub(super) fn reabrir(
    db: &mut Conexion,
    a: Alcance,
    id: u64,
    desde: &str,
    hasta: &str,
    motivo: &str,
) -> Result<u64, Error> {
    if db.exec_first::<u64,_>("SELECT id FROM co_periodos WHERE id_empresa=? AND desde<=? AND hasta>=? AND cerrado_at IS NOT NULL LIMIT 1",(a.empresa,hasta,hasta))?.is_some(){
        return Err(Error::Conflicto("El período contable está cerrado. Registra una corrección en un período abierto."));
    }
    if db.exec_first::<u64,_>("SELECT id FROM rh_nominas WHERE id_empresa=? AND id_sucursal=? AND periodo>? AND estado IN ('cerrada','pagada') LIMIT 1",(a.empresa,a.sucursal,desde))?.is_some(){
        return Err(Error::Conflicto("Ya hay una nómina posterior cerrada. Corrige desde el último mes o registra una novedad en un mes abierto."));
    }
    let params = (a.empresa, a.sucursal, id);
    if db.exec_first::<u64,_>("SELECT c.id FROM rh_procesos c JOIN rh_nominas n ON n.id=c.id_nomina AND n.id_empresa=c.id_empresa AND n.id_sucursal=c.id_sucursal
      JOIN rh_procesos x ON x.id_empresa=c.id_empresa AND x.id_sucursal=c.id_sucursal AND x.id_prestamo=c.id_prestamo
      WHERE c.id_empresa=? AND c.id_sucursal=? AND c.id_nomina=? AND x.id_nomina IS NULL AND (x.id>n.ultimo_proceso OR (n.ultimo_proceso IS NULL AND x.created_at>=n.cerrada_at))
      AND (x.seccion='cobros' OR (x.seccion='novedades' AND x.estado<>'rechazado' AND x.id>c.id AND x.inicio>?) ) LIMIT 1",(a.empresa,a.sucursal,id,hasta))?.is_some(){
        return Err(Error::Conflicto("Hay pagos o cuotas posteriores del préstamo. Registra un ajuste sin alterar los movimientos posteriores."));
    }
    let cierre=registros(db,"'periodo',periodo,'cerrada_at',cerrada_at,'cerrada_por',cerrada_por,'ajustes',ajustes_prestamos",
        "FROM rh_nominas WHERE id_empresa=? AND id_sucursal=? AND id=?",params)?.pop().ok_or(NO_ENCONTRADO)?;
    let roles = registros(
        db,
        "'id',id,'id_empleado',id_empleado,'empleado',empleado,'ingresos',ingresos,'descuentos',descuentos,'neto',neto,'lineas',lineas",
        "FROM rh_roles WHERE id_empresa=? AND id_sucursal=? AND id_nomina=? ORDER BY id",
        params,
    )?;
    let movimientos = registros(
        db,
        "'id',id,'tipo',tipo,'titulo',titulo,'inicio',inicio,'id_empleado',id_empleado,'id_prestamo',id_prestamo,'importe',importe,'interes_cuota',interes_cuota,'id_beneficio',id_beneficio,'detalle',detalle,'resuelto_por',resuelto_por,'resuelto_at',resuelto_at,'autorizacion',autorizacion_descuento",
        "FROM rh_procesos WHERE id_empresa=? AND id_sucursal=? AND id_nomina=? ORDER BY id",
        params,
    )?;
    if cierre["ajustes"].is_null() && movimientos.iter().any(|c| !c["id_beneficio"].is_null()) {
        return Err(Error::Conflicto(
            "Este cierre con abonos es anterior al respaldo de cuotas. Registra una corrección en un período abierto.",
        ));
    }
    let cambios: Vec<Value> = serde_json::from_str(cierre["ajustes"].as_str().unwrap_or("[]"))
        .map_err(|_| Error::Base)?;
    let respaldo = json!({"cierre":cierre,"roles":roles,"movimientos":movimientos});
    let revision = a.insertar(
        db,
        "rh_reaperturas",
        &[
            ("id_nomina", id.into()),
            ("motivo", motivo.into()),
            ("respaldo", respaldo.to_string().into()),
        ],
    )?;
    for previo in cambios {
        let cuota = numero(&previo, "id") as u64;
        let f = registro(db, a, seccion("novedades").unwrap(), cuota)?;
        let nuevo = numero(&previo, "nuevo");
        if !f["id_nomina"].is_null()
            || (nuevo == 0 && texto(&f, "estado") != "rechazado")
            || (nuevo > 0
                && (texto(&f, "estado") != "pendiente"
                    || numero(&f, "importe") != nuevo
                    || numero(&f, "interes_cuota") != numero(&previo, "interes_nuevo")))
        {
            return Err(Error::Conflicto(
                "Hay una cuota modificada después del cierre. Revisa el préstamo antes de corregir el rol.",
            ));
        }
        a.actualizar(
            db,
            "rh_procesos",
            cuota,
            &[
                ("importe", numero(&previo, "capital").into()),
                ("interes_cuota", numero(&previo, "interes").into()),
                ("estado", "pendiente".into()),
                ("resuelto_por", mysql::Value::NULL),
                ("resuelto_at", mysql::Value::NULL),
                (
                    "detalle",
                    previo["detalle"].as_str().map(str::to_owned).into(),
                ),
            ],
        )?;
    }
    let marca = marca(db);
    db.exec_drop(&format!("UPDATE rh_procesos SET id_nomina=NULL,estado='pendiente',resuelto_por=NULL,resuelto_at=NULL,updated_at={marca}
       WHERE id_empresa=? AND id_sucursal=? AND id_nomina=? AND seccion IN ('novedades','decimos')"),params)?;
    db.exec_drop(
        "DELETE FROM rh_roles WHERE id_empresa=? AND id_sucursal=? AND id_nomina=?",
        params,
    )?;
    db.exec_drop(&format!("UPDATE rh_nominas SET estado='borrador',cerrada_at=NULL,cerrada_por=NULL,ajustes_prestamos=NULL,ultimo_proceso=NULL,updated_at={marca}
       WHERE id_empresa=? AND id_sucursal=? AND id=?"),params)?;
    Ok(revision)
}

fn dia(fecha: &str) -> Result<i64, Error> {
    fecha
        .get(8..10)
        .and_then(|d| d.parse().ok())
        .ok_or(Error::Base)
}

fn agrupar(filas: &[Value]) -> BTreeMap<i64, Vec<&Value>> {
    let mut grupos = BTreeMap::<_, Vec<_>>::new();
    for fila in filas {
        grupos
            .entry(numero(fila, "id_empleado"))
            .or_default()
            .push(fila);
    }
    grupos
}

fn lineas(
    sueldo: i64,
    recurrentes: Option<&Vec<&Value>>,
    novedades: Option<&Vec<&Value>>,
) -> Result<Vec<Value>, Error> {
    let mut lineas = vec![
        json!({"concepto": "Sueldo base proporcional a días calendario", "tipo": "ingreso", "importe": sueldo}),
    ];
    for fila in recurrentes.into_iter().flatten() {
        let tipo = texto(fila, "tipo");
        let valor = if tipo.ends_with("-porcentual") {
            let cantidad = fila["cantidad"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| fila["cantidad"].to_string());
            (sueldo * centavos(&cantidad).ok_or(Error::Base)? + 5000) / 10_000
        } else {
            numero(fila, "importe")
        };
        lineas.push(json!({"concepto": fila["titulo"], "tipo": if tipo.starts_with("descuento-") { "descuento" } else { "ingreso" },
            "importe": valor, "id_concepto": fila["id"]}));
    }
    for fila in novedades.into_iter().flatten() {
        let tipo = if matches!(texto(fila, "tipo"), "cuota" | "descuento") {
            "descuento"
        } else {
            "ingreso"
        };
        let mut linea=json!({"concepto": fila["titulo"], "tipo": tipo, "importe": numero(fila, "importe"), "id_novedad": fila["id"]});
        if texto(fila,"tipo")=="cuota" {
            linea["id_prestamo"]=fila["id_prestamo"].clone();
            linea["componente"]=json!("capital");
        }
        lineas.push(linea);
        if tipo=="descuento" && texto(fila,"tipo")=="cuota" && numero(fila,"interes")>0 {
            lineas.push(json!({"concepto":format!("Interés préstamo #{}",numero(fila,"id_prestamo")), "tipo":"descuento","importe":numero(fila,"interes"),"componente":"interes","id_novedad":fila["id"],"id_prestamo":fila["id_prestamo"]}));
        }
    }
    Ok(lineas)
}

fn validar_cuotas(db: &mut Conexion, a: Alcance, incidencias: &[Value]) -> Result<(), Error> {
    let mut cuotas = BTreeMap::<u64, i64>::new();
    let mut beneficios=std::collections::BTreeSet::new();
    for fila in incidencias.iter().filter(|v| texto(v, "tipo") == "cuota") {
        if let Some(id)=fila["id_beneficio"].as_u64(){
            let valido=incidencias.iter().any(|b|b["id"].as_u64()==Some(id) && b["id_empleado"]==fila["id_empleado"]
                && b["fecha"]==fila["fecha"] && matches!(texto(b,"tipo"),"decimo-tercero"|"decimo-cuarto"|"utilidades"|"vacaciones-pago"|"beneficio")
                && numero(b,"importe")>=numero(fila,"importe"));
            if !valido || !beneficios.insert(id) || texto(fila,"autorizacion").trim().is_empty() || numero(fila,"interes")!=0 {
                return Err(Error::Campo("estado","Revisa el beneficio y la autorización del abono antes de cerrar."));
            }
        }
        *cuotas
            .entry(fila["id_prestamo"].as_u64().ok_or(NO_ENCONTRADO)?)
            .or_default() += numero(fila, "importe");
    }
    for (id, cuota) in cuotas {
        let prestamo = registro(db, a, seccion("prestamos").unwrap(), id)?;
        if texto(&prestamo, "estado") != "aprobado" {
            return Err(NO_ENCONTRADO);
        }
        let entero=db.sql("UNSIGNED","BIGINT");
        let utilizado = db.exec_first::<u64, _>(format!("SELECT CAST(COALESCE(SUM(importe),0) AS {entero}) FROM rh_procesos
            WHERE id_empresa = ? AND id_sucursal = ? AND seccion IN ('novedades','cobros') AND tipo='cuota' AND id_prestamo = ? AND (id_nomina IS NOT NULL OR seccion='cobros')"),
            (a.empresa, a.sucursal, id))?.unwrap_or(0);
        for fila in incidencias.iter().filter(|f|f["id_prestamo"].as_u64()==Some(id)) {
            let tasa=numero(fila,"tasa");
            let interes=numero(fila,"interes");
            let saldo=numero(&prestamo,"importe") - utilizado as i64;
            if fila["id_empleado"] != prestamo["id_empleado"] || (texto(&prestamo,"tipo")=="anticipo" && tasa>0)
                || interes != (saldo*tasa+60000)/120000 {
                return Err(Error::Campo("estado","La cuota no corresponde al titular o al saldo actual. Revisa los períodos anteriores y el plan."));
            }
        }
        if utilizado as i64 + cuota > numero(&prestamo, "importe") {
            return Err(Error::Campo(
                "estado",
                "Una cuota de préstamo o anticipo supera el saldo pendiente.",
            ));
        }
    }
    Ok(())
}

pub(super) fn exportar(db: &mut Conexion, a: Alcance, id: u64) -> Result<Response, Error> {
    let nomina = registro(db, a, seccion("nomina").unwrap(), id)?;
    if texto(&nomina, "estado") == "borrador" {
        return Err(Error::Conflicto("Cierra la nómina antes de exportar."));
    }
    let filas: Vec<(String, u64, u64, u64)> = db.exec(
        "SELECT empleado, ingresos, descuentos, neto FROM rh_roles
         WHERE id_empresa = ? AND id_sucursal = ? AND id_nomina = ? ORDER BY id",
        (a.empresa, a.sucursal, id),
    )?;
    let mut csv = String::from("\u{feff}Empleado;Ingresos;Descuentos;Neto\n");
    for (nombre, ingresos, descuentos, neto) in filas {
        let prefijo = if nombre.trim_start().starts_with(['=', '+', '-', '@'])
            || nombre.starts_with(['\t', '\r', '\n'])
        {
            "'"
        } else {
            ""
        };
        let campo = format!("{prefijo}{nombre}");
        let campo = if campo.contains([';', '"', '\r', '\n', ' ', '\t']) {
            format!("\"{}\"", campo.replace('"', "\"\""))
        } else {
            campo
        };
        writeln!(
            csv,
            "{campo};{};{};{}",
            importe(ingresos as i64),
            importe(descuentos as i64),
            importe(neto as i64)
        )
        .unwrap();
    }
    let archivo = format!(
        "attachment; filename=\"nomina-{}.csv\"",
        mes(texto(&nomina, "periodo"))
    );
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=UTF-8"),
            (header::CONTENT_DISPOSITION, &archivo),
        ],
        csv,
    )
        .into_response())
}
