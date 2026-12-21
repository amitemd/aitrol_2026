use std::{collections::BTreeMap, fmt::Write};

use super::{
    Cobro, Concepto, Movimiento, Vinculado, enlace_documento, enlaces_cobro, estado_cobro,
    metadatos, referencia_cobro, saldo_visible,
};
use crate::{
    modulos::{
        comercial::{dominio::Documento, vista::importe, xml_compra::decimal},
        panel::infraestructura::Cuenta,
    },
    vista_acceso::escapar as e,
};

type Asiento = (u64, u64);

pub(super) struct Datos<'a> {
    pub factura: &'a Documento,
    pub venta: bool,
    pub modulo: &'a str,
    pub cuenta: &'a Cuenta,
    pub periodo: u16,
    pub saldo: Option<i128>,
    pub creado: &'a str,
    pub usuario: Option<u64>,
    pub anulada: Option<&'a str>,
    pub vinculados: &'a [Vinculado],
    pub movimientos: &'a [Movimiento],
    pub cobros: &'a [Cobro],
    pub conceptos: &'a [Concepto],
    pub asientos: &'a BTreeMap<u64, (Option<Asiento>, Option<Asiento>)>,
    pub fechas_asientos: &'a BTreeMap<u64, (String, String)>,
}

struct Ficha {
    destino: String,
    etiqueta: &'static str,
    icono: &'static str,
    referencia: String,
}

#[derive(Default)]
struct Recorrido {
    relaciones: Vec<Ficha>,
    eventos: Vec<(String, String, Ficha)>,
}

impl Recorrido {
    fn evento(
        &mut self,
        (fecha, hora): (&str, &str),
        destino: &str,
        etiqueta: &'static str,
        icono: &'static str,
        referencia: &str,
    ) {
        let dia = fecha.get(..10).unwrap_or(fecha);
        self.eventos.push((
            dia.into(),
            hora.into(),
            Ficha {
                destino: destino.into(),
                etiqueta,
                icono,
                referencia: referencia.into(),
            },
        ));
    }
}

pub(super) fn renderizar(html: &mut String, datos: Datos<'_>) {
    let d = datos.factura;
    let mapa = format!("traza-{}-{}", datos.modulo, d.id);
    let origen = format!("{mapa}-factura");
    let titulo = if datos.venta {
        "Factura de venta"
    } else {
        "Factura de compra"
    };
    let emision = if datos.venta {
        "Emisión"
    } else {
        "Fecha de factura"
    };
    let mut recorrido = Recorrido::default();
    recorrido.evento(
        (&d.fecha, datos.creado),
        &origen,
        emision,
        "bi-receipt-cutoff",
        &d.numero,
    );
    if let Some(fecha) = datos.anulada {
        recorrido.evento(
            (fecha, fecha),
            &origen,
            "Anulación",
            "bi-x-circle",
            &d.numero,
        );
    }
    write!(html, r#"<details class="trazabilidad-diagrama" data-trazabilidad-diagrama>
        <summary><i class="bi bi-diagram-3 trazabilidad-diagrama__icono" aria-hidden="true"></i><strong>Diagrama de trazabilidad</strong>
        <i class="bi bi-chevron-down trazabilidad-diagrama__flecha" aria-hidden="true"></i></summary>
        <div class="trazabilidad-diagrama__lienzo">
        <svg class="trazabilidad-diagrama__conexiones" aria-hidden="true" focusable="false"><g></g></svg>
        <div class="trazabilidad-diagrama__nodo trazabilidad-diagrama__nodo--origen" id="{origen}">
        <div class="trazabilidad-diagrama__emblema" aria-hidden="true"><i class="bi bi-receipt-cutoff"></i></div>
        <div class="trazabilidad-diagrama__datos"><span>{titulo}</span><strong>{}</strong><span>{}</span>
        <span><i class="bi bi-calendar3 me-1" aria-hidden="true"></i>{}</span>"#,
        e(&d.numero), e(&d.tercero), fecha_local(&d.fecha)).unwrap();
    if let Some(usuario) = datos.usuario {
        write!(html, r#"<span><i class="bi bi-person me-1" aria-hidden="true"></i>Usuario N.º {usuario}</span>"#).unwrap();
    }
    if !d.anulado && datos.asientos.get(&d.id).is_none_or(|v| v.0.is_none()) {
        html.push_str("<span>Pendiente de contabilizar</span>");
    }
    write!(
        html,
        r#"</div><div class="trazabilidad-diagrama__pie-origen">{}<strong>USD {}</strong></div>"#,
        estado(d.anulado, "Anulada"),
        importe(d.total)
    )
    .unwrap();
    if let Some(saldo) = datos.saldo {
        let (etiqueta, monto) = saldo_visible(saldo);
        write!(html, r#"<div class="trazabilidad-diagrama__pie-origen"><span>{etiqueta}</span><strong>USD {monto}</strong></div>"#).unwrap();
    }
    html.push_str("</div>");
    transacciones(html, &datos, &mut recorrido, &mapa, d.id);
    documentos(html, &datos, &mut recorrido, &mapa);
    conceptos(html, datos.conceptos);
    cobros(html, datos.cobros, datos.cuenta, &mut recorrido, &mapa);
    if recorrido.relaciones.is_empty() && datos.movimientos.is_empty() {
        html.push_str(r#"<p class="trazabilidad-diagrama__vacio">Este documento todavía no tiene transacciones ni documentos vinculados.</p>"#);
    }
    renderizar_recorrido(html, recorrido);
    html.push_str("</div></details>");
}

fn documentos(html: &mut String, datos: &Datos<'_>, recorrido: &mut Recorrido, mapa: &str) {
    if datos.vinculados.is_empty() {
        return;
    }
    let mut grupos = BTreeMap::<_, Vec<_>>::new();
    for documento @ (id, tipo, numero, fecha, _, anulado, alta, _) in datos.vinculados {
        let (etiqueta, icono, _) = metadatos(tipo);
        let destino = format!("{mapa}-documento-{id}");
        recorrido.evento((fecha, alta), &destino, etiqueta, icono, numero);
        recorrido.relaciones.push(Ficha {
            destino: destino.clone(),
            etiqueta,
            icono,
            referencia: numero.clone(),
        });
        if let Some(anulado) = anulado {
            recorrido.evento(
                (anulado, anulado),
                &destino,
                "Anulación",
                "bi-x-circle",
                numero,
            );
        }
        grupos.entry(etiqueta).or_default().push(documento);
    }
    rama(
        html,
        "documentos",
        "bi-link-45deg",
        "Documentos vinculados",
        datos.vinculados.len(),
        "div",
    );
    for (etiqueta, grupo) in grupos {
        let (_, icono, color) = metadatos(&grupo[0].1);
        write!(html, r#"<section class="trazabilidad-diagrama__grupo"><h4><i class="bi {icono}" aria-hidden="true"></i>
            {etiqueta} <span>{}</span></h4><ul class="trazabilidad-diagrama__lista" role="list">"#, grupo.len()).unwrap();
        for documento @ (id, _, _, fecha, total, anulado, ..) in grupo {
            write!(html, r#"<li id="{mapa}-documento-{id}"><div class="trazabilidad-diagrama__nodo trazabilidad-diagrama__nodo--{color}">
                <i class="bi {icono} trazabilidad-diagrama__icono" aria-hidden="true"></i>
                <div class="trazabilidad-diagrama__datos"><span>{}</span>{}<span>USD {}</span></div>{}</div>
                <div class="trazabilidad-diagrama__derivaciones">"#, fecha_local(fecha),
                enlace_documento(documento, datos.modulo, datos.periodo, datos.cuenta, true), importe(*total),
                estado(anulado.is_some(), "Anulado")).unwrap();
            transacciones(html, datos, recorrido, mapa, *id);
            html.push_str("</div></li>");
        }
        html.push_str("</ul></section>");
    }
    html.push_str("</div></section>");
}

fn transacciones(
    html: &mut String,
    datos: &Datos<'_>,
    recorrido: &mut Recorrido,
    mapa: &str,
    documento: u64,
) {
    let (asiento, reversa) = datos.asientos.get(&documento).copied().unwrap_or_default();
    let asientos = [
        ("Asiento contable", asiento),
        ("Asiento de reversión", reversa),
    ];
    let total = asientos.iter().filter(|(_, a)| a.is_some()).count();
    if total > 0 {
        rama(
            html,
            "contabilidad",
            "bi-journal-text",
            "Contabilidad",
            total,
            "ul",
        );
        let permiso = datos.cuenta.permiso("contabilidad.asientos.index", "leer");
        for (etiqueta, asiento) in asientos {
            let Some((id, numero)) = asiento else {
                continue;
            };
            let destino = format!("{mapa}-asiento-{documento}-{id}");
            let nombre = format!("N.º {numero}");
            if let Some((fecha, alta)) = datos.fechas_asientos.get(&id) {
                recorrido.evento(
                    (fecha, alta),
                    &destino,
                    etiqueta,
                    "bi-journal-text",
                    &nombre,
                );
            }
            let enlace = if permiso {
                format!(
                    r#"<a href="/contabilidad/asientos/{id}" target="_blank" rel="noopener">{nombre}</a>"#
                )
            } else {
                format!("<strong>{nombre}</strong>")
            };
            recorrido.relaciones.push(Ficha {
                destino: destino.clone(),
                etiqueta,
                icono: "bi-journal-text",
                referencia: nombre,
            });
            write!(html, r#"<li class="trazabilidad-diagrama__nodo trazabilidad-diagrama__nodo--asiento" id="{destino}">
                <i class="bi bi-journal-text trazabilidad-diagrama__icono" aria-hidden="true"></i>
                <div class="trazabilidad-diagrama__datos"><span>{etiqueta}</span>{enlace}</div></li>"#).unwrap();
        }
        html.push_str("</ul></section>");
    }
    let inicio = datos.movimientos.partition_point(|m| m.0 < documento);
    let fin = datos.movimientos.partition_point(|m| m.0 <= documento);
    let movimientos = &datos.movimientos[inicio..fin];
    if movimientos.is_empty() {
        return;
    }
    rama(
        html,
        "inventario",
        "bi-box-seam",
        "Inventario",
        movimientos.len(),
        "ul",
    );
    let permiso = datos
        .cuenta
        .permiso("inventarios.movimientos.index", "leer");
    for (_, id, reversa, tipo, cantidad, _, bodega, fecha, producto, codigo) in movimientos {
        let destino = format!("{mapa}-inventario-{documento}-{id}");
        let etiqueta = if *reversa {
            "Reversión de inventario"
        } else {
            "Movimiento de inventario"
        };
        let nombre = format!("Movimiento N.º {id}");
        recorrido.evento(
            (fecha, fecha),
            &destino,
            etiqueta,
            "bi-box-seam",
            &format!("N.º {id}"),
        );
        let enlace = if permiso {
            format!(
                r#"<a href="/inventarios/movimientos/{id}" target="_blank" rel="noopener">{nombre}</a>"#
            )
        } else {
            format!("<strong>{nombre}</strong>")
        };
        let sentido = match tipo.as_str() {
            "entrada" => "Entrada",
            "salida" => "Salida",
            _ => "Cantidad",
        };
        write!(html, r#"<li class="trazabilidad-diagrama__nodo trazabilidad-diagrama__nodo--inventario" id="{destino}">
            <i class="bi bi-box-seam trazabilidad-diagrama__icono" aria-hidden="true"></i>
            <div class="trazabilidad-diagrama__datos"><span>{etiqueta}</span>
            <div class="trazabilidad-diagrama__partida"><strong>{}</strong><span>{} · {}</span>
            <span class="trazabilidad-diagrama__cantidad">{sentido} {}</span></div>{enlace}</div></li>"#,
            e(producto), e(codigo), e(bodega.as_deref().unwrap_or("—")), decimal(*cantidad, 3)).unwrap();
    }
    html.push_str("</ul></section>");
}

fn conceptos(html: &mut String, conceptos: &[Concepto]) {
    if conceptos.is_empty() {
        return;
    }
    rama(
        html,
        "conceptos",
        "bi-card-checklist",
        "Productos y servicios facturados",
        conceptos.len(),
        "ul",
    );
    for (descripcion, cantidad, total, tipo, codigo) in conceptos {
        let etiqueta = match tipo.as_deref() {
            Some("servicio") => "Servicio facturado",
            Some("producto") => "Producto inventariable",
            Some("no_inventariable") => "Producto no inventariable",
            _ => "Concepto facturado",
        };
        let codigo = codigo
            .as_deref()
            .filter(|c| !c.is_empty())
            .map_or_else(String::new, |c| format!(" · {}", e(c)));
        write!(
            html,
            r#"<li class="trazabilidad-diagrama__nodo"><div class="trazabilidad-diagrama__datos">
            <span>{etiqueta}{codigo}</span><strong>{}</strong><span>{} · USD {}</span></div></li>"#,
            e(descripcion),
            decimal(*cantidad, 3),
            importe(*total)
        )
        .unwrap();
    }
    html.push_str("</ul></section>");
}

fn cobros(
    html: &mut String,
    cobros: &[Cobro],
    cuenta: &Cuenta,
    recorrido: &mut Recorrido,
    mapa: &str,
) {
    let total = cobros.iter().filter(|c| !c.3).count();
    if total == 0 {
        return;
    }
    rama(
        html,
        "cobros",
        "bi-cash-coin",
        "Cobros registrados y reembolsos",
        total,
        "ul",
    );
    for cobro @ (id, fecha, monto, _, _, alta, destino_cobro, ..) in cobros.iter().filter(|c| !c.3)
    {
        let destino = format!("{mapa}-cobro-{id}");
        let nombre = referencia_cobro(cobro);
        let (evento,comprobante)=match cobro.9.as_str(){
            "egreso"|"reembolso_pos"=>("Reembolso entregado","Comprobante de reembolso"),
            "contracargo_pos"=>("Contracargo confirmado","Comprobante de contracargo"),
            _=>("Pago recibido","Comprobante de pago"),
        };
        recorrido.evento(
            (fecha, alta),
            &destino,
            evento,
            "bi-credit-card",
            &nombre,
        );
        recorrido.relaciones.push(Ficha {
            destino: destino.clone(),
            etiqueta: comprobante,
            icono: "bi-credit-card",
            referencia: nombre.clone(),
        });
        write!(html, r#"<li class="trazabilidad-diagrama__nodo trazabilidad-diagrama__nodo--inventario" id="{destino}">
            <i class="bi bi-credit-card trazabilidad-diagrama__icono" aria-hidden="true"></i>
            <div class="trazabilidad-diagrama__datos"><strong>USD {}</strong><span>{} · {}</span><span>{} · {}</span>{}</div></li>"#,
            importe(*monto), fecha_local(fecha), e(&nombre), e(destino_cobro.as_deref().unwrap_or("—")), estado_cobro(cobro),
            enlaces_cobro(cobro, cuenta)).unwrap();
    }
    html.push_str("</ul></section>");
}

fn renderizar_recorrido(html: &mut String, mut recorrido: Recorrido) {
    if !recorrido.relaciones.is_empty() {
        html.push_str(r#"<section class="trazabilidad-diagrama__recorrido trazabilidad-diagrama__relaciones" aria-label="Documentos relacionados">
            <h3><i class="bi bi-folder2-open me-1" aria-hidden="true"></i>Documentos relacionados</h3>
            <ul class="trazabilidad-diagrama__fichas" role="list">"#);
        for Ficha {
            destino,
            etiqueta,
            icono,
            referencia,
        } in recorrido.relaciones
        {
            write!(html, r##"<li><a href="#{destino}" data-traza-enlace><i class="bi {icono}" aria-hidden="true"></i>
                <span>{etiqueta}<strong>{}</strong></span></a></li>"##, e(&referencia)).unwrap();
        }
        html.push_str("</ul></section>");
    }
    html.push_str(r#"<section class="trazabilidad-diagrama__recorrido trazabilidad-diagrama__flujo" aria-label="Flujo de trazabilidad">
        <h3><i class="bi bi-clock-history me-1" aria-hidden="true"></i>Flujo de trazabilidad <span>(Recorrido)</span></h3>
        <ol class="trazabilidad-diagrama__eventos" role="list">"#);
    recorrido
        .eventos
        .sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    for (
        i,
        (
            fecha,
            _,
            Ficha {
                destino,
                etiqueta,
                icono,
                referencia,
            },
        ),
    ) in recorrido.eventos.into_iter().enumerate()
    {
        let paso = i + 1;
        write!(html, r##"<li><a href="#{destino}" data-traza-enlace data-traza-paso="{paso}"><i class="bi {icono}" aria-hidden="true"></i>
            <span><strong>{paso}. {etiqueta}</strong><span>{}</span><time datetime="{}">{}</time></span></a></li>"##,
            e(&referencia), e(&fecha), fecha_local(&fecha)).unwrap();
    }
    html.push_str("</ol></section>");
}

fn rama(html: &mut String, clase: &str, icono: &str, titulo: &str, cantidad: usize, lista: &str) {
    let rol = if lista == "ul" { r#" role="list""# } else { "" };
    write!(
        html,
        r#"<section class="trazabilidad-diagrama__rama trazabilidad-diagrama__{clase}">
        <h3><i class="bi {icono}" aria-hidden="true"></i> {titulo} <span>{cantidad}</span></h3>
        <{lista} class="trazabilidad-diagrama__lista"{rol}>"#
    )
    .unwrap();
}

fn estado(anulado: bool, texto: &str) -> String {
    let (clase, texto) = if anulado {
        ("anulado", texto)
    } else {
        ("vigente", "Vigente")
    };
    format!(
        r#"<span class="trazabilidad-diagrama__estado trazabilidad-diagrama__estado--{clase}">{texto}</span>"#
    )
}

fn fecha_local(fecha: &str) -> String {
    match (fecha.get(..4), fecha.get(5..7), fecha.get(8..10)) {
        (Some(ano), Some(mes), Some(dia)) => e(&format!("{dia}/{mes}/{ano}")),
        _ => e(fecha),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn recorrido_ordenado_con_enlaces_y_referencias_escapadas() {
        let mut recorrido = Recorrido::default();
        recorrido.evento(
            ("2026-12-02", "2026-12-02 14:00:00"),
            "nota",
            "Nota de crédito",
            "bi-file-earmark-minus",
            "<NC>",
        );
        recorrido.evento(
            ("2026-12-01", "2026-12-01 16:00:00"),
            "factura",
            "Emisión",
            "bi-receipt-cutoff",
            "FAC-001",
        );
        recorrido.evento(
            ("2026-12-02", "2026-12-02 12:00:00"),
            "cobro",
            "Pago recibido",
            "bi-credit-card",
            "COB-001",
        );
        let mut html = String::new();
        renderizar_recorrido(&mut html, recorrido);
        assert!(html.contains(r##"href="#factura" data-traza-enlace data-traza-paso="1""##));
        assert!(html.contains(r##"href="#cobro" data-traza-enlace data-traza-paso="2""##));
        assert!(html.contains(r##"href="#nota" data-traza-enlace data-traza-paso="3""##));
        assert!(html.contains(r#"<time datetime="2026-12-02">02/12/2026</time>"#));
        assert!(html.contains("&lt;NC&gt;"));
        assert!(!html.contains("<NC>"));
    }
}
