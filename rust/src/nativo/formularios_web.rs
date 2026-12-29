//! Adaptador local de Laravel. No escucha en red, no comparte cookies y sólo
//! monta las rutas del diseñador. La conexión y la identidad llegan por stdin.
use super::*;
use axum::{
    ServiceExt,
    body::{Body, to_bytes},
};
use serde_json::Value;
use std::{convert::Infallible, io::Read};

#[tokio::main(flavor = "current_thread")]
pub(crate) async fn ejecutar() -> Result<(), Box<dyn std::error::Error>> {
    let entrada: Value = serde_json::from_reader(io::stdin().lock().take(5 * 1024 * 1024))?;
    let db = &entrada["conexion"];
    let valores = [
        "DB_CONNECTION",
        "DB_HOST",
        "DB_PORT",
        "DB_DATABASE",
        "DB_USERNAME",
        "DB_PASSWORD",
        "DB_SSLMODE",
    ]
    .into_iter()
    .filter_map(|k| db[k].as_str().map(|v| (k.to_string(), v.to_string())))
    .collect();
    let base = configurar_base(&valores)?;
    let cifrado = crate::modulos::clinica::cifrado::CifradoClinico::nuevo(
        entrada["clave"].as_str().unwrap_or_default(),
        entrada["anteriores"].as_str().unwrap_or_default(),
    )
    .map_err(|_| io::Error::other("Configuración de cifrado inválida"))?;
    let salida = procesar(base, Arc::new(cifrado), &entrada).await?;
    serde_json::to_writer(io::stdout().lock(), &salida)?;
    Ok(())
}

async fn atender<S>(mut servicio: S, peticion: Request) -> Response
where
    S: ServiceExt<Request, Response = Response, Error = Infallible>,
{
    std::future::poll_fn(|cx| servicio.poll_ready(cx))
        .await
        .unwrap();
    servicio.call(peticion).await.unwrap()
}

pub(super) async fn procesar(
    base: Base,
    cifrado: Arc<crate::modulos::clinica::cifrado::CifradoClinico>,
    entrada: &Value,
) -> io::Result<Value> {
    let invalido = || io::Error::other("Petición de formularios inválida");
    let usuario = entrada["usuario"]
        .as_u64()
        .filter(|id| *id > 0)
        .ok_or_else(invalido)?;
    let empresa = entrada["empresa"]
        .as_u64()
        .filter(|id| *id > 0)
        .ok_or_else(invalido)?;
    let ruta: Uri = entrada["ruta"]
        .as_str()
        .ok_or_else(invalido)?
        .parse()
        .map_err(|_| invalido())?;
    if ruta.authority().is_some() || ruta.scheme().is_some() {
        return Err(invalido());
    }
    let metodo = match entrada["metodo"].as_str() {
        Some(m @ ("GET" | "POST")) => m,
        _ => return Err(invalido()),
    };
    let proyecto = std::env::current_dir()?;
    let estado = Estado {
        base,
        empresa_formularios: Some(empresa),
        piloto: Default::default(),
        cartera: [false; 2],
        fiscal: crate::modulos::comercial::venta::Fiscal {
            ambiente: 1,
            inicio: 1,
        },
        sri_envio_produccion: false,
        sri_envio_pruebas: false,
        #[cfg(test)]
        sri_simulado: None,
        inicio_retencion: 1,
        inicio_liquidacion: 1,
        inicio_guia_remision: 1,
        archivos_privados: proyecto.join("storage/app/private"),
        raiz_proyecto: proyecto.clone(),
        cifrado_clinico: Some(cifrado),
        mantenimiento: configuracion::mantenimiento::Configuracion::leer(&proyecto),
        vicky: crate::modulos::vicky::Configuracion::leer(&proyecto, &|_| String::new()),
        correo: Default::default(),
        registro: Default::default(),
        infraestructura_http: Default::default(),
        host: "formularios.local".into(),
        origen: "http://formularios.local".into(),
        origenes_adicionales: Default::default(),
        cookie: "aitrol_local".into(),
        hash_anonimo: "".into(),
        memoria: Arc::new(Mutex::new(Memoria::default())),
        verificaciones: Arc::new(Semaphore::new(1)),
    };
    // La sesión vive una sola petición. El router vuelve a consultar los permisos
    // y la empresa del usuario antes de leer cualquier documento.
    let inicio = emitir_sesion(&estado, &HeaderMap::new(), usuario, false);
    let cookie = inicio
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.split(';').next())
        .ok_or_else(invalido)?;
    let peticion = Request::builder()
        .method(metodo)
        .uri(ruta)
        .header(header::HOST, &estado.host)
        .header(header::ORIGIN, &estado.origen)
        .header(header::COOKIE, cookie)
        .header(
            header::ACCEPT,
            if entrada["json"] == true {
                "application/json"
            } else {
                "text/html"
            },
        )
        .header(
            header::CONTENT_TYPE,
            if entrada["entrada_json"] == true {
                "application/json"
            } else {
                "application/x-www-form-urlencoded"
            },
        )
        .body(Body::from(
            entrada["cuerpo"].as_str().unwrap_or("").to_owned(),
        ))
        .map_err(|_| invalido())?;
    let router: Router = configuracion::formularios::rutas().with_state(estado);
    let respuesta = atender(router, peticion).await;
    let (partes, cuerpo) = respuesta.into_parts();
    let bytes = to_bytes(cuerpo, 12 * 1024 * 1024)
        .await
        .map_err(|_| invalido())?;
    let cabecera = |k| partes.headers.get(k).and_then(|h| h.to_str().ok());
    Ok(json!({
        "estado":partes.status.as_u16(),
        "destino":cabecera(header::LOCATION),
        "tipo":cabecera(header::CONTENT_TYPE),
        "contenido":std::str::from_utf8(&bytes).map_err(|_| invalido())?
    }))
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requiere PostgreSQL descartable aitrol_pruebas"]
async fn diseno_publicado_y_borrador_desde_laravel_en_postgresql() {
    use crate::modulos::empresas::insertar_id;
    let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
    let valores: HashMap<_, _> = dotenvy::from_path_iter(perfil)
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(valores["DB_HOST"], "127.0.0.1");
    assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
    let base = configurar_base(&valores).unwrap();
    let mut db = Conexion::abrir(base.clone()).unwrap();
    let empresa=insertar_id(&mut db,"INSERT INTO erp_empresas (ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Prueba de formularios',FALSE)",(format!("9{:012}",std::process::id()),)).unwrap();
    let usuario=insertar_id(&mut db,"INSERT INTO users (id_empresa,name,email,is_admin,password) VALUES (?,'Prueba',?,TRUE,'sesion sintetica')",(empresa,format!("fd-{empresa}@example.invalid"))).unwrap();
    let clave = Arc::new(
        crate::modulos::clinica::cifrado::CifradoClinico::nuevo(&"P".repeat(32), "").unwrap(),
    );
    let diseno = configuracion::formularios::DISENO;
    let pedir = async |ruta: &str, cuerpo: Value, codigo: u16| {
        let entrada = json!({"usuario":usuario,"empresa":empresa,"metodo":if cuerpo.is_null() {"GET"} else {"POST"},
            "ruta":ruta,"entrada_json":true,"cuerpo":cuerpo.to_string()});
        let resultado = procesar(base.clone(), clave.clone(), &entrada)
            .await
            .unwrap();
        assert_eq!(
            resultado["estado"],
            codigo,
            "{ruta} {}",
            resultado["contenido"]
                .as_str()
                .unwrap()
                .chars()
                .take(160)
                .collect::<String>()
        );
        resultado["contenido"].as_str().unwrap().to_owned()
    };
    pedir(diseno, Value::Null, 403).await;
    let rol = insertar_id(
        &mut db,
        "INSERT INTO roles (id_empresa,nombre) VALUES (?,'Sistemas')",
        (empresa,),
    )
    .unwrap();
    db.exec_drop(
        "INSERT INTO rol_usuario (id_empresa,id_usuario,id_rol) VALUES (?,?,?)",
        (empresa, usuario, rol),
    )
    .unwrap();
    let lista = pedir(diseno, Value::Null, 200).await;
    assert!(
        lista.contains("008 · Emergencia")
            && lista.contains("plantilla=crear_producto")
            && lista.contains("plantilla=clientes.create")
    );
    let filtrada = pedir(&format!("{diseno}?q=008&tipo=clinico"), Value::Null, 200).await;
    assert!(filtrada.contains("/msp/modelos/008") && !filtrada.contains("/msp/modelos/005"));
    assert!(
        pedir(
            &format!("{diseno}/crear?plantilla=crear_producto"),
            Value::Null,
            200
        )
        .await
        .contains("productos.nombre")
    );
    pedir(
        &format!("{diseno}/crear?plantilla=inexistente"),
        Value::Null,
        404,
    )
    .await;
    let nuevo = json!({"titulo":"Publicado original","lienzo":{"elementos":[{"tipo":"texto","etiqueta":"Área"}]}});
    pedir(diseno, nuevo.clone(), 303).await;
    let id: u64 = db
        .exec_first(
            "SELECT id FROM formularios_dinamicos WHERE id_empresa=?",
            (empresa,),
        )
        .unwrap()
        .unwrap();
    let editor = format!("{diseno}/{id}");
    assert!(
        pedir(&format!("{editor}/editar"), Value::Null, 200)
            .await
            .contains("data-formulario-visual")
    );
    pedir(
        &format!("{editor}/sandbox"),
        json!({"revision":1,"respuestas":["Prueba"]}),
        303,
    )
    .await;
    pedir(&format!("{editor}/publicar"), json!({"revision":1}), 303).await;
    let mut cambio = nuevo;
    cambio["titulo"] = json!("Borrador posterior");
    cambio["revision"] = json!(1);
    pedir(&editor, cambio.clone(), 303).await;
    pedir(&editor, cambio, 409).await;
    let filtrada = pedir(
        &format!("{diseno}?q=original&estado=publicado"),
        Value::Null,
        200,
    )
    .await;
    assert!(
        filtrada.contains("Borrador posterior")
            && filtrada.contains("Publicado original")
            && filtrada.contains("Versión 1")
    );
    let vigente = pedir("/formularios-dinamicos", Value::Null, 200).await;
    assert!(vigente.contains("Publicado original") && !vigente.contains("Borrador posterior"));
    let ajeno = procesar(
        base.clone(),
        clave.clone(),
        &json!({"usuario":usuario,"empresa":empresa+1,"metodo":"GET","ruta":diseno}),
    )
    .await
    .unwrap();
    assert_eq!(ajeno["estado"], 403);
    pedir("/configuraciones/usuarios", Value::Null, 404).await;
}
