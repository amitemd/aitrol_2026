use std::{collections::HashMap, fmt::Write};
use std::{sync::{LazyLock,Mutex},time::{Duration,Instant}};

use axum::{
    Router,
    extract::{Query, State, Request},
    http::{HeaderMap,StatusCode},
    response::{Response,IntoResponse},
    routing::{get,post},
};
use mysql::{Params, Value as Sql};
use serde_json::Value;

use crate::{
    modulos::panel::presentacion::cabecera_listado,
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::administracion::{self, Acceso, Error};

pub const RUTA_BITACORA: &str = "/auditoria/bitacora";
const CLAVE: &str = "auditoria.logs.index";
static NAVEGACIONES:LazyLock<Mutex<HashMap<u64,(Instant,u8)>>>=LazyLock::new(||Mutex::new(HashMap::new()));
const NIVELES: &[(&str, &str)] = &[
    ("info", "Información"),
    ("warning", "Advertencia"),
    ("error", "Error"),
];
const AMBITOS: &[(&str, &str)] = &[
    ("empresa", "Mi empresa"),
    ("todas", "Todas las empresas"),
    ("sistema", "Sistema sin empresa"),
];
const MODULOS: &[(&str, &str)] = &[
    ("dashboard", "Panel general"),
    ("ambulatorio", "Ambulatorio"),
    ("hospitalizacion", "Hospitalización"),
    ("clientes", "Clientes"),
    ("proveedores", "Proveedores"),
    ("inventarios", "Inventarios"),
    ("ventas", "Ventas"),
    ("compras", "Compras"),
    ("activos-fijos", "Activos fijos"),
    ("caja-bancos", "Caja y bancos"),
    ("contabilidad", "Contabilidad"),
    ("tributario", "Tributario"),
    ("rrhh", "Recursos humanos"),
    ("configuracion", "Configuración"),
    ("auditoria", "Auditoría"),
    ("swagger", "Documentación API"),
    ("acceso", "Acceso"),
    ("otros", "Otros"),
];

pub fn rutas() -> Router<Estado> {
    Router::new().route(RUTA_BITACORA, get(indice)).route("/auditoria/navegacion",post(navegacion))
}

async fn navegacion(State(estado):State<Estado>,request:Request)->Response{
    let headers=request.headers().clone();
    let datos=match administracion::datos(request).await{Ok(d)=>d,Err(r)=>return r};
    administracion::ejecutar(estado,headers,Acceso::Catalogo,true,move|db,s|{
        let ruta=datos["ruta"].as_str().filter(|v|!v.is_empty()&&v.len()<=100&&v.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-'|b'_'))).ok_or(Error::Campo("ruta","Selecciona un módulo válido."))?;
        let destino=crate::modulos::panel::ruta_nativa(ruta).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let opcion=s.cuenta.menu(db)?.into_iter().find(|opcion|opcion.ruta.as_deref()==Some(ruta)).ok_or(Error::Estado(StatusCode::FORBIDDEN))?;
        {let ahora=Instant::now();let mut ventanas=NAVEGACIONES.lock().map_err(|_|Error::Base)?;
            ventanas.retain(|_,(inicio,_)|ahora.duration_since(*inicio)<Duration::from_secs(60));
            let (_,cantidad)=ventanas.entry(s.cuenta.usuario.id).or_insert((ahora,0));
            if *cantidad>=90{return Ok(StatusCode::TOO_MANY_REQUESTS.into_response());}*cantidad+=1;}
        let grupo=ruta.split('.').next().unwrap_or("otros");
        let modulo=if MODULOS.iter().any(|(clave,_)|*clave==grupo){grupo}else{"otros"};
        let mut bytes=[0u8;16];getrandom::fill(&mut bytes).map_err(|_|Error::Base)?;bytes[6]=(bytes[6]&15)|64;bytes[8]=(bytes[8]&63)|128;
        let hex=bytes.iter().map(|b|format!("{b:02x}")).collect::<String>();
        let solicitud=format!("{}-{}-{}-{}-{}",&hex[..8],&hex[8..12],&hex[12..16],&hex[16..20],&hex[20..]);
        let uuid=db.sql("?","CAST(? AS UUID)");
        let ahora=db.sql("UTC_TIMESTAMP()","(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')");
        let evento=format!("Abrió el módulo {}",opcion.nombre.chars().take(150).collect::<String>());
        db.exec_drop(&format!("INSERT INTO auditoria_eventos(id_empresa,id_usuario,nivel,origen,evento,solicitud,ruta,metodo,estado_http,created_at,modulo,usuario_nombre,canal,destino) VALUES (?,?,'info','rust',?,{uuid},?,'GET',200,{ahora},?,?,'web',?)"),(s.empresa,s.cuenta.usuario.id,evento,solicitud,ruta,modulo,&s.cuenta.nombre,destino))?;
        Ok(StatusCode::NO_CONTENT.into_response())
    }).await
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(filtros): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Lectura(CLAVE),
        false,
        move |db, sesion| {
            let filtros = Filtros::validar(&filtros, sesion.cuenta.es_global())?;
            let filas = consultar(db, sesion.empresa, &filtros)?;
            let html = vista(&filas, &filtros, sesion.cuenta.es_global());
            sesion.pagina(db, "Bitácora", CLAVE, &html)
        },
    )
    .await
}

struct Filtros<'a> {
    nivel: &'a str,
    modulo: &'a str,
    ambito: &'a str,
    usuario: &'a str,
    desde: &'a str,
    hasta: &'a str,
    pagina: u32,
}

impl<'a> Filtros<'a> {
    fn validar(consulta: &'a HashMap<String, String>, global: bool) -> Result<Self, Error> {
        let texto = |campo| {
            consulta
                .get(campo)
                .map(|valor| valor.trim())
                .unwrap_or_default()
        };
        let nivel = texto("nivel");
        let modulo = texto("modulo");
        let ambito = texto("ambito");
        for (campo, valor, opciones) in [
            ("nivel", nivel, NIVELES),
            ("modulo", modulo, MODULOS),
            ("ambito", ambito, AMBITOS),
        ] {
            if !valor.is_empty() && !opciones.iter().any(|(opcion, _)| *opcion == valor) {
                return Err(Error::Campo(campo, "Selecciona un filtro válido."));
            }
        }
        let desde = texto("desde");
        let hasta = texto("hasta");
        for (campo, fecha) in [("desde", desde), ("hasta", hasta)] {
            if !fecha.is_empty()
                && (!aitrol::fiscal::fecha_iso_valida(fecha)
                    || fecha <= "1900-01-01"
                    || fecha >= "2100-01-01")
            {
                return Err(Error::Campo(campo, "Ingresa una fecha válida."));
            }
        }
        let usuario = texto("usuario");
        if usuario.chars().count() > 80 {
            return Err(Error::Campo("usuario", "Ingresa hasta 80 caracteres."));
        }
        let pagina = consulta
            .get("page")
            .map_or(Some(1), |valor| valor.parse::<u32>().ok())
            .filter(|pagina| (1..=1_000_000).contains(pagina))
            .ok_or(Error::Campo("page", "La página no es válida."))?;
        let ambito = if global && !ambito.is_empty() {
            ambito
        } else {
            "empresa"
        };
        Ok(Self {
            nivel,
            modulo,
            ambito,
            usuario,
            desde,
            hasta,
            pagina,
        })
    }
}

fn consultar(db: &mut Conexion, empresa: u64, filtros: &Filtros<'_>) -> Result<Vec<Value>, Error> {
    let mut parametros = Vec::<Sql>::new();
    let mut condiciones = vec![match filtros.ambito {
        "sistema" => "e.id_empresa IS NULL",
        "todas" => "e.id_empresa IS NOT NULL",
        _ => {
            parametros.push(empresa.into());
            "e.id_empresa = ?"
        }
    }];
    for (valor, expresion) in [
        (filtros.nivel, "e.nivel = ?"),
        (filtros.modulo, "e.modulo = ?"),
    ] {
        if !valor.is_empty() {
            condiciones.push(expresion);
            parametros.push(valor.into());
        }
    }
    if !filtros.usuario.is_empty() {
        let usuario = filtros.usuario.trim_start_matches('#');
        if let Some(id) = usuario
            .parse::<u64>()
            .ok()
            .filter(|_| usuario.len() <= 18 && usuario.bytes().all(|b| b.is_ascii_digit()))
        {
            condiciones.push("e.id_usuario = ?");
            parametros.push(id.into());
        } else {
            condiciones.push("LOWER(e.usuario_nombre) LIKE ? ESCAPE '!'");
            parametros.push(
                format!(
                    "%{}%",
                    usuario
                        .to_lowercase()
                        .replace('!', "!!")
                        .replace('%', "!%")
                        .replace('_', "!_")
                )
                .into(),
            );
        }
    }
    if !filtros.desde.is_empty() {
        condiciones.push(db.sql(
            "e.created_at >= DATE_ADD(CAST(? AS DATE), INTERVAL 5 HOUR)",
            "e.created_at >= CAST(? AS DATE) + INTERVAL '5 hours'",
        ));
        parametros.push(filtros.desde.into());
    }
    if !filtros.hasta.is_empty() {
        condiciones.push(db.sql(
            "e.created_at < DATE_ADD(CAST(? AS DATE), INTERVAL 29 HOUR)",
            "e.created_at < CAST(? AS DATE) + INTERVAL '29 hours'",
        ));
        parametros.push(filtros.hasta.into());
    }
    parametros.push(((filtros.pagina - 1) * 30).into());
    let funcion = db.sql("JSON_OBJECT", "json_build_object");
    let fecha = db.sql(
        "DATE_FORMAT(DATE_SUB(e.created_at, INTERVAL 5 HOUR), '%d/%m/%Y %H:%i:%s')",
        "to_char(e.created_at - INTERVAL '5 hours', 'DD/MM/YYYY HH24:MI:SS')",
    );
    let where_sql = condiciones.join(" AND ");
    let filas: Vec<String> = db.exec(format!("SELECT {funcion}(
        'fecha', {fecha}, 'usuario', e.usuario_nombre, 'id_usuario', e.id_usuario,
        'empresa', empresas.razon_social, 'id_empresa', e.id_empresa, 'nivel', e.nivel, 'modulo', e.modulo,
        'evento', e.evento, 'origen', e.origen, 'metodo', e.metodo, 'estado_http', e.estado_http,
        'canal', e.canal, 'destino', e.destino, 'ruta', e.ruta, 'controlador', e.controlador,
        'solicitud', e.solicitud, 'duracion_ms', e.duracion_ms, 'traza', e.traza)
        FROM auditoria_eventos e LEFT JOIN erp_empresas empresas ON empresas.id = e.id_empresa
        WHERE {where_sql} ORDER BY e.id DESC LIMIT 31 OFFSET ?"), Params::Positional(parametros))?;
    filas
        .iter()
        .map(|fila| serde_json::from_str(fila).map_err(|_| Error::Base))
        .collect()
}

fn etiqueta<'a>(valor: &'a str, opciones: &[(&str, &'a str)]) -> &'a str {
    opciones
        .iter()
        .find(|(clave, _)| *clave == valor)
        .map_or(valor, |(_, etiqueta)| *etiqueta)
}

fn vista(filas: &[Value], filtros: &Filtros<'_>, global: bool) -> String {
    let mut html = cabecera_listado("Bitácora", "Actividad de usuarios y registros de aplicación", "bi-shield-check", "");
    write!(html, r#"<section class="card clientes-directorio"><div class="card-header bg-body p-3">
        <form method="get" action="{RUTA_BITACORA}" class="row gx-3 gy-2 align-items-end">"#).unwrap();
    selector(
        &mut html,
        "nivel",
        "Nivel",
        "Todos los niveles",
        filtros.nivel,
        NIVELES,
    );
    if global {
        selector(&mut html, "ambito", "Ámbito", "", filtros.ambito, AMBITOS);
    }
    selector(
        &mut html,
        "modulo",
        "Módulo",
        "Todos los módulos",
        filtros.modulo,
        MODULOS,
    );
    write!(html, r#"<label class="col-12 col-sm-6 col-md-4 col-xxl"><span class="form-label d-block mb-1">Usuario</span><input class="form-control" name="usuario" maxlength="80" placeholder="Nombre o ID" value="{}"></label>
        <label class="col-6 col-md-4 col-xxl"><span class="form-label d-block mb-1">Desde</span><input class="form-control" name="desde" type="date" value="{}"></label>
        <label class="col-6 col-md-4 col-xxl"><span class="form-label d-block mb-1">Hasta</span><input class="form-control" name="hasta" type="date" value="{}"></label>
        <div class="col-12 col-sm-auto"><button class="btn btn-outline-primary"><i class="bi bi-funnel me-1" aria-hidden="true"></i>Filtrar</button></div></form></div>
        <div class="table-responsive" role="region" tabindex="0" aria-label="Eventos de la bitácora"><table class="table table-hover align-middle mb-0">
        <thead class="clientes-tabla-cabecera"><tr><th scope="col" class="ps-3 text-nowrap">Fecha y hora</th><th scope="col">Usuario</th>
        <th scope="col">Nivel</th><th scope="col">Módulo</th><th scope="col">Actividad</th><th scope="col" class="pe-3">Detalle</th></tr></thead><tbody>"#, e(filtros.usuario), e(filtros.desde), e(filtros.hasta)).unwrap();
    for fila in filas.iter().take(30) {
        evento(&mut html, fila, filtros.ambito == "todas");
    }
    if filas.is_empty() {
        html.push_str(
            r#"<tr><td colspan="6" class="clientes-vacio text-center text-body-secondary">No hay eventos para este filtro.</td></tr>"#,
        );
    }
    html.push_str("</tbody></table></div>");
    if filtros.pagina > 1 || filas.len() > 30 {
        html.push_str(r#"<form method="get" class="card-footer d-flex flex-wrap gap-2 align-items-center">"#);
        for (campo, valor) in [
            ("nivel", filtros.nivel),
            ("modulo", filtros.modulo),
            ("ambito", filtros.ambito),
            ("usuario", filtros.usuario),
            ("desde", filtros.desde),
            ("hasta", filtros.hasta),
        ] {
            write!(
                html,
                r#"<input name="{campo}" type="hidden" value="{}">"#,
                e(valor)
            )
            .unwrap();
        }
        if filtros.pagina > 1 {
            write!(html, r#"<button name="page" value="{}" class="btn btn-outline-secondary">Anterior</button>"#, filtros.pagina - 1).unwrap();
        }
        write!(html, "<span>Página {}</span>", filtros.pagina).unwrap();
        if filas.len() > 30 && filtros.pagina < 1_000_000 {
            write!(html, r#"<button name="page" value="{}" class="btn btn-outline-secondary">Siguiente</button>"#, filtros.pagina + 1).unwrap();
        }
        html.push_str("</form>");
    }
    html.push_str("</section>");
    html
}

fn selector(
    html: &mut String,
    campo: &str,
    titulo: &str,
    vacio: &str,
    actual: &str,
    opciones: &[(&str, &str)],
) {
    write!(
        html,
        r#"<label class="col-12 col-sm-6 col-md-4 col-xxl"><span class="form-label d-block mb-1">{titulo}</span><select class="form-select" name="{campo}">"#
    )
    .unwrap();
    if !vacio.is_empty() {
        write!(html, r#"<option value="">{vacio}</option>"#).unwrap();
    }
    for (valor, etiqueta) in opciones {
        let seleccionado = if *valor == actual { " selected" } else { "" };
        write!(
            html,
            r#"<option value="{valor}"{seleccionado}>{etiqueta}</option>"#
        )
        .unwrap();
    }
    html.push_str("</select></label>");
}

fn evento(html: &mut String, fila: &Value, todas: bool) {
    let texto = |campo: &str| fila[campo].as_str().unwrap_or_default();
    let referencia_usuario = fila["id_usuario"]
        .as_u64()
        .map_or_else(|| "Sistema".to_string(), |id| format!("#{id}"));
    let usuario = fila["usuario"].as_str().unwrap_or(&referencia_usuario);
    let nivel = texto("nivel");
    let clase = match nivel {
        "warning" => "warning",
        "error" => "danger",
        _ => "info",
    };
    let origen = if texto("origen") == "http" {
        format!(
            "{} · HTTP {}",
            texto("metodo"),
            fila["estado_http"].as_u64().unwrap_or_default()
        )
    } else {
        "Registro de aplicación".into()
    };
    let ruta = texto("ruta")
        .strip_prefix("api.v")
        .and_then(|resto| resto.split_once('.').map(|(_, ruta)| ruta))
        .unwrap_or(texto("ruta"));
    let modulo = fila["modulo"].as_str().unwrap_or_else(|| {
        match ruta.split('.').next().unwrap_or_default() {
            "empresa" | "usuarios" => "configuracion",
            "login" | "logout" | "password" => "acceso",
            otro => otro,
        }
    });
    let modulo = MODULOS
        .iter()
        .find(|(clave, _)| *clave == modulo)
        .map_or("Otros", |(_, nombre)| *nombre);
    write!(
        html,
        r#"<tr><td class="ps-3 text-nowrap clientes-identificacion">{}</td><td>{}"#,
        e(texto("fecha")),
        e(usuario)
    )
    .unwrap();
    if todas {
        let empresa = fila["id_empresa"]
            .as_u64()
            .map(|id| format!("#{id}"))
            .unwrap_or_default();
        write!(
            html,
            r#"<div class="small text-body-secondary">{}</div>"#,
            e(fila["empresa"].as_str().unwrap_or(&empresa))
        )
        .unwrap();
    }
    write!(html, r#"</td><td><span class="badge text-{clase}-emphasis bg-{clase}-subtle">{}</span></td>
        <td>{modulo}</td><td class="text-break"><strong>{}</strong><div class="small text-body-secondary">{}</div>
        <div class="small font-monospace text-body-secondary">{}</div></td><td class="pe-3"><details class="small"><summary class="text-primary-emphasis text-nowrap">Ver detalle</summary><dl class="mt-2 mb-0">"#,
        e(etiqueta(nivel, NIVELES)), e(texto("evento")), e(&origen), e(texto("destino"))).unwrap();
    for (campo, titulo) in [
        ("ruta", "Ruta"),
        ("controlador", "Controlador"),
        ("solicitud", "Solicitud"),
        ("canal", "Canal"),
    ] {
        if !texto(campo).is_empty() {
            write!(
                html,
                r#"<dt>{titulo}</dt><dd class="text-break">{}</dd>"#,
                e(texto(campo))
            )
            .unwrap();
        }
    }
    let traza = fila["traza"]
        .as_str()
        .and_then(|traza| serde_json::from_str::<Value>(traza).ok());
    let traza = traza.as_ref().unwrap_or(&fila["traza"]);
    if let Some(ms) = fila["duracion_ms"].as_u64() {
        write!(
            html,
            "<dt>Duración</dt><dd>{ms} ms · {} consultas</dd>",
            traza["consultas"].as_u64().unwrap_or_default()
        )
        .unwrap();
    }
    if let Some(referencias) = traza["referencias"].as_object() {
        for (campo, id) in referencias {
            let id = id
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| id.to_string());
            write!(html, "<dt>{}</dt><dd>#{}</dd>", e(campo), e(&id)).unwrap();
        }
    }
    html.push_str("</dl>");
    if let Some(pasos) = traza["pasos"].as_array().filter(|pasos| !pasos.is_empty()) {
        html.push_str("<p>Capas observadas durante la ejecución</p><ol>");
        for paso in pasos {
            write!(
                html,
                "<li>{} · {}</li>",
                e(paso["tipo"].as_str().unwrap_or_default()),
                e(paso["nombre"].as_str().unwrap_or_default())
            )
            .unwrap();
        }
        html.push_str("</ol>");
    }
    if traza["limitada"].as_bool() == Some(true) {
        html.push_str("<p>La traza alcanzó el límite de captura.</p>");
    }
    html.push_str("</details></td></tr>");
}
