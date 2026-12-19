use serde_json::Value;

use super::{
    Conexion, Consulta, Error, NO_ENCONTRADO, ContextoActivo, identificador, insertar_id, marca, opcional,
    texto,
};
use crate::modulos::{
    comercial::{compatibilidad_contable, compra},
    panel::infraestructura::fecha,
};

pub(super) struct Bien {
    codigo: String,
    adquisicion: String,
    inicio: Option<String>,
    baja: Option<String>,
    vida: u64,
    costo: u64,
    residual: u64,
    depreciado: u64,
    ubicacion: u64,
    responsable: Option<u64>,
}

fn bien(db: &mut Conexion, s: &ContextoActivo, id: u64) -> Result<Bien, Error> {
    let fechas=db.sql("CAST(fecha_adquisicion AS CHAR), CAST(inicio_depreciacion AS CHAR), CAST(fecha_baja AS CHAR)",
        "CAST(fecha_adquisicion AS TEXT), CAST(inicio_depreciacion AS TEXT), CAST(fecha_baja AS TEXT)");
    db.exec_first(format!("SELECT codigo,{fechas},vida_util_meses,costo,valor_residual,depreciado,id_ubicacion,id_responsable
        FROM af_activos WHERE id_empresa=? AND id_sucursal=? AND id=? FOR UPDATE"),(s.empresa,s.sucursal()?,id))?
        .map(|(codigo,adquisicion,inicio,baja,vida,costo,residual,depreciado,ubicacion,responsable)|Bien{
            codigo,adquisicion,inicio,baja,vida,costo,residual,depreciado,ubicacion,responsable,
        }).ok_or(NO_ENCONTRADO)
}

fn entero_opcional(datos: &Value, campo: &'static str) -> Result<Option<u64>, Error> {
    if datos[campo].is_null() || datos[campo].as_str() == Some("") {
        Ok(None)
    } else {
        identificador(datos, campo).map(Some)
    }
}

fn importe_opcional(datos: &Value, campo: &'static str) -> Result<Option<u64>, Error> {
    compra::importe(
        datos.as_object().ok_or(Error::Base)?,
        campo,
        2,
        0,
        100_000_000_000,
        true,
    )
    .map_err(|_| Error::Campo(campo, "Indica un importe válido de hasta dos decimales."))
}

fn catalogo(
    db: &mut Conexion,
    s: &ContextoActivo,
    id: u64,
    clase: &str,
    campo: &'static str,
) -> Result<Option<u64>, Error> {
    let (_,vida):(u64,Option<u64>)=db.exec_first("SELECT id,vida_util_meses FROM af_catalogos WHERE id_empresa=? AND clase=? AND id=? AND activo FOR UPDATE",
        (s.empresa,clase,id))?.ok_or(Error::Campo(campo,"Selecciona un registro activo de tu empresa."))?;
    Ok(vida)
}

fn responsable(
    db: &mut Conexion,
    s: &ContextoActivo,
    id: Option<u64>,
    campo: &'static str,
) -> Result<(), Error> {
    if let Some(id) = id
        && db
            .exec_first::<u64, _>(
                "SELECT id FROM users WHERE id_empresa=? AND id=?",
                (s.empresa, id),
            )?
            .is_none()
    {
        return Err(Error::Campo(campo, "Selecciona un usuario de tu empresa."));
    }
    Ok(())
}

fn fecha_valida<'a>(datos: &'a Value, campo: &'static str, hoy: &str) -> Result<&'a str, Error> {
    let fecha = texto(datos, campo, 10)?;
    if !aitrol::fiscal::fecha_iso_valida(fecha) || fecha > hoy {
        return Err(Error::Campo(campo, "Indica una fecha válida hasta hoy."));
    }
    Ok(fecha)
}

const COMPRA_VIGENTE:&str="modulo='compras' AND tipo='documentos' AND anulado_at IS NULL
    AND NOT EXISTS(SELECT 1 FROM com_facturas_recepciones v WHERE v.id_empresa=com_documentos.id_empresa AND v.id_factura=com_documentos.id)";

pub(super) fn origen_compra() -> &'static str {
    COMPRA_VIGENTE
}

fn referencia_asiento(
    db: &mut Conexion,
    empresa: u64,
    origen: &str,
    id: u64,
) -> Result<bool, Error> {
    Ok(db
        .exec_first::<u64, _>(
            "SELECT id FROM co_asientos WHERE id_empresa=? AND origen=? AND id_origen=?",
            (empresa, origen, id),
        )?
        .is_some())
}

fn reglas(db: &mut Conexion, empresa: u64, fecha: &str) -> Result<Value, Error> {
    let reglas: String = db.exec_first("SELECT reglas FROM co_integraciones WHERE id_empresa=? AND activa AND fecha_inicio<=? FOR UPDATE",(empresa,fecha))?
        .ok_or(Error::Campo("contabilidad", "Activa la contabilización automática para la fecha del movimiento de activo fijo."))?;
    serde_json::from_str(&reglas).map_err(|_| Error::Base)
}

fn validar_historial_activo(
    db: &mut Conexion,
    empresa: u64,
    activo: u64,
    fecha: &str,
    depreciacion: u64,
) -> Result<(), Error> {
    if db.exec_first::<u64,_>("SELECT id FROM co_asientos WHERE id_empresa=? AND origen='activos.alta' AND id_origen=? AND fecha<=?",(empresa,activo,fecha))?.is_none() {
        return Err(Error::Campo("contabilidad","Contabiliza el alta del activo antes de registrar su depreciación o baja."));
    }
    if db.exec_first::<u64,_>("SELECT d.id FROM af_depreciaciones d WHERE d.id_empresa=? AND d.id_activo=? AND d.id<>? AND d.importe>0
        AND NOT EXISTS(SELECT 1 FROM co_asientos a WHERE a.id_empresa=d.id_empresa AND a.origen='activos.depreciacion' AND a.id_origen=d.id AND a.fecha<=?) LIMIT 1",(empresa,activo,depreciacion,fecha))?.is_some() {
        return Err(Error::Campo("contabilidad","Revisa las depreciaciones anteriores sin asiento antes de registrar este movimiento."));
    }
    Ok(())
}

fn contabilizar(
    db: &mut Conexion,
    s: &ContextoActivo,
    reglas: &Value,
    origen: &str,
    id: u64,
    fecha: &str,
    codigo: &str,
    partidas: &[(&str, i64)],
) -> Result<(), Error> {
    let mut lineas = Vec::new();
    for &(clave, cantidad) in partidas.iter().filter(|(_, cantidad)| *cantidad != 0) {
        let cuenta = compra::id_regla(&reglas[clave]).ok_or_else(|| {
            Error::CampoDetallado(
                "contabilidad".into(),
                format!("Configura la regla contable «{clave}»."),
            )
        })?;
        lineas.push((cuenta, cantidad.max(0) as u64, (-cantidad).max(0) as u64));
    }
    if lineas.is_empty() {
        return Ok(());
    }
    let titulo = match origen {
        "activos.alta" => "Alta",
        "activos.baja" => "Baja",
        _ => "Depreciación",
    };
    compra::asiento_operativo(
        db,
        s.empresa,
        s.usuario,
        id,
        fecha,
        &format!("{titulo} · {codigo}"),
        lineas,
        origen,
        &[],
        None,
        false,
    )
    .map_err(compatibilidad_contable)?;
    Ok(())
}

pub(super) fn guardar_bien(
    db: &mut Conexion,
    s: &ContextoActivo,
    id: Option<u64>,
    datos: &Value,
) -> Result<u64, Error> {
    guardar_bien_base(db, s, id, datos, None)
}

pub(super) fn guardar_bien_apertura(db: &mut Conexion, s: &ContextoActivo, datos: &Value, patrimonio: u64) -> Result<u64, Error> {
    guardar_bien_base(db, s, None, datos, Some(patrimonio))
}

fn guardar_bien_base(db: &mut Conexion, s: &ContextoActivo, id: Option<u64>, datos: &Value, patrimonio: Option<u64>) -> Result<u64, Error> {
    let empresa = s.empresa;
    let sucursal = s.sucursal()?;
    let usuario = s.usuario;
    let codigo = texto(datos, "codigo", 40)?.to_uppercase();
    if codigo.chars().count() > 40 {
        return Err(Error::Campo(
            "codigo",
            "El código debe tener hasta 40 caracteres en mayúsculas.",
        ));
    }
    let nombre = texto(datos, "nombre", 160)?;
    let activo = datos.get("activo").map(|valor| super::bandera(valor).ok_or(Error::Campo("activo", "Indica si el bien está activo."))).transpose()?;
    let descripcion = opcional(&datos["descripcion"], "descripcion", 500)?;
    let marca_bien = opcional(&datos["marca"], "marca", 80)?;
    let modelo = opcional(&datos["modelo"], "modelo", 80)?;
    let serie = opcional(&datos["serie"], "serie", 100)?;
    let costo = importe_opcional(datos, "costo")?;
    let residual = importe_opcional(datos, "valor_residual")?;
    let inicio = opcional(&datos["inicio_depreciacion"], "inicio_depreciacion", 10)?;
    if inicio.is_some_and(|fecha| !aitrol::fiscal::fecha_iso_valida(fecha)) {
        return Err(Error::Campo(
            "inicio_depreciacion",
            "Indica una fecha válida.",
        ));
    }
    let vida =
        if datos["vida_util_meses"].is_null() || datos["vida_util_meses"].as_str() == Some("") {
            None
        } else {
            Some(
                super::entero(&datos["vida_util_meses"])
                    .filter(|n| *n <= 600)
                    .ok_or(Error::Campo(
                        "vida_util_meses",
                        "Indica entre 0 y 600 meses.",
                    ))?,
            )
        };
    let duplicado: Option<u64> = db.exec_first(
        "SELECT id FROM af_activos WHERE id_empresa=? AND codigo=?",
        (empresa, &codigo),
    )?;
    if duplicado.is_some() && duplicado != id {
        return Err(Error::Conflicto(
            "El código de activo ya existe en tu empresa.",
        ));
    }
    let marca = marca(db);
    if let Some(id) = id {
        let anterior = bien(db, s, id)?;
        if anterior.baja.is_some() {
            return Err(Error::Conflicto("El activo está dado de baja."));
        }
        let vida = vida.unwrap_or(anterior.vida);
        let costo = costo.unwrap_or(anterior.costo);
        let residual = residual.unwrap_or(anterior.residual);
        let inicio = inicio
            .or(anterior.inicio.as_deref())
            .unwrap_or(&anterior.adquisicion);
        let inicio = valores_financieros(vida, costo, residual, inicio, &anterior.adquisicion)?;
        if (vida, costo, residual, inicio)
            != (
                anterior.vida,
                anterior.costo,
                anterior.residual,
                anterior.inicio.as_deref(),
            )
            && db
                .exec_first::<u64, _>(
                    "SELECT id FROM af_depreciaciones WHERE id_empresa=? AND id_activo=? LIMIT 1",
                    (empresa, id),
                )?
                .is_some()
        {
            return Err(Error::Conflicto(
                "Los valores de depreciación ya tienen períodos registrados.",
            ));
        }
        if anterior.costo != costo && referencia_asiento(db, empresa, "activos.alta", id)? {
            return Err(Error::Conflicto(
                "El costo ya fue contabilizado. Corrige el valor mediante el proceso contable.",
            ));
        }
        if anterior.costo != costo && anterior.costo > 0 {
            return Err(Error::Conflicto(
                "Revisa la contabilización del alta histórica antes de modificar su costo.",
            ));
        }
        let args = mysql::Params::Positional(vec![
            (&codigo).into(),
            nombre.into(),
            descripcion.into(),
            marca_bien.into(),
            modelo.into(),
            serie.into(),
            vida.into(),
            costo.into(),
            residual.into(),
            inicio.into(),
            activo.into(),
            usuario.into(),
            empresa.into(),
            sucursal.into(),
            id.into(),
        ]);
        db.exec_drop(&format!("UPDATE af_activos SET codigo=?,nombre=?,descripcion=?,marca=?,modelo=?,serie=?,vida_util_meses=?,
            costo=?,valor_residual=?,inicio_depreciacion=?,activo=COALESCE(?,activo),id_usuario_modificacion=?,updated_at={marca}
            WHERE id_empresa=? AND id_sucursal=? AND id=?"),args)?;
        if anterior.costo == 0 && costo > 0 {
            contabilizar_alta(db, s, id, &anterior.adquisicion, &codigo, costo)?;
        }
        return Ok(id);
    }
    let (hoy, _) = fecha(db)?;
    let adquisicion = fecha_valida(datos, "fecha_adquisicion", &hoy)?;
    let subtipo = identificador(datos, "id_subtipo")?;
    let ubicacion = identificador(datos, "id_ubicacion")?;
    let sugerida = catalogo(db, s, subtipo, "subtipos", "id_subtipo")?;
    catalogo(db, s, ubicacion, "ubicaciones", "id_ubicacion")?;
    let a_cargo = entero_opcional(datos, "id_responsable")?;
    responsable(db, s, a_cargo, "id_responsable")?;
    let compra = entero_opcional(datos, "id_compra")?;
    if let Some(compra) = compra {
        if crate::modulos::comercial::compra_en_importacion(db,empresa,compra)? {
            return Err(Error::Conflicto("La compra está vinculada a una importación de mercadería."));
        }
        db.exec_first::<u64,_>(format!("SELECT id FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND {COMPRA_VIGENTE}"),
            (empresa,sucursal,compra))?.ok_or(Error::Campo("id_compra","Selecciona una compra vigente de tu empresa."))?;
    }
    let vida = vida.or(sugerida).ok_or(Error::Campo(
        "vida_util_meses",
        "Indica la vida útil o configúrala en el subtipo. Usa 0 para un bien no depreciable.",
    ))?;
    let costo = costo.ok_or(Error::Campo("costo", "Indica el costo de adquisición."))?;
    let residual = residual.unwrap_or(0);
    let inicio = valores_financieros(
        vida,
        costo,
        residual,
        inicio.unwrap_or(adquisicion),
        adquisicion,
    )?;
    let args = mysql::Params::Positional(vec![
        empresa.into(),
        sucursal.into(),
        (&codigo).into(),
        nombre.into(),
        descripcion.into(),
        marca_bien.into(),
        modelo.into(),
        serie.into(),
        subtipo.into(),
        ubicacion.into(),
        compra.into(),
        a_cargo.into(),
        adquisicion.into(),
        inicio.into(),
        vida.into(),
        costo.into(),
        residual.into(),
        activo.unwrap_or(true).into(),
        usuario.into(),
    ]);
    let id=insertar_id(db,&format!("INSERT INTO af_activos (id_empresa,id_sucursal,codigo,nombre,descripcion,marca,modelo,serie,id_subtipo,id_ubicacion,
        id_compra,id_responsable,fecha_adquisicion,inicio_depreciacion,vida_util_meses,costo,valor_residual,activo,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),args)?;
    if costo > 0 {
        if let Some(patrimonio) = patrimonio {
            let reglas = reglas(db, empresa, adquisicion)?;
            let activo = compra::id_regla(&reglas["activo_fijo"]).ok_or(Error::Campo("contabilidad", "Configura la cuenta de activos fijos."))?;
            for (id, clase) in [(activo,"activo"),(patrimonio,"patrimonio")] {
                if db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND clase=? AND activo AND auxiliar AND NOT efectivo",(empresa,id,clase))?.is_none() {
                    return Err(Error::Campo("contabilidad","Revisa las cuentas de apertura de activos fijos."));
                }
            }
            compra::asiento_operativo(db,empresa,usuario,id,adquisicion,&format!("Apertura activo fijo · {codigo}"),vec![(activo,costo,0),(patrimonio,0,costo)],"activos.alta",&[],Some("apertura"),false).map_err(compatibilidad_contable)?;
        } else {
            contabilizar_alta(db, s, id, adquisicion, &codigo, costo)?;
        }
    }
    Ok(id)
}

fn contabilizar_alta(
    db: &mut Conexion,
    s: &ContextoActivo,
    id: u64,
    adquisicion: &str,
    codigo: &str,
    costo: u64,
) -> Result<(), Error> {
    let empresa = s.empresa;
    let sucursal = s.sucursal()?;
    let reglas = reglas(db, empresa, adquisicion)?;
    let compra: Option<u64> = db.exec_first("SELECT id_compra FROM af_activos WHERE id_empresa=? AND id_sucursal=? AND id=? AND id_compra IS NOT NULL", (empresa,sucursal,id))?;
    if let Some(compra) = compra {
        let f = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
        let fecha_compra = db.exec_first::<String,_>(format!("SELECT {f} FROM com_documentos WHERE id_empresa=? AND id_sucursal=? AND id=? AND {COMPRA_VIGENTE}"),
                (empresa,sucursal,compra))?.ok_or(Error::Campo("id_compra","Selecciona una compra vigente de tu empresa."))?;
        if !referencia_asiento(db, empresa, "comercial.documento", compra)? {
            return Err(Error::Conflicto(
                "Contabiliza primero la compra vinculada al activo.",
            ));
        }
        if adquisicion < fecha_compra.as_str() {
            return Err(Error::Campo(
                "fecha_adquisicion",
                "La fecha de alta no puede ser anterior a la compra vinculada.",
            ));
        }
        let texto = db.sql("CHAR", "TEXT");
        let base: Option<String> = db.exec_first(
            format!(
                "SELECT CAST(COALESCE(SUM(subtotal),0) AS {texto})
                FROM com_lineas WHERE id_empresa=? AND id_documento=? AND id_operacion IS NULL"
            ),
            (empresa, compra),
        )?;
        let usado: Option<String> = db.exec_first(
            format!(
                "SELECT CAST(COALESCE(SUM(costo),0) AS {texto})
                FROM af_activos WHERE id_empresa=? AND id_sucursal=? AND id_compra=?"
            ),
            (empresa, sucursal, compra),
        )?;
        let monto = |n: Option<String>| n.and_then(|s| s.parse::<u128>().ok()).ok_or(Error::Base);
        if monto(usado)? > monto(base)? {
            return Err(Error::Campo(
                "costo",
                "El costo capitalizado supera el subtotal de compra que no ingresó a inventario.",
            ));
        }
    }
    let contra = if compra.is_some() {
        "compras"
    } else {
        "pasivo_activo"
    };
    contabilizar(
        db,
        s,
        &reglas,
        "activos.alta",
        id,
        adquisicion,
        codigo,
        &[("activo_fijo", costo as i64), (contra, -(costo as i64))],
    )
}

fn valores_financieros<'a>(
    vida: u64,
    costo: u64,
    residual: u64,
    inicio: &'a str,
    adquisicion: &str,
) -> Result<Option<&'a str>, Error> {
    if residual > costo {
        return Err(Error::Campo(
            "valor_residual",
            "El valor residual no puede superar el costo.",
        ));
    }
    if inicio < adquisicion {
        return Err(Error::Campo(
            "inicio_depreciacion",
            "La depreciación debe iniciar en la fecha de adquisición o después.",
        ));
    }
    Ok((vida > 0).then_some(inicio))
}

pub(super) fn mover(db: &mut Conexion, s: &ContextoActivo, datos: &Value) -> Result<u64, Error> {
    let id = identificador(datos, "id_activo")?;
    let bien = bien(db, s, id)?;
    if bien.baja.is_some() {
        return Err(Error::Conflicto("El activo está dado de baja."));
    }
    let (hoy, _) = fecha(db)?;
    let fecha = fecha_valida(datos, "fecha", &hoy)?;
    let tipo = texto(datos, "tipo", 20)?;
    let motivo = texto(datos, "motivo", 250)?;
    let empresa = s.empresa;
    let sucursal = s.sucursal()?;
    let usuario = s.usuario;
    let ultimo = db.sql("CAST(fecha AS CHAR)", "CAST(fecha AS TEXT)");
    let anterior: Option<String> = db
        .exec_first::<String, _>(
            format!("SELECT {ultimo} FROM af_movimientos WHERE id_empresa=? AND id_activo=? ORDER BY fecha DESC LIMIT 1"),
            (empresa, id),
        )?;
    if fecha < anterior.as_deref().unwrap_or(&bien.adquisicion) {
        return Err(Error::Campo(
            "fecha",
            "La fecha debe ser igual o posterior al último movimiento o adquisición.",
        ));
    }
    let (ubicacion, destino, baja) = match tipo {
        "traslado" => {
            let ubicacion = identificador(datos, "id_ubicacion_destino")?;
            catalogo(db, s, ubicacion, "ubicaciones", "id_ubicacion_destino")?;
            if ubicacion == bien.ubicacion {
                return Err(Error::Campo(
                    "id_ubicacion_destino",
                    "Selecciona una ubicación distinta de la actual.",
                ));
            }
            (ubicacion, bien.responsable, None)
        }
        "asignacion" => {
            let responsable_destino = entero_opcional(datos, "id_responsable_destino")?;
            responsable(db, s, responsable_destino, "id_responsable_destino")?;
            if responsable_destino == bien.responsable {
                return Err(Error::Campo(
                    "id_responsable_destino",
                    "La asignación debe cambiar el responsable actual.",
                ));
            }
            (bien.ubicacion, responsable_destino, None)
        }
        "baja" => {
            if db.exec_first::<u64,_>("SELECT id FROM af_depreciaciones WHERE id_empresa=? AND id_activo=? AND periodo>=? LIMIT 1",
                (empresa,id,format!("{}-01",&fecha[..7])))?.is_some(){
                return Err(Error::Conflicto("Ya existe depreciación en el mes de baja o en un período posterior."));
            }
            if db.exec_first::<u64,_>("SELECT id FROM af_ordenes WHERE id_empresa=? AND id_activo=? AND estado IN ('pendiente','en_proceso') LIMIT 1",(empresa,id))?.is_some(){
                return Err(Error::Conflicto("Completa o cancela primero las órdenes de mantenimiento abiertas."));
            }
            (bien.ubicacion, None, Some(fecha))
        }
        _ => {
            return Err(Error::Campo(
                "tipo",
                "Selecciona un tipo de movimiento válido.",
            ));
        }
    };
    let marca = marca(db);
    db.exec_drop(&format!("UPDATE af_activos SET id_ubicacion=?,id_responsable=?,fecha_baja=?,id_usuario_modificacion=?,updated_at={marca}
        WHERE id_empresa=? AND id_sucursal=? AND id=?"),(ubicacion,destino,baja,usuario,empresa,sucursal,id))?;
    let movimiento=insertar_id(db,&format!("INSERT INTO af_movimientos (id_empresa,id_activo,tipo,fecha,motivo,id_ubicacion_anterior,
        id_ubicacion_destino,id_responsable_anterior,id_responsable_destino,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?,?,?,?,?,?,?,?,?,{marca},{marca})"),(empresa,id,tipo,fecha,motivo,bien.ubicacion,ubicacion,bien.responsable,destino,usuario))?;
    if tipo == "baja" && bien.costo > 0 {
        let reglas = reglas(db, empresa, fecha)?;
        validar_historial_activo(db, empresa, id, fecha, 0)?;
        let saldo = bien.costo.checked_sub(bien.depreciado).ok_or(Error::Base)?;
        contabilizar(
            db,
            s,
            &reglas,
            "activos.baja",
            movimiento,
            fecha,
            &bien.codigo,
            &[
                ("depreciacion_acumulada", bien.depreciado as i64),
                ("baja_activo", saldo as i64),
                ("activo_fijo", -(bien.costo as i64)),
            ],
        )?;
    }
    Ok(movimiento)
}

pub(super) fn proximo_periodo(inicio: &str, ultimo: Option<&str>) -> Option<String> {
    if !aitrol::fiscal::fecha_iso_valida(inicio) {
        return None;
    }
    let Some(ultimo) = ultimo else {
        return Some(inicio[..7].into());
    };
    if !aitrol::fiscal::fecha_iso_valida(ultimo) {
        return None;
    }
    let anio = ultimo[..4].parse::<u32>().ok()?;
    let mes = ultimo[5..7].parse::<u32>().ok()?;
    Some(if mes == 12 {
        format!("{:04}-01", anio + 1)
    } else {
        format!("{anio:04}-{:02}", mes + 1)
    })
}

fn cuota(costo: u64, residual: u64, previo: u64, numero: u64, vida: u64) -> Option<(u64, u64)> {
    if vida == 0 || numero == 0 || numero > vida {
        return None;
    }
    let acumulado = costo.checked_sub(residual)?.checked_mul(numero)? / vida;
    Some((acumulado.checked_sub(previo)?, acumulado))
}

pub(super) fn depreciar(db: &mut Conexion, s: &ContextoActivo, datos: &Value) -> Result<u64, Error> {
    let id = identificador(datos, "id_activo")?;
    let activo = bien(db, s, id)?;
    let (hoy, _) = fecha(db)?;
    let periodo = texto(datos, "periodo", 7)?;
    let fecha_periodo = format!("{periodo}-01");
    if !aitrol::fiscal::fecha_iso_valida(&fecha_periodo) || periodo > &hoy[..7] {
        return Err(Error::Campo(
            "periodo",
            "Selecciona un período de depreciación válido hasta el mes actual.",
        ));
    }
    let inicio = activo
        .inicio
        .as_deref()
        .filter(|_| activo.vida > 0 && activo.costo > activo.residual)
        .ok_or(Error::Conflicto("Este activo no tiene base depreciable."))?;
    if activo
        .baja
        .as_deref()
        .is_some_and(|baja| periodo >= &baja[..7])
    {
        return Err(Error::Conflicto(
            "El período debe ser anterior al mes de baja.",
        ));
    }
    let maximo = db.sql("CAST(MAX(periodo) AS CHAR)", "CAST(MAX(periodo) AS TEXT)");
    let (numero, ultimo): (u64, Option<String>) = db
        .exec_first(
            format!(
                "SELECT COUNT(*),{maximo} FROM af_depreciaciones WHERE id_empresa=? AND id_activo=?"
            ),
            (s.empresa, id),
        )?
        .ok_or(Error::Base)?;
    let proximo = proximo_periodo(inicio, ultimo.as_deref()).ok_or(Error::Base)?;
    if periodo != proximo {
        return Err(Error::Conflicto(
            "Registra el siguiente período disponible del activo.",
        ));
    }
    let (cuota, acumulado) = cuota(
        activo.costo,
        activo.residual,
        activo.depreciado,
        numero + 1,
        activo.vida,
    )
    .ok_or(Error::Conflicto(
        "La vida útil de este activo ya se completó o su saldo es inconsistente.",
    ))?;
    let marca = marca(db);
    let libros = activo.costo - acumulado;
    let usuario = s.usuario;
    db.exec_drop(&format!("UPDATE af_activos SET depreciado=?,id_usuario_modificacion=?,updated_at={marca} WHERE id_empresa=? AND id_sucursal=? AND id=?"),
        (acumulado,usuario,s.empresa,s.sucursal()?,id))?;
    let depreciacion=insertar_id(db,&format!("INSERT INTO af_depreciaciones (id_empresa,id_activo,periodo,importe,acumulado,valor_libros,
        id_usuario_creacion,created_at,updated_at) VALUES (?,?,?,?,?,?,?,{marca},{marca})"),(s.empresa,id,&fecha_periodo,cuota,acumulado,libros,usuario))?;
    let fin = (28..=31)
        .rev()
        .map(|dia| format!("{periodo}-{dia}"))
        .find(|f| aitrol::fiscal::fecha_iso_valida(f))
        .ok_or(Error::Base)?;
    let fecha = fin.as_str().min(&hoy);
    if cuota > 0 {
        let reglas = reglas(db, s.empresa, fecha)?;
        validar_historial_activo(db, s.empresa, id, fecha, depreciacion)?;
        contabilizar(
            db,
            s,
            &reglas,
            "activos.depreciacion",
            depreciacion,
            fecha,
            &activo.codigo,
            &[
                ("depreciacion", cuota as i64),
                ("depreciacion_acumulada", -(cuota as i64)),
            ],
        )?;
    }
    Ok(depreciacion)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn depreciacion_retiene_el_residual_y_respeta_meses_consecutivos() {
        assert_eq!(
            proximo_periodo("2026-11-20", None).as_deref(),
            Some("2026-11")
        );
        assert_eq!(
            proximo_periodo("2026-11-20", Some("2026-12-01")).as_deref(),
            Some("2027-01")
        );
        assert_eq!(cuota(1001, 200, 0, 1, 7), Some((114, 114)));
        assert_eq!(cuota(1001, 200, 686, 7, 7), Some((115, 801)));
        assert!(cuota(1001, 200, 801, 8, 7).is_none());
        assert!(valores_financieros(12, 100, 101, "2026-11-01", "2026-11-01").is_err());
    }
}
