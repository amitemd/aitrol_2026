use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{tokens::Operacion, *};
use crate::persistencia::Consulta;

fn argumentos(valores: &[&str]) -> Vec<String> {
    valores.iter().map(|valor| (*valor).into()).collect()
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
