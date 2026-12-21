//! Sustento fiscal de liquidaciones por reembolso de gastos de empleados.
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{
    compra::{self, Error, campo},
    dominio::Ambito,
    sri, xml_compra,
};
use crate::{
    modulos::configuracion::administracion,
    persistencia::{Conexion, Consulta},
};

pub(super) const MODO: &str = "reembolso";

pub(super) struct Sustentos {
    pub facturas: Vec<xml_compra::Factura>,
    pub comprobantes: Vec<Value>,
    pub claves: Vec<String>,
    pub empleado: u64,
}

struct Titular {
    empleado: u64,
    identificacion: String,
    ingreso: String,
}

fn titular(db: &mut Conexion, a: &Ambito, fecha: &str, datos: &Value) -> Result<Titular, Error> {
    let proveedor = compra::id_regla(&datos["id_tercero"])
        .ok_or_else(|| campo("id_tercero", "Selecciona el empleado como proveedor."))?;
    let texto = db.sql("CHAR", "TEXT");
    let filas: Vec<(u64, String, String)> = db.exec(format!("SELECT e.id,p.identificacion,CAST(e.ingreso AS {texto})
        FROM erp_proveedores p JOIN rh_empleados e ON e.id_empresa=p.id_empresa
        AND (e.id_persona=p.id_persona OR (e.id_persona IS NULL AND e.identificacion=p.identificacion))
        WHERE p.id_empresa=? AND p.id=? AND p.activo AND p.deleted_at IS NULL
        AND p.tipo_identificacion IN ('cedula','ruc') AND e.id_sucursal=? AND e.ingreso<=?
        AND (e.salida IS NULL OR e.salida>=?)"),(a.empresa,proveedor,a.sucursal,fecha,fecha))?;
    let [(empleado, identificacion, ingreso)] = filas.as_slice() else {
        return Err(campo(
            "id_tercero",
            "Selecciona un empleado con relación laboral vigente en esta sucursal, identificado como proveedor.",
        ));
    };
    Ok(Titular {
        empleado: *empleado,
        identificacion: identificacion.clone(),
        ingreso: ingreso.clone(),
    })
}

fn claves(datos: &Value, ambiente: u8) -> Result<Vec<String>, Error> {
    let claves = datos["claves_reembolso"]
        .as_array()
        .filter(|v| (1..=5).contains(&v.len()))
        .ok_or_else(|| {
            campo(
                "claves_reembolso",
                "Ingresa entre una y cinco claves de facturas electrónicas del empleado.",
            )
        })?;
    let mut vistos = BTreeSet::new();
    let mut resultado = Vec::new();
    for (i, clave) in claves.iter().enumerate() {
        let clave = clave.as_str().map(str::trim).filter(|c| aitrol::fiscal::numero_de_compra(c).is_some())
            .filter(|c| c.as_bytes()[23] == b'0' + ambiente)
            .ok_or_else(|| campo("claves_reembolso", format!("La clave {} debe corresponder a una factura de 49 dígitos del ambiente SRI de la empresa.", i+1)))?;
        if !vistos.insert(clave) {
            return Err(campo("claves_reembolso", "Elimina las claves duplicadas."));
        }
        resultado.push(clave.to_owned());
    }
    Ok(resultado)
}

pub(super) fn consultar(
    clave: &str,
    #[cfg(test)] simulado: Option<&crate::nativo::SimuladorSri>,
) -> Result<String, Error> {
    let (vigencia, _) = sri::consultar_vigencia(
        clave,
        #[cfg(test)]
        simulado,
    );
    if vigencia.as_ref().map(|v| v.estado) != Some("AUTORIZADO") {
        return Err(campo(
            "claves_reembolso",
            "El SRI no confirmó la vigencia de una factura de sustento. Revisa su estado y vuelve a consultar.",
        ));
    }
    let respuesta = sri::consultar(
        clave,
        "factura",
        #[cfg(test)]
        simulado,
    );
    respuesta
        .xml
        .filter(|_| respuesta.estado == "AUTORIZADO")
        .ok_or_else(|| campo("claves_reembolso", respuesta.mensajes.join(" ")))
}

pub(super) fn preparar(
    db: &mut Conexion,
    a: &Ambito,
    fecha: &str,
    ambiente: u8,
    datos: &Value,
    consultar: &impl Fn(&str) -> Result<String, Error>,
) -> Result<Sustentos, Error> {
    let titular = titular(db, a, fecha, datos)?;
    let claves = claves(datos, ambiente)?;
    let mut facturas = Vec::new();
    let mut comprobantes = Vec::new();
    for clave in &claves {
        let original = consultar(clave)?;
        let factura = leer_original(&original, clave, &titular, fecha)?;
        validar_duplicado(db, a.empresa, &factura, clave)?;
        comprobantes.push(comprobante(&factura, clave, &original)?);
        facturas.push(factura);
    }
    if facturas.iter().map(|f| f.lineas.len()).sum::<usize>() > 100 {
        return Err(campo(
            "claves_reembolso",
            "El conjunto de comprobantes supera cien líneas. Divide el reembolso.",
        ));
    }
    if facturas
        .iter()
        .map(|f| f.subtotal + f.impuesto)
        .sum::<u64>()
        == 0
    {
        return Err(campo(
            "claves_reembolso",
            "El reembolso debe tener un importe positivo.",
        ));
    }
    Ok(Sustentos {
        facturas,
        comprobantes,
        claves,
        empleado: titular.empleado,
    })
}

fn leer_original(
    original: &str,
    clave: &str,
    titular: &Titular,
    fecha: &str,
) -> Result<xml_compra::Factura, Error> {
    let original_xml = super::xml::leer(original).map_err(|e| campo("claves_reembolso", e))?;
    if original_xml.nombre() != "autorizacion"
        || original_xml.valor("estado") != "AUTORIZADO"
        || original_xml.valor("numeroAutorizacion") != clave
        || original_xml.valor("fechaAutorizacion").is_empty()
    {
        return Err(campo(
            "claves_reembolso",
            "El sustento debe ser una factura con autorización del SRI.",
        ));
    }
    let documento = super::xml::leer(original_xml.valor("comprobante"))
        .map_err(|e| campo("claves_reembolso", e))?;
    if documento.hijo("reembolsos").is_some()
        || documento
            .hijo("infoFactura")
            .is_some_and(|i| i.valor("codDocReembolso") == "41")
    {
        return Err(campo(
            "claves_reembolso",
            "Selecciona los comprobantes originales del gasto, sin volver a reembolsar una factura de reembolso.",
        ));
    }
    let factura = xml_compra::leer(original, &titular.identificacion).map_err(|e| match e {
        Error::Campo(_, mensaje) => campo(
            "claves_reembolso",
            mensaje.replace("empresa activa", "identificación del empleado"),
        ),
        otro => otro,
    })?;
    if factura.fecha.as_str() > fecha
        || factura.fecha < titular.ingreso
        || factura.fiscal["clave_acceso"] != clave
    {
        return Err(campo(
            "claves_reembolso",
            "La factura original debe estar a nombre del empleado, dentro de la relación laboral y emitida hasta la fecha de liquidación.",
        ));
    }
    Ok(factura)
}

fn comprobante(f: &xml_compra::Factura, clave: &str, original: &str) -> Result<Value, Error> {
    let tipo = match f.ruc.as_bytes()[2] {
        b'0'..=b'5' => "01",
        b'6' | b'9' => "02",
        _ => {
            return Err(campo(
                "claves_reembolso",
                "No se pudo determinar el tipo de proveedor del comprobante de sustento.",
            ));
        }
    };
    let mut impuestos = BTreeMap::<u64, (u64, u64, u64)>::new();
    for l in &f.lineas {
        let codigo = l.iva_codigo.ok_or_else(|| {
            campo(
                "claves_reembolso",
                "El comprobante original tiene un código de IVA que necesita revisión.",
            )
        })?;
        let acumulado = impuestos.entry(codigo).or_insert((l.tasa, 0, 0));
        if acumulado.0 != l.tasa {
            return Err(campo(
                "claves_reembolso",
                "Una tarifa fiscal del comprobante no es consistente.",
            ));
        }
        acumulado.1 += l.subtotal;
        acumulado.2 += l.impuesto;
    }
    let impuestos: Vec<Value> = impuestos.into_iter().map(|(codigo,(tasa,base,valor))| json!({"codigo":codigo,"tasa":tasa,"base":base,"valor":valor})).collect();
    Ok(
        json!({"clave_acceso":clave,"ruc":f.ruc,"proveedor":f.proveedor,"tipo_proveedor":tipo,"numero":f.numero,
        "fecha":f.fecha,"subtotal":f.subtotal,"impuesto":f.impuesto,"impuestos":impuestos,"xml_autorizado":original}),
    )
}

pub(super) fn usado(db: &mut Conexion, empresa: u64, clave: &str) -> Result<bool, Error> {
    let coincide = db.sql(
        "JSON_CONTAINS(COALESCE(JSON_EXTRACT(d.datos_factura,'$.claves_reembolso'),'[]'),JSON_QUOTE(?))",
        "EXISTS(SELECT 1 FROM jsonb_array_elements_text(CASE WHEN jsonb_typeof(CAST(d.datos_factura AS JSONB)->'claves_reembolso')='array' THEN CAST(d.datos_factura AS JSONB)->'claves_reembolso' ELSE '[]'::jsonb END) AS clave(valor) WHERE clave.valor=?)",
    );
    Ok(db.exec_first::<bool,_>(format!("SELECT EXISTS(SELECT 1 FROM com_documentos d WHERE d.id_empresa=? AND d.modulo='compras'
        AND d.tipo='liquidaciones' AND d.anulado_at IS NULL AND {coincide})"),(empresa,clave))?.unwrap_or(false))
}

pub(super) fn usado_numero(
    db: &mut Conexion,
    empresa: u64,
    ruc: &str,
    numero: &str,
) -> Result<bool, Error> {
    let coincide = db.sql(
        "JSON_CONTAINS(COALESCE(JSON_EXTRACT(d.datos_factura,'$.reembolso.comprobantes'),'[]'),JSON_OBJECT('ruc',?,'numero',?))",
        "EXISTS(SELECT 1 FROM jsonb_array_elements(CASE WHEN jsonb_typeof(CAST(d.datos_factura AS JSONB)#>'{reembolso,comprobantes}')='array' THEN CAST(d.datos_factura AS JSONB)#>'{reembolso,comprobantes}' ELSE '[]'::jsonb END) AS c(valor) WHERE c.valor->>'ruc'=? AND c.valor->>'numero'=?)",
    );
    Ok(db.exec_first::<bool,_>(format!("SELECT EXISTS(SELECT 1 FROM com_documentos d WHERE d.id_empresa=? AND d.modulo='compras'
        AND d.tipo='liquidaciones' AND d.anulado_at IS NULL AND {coincide})"),(empresa,ruc,numero))?.unwrap_or(false))
}

fn validar_duplicado(
    db: &mut Conexion,
    empresa: u64,
    f: &xml_compra::Factura,
    clave: &str,
) -> Result<(), Error> {
    let campo_clave = db.sql(
        "JSON_UNQUOTE(JSON_EXTRACT(d.datos_factura,'$.clave_acceso'))",
        "CAST(d.datos_factura AS JSONB)->>'clave_acceso'",
    );
    if usado(db,empresa,clave)? || db.exec_first::<bool,_>(format!("SELECT EXISTS(SELECT 1 FROM com_documentos d
        LEFT JOIN erp_proveedores p ON p.id_empresa=d.id_empresa AND p.id=d.id_proveedor
        WHERE d.id_empresa=? AND d.modulo='compras' AND d.tipo IN ('documentos','facturas-importacion') AND d.anulado_at IS NULL
        AND (d.numero=? OR {campo_clave}=? OR (p.identificacion=? AND d.numero=?)))"),
        (empresa,clave,clave,&f.ruc,&f.numero))?.unwrap_or(false) {
        return Err(Error::Conflicto("Una factura de sustento ya está registrada como compra o reembolso vigente de esta empresa."));
    }
    Ok(())
}

pub(super) fn verificar(
    db: &mut Conexion,
    a: &Ambito,
    fecha: &str,
    ambiente: u8,
    datos: &Value,
    sustentos: &Sustentos,
) -> Result<Value, Error> {
    let titular = titular(db, a, fecha, datos)?;
    if titular.empleado != sustentos.empleado || claves(datos, ambiente)? != sustentos.claves {
        return Err(Error::Conflicto(
            "La identificación o el ambiente fiscal cambió. Revisa el sustento nuevamente.",
        ));
    }
    for ((f, clave), comprobante) in sustentos
        .facturas
        .iter()
        .zip(&sustentos.claves)
        .zip(&sustentos.comprobantes)
    {
        leer_original(
            comprobante["xml_autorizado"].as_str().unwrap_or_default(),
            clave,
            &titular,
            fecha,
        )?;
        validar_duplicado(db, a.empresa, f, clave)?;
    }
    if administracion::bandera(&datos["confirmar_gastos"]) != Some(true) {
        return Err(campo(
            "confirmar_gastos",
            "Confirma que el empleado pagó estos gastos por cuenta de la empresa y que se atendieron las retenciones originales cuando correspondían.",
        ));
    }
    let cuenta_gasto = cuenta(
        db,
        a.empresa,
        &datos["id_cuenta_gasto"],
        "gasto",
        "id_cuenta_gasto",
    )?;
    let cuenta_pasivo = cuenta(
        db,
        a.empresa,
        &datos["id_cuenta_pasivo"],
        "pasivo",
        "id_cuenta_pasivo",
    )?;
    let iva_credito = administracion::bandera(&datos["iva_credito"])
        .ok_or_else(|| campo("iva_credito", "Selecciona el tratamiento contable del IVA."))?;
    Ok(
        json!({"id_empleado":titular.empleado,"cuenta_gasto":cuenta_gasto,"cuenta_pasivo":cuenta_pasivo,
        "iva_credito":iva_credito,"comprobantes":sustentos.comprobantes}),
    )
}

fn cuenta(
    db: &mut Conexion,
    empresa: u64,
    valor: &Value,
    clase: &str,
    nombre: &str,
) -> Result<u64, Error> {
    let id =
        compra::id_regla(valor).ok_or_else(|| campo(nombre, "Selecciona una cuenta auxiliar."))?;
    db.exec_first("SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar AND NOT efectivo AND clase=? FOR UPDATE",
        (empresa,id,clase))?.ok_or_else(|| campo(nombre,format!("Selecciona una cuenta auxiliar activa de {clase} de tu empresa.")))
}

pub(super) fn asiento(
    db: &mut Conexion,
    a: &Ambito,
    usuario: u64,
    doc: u64,
    fecha: &str,
    numero: &str,
    subtotal: u64,
    impuesto: u64,
    reembolso: &Value,
) -> Result<u64, Error> {
    let reglas = compra::reglas_contables(db, a.empresa, fecha)?;
    let gasto = cuenta(
        db,
        a.empresa,
        &reembolso["cuenta_gasto"],
        "gasto",
        "id_cuenta_gasto",
    )?;
    let pasivo = cuenta(
        db,
        a.empresa,
        &reembolso["cuenta_pasivo"],
        "pasivo",
        "id_cuenta_pasivo",
    )?;
    let credito = reembolso["iva_credito"].as_bool().unwrap_or(false);
    let mut partidas = vec![
        (gasto, subtotal + if credito { 0 } else { impuesto }, 0),
        (pasivo, 0, subtotal + impuesto),
    ];
    if credito && impuesto > 0 {
        let iva = cuenta(
            db,
            a.empresa,
            &reglas["impuesto_compras"],
            "activo",
            "iva_credito",
        )?;
        partidas.push((iva, impuesto, 0));
    }
    partidas.retain(|(_, debe, haber)| *debe > 0 || *haber > 0);
    compra::publicar_asiento(
        db,
        a.empresa,
        usuario,
        doc,
        fecha,
        &format!("Reembolso de gastos · {numero}"),
        partidas,
    )
}

pub(super) fn resumen(sustentos: &Sustentos) -> Value {
    let subtotal: u64 = sustentos.facturas.iter().map(|f| f.subtotal).sum();
    let impuesto: u64 = sustentos.facturas.iter().map(|f| f.impuesto).sum();
    let comprobantes: Vec<Value> = sustentos
        .comprobantes
        .iter()
        .map(|c| {
            json!({"numero":c["numero"],"proveedor":c["proveedor"],
        "fecha":c["fecha"],"subtotal":c["subtotal"],"impuesto":c["impuesto"]})
        })
        .collect();
    json!({"comprobantes":comprobantes,"subtotal":subtotal,"impuesto":impuesto,"total":subtotal+impuesto})
}
