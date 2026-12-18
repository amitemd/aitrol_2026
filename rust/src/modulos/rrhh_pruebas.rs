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
    assert!(
        pedir("GET", &format!("{ficha}/editar"), sesion, "", 200).contains("Información laboral")
    );
    pedir("GET", &ficha, ajena, "", 404);
    cambiar(segunda, sesion);
    pedir("GET", &ficha, sesion, "", 404);
    assert!(!pedir("GET", empleados, sesion, "", 200).contains("Personal de prueba"));
    cambiar(sucursal, sesion);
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
    let cierre = pedir("POST", &estado, sesion, r#"{"estado":"cerrar"}"#, 200);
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
        "estado=pagar&referencia=TRANSFERENCIA-01",
        303,
    );
    assert!(pedir("GET", &ruta, sesion, "", 200).contains("TRANSFERENCIA-01"));

    let prestamo = format!("id_empleado={id}&tipo=prestamo&titulo=Prestamo+de+prueba&inicio={hoy}&importe=10.01");
    pedir("POST", "/rrhh/prestamos", sesion, &prestamo, 303);
    let prestamo:u64=db.exec_first("SELECT id FROM rh_procesos WHERE id_empresa=? AND seccion='prestamos'",(empresa,)).unwrap().unwrap();
    let ruta_prestamo=format!("/rrhh/prestamos/{prestamo}");
    let cuotas=format!("{ruta_prestamo}/cuotas");
    let siguiente_anio=hoy[..4].parse::<u16>().unwrap()+1;
    let plan=json!({"inicio":format!("{siguiente_anio}-01-31"),"cuotas":3}).to_string();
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
    pedir("POST",&decidir,lector,aprobar,200);
    pedir("POST",&decidir,lector,aprobar,409);
    assert_eq!(db.exec_first::<(String,u64),_>("SELECT estado,resuelto_por FROM rh_procesos WHERE id_empresa=? AND id=?",(empresa,liquidacion)).unwrap(),Some(("aprobado".into(),revisor)));
}
