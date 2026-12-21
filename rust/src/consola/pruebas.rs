use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{tokens::Operacion, *};
use crate::persistencia::Consulta;

fn argumentos(valores: &[&str]) -> Vec<String> {
    valores.iter().map(|valor| (*valor).into()).collect()
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
#[ignore = "requiere PostgreSQL local descartable aitrol_pruebas con los catálogos iniciales"]
fn administra_menu_usuarios_y_geonames_en_postgresql() {
    use std::fs;
    let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
    let valores = nativo::leer_perfil(&perfil).unwrap();
    assert_eq!(valores["DB_HOST"], "127.0.0.1");
    assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
    let mut db = Conexion::abrir(nativo::configurar_base(&valores).unwrap()).unwrap();
    assert_eq!(
        db.exec_first::<String, _>("SELECT current_database()", ())
            .unwrap()
            .as_deref(),
        Some("aitrol_pruebas")
    );
    let revisar = crate::modulos::configuracion::admin_menu::diagnosticar_catalogo;
    assert_eq!(revisar(&mut db, false).unwrap(), (Vec::new(), true));
    let total = db
        .exec_first::<u64, _>("SELECT count(*) FROM menu", ())
        .unwrap()
        .unwrap();
    db.exec_drop("UPDATE menu SET nombre='Nombre personalizado',activo=FALSE WHERE ruta='compras.documentos.index'",()).unwrap();
    db.exec_drop(
        "DELETE FROM menu WHERE ruta IN ('compras.importaciones.index','rrhh.capacitacion.index')",
        (),
    )
    .unwrap();
    let (mensajes, completo) = revisar(&mut db, false).unwrap();
    assert_eq!(mensajes.len(), 2);
    assert!(!completo);
    assert_eq!(
        db.exec_first::<u64, _>("SELECT count(*) FROM menu", ())
            .unwrap(),
        Some(total - 2)
    );
    db.exec_drop("UPDATE menu SET nombre='RR. HH. personalizado' WHERE padre_id IS NULL AND ruta IS NULL AND nombre='Recursos humanos'",()).unwrap();
    let (mensajes, completo) = revisar(&mut db, true).unwrap();
    assert!(
        mensajes
            .iter()
            .any(|m| m.contains("compras.importaciones.index") && m.contains("Restaurada"))
    );
    assert!(mensajes.iter().any(|m|m.contains("rrhh.capacitacion.index") && m.contains("Falta el grupo original")));
    assert!(!completo);
    db.exec_drop("UPDATE menu SET nombre='Recursos humanos' WHERE padre_id IS NULL AND ruta IS NULL AND nombre='RR. HH. personalizado'",()).unwrap();
    assert!(revisar(&mut db, true).unwrap().1);
    assert_eq!(revisar(&mut db, true).unwrap(), (Vec::new(), true));
    assert_eq!(
        db.exec_first::<u64, _>("SELECT count(*) FROM menu", ())
            .unwrap(),
        Some(total)
    );
    assert_eq!(
        db.exec_first::<(String, bool), _>(
            "SELECT nombre,activo FROM menu WHERE ruta='compras.documentos.index'",
            ()
        )
        .unwrap(),
        Some(("Nombre personalizado".into(), false))
    );
    assert_eq!(db.exec_first::<(String,String,u64,bool),_>("SELECT p.nombre,m.icono,m.orden,m.activo FROM menu m JOIN menu p ON p.id=m.padre_id WHERE m.ruta='compras.importaciones.index'",()).unwrap(),Some(("Compras".into(),"bi-globe-americas".into(),26,true)));

    let correo = "usuario-consola@example.invalid";
    let admin = "admin-consola@example.invalid";
    let clave = "Clave temporal de prueba";
    let total_personas = db
        .exec_first::<u64, _>("SELECT count(*) FROM personas", ())
        .unwrap()
        .unwrap();
    let usuario = transaccion(&mut db, |db| {
        usuarios::crear_en(db, correo, "Usuario consola", clave, false, false, true)
    })
    .unwrap();
    let administrador = transaccion(&mut db, |db| {
        usuarios::crear_en(
            db,
            admin,
            "Administrador consola",
            clave,
            true,
            false,
            false,
        )
    })
    .unwrap();
    let cuenta = |db: &mut Conexion, id| {
        db.exec_first::<(String,String,String,bool,bool,bool,bool,Option<u64>),_>("SELECT u.password,p.nombre,p.email,u.is_admin,u.is_admin_global,u.debe_cambiar_clave,u.activo,u.id_empresa FROM users u JOIN personas p ON p.id=u.id_persona WHERE u.id=?",(id,)).unwrap().unwrap()
    };
    let u = cuenta(&mut db, usuario);
    assert!(bcrypt::verify(clave, &u.0).unwrap());
    assert_eq!(
        (u.1, u.2, u.3, u.4, u.5, u.6, u.7),
        (
            "Usuario consola".into(),
            correo.into(),
            false,
            false,
            true,
            true,
            None
        )
    );
    let a = cuenta(&mut db, administrador);
    assert!(bcrypt::verify(clave, &a.0).unwrap() && a.3 && !a.4 && !a.5 && a.6 && a.7.is_none());
    assert!(
        transaccion(&mut db, |db| usuarios::crear_en(
            db,
            correo,
            "Duplicado",
            clave,
            true,
            false,
            false
        ))
        .is_err()
    );
    assert_eq!(
        db.exec_first::<u64, _>("SELECT count(*) FROM personas", ())
            .unwrap(),
        Some(total_personas + 2)
    );

    let raiz = perfil
        .parent()
        .unwrap()
        .join(format!("geonames-prueba-{}", std::process::id()));
    fs::create_dir_all(&raiz).unwrap();
    let paises = "EC\tECU\t218\tEC\tEcuador\nXZ\tXZZ\t999\tXZ\tEcuador\n";
    fs::write(raiz.join("countryInfo.txt"), paises).unwrap();
    let provincias = "EC.09\tProvincia del Guayás\tProvincia del Guayas\t1\nXZ.01\tRegión sintética\tRegion sintetica\t2\n";
    fs::write(raiz.join("admin1CodesASCII.txt"), provincias).unwrap();
    let fila = |numero: u64, nombre: &str, clase: &str, pais: &str, estado: &str| {
        format!(
            "{numero}\t{nombre}\t{nombre}\t{nombre},Localidad de prueba de la división administrativa {numero},Otra denominación oficial sintética\t0\t0\t{clase}\tPPL\t{pais}\t\t{estado}\t\t\t\t100\t\t\tEtc/UTC\t2024-01-01\n"
        )
    };
    let mut ciudades = String::new();
    for numero in 1..=510 {
        ciudades.push_str(&fila(
            numero,
            &format!("Ciudad sintética {numero:04}"),
            "P",
            "XZ",
            "01",
        ));
    }
    ciudades.push_str(&fila(511, "Ciudad sintética 0001", "P", "XZ", "01"));
    ciudades.push_str(&fila(512, "Ciudad sin región", "P", "XZ", "99"));
    ciudades.push_str(&fila(513, "Ciudad de prueba Guayas", "P", "EC", "09"));
    ciudades.push_str(&fila(514, "No poblada", "A", "XZ", "01"));
    assert!(ciudades.len() > 64 * 1024);
    let datos = zip_archivo::zip_prueba("cities500.txt", ciudades.as_bytes(), true);
    fs::write(raiz.join("cities500.zip"), datos).unwrap();
    let opciones =
        || geonames::Solicitud::leer(&[format!("--directorio={}", raiz.display())]).unwrap();
    let conteo = |db: &mut Conexion| {
        ["paises", "provincias", "ciudades"].map(|t| {
            db.exec_first::<u64, _>(format!("SELECT count(*) FROM {t}"), ())
                .unwrap()
                .unwrap()
        })
    };
    let antes = conteo(&mut db);
    let despues = opciones().ejecutar(&mut db, &raiz).unwrap();
    assert_eq!(despues, [antes[0] + 1, antes[1] + 2, antes[2] + 512]);
    assert_eq!(opciones().ejecutar(&mut db, &raiz).unwrap(), despues);
    fs::write(
        raiz.join("allCountries.zip"),
        zip_archivo::zip_prueba("allCountries.txt", ciudades.as_bytes(), false),
    )
    .unwrap();
    assert_eq!(
        geonames::Solicitud::leer(&[
            "--directorio".into(),
            raiz.display().to_string(),
            "--completo".into()
        ])
        .unwrap()
        .ejecutar(&mut db, &raiz)
        .unwrap(),
        despues
    );
    assert_eq!(
        db.exec_first::<String, _>("SELECT nombre FROM paises WHERE codigo='XZ'", ())
            .unwrap()
            .as_deref(),
        Some("Ecuador (XZ)")
    );
    assert_eq!(db.exec_first::<String,_>("SELECT p.nombre FROM ciudades c JOIN provincias p ON p.id=c.id_provincia WHERE c.nombre='Ciudad sin región'",()).unwrap().as_deref(),Some("Sin división administrativa"));
    assert_eq!(db.exec_first::<String,_>("SELECT p.nombre FROM ciudades c JOIN provincias p ON p.id=c.id_provincia WHERE c.nombre='Ciudad de prueba Guayas'",()).unwrap().as_deref(),Some("Guayas"));
    let mut ciudades_erradas = ciudades.clone();
    ciudades_erradas.push_str(&fila(515, "Ciudad de rollback", "P", "ZZ", "01"));
    fs::write(
        raiz.join("countryInfo.txt"),
        format!("{paises}ZZ\tZZZ\t998\tZZ\tPaís de rollback\n"),
    )
    .unwrap();
    fs::write(
        raiz.join("admin1CodesASCII.txt"),
        format!("{provincias}ZZ.01\tProvincia de rollback\tProvincia de rollback\t3\n"),
    )
    .unwrap();
    let mut corrupto = zip_archivo::zip_prueba("cities500.txt", ciudades_erradas.as_bytes(), false);
    let central = corrupto.len() - 22 - 46 - "cities500.txt".len();
    corrupto[central + 16] ^= 1; // CRC erróneo después de entregar todos los bloques.
    fs::write(raiz.join("cities500.zip"), corrupto).unwrap();
    assert!(opciones().ejecutar(&mut db, &raiz).is_err());
    assert_eq!(conteo(&mut db), despues);
    assert!(
        db.exec_first::<u64, _>("SELECT id FROM paises WHERE codigo='ZZ'", ())
            .unwrap()
            .is_none()
    );
}

#[test]
fn conserva_las_opciones_de_credenciales_de_laravel() {
    let Operacion::Emitir { alcances, dias, .. } = Operacion::interpretar(
        "comercial:token",
        argumentos(&[
            "compras",
            "x@example.invalid",
            "Prueba",
            "--aprobaciones",
            "--escritura",
            "--presupuestos",
            "--configurar-aprobaciones",
            "--dias=365",
        ]),
    )
    .unwrap() else {
        panic!("Se esperaba una emisión")
    };
    assert_eq!(dias, 365);
    assert_eq!(
        alcances,
        [
            "compras:leer",
            "compras:escribir",
            "compras:aprobar",
            "compras:configurar-aprobaciones",
            "compras:presupuestar"
        ]
    );
    for (comando, argumentos_errados) in [
        (
            "comercial:token",
            &["compras", "x@example.invalid", "Prueba", "--cobros"][..],
        ),
        (
            "comercial:token",
            &["ventas", "x@example.invalid", "Prueba", "--presupuestos"][..],
        ),
        (
            "usuarios:token",
            &["x@example.invalid", "Prueba", "--dias=91"][..],
        ),
        (
            "personas:token",
            &["x@example.invalid", "Prueba", "--escritura"][..],
        ),
        ("clientes:revocar-token", &["x@example.invalid", "0"][..]),
    ] {
        assert!(Operacion::interpretar(comando, argumentos(argumentos_errados)).is_err());
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
#[ignore = "requiere AITROL_PRUEBA_PERFIL_POSTGRES y el esquema Laravel en aitrol_pruebas"]
fn consola_respeta_el_esquema_laravel_en_postgresql() {
    let archivo = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap());
    let mut perfil = nativo::leer_perfil(&archivo).unwrap();
    assert_eq!(perfil["DB_HOST"], "127.0.0.1");
    assert_eq!(perfil["DB_DATABASE"], "aitrol_pruebas");
    perfil.insert("DB_CONNECTION".into(), "pgsql".into());
    let mut db = Conexion::abrir(nativo::configurar_base(&perfil).unwrap()).unwrap();
    assert_eq!(
        db.exec_first::<String, _>("SELECT current_database()", ())
            .unwrap()
            .as_deref(),
        Some("aitrol_pruebas")
    );
    let empresa: u64 = db.exec_first(
        "INSERT INTO erp_empresas (ruc,razon_social) VALUES ('7777777777001','Empresa de la prueba de terminal') RETURNING id", (),
    ).unwrap().unwrap();
    let sucursal: u64 = db.exec_first(
        "INSERT INTO erp_sucursales (id_empresa,codigo,nombre) VALUES (?,'CLI','Sucursal de la prueba') RETURNING id", (empresa,),
    ).unwrap().unwrap();
    credenciales_en_postgresql(&mut db, empresa);
    recurrencias_en_postgresql(&mut db, empresa, sucursal);
    vademecum_en_postgresql(&mut db);
}

fn credenciales_en_postgresql(db: &mut Conexion, empresa: u64) {
    let titular = "terminal-titular@example.invalid";
    let otro = "terminal-otro@example.invalid";
    for correo in [titular, otro] {
        db.exec_drop(
            "INSERT INTO users (id_empresa,name,email,password,is_admin)
            VALUES (?,'Usuario CLI',?,'prueba aislada',TRUE)",
            (empresa, correo),
        )
        .unwrap();
    }
    assert!(
        Operacion::interpretar("personas:token", argumentos(&[titular, "Prueba"]))
            .unwrap()
            .ejecutar(db)
            .is_err()
    );
    let credencial = Operacion::interpretar(
        "contabilidad:token",
        argumentos(&[titular, "Prueba CLI", "--dias", "15", "--escritura"]),
    )
    .unwrap()
    .ejecutar(db)
    .unwrap();
    let (id, secreta) = credencial.split_once('|').unwrap();
    let fila: (u64, String, String, bool) = db
        .exec_first(
            "SELECT id_empresa,token,abilities,expires_at BETWEEN
            (CURRENT_TIMESTAMP AT TIME ZONE 'UTC')+INTERVAL '14 days 23 hours' AND
            (CURRENT_TIMESTAMP AT TIME ZONE 'UTC')+INTERVAL '15 days 1 hour'
         FROM personal_access_tokens WHERE id=?",
            (id,),
        )
        .unwrap()
        .unwrap();
    assert_eq!(fila.0, empresa);
    assert_eq!(fila.1, format!("{:x}", Sha256::digest(secreta.as_bytes())));
    let permisos: Value = serde_json::from_str(&fila.2).unwrap();
    assert_eq!(
        permisos,
        serde_json::json!(["contabilidad:leer", "contabilidad:escribir"])
    );
    assert!(fila.3);
    for (comando, correo) in [
        ("tributario:revocar-token", titular),
        ("contabilidad:revocar-token", otro),
    ] {
        assert!(
            Operacion::interpretar(comando, argumentos(&[correo, id]))
                .unwrap()
                .ejecutar(db)
                .is_err()
        );
    }
    Operacion::interpretar("contabilidad:revocar-token", argumentos(&[titular, id]))
        .unwrap()
        .ejecutar(db)
        .unwrap();
    assert_eq!(
        db.exec_first::<u64, _>("SELECT id FROM personal_access_tokens WHERE id=?", (id,))
            .unwrap(),
        None
    );
}

fn recurrencias_en_postgresql(db: &mut Conexion, empresa: u64, sucursal: u64) {
    let documento: u64 = db.exec_first(
        "INSERT INTO com_documentos (id_empresa,id_sucursal,modulo,tipo,numero,fecha,tercero,subtotal,impuesto,total)
         VALUES (?,?,'ventas','documentos','PRUEBA-CLI','2024-01-31','Cliente de prueba',100,0,100) RETURNING id", (empresa, sucursal),
    ).unwrap().unwrap();
    let regla: u64 = db.exec_first(
        "INSERT INTO com_recurrencias (id_empresa,id_sucursal,id_documento,frecuencia,primera_fecha,proxima_fecha,datos)
         VALUES (?,?,?,'mensual','2024-01-31','2024-01-31','{}') RETURNING id", (empresa, sucursal, documento),
    ).unwrap().unwrap();
    assert_eq!(recurrencias::generar(db, "2024-01-30").unwrap(), 0);
    assert_eq!(recurrencias::generar(db, "2024-01-31").unwrap(), 1);
    assert_eq!(recurrencias::generar(db, "2024-01-31").unwrap(), 0);
    let proxima = |db: &mut Conexion| {
        db.exec_first::<String, _>(
            "SELECT CAST(proxima_fecha AS TEXT) FROM com_recurrencias WHERE id=?",
            (regla,),
        )
        .unwrap()
        .unwrap()
    };
    assert_eq!(proxima(db), "2024-02-29");
    db.exec_drop(
        "INSERT INTO com_facturas_programadas (id_recurrencia,fecha) VALUES (?,'2024-02-29')",
        (regla,),
    )
    .unwrap();
    assert_eq!(recurrencias::generar(db, "2024-02-29").unwrap(), 0);
    assert_eq!(proxima(db), "2024-03-31");
    assert_eq!(db.exec_first::<u64, _>(
        "SELECT COUNT(*) FROM com_facturas_programadas WHERE id_recurrencia=? AND id_documento IS NULL", (regla,),
    ).unwrap(), Some(2));
}

fn vademecum_en_postgresql(db: &mut Conexion) {
    let paquetes = b"ProductID\tNDCPackageCode\tPackageDescription\tSamplePackage\r\nABC\t12345-678-9\tCAJA\tN\r\nABC\t12345-678-8\tMUESTRA\tY\r\nVET\t12345-678-7\tCAJA\tN\r\n";
    let cabecera = "ProductID\tProductTypeName\tProprietaryName\tNonProprietaryName\tDosageFormName\tSubstanceName\tStrengthNumber\tStrengthUnit\tEndMarketingDate\n";
    let catalogo = format!(
        "{cabecera}ABC\tHUMAN OTC DRUG\tNombre CLI\tGenérico CLI\tTABLETA\tSUSTANCIA\t10\tmg\t20260101\nVET\tANIMAL DRUG\tVeterinario\tGenérico\tTABLETA\tSUSTANCIA\t10\tmg\t\n"
    );
    assert_eq!(
        vademecum::importar_tablas(db, paquetes, catalogo.as_bytes()).unwrap(),
        1
    );
    let vigente = |db: &mut Conexion| {
        db.exec_first::<(String, String, bool), _>(
        "SELECT nombre,composicion,vigente FROM amb_vademecum WHERE fuente='FDA' AND referencia='12345-678-9'", (),
    ).unwrap().unwrap()
    };
    assert_eq!(
        vigente(db),
        ("Nombre CLI".into(), "SUSTANCIA 10 mg".into(), true)
    );
    let roto = format!("{catalogo}FILA\tINVALIDA\n");
    assert!(vademecum::importar_tablas(db, paquetes, roto.as_bytes()).is_err());
    assert!(vigente(db).2);
    let nuevo = catalogo.replace("Nombre CLI", "Nombre actualizado");
    assert_eq!(
        vademecum::importar_tablas(db, paquetes, nuevo.as_bytes()).unwrap(),
        1
    );
    assert_eq!(vigente(db).0, "Nombre actualizado");
    assert_eq!(
        db.exec_first::<u64, _>("SELECT COUNT(*) FROM amb_vademecum WHERE fuente='FDA'", ())
            .unwrap(),
        Some(1)
    );
}
