//! Seguimiento de disputas sobre capturas externas y vínculo con sus contracargos.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EstadoCaso {
    Abierta,
    Respondida,
    Ganada,
    Parcial,
    Perdida,
}

impl EstadoCaso {
    fn activa(self) -> bool {
        matches!(self, Self::Abierta | Self::Respondida)
    }

    fn rotulo(self) -> &'static str {
        match self {
            Self::Abierta => "Abierta",
            Self::Respondida => "Evidencia presentada",
            Self::Ganada => "Ganada",
            Self::Parcial => "Resolución parcial",
            Self::Perdida => "Perdida",
        }
    }

    fn clave(self) -> &'static str {
        match self {
            Self::Abierta => "abierta",
            Self::Respondida => "respondida",
            Self::Ganada => "ganada",
            Self::Parcial => "parcial",
            Self::Perdida => "perdida",
        }
    }

    fn leer(valor: &Value) -> Result<Self, Error> {
        match valor.as_str() {
            Some("abierta") => Ok(Self::Abierta),
            Some("respondida") => Ok(Self::Respondida),
            Some("ganada") => Ok(Self::Ganada),
            Some("parcial") => Ok(Self::Parcial),
            Some("perdida") => Ok(Self::Perdida),
            _ => Err(Error::Base),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Accion {
    Apertura,
    Evidencia,
    Resolucion,
    Reapertura,
    Debito,
    Reversion,
}

impl Accion {
    fn clave(self) -> &'static str {
        match self {
            Self::Apertura => "apertura",
            Self::Evidencia => "evidencia",
            Self::Resolucion => "resolucion",
            Self::Reapertura => "reapertura",
            Self::Debito => "debito",
            Self::Reversion => "reversion",
        }
    }

    fn leer(valor: &Value) -> Result<Self, Error> {
        match valor.as_str() {
            Some("apertura") => Ok(Self::Apertura),
            Some("evidencia") => Ok(Self::Evidencia),
            Some("resolucion") => Ok(Self::Resolucion),
            Some("reapertura") => Ok(Self::Reapertura),
            Some("debito") => Ok(Self::Debito),
            Some("reversion") => Ok(Self::Reversion),
            _ => Err(Error::Base),
        }
    }
    fn rotulo(self) -> &'static str {
        match self {
            Self::Apertura => "Apertura",
            Self::Evidencia => "Evidencia presentada",
            Self::Resolucion => "Resolución confirmada",
            Self::Reapertura => "Reapertura",
            Self::Debito => "Contracargo contabilizado",
            Self::Reversion => "Contracargo revertido",
        }
    }
}

#[derive(Clone, Debug)]
struct Evento {
    accion: Accion,
    fecha: String,
    registrado_utc: String,
    usuario: u64,
    motivo: String,
    evidencia: String,
    estado: EstadoCaso,
    clave: Option<String>,
    huella: Option<String>,
    operacion: Option<u64>,
    operacion_revertida: Option<u64>,
    principal: u64,
    plazo: Option<String>,
}

fn cadena(valor: &Value) -> Result<String, Error> {
    valor.as_str().map(str::to_owned).ok_or(Error::Base)
}

fn entero(valor: &Value) -> Result<u64, Error> {
    valor.as_u64().ok_or(Error::Base)
}

fn cadena_opcional(valor: &Value) -> Result<Option<String>, Error> {
    if valor.is_null() {
        Ok(None)
    } else {
        cadena(valor).map(Some)
    }
}

fn entero_opcional(valor: &Value) -> Result<Option<u64>, Error> {
    if valor.is_null() {
        Ok(None)
    } else {
        entero(valor).map(Some)
    }
}

impl Evento {
    fn leer(valor: &Value) -> Result<Self, Error> {
        Ok(Self {
            accion: Accion::leer(&valor["accion"])?,
            fecha: cadena(&valor["fecha"])?,
            registrado_utc: cadena(&valor["registrado_utc"])?,
            usuario: entero(&valor["usuario"])?,
            motivo: cadena(&valor["motivo"])?,
            evidencia: cadena(&valor["evidencia"])?,
            estado: EstadoCaso::leer(&valor["estado"])?,
            clave: cadena_opcional(&valor["clave"])?,
            huella: cadena_opcional(&valor["huella"])?,
            operacion: entero_opcional(&valor["operacion"])?,
            operacion_revertida: entero_opcional(&valor["operacion_revertida"])?,
            principal: entero(&valor["principal"])?,
            plazo: cadena_opcional(&valor["plazo"])?,
        })
    }

    fn json(&self) -> Value {
        json!({"accion":self.accion.clave(),"fecha":self.fecha,"registrado_utc":self.registrado_utc,"usuario":self.usuario,"motivo":self.motivo,"evidencia":self.evidencia,"estado":self.estado.clave(),"clave":self.clave,"huella":self.huella,"operacion":self.operacion,"operacion_revertida":self.operacion_revertida,"principal":self.principal,"plazo":self.plazo})
    }
}

#[derive(Clone, Debug)]
pub(super) struct Caso {
    id: String,
    referencia: String,
    fecha_apertura: String,
    fecha_limite: String,
    importe: u64,
    motivo: String,
    estado: EstadoCaso,
    eventos: Vec<Evento>,
}

impl Caso {
    fn leer(valor: &Value) -> Result<Self, Error> {
        let eventos = valor["eventos"]
            .as_array()
            .ok_or(Error::Base)?
            .iter()
            .map(Evento::leer)
            .collect::<Result<Vec<_>, _>>()?;
        let caso = Self {
            id: cadena(&valor["id"])?,
            referencia: cadena(&valor["referencia"])?,
            fecha_apertura: cadena(&valor["fecha_apertura"])?,
            fecha_limite: cadena(&valor["fecha_limite"])?,
            importe: entero(&valor["importe"])?,
            motivo: cadena(&valor["motivo"])?,
            estado: EstadoCaso::leer(&valor["estado"])?,
            eventos,
        };
        if !uuid_valido(&caso.id)
            || caso.eventos.is_empty()
            || caso.eventos.last().is_none_or(|e| e.estado != caso.estado)
            || caso.importe == 0
        {
            return Err(Error::Base);
        }
        caso.restante()?;
        Ok(caso)
    }

    fn json(&self) -> Value {
        json!({"id":self.id,"referencia":self.referencia,"fecha_apertura":self.fecha_apertura,"fecha_limite":self.fecha_limite,"importe":self.importe,"motivo":self.motivo,"estado":self.estado.clave(),"eventos":self.eventos.iter().map(Evento::json).collect::<Vec<_>>()})
    }
    fn debitado(&self) -> Result<u64, Error> {
        self.eventos.iter().try_fold(0u64, |total, evento| {
            match evento.accion {
                Accion::Debito => total.checked_add(evento.principal),
                Accion::Reversion => total.checked_sub(evento.principal),
                _ => Some(total),
            }
            .ok_or(Error::Base)
        })
    }

    fn restante(&self) -> Result<u64, Error> {
        self.importe
            .checked_sub(self.debitado()?)
            .ok_or(Error::Base)
    }

    fn ultima_fecha(&self) -> &str {
        self.eventos
            .iter()
            .map(|e| e.fecha.as_str())
            .max()
            .unwrap_or(&self.fecha_apertura)
    }

    fn resumen(&self, hoy: &str) -> Result<Value, Error> {
        Ok(
            json!({"id":self.id,"referencia":self.referencia,"fecha_apertura":self.fecha_apertura,
            "fecha_limite":self.fecha_limite,"motivo":self.motivo,"estado":self.estado.clave(),
            "importe":decimal(self.importe,2),"debitado":decimal(self.debitado()?,2),
            "restante":decimal(self.restante()?,2),"vencida":self.estado.activa()&&self.fecha_limite.as_str()<hoy,
            "eventos":self.eventos.iter().map(|e|json!({"accion":e.accion.clave(),"fecha":e.fecha,"registrado_utc":e.registrado_utc,
                "usuario":e.usuario,"motivo":e.motivo,"evidencia":e.evidencia,"estado":e.estado.clave(),"operacion":e.operacion,
                "operacion_revertida":e.operacion_revertida,"principal":decimal(e.principal,2),"plazo":e.plazo})).collect::<Vec<_>>() }),
        )
    }
}

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(
            "/ventas/punto-de-venta/adquirentes/{id}/disputas",
            get(indice),
        )
        .route(
            "/ventas/punto-de-venta/adquirentes/{id}/cobros/{operacion}/disputas",
            get(ficha).post(abrir),
        )
        .route(
            "/ventas/punto-de-venta/adquirentes/{id}/cobros/{operacion}/disputas/{caso}/estado",
            axum::routing::post(actualizar),
        )
}

pub(super) fn casos(fiscal: &Value, posicion: usize) -> Result<Vec<Caso>, Error> {
    match &fiscal["pos"]["cobros"][posicion]["disputas"] {
        Value::Null => Ok(Vec::new()),
        datos => datos
            .as_array()
            .ok_or(Error::Base)?
            .iter()
            .map(Caso::leer)
            .collect(),
    }
}

fn escribir_casos(fiscal: &mut Value, posicion: usize, casos: &[Caso]) -> Result<(), Error> {
    let cobro = fiscal["pos"]["cobros"]
        .as_array_mut()
        .and_then(|v| v.get_mut(posicion))
        .and_then(Value::as_object_mut)
        .ok_or(Error::Base)?;
    cobro.insert(
        "disputas".into(),
        Value::Array(casos.iter().map(Caso::json).collect()),
    );
    Ok(())
}

pub(super) fn tiene_activa(captura: &Captura) -> Result<bool, Error> {
    Ok(casos(&captura.fiscal, captura.posicion)?
        .iter()
        .any(|c| c.estado.activa()))
}

fn clave(datos: &Value) -> Result<String, Error> {
    let clave = texto(datos, "clave_operacion", 36)?.to_ascii_lowercase();
    if !uuid_valido(&clave) {
        return Err(Error::Campo(
            "clave_operacion",
            "Abre nuevamente el formulario de disputa.",
        ));
    }
    Ok(clave)
}

fn fecha_valida<'a>(datos: &'a Value, campo: &'static str) -> Result<&'a str, Error> {
    let fecha = texto(datos, campo, 10)?;
    if !aitrol::fiscal::fecha_iso_valida(fecha) {
        return Err(Error::Campo(campo, "Ingresa una fecha válida."));
    }
    Ok(fecha)
}

fn confirmada(datos: &Value) -> Result<(), Error> {
    if datos["confirmada"] != true && datos["confirmada"] != "1" {
        return Err(Error::Campo(
            "confirmada",
            "Confirma la comunicación externa del adquirente.",
        ));
    }
    Ok(())
}

fn marca_auditoria(db: &mut Conexion) -> Result<String, Error> {
    let consulta = db.sql(
        "SELECT DATE_FORMAT(UTC_TIMESTAMP(),'%Y-%m-%d %H:%i:%s')",
        "SELECT to_char(CURRENT_TIMESTAMP AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS')",
    );
    db.exec_first(consulta, ())?.ok_or(Error::Base)
}

fn huella(valor: Value) -> String {
    format!("{:x}", Sha256::digest(valor.to_string()))
}

struct CapturaHistorica {
    id: u64,
    factura: u64,
    numero: String,
    fecha: String,
    referencia: String,
    importe: u64,
    revertida: bool,
    fiscal: Value,
    posicion: usize,
    casos: Vec<Caso>,
}

fn historicas(
    db: &mut Conexion,
    a: &Ambito,
    id: u64,
    captura: u64,
) -> Result<Vec<CapturaHistorica>, Error> {
    let fecha = db.sql("CAST(o.fecha AS CHAR)", "CAST(o.fecha AS TEXT)");
    let entero = db.sql("SIGNED", "BIGINT");
    let filas:Vec<(u64,u64,String,String,String,u64,bool,String)>=db.exec(format!("SELECT o.id,d.id,d.numero,{fecha},COALESCE(o.referencia,''),o.importe,
        EXISTS(SELECT 1 FROM cb_operaciones r WHERE r.id_empresa=o.id_empresa AND r.id_reversa_de=o.id),d.datos_factura FROM cb_operaciones o
        JOIN cb_asientos m ON m.id_empresa=o.id_empresa AND m.id_operacion=o.id
        JOIN com_documentos d ON d.id_empresa=o.id_empresa AND d.id=o.id_factura_venta AND d.id_sucursal=o.id_sucursal
        WHERE o.id_empresa=? AND o.id_sucursal=? AND m.id_cuenta=? AND o.tipo='ingreso' AND (CAST(? AS {entero})=0 OR o.id=?) ORDER BY o.fecha DESC,o.id DESC"),
        (a.empresa,a.sucursal,id,captura,captura))?;
    filas
        .into_iter()
        .map(
            |(id, factura, numero, fecha, referencia, importe, revertida, fiscal)| {
                let fiscal: Value = serde_json::from_str(&fiscal).map_err(|_| Error::Base)?;
                let posicion = fiscal["pos"]["cobros"]
                    .as_array()
                    .ok_or(Error::Base)?
                    .iter()
                    .position(|p| p["id"].as_u64() == Some(id) && p["adquirente"] == true)
                    .ok_or(Error::Base)?;
                let casos = casos(&fiscal, posicion)?;
                Ok(CapturaHistorica {
                    id,
                    factura,
                    numero,
                    fecha,
                    referencia,
                    importe,
                    revertida,
                    fiscal,
                    posicion,
                    casos,
                })
            },
        )
        .collect()
}

fn guardar_captura(
    db: &mut Conexion,
    a: &Ambito,
    factura: u64,
    fiscal: &Value,
) -> Result<(), Error> {
    let ahora = marca(db);
    db.exec_drop(&format!("UPDATE com_documentos SET datos_factura=?,updated_at={ahora} WHERE id_empresa=? AND id_sucursal=? AND id=?"),(fiscal.to_string(),a.empresa,a.sucursal,factura))?;
    Ok(())
}

fn guardar_apertura(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    captura: u64,
    hoy: &str,
    datos: &Value,
) -> Result<String, Error> {
    confirmada(datos)?;
    let clave = clave(datos)?;
    let referencia = texto(datos, "referencia", 90)?.to_ascii_uppercase();
    let motivo = texto(datos, "motivo", 250)?;
    let evidencia = texto(datos, "evidencia", 250)?;
    let apertura = fecha_valida(datos, "fecha_apertura")?;
    let limite = fecha_valida(datos, "fecha_limite")?;
    if apertura > hoy || limite < apertura {
        return Err(Error::Campo(
            "fecha_limite",
            "El vencimiento debe ser igual o posterior a la apertura, y la apertura hasta hoy.",
        ));
    }
    let importe = dinero(datos, "importe")?;
    if importe == 0 {
        return Err(Error::Campo("importe", "Ingresa el principal disputado."));
    }
    let sello = huella(
        json!({"captura":captura,"referencia":referencia,"motivo":motivo,"evidencia":evidencia,"apertura":apertura,"limite":limite,"importe":importe}),
    );
    db.escritura::<_, Error>(|db| {
        compra::bloquear_contexto(db, a).map_err(compatibilidad)?;
        adquirente(db, a, id, true)?;
        bloquear_facturas_capturas(db, a, id, [captura])?;
        let historicas = historicas(db, a, id, 0)?;
        for registro in &historicas {
            for caso in &registro.casos {
                if let Some(evento) = caso
                    .eventos
                    .iter()
                    .find(|e| e.clave.as_deref() == Some(&clave))
                {
                    if registro.id == captura
                        && caso.id == clave
                        && evento.huella.as_deref() == Some(&sello)
                    {
                        return Ok(clave.clone());
                    }
                    return Err(Error::Conflicto(
                        "La clave de operación pertenece a otra actuación de disputa.",
                    ));
                }
                if caso.referencia == referencia {
                    return Err(Error::Conflicto(
                        "La referencia de disputa ya existe en este adquirente.",
                    ));
                }
            }
        }
        let mut registro = historicas
            .into_iter()
            .find(|c| c.id == captura)
            .ok_or(NO_ENCONTRADO)?;
        if registro.revertida {
            return Err(Error::Conflicto("La captura ya fue cancelada."));
        }
        if apertura < registro.fecha.as_str() {
            return Err(Error::Campo(
                "fecha_apertura",
                "La apertura no puede preceder a la captura.",
            ));
        }
        let actual = capturas(db, a, id)?
            .into_iter()
            .find(|c| c.id == captura)
            .ok_or(NO_ENCONTRADO)?;
        let reserva = registro
            .casos
            .iter()
            .filter(|c| c.estado.activa())
            .try_fold(0u64, |suma, c| {
                suma.checked_add(c.restante()?).ok_or(Error::Base)
            })?;
        if reserva
            .checked_add(importe)
            .is_none_or(|suma| suma > actual.importe - actual.devuelto)
        {
            return Err(Error::Campo(
                "importe",
                "El principal supera el saldo disponible para nuevas disputas de esta captura.",
            ));
        }
        let evento = Evento {
            accion: Accion::Apertura,
            fecha: apertura.into(),
            registrado_utc: marca_auditoria(db)?,
            usuario,
            motivo: motivo.into(),
            evidencia: evidencia.into(),
            estado: EstadoCaso::Abierta,
            clave: Some(clave.clone()),
            huella: Some(sello),
            operacion: None,
            operacion_revertida: None,
            principal: 0,
            plazo: Some(limite.into()),
        };
        registro.casos.push(Caso {
            id: clave.clone(),
            referencia,
            fecha_apertura: apertura.into(),
            fecha_limite: limite.into(),
            importe,
            motivo: motivo.into(),
            estado: EstadoCaso::Abierta,
            eventos: vec![evento],
        });
        escribir_casos(&mut registro.fiscal, registro.posicion, &registro.casos)?;
        guardar_captura(db, a, registro.factura, &registro.fiscal)?;
        Ok(clave)
    })
}

fn guardar_estado(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    id: u64,
    captura: u64,
    caso_id: &str,
    hoy: &str,
    datos: &Value,
) -> Result<(), Error> {
    if !uuid_valido(caso_id) {
        return Err(NO_ENCONTRADO);
    }
    confirmada(datos)?;
    let clave = clave(datos)?;
    let accion = match datos["accion"].as_str() {
        Some("evidencia") => Accion::Evidencia,
        Some("resolver") => Accion::Resolucion,
        Some("reabrir") => Accion::Reapertura,
        _ => {
            return Err(Error::Campo(
                "accion",
                "Selecciona una actuación de disputa válida.",
            ));
        }
    };
    let fecha = fecha_valida(datos, "fecha")?;
    if fecha > hoy {
        return Err(Error::Campo(
            "fecha",
            "La actuación debe haber ocurrido hasta hoy.",
        ));
    }
    let motivo = texto(datos, "motivo", 250)?;
    let evidencia = texto(datos, "evidencia", 250)?;
    let (resultado, limite) = match accion {
        Accion::Resolucion => (
            Some(match datos["resultado"].as_str() {
                Some("ganada") => EstadoCaso::Ganada,
                Some("parcial") => EstadoCaso::Parcial,
                Some("perdida") => EstadoCaso::Perdida,
                _ => {
                    return Err(Error::Campo(
                        "resultado",
                        "Selecciona la resolución comunicada por el adquirente.",
                    ));
                }
            }),
            None,
        ),
        Accion::Reapertura => {
            let limite = fecha_valida(datos, "fecha_limite")?;
            if limite < fecha {
                return Err(Error::Campo(
                    "fecha_limite",
                    "El nuevo vencimiento debe ser igual o posterior a la reapertura.",
                ));
            }
            (None, Some(limite))
        }
        _ => (None, None),
    };
    let sello = huella(
        json!({"caso":caso_id,"accion":accion.clave(),"fecha":fecha,"motivo":motivo,"evidencia":evidencia,"resultado":resultado.map(EstadoCaso::clave),"limite":limite}),
    );
    db.escritura::<_,Error>(|db|{
        compra::bloquear_contexto(db,a).map_err(compatibilidad)?;
        adquirente(db,a,id,true)?;
        bloquear_facturas_capturas(db,a,id,[captura])?;
        let historicas=historicas(db,a,id,0)?;
        for registro in &historicas {
            for caso in &registro.casos {
                if let Some(evento)=caso.eventos.iter().find(|e|e.clave.as_deref()==Some(&clave)) {
                    if registro.id==captura&&caso.id==caso_id&&evento.huella.as_deref()==Some(&sello){return Ok(());}
                    return Err(Error::Conflicto("La clave de operación pertenece a otra actuación de disputa."));
                }
            }
        }
        let mut registro=historicas.into_iter().find(|c|c.id==captura).ok_or(NO_ENCONTRADO)?;
        let caso=registro.casos.iter_mut().find(|c|c.id==caso_id).ok_or(NO_ENCONTRADO)?;
        if registro.revertida{return Err(Error::Conflicto("La captura está cancelada. Su historial se conserva para consulta."));}
        if fecha<caso.ultima_fecha(){return Err(Error::Campo("fecha","La fecha no puede preceder a una actuación registrada en este caso."));}
        let debitado=caso.debitado()?;
        let estado=match accion {
            Accion::Evidencia if caso.estado.activa()=>EstadoCaso::Respondida,
            Accion::Resolucion if caso.estado.activa()=>{
                let esperado=if debitado==0{EstadoCaso::Ganada}else if debitado==caso.importe{EstadoCaso::Perdida}else{EstadoCaso::Parcial};
                if resultado!=Some(esperado){return Err(Error::Conflicto("La resolución debe coincidir con los contracargos netos confirmados. Registra primero cualquier débito o reversión comunicado por el adquirente."));}
                esperado
            },
            Accion::Reapertura if !caso.estado.activa()=>{
                caso.fecha_limite=limite.ok_or(Error::Base)?.into();
                EstadoCaso::Abierta
            },
            _=>return Err(Error::Conflicto("La actuación no está permitida en el estado actual del caso.")),
        };
        caso.estado=estado;
        caso.eventos.push(Evento{accion,fecha:fecha.into(),registrado_utc:marca_auditoria(db)?,usuario,motivo:motivo.into(),evidencia:evidencia.into(),estado,clave:Some(clave),huella:Some(sello),operacion:None,operacion_revertida:None,principal:0,plazo:limite.map(str::to_owned)});
        escribir_casos(&mut registro.fiscal,registro.posicion,&registro.casos)?;
        guardar_captura(db,a,registro.factura,&registro.fiscal)
    })
}

pub(super) fn caso_solicitado(datos: &Value, tipo: &str) -> Result<Option<String>, Error> {
    let caso = match &datos["caso"] {
        Value::Null => None,
        Value::String(v) if v.trim().is_empty() => None,
        Value::String(v) if uuid_valido(v) => Some(v.to_ascii_lowercase()),
        _ => return Err(Error::Campo("caso", "Selecciona una disputa válida.")),
    };
    if tipo != CONTRACARGO && caso.is_some() {
        return Err(Error::Campo(
            "caso",
            "Las disputas se vinculan con contracargos, no con reembolsos por nota de crédito.",
        ));
    }
    Ok(caso)
}

pub(super) fn validar_debito(
    captura: &Captura,
    caso: Option<&str>,
    fecha: &str,
    principal: u64,
) -> Result<(), Error> {
    let casos = casos(&captura.fiscal, captura.posicion)?;
    let Some(caso) = caso else {
        if casos.iter().any(|c| c.estado.activa()) {
            return Err(Error::Campo(
                "caso",
                "Selecciona la disputa abierta que corresponde al contracargo.",
            ));
        }
        return Ok(());
    };
    let caso = casos.iter().find(|c| c.id == caso).ok_or(Error::Campo(
        "caso",
        "La disputa no corresponde a esta captura.",
    ))?;
    if !caso.estado.activa() {
        return Err(Error::Conflicto(
            "La disputa está resuelta. Registra su reapertura si el adquirente la reconsideró.",
        ));
    }
    if fecha < caso.fecha_apertura.as_str() {
        return Err(Error::Campo(
            "fecha",
            "El contracargo no puede preceder a la apertura del caso.",
        ));
    }
    if principal > caso.restante()? {
        return Err(Error::Campo(
            "caso",
            "El contracargo supera el principal pendiente de la disputa.",
        ));
    }
    Ok(())
}

pub(super) fn vincular_debito(
    db: &mut Conexion,
    fiscal: &mut Value,
    posicion: usize,
    caso: &str,
    operacion: u64,
    principal: u64,
    fecha: &str,
    usuario: u64,
    motivo: &str,
    referencia: &str,
) -> Result<(), Error> {
    let mut casos = casos(fiscal, posicion)?;
    let caso = casos.iter_mut().find(|c| c.id == caso).ok_or(Error::Base)?;
    caso.eventos.push(Evento {
        accion: Accion::Debito,
        fecha: fecha.into(),
        registrado_utc: marca_auditoria(db)?,
        usuario,
        motivo: motivo.into(),
        evidencia: referencia.into(),
        estado: caso.estado,
        clave: None,
        huella: None,
        operacion: Some(operacion),
        operacion_revertida: None,
        principal,
        plazo: None,
    });
    caso.restante()?;
    escribir_casos(fiscal, posicion, &casos)
}

pub(super) fn vincular_reversion(
    db: &mut Conexion,
    a: &Ambito,
    captura: &Captura,
    caso: &str,
    operacion: u64,
    reversion: u64,
    fecha: &str,
    usuario: u64,
    motivo: &str,
) -> Result<(), Error> {
    let mut fiscal = captura.fiscal.clone();
    let mut casos = casos(&fiscal, captura.posicion)?;
    let caso = casos.iter_mut().find(|c| c.id == caso).ok_or(Error::Base)?;
    let principal = caso
        .eventos
        .iter()
        .find(|e| e.accion == Accion::Debito && e.operacion == Some(operacion))
        .ok_or(Error::Base)?
        .principal;
    if caso
        .eventos
        .iter()
        .any(|e| e.accion == Accion::Reversion && e.operacion_revertida == Some(operacion))
    {
        return Err(Error::Base);
    }
    if !caso.estado.activa() {
        caso.estado = caso
            .eventos
            .iter()
            .rev()
            .find(|e| e.estado.activa())
            .map_or(EstadoCaso::Abierta, |e| e.estado);
    }
    caso.eventos.push(Evento {
        accion: Accion::Reversion,
        fecha: fecha.into(),
        registrado_utc: marca_auditoria(db)?,
        usuario,
        motivo: motivo.into(),
        evidencia: format!("Reversión {reversion} del contracargo {operacion}"),
        estado: caso.estado,
        clave: None,
        huella: None,
        operacion: Some(reversion),
        operacion_revertida: Some(operacion),
        principal,
        plazo: None,
    });
    caso.restante()?;
    escribir_casos(&mut fiscal, captura.posicion, &casos)?;
    guardar_captura(db, a, captura.factura, &fiscal)
}

pub(super) fn opciones_activas(
    captura: &Captura,
    seleccionado: Option<&str>,
) -> Result<(String, Vec<Value>), Error> {
    let mut html = String::new();
    let mut opciones = Vec::new();
    for caso in casos(&captura.fiscal, captura.posicion)?
        .iter()
        .filter(|c| c.estado.activa())
    {
        let importe = decimal(caso.restante()?, 2);
        write!(
            html,
            r#"<option value="{}" {}>{} · USD {} pendientes</option>"#,
            e(&caso.id),
            if seleccionado == Some(caso.id.as_str()) {
                "selected"
            } else {
                ""
            },
            e(&caso.referencia),
            importe
        )
        .unwrap();
        opciones.push(json!({"id":caso.id,"referencia":caso.referencia,"restante":importe}));
    }
    Ok((html, opciones))
}

async fn abrir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, captura)): Path<(u64, u64)>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CONCILIACION, "actualizar"),
        true,
        move |db, s| {
            if !s.cuenta.permiso(COBROS, "escribir") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            let (hoy, _) = fecha(db)?;
            let caso = guardar_apertura(db, &a, s.cuenta.usuario.id, id, captura, &hoy, &datos)?;
            Ok(if s.json {
                Json(json!({"data":{"id":caso}})).into_response()
            } else {
                Redirect::to(&format!("{RUTA}/{id}/cobros/{captura}/disputas")).into_response()
            })
        },
    )
    .await
}

async fn actualizar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, captura, caso)): Path<(u64, u64, String)>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CONCILIACION, "actualizar"),
        true,
        move |db, s| {
            if !s.cuenta.permiso(COBROS, "actualizar") {
                return Err(Error::Estado(StatusCode::FORBIDDEN));
            }
            let a = ambito(db, &s)?;
            let (hoy, _) = fecha(db)?;
            guardar_estado(
                db,
                &a,
                s.cuenta.usuario.id,
                id,
                captura,
                &caso,
                &hoy,
                &datos,
            )?;
            Ok(if s.json {
                Json(json!({"data":{"id":caso}})).into_response()
            } else {
                Redirect::to(&format!("{RUTA}/{id}/cobros/{captura}/disputas")).into_response()
            })
        },
    )
    .await
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    axum::extract::Query(filtros): axum::extract::Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(CONCILIACION,"leer"),false,move|db,s|{
        let a=ambito(db,&s)?;
        let cuenta=adquirente(db,&a,id,false)?;
        let (hoy,_)=fecha(db)?;
        let q=filtros.get("q").map(String::as_str).unwrap_or("").trim();
        if q.chars().count()>120{return Err(Error::Campo("q","La búsqueda supera 120 caracteres."));}
        let q_busqueda=q.to_lowercase();
        let estado=filtros.get("estado").map(String::as_str).unwrap_or("");
        let estados=[EstadoCaso::Abierta,EstadoCaso::Respondida,EstadoCaso::Ganada,EstadoCaso::Parcial,EstadoCaso::Perdida];
        if !estado.is_empty()&&estado!="vencida"&&!estados.iter().any(|e|e.clave()==estado){return Err(Error::Campo("estado","El estado de disputa no es válido."));}
        let historicas=historicas(db,&a,id,0)?;
        let mut datos=Vec::new();
        let mut filas=String::new();
        let mut abiertas=0usize;let mut vencidas=0usize;
        for captura in &historicas{
            for caso in &captura.casos {
                let vencida=caso.estado.activa()&&caso.fecha_limite.as_str()<hoy.as_str();
                abiertas+=usize::from(caso.estado.activa());vencidas+=usize::from(vencida);
                if !estado.is_empty() && (estado=="vencida"&&!vencida || estado!="vencida"&&estado!=caso.estado.clave()) {continue;}
                if !q_busqueda.is_empty()&&![&captura.numero,&captura.referencia,&caso.referencia,&caso.motivo].iter().any(|v|v.to_lowercase().contains(&q_busqueda)){continue;}
                datos.push(json!({"captura":captura.id,"factura":captura.factura,"numero":captura.numero,"revertida":captura.revertida,"caso":caso.resumen(&hoy)?}));
                write!(filas,r#"<tr><td><strong>{}</strong><small class="d-block text-body-secondary">Factura {}</small></td><td>{}</td><td>{}<small class="d-block text-body-secondary">{}</small></td><td class="text-end">{}</td><td class="text-end">{}</td><td><span class="badge {}">{}</span></td><td class="text-end"><a title="Ver disputa" aria-label="Ver disputa" class="btn btn-sm btn-outline-primary" href="{RUTA}/{id}/cobros/{}/disputas"><i class="bi bi-eye"></i></a></td></tr>"#,e(&caso.referencia),e(&captura.numero),e(&caso.fecha_apertura),e(&caso.fecha_limite),if vencida{"Plazo vencido"}else{""},decimal(caso.importe,2),decimal(caso.debitado()?,2),if vencida{"text-bg-danger"}else if caso.estado.activa(){"text-bg-warning"}else{"text-bg-secondary"},caso.estado.rotulo(),captura.id).unwrap();
            }
        }
        if s.json{return Ok(Json(json!({"data":{"casos":datos,"abiertas":abiertas,"vencidas":vencidas}})).into_response());}
        let mut html=cabecera("Disputas de tarjetas",&cuenta.nombre);
        write!(html,r#"<div class="mb-3 d-flex align-items-center gap-2 flex-wrap"><a class="btn btn-outline-secondary" href="{RUTA}/{id}/liquidaciones"><i class="bi bi-arrow-left"></i> Liquidaciones</a><span class="badge text-bg-warning">Abiertas {abiertas}</span><span class="badge text-bg-danger">Vencidas {vencidas}</span></div><section class="card"><form method="get" action="{RUTA}/{id}/disputas" class="card-body row g-2 align-items-end"><label class="col-md-6">Buscar<input name="q" value="{}" class="form-control" placeholder="Referencia, factura o autorización"></label><label class="col-md-4">Estado<select class="form-select" name="estado"><option value="">Todos</option><option value="vencida" {}>Plazo vencido</option>"#,e(q),if estado=="vencida"{"selected"}else{""}).unwrap();
        for e in estados {write!(html,r#"<option value="{}" {}>{}</option>"#,e.clave(),if estado==e.clave(){"selected"}else{""},e.rotulo()).unwrap();}
        html.push_str(r#"</select></label><div class="col-auto"><button class="btn btn-outline-primary" type="submit">Filtrar</button></div></form><div class="px-3 py-2 border-top text-body-secondary small">"#);
        write!(html,"{} casos",datos.len()).unwrap();
        html.push_str(r#"</div><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Referencia</th><th>Apertura</th><th>Vencimiento</th><th class="text-end">Disputado USD</th><th class="text-end">Debit. neto USD</th><th>Estado</th><th class="text-end">Acciones</th></tr></thead><tbody>"#);
        if filas.is_empty(){html.push_str(r#"<tr><td colspan="7" class="py-5 text-center text-body-secondary"><i class="bi bi-folder2-open d-block fs-4 mb-2"></i>Todavía no hay disputas para esta consulta.</td></tr>"#);}else{html.push_str(&filas);}
        html.push_str("</tbody></table></div></section></div></div>");
        s.pagina(db,"Disputas de tarjetas","ventas.pos.index",&html)
    }).await
}

fn formulario_actuacion(
    html: &mut String,
    id: u64,
    captura: u64,
    caso: &Caso,
    hoy: &str,
    accion: Accion,
) -> Result<(), Error> {
    let clave = identificador().ok_or(Error::Base)?;
    let (valor, titulo) = match accion {
        Accion::Evidencia => ("evidencia", "Presentar evidencia"),
        Accion::Resolucion => ("resolver", "Resolver disputa"),
        Accion::Reapertura => ("reabrir", "Reabrir disputa"),
        _ => return Err(Error::Base),
    };
    write!(html,r#"<details class="border rounded p-3 mb-2"><summary class="fw-semibold">{titulo}</summary><form data-pos-adquirente-form method="post" action="{RUTA}/{id}/cobros/{captura}/disputas/{}/estado" class="row g-3 pt-3"><input type="hidden" name="clave_operacion" value="{clave}"><input type="hidden" name="accion" value="{valor}"><label class="col-md-4">Fecha<input class="form-control" type="date" name="fecha" min="{}" max="{}" value="{}" required></label>"#,e(&caso.id),e(caso.ultima_fecha()),e(hoy),e(hoy)).unwrap();
    match accion {
        Accion::Resolucion=>html.push_str(r#"<label class="col-md-8">Resultado confirmado<select class="form-select" name="resultado" required><option value="">Elegir resultado</option><option value="ganada">Ganada sin débito neto</option><option value="parcial">Resolución parcial</option><option value="perdida">Perdida por el total</option></select></label>"#),
        Accion::Reapertura=>write!(html,r#"<label class="col-md-8">Nuevo plazo de respuesta<input class="form-control" type="date" name="fecha_limite" min="{}" required></label>"#,e(caso.ultima_fecha())).unwrap(),
        _=>{},
    }
    html.push_str(r#"<label class="col-md-6">Referencia de evidencia o notificación<input class="form-control" name="evidencia" maxlength="250" required></label><label class="col-md-6">Observación<input class="form-control" name="motivo" maxlength="250" required></label><label class="col-12"><input class="form-check-input" type="checkbox" name="confirmada" value="1" required> Confirmo la actuación y su referencia externa.</label><div class="col-auto"><button type="submit" class="btn btn-primary">Registrar actuación</button></div></form></details>"#);
    Ok(())
}

async fn ficha(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((id, captura)): Path<(u64, u64)>,
) -> Response {
    administracion::ejecutar(estado,headers,Acceso::Operativo(CONCILIACION,"leer"),false,move|db,s|{
        let a=ambito(db,&s)?;let(hoy,_)=fecha(db)?;
        let cuenta=adquirente(db,&a,id,false)?;
        let registro=historicas(db,&a,id,captura)?.into_iter().next().ok_or(NO_ENCONTRADO)?;
        let disponible=if registro.revertida{0}else{let c=capturas(db,&a,id)?.into_iter().find(|c|c.id==captura).ok_or(NO_ENCONTRADO)?;c.importe-c.devuelto};
        let reservado=registro.casos.iter().filter(|c|c.estado.activa()).try_fold(0u64,|suma,c|suma.checked_add(c.restante()?).ok_or(Error::Base))?;
        let disponible=disponible.saturating_sub(reservado);
        if s.json{
            let casos=registro.casos.iter().map(|c|c.resumen(&hoy)).collect::<Result<Vec<_>,_>>()?;
            return Ok(Json(json!({"data":{"captura":captura,"factura":registro.factura,"revertida":registro.revertida,"importe":decimal(registro.importe,2),"disponible":decimal(disponible,2),"casos":casos}})).into_response());
        }
        let editar=s.cuenta.permiso(CONCILIACION,"actualizar")&&!registro.revertida;
        let crear=editar&&s.cuenta.permiso(COBROS,"escribir");
        let actuar=editar&&s.cuenta.permiso(COBROS,"actualizar");
        let mut html=cabecera("Disputas de la captura",&format!("{} · {}",cuenta.nombre,registro.numero));
        write!(html,r#"<div class="mb-3 d-flex gap-2 flex-wrap"><a class="btn btn-outline-secondary" href="{RUTA}/{id}/disputas"><i class="bi bi-arrow-left"></i> Disputas</a><a class="btn btn-outline-secondary" href="/ventas/documentos/{}">Factura {}</a><span class="badge text-bg-light align-self-center">Autorización {}</span></div>"#,registro.factura,e(&registro.numero),e(&registro.referencia)).unwrap();
        if registro.revertida{html.push_str(r#"<div class="alert alert-secondary">Captura cancelada. Historial disponible para consulta.</div>"#);}
        if crear&&disponible>0{
            let clave=identificador().ok_or(Error::Base)?;
            write!(html,r#"<section class="card mb-3"><div class="card-header fw-semibold"><i class="bi bi-plus-circle"></i> Nueva disputa</div><form data-pos-adquirente-form method="post" action="{RUTA}/{id}/cobros/{captura}/disputas" class="card-body row g-3"><input type="hidden" name="clave_operacion" value="{clave}"><label class="col-md-6">Referencia de caso del adquirente<input class="form-control" name="referencia" maxlength="90" required></label><label class="col-md-6">Principal disputado (USD)<input class="form-control" type="number" name="importe" min="0.01" max="{}" step="0.01" required></label><label class="col-md-6">Fecha de apertura<input type="date" class="form-control" name="fecha_apertura" value="{}" min="{}" max="{}" required></label><label class="col-md-6">Fecha límite de respuesta<input type="date" class="form-control" name="fecha_limite" min="{}" required></label><label class="col-md-6">Motivo de disputa<input class="form-control" name="motivo" maxlength="250" required></label><label class="col-md-6">Referencia de notificación<input class="form-control" name="evidencia" maxlength="250" required></label><label class="col-12"><input class="form-check-input" type="checkbox" name="confirmada" value="1" required> Recibí la notificación de disputa.</label><div class="col-auto"><button class="btn btn-primary" type="submit">Registrar disputa</button></div><p class="small text-body-secondary mb-0">La apertura del caso registra el seguimiento. Los efectos financieros se generan al contabilizar un contracargo confirmado.</p></form></section>"#,decimal(disponible,2),e(&hoy),e(&registro.fecha),e(&hoy),e(&registro.fecha)).unwrap();
        }
        if registro.casos.is_empty(){html.push_str(r#"<section class="card p-4 text-body-secondary text-center">Todavía no hay casos registrados.</section>"#);}
        for caso in &registro.casos {
            let vencida=caso.estado.activa()&&caso.fecha_limite.as_str()<hoy.as_str();
            write!(html,r#"<section class="card mb-3"><div class="card-header d-flex align-items-center justify-content-between gap-2 flex-wrap"><h2 class="h6 mb-0">{}</h2><span class="badge {}">{}</span></div><div class="card-body"><div class="row g-3"><div class="col-sm-6 col-lg-3"><small class="text-body-secondary">Principal disputado</small><div class="fw-semibold">USD {}</div></div><div class="col-sm-6 col-lg-3"><small class="text-body-secondary">Principal debitado neto</small><div class="fw-semibold">USD {}</div></div><div class="col-sm-6 col-lg-3"><small class="text-body-secondary">Apertura</small><div>{}</div></div><div class="col-sm-6 col-lg-3"><small class="text-body-secondary">Plazo de respuesta</small><div class="{}">{}{}</div></div></div><p class="mt-3">{}</p>"#,e(&caso.referencia),if vencida{"text-bg-danger"}else if caso.estado.activa(){"text-bg-warning"}else{"text-bg-secondary"},caso.estado.rotulo(),decimal(caso.importe,2),decimal(caso.debitado()?,2),e(&caso.fecha_apertura),if vencida{"text-danger"}else{""},e(&caso.fecha_limite),if vencida{" · vencido"}else{""},e(&caso.motivo)).unwrap();
            if crear&&caso.estado.activa()&&caso.restante()?>0&&cuenta.activo{write!(html,r#"<a class="btn btn-outline-primary mb-3" href="{RUTA}/{id}/cobros/{captura}/ajustes?caso={}">Registrar contracargo confirmado</a>"#,e(&caso.id)).unwrap();}
            if actuar {
                if caso.estado.activa(){
                    formulario_actuacion(&mut html,id,captura,caso,&hoy,Accion::Evidencia)?;
                    formulario_actuacion(&mut html,id,captura,caso,&hoy,Accion::Resolucion)?;
                }else{formulario_actuacion(&mut html,id,captura,caso,&hoy,Accion::Reapertura)?;}
            }
            html.push_str(r#"<h3 class="h6 mt-3">Historial del caso</h3><div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th>Fecha / usuario</th><th>Actuación</th><th>Referencia y observación</th><th class="text-end">Principal USD</th><th>Movimiento</th></tr></thead><tbody>"#);
            for evento in &caso.eventos{
                let plazo=evento.plazo.as_deref().map(|p|format!("<small class=\"d-block text-body-secondary\">Plazo: {}</small>",e(p))).unwrap_or_default();
                write!(html,r#"<tr><td>{}<small class="text-body-secondary d-block">Usuario #{} · {} UTC</small></td><td>{}</td><td>{}<small class="d-block text-body-secondary">{}</small>{plazo}</td><td class="text-end">{}</td><td>"#,e(&evento.fecha),evento.usuario,e(&evento.registrado_utc),evento.accion.rotulo(),e(&evento.evidencia),e(&evento.motivo),if evento.principal==0{"—".into()}else{decimal(evento.principal,2)}).unwrap();
                if let Some(op)=evento.operacion{write!(html,r#"<a title="Ver movimiento" href="/caja-bancos/movimientos/{op}">#{op}</a>"#).unwrap();}else{html.push('—');}
                html.push_str("</td></tr>");
            }
            html.push_str("</tbody></table></div></div></section>");
        }
        html.push_str("</div></div>");
        s.pagina(db,"Disputas de la captura","ventas.pos.index",&html)
    }).await
}
