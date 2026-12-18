use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::persistencia::{Conexion, Consulta};

fn usuario(db: &mut Conexion, empresa: u64, nombre: &str, admin: bool) -> u64 {
    db.exec_first(
        "INSERT INTO users (id_empresa,name,email,password,is_admin)
         VALUES (?,?,?,'sesión de prueba',?) RETURNING id",
        (
            empresa,
            nombre,
            format!("{nombre}-{empresa}@example.invalid"),
            admin,
        ),
    )
    .unwrap()
    .unwrap()
}

fn token(db: &mut Conexion, empresa: u64, usuario: u64, alcance: &str, secreto: &str) -> String {
    let secreto = format!("{secreto}-{empresa}-{usuario}");
    let huella = format!("{:x}", Sha256::digest(secreto.as_bytes()));
    let id: u64 = db.exec_first(
        "INSERT INTO personal_access_tokens (id_empresa,tokenable_type,tokenable_id,name,token,abilities)
         VALUES (?,?,?,'Prueba de operaciones contables',?,?) RETURNING id",
        (empresa, r"App\Models\User", usuario, huella, json!([alcance]).to_string()),
    ).unwrap().unwrap();
    format!("{id}|{secreto}")
}

pub(super) fn operaciones(
    db: &mut Conexion,
    pedir: &impl Fn(&str, &str, &str, &str, u16) -> String,
    empresa: u64,
    ajena: u64,
) {
    let actor = usuario(db, empresa, "api-contable", true);
    let operador = usuario(db, empresa, "api-operador", false);
    let otro_actor = usuario(db, ajena, "api-ajeno", true);
    let lectura = token(
        db,
        empresa,
        actor,
        "contabilidad:leer",
        "pruebas-operaciones-solo-leer",
    );
    let escritura = token(
        db,
        empresa,
        actor,
        "contabilidad:escribir",
        "pruebas-operaciones-solo-escribir",
    );
    let limitado = token(
        db,
        empresa,
        operador,
        "contabilidad:escribir",
        "pruebas-operaciones-limitadas",
    );
    let externo = token(db, ajena, otro_actor, "*", "pruebas-operaciones-externas");
    let raiz = "/api/v1/contabilidad";
    let cuentas = format!("{raiz}/cuentas");
    let centros = format!("{raiz}/centros-costos");
    let periodos = format!("{raiz}/periodos");
    let asientos = format!("{raiz}/asientos");
    let integracion = format!("{raiz}/integraciones");
    let peticion = |metodo: &str, ruta: &str, token: &str, cuerpo: &Value, estado: u16| {
        let cuerpo = if cuerpo.is_null() {
            String::new()
        } else {
            cuerpo.to_string()
        };
        let respuesta = pedir(metodo, ruta, token, &cuerpo, estado);
        let (cabeceras, json) = respuesta.split_once("\r\n\r\n").unwrap();
        assert!(cabeceras.contains("cache-control: private, no-store"));
        (
            cabeceras.to_owned(),
            serde_json::from_str::<Value>(json).unwrap(),
        )
    };
    let obtener = |ruta: &str| peticion("GET", ruta, &lectura, &Value::Null, 200).1;
    let id = |datos: &Value| datos["data"]["id"].as_u64().unwrap();
    let cuenta_id = |db: &mut Conexion, codigo| {
        db.exec_first::<u64, _>(
            "SELECT id FROM co_cuentas WHERE id_empresa=? AND codigo=?",
            (empresa, codigo),
        )
        .unwrap()
        .unwrap()
    };
    let padre = cuenta_id(db, "AC.10");
    let patrimonio = cuenta_id(db, "M.02");
    let ingreso = cuenta_id(db, "4.01");
    let mut datos = json!({"id_padre":padre,"codigo":"api-efectivo","nombre":"Efectivo desde API","efectivo":true,"id_empresa":ajena});
    peticion("POST", &cuentas, &lectura, &datos, 403);
    peticion("GET", &cuentas, &escritura, &Value::Null, 403);
    peticion("POST", &cuentas, &externo, &datos, 404);
    let (cabeceras, cuenta) = peticion("POST", &cuentas, &escritura, &datos, 201);
    let efectivo = id(&cuenta);
    let cuenta_ruta = format!("{cuentas}/{efectivo}");
    assert!(cabeceras.contains(&format!("location: http://127.0.0.1:8083{cuenta_ruta}")));
    assert_eq!(cuenta["data"]["id_empresa"], empresa);
    assert_eq!(cuenta["data"]["codigo_padre"], "AC.10");
    assert_eq!(cuenta["data"]["efectivo"], true);
    assert_eq!(cuenta["data"]["id_usuario_creacion"], actor);
    let lista = obtener(&format!("{cuentas}?q=efectivo%20desde%20API&per_page=1"));
    assert_eq!(lista["total"], 1);
    assert!(
        lista["first_page_url"]
            .as_str()
            .unwrap()
            .contains("q=efectivo%20desde%20API")
    );
    assert_eq!(obtener(&cuenta_ruta)["data"]["codigo"], "API-EFECTIVO");
    peticion("GET", &cuenta_ruta, &externo, &Value::Null, 404);
    datos["codigo"] = Value::Null;
    let (_, error) = peticion("POST", &cuentas, &escritura, &datos, 422);
    assert!(error["errors"]["codigo"].is_array());
    datos = json!({"codigo":"api-efectivo","nombre":"Efectivo API editado","activo":true});
    let (_, editada) = peticion("PUT", &cuenta_ruta, &escritura, &datos, 200);
    assert_eq!(editada["data"]["nombre"], "Efectivo API editado");
    assert_eq!(editada["data"]["id_usuario_modificacion"], actor);
    peticion(
        "PUT",
        &format!("{cuentas}/{padre}"),
        &escritura,
        &datos,
        403,
    );

    let permiso: u64 = db.exec_first(
        "INSERT INTO permisos (id_empresa,opcion,accion) VALUES (?,'contabilidad.centros-costos.index','escribir')
         ON CONFLICT (id_empresa,opcion,accion) DO UPDATE SET accion=EXCLUDED.accion RETURNING id", (empresa,),
    ).unwrap().unwrap();
    db.exec_drop("INSERT INTO permiso_usuario (id_empresa,id_usuario,id_permiso,permitido) VALUES (?,?,?,TRUE)",
        (empresa, operador, permiso)).unwrap();
    let datos = json!({"codigo":"api-centro","nombre":"Centro desde API","descripcion":"Descripción inicial"});
    let (_, centro) = peticion("POST", &centros, &limitado, &datos, 201);
    let centro = id(&centro);
    let (_, error) = peticion("POST", &centros, &escritura, &datos, 422);
    assert!(error["errors"]["codigo"].is_array());
    assert_eq!(obtener(&format!("{centros}?q=API-CENTRO"))["total"], 1);
    let centro_ruta = format!("{centros}/{centro}");
    assert_eq!(
        obtener(&centro_ruta)["data"]["id_usuario_creacion"],
        operador
    );
    let datos = json!({"codigo":"api-centro","nombre":"Centro API editado","activo":true});
    peticion("PUT", &centro_ruta, &limitado, &datos, 403);
    peticion("PUT", &centro_ruta, &externo, &datos, 404);
    let (_, editado) = peticion("PUT", &centro_ruta, &escritura, &datos, 200);
    assert_eq!(editado["data"]["descripcion"], "Descripción inicial");

    let datos = json!({"nombre":"Período API","desde":"2022-01-01","hasta":"2022-12-31"});
    let (_, periodo) = peticion("POST", &periodos, &escritura, &datos, 201);
    let periodo = id(&periodo);
    peticion("POST", &periodos, &escritura, &datos, 409);
    assert_eq!(
        obtener(&format!("{periodos}?q=Per%C3%ADodo%20API"))["total"],
        1
    );
    let periodo_ruta = format!("{periodos}/{periodo}");
    assert_eq!(obtener(&periodo_ruta)["data"]["desde"], "2022-01-01");

    let datos = json!({"fecha":"2022-05-10","concepto":"Asiento API","flujo":"financiacion",
    "clave_operacion":"d20888d0-72d4-4d8f-9df8-700000000001","lineas":[
        {"id_cuenta":efectivo,"id_centro_costo":centro,"debe":"27.54"},
        {"id_cuenta":patrimonio,"haber":"27.54","movimiento_patrimonio":"aporte"}
    ]});
    let mut invalido = datos.clone();
    invalido["lineas"][0]["debe"] = json!("27.53");
    peticion("POST", &asientos, &escritura, &invalido, 422);
    let ajeno: u64 = db
        .exec_first(
            "SELECT id FROM co_centros_costos WHERE id_empresa=? AND codigo='DEMO'",
            (ajena,),
        )
        .unwrap()
        .unwrap();
    invalido = datos.clone();
    invalido["lineas"][0]["id_centro_costo"] = json!(ajeno);
    let (_, error) = peticion("POST", &asientos, &escritura, &invalido, 422);
    assert!(error["errors"]["lineas.0.id_centro_costo"].is_array());
    let (cabeceras, asiento) = peticion("POST", &asientos, &escritura, &datos, 201);
    let asiento_id = id(&asiento);
    let asiento_ruta = format!("{asientos}/{asiento_id}");
    assert!(cabeceras.contains(&asiento_ruta));
    assert_eq!(asiento["data"]["total"], "27.54");
    assert_eq!(asiento["data"]["id_periodo"], periodo);
    assert_eq!(asiento["data"]["lineas"][0]["centro_codigo"], "API-CENTRO");
    assert!(asiento["data"].get("huella").is_none());
    let (_, repetido) = peticion("POST", &asientos, &escritura, &datos, 200);
    assert_eq!(id(&repetido), asiento_id);
    let lista = obtener(&format!("{asientos}?periodo=2022&per_page=1"));
    assert_eq!(lista["total"], 1);
    assert!(
        lista["first_page_url"]
            .as_str()
            .unwrap()
            .contains("periodo=2022")
    );
    assert_eq!(obtener(&format!("{asientos}?periodo=2021"))["total"], 0);
    assert_eq!(id(&obtener(&asiento_ruta)), asiento_id);
    let reversar = json!({"fecha":"2022-05-11","motivo":"Reversión API"});
    let (_, reversa) = peticion(
        "POST",
        &format!("{asiento_ruta}/revertir"),
        &escritura,
        &reversar,
        200,
    );
    assert_eq!(reversa["data"]["id_reversa_de"], asiento_id);
    assert_eq!(reversa["data"]["lineas"][0]["debe"], "0.00");
    assert_eq!(reversa["data"]["lineas"][0]["haber"], "27.54");
    assert_eq!(reversa["data"]["lineas"][0]["id_centro_costo"], centro);
    assert_eq!(obtener(&asiento_ruta)["data"]["id_reversion"], id(&reversa));
    peticion(
        "POST",
        &format!("{asiento_ruta}/revertir"),
        &escritura,
        &reversar,
        409,
    );
    let (_, cerrado) = peticion(
        "POST",
        &format!("{periodo_ruta}/cerrar"),
        &escritura,
        &json!({"motivo":"Cierre por API"}),
        200,
    );
    assert_eq!(cerrado["data"]["motivo_cierre"], "Cierre por API");
    let mut nuevo = datos;
    nuevo["clave_operacion"] = Value::Null;
    peticion("POST", &asientos, &escritura, &nuevo, 409);
    assert_eq!(obtener(&format!("{asientos}?periodo=2022"))["total"], 2);

    assert!(obtener(&integracion)["data"]["reglas"]["clientes"].is_u64());
    let (_, error) = peticion(
        "PUT",
        &integracion,
        &escritura,
        &json!({"activa":false,"reglas":{"ventas":efectivo}}),
        422,
    );
    assert!(error["errors"]["reglas.ventas"].is_array());
    let (_, guardada) = peticion(
        "PUT",
        &integracion,
        &escritura,
        &json!({"activa":true,"fecha_inicio":"2022-01-01","reglas":{"ventas":ingreso}}),
        200,
    );
    assert_eq!(guardada["data"]["reglas"]["ventas"], ingreso);
    assert_eq!(guardada["data"]["tesoreria"], json!([]));
    assert_eq!(obtener(&integracion), guardada);
    assert_eq!(
        db.exec_first::<u64, _>(
            "SELECT id_usuario_modificacion FROM co_integraciones WHERE id_empresa=?",
            (empresa,)
        )
        .unwrap(),
        Some(actor)
    );
}
