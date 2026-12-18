use super::*;
use crate::persistencia::Conexion;

pub(crate) fn catalogos_web(
    db: &mut Conexion,
    pedir: &impl Fn(&str, &str, &str, &str, u16) -> String,
    usuario: u64,
    otra_sucursal: u64,
    sesion: &str,
    ajena: &str,
) {
    let empresa = db.exec_first::<u64,_>("SELECT id_empresa FROM users WHERE id = ?",(usuario,)).unwrap().unwrap();
    let actual = db.exec_first::<u64,_>("SELECT id FROM erp_sucursales WHERE id_empresa = ? AND codigo = 'PRINCIPAL'",(empresa,)).unwrap().unwrap();
    let cambiar = |id| {
        pedir("POST", "/configuraciones/contexto-operativo", sesion, &format!("id_sucursal={id}"), 302);
    };
    for ruta in ["/inventarios/bodegas","/inventarios/categorias","/inventarios/marcas","/inventarios/unidades","/inventarios/plantillas-contables"] {
        assert!(pedir("GET",ruta,sesion,"",200).contains("Modificado por"));
        assert!(pedir("GET",&format!("{ruta}/crear"),sesion,"",200).contains("inv-codigo"));
    }
    let catalogo = |db: &mut Conexion, tabla, codigo| {
        db.exec_first::<u64,_>(format!("SELECT id FROM {tabla} WHERE id_empresa = ? AND codigo = ?"),(empresa,codigo)).unwrap().unwrap()
    };
    let marca = "/inventarios/marcas";
    pedir("POST",marca,sesion,"codigo=marca-rust&nombre=Marca+Prueba",303);
    let id_marca = catalogo(db,"inv_marcas","MARCA-RUST");
    let ficha_marca = format!("{marca}/{id_marca}");
    pedir("GET",&ficha_marca,ajena,"",404);
    pedir("PUT",&ficha_marca,sesion,"codigo=MARCA-RUST&nombre=Marca+Editada&activo=1",303);
    assert!(pedir("GET",&ficha_marca,sesion,"",200).contains("Marca Editada"));
    pedir("PATCH",&format!("{ficha_marca}/estado"),sesion,"activo=0",303);
    assert!(!pedir("GET",&format!("{marca}?activo=1"),sesion,"",200).contains("Marca Editada"));

    let bodegas = "/inventarios/bodegas";
    pedir("POST",bodegas,sesion,"codigo=BOD-1&nombre=Bodega+Uno",303);
    let primera = catalogo(db,"inv_bodegas","BOD-1");
    let ficha = format!("{bodegas}/{primera}");
    pedir("PATCH",&format!("{ficha}/estado"),sesion,"activo=0",422);
    cambiar(otra_sucursal);
    pedir("GET",&ficha,sesion,"",404);
    pedir("POST",bodegas,sesion,"codigo=BOD-2&nombre=Bodega+Dos&es_principal=1",303);
    let nueva = catalogo(db,"inv_bodegas","BOD-2");
    assert_eq!(db.exec_first::<u64,_>("SELECT id FROM inv_bodegas WHERE id_empresa = ? AND es_principal = TRUE",(empresa,)).unwrap(),Some(nueva));
    cambiar(actual);
    pedir("PATCH",&format!("{ficha}/estado"),sesion,"activo=0",303);
    assert!(pedir("GET",&format!("{bodegas}/opciones/bodegas?activo=0"),sesion,"",200).contains("BOD-1"));

    let categorias = "/inventarios/categorias";
    pedir("POST",categorias,sesion,"codigo=CAT-RUST&nombre=Insumos+Prueba",303);
    let categoria = catalogo(db,"inv_categorias","CAT-RUST");
    pedir("POST",categorias,sesion,"codigo=CAT-DUP&nombre=insumos++prueba",422);
    let cuenta = crate::modulos::empresas::insertar_id(db,"INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase,auxiliar,activo)
        VALUES (?,'INV-RUST','Inventario prueba','activo',TRUE,TRUE)",(empresa,)).unwrap();
    let plantillas = "/inventarios/plantillas-contables";
    pedir("POST",plantillas,sesion,&format!("codigo=PL-RUST&nombre=Plantilla+Prueba&cuentas%5Bventas%5D={cuenta}"),422);
    pedir("POST",plantillas,sesion,&format!("codigo=PL-RUST&nombre=Plantilla+Prueba&cuentas%5Binventario%5D={cuenta}&id_categorias%5B%5D={categoria}"),303);
    let plantilla = catalogo(db,"inv_plantillas_contables","PL-RUST");
    assert_eq!(db.exec_first::<u64,_>("SELECT id_plantilla_contable FROM inv_categorias WHERE id = ?",(categoria,)).unwrap(),Some(plantilla));
    assert!(pedir("GET",&format!("{plantillas}/{plantilla}"),sesion,"",200).contains("Insumos Prueba"));
}

pub(crate) fn transferencias_web(
    db: &mut Conexion,
    pedir: &impl Fn(&str, &str, &str, &str, u16) -> String,
    empresa: u64,
    sesion: &str,
    ajena: &str,
) {
    let (hoy, _) = crate::modulos::panel::infraestructura::fecha(db).unwrap();
    let ids_sucursal: Vec<u64> = db
        .exec(
            "SELECT id FROM erp_sucursales WHERE id_empresa=? ORDER BY id",
            (empresa,),
        )
        .unwrap();
    let matriz = ids_sucursal[0];
    let nueva = |db: &mut Conexion, codigo: &str| {
        db.exec_first::<u64,_>("INSERT INTO erp_sucursales (id_empresa,codigo,nombre,establecimiento_sri,punto_emision_sri)
            VALUES (?,?,?,'091',?) RETURNING id", (empresa,codigo,codigo,if codigo == "Destino traslado" {"001"} else {"002"}))
            .unwrap().unwrap()
    };
    let sucursal_destino = nueva(db, "Destino traslado");
    let tercera = nueva(db, "Tercera sucursal");
    db.exec_drop(
        "UPDATE erp_empresas SET direccion='Matriz & Norte' WHERE id=?",
        (empresa,),
    )
    .unwrap();
    db.exec_drop("UPDATE erp_sucursales SET establecimiento_sri='091',punto_emision_sri='003' WHERE id_empresa=? AND id=?",
        (empresa,matriz)).unwrap();
    let sucursal = |id| {
        pedir(
            "POST",
            "/configuraciones/contexto-operativo",
            sesion,
            &format!("id_sucursal={id}"),
            302,
        );
    };
    pedir("GET", TRANSFERENCIAS, sesion, "", 302);
    sucursal(matriz);
    let bodega = |db: &mut Conexion, id: u64, codigo: &str| {
        db.exec_first::<u64, _>(
            "INSERT INTO inv_bodegas (id_empresa,id_sucursal,codigo,nombre)
            VALUES (?,?,?,?) RETURNING id",
            (empresa, id, codigo, codigo),
        )
        .unwrap()
        .unwrap()
    };
    let origen = bodega(db, matriz, "ORIGEN PRUEBA");
    let destino = bodega(db, sucursal_destino, "DESTINO PRUEBA");
    let producto = db
        .exec_first::<u64, _>(
            "INSERT INTO inv_productos (id_empresa,codigo,nombre,unidad)
        VALUES (?,'TRAS-01','Producto para traslado','UNIDAD') RETURNING id",
            (empresa,),
        )
        .unwrap()
        .unwrap();
    db.exec_drop(
        "INSERT INTO inv_existencias (id_empresa,id_producto,id_bodega,cantidad,costo_promedio)
        VALUES (?,?,?,10000,22225),(?,?,?,2000,30000)",
        (empresa, producto, origen, empresa, producto, destino),
    )
    .unwrap();
    let cuenta = |db: &mut Conexion, codigo| {
        db.exec_first::<u64,_>(
        "INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase) VALUES (?,?,?,'activo') RETURNING id",
        (empresa,codigo,codigo)).unwrap().unwrap()
    };
    let cuenta_origen = cuenta(db, "INV-TEST-01");
    let cuenta_destino = cuenta(db, "INV-TEST-02");
    let saldos = |db: &mut Conexion| {
        db.exec::<(u64,u64),_>(
        "SELECT cantidad,costo_promedio FROM inv_existencias WHERE id_empresa=? AND id_producto=? ORDER BY id_bodega",
        (empresa,producto)).unwrap()
    };
    let consulta = &format!("{MOVIMIENTOS}/opciones/bodegas");
    assert!(
        pedir("GET", &format!("{MOVIMIENTOS}/crear"), sesion, "", 200)
            .contains("Nueva transferencia")
    );
    assert!(!pedir("GET", consulta, sesion, "", 200).contains("DESTINO PRUEBA"));
    assert!(
        pedir(
            "GET",
            &format!("{consulta}?toda_empresa=1"),
            sesion,
            "",
            200
        )
        .contains("DESTINO PRUEBA")
    );
    assert!(
        pedir(
            "GET",
            &format!("{MOVIMIENTOS}/opciones/productos?q=TRAS"),
            sesion,
            "",
            200
        )
        .contains("TRAS-01")
    );
    let clave = "250adc01-05aa-409e-8647-bdf2a8375351";
    let datos = json!({"tipo":"transferencia","id_producto":producto,"id_bodega":origen,"id_bodega_destino":destino,
        "cantidad":3.125,"motivo":"Salida / envío","referencia":"Matriz","clave_operacion":clave,
        "cuenta_origen":cuenta_origen,"cuenta_destino":cuenta_destino});
    let contar = |db: &mut Conexion| {
        db.exec_first::<u64, _>(
            "SELECT COUNT(*) FROM inv_operaciones WHERE id_empresa=? AND id_producto=?",
            (empresa, producto),
        )
        .unwrap()
        .unwrap()
    };
    db.exec_drop(
        "UPDATE co_integraciones SET activa=FALSE WHERE id_empresa=?",
        (empresa,),
    )
    .unwrap();
    pedir("POST", MOVIMIENTOS, sesion, &datos.to_string(), 422);
    assert_eq!(contar(db), 0);
    assert_eq!(saldos(db), [(10000, 22225), (2000, 30000)]);
    db.exec_drop("INSERT INTO co_integraciones (id_empresa,activa,fecha_inicio,reglas,tesoreria)
        VALUES (?,TRUE,CAST(? AS DATE),'{}','{}') ON CONFLICT (id_empresa) DO UPDATE SET activa=TRUE,fecha_inicio=excluded.fecha_inicio",
        (empresa,&hoy)).unwrap();
    pedir("POST", MOVIMIENTOS, sesion, &datos.to_string(), 201);
    pedir("POST", MOVIMIENTOS, sesion, &datos.to_string(), 200);
    let mut cambiado = datos.clone();
    cambiado["cantidad"] = json!("3.126");
    pedir("POST", MOVIMIENTOS, sesion, &cambiado.to_string(), 409);
    assert_eq!(contar(db), 1);
    assert_eq!(saldos(db), [(6875, 22225), (5125, 25259)]);
    let traslado = db
        .exec_first::<u64, _>(
            "SELECT id FROM inv_operaciones WHERE id_empresa=? AND id_producto=?",
            (empresa, producto),
        )
        .unwrap()
        .unwrap();
    let detalle = &format!("{MOVIMIENTOS}/{traslado}");
    let recepcion = &format!("{detalle}/recepcion");
    let reversion = &format!("{detalle}/reversion");
    let tarjetas = pedir(
        "GET",
        &format!("{TRANSFERENCIAS}?q=tras-01"),
        sesion,
        "",
        200,
    );
    assert!(tarjetas.contains("Producto para traslado"));
    assert!(pedir("GET", MOVIMIENTOS, sesion, "", 200).contains("Producto para traslado"));
    assert!(pedir("GET", detalle, sesion, "", 200).contains("Asiento N.º"));
    let lineas = db
        .exec::<(i64, u64, u64), _>(
            "SELECT variacion,saldo_anterior,saldo FROM inv_kardex
        WHERE id_empresa=? AND id_operacion=? ORDER BY id",
            (empresa, traslado),
        )
        .unwrap();
    assert_eq!(lineas, [(-3125, 10000, 6875), (3125, 2000, 5125)]);
    let conforme = r#"{"estado_recepcion":"conforme"}"#;
    pedir("POST", recepcion, sesion, conforme, 403);
    pedir("GET", detalle, ajena, "", 404);
    sucursal(tercera);
    pedir("GET", detalle, sesion, "", 404);
    sucursal(sucursal_destino);
    pedir(
        "POST",
        recepcion,
        sesion,
        r#"{"estado_recepcion":"con_novedades"}"#,
        422,
    );
    pedir(
        "POST",
        recepcion,
        sesion,
        r#"{"estado_recepcion":"con_novedades","observacion_recepcion":"Caja revisada"}"#,
        200,
    );
    pedir("POST", recepcion, sesion, conforme, 409);
    assert!(pedir("GET", detalle, sesion, "", 200).contains("Caja revisada"));
    assert_eq!(saldos(db), [(6875, 22225), (5125, 25259)]);
    let guia_traslado = format!("{detalle}/guia-remision");
    assert!(pedir("GET", &guia_traslado, sesion, "", 200).contains("Generar XML"));
    let datos_guia = json!({"direccion_origen":"Salida & Norte","direccion_destino":"Llegada",
        "transportista":"Transportista prueba","identificacion_transportista":"TEST123","tipo_transportista":"06",
        "placa":"abc-1234","fecha_inicio":hoy,"fecha_fin":hoy,"ruta":"Ruta de prueba","obligado_contabilidad":"SI"});
    let mut invalida = datos_guia.clone();
    invalida["tipo_transportista"] = json!("04");
    pedir("POST", &guia_traslado, sesion, &invalida.to_string(), 422);
    pedir("POST", &guia_traslado, ajena, &datos_guia.to_string(), 404);
    db.exec_drop("INSERT INTO inv_guias_remision (id_empresa,id_operacion,direccion_origen,direccion_destino,transportista,
        identificacion_transportista,placa,fecha_inicio,fecha_fin,ruta) VALUES (?,?,'Origen','Destino','Prueba','TEST','TEST',
        CAST(? AS DATE),CAST(? AS DATE),'Ruta de prueba')", (empresa,traslado,&hoy,&hoy)).unwrap();
    assert!(
        pedir("GET", &format!("{guia_traslado}?editar=1"), sesion, "", 200).contains("Generar XML")
    );
    let impresion = pedir(
        "GET",
        &format!("{guia_traslado}?imprimir=1"),
        sesion,
        "",
        200,
    );
    assert!(impresion.contains("imprimir-guia") && impresion.contains("Producto para traslado"));
    assert!(!impresion.contains("app-sidebar"));
    pedir(
        "GET",
        &format!("{guia_traslado}/archivo/pdf"),
        sesion,
        "",
        404,
    );
    db.exec_drop("UPDATE erp_empresas SET ambiente_sri=2 WHERE id=?", (empresa,)).unwrap();
    pedir("POST", &guia_traslado, sesion, &datos_guia.to_string(), 200);
    db.exec_drop("UPDATE erp_empresas SET ambiente_sri=NULL WHERE id=?", (empresa,)).unwrap();
    let estado_guia = format!("{guia_traslado}/estado");
    let estado = pedir("GET", &estado_guia, sesion, "", 200);
    assert!(
        estado.contains("Estado de la guía de remisión") && estado.contains("Pendiente de firma")
    );
    assert!(
        estado.contains("XML preparado y guardado") && estado.contains("Profesional de prueba")
    );
    pedir("GET", &estado_guia, ajena, "", 404);
    let archivo_generado = format!("{guia_traslado}/archivo/xml");
    let xml = pedir("GET", &archivo_generado, sesion, "", 200);
    assert!(xml.contains("guia-091-003-000000001-xml.xml"));
    assert!(xml.contains("<ambiente>2</ambiente>"));
    assert!(xml.contains("<codDoc>06</codDoc>") && xml.contains("<cantidad>3.125</cantidad>"));
    assert!(
        xml.contains("<dirMatriz>Matriz &amp; Norte</dirMatriz>")
            && xml.contains("<placa>ABC-1234</placa>")
    );
    let clave_acceso = xml
        .split_once("<claveAcceso>")
        .unwrap()
        .1
        .split_once("</claveAcceso>")
        .unwrap()
        .0;
    assert_eq!(clave_acceso.len(), 49);
    assert_eq!(&clave_acceso[23..24], "2");
    assert_eq!(
        aitrol::fiscal::verificador(&clave_acceso[..48]),
        clave_acceso.bytes().last().map(|b| b - b'0')
    );
    let pdf = pedir(
        "GET",
        &format!("{guia_traslado}/archivo/pdf"),
        sesion,
        "",
        200,
    );
    assert!(pdf.contains("application/pdf") && pdf.contains("%PDF-1.4"));
    assert!(pdf.contains("inline; filename=\"guia-091-003-000000001-pdf.pdf\""));
    assert!(pdf.contains("VISTA PREVIA") && pdf.contains("ABC-1234"));
    pedir(
        "GET",
        &format!("{guia_traslado}/archivo/pdf"),
        ajena,
        "",
        404,
    );
    let mut reintento = datos_guia.clone();
    reintento["placa"] = json!("xyz-5555");
    pedir("POST", &guia_traslado, sesion, &reintento.to_string(), 200);
    assert_eq!(
        pedir("GET", &estado_guia, sesion, "", 200)
            .matches("XML preparado y guardado")
            .count(),
        1
    );
    let archivos: (bool, bool) = db
        .exec_first(
            "SELECT xml_firmado IS NULL,xml_autorizado IS NULL FROM inv_guias_remision
        WHERE id_empresa=? AND id_operacion=?",
            (empresa, traslado),
        )
        .unwrap()
        .unwrap();
    assert_eq!(archivos, (true, true));
    assert!(pedir("GET", &archivo_generado, sesion, "", 200).contains("<placa>ABC-1234</placa>"));
    let parcial = r#"{"alcance":"parcial","cantidad":"1.025","motivo":"Retorno parcial","clave_operacion":"250adc01-05aa-409e-8647-bdf2a8375352"}"#;
    pedir("POST", reversion, sesion, parcial, 200);
    pedir("POST", reversion, sesion, parcial, 200);
    assert_eq!(contar(db), 2);
    assert_eq!(saldos(db), [(7900, 22225), (4100, 26018)]);
    let restante = r#"{"alcance":"total","motivo":"Retorno del saldo","clave_operacion":"250adc01-05aa-409e-8647-bdf2a8375353"}"#;
    pedir("POST", reversion, sesion, restante, 200);
    assert_eq!(saldos(db), [(10000, 22225), (2000, 30001)]);
    assert_eq!(db.exec::<u64,_>("SELECT total FROM co_asientos WHERE id_empresa=? AND origen='inventario.movimiento' ORDER BY id",
        (empresa,)).unwrap(), [695,228,467]);
    assert_eq!(
        db.exec_first::<String, _>(
            "SELECT estado_sri FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=?",
            (empresa, traslado)
        )
        .unwrap()
        .as_deref(),
        Some("ANULADA_INTERNA")
    );
    assert!(pedir("GET", detalle, sesion, "", 200).contains("Retorno del saldo"));
    let estado = pedir("GET", &estado_guia, sesion, "", 200);
    assert!(
        estado.contains("Anulada antes de emitir")
            && estado.contains("Guía anulada por reversión total")
    );
    pedir("POST", &guia_traslado, sesion, &datos_guia.to_string(), 422);

    sucursal(matriz);
    let mut segundo = datos;
    segundo["clave_operacion"] = json!("250adc01-05aa-409e-8647-bdf2a8375354");
    pedir("POST", MOVIMIENTOS, sesion, &segundo.to_string(), 201);
    let nuevo = db.exec_first::<u64,_>("SELECT MAX(id) FROM inv_operaciones WHERE id_empresa=? AND id_traslado_original IS NULL",
        (empresa,)).unwrap().unwrap();
    let guia = format!("{MOVIMIENTOS}/{nuevo}/guia-remision");
    pedir("POST", &guia, sesion, &datos_guia.to_string(), 200);
    let (clave, xml): (String,String) = db.exec_first(
        "SELECT clave_acceso,xml_generado FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=?",
        (empresa,nuevo)).unwrap().unwrap();
    let autorizado = format!(
        "<autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>{clave}</numeroAutorizacion>+        <fechaAutorizacion>{hoy}T10:05:00-05:00</fechaAutorizacion><comprobante><![CDATA[{xml}]]></comprobante></autorizacion>"
    );
    db.exec_drop("UPDATE inv_guias_remision SET estado_sri='AUTORIZADO',xml_firmado='<firmado/>',xml_autorizado=?
        WHERE id_empresa=? AND id_operacion=?", (&autorizado,empresa,nuevo)).unwrap();
    assert!(pedir("GET", &guia, sesion, "", 200).contains("Transportista prueba"));
    let archivo = format!("{guia}/archivo/autorizado");
    assert!(
        pedir("GET", &archivo, sesion, "", 200).contains("guia-091-003-000000002-autorizado.xml")
    );
    assert!(
        pedir("GET", &format!("{archivo}?vista=1"), sesion, "", 200)
            .contains("text/plain; charset=UTF-8")
    );
    pedir("GET", &archivo, ajena, "", 404);
    let pdf = pedir(
        "GET",
        &format!("{guia}/archivo/pdf?descargar=1"),
        sesion,
        "",
        200,
    );
    assert!(pdf.contains("attachment; filename=\"guia-091-003-000000002-pdf.pdf\""));
    assert!(pdf.contains("AUTORIZADA POR EL SRI") && pdf.contains(&clave));
    db.exec_drop(
        "UPDATE inv_guias_remision SET xml_autorizado=? WHERE id_empresa=? AND id_operacion=?",
        (autorizado.replace(&clave, clave_acceso), empresa, nuevo),
    )
    .unwrap();
    pedir("GET", &format!("{guia}/archivo/pdf"), sesion, "", 422);
    db.exec_drop(
        "UPDATE inv_guias_remision SET xml_autorizado=? WHERE id_empresa=? AND id_operacion=?",
        (&autorizado, empresa, nuevo),
    )
    .unwrap();
    let total = r#"{"alcance":"total","motivo":"Retorno completo","clave_operacion":"250adc01-05aa-409e-8647-bdf2a8375355"}"#;
    pedir(
        "POST",
        &format!("{MOVIMIENTOS}/{nuevo}/reversion"),
        sesion,
        total,
        200,
    );
    assert!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos r JOIN co_asientos a ON a.id=r.id_reversa_de
        WHERE a.id_empresa=? AND a.origen='inventario.movimiento' AND a.id_origen=? AND r.total=a.total",
        (empresa,nuevo)).unwrap().is_some_and(|n| n == 1));
    assert_eq!(
        db.exec_first::<String, _>(
            "SELECT estado_sri FROM inv_guias_remision WHERE id_empresa=? AND id_operacion=?",
            (empresa, nuevo)
        )
        .unwrap()
        .as_deref(),
        Some("AUTORIZADO")
    );
    let estado = pedir("GET", &format!("{guia}/estado"), sesion, "", 200);
    assert!(
        estado.contains("XML autorizado disponible")
            && !estado.contains("Guía anulada por reversión total")
    );

    db.exec_drop(
        "UPDATE inv_productos SET stock_minimo=12000 WHERE id_empresa=? AND id=?",
        (empresa, producto),
    )
    .unwrap();
    let existencias = pedir(
        "GET",
        "/inventarios/existencias?q=TRAS-01&bajo_minimo=1",
        sesion,
        "",
        200,
    );
    assert!(existencias.contains("ORIGEN PRUEBA") && existencias.contains("En mínimo"));
    assert!(!existencias.contains("<td>DESTINO PRUEBA</td>"));
    assert!(
        pedir("GET", "/inventarios/kardex?q=TRAS-01", sesion, "", 200).contains("Saldo anterior")
    );
    assert!(
        pedir("GET", "/inventarios/reportes?q=TRAS-01", sesion, "", 200).contains("Exportar CSV")
    );
    let csv = pedir(
        "GET",
        "/inventarios/reportes/exportar?q=TRAS-01",
        sesion,
        "",
        200,
    );
    assert!(csv.contains("inventario-existencias.csv"));
    assert!(csv.contains("\"TRAS-01\";") && !csv.contains("\"DESTINO PRUEBA\";"));
    let ajuste=db.exec_first::<u64,_>("INSERT INTO inv_operaciones (id_empresa,id_producto,id_bodega,tipo,cantidad,
        costo_unitario,motivo,huella,created_at) VALUES (?,?,?,'ajuste_entrada',200,22225,'Ajuste de prueba',
        REPEAT('a',64),CURRENT_TIMESTAMP) RETURNING id",(empresa,producto,origen)).unwrap().unwrap();
    let lista = pedir("GET", "/inventarios/ajustes", sesion, "", 200);
    assert!(lista.contains(&format!("/inventarios/ajustes/{ajuste}")));
    assert!(!lista.contains(&format!("Transferencia #{traslado}")));
    assert!(
        pedir(
            "GET",
            &format!("/inventarios/ajustes/{ajuste}"),
            sesion,
            "",
            200
        )
        .contains("Ajuste de prueba")
    );
    pedir(
        "GET",
        &format!("/inventarios/ajustes/{traslado}"),
        sesion,
        "",
        404,
    );

    for (modulo, tipo) in [
        ("ventas", "cotizaciones"),
        ("ventas", "notas-credito"),
        ("ventas", "notas-debito"),
        ("compras", "ordenes-compra"),
        ("compras", "notas-credito"),
        ("compras", "notas-debito"),
    ] {
        let documento = db.exec_first::<u64,_>("INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,
            fecha,tercero,subtotal,impuesto,total) VALUES (?,?,?,?,'DOC-PRUEBA',CAST(? AS DATE),'Tercero de pruebas',
            240,30,270) RETURNING id",(empresa,matriz,modulo,tipo,&hoy)).unwrap().unwrap();
        let listado = format!("/{modulo}/{tipo}");
        let pagina = pedir("GET", &listado, sesion, "", 200);
        assert!(pagina.contains("DOC-PRUEBA"));
        assert!(pagina.contains(&format!("href=\"{listado}\"")));
        assert!(
            pedir("GET", &format!("{listado}/{documento}"), sesion, "", 200)
                .contains("Tercero de pruebas")
        );
        pedir("GET", &format!("{listado}/{documento}"), ajena, "", 404);
    }
}

pub(crate) fn productos_web(
    db: &mut crate::persistencia::Conexion,
    pedir: &impl Fn(&str, &str, &str, &str, u16) -> String,
    usuario: u64,
    sesion: &str,
    sesion_ajena: &str,
) {
    use crate::{modulos::empresas::insertar_id, persistencia::Consulta};
    use serde_json::json;

    let empresa: u64 = db.exec_first("SELECT id_empresa FROM users WHERE id=?", (usuario,)).unwrap().unwrap();
    let codigo = format!("PRODUCTO-PRUEBA-{empresa}");
    let inicio = "/inventarios/productos";
    let nuevo = pedir("GET", &format!("{inicio}/crear"), sesion, "", 200);
    assert!(nuevo.contains("data-ficha-producto") && nuevo.contains("data-galeria-producto"));
    assert_eq!(nuevo.matches("data-usuario-tab=").count(), 5);
    assert!(nuevo.contains("Precios y costos"));
    assert!(nuevo.contains("Trazabilidad y referencias externas"));
    assert!(nuevo.contains(r#"data-usuario-tab="documentos""#) && nuevo.contains(r#"data-producto-categoria"#));

    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jrXkAAAAASUVORK5CYII=";
    let formulario = json!({
        "codigo":codigo, "nombre":"Producto integral de inventario", "unidad":"Unidad",
        "precio_venta":"12.50", "stock_minimo":"2.125", "codigo_barras":"PRUEBA-TENANT",
        "codigo_qr":"QR exacto", "fecha_vencimiento":"2028-06-30",
        "version_fotos":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "orden_fotos":["n:0"], "imagenes":[{"base64":png}]
    });
    let respuesta = pedir("POST", inicio, sesion, &formulario.to_string(), 201);
    assert!(respuesta.contains("Producto guardado"));
    let producto: u64 = db.exec_first("SELECT id FROM inv_productos WHERE id_empresa=? AND codigo=?", (empresa, &codigo)).unwrap().unwrap();
    let ficha = format!("{inicio}/{producto}");
    let detalle = pedir("GET", &ficha, sesion, "", 200);
    assert!(detalle.contains("Producto integral de inventario") && detalle.contains("Portada"));
    pedir("GET", &ficha, sesion_ajena, "", 404);
    pedir("PUT", &ficha, sesion_ajena, r#"{"nombre":"Otro"}"#, 404);
    pedir("PUT", &ficha, sesion, r#"{"codigo":"DISTINTO"}"#, 422);
    pedir("POST", inicio, sesion, &formulario.to_string(), 422);

    let buscado = pedir("GET", &format!("{inicio}?q=QR%20exacto"), sesion, "", 200);
    assert!(buscado.contains(super::productos::RECURSOS_FICHA) && buscado.contains(super::productos::ABRIR_NUEVO));
    assert!(buscado.contains(&codigo));
    assert!(buscado.contains("Stock sucursal") && buscado.contains(r#"data-ajax-open="Ver detalle""#));
    assert!(buscado.contains(&format!(r#"popovertarget="acciones-producto-{producto}""#)));
    let vencimiento = pedir("GET", &format!("{inicio}?q={codigo}&vencimiento_hasta=2027-01-01"), sesion, "", 200);
    assert!(vencimiento.contains("No hay productos"));
    let ajeno = pedir("GET", &format!("{inicio}?q={codigo}"), sesion_ajena, "", 200);
    assert!(ajeno.contains("No hay productos"));
    let opciones = pedir("GET", &format!("{inicio}/opciones/productos?q={codigo}"), sesion, "", 200);
    assert!(opciones.contains(&codigo));
    let foto: u64 = db.exec_first("SELECT id FROM inv_producto_imagenes WHERE id_empresa=? AND id_producto=?", (empresa, producto)).unwrap().unwrap();
    let url_foto = format!("{ficha}/imagenes/{foto}");
    assert!(pedir("GET", &url_foto, sesion, "", 200).contains("content-type: image/png"));
    pedir("GET", &url_foto, sesion_ajena, "", 404);
    pedir("PUT", &ficha, sesion, r#"{"nombre":"No grabar","version_fotos":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855","orden_fotos":[]}"#, 409);
    assert!(pedir("GET", &ficha, sesion, "", 200).contains("Producto integral de inventario"));
    pedir("PUT", &ficha, sesion, r#"{"nombre":"Producto editado"}"#, 200);
    assert!(pedir("GET", &ficha, sesion, "", 200).contains("Producto editado"));
    let version = format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(foto.to_string()));
    pedir("PUT", &ficha, sesion, &json!({"version_fotos":version,"orden_fotos":[]}).to_string(), 200);
    pedir("GET", &url_foto, sesion, "", 404);

    let bodega: u64 = db.exec_first("SELECT id FROM inv_bodegas WHERE id_empresa=? ORDER BY id LIMIT 1", (empresa,)).unwrap().unwrap();
    insertar_id(db, "INSERT INTO inv_existencias (id_empresa,id_bodega,id_producto,cantidad) VALUES (?,?,?,2500)",
        (empresa, bodega, producto)).unwrap();
    assert!(pedir("GET", &format!("{inicio}/verificar?producto={producto}"), sesion, "", 200).contains("Existencia total"));
    assert!(pedir("GET", &format!("{ficha}/historial"), sesion, "", 200).contains("Documentos comerciales"));
    pedir("PATCH", &format!("{ficha}/estado"), sesion, r#"{"activo":false}"#, 422);
    pedir("PUT", &ficha, sesion, r#"{"tipo_producto":"servicio"}"#, 422);
    db.exec_drop("UPDATE inv_existencias SET cantidad=0 WHERE id_empresa=? AND id_producto=?", (empresa, producto)).unwrap();
    pedir("PATCH", &format!("{ficha}/estado"), sesion, r#"{"activo":false}"#, 200);
    assert_eq!(db.exec_first::<bool,_>("SELECT activo FROM inv_productos WHERE id=?", (producto,)).unwrap(), Some(false));
    pedir("PATCH", &format!("{ficha}/estado"), sesion, r#"{"activo":true}"#, 200);
}
