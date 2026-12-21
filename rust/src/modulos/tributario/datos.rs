use super::*;
use crate::modulos::{comercial::compra::numero, empresas::insertar_id};

pub(super) struct Papel {
    pub id: u64,
    pub formato: Seccion,
    pub desde: String,
    pub hasta: String,
    pub estado: String,
    pub resumen: Value,
    pub detalle: Vec<Value>,
    pub observaciones: Vec<String>,
    pub referencia: Option<String>,
    pub fecha_externa: Option<String>,
}

pub(super) fn obtener(
    db: &mut Conexion,
    s: &ContextoTributario<'_>,
    anio: Option<u16>,
    seccion: Seccion,
    id: u64,
) -> Result<Papel, Error> {
    let t = db.sql("CHAR", "TEXT");
    type Registro = (
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
    );
    let (clave,desde,hasta,estado,resumen,detalle,notas,referencia,fecha_externa):Registro=db.exec_first(
        format!("SELECT formato,CAST(desde AS {t}),CAST(hasta AS {t}),estado,CAST(resumen AS {t}),
        CAST(detalle AS {t}),CAST(observaciones AS {t}),referencia_externa,CAST(fecha_externa AS {t})
        FROM tr_declaraciones WHERE id_empresa=? AND id=? AND desde>=? AND hasta<=?"),
        (s.empresa,id,format!("{}-01-01",anio.unwrap_or(1900)),format!("{}-12-31",anio.unwrap_or(9999))))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let formato = FORMATOS
        .into_iter()
        .find(|f| {
            f.clave == clave
                && (!seccion.formato() || seccion.clave == clave)
                && s.cuenta.permiso(f.permiso, "leer")
        })
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    Ok(Papel {
        id,
        formato,
        desde,
        hasta,
        estado,
        referencia,
        fecha_externa,
        resumen: serde_json::from_str(&resumen).map_err(|_| Error::Base)?,
        detalle: serde_json::from_str(&detalle).map_err(|_| Error::Base)?,
        observaciones: serde_json::from_str(&notas).map_err(|_| Error::Base)?,
    })
}

fn periodo(anio: u16, clave: &str, v: &Value, hoy: &str) -> Result<(String, String), Error> {
    let anual = clave == "formulario-107";
    let mes = if anual {
        1
    } else {
        administracion::entero(&v["mes"])
            .filter(|m| (1..=12).contains(m))
            .ok_or(Error::Campo("mes", "Selecciona el mes."))?
    };
    let semestre =
        clave == "formulario-104" && administracion::bandera(&v["semestral"]) == Some(true);
    if semestre && !matches!(mes, 1 | 7) {
        return Err(Error::Campo(
            "mes",
            "El semestre comienza en enero o julio.",
        ));
    }
    let desde = format!("{anio}-{mes:02}-01");
    if desde.as_str() > hoy {
        return Err(Error::Campo("mes", "El período aún no comienza."));
    }
    let fin = if anual {
        12
    } else if semestre {
        mes + 5
    } else {
        mes
    };
    let dia = match fin {
        2 if anio % 400 == 0 || (anio % 4 == 0 && anio % 100 != 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    Ok((desde, format!("{anio}-{fin:02}-{dia}")))
}
fn monto(v: &Value, k: &'static str) -> Result<u64, Error> {
    numero(v.get(k), 2)
        .filter(|n| *n <= 100_000_000_000)
        .ok_or(Error::Campo(
            k,
            "Usa un importe no negativo con hasta dos decimales.",
        ))
}
pub(super) fn evento(
    db: &mut Conexion,
    s: &ContextoTributario<'_>,
    id: u64,
    accion: &str,
    detalle: Option<&str>,
) -> Result<(), Error> {
    db.exec_drop("INSERT INTO tr_eventos(id_empresa,id_declaracion,accion,detalle,id_usuario_creacion,created_at,updated_at)
        VALUES(?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(s.empresa,id,accion,detalle,s.cuenta.usuario.id))?;
    Ok(())
}
pub(super) fn preparar(
    db: &mut Conexion,
    s: &ContextoTributario<'_>,
    anio: u16,
    f: Seccion,
    v: &Value,
    hoy: &str,
) -> Result<u64, Error> {
    let (desde, hasta) = periodo(anio, f.clave, v, hoy)?;
    let anterior: Option<(u64, String)> = db.exec_first(
        "SELECT id,estado FROM tr_declaraciones
        WHERE id_empresa=? AND formato=? AND desde=? AND hasta=? FOR UPDATE",
        (s.empresa, f.clave, &desde, &hasta),
    )?;
    if anterior
        .as_ref()
        .is_some_and(|(_, estado)| estado != "borrador")
    {
        return Err(Error::Conflicto("Solo se pueden regenerar borradores."));
    }
    let (resumen, detalle, notas) = calcular(db, s.empresa, anio, f.clave, &desde, &hasta, v)?;
    let (resumen, detalle, notas) = (resumen.to_string(), detalle.to_string(), notas.to_string());
    let j = db.sql("?", "CAST(? AS JSON)");
    let uid = s.cuenta.usuario.id;
    let id = if let Some((id, _)) = anterior {
        db.exec_drop(&format!("UPDATE tr_declaraciones SET resumen={j},detalle={j},observaciones={j},id_usuario_modificacion=?,updated_at=CURRENT_TIMESTAMP
            WHERE id_empresa=? AND id=?"),(resumen,detalle,notas,uid,s.empresa,id))?;
        id
    } else {
        insertar_id(db,&format!("INSERT INTO tr_declaraciones(id_empresa,formato,desde,hasta,estado,resumen,detalle,observaciones,id_usuario_creacion,created_at,updated_at)
            VALUES(?,?,?,?,'borrador',{j},{j},{j},?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)"),(s.empresa,f.clave,&desde,&hasta,resumen,detalle,notas,uid))?
    };
    evento(db, s, id, "preparado", None)?;
    Ok(id)
}

fn calcular(
    db: &mut Conexion,
    empresa: u64,
    anio: u16,
    clave: &str,
    desde: &str,
    hasta: &str,
    v: &Value,
) -> Result<(Value, Value, Value), Error> {
    let t = db.sql("CHAR", "TEXT");
    let n = db.sql("SIGNED", "BIGINT");
    let aplicada=crate::modulos::comercial::nota_debito::aplicada_sql(db,"d");
    let lineas=format!("FROM com_lineas l JOIN com_documentos d ON d.id_empresa=l.id_empresa AND d.id=l.id_documento
        WHERE d.id_empresa=? AND d.fecha BETWEEN ? AND ? AND d.anulado_at IS NULL AND (d.tipo<>'notas-debito' OR {aplicada})");
    let parametros = (empresa, desde, hasta);
    let mut filas = Vec::new();
    let mut notas = Vec::new();
    let add = |a: i64, b: i64| {
        a.checked_add(b)
            .ok_or(Error::Conflicto("El total supera el rango admitido."))
    };
    let resumen = match clave {
        "formulario-103" => {
            type Retencion = (Option<String>, Option<u64>, i64, i64);
            let mut valores:Vec<Retencion>=db.exec(format!("SELECT l.codigo_retencion,l.porcentaje_retencion,
                CAST(SUM(l.base_retencion) AS {n}),CAST(SUM(l.total) AS {n}) {lineas}
                AND d.modulo='compras' AND d.tipo='retenciones' AND l.tipo_retencion='renta'
                GROUP BY l.codigo_retencion,l.porcentaje_retencion ORDER BY l.codigo_retencion,l.porcentaje_retencion"),parametros)?;
            let opcional = |k: &'static str| {
                if v[k].is_null() || v[k] == "" {
                    Ok(0)
                } else {
                    monto(v, k)
                }
            };
            let (base, renta) = (opcional("base_nomina")?, opcional("retencion_nomina")?);
            if base > 0 || renta > 0 {
                valores.push((
                    Some("Nómina informada".into()),
                    None,
                    base as i64,
                    renta as i64,
                ));
            }
            let (mut total, mut impuesto) = (0, 0);
            for (codigo, tasa, base, retenido) in valores {
                total = add(total, base)?;
                impuesto = add(impuesto, retenido)?;
                filas.push(json!({"codigo":codigo,"tasa":tasa,"base":base,"retenido":retenido}));
            }
            notas.push("Revisa los códigos de retención y los importes de nómina informados.");
            json!({"base_registrada":total,"renta_retenida":impuesto})
        }
        "formulario-104" => {
            let valores:Vec<(String,u64,i64,i64)>=db.exec(format!("SELECT d.modulo,l.tasa,
                CAST(SUM(CASE WHEN d.tipo='notas-credito' THEN -CAST(l.subtotal AS {n}) ELSE l.subtotal END) AS {n}),
                CAST(SUM(CASE WHEN d.tipo='notas-credito' THEN -CAST(l.impuesto AS {n}) ELSE l.impuesto END) AS {n})
                {lineas} AND (d.tipo IN ('documentos','notas-credito','notas-debito') OR (d.modulo='compras' AND d.tipo='liquidaciones'))
                GROUP BY d.modulo,l.tasa ORDER BY d.modulo,l.tasa"),parametros)?;
            let mut iva = json!({"iva_ventas":0,"iva_compras":0,"iva_retenido_compras":0,"iva_retenido_ventas":0});
            for (modulo, tasa, base, impuesto) in valores {
                let k = format!("iva_{modulo}");
                iva[&k] = json!(add(iva[&k].as_i64().ok_or(Error::Base)?, impuesto)?);
                filas.push(json!({"modulo":modulo,"tasa":tasa,"base":base,"impuesto":impuesto}));
            }
            let retenidos: Vec<(String, i64)> = db.exec(
                format!(
                    "SELECT d.modulo,CAST(SUM(l.total) AS {n}) {lineas}
                AND d.tipo='retenciones' AND l.tipo_retencion='iva' GROUP BY d.modulo"
                ),
                parametros,
            )?;
            for (modulo, valor) in retenidos {
                iva[format!("iva_retenido_{modulo}")] = json!(valor);
            }
            let liquidaciones:Vec<(i64,String)>=db.exec("SELECT impuesto,datos_factura FROM com_documentos WHERE id_empresa=? AND fecha BETWEEN ? AND ? AND modulo='compras' AND tipo='liquidaciones' AND anulado_at IS NULL AND datos_factura IS NOT NULL",parametros)?;
            let mut iva_sin_credito=0;
            for (impuesto,fiscal) in liquidaciones {
                if serde_json::from_str::<Value>(&fiscal).is_ok_and(|f|f["reembolso"]["iva_credito"]==false) {
                    iva_sin_credito=add(iva_sin_credito,impuesto)?;
                }
            }
            iva["iva_reembolsos_sin_credito"]=json!(iva_sin_credito);
            notas.push(
                "Verifica las compensaciones, el crédito tributario y las operaciones externas.",
            );
            iva
        }
        "formulario-107" => {
            let valores:Vec<(String,String,u64,u64,u64,u64)>=db.exec("SELECT identificacion,nombre,ingresos_gravados,ingresos_exentos,aporte_personal,retencion
                FROM tr_nomina WHERE id_empresa=? AND ejercicio=? ORDER BY nombre,id",(empresa,anio))?;
            let mut renta = 0;
            for (identificacion, nombre, gravados, exentos, aporte, retencion) in valores {
                renta = add(renta, i64::try_from(retencion).map_err(|_| Error::Base)?)?;
                filas.push(json!({"identificacion":identificacion,"nombre":nombre,"ingresos_gravados":gravados,"ingresos_exentos":exentos,"aporte_personal":aporte,"retencion":retencion}));
            }
            notas.push("Contrasta los registros informados con la nómina anual.");
            json!({"trabajadores":filas.len(),"renta_retenida":renta})
        }
        "ats" => {
            type Documento = (
                String,
                String,
                String,
                String,
                String,
                i64,
                i64,
                i64,
                Option<String>,
                Option<String>,
                Option<String>,
                Option<String>,
            );
            let valores:Vec<Documento>=db.exec(format!("SELECT CAST(d.fecha AS {t}),d.numero,d.tipo,d.modulo,d.tercero,d.subtotal,d.impuesto,d.total,
                CAST(d.anulado_at AS {t}),o.numero,COALESCE(p.identificacion,r.identificacion),COALESCE(ti.codigo,r.tipo_identificacion)
                FROM com_documentos d LEFT JOIN erp_clientes c ON c.id_empresa=d.id_empresa AND c.id=d.id_cliente
                LEFT JOIN personas p ON p.id=c.id_persona LEFT JOIN tipos_identificacion ti ON ti.id=p.id_tipo_identificacion
                LEFT JOIN erp_proveedores r ON r.id_empresa=d.id_empresa AND r.id=d.id_proveedor
                LEFT JOIN com_documentos o ON o.id_empresa=d.id_empresa AND o.id=d.id_documento_origen
                WHERE d.id_empresa=? AND d.fecha BETWEEN ? AND ?
                AND (d.tipo IN ('documentos','notas-credito','notas-debito','retenciones') OR (d.modulo='compras' AND d.tipo='liquidaciones'))
                AND (d.tipo<>'notas-debito' OR {aplicada})
                ORDER BY d.fecha,d.id"),parametros)?;
            let sustentos:Vec<(String,String)>=db.exec("SELECT numero,datos_factura FROM com_documentos WHERE id_empresa=? AND fecha BETWEEN ? AND ? AND modulo='compras' AND tipo='liquidaciones' AND datos_factura IS NOT NULL",parametros)?;
            let mut reembolsos=std::collections::BTreeMap::new();
            let mut fiscales_incompletos=0;
            for (numero,fiscal) in sustentos {
                let Ok(fiscal)=serde_json::from_str::<Value>(&fiscal) else { fiscales_incompletos+=1; continue; };
                if let Some(comprobantes)=fiscal["reembolso"]["comprobantes"].as_array(){
                    let originales:Vec<Value>=comprobantes.iter().map(|c|json!({"ruc":c["ruc"],"numero":c["numero"],"fecha":c["fecha"],"clave_acceso":c["clave_acceso"],
                        "subtotal":c["subtotal"],"impuesto":c["impuesto"],"impuestos":c["impuestos"]})).collect();
                    reembolsos.insert(numero,originales);
                }
            }
            let (mut anulados, mut faltan) = (0, 0);
            for (
                fecha,
                numero,
                tipo,
                modulo,
                tercero,
                base,
                impuesto,
                total,
                anulado,
                origen,
                identificacion,
                clase,
            ) in valores
            {
                if anulado.is_some() {
                    anulados += 1;
                }
                if identificacion
                    .as_deref()
                    .is_none_or(|x| x.trim().is_empty())
                {
                    faltan += 1;
                }
                let mut fila=json!({"fecha":fecha,"numero":numero,"tipo":tipo,"modulo":modulo,"tercero":tercero,"base":base,"impuesto":impuesto,"total":total,
                    "anulado_at":anulado,"documento_origen":origen,"identificacion":identificacion,"tipo_identificacion":clase});
                if modulo=="compras" && tipo=="liquidaciones" && let Some(originales)=reembolsos.get(&numero) {
                    let referencias=originales.iter().filter_map(|c|c["clave_acceso"].as_str()).collect::<Vec<_>>().join(" · ");
                    fila["codigo_reembolso"]=json!("41");
                    fila["comprobantes_reembolso"]=json!(referencias);
                    fila["detalle_reembolso"]=json!(originales);
                }
                filas.push(fila);
            }
            notas.push("Revisa las autorizaciones, el sustento tributario y las formas de pago antes de elaborar el anexo oficial.");
            if faltan > 0 {
                notas.push("Hay comprobantes sin identificación del tercero.");
            }
            if fiscales_incompletos>0 { notas.push("Hay liquidaciones con datos fiscales históricos que requieren revisión del sustento."); }
            json!({"comprobantes":filas.len(),"anulados":anulados,"sin_identificacion":faltan})
        }
        _ => return Err(Error::Base),
    };
    Ok((resumen, Value::Array(filas), json!(notas)))
}

pub(super) fn nomina(
    db: &mut Conexion,
    s: &ContextoTributario<'_>,
    anio: u16,
    v: &Value,
    hoy: &str,
) -> Result<u64, Error> {
    let (desde, hasta) = periodo(anio, "formulario-107", v, hoy)?;
    let previo:Option<(u64,String)>=db.exec_first("SELECT id,estado FROM tr_declaraciones WHERE id_empresa=? AND formato='formulario-107' AND desde=? AND hasta=? FOR UPDATE",
        (s.empresa,desde,hasta))?;
    if previo
        .as_ref()
        .is_some_and(|(_, estado)| estado != "borrador")
    {
        return Err(Error::Conflicto(
            "Reabre el formulario anual antes de modificar la nómina.",
        ));
    }
    let identificacion = texto(v, "identificacion", 30)?;
    let nombre = texto(v, "nombre", 180)?;
    let uid = s.cuenta.usuario.id;
    let (gravados, exentos, aporte, retencion) = (
        monto(v, "ingresos_gravados")?,
        monto(v, "ingresos_exentos")?,
        monto(v, "aporte_personal")?,
        monto(v, "retencion")?,
    );
    let registro=if let Some(id)=db.exec_first::<u64,_>("SELECT id FROM tr_nomina WHERE id_empresa=? AND ejercicio=? AND identificacion=? FOR UPDATE",(s.empresa,anio,identificacion))?{
        if !s.cuenta.permiso(NOMINA.permiso,"actualizar"){return Err(Error::Estado(StatusCode::FORBIDDEN));}
        db.exec_drop("UPDATE tr_nomina SET nombre=?,ingresos_gravados=?,ingresos_exentos=?,aporte_personal=?,retencion=?,id_usuario_modificacion=?,updated_at=CURRENT_TIMESTAMP
            WHERE id_empresa=? AND id=?",(nombre,gravados,exentos,aporte,retencion,uid,s.empresa,id))?;
        id
    }else{
        insertar_id(db,"INSERT INTO tr_nomina(id_empresa,ejercicio,identificacion,nombre,ingresos_gravados,ingresos_exentos,aporte_personal,retencion,id_usuario_creacion,created_at,updated_at)
            VALUES(?,?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",(s.empresa,anio,identificacion,nombre,gravados,exentos,aporte,retencion,uid))?
    };
    if let Some((id, _)) = previo {
        evento(db, s, id, "nomina_actualizada", None)?;
    }
    Ok(registro)
}
pub(super) fn destino(p: &Papel, accion: &str) -> Result<&'static str, Error> {
    match (p.estado.as_str(), accion) {
        ("borrador", "revisar") => Ok("revisado"),
        ("revisado", "reabrir") => Ok("borrador"),
        ("revisado", "registrar-entrega") => Ok(if p.formato.clave == "formulario-107" {
            "entregado"
        } else {
            "presentado"
        }),
        _ => Err(Error::Conflicto(
            "Acción incompatible con el estado actual. Actualiza el registro.",
        )),
    }
}

pub(super) fn transicion(
    db: &mut Conexion,
    s: &ContextoTributario<'_>,
    p: &Papel,
    accion: &str,
    v: &Value,
    hoy: &str,
    raiz: &std::path::Path,
) -> Result<(), Error> {
    if !s.cuenta.permiso(p.formato.permiso, "actualizar") {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    let estado = destino(p, accion)?;
    let (referencia, fecha_externa, motivo) = if accion == "registrar-entrega" {
        let referencia = texto(v, "referencia_externa", 100)?;
        let fecha = texto(v, "fecha_externa", 10)?;
        if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha > hoy || fecha < p.desde.as_str() {
            return Err(Error::Campo(
                "fecha_externa",
                "Revisa la fecha de la constancia.",
            ));
        }
        let existe: Option<u64> = db.exec_first(
            "SELECT id FROM tr_declaraciones WHERE id_empresa=? AND formato=? AND id<>?
            AND estado IN ('entregado','presentado') AND desde<=? AND hasta>=? LIMIT 1",
            (s.empresa, p.formato.clave, p.id, &p.hasta, &p.desde),
        )?;
        if existe.is_some() {
            return Err(Error::Conflicto(
                "Ya hay una entrega registrada para parte del período.",
            ));
        }
        archivos::constancia(db, s.empresa, p.id, raiz)?;
        (Some(referencia), Some(fecha), referencia)
    } else {
        if accion == "revisar" && p.formato.clave == "formulario-107" {
            let anio = p.desde[..4].parse::<u16>().map_err(|_| Error::Base)?;
            let (_, actual, _) = calcular(
                db,
                s.empresa,
                anio,
                p.formato.clave,
                &p.desde,
                &p.hasta,
                &Value::Null,
            )?;
            if actual.as_array() != Some(&p.detalle) {
                return Err(Error::Conflicto(
                    "La nómina cambió. Regenera el borrador antes de revisarlo.",
                ));
            }
        }
        (None, None, texto(v, "motivo", 250)?)
    };
    db.exec_drop("UPDATE tr_declaraciones SET estado=?,referencia_externa=?,fecha_externa=?,id_usuario_modificacion=?,updated_at=CURRENT_TIMESTAMP
        WHERE id_empresa=? AND id=?",(estado,referencia,fecha_externa,s.cuenta.usuario.id,s.empresa,p.id))?;
    evento(db, s, p.id, estado, Some(motivo))
}
#[cfg(test)]
mod pruebas {
    use super::*;
    #[test]
    fn meses_semestres_y_ejercicio() {
        let rango = |anio, mes, semestral| {
            periodo(
                anio,
                "formulario-104",
                &json!({"mes":mes,"semestral":semestral}),
                "2026-12-01",
            )
        };
        assert_eq!(rango(2024, 2, false).unwrap().1, "2024-02-29");
        assert_eq!(rango(2025, 2, false).unwrap().1, "2025-02-28");
        assert_eq!(rango(2026, 1, true).unwrap().1, "2026-06-30");
        assert_eq!(rango(2026, 7, true).unwrap().1, "2026-12-31");
        assert!(rango(2026, 5, true).is_err());
        assert!(rango(2027, 1, false).is_err());
        assert_eq!(
            periodo(2026, "formulario-107", &Value::Null, "2026-12-17")
                .unwrap()
                .0,
            "2026-01-01"
        );
        assert!(monto(&json!({"a":"42.015"}), "a").is_err());
        assert_eq!(monto(&json!({"a":"42.01"}), "a").unwrap(), 4201);
    }
}
