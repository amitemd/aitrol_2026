use super::*;
use serde_json::json;

fn muestra() -> (Admision, Ingreso) {
    let a = Admision {
        empresa: "CENTRO DE DEMOSTRACIÓN · DATOS FICTICIOS".into(),
        institucion: "INSTITUCIÓN DE PRUEBA".into(),
        nombres: ["PRUEBA".into(), "EJEMPLO".into(), "PACIENTE".into(), "".into()],
        identificacion: "DEMO-008".into(),
        fecha: "2026-12-17 08:10".into(),
        estancia: 42,
        nacimiento: "1995-07-15".into(),
        sexo: "F".into(),
        admisionista: "RECEPCIÓN DE PRUEBA".into(),
        motivo: "MOTIVO REGISTRADO EN EMERGENCIA".into(),
        ..Default::default()
    };
    let ingreso = Ingreso {
        movimiento: 1,
        fecha: a.fecha.clone(),
        inicio: "2026-12-17 08:14".into(),
        triaje: Some(Evento {
            datos: json!({"campos":{"pa":"115/70","fc":"72","fr":"16","spo2":"98","temp":"36.7"},
        "glasgow":{"ocular":4,"motora":6,"verbal":5,"total":15}}),
            fecha: "2026-12-17 08:11".into(),
            autor: "TRIAJE DE PRUEBA".into(),
            ..Default::default()
        }),
        valoracion: Some(Evento {
            datos: json!({"campos":{"llegada":"AMBULANCIA","contacto":"CONTACTO DE PRUEBA","condicion":"ESTABLE","peso":"67,5","talla":"1,65","evento_lugar":"LUGAR DE PRUEBA","accidente":"CAÍDA","notificacion":"NO","problema":"DESCRIPCIÓN DE PRUEBA","examen_fisico":"ESTADO PIEL - FANERAS: HALLAZGO UNO\nESTADO AXILAS - MAMAS: HALLAZGO DOS","plan":"INDICACIONES DE PRUEBA"},
        "antecedentes":{"familiares":"ANTECEDENTE DE PRUEBA"},"alergias":["ALERGIA DE PRUEBA"],"examen_areas":["1R","9R"],
        "diagnosticos":[{"tipo":"presuntivo","descripcion":"DIAGNÓSTICO DE PRUEBA","codigo":"R51"}]}),
            nombre: "PROFESIONAL".into(),
            apellido: "DEMO UNO".into(),
            documento: "ID-DEMO".into(),
            fecha: "2026-12-17 08:20".into(),
            ..Default::default()
        }),
        tratamiento: vec![
            ["MEDICAMENTO A", "ORAL", "DEMO", "PAUTA A", ""].map(String::from),
            ["MEDICAMENTO B", "ORAL", "DEMO", "PAUTA B", ""].map(String::from),
        ],
        examenes: vec![8],
        complementarios: vec!["RX TÓRAX".into()],
        destino: "hospitalizacion".into(),
        observaciones: vec!["Traslado a Hospitalización".into()],
        ..Default::default()
    };
    (a, ingreso)
}

#[test]
fn dos_hojas_por_ingreso_con_marcas_y_prescripciones() {
    let (a, i) = muestra();
    let bytes = impresion::generar(&a, &[i]);
    if let Some(path) = std::env::var_os("AITROL_008_MUESTRA") {
        std::fs::write(path, &bytes).unwrap();
    }
    let pdf = String::from_utf8_lossy(&bytes);
    assert_eq!(pdf.matches("/Type /Page ").count(), 2);
    assert_eq!(pdf.matches("SNS-MSP / HCU-form.008 / 2021").count(), 2);
    let (primera, segunda) = pdf.split_once("G. CONSTANTES").unwrap();
    for dato in
        ["ANTECEDENTE DE PRUEBA", "ALERGIA DE PRUEBA", "F. ENFERMEDAD", "0.61 0.93 0.78", "0.36 0.75 0.87"]
    {
        assert!(primera.contains(dato), "{dato}");
    }
    for dato in [
        "115/70",
        "(15) Tj",
        "HALLAZGO UNO",
        "HALLAZGO DOS",
        "R51",
        "MEDICAMENTO A",
        "PAUTA B",
        "P. DATOS",
        "ID-DEMO",
    ] {
        assert!(segunda.contains(dato), "{dato}");
    }
    let h = segunda.split_once("H. EXAMEN").unwrap().1.split_once("I. EXAMEN").unwrap().0;
    assert_eq!(h.matches("(X) Tj").count(), 2);
    for (codigo, _) in examen_fisico::GRUPOS.into_iter().flat_map(|g| g.1) {
        assert_eq!(h.matches(&format!("({codigo}) Tj")).count(), 1);
    }
}

#[test]
fn texto_largo_con_anexos_y_reingreso_sin_mezclar_datos() {
    let (mut a, mut i) = muestra();
    let largo = "DESCRIPCION DE PRUEBA\n".repeat(30) + "FIN TEXTO";
    a.motivo = largo.clone();
    assert_eq!(casilla_k("imagenes", "Rx tórax"), Some(8));
    assert_eq!(casilla_k("laboratorio", "Biometría hemática"), Some(1));
    assert_eq!(casilla_k("imagenes", "Control de tórax"), None);
    let v = i.valoracion.as_mut().unwrap();
    v.datos = json!({"antecedentes":{"otros":largo},"campos":{"evento_nota":largo,"problema":largo,"examen_fisico":largo,"trauma":largo,"embarazo":largo,"plan":largo},
    "diagnosticos":vec![json!({"tipo":"definitivo","descripcion":"DEMO","codigo":"R51"});5]});
    i.triaje.as_mut().unwrap().datos["nota"] = json!(largo);
    i.tratamiento.extend(vec![["OTRO", "", "", "", ""].map(String::from); 4]);
    i.complementarios.push(largo.clone());
    i.observaciones.push(largo);
    let datos = impresion::generar(&a, &[i, Ingreso { fecha: "2026-12-18 10:00".into(), ..Default::default() }]);
    let pdf = String::from_utf8_lossy(&datos);
    assert!(pdf.matches("/Type /Page ").count() > 4);
    assert_eq!(pdf.matches("FIN TEXTO").count(), 11);
    let reingreso = pdf.split_once("2026-12-17 08:10").unwrap().0;
    assert!(!reingreso.contains("MEDICAMENTO A"));
    assert!(pdf.contains("6. OTRO"));
    assert!(!pdf.split_once("H. EXAMEN").unwrap().1.split_once("I. EXAMEN").unwrap().0.contains("(X) Tj"));
}
