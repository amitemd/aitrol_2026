use super::*;
use crate::modulos::empresas::insertar_id;

pub(crate) fn datos(db: &mut Conexion) -> (u64, u64, u64, u64) {
    assert_eq!(
        db.exec_first::<String, _>("SELECT current_database()", ())
            .unwrap()
            .as_deref(),
        Some("aitrol_pruebas")
    );
    let pid = u64::from(std::process::id());
    let crear_empresa = |db: &mut Conexion, n| {
        insertar_id(db, "INSERT INTO erp_empresas (ruc,razon_social,configuracion_inicial_pendiente) VALUES (?, 'Empresa RRHH de prueba',FALSE)",
            (format!("8{:012}", pid * 10 + n),)).unwrap()
    };
    let propia = crear_empresa(db, 0_u64);
    let ajena = crear_empresa(db, 1_u64);
    let alta_usuario = |db: &mut Conexion, empresa, nombre, administra| {
        insertar_id(db, "INSERT INTO users (id_empresa,name,email,is_admin,password) VALUES (?, ?, ?, ?, 'sesion sintetica')",
            (empresa, nombre, format!("rrhh-{nombre}-{empresa}@example.invalid"), administra)).unwrap()
    };
    let empleado = alta_usuario(db, propia, "admin", true);
    let tercero = alta_usuario(db, ajena, "ajeno", true);
    let lector = alta_usuario(db, propia, "lector", false);
    let sucursal = |db: &mut Conexion, empresa, codigo| {
        insertar_id(
            db,
            "INSERT INTO erp_sucursales (id_empresa,codigo,nombre) VALUES (?,?,?)",
            (empresa, codigo, codigo),
        )
        .unwrap()
    };
    sucursal(db, propia, "PRINCIPAL");
    sucursal(db, ajena, "AJENA");
    let segunda = sucursal(db, propia, "SEGUNDA");
    let leer = insertar_id(
        db,
        "INSERT INTO permisos (id_empresa,opcion,accion) VALUES (?,'rrhh.empleados.index','leer')",
        (propia,),
    )
    .unwrap();
    db.exec_drop("INSERT INTO permiso_usuario (id_empresa,id_usuario,id_permiso,permitido) VALUES (?,?,?,TRUE)", (propia,lector,leer)).unwrap();
    (empleado, tercero, lector, segunda)
}

pub(crate) fn flujo(
    db: &mut Conexion,
    pedir: &impl Fn(&str, &str, &str, &str, u16) -> String,
    usuario: u64,
    segunda: u64,
    sesion: &str,
    ajena: &str,
    lector: &str,
) {
    let empresa = db
        .exec_first::<u64, _>("SELECT id_empresa FROM users WHERE id = ?", (usuario,))
        .unwrap()
        .unwrap();
    let sucursal = db
        .exec_first::<u64, _>(
            "SELECT id FROM erp_sucursales WHERE id_empresa = ? AND codigo = 'PRINCIPAL'",
            (empresa,),
        )
        .unwrap()
        .unwrap();
    let cambiar = |id, cookie| {
        pedir(
            "POST",
            "/configuraciones/contexto-operativo",
            cookie,
            &format!("id_sucursal={id}"),
            302,
        );
    };
    cambiar(sucursal, sesion);
    cambiar(sucursal, lector);
    for s in SECCIONES {
        let vista = pedir("GET", s.ruta, sesion, "", 200);
        assert!(vista.contains(s.titulo), "{}", s.ruta);
        assert!(
            vista.contains(&format!(r#"href="{}" data-workspace-link="{}""#, s.ruta, s.permiso)),
            "{}",
            s.ruta
        );
        if !s.alta.is_empty() {
            let formulario = pedir("GET", &format!("{}/crear", s.ruta), sesion, "", 200);
            assert!(
                formulario.contains("Nuevo registro") && formulario.contains("Guardar"),
                "{}",
                s.ruta
            );
        }
    }
    let (hoy, _) = crate::modulos::panel::infraestructura::fecha(db).unwrap();
    let mes = nomina::mes(&hoy);
    let fecha_ingreso = format!("{mes}-01");
    let empleados = "/rrhh/empleados";
    let formulario_empleado = pedir("GET", "/rrhh/empleados/crear", sesion, "", 200);
    assert!(formulario_empleado.contains("Datos personales"));
    assert!(formulario_empleado.contains("Información laboral"));
    assert!(formulario_empleado.contains("Ubicación y contacto")&&formulario_empleado.contains("Formación")&&formulario_empleado.contains("Expediente personal"));
    assert!(formulario_empleado.contains("Foto del empleado") && formulario_empleado.contains("Seleccionar archivos") && formulario_empleado.contains("/adjuntos.js"));
    for campo in ["primer_nombre", "segundo_nombre", "primer_apellido", "segundo_apellido"] {
        assert!(formulario_empleado.contains(&format!(r#"name="{campo}""#)));
    }
    assert!(
        formulario_empleado.contains(r#"data-selector-persona="/personas/formularios/empleados""#)
    );
    assert!(formulario_empleado.contains("/identificacion-persona.js?v="));
    let persona = format!("RRHH{}", std::process::id());
    let cuerpo = format!(
        "codigo=EMP-RH&nombre=Personal+de+prueba&ingreso={fecha_ingreso}&tipo_identificacion=pasaporte&identificacion={persona}"
    );
    let lector_vista = pedir("GET", empleados, lector, "", 200);
    assert!(!lector_vista.contains("Nuevo empleado"));
    pedir("POST", empleados, lector, &cuerpo, 403);
    pedir("POST", empleados, sesion, &cuerpo, 303);
    pedir("POST", empleados, sesion, &cuerpo, 422);
    let id = db.exec_first::<u64,_>("SELECT id FROM rh_empleados WHERE id_empresa = ? AND codigo = 'EMP-RH' AND id_persona IS NOT NULL", (empresa,)).unwrap().unwrap();
    let ficha = format!("{empleados}/{id}");
    let foto_url=format!("{ficha}/foto");
    pedir("GET",&foto_url,sesion,"",404);
    let listado=pedir("GET",empleados,sesion,"",200);
    assert!(listado.contains("bi-eye") && listado.contains("bi-pencil-square"));
    assert!(
        pedir("GET", &format!("{ficha}/editar"), sesion, "", 200).contains("Información laboral")
    );
    pedir("GET", &ficha, ajena, "", 404);
    cambiar(segunda, sesion);
    pedir("GET", &ficha, sesion, "", 404);
    assert!(!pedir("GET", empleados, sesion, "", 200).contains("Personal de prueba"));
    cambiar(sucursal, sesion);
    let ciudad:u64=db.exec_first("SELECT id FROM ciudades ORDER BY id LIMIT 1",()).unwrap().unwrap();
    use base64::{engine::general_purpose::STANDARD,Engine};
    let pdf=STANDARD.encode(b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\n%%EOF");
    let png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aF30AAAAASUVORK5CYII=";
    let expediente=json!({"nombre":"Personal de prueba","ingreso":fecha_ingreso,"identificacion":persona,"tipo_identificacion":"pasaporte","id_ciudad":ciudad,"direccion":"Dirección de prueba","telefono":"0990000000","correo_personal":"personal@example.test","nivel_estudios":"tercer_nivel","profesion":"Contabilidad","institucion_formacion":"Instituto de prueba","foto":{"nombre":"perfil.png","base64":png},"adjuntos_titulo":[{"nombre":"titulo.pdf","base64":pdf}],"adjuntos_cedula":[{"nombre":"cedula.pdf","base64":pdf}]}).to_string();
    pedir("PUT",&ficha,sesion,&expediente,200);
    let (codigo,perfil,archivos):(String,String,String)=db.exec_first("SELECT codigo,profesion,CAST(documentos AS TEXT) FROM rh_empleados WHERE id_empresa=? AND id=?",(empresa,id)).unwrap().unwrap();
    assert_eq!((codigo.as_str(),perfil.as_str()),("EMP-RH","Contabilidad"));
    let documentos:Value=serde_json::from_str(&archivos).unwrap();assert_eq!(documentos.as_array().unwrap().len(),2);
    let foto:String=db.exec_first("SELECT foto FROM rh_empleados WHERE id=?",(id,)).unwrap().unwrap();
    assert!(foto.starts_with("rrhh/fotos/") && foto.ends_with(".png"));
    let respuesta=pedir("GET",&foto_url,sesion,"",200);
    assert!(respuesta.to_lowercase().contains("content-type: image/png"));
    pedir("GET",&foto_url,ajena,"",404);
    let editado=pedir("GET",&format!("{ficha}/editar"),sesion,"",200);
    assert!(editado.contains(&foto_url) && editado.contains("Cambiar fotografía"));
    assert!(pedir("GET",&ficha,sesion,"",200).contains(&foto_url));
    let archivo=format!("{ficha}/documentos/{}",documentos[0]["id"].as_str().unwrap());
    assert!(pedir("GET",&archivo,sesion,"",200).contains("%PDF-1.4"));
    pedir("GET",&archivo,ajena,"",404);
    assert!(pedir("GET",&format!("{ficha}/editar"),sesion,"",200).contains("titulo.pdf"));
    let mut invalido:Value=serde_json::from_str(&expediente).unwrap();invalido["adjuntos_titulo"][0]["base64"]=json!(STANDARD.encode(b"archivo no permitido"));
    pedir("PUT",&ficha,sesion,&invalido.to_string(),422);
    let foto_invalida=json!({"nombre":"Personal de prueba","ingreso":fecha_ingreso,"foto":{"nombre":"perfil.pdf","base64":pdf}});
    pedir("PUT",&ficha,sesion,&foto_invalida.to_string(),422);
    assert_eq!(db.exec_first::<String,_>("SELECT foto FROM rh_empleados WHERE id=?",(id,)).unwrap().as_deref(),Some(foto.as_str()));
    let reemplazo=json!({"nombre":"Personal de prueba","ingreso":fecha_ingreso,"identificacion":persona,"tipo_identificacion":"pasaporte","foto":{"nombre":"perfil-nuevo.png","base64":png}});
    pedir("PUT",&ficha,sesion,&reemplazo.to_string(),200);
    assert_ne!(db.exec_first::<String,_>("SELECT foto FROM rh_empleados WHERE id=?",(id,)).unwrap().as_deref(),Some(foto.as_str()));
    assert_eq!(db.exec_first::<String,_>("SELECT CAST(documentos AS TEXT) FROM rh_empleados WHERE id=?",(id,)).unwrap().as_deref(),Some(archivos.as_str()));
    let nombres = json!({"primer_nombre":"Personal","segundo_nombre":"de","primer_apellido":"prueba","ingreso":fecha_ingreso,"identificacion":persona,"tipo_identificacion":"pasaporte"});
    pedir("PUT", &ficha, sesion, &nombres.to_string(), 200);
    let componentes: (String, String, String, String) = db.exec_first("SELECT nombre,primer_nombre,segundo_nombre,primer_apellido FROM rh_empleados WHERE id=?", (id,)).unwrap().unwrap();
    assert_eq!(componentes, ("Personal de prueba".into(), "Personal".into(), "de".into(), "prueba".into()));
    let vinculada: (String, String, String) = db.exec_first("SELECT p.nombre,p.apellido,p.primer_nombre FROM personas p JOIN rh_empleados e ON e.id_persona=p.id WHERE e.id=?", (id,)).unwrap().unwrap();
    assert_eq!(vinculada, ("Personal de".into(), "prueba".into(), "Personal".into()));
    let seleccion = pedir("POST", "/personas/formularios/empleados", sesion, &json!({"q":persona,"tipo":"pasaporte","exacta":true}).to_string(), 200);
    assert!(seleccion.contains(r#""primer_nombre":"Personal""#));
    pedir("PUT", &ficha, sesion, &cuerpo, 303);
    assert_eq!(db.exec_first::<String,_>("SELECT primer_nombre FROM rh_empleados WHERE id=?", (id,)).unwrap().as_deref(), Some("Personal"));
    pedir("PUT", &ficha, sesion, &json!({"primer_apellido":"prueba","ingreso":fecha_ingreso}).to_string(), 422);
    cambiar(segunda,sesion);
    pedir("GET",&archivo,sesion,"",404);
    pedir("GET",&foto_url,sesion,"",404);
    pedir("POST",empleados,sesion,&json!({"primer_nombre":"Empleado","segundo_nombre":"de","primer_apellido":"otra","segundo_apellido":"sucursal","ingreso":fecha_ingreso}).to_string(),200);
    assert_eq!(db.exec_first::<String,_>("SELECT segundo_apellido FROM rh_empleados WHERE id_empresa=? AND id_sucursal=?",(empresa,segunda)).unwrap().as_deref(),Some("sucursal"));
    assert_eq!(db.exec_first::<String,_>("SELECT codigo FROM rh_empleados WHERE id_empresa=? AND id_sucursal=?",(empresa,segunda)).unwrap().as_deref(),Some("EMP-000002"));
    pedir("POST",empleados,sesion,&json!({"nombre":"Duplicado","codigo":"emp-rh","ingreso":fecha_ingreso}).to_string(),422);
    cambiar(sucursal,sesion);
    assert!(
        pedir(
            "POST",
            "/personas/formularios/empleados",
            sesion,
            &json!({"q":persona, "tipo":"pasaporte", "exacta":true}).to_string(),
            200
        )
        .contains("Personal de prueba")
    );

    pedir("POST", empleados, sesion, r#"{"primer_nombre":"","nombre":""}"#, 422);
    pedir("POST", empleados, sesion, r#"{"codigo":"EMP-PEND","primer_nombre":"Luz","ingreso":"","salida":"","correo":"","identificacion":"","id_departamento":"","id_cargo":"","id_ciudad":""}"#, 200);
    let pendiente: u64 = db.exec_first("SELECT id FROM rh_empleados WHERE id_empresa=? AND codigo='EMP-PEND' AND ingreso IS NULL", (empresa,)).unwrap().unwrap();
    let ficha_pendiente = format!("{empleados}/{pendiente}");
    assert!(pedir("GET", empleados, sesion, "", 200).contains("Ingreso pendiente"));
    let contrato_pendiente = json!({"id_empleado":pendiente,"tipo":"Indefinido","inicio":fecha_ingreso,"sueldo":"1000.00","horas_semanales":40});
    assert!(pedir("POST", "/rrhh/contratos", sesion, &contrato_pendiente.to_string(), 422).contains("Completa la fecha de ingreso"));
    let sin_ingreso = json!({"primer_nombre":"Luz","salida":fecha_ingreso});
    assert!(pedir("PUT", &ficha_pendiente, sesion, &sin_ingreso.to_string(), 422).contains("Registra la fecha de ingreso"));
    let completar = json!({"primer_nombre":"Luz","ingreso":fecha_ingreso,"correo":"luz@example.test"});
    pedir("PUT",&ficha_pendiente,sesion,&completar.to_string(),200);
    pedir("PUT",&ficha_pendiente,sesion,r#"{"primer_nombre":"Luz","primer_apellido":"Reyes"}"#,200);
    let datos_pendiente: (String,String,String) = db.exec_first("SELECT nombre,CAST(ingreso AS TEXT),correo FROM rh_empleados WHERE id=?",(pendiente,)).unwrap().unwrap();
    assert_eq!(datos_pendiente,("Luz Reyes".into(),fecha_ingreso.clone(),"luz@example.test".into()));

    let contratos = "/rrhh/contratos";
    let formulario_contrato = pedir("GET", "/rrhh/contratos/crear", sesion, "", 200);
    assert!(formulario_contrato.contains("Condiciones laborales"));
    let contrato = format!(
        "id_empleado={id}&tipo=Indefinido&inicio={fecha_ingreso}&sueldo=900&horas_semanales=40"
    );
    pedir("POST", contratos, sesion, &contrato, 303);
    pedir("POST", contratos, sesion, &contrato, 422);
    let mut proceso = |seccion: &str, tipo: &str, campos: &str| {
        pedir(
            "POST",
            &format!("/rrhh/{seccion}"),
            sesion,
            &format!(
                "id_empleado={id}&tipo={tipo}&titulo=Registro+{seccion}&inicio={fecha_ingreso}&{campos}"
            ),
            303,
        );
        let registro = db.exec_first::<u64,_>("SELECT id FROM rh_procesos WHERE id_empresa = ? AND seccion = ? ORDER BY id DESC LIMIT 1",
            (empresa, seccion)).unwrap().unwrap();
        format!("/rrhh/{seccion}/{registro}/estado")
    };
    let vacaciones = proceso("permisos", "vacaciones", &format!("fin={fecha_ingreso}"));
    pedir("PATCH", &vacaciones, sesion, "estado=aprobado", 422);
    let saldo = proceso("saldos-vacaciones", "credito", "cantidad=10");
    pedir("PATCH", &saldo, sesion, "estado=aprobado", 303);
    pedir("PATCH", &vacaciones, sesion, "estado=aprobado", 303);
    pedir("PATCH", &vacaciones, sesion, "estado=rechazado", 409);
    let concepto = proceso("conceptos", "ingreso-porcentual", "cantidad=5&activo=1");
    pedir("PATCH", &concepto, sesion, "estado=aprobado", 303);
    let novedad = proceso("novedades", "descuento", "importe=5");
    pedir(
        "POST",
        "/rrhh/nomina",
        sesion,
        &format!("periodo={mes}"),
        303,
    );
    let nomina = db
        .exec_first::<u64, _>("SELECT id FROM rh_nominas WHERE id_empresa = ?", (empresa,))
        .unwrap()
        .unwrap();
    let ruta = format!("/rrhh/nomina/{nomina}");
    let estado = format!("{ruta}/estado");
    let borrador = pedir("GET", &ruta, sesion, "", 200);
    assert!(borrador.contains(&format!("Nómina {mes} · Borrador")));
    assert!(borrador.contains("data-accion-confirmar="));
    assert!(!borrador.contains("Exportar CSV"));
    pedir("PATCH", &estado, sesion, "estado=cerrar", 422);
    assert_eq!(
        db.exec_first::<u64, _>(
            "SELECT COUNT(*) FROM rh_roles WHERE id_nomina = ?",
            (nomina,)
        )
        .unwrap(),
        Some(0)
    );
    pedir("PATCH", &novedad, sesion, "estado=aprobado", 303);
    pedir("POST", &estado, sesion, r#"{"estado":"cerrar"}"#, 422);
    assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM rh_roles WHERE id_nomina=?",(nomina,)).unwrap(),Some(0));
    let siguiente_anio=hoy[..4].parse::<u16>().unwrap()+1;
    let auxiliar = |db:&mut Conexion,codigo:&str,clase:&str,caja:bool| {
        insertar_id(db,"INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase,efectivo) VALUES (?,?,?,?,?)",
                    (empresa,codigo,codigo,clase,caja)).unwrap()
    };
    let caja=auxiliar(db,"101","activo",true);
    let cartera=auxiliar(db,"102","activo",false);
    let anticipos_externos=auxiliar(db,"103","activo",false);
    let pasivo=auxiliar(db,"201","pasivo",false);
    let interes=auxiliar(db,"401","ingreso",false);
    let gasto=auxiliar(db,"501","gasto",false);
    db.exec_drop("INSERT INTO co_periodos (id_empresa,nombre,desde,hasta) VALUES (?,'Pruebas',?,?)",
        (empresa,&fecha_ingreso,format!("{siguiente_anio}-12-31"))).unwrap();
    let cierre_entrada=json!({"estado":"cerrar","gasto":gasto,"sueldos":pasivo,"otros":pasivo}).to_string();
    let cierre = pedir("POST", &estado, sesion, &cierre_entrada, 200);
    assert!(cierre.contains(&format!(r#""modalUrl":"{ruta}""#)));
    let (rol, ingresos, descuentos, neto) = db
        .exec_first::<(u64, u64, u64, u64), _>(
            "SELECT id,ingresos,descuentos,neto FROM rh_roles WHERE id_nomina = ?",
            (nomina,),
        )
        .unwrap()
        .unwrap();
    assert_eq!((ingresos, descuentos, neto), (94500, 500, 94000));
    let cerrada = pedir("GET", &ruta, sesion, "", 200);
    assert!(cerrada.contains("data-ajax-conservar-cabecera"));
    assert!(cerrada.contains(&format!("Nómina {mes} · Cerrada")));
    assert!(cerrada.contains(&format!(r#"href="{ruta}/exportar">Exportar CSV"#)));
    assert!(cerrada.contains("Registrar pago"));
    let rol = pedir("GET", &format!("/rrhh/roles/{rol}"), sesion, "", 200);
    assert!(rol.contains("data-ajax-conservar-cabecera"));
    assert!(rol.contains(&format!("Personal de prueba · {mes}")));
    assert!(rol.contains("Sueldo base proporcional"));
    assert!(
        pedir("GET", &format!("{ruta}/exportar"), sesion, "", 200).contains("945.00;5.00;940.00")
    );
    pedir("PATCH",&estado,sesion,"estado=pagar&referencia=TRANSFERENCIA-01",422);
    pedir(
        "POST",
        "/rrhh/novedades",
        sesion,
        &format!(
            "id_empleado={id}&tipo=ingreso&titulo=Fuera+de+plazo&inicio={fecha_ingreso}&importe=50"
        ),
        422,
    );
    pedir(
        "PATCH",
        &estado,
        sesion,
        &format!("estado=pagar&referencia=TRANSFERENCIA-01&banco={caja}&fecha_pago={hoy}"),
        303,
    );
    assert!(pedir("GET", &ruta, sesion, "", 200).contains("TRANSFERENCIA-01"));
    assert_eq!(db.exec_first::<u64,_>("SELECT total FROM co_asientos WHERE id_empresa=? AND origen='rrhh.nomina' AND id_origen=?",(empresa,nomina)).unwrap(),Some(94500));
    assert_eq!(db.exec_first::<u64,_>("SELECT total FROM co_asientos WHERE id_empresa=? AND origen='rrhh.pago' AND id_origen=?",(empresa,nomina)).unwrap(),Some(94000));
    // Reproduce una nómina histórica sin vínculo para probar la recuperación más adelante.
    db.exec_drop("DELETE FROM co_lineas WHERE id_empresa=? AND id_asiento IN (SELECT id FROM co_asientos WHERE id_empresa=? AND origen IN ('rrhh.nomina','rrhh.pago') AND id_origen=?)",(empresa,empresa,nomina)).unwrap();
    db.exec_drop("DELETE FROM co_asientos WHERE id_empresa=? AND origen IN ('rrhh.nomina','rrhh.pago') AND id_origen=?",(empresa,nomina)).unwrap();

    let prestamo = format!("id_empleado={id}&tipo=prestamo&titulo=Prestamo+de+prueba&inicio={hoy}&importe=10.01");
    pedir("POST", "/rrhh/prestamos", sesion, &prestamo, 303);
    let prestamo:u64=db.exec_first("SELECT id FROM rh_procesos WHERE id_empresa=? AND seccion='prestamos'",(empresa,)).unwrap().unwrap();
    let ruta_prestamo=format!("/rrhh/prestamos/{prestamo}");
    let cuotas=format!("{ruta_prestamo}/cuotas");
    let plan=json!({"inicio":format!("{siguiente_anio}-01-31"),"cuotas":3,"cuota_maxima":"3.34","calcular_por":"meses","autorizacion":"Convenio de prueba"}).to_string();
    pedir("POST", &cuotas, sesion, &plan, 409);
    pedir("PATCH", &format!("{ruta_prestamo}/estado"), sesion, "estado=aprobado", 303);
    assert!(pedir("GET", &cuotas, sesion, "", 200).contains("Programar cuotas"));
    pedir("POST", &cuotas, lector, &plan, 403);
    pedir("POST", &cuotas, ajena, &plan, 404);
    cambiar(segunda,sesion);
    pedir("POST", &cuotas,sesion,&plan,404);
    cambiar(sucursal,sesion);
    pedir("POST", &cuotas,sesion,&plan,201);
    pedir("POST", &cuotas,sesion,&plan,409);
    let filas:Vec<(u64,String,u64)>=db.exec("SELECT id,CAST(inicio AS TEXT),importe FROM rh_procesos WHERE id_empresa=? AND id_prestamo=? ORDER BY inicio",(empresa,prestamo)).unwrap();
    assert_eq!(filas.len(),3);
    assert_eq!(filas.iter().map(|f|f.2).collect::<Vec<_>>(),vec![334,334,333]);
    assert_eq!(filas[0].1,format!("{siguiente_anio}-01-31"));
    assert_eq!(filas[1].1,nomina::fin_mes(db,&format!("{siguiente_anio}-02-01")).unwrap());
    assert_eq!(filas[2].1,format!("{siguiente_anio}-03-31"));
    let excedente=format!("id_empleado={id}&tipo=cuota&titulo=Duplicada&inicio={siguiente_anio}-01-31&id_prestamo={prestamo}&importe=1");
    pedir("POST","/rrhh/novedades",sesion,&excedente,422);
    for (cuota,_,_) in filas {pedir("PATCH",&format!("/rrhh/novedades/{cuota}/estado"),sesion,"estado=rechazado",303);}

    // Préstamo ya aprobado, sin asiento ni cuotas vigentes. Recuperación, cierre y pago.
    let desembolso=format!("{ruta_prestamo}/desembolso");
    let datos=format!("banco={caja}&cartera={cartera}&referencia=TR001");
    pedir("POST",&desembolso,lector,&datos,403);
    pedir("POST",&desembolso,sesion,&format!("{datos}&fecha_desembolso={siguiente_anio}-01-01"),422);
    pedir("POST",&desembolso,sesion,&format!("{datos}&fecha_desembolso={hoy}"),303);
    let (fecha_contable, flujo):(String,String)=db.exec_first("SELECT CAST(fecha AS TEXT),flujo FROM co_asientos WHERE id_empresa=? AND origen='rrhh.prestamo' AND id_origen=?",(empresa,prestamo)).unwrap().unwrap();
    assert_eq!(fecha_contable,hoy);
    assert_eq!(flujo,"inversion");
    pedir("POST",&desembolso,sesion,&datos,409);
    let original:u64=db.exec_first("SELECT id FROM co_asientos WHERE id_empresa=? AND origen='rrhh.prestamo' AND id_origen=?",(empresa,prestamo)).unwrap().unwrap();
    let fecha_errada=format!("{siguiente_anio}-01-01");
    db.exec_drop("UPDATE co_asientos SET fecha=CAST(? AS DATE) WHERE id_empresa=? AND id=?",(&fecha_errada,empresa,original)).unwrap();
    let rectificar=format!("{ruta_prestamo}/rectificar-desembolso");
    let correccion=format!("asiento_original={original}&fecha_desembolso={hoy}&motivo=Fecha+efectiva");
    assert!(pedir("GET",&cuotas,sesion,"",200).contains("Rectificar fecha del desembolso"));
    pedir("POST",&rectificar,lector,&correccion,403);
    pedir("POST",&rectificar,sesion,&correccion,303);
    pedir("POST",&rectificar,sesion,&correccion,409);
    assert_eq!(db.exec_first::<String,_>("SELECT CAST(fecha AS TEXT) FROM co_asientos WHERE id_empresa=? AND origen='rrhh.prestamo' AND id_origen=?",(empresa,prestamo)).unwrap(),Some(hoy.clone()));
    assert_eq!(db.exec_first::<String,_>("SELECT CAST(fecha AS TEXT) FROM co_asientos WHERE id_empresa=? AND origen='rrhh.prestamo.reversion' AND id_reversa_de=?",(empresa,original)).unwrap(),Some(fecha_errada));
    let plan=json!({"inicio":format!("{siguiente_anio}-01-31"),"cuota_maxima":"8.10","cuotas":1,"calcular_por":"cuota","tasa":"12","autorizacion":"Prueba"}).to_string();
    pedir("POST",&cuotas,sesion,&plan,201);
    let detalle=pedir("GET",&ruta_prestamo,sesion,"",200);
    assert!(detalle.contains("Sin pagos aplicados") && detalle.contains("USD 10.01") && detalle.contains("Plan de cuotas"));
    pedir("POST","/rrhh/decimos",sesion,&format!("id_empleado={id}&tipo=utilidades&titulo=Utilidades&inicio={siguiente_anio}-01-15&importe=3.00"),303);
    let beneficio:u64=db.exec_first("SELECT id FROM rh_procesos WHERE id_empresa=? AND tipo='utilidades'",(empresa,)).unwrap().unwrap();
    pedir("PATCH",&format!("/rrhh/decimos/{beneficio}/estado"),sesion,"estado=aprobado",303);
    let abonos=format!("{ruta_prestamo}/abonos");
    let abono=format!("id_beneficio={beneficio}&abono=2.01&autorizacion_abono=Convenio");
    pedir("POST",&abonos,lector,&abono,403);
    pedir("POST",&abonos,ajena,&abono,404);
    pedir("POST",&abonos,sesion,&abono.replace("2.01","3.01"),422);
    pedir("POST",&abonos,sesion,&abono.replace("2.01","2.02"),422);
    pedir("POST",&abonos,sesion,&abono,303);
    pedir("POST",&abonos,sesion,&abono,409);
    let extra:u64=db.exec_first("SELECT id FROM rh_procesos WHERE id_beneficio=?",(beneficio,)).unwrap().unwrap();
    pedir("PATCH",&format!("/rrhh/novedades/{extra}/estado"),sesion,"estado=aprobado",303);
    let cuota:u64=db.exec_first("SELECT id FROM rh_procesos WHERE id_empresa=? AND id_prestamo=? AND estado='pendiente' AND interes_cuota=10",(empresa,prestamo)).unwrap().unwrap();
    pedir("PATCH",&format!("/rrhh/novedades/{cuota}/estado"),sesion,"estado=aprobado",303);
    pedir("POST","/rrhh/nomina",sesion,&format!("periodo={siguiente_anio}-01"),303);
    let nueva:u64=db.exec_first("SELECT id FROM rh_nominas WHERE id_empresa=? AND estado='borrador'",(empresa,)).unwrap().unwrap();
    let cambiar_nomina=format!("/rrhh/nomina/{nueva}/estado");
    pedir("PATCH",&cambiar_nomina,sesion,"estado=cerrar",422);
    assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM rh_roles WHERE id_nomina=?",(nueva,)).unwrap(),Some(0));
    pedir("PATCH",&cambiar_nomina,sesion,&format!("estado=cerrar&sueldos={pasivo}&otros={pasivo}&gasto={gasto}&intereses={interes}"),303);
    assert!(pedir("GET","/rrhh/prestamos",sesion,"",200).contains("Saldo USD 0.00"));
    let ficha_pago=pedir("GET",&ruta_prestamo,sesion,"",200);
    assert!(ficha_pago.contains("USD 10.11") && ficha_pago.contains("Utilidades") && ficha_pago.contains("USD 0.00"));
    assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM rh_procesos WHERE id_prestamo=? AND estado='pendiente'",(prestamo,)).unwrap(),Some(0));
    assert!(pedir("GET",&cuotas,sesion,"",200).contains("Aplicada"));
    let reabrir="estado=reabrir&motivo=Correccion+de+prueba";
    assert!(pedir("GET",&format!("/rrhh/nomina/{nueva}"),sesion,"",200).contains("Reabrir nómina"));
    pedir("PATCH",&cambiar_nomina,lector,reabrir,403);
    pedir("PATCH",&cambiar_nomina,ajena,reabrir,404);
    pedir("PATCH",&cambiar_nomina,sesion,"estado=reabrir",422);
    pedir("PATCH",&cambiar_nomina,sesion,reabrir,303);
    pedir("PATCH",&cambiar_nomina,sesion,reabrir,409);
    assert!(pedir("GET",&ruta_prestamo,sesion,"",200).contains("Sin pagos aplicados"));
    pedir("PATCH",&format!("/rrhh/novedades/{extra}/estado"),sesion,"estado=aprobado",422);
    assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM rh_procesos WHERE id_prestamo=? AND estado='pendiente'",(prestamo,)).unwrap(),Some(3));
    assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM rh_roles WHERE id_nomina=?",(nueva,)).unwrap(),Some(0));
    assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND origen='rrhh.reapertura' AND id_reversa_de IS NOT NULL",(empresa,)).unwrap(),Some(1));
    pedir("PATCH",&format!("/rrhh/decimos/{beneficio}/estado"),sesion,"estado=aprobado",303);
    for n in [cuota,extra]{pedir("PATCH",&format!("/rrhh/novedades/{n}/estado"),sesion,"estado=aprobado",303);}
    pedir("PATCH",&cambiar_nomina,sesion,&format!("estado=cerrar&sueldos={pasivo}&otros={pasivo}&gasto={gasto}&intereses={interes}"),303);
    pedir("PATCH",&cambiar_nomina,sesion,&format!("estado=pagar&banco={caja}&fecha_pago={siguiente_anio}-01-31&referencia=TR002"),303);
    let asientos:Vec<(String,i64,i64)>=db.exec("SELECT j.origen,CAST(SUM(l.debe) AS BIGINT),CAST(SUM(l.haber) AS BIGINT) FROM co_asientos j JOIN co_lineas l ON l.id_asiento=j.id WHERE j.id_empresa=? AND j.origen LIKE 'rrhh.%' GROUP BY j.origen ORDER BY j.origen",(empresa,)).unwrap();
    pedir("PATCH",&cambiar_nomina,sesion,reabrir,409);
    assert_eq!(asientos.len(),7);
    assert!(asientos.iter().all(|(_,debe,haber)| *debe>0 && debe==haber));
    assert_eq!(db.exec_first::<u64,_>("SELECT haber FROM co_lineas WHERE id_cuenta=? AND haber>0",(cartera,)).unwrap(),Some(1001));
    assert_eq!(db.exec_first::<u64,_>("SELECT haber FROM co_lineas WHERE id_cuenta=? AND haber>0",(interes,)).unwrap(),Some(10));
    // La nómina anterior ya estaba pagada sin integración. Vincular sus comprobantes no reemite roles.
    let devengo=format!("estado=devengar&gasto={gasto}&sueldos={pasivo}&otros={pasivo}");
    pedir("PATCH",&estado,sesion,&devengo,303);
    pedir("PATCH",&estado,sesion,&devengo,409);
    let pago=format!("estado=contabilizar_pago&fecha_pago={hoy}&banco={caja}");
    pedir("PATCH",&estado,sesion,&pago,303);
    pedir("PATCH",&estado,sesion,&pago,409);
    assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM rh_roles WHERE id_nomina=?",(nomina,)).unwrap(),Some(1));
    pedir("POST","/rrhh/prestamos",sesion,&format!("id_empleado={id}&tipo=prestamo&titulo=Externo&inicio={hoy}&importe=500.00"),303);
    let ext:u64=db.exec_first("SELECT MAX(id) FROM rh_procesos WHERE id_empresa=? AND seccion='prestamos'",(empresa,)).unwrap().unwrap();
    let externo=format!("/rrhh/prestamos/{ext}");
    let pagos=format!("{externo}/cobros");
    let recibo=format!("fecha_cobro={hoy}&importe=100.00&referencia_cobro=AB-1&banco={caja}");
    pedir("PATCH",&format!("{externo}/estado"),sesion,"estado=aprobado",303);
    pedir("POST",&pagos,sesion,&recibo,409);
    pedir("POST",&format!("{externo}/desembolso"),sesion,&datos,303);
    pedir("POST",&format!("{externo}/cuotas"),sesion,&format!("inicio={siguiente_anio}-02-28&cuotas=5&tasa=12&autorizacion=Convenio"),303);
    pedir("POST",&pagos,lector,&recibo,403);
    pedir("POST",&pagos,ajena,&recibo,404);
    pedir("POST",&pagos,sesion,&recibo,303);
    pedir("POST",&pagos,sesion,&recibo,409);
    assert!(pedir("GET",&externo,sesion,"",200).contains("USD 400.00"));
    assert!(pedir("GET",&format!("{externo}/cuotas"),sesion,"",200).contains("AB-1"));
    assert_eq!(db.exec_first::<u64,_>("SELECT interes_cuota FROM rh_procesos WHERE id_prestamo=? AND estado='pendiente' ORDER BY inicio LIMIT 1",(ext,)).unwrap(),Some(400));
    let final_pago=recibo.replace("AB-1","AB-2");
    pedir("POST",&pagos,sesion,&final_pago.replace("100.00","400.01"),422);
    pedir("POST",&pagos,sesion,&final_pago.replace("100.00","400.00"),303);
    assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM rh_procesos WHERE id_prestamo=? AND estado='pendiente'",(ext,)).unwrap(),Some(0));
    assert_eq!(db.exec_first::<i64,_>("SELECT CAST(SUM(total) AS BIGINT) FROM co_asientos WHERE id_empresa=? AND origen='rrhh.cobro'",(empresa,)).unwrap(),Some(50000));
    let anticipo=format!("id_empleado={id}&tipo=anticipo&titulo=Anticipo&inicio={hoy}&importe=5000.00");
    pedir("POST","/rrhh/prestamos",sesion,&anticipo,303);
    let anticipo:u64=db.exec_first("SELECT id FROM rh_procesos WHERE id_empresa=? AND tipo='anticipo'",(empresa,)).unwrap().unwrap();
    pedir("PATCH",&format!("/rrhh/prestamos/{anticipo}/estado"),sesion,"estado=aprobado",303);
    let plan_anticipo=format!("/rrhh/prestamos/{anticipo}/cuotas");
    pedir("POST",&plan_anticipo,sesion,&plan,422);
    let plan_capacidad=format!("inicio={siguiente_anio}-02-28&cuota_maxima=250&cuotas=&tasa=0&autorizacion=Convenio");
    pedir("POST",&plan_anticipo,sesion,&plan_capacidad,303);
    assert!(pedir("GET","/rrhh/prestamos?q=5000",sesion,"",200).contains("Programado USD 5000.00"));

    let liquidacion=format!("{ficha}/liquidacion");
    assert!(pedir("GET",&liquidacion,sesion,"",200).contains("factura-resumen"));
    let carga=json!({"fecha_salida":hoy,"motivo":"Terminación de prueba","remuneracion":"120.01","vacaciones":"25.00","anticipos":"10.01"}).to_string();
    pedir("POST",&liquidacion,lector,&carga,403);
    pedir("POST",&liquidacion,ajena,&carga,404);
    pedir("POST",&liquidacion,sesion,&carga,201);
    pedir("POST",&liquidacion,sesion,&carga,409);
    let (liquidacion,total):(u64,u64)=db.exec_first("SELECT id,importe FROM rh_procesos WHERE id_empresa=? AND seccion='liquidaciones'",(empresa,)).unwrap().unwrap();
    assert_eq!(total,13500);
    let detalle=format!("/rrhh/liquidaciones/{liquidacion}");
    let decidir=format!("{detalle}/decidir");
    assert!(pedir("GET",&detalle,sesion,"",200).contains("135.00"));
    pedir("GET",&detalle,ajena,"",404);
    cambiar(segunda,sesion);
    pedir("GET",&detalle,sesion,"",404);
    cambiar(sucursal,sesion);
    let aprobar=r#"{"estado":"aprobado","motivo":"Revisión de prueba"}"#;
    pedir("POST",&decidir,sesion,aprobar,403);
    pedir("POST",&decidir,lector,aprobar,403);
    let revisor:u64=db.exec_first("SELECT id FROM users WHERE id_empresa=? AND name='lector'",(empresa,)).unwrap().unwrap();
    for accion in ["leer","actualizar"] {
        let permiso=insertar_id(db,"INSERT INTO permisos (id_empresa,opcion,accion) VALUES (?,'rrhh.incorporacion.index',?)",(empresa,accion)).unwrap();
        db.exec_drop("INSERT INTO permiso_usuario (id_empresa,id_usuario,id_permiso,permitido) VALUES (?,?,?,TRUE)",(empresa,revisor,permiso)).unwrap();
    }
    pedir("POST",&decidir,lector,aprobar,422);
    pedir("PUT",&ficha,sesion,&format!("{cuerpo}&salida={hoy}"),303);
    pedir("POST",&decidir,lector,aprobar,403);
    let permiso=insertar_id(db,"INSERT INTO permisos (id_empresa,opcion,accion) VALUES (?,'contabilidad.asientos.index','escribir')",(empresa,)).unwrap();
    db.exec_drop("INSERT INTO permiso_usuario (id_empresa,id_usuario,id_permiso,permitido) VALUES (?,?,?,TRUE)",(empresa,revisor,permiso)).unwrap();
    pedir("POST",&decidir,lector,aprobar,422);
    assert_eq!(db.exec_first::<String,_>("SELECT estado FROM rh_procesos WHERE id_empresa=? AND id=?",(empresa,liquidacion)).unwrap(),Some("pendiente".into()));
    let aprobar=json!({"estado":"aprobado","motivo":"Revisión de prueba","remuneracion":gasto,"vacaciones":pasivo,"anticipos":anticipos_externos,"neto_por_pagar":pasivo}).to_string();
    pedir("POST",&decidir,lector,&aprobar,200);
    pedir("POST",&decidir,lector,&aprobar,409);
    assert_eq!(db.exec_first::<(String,u64),_>("SELECT estado,resuelto_por FROM rh_procesos WHERE id_empresa=? AND id=?",(empresa,liquidacion)).unwrap(),Some(("aprobado".into(),revisor)));
    assert_eq!(db.exec_first::<u64,_>("SELECT total FROM co_asientos WHERE id_empresa=? AND origen='rrhh.liquidacion' AND id_origen=?",(empresa,liquidacion)).unwrap(),Some(14501));
    let pago=json!({"fecha_pago":hoy,"referencia_pago":"FIN-001","banco":caja}).to_string();
    let pagar=format!("{detalle}/pagar");
    pedir("POST",&pagar,ajena,&pago,404);
    pedir("POST",&pagar,sesion,&pago,200);
    pedir("POST",&pagar,sesion,&pago,409);
    assert_eq!(db.exec_first::<u64,_>("SELECT total FROM co_asientos WHERE id_empresa=? AND origen='rrhh.liquidacion.pago' AND id_origen=?",(empresa,liquidacion)).unwrap(),Some(13500));
    let vista=pedir("GET",&detalle,sesion,"",200);
    assert!(vista.contains("Pago · <a") && vista.contains("Asiento N.º"));
    let corte=format!("desde={fecha_ingreso}&hasta={hoy}");
    for reporte in ["libro-diario","mayorizacion","balance-comprobacion","estado-resultados","balance-financiero","flujo-caja","cambios-patrimonio","resultados-centros-costos","movimientos-centros-costos"] {
        let vista=pedir("GET",&format!("/contabilidad/reportes/{reporte}?{corte}"),sesion,"",200);
        assert!(vista.contains("Control de operaciones contabilizables") && vista.contains("Liquidaciones laborales aprobadas") && vista.contains("Pagos de liquidaciones laborales"),"{reporte}");
    }
    let diario=pedir("GET",&format!("/contabilidad/reportes/libro-diario?{corte}"),sesion,"",200);
    assert!(diario.contains("Liquidación laboral") && diario.contains("Pago liquidación"));
}
