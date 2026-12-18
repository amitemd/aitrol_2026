use super::super::{msp, orden_pdf};
use super::*;
use serde_json::json;

fn paciente() -> Paciente {
    Paciente {
        empresa: "ESTABLECIMIENTO DE PRUEBA".into(),
        identificacion: "HC-DEMO-01".into(),
        nombres: "DEMO SOFÍA".into(),
        apellidos: "PACIENTE FICTICIO".into(),
        partes: [
            "PACIENTE".into(),
            "FICTICIO".into(),
            "DEMO".into(),
            "SOFÍA".into(),
        ],
        sexo: "F".into(),
        edad: "26 A".into(),
        estancia: Some(41),
        nacimiento: "2000-02-20".into(),
        ingreso: "2026-12-10 08:12".into(),
        admisionista: "ADMISIÓN DE PRUEBA".into(),
        ..Default::default()
    }
}

fn orden() -> Orden {
    Orden {
        area: "laboratorio".into(),
        fecha: "2026-12-10 08:30".into(),
        autor: "PROFESIONAL DE PRUEBA".into(),
        prioridad: "normal".into(),
        estado: "completada".into(),
        datos: json!({"titulo":"Control de prueba","detalle":"Información de la solicitud",
        "items":[{"nombre":"HEMOGRAMA"},{"nombre":"GLUCOSA"}],"campos":{"muestra":"Muestra de prueba"}}),
        informe: Some((
            "2026-12-10 09:30".into(),
            "RESPONSABLE DE PRUEBA".into(),
            "Informe de demostración".into(),
            json!({"prueba":"PRUEBA UNO","resultado":"RESULTADO FICTICIO","unidad":"unidad","intervalo":"Referencia de ejemplo"}),
        )),
    }
}

fn ejemplo(k: &str) -> Contenido {
    let mut c = Contenido::default();
    match k {
        "010A" | "010B" => c.orden(orden()),
        "003" => {
            let mut o = orden();
            o.area = "hospitalizacion".into();
            o.datos = json!({"titulo":"Motivo de prueba","campos":{"diagnostico":"Ejemplo de diagnóstico"}});
            c.orden(o);
        }
        "005" => {
            c.registro("Evolución", "2026-12-10 08:30");
            c.fila("", "Nota de ejemplo para revisar el diseño de la hoja.");
            c.prescripciones();
            c.registro("Prescripción", "2026-12-10 08:30");
            c.fila("Indicación", "Registro de demostración.");
        }
        "006" => {
            c.seccion("B. Resumen del cuadro clínico");
            c.fila("", "Resumen de demostración. Datos sintéticos.");
            c.seccion("F. Indicaciones de alta");
            c.fila("Registro clínico", "Ejemplo de indicación registrada.");
        }
        "020" => {
            c.seccion("Mediciones de triaje");
            c.fila("Presión arterial (mmHg)", "115/70");
            c.fila("Temperatura (°C)", "36.5");
            c.fila("Hora de toma", "08:30");
            c.balance = Some(("2026-12-10".into(), 400, 350));
        }
        "022" => {
            c.registro("MEDICAMENTO FICTICIO", "2026-12-10 08:30");
            c.fila("Profesional y fecha", "RESPONSABLE · 2026-12-10 08:30");
            c.seccion("Administración registrada");
            c.fila("Vía", "Vía registrada");
            c.fila("Fecha y hora de administración", "2026-12-10T08:25");
        }
        _ => {}
    }
    c
}

#[test]
fn modelos_de_episodio_conservan_identidad_y_paginas() {
    let p = paciente();
    let mut codigos = std::collections::HashSet::new();
    for f in msp::catalogo() {
        let modelo = msp::modelo_pdf(f.renglon).unwrap();
        let k = modelo.codigo;
        if k == "008" || !codigos.insert(k) {
            continue;
        }
        let pdf = if k == "053" {
            orden_pdf::referencias(&p, &[])
        } else {
            del_episodio(f, &p, &ejemplo(k))
        }
        .unwrap_or_else(|| panic!("No se generó {k}"));
        let datos = String::from_utf8_lossy(&pdf);
        assert!(
            datos.starts_with("%PDF-")
                && datos.contains("HC-DEMO-01")
                && datos.trim_end().ends_with("%%EOF"),
            "{k}"
        );
        if let Some(destino) = std::env::var_os("AITROL_MSP_MUESTRAS") {
            std::fs::write(std::path::Path::new(&destino).join(format!("{k}.pdf")), pdf).unwrap();
        }
    }
    assert_eq!(codigos.len(), 72);
}

#[test]
fn informes_y_pedidos_separados_sin_recortar_ni_mezclar_solicitudes() {
    let mut datos = ejemplo("010A");
    let mut otra = orden();
    otra.datos = json!({"titulo":"OTRO EXAMEN","detalle":format!("{}\nFIN DEL REGISTRO","Detalle extenso. ".repeat(600))});
    datos.orden(otra);
    let generar = |n| {
        let ficha = msp::catalogo().find(|f| f.renglon == n).unwrap();
        String::from_utf8_lossy(&del_episodio(ficha, &paciente(), &datos).unwrap()).to_string()
    };
    let pedido = generar(8);
    let informe = generar(9);
    assert!(
        pedido.contains("HEMOGRAMA")
            && pedido.contains("GLUCOSA")
            && pedido.contains("OTRO EXAMEN")
    );
    assert!(pedido.contains("COMPLETADA"));
    assert!(!pedido.contains("RESULTADO FICTICIO") && pedido.contains("FIN DEL REGISTRO"));
    assert!(informe.contains("RESULTADO FICTICIO") && informe.contains("RESPONSABLE DE PRUEBA"));
    assert!(!informe.contains("HEMOGRAMA") && !informe.contains("FIN DEL REGISTRO"));
    assert!(pedido.matches("/Type /Page ").count() >= 3);
}
