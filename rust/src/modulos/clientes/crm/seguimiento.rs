//! Enlaza cada revisión con su pedido y sus facturas sin repetir los movimientos de cartera.
use super::{Detalle, Error, Sesion, ambito, dinero, e};
use crate::{
    modulos::clientes::cartera,
    persistencia::{Conexion, Consulta},
};
use serde_json::{Value, json};
use std::{collections::HashMap, fmt::Write};

const WMS: &str = "inventarios.wms.index";
const VENTAS: &str = "ventas.documentos.index";
const PEDIDOS: &str = "/inventarios/wms/pedidos";

#[derive(Default)]
pub(super) struct Flujo {
    pedidos: HashMap<u64, Pedido>,
    pub convertir: Option<u64>,
    cobrar: bool,
}
struct Pedido {
    id: u64,
    numero: String,
    estado: String,
    facturas: Vec<Factura>,
}
struct Factura {
    id: u64,
    numero: String,
    total: u64,
    anulada: bool,
    saldo: Option<i64>,
    cobrado: Option<i64>,
}

pub(super) fn sin_pedido_activo(db: &mut Conexion, s: &Sesion, id: u64) -> Result<(), Error> {
    let (empresa, sucursal) = ambito(s)?;
    if db.exec_first::<u64,_>("SELECT p.id FROM crm_cotizaciones c JOIN inv_wms_pedidos p
        ON p.id_empresa=c.id_empresa AND p.id_sucursal=c.id_sucursal AND p.id_cotizacion=c.id_documento
        WHERE c.id_empresa=? AND c.id_sucursal=? AND c.id_oportunidad=? AND p.estado<>'cancelado' LIMIT 1",
        (empresa,sucursal,id))?.is_some(){
        return Err(Error::Conflicto("La oportunidad ya tiene un pedido. Revisa su estado antes de cambiar la propuesta o cerrar como perdida."));
    }
    Ok(())
}

pub(super) fn cargar(
    db: &mut Conexion,
    s: &Sesion,
    d: &Detalle,
    ultima: Option<&super::Cotizacion>,
    hoy: &str,
) -> Result<Flujo, Error> {
    let mut flujo = Flujo::default();
    let Some(cot) = ultima else { return Ok(flujo) };
    if !s.cuenta.permiso(WMS, "leer") {
        return Ok(flujo);
    }
    let (empresa, sucursal) = ambito(s)?;
    let filas:Vec<(u64,u64,String,String)>=db.exec("SELECT p.id_cotizacion,p.id,p.numero,p.estado FROM crm_cotizaciones c
        JOIN inv_wms_pedidos p ON p.id_empresa=c.id_empresa AND p.id_sucursal=c.id_sucursal AND p.id_cotizacion=c.id_documento
        WHERE c.id_empresa=? AND c.id_sucursal=? AND c.id_oportunidad=?",(empresa,sucursal,d.id))?;
    for (origen, id, numero, estado) in filas {
        flujo.pedidos.insert(
            origen,
            Pedido {
                id,
                numero,
                estado,
                facturas: vec![],
            },
        );
    }
    if !cot.anulada
        && d.etapa != "perdida"
        && cot.fecha.as_str() <= hoy
        && cot.valida_hasta.as_str() >= hoy
        && !flujo.pedidos.contains_key(&cot.id)
        && !flujo.pedido_activo()
        && s.cuenta.permiso(WMS, "escribir")
        && s.cuenta.permiso(VENTAS, "escribir")
    {
        let disponible = crate::modulos::inventarios::wms::COTIZACION_DISPONIBLE;
        if db.exec_first::<u64,_>(format!("SELECT d.id FROM com_documentos d WHERE d.id_empresa=? AND d.id_sucursal=? AND d.id=? AND {disponible}"),(empresa,sucursal,cot.id))?.is_some(){
            flujo.convertir=Some(cot.id);
        }
    }
    if flujo.pedidos.is_empty() || !s.cuenta.permiso(VENTAS, "leer") {
        return Ok(flujo);
    }
    flujo.cobrar = s
        .cuenta
        .permiso("caja-bancos.movimientos.index", "escribir");
    let mut params = Vec::<mysql::Value>::new();
    let (cte, campos, unir) = if let Some(cliente) = d.id_cliente
        && s.cuenta
            .permiso("clientes.reportes.cuentas-por-cobrar", "leer")
    {
        params.extend_from_slice(&[empresa.into(), sucursal.into(), cliente.into(), hoy.into()]);
        let entero = db.sql("SIGNED", "BIGINT");
        (
            cartera::facturas(db, false),
            format!("CAST(t.saldo AS {entero}),CAST(t.cobrado AS {entero})"),
            "LEFT JOIN saldos t ON t.id=f.id AND f.anulado_at IS NULL",
        )
    } else {
        (String::new(), "NULL,NULL".into(), "")
    };
    params.extend_from_slice(&[empresa.into(), sucursal.into(), d.id.into()]);
    type Fila = (u64, u64, String, u64, bool, Option<i64>, Option<i64>);
    let filas:Vec<Fila>=db.exec(format!("{cte} SELECT c.id_documento,f.id,f.numero,f.total,f.anulado_at IS NOT NULL,{campos}
        FROM crm_cotizaciones c JOIN com_documentos f ON f.id_empresa=c.id_empresa AND f.id_sucursal=c.id_sucursal
        AND f.id_documento_origen=c.id_documento AND f.modulo='ventas' AND f.tipo='documentos' {unir}
        WHERE c.id_empresa=? AND c.id_sucursal=? AND c.id_oportunidad=? ORDER BY f.fecha,f.id"),mysql::Params::Positional(params))?;
    for (origen, id, numero, total, anulada, saldo, cobrado) in filas {
        if let Some(pedido) = flujo.pedidos.get_mut(&origen) {
            pedido.facturas.push(Factura {
                id,
                numero,
                total,
                anulada,
                saldo,
                cobrado,
            })
        }
    }
    Ok(flujo)
}

fn importe(valor: i64) -> String {
    format!(
        "{}{}",
        if valor < 0 { "−" } else { "" },
        dinero(valor.unsigned_abs())
    )
}

impl Flujo {
    pub fn pedido_activo(&self) -> bool {
        self.pedidos.values().any(|p| p.estado != "cancelado")
    }

    pub fn json(&self, id: u64) -> Value {
        let Some(p) = self.pedidos.get(&id) else {
            return Value::Null;
        };
        let facturas:Vec<_>=p.facturas.iter().map(|f|json!({"id":f.id,"numero":f.numero,"total":f.total,"anulada":f.anulada,"saldo":f.saldo,"cobrado":f.cobrado})).collect();
        json!({"id":p.id,"numero":p.numero,"estado":p.estado,"facturas":facturas})
    }
    pub fn accion(&self, id: u64) -> String {
        if self.convertir == Some(id) {
            return format!(
                r#"<a class="btn btn-sm btn-primary ms-1" href="{PEDIDOS}/crear?id_cotizacion={id}"><i class="bi bi-box-seam"></i> Crear pedido</a>"#
            );
        }
        let Some(p) = self.pedidos.get(&id) else {
            return String::new();
        };
        let mut html = format!(
            r#"<a class="btn btn-sm btn-outline-primary ms-1" href="{PEDIDOS}/{}">Pedido {} · {}</a>"#,
            p.id,
            e(&p.numero),
            e(&p.estado)
        );
        for f in &p.facturas {
            write!(html,r#"<div class="mt-2 small"><a href="/ventas/documentos/{}">Factura {}</a> · USD {}"#,f.id,e(&f.numero),dinero(f.total)).unwrap();
            if f.anulada {
                html.push_str(" · Anulada");
            } else if let (Some(cobrado), Some(saldo)) = (f.cobrado, f.saldo) {
                let etiqueta = if saldo < 0 {
                    "A favor"
                } else if saldo == 0 {
                    "Saldada"
                } else {
                    "Saldo"
                };
                write!(
                    html,
                    "<div>Cobrado USD {} · {etiqueta} USD {}</div>",
                    importe(cobrado),
                    dinero(saldo.unsigned_abs())
                )
                .unwrap();
                if self.cobrar && saldo > 0 {
                    write!(html,r#"<a class="btn btn-sm btn-outline-primary" data-ajax-open="Registrar cobro" href="/ventas/documentos/{}/cobro">Registrar cobro</a>"#,f.id).unwrap();
                }
            }
            html.push_str("</div>");
        }
        html
    }
}
