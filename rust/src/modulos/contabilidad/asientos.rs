use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use mysql::{Params, Value as Sql};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    balance::fecha_corte, descripcion, filtro, opciones_cuentas, patron, transaccion_empresa,
    validar_id,
};
use crate::{
    modulos::{
        comercial::{compra::numero, http::formulario_a_documento},
        configuracion::{
            administracion::{self, Acceso, Error, Sesion, entero, opcional},
            importaciones::{identificador, uuid_valido},
        },
        empresas::insertar_id,
    },
    nativo::{Estado, datos_web},
    persistencia::{Conexion, Consulta},
};

mod api_http;
mod vista;

pub const RUTA_ASIENTOS: &str = "/contabilidad/asientos";
const CLAVE: &str = "contabilidad.asientos.index";
const TITULO: &str = "Asientos contables";
const FLUJOS: &[(&str, &str)] = &[
    ("operacion", "Operación"),
    ("inversion", "Inversión"),
    ("financiacion", "Financiación"),
    ("apertura", "Saldos iniciales"),
    ("traslado", "Traslado interno"),
];
const PATRIMONIO: &[(&str, &str)] = &[
    ("aporte", "Aportes"),
    ("retiro", "Retiros"),
    ("distribucion", "Distribuciones"),
    ("traspaso_resultado", "Traspaso de resultados"),
    ("apertura", "Saldos iniciales"),
    ("otro", "Otros movimientos"),
];

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route(RUTA_ASIENTOS, get(indice).post(guardar))
        .route("/contabilidad/asientos/crear", get(crear))
        .route("/contabilidad/asientos/opciones/cuentas", get(opciones))
        .route("/contabilidad/asientos/{registro}", get(detalle))
        .route(
            "/contabilidad/asientos/{registro}/revertir",
            get(formulario_reversion).post(revertir),
        )
        .route(
            "/api/v1/contabilidad/asientos",
            get(api_http::indice).post(api_http::guardar),
        )
        .route(
            "/api/v1/contabilidad/asientos/{registro}",
            get(api_http::detalle),
        )
        .route(
            "/api/v1/contabilidad/asientos/{registro}/revertir",
            post(api_http::revertir),
        )
        .layer(DefaultBodyLimit::max(192 * 1024))
}

#[derive(Debug)]
struct Cabecera<'a> {
    fecha: &'a str,
    concepto: &'a str,
    referencia: Option<&'a str>,
    flujo: Option<&'a str>,
}

#[derive(Debug)]
struct Partida {
    cuenta: u64,
    debe: u64,
    haber: u64,
    detalle: Option<String>,
    patrimonio: Option<String>,
    centro: Option<u64>,
}

type FilaAsiento = (
    u64,
    u64,
    String,
    String,
    Option<String>,
    u64,
    String,
    Option<String>,
    Option<u64>,
    Option<u64>,
    Option<String>,
    Option<u64>,
);
type FilaPartida = (
    u64,
    u64,
    u64,
    Option<String>,
    Option<String>,
    Option<u64>,
    String,
    String,
    Option<String>,
);

struct Asiento {
    id: u64,
    numero: u64,
    fecha: String,
    concepto: String,
    referencia: Option<String>,
    total: u64,
    periodo: String,
    origen: Option<String>,
    reversa_de: Option<u64>,
    reversion: Option<u64>,
    flujo: Option<String>,
    origen_id: Option<u64>,
}

impl From<FilaAsiento> for Asiento {
    fn from(
        (
            id,
            numero,
            fecha,
            concepto,
            referencia,
            total,
            periodo,
            origen,
            reversa_de,
            reversion,
            flujo,
            origen_id,
        ): FilaAsiento,
    ) -> Self {
        Self {
            id,
            numero,
            fecha,
            concepto,
            referencia,
            total,
            periodo,
            origen,
            reversa_de,
            reversion,
            flujo,
            origen_id,
        }
    }
}

impl Asiento {
    fn permitir_reversion(&self) -> Result<(), Error> {
        if self.origen.is_some() {
            return Err(Error::Conflicto(
                "Revierte la operación desde su módulo de origen.",
            ));
        }
        if self.reversa_de.is_some() || self.reversion.is_some() {
            return Err(Error::Conflicto(
                "El asiento ya fue revertido o es una reversión.",
            ));
        }
        Ok(())
    }
}

const ASIENTOS: &str = "FROM co_asientos a
    JOIN co_periodos p ON p.id_empresa=a.id_empresa AND p.id=a.id_periodo
    LEFT JOIN co_asientos r ON r.id_empresa=a.id_empresa AND r.id_reversa_de=a.id
    WHERE a.id_empresa = ?";

fn consulta_asientos(db: &Conexion) -> String {
    let texto = db.sql("CHAR", "TEXT");
    format!("SELECT a.id,a.numero,CAST(a.fecha AS {texto}),a.concepto,a.referencia,a.total,p.nombre,a.origen,
        a.id_reversa_de,r.id,a.flujo,a.id_origen {ASIENTOS}")
}

fn asiento(db: &mut Conexion, empresa: u64, id: u64) -> Result<Asiento, Error> {
    validar_id(id).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    db.exec_first::<FilaAsiento, _>(
        format!("{} AND a.id = ?", consulta_asientos(db)),
        (empresa, id),
    )?
    .map(Asiento::from)
    .ok_or(Error::Estado(StatusCode::NOT_FOUND))
}

fn partidas(db: &mut Conexion, empresa: u64, id: u64) -> Result<Vec<FilaPartida>, Error> {
    Ok(db.exec(
        "SELECT l.id_cuenta,l.debe,l.haber,l.detalle,l.movimiento_patrimonio,l.id_centro_costo,c.codigo,c.nombre,
        CONCAT(cc.codigo,' · ',cc.nombre) FROM co_lineas l
        JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta
        LEFT JOIN co_centros_costos cc ON cc.id_empresa=l.id_empresa AND cc.id=l.id_centro_costo
        WHERE l.id_empresa=? AND l.id_asiento=? ORDER BY l.id", (empresa,id))?)
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE, "leer"),
        false,
        move |db, sesion| {
            let (q, pagina, limite) = filtro(&q)?;
            let periodo = sesion.periodo(db)?;
            let desde = format!("{periodo:04}-01-01");
            let hasta = format!("{:04}-01-01", periodo + 1);
            let buscar = patron(q);
            let registros = db.exec::<FilaAsiento, _>(
                format!(
                    "{} AND a.fecha >= CAST(? AS DATE) AND a.fecha < CAST(? AS DATE)
            AND (LOWER(a.concepto) LIKE ? ESCAPE '!' OR LOWER(a.referencia) LIKE ? ESCAPE '!')
            ORDER BY a.fecha DESC,a.numero DESC LIMIT ? OFFSET ?",
                    consulta_asientos(db)
                ),
                (
                    sesion.empresa,
                    desde,
                    hasta,
                    &buscar,
                    &buscar,
                    limite + 1,
                    (pagina - 1) * limite,
                ),
            )?;
            let registros: Vec<_> = registros.into_iter().map(Asiento::from).collect();
            sesion.pagina(
                db,
                TITULO,
                CLAVE,
                &vista::listado(
                    &registros,
                    q,
                    pagina,
                    limite,
                    periodo,
                    sesion.cuenta.permiso(CLAVE, "escribir"),
                    sesion.cuenta.usuario.administrador,
                ),
            )
        },
    )
    .await
}

async fn crear(State(estado): State<Estado>, headers: HeaderMap) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE, "escribir"),
        false,
        move |db, sesion| {
            let fecha = fecha_corte(db, &HashMap::new())?;
            let clave = identificador().ok_or(Error::Base)?;
            mostrar_nuevo(
                db,
                &sesion,
                &json!({"fecha":fecha,"clave_operacion":clave,"lineas":[{},{}]}),
                None,
            )
        },
    )
    .await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE, "escribir"),
        false,
        move |db, sesion| opciones_cuentas(db, sesion.empresa, &q, true, true),
    )
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE, "leer"),
        false,
        move |db, sesion| {
            let asiento = asiento(db, sesion.empresa, id)?;
            let lineas = partidas(db, sesion.empresa, id)?;
            let puede_revertir =
                asiento.permitir_reversion().is_ok() && sesion.cuenta.permiso(CLAVE, "actualizar");
            sesion.pagina(
                db,
                "Detalle contable",
                CLAVE,
                &vista::detalle(&asiento, &lineas, puede_revertir),
            )
        },
    )
    .await
}

async fn formulario_reversion(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> Response {
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE, "actualizar"),
        false,
        move |db, sesion| {
            let asiento = asiento(db, sesion.empresa, id)?;
            asiento.permitir_reversion()?;
            let hoy = fecha_corte(db, &HashMap::new())?;
            sesion.pagina(
                db,
                "Revertir asiento",
                CLAVE,
                &vista::reversion(&asiento, &hoy, &Value::Null, None),
            )
        },
    )
    .await
}

async fn guardar(State(estado): State<Estado>, headers: HeaderMap, request: Request) -> Response {
    let json = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|valor| valor.to_str().ok())
        .is_some_and(|valor| valor.split(';').next() == Some("application/json"));
    let datos = if json {
        administracion::datos(request).await
    } else {
        datos_web(request).await.and_then(formulario_a_documento)
    };
    let datos = match datos {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE, "escribir"),
        true,
        move |db, sesion| match registrar(db, sesion.empresa, sesion.cuenta.usuario.id, &datos) {
            Ok((id, repetido)) => Ok(respuesta(
                &sesion,
                id,
                if repetido {
                    StatusCode::OK
                } else {
                    StatusCode::CREATED
                },
                if repetido {
                    "El asiento ya estaba registrado."
                } else {
                    "Registro guardado."
                },
            )),
            Err(Error::Campo(_, mensaje) | Error::CampoAnidado(_, mensaje)) if !sesion.json => {
                mostrar_nuevo(
                    db,
                    &sesion,
                    &datos,
                    Some((StatusCode::UNPROCESSABLE_ENTITY, mensaje)),
                )
            }
            Err(Error::Conflicto(mensaje)) if !sesion.json => {
                mostrar_nuevo(db, &sesion, &datos, Some((StatusCode::CONFLICT, mensaje)))
            }
            Err(error) => Err(error),
        },
    )
    .await
}

async fn revertir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    request: Request,
) -> Response {
    let datos = match administracion::datos(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    administracion::ejecutar(
        estado,
        headers,
        Acceso::Operativo(CLAVE, "actualizar"),
        true,
        move |db, sesion| match registrar_reversion(
            db,
            sesion.empresa,
            sesion.cuenta.usuario.id,
            id,
            &datos,
        ) {
            Ok(id) => Ok(respuesta(&sesion, id, StatusCode::OK, "Cambio registrado.")),
            Err(Error::Campo(_, mensaje)) if !sesion.json => {
                let registro = asiento(db, sesion.empresa, id)?;
                let hoy = fecha_corte(db, &HashMap::new())?;
                let mut pagina = sesion.pagina(
                    db,
                    "Revertir asiento",
                    CLAVE,
                    &vista::reversion(&registro, &hoy, &datos, Some(mensaje)),
                )?;
                *pagina.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                Ok(pagina)
            }
            Err(error) => Err(error),
        },
    )
    .await
}

fn respuesta(sesion: &Sesion, id: u64, estado: StatusCode, mensaje: &str) -> Response {
    if sesion.json {
        (estado, Json(json!({"message":mensaje}))).into_response()
    } else {
        Redirect::to(&format!("{RUTA_ASIENTOS}/{id}")).into_response()
    }
}

fn mostrar_nuevo(
    db: &mut Conexion,
    sesion: &Sesion,
    datos: &Value,
    error: Option<(StatusCode, &str)>,
) -> Result<Response, Error> {
    let centros: Vec<(u64, String)> = db.exec(
        "SELECT id,CONCAT(codigo,' · ',nombre) FROM co_centros_costos
        WHERE id_empresa=? AND activo ORDER BY codigo,id",
        (sesion.empresa,),
    )?;
    let ids: HashSet<u64> = datos["lineas"]
        .as_array()
        .into_iter()
        .flatten()
        .take(100)
        .filter_map(|fila| entero(&fila["id_cuenta"]).and_then(validar_id))
        .collect();
    let cuentas: HashMap<u64, String> = if ids.is_empty() {
        HashMap::new()
    } else {
        let (marcas, parametros) = parametros_ids(sesion.empresa, &ids);
        db.exec::<(u64,String),_>(format!("SELECT id,CONCAT(codigo,' · ',nombre) FROM co_cuentas WHERE id_empresa=? AND id IN ({marcas})"),
            parametros)?.into_iter().collect()
    };
    let contenido = vista::nuevo(datos, &centros, &cuentas, error.map(|(_, mensaje)| mensaje));
    let mut respuesta = sesion.pagina(db, "Nuevo asiento", CLAVE, &contenido)?;
    if let Some((estado, _)) = error {
        *respuesta.status_mut() = estado;
    }
    Ok(respuesta)
}

fn fecha<'a>(db: &mut Conexion, datos: &'a Value) -> Result<&'a str, Error> {
    let hoy = fecha_corte(db, &HashMap::new())?;
    datos["fecha"]
        .as_str()
        .filter(|fecha| aitrol::fiscal::fecha_iso_valida(fecha) && *fecha <= hoy.as_str())
        .ok_or(Error::Campo(
            "fecha",
            "Ingresa una fecha válida que no sea posterior a hoy.",
        ))
}

fn opcion<'a>(
    valor: &'a Value,
    campo: &'static str,
    opciones: &[(&str, &str)],
) -> Result<Option<&'a str>, Error> {
    let valor = opcional(valor, campo, 30)?;
    if valor.is_some_and(|valor| !opciones.iter().any(|(opcion, _)| valor == *opcion)) {
        return Err(Error::Campo(campo, "Selecciona una opción válida."));
    }
    Ok(valor)
}

fn entrada_partidas(datos: &Value) -> Result<Vec<Partida>, Error> {
    let filas = datos["lineas"]
        .as_array()
        .filter(|filas| (2..=100).contains(&filas.len()))
        .ok_or(Error::Campo("lineas", "Ingresa entre 2 y 100 partidas."))?;
    filas
        .iter()
        .enumerate()
        .map(|(indice, fila)| {
            let campo = |campo| format!("lineas.{indice}.{campo}");
            if !fila.as_object().is_some_and(|fila| {
                fila.keys().all(|campo| {
                    [
                        "id_cuenta",
                        "id_centro_costo",
                        "debe",
                        "haber",
                        "detalle",
                        "movimiento_patrimonio",
                    ]
                    .contains(&campo.as_str())
                })
            }) {
                return Err(Error::CampoAnidado(
                    format!("lineas.{indice}"),
                    "Revisa los campos de las partidas.",
                ));
            }
            let cuenta = entero(&fila["id_cuenta"])
                .and_then(validar_id)
                .ok_or_else(|| {
                    Error::CampoAnidado(
                        campo("id_cuenta"),
                        "Selecciona una cuenta auxiliar para cada partida.",
                    )
                })?;
            let centro = match &fila["id_centro_costo"] {
                Value::Null => None,
                Value::String(valor) if valor.trim().is_empty() => None,
                valor => Some(entero(valor).and_then(validar_id).ok_or_else(|| {
                    Error::CampoAnidado(
                        campo("id_centro_costo"),
                        "Selecciona un centro de costos válido.",
                    )
                })?),
            };
            let importe = |nombre| {
                let valor = &fila[nombre];
                if valor.is_null() || valor.as_str().is_some_and(|texto| texto.trim().is_empty()) {
                    return Ok(0);
                }
                numero(Some(valor), 2)
                    .filter(|valor| *valor <= 100_000_000_000)
                    .ok_or_else(|| {
                        Error::CampoAnidado(
                            campo(nombre),
                            "Usa importes entre 0 y 1000000000 USD con hasta dos decimales.",
                        )
                    })
            };
            let debe = importe("debe")?;
            let haber = importe("haber")?;
            let detalle = descripcion(&fila["detalle"], "lineas", 250)
                .map_err(|error| error.con_ruta(campo("detalle")))?
                .map(str::to_owned);
            let patrimonio = opcion(&fila["movimiento_patrimonio"], "lineas", PATRIMONIO)
                .map_err(|error| error.con_ruta(campo("movimiento_patrimonio")))?
                .map(str::to_owned);
            Ok(Partida {
                cuenta,
                debe,
                haber,
                detalle,
                patrimonio,
                centro,
            })
        })
        .collect()
}

pub(in crate::modulos) fn php_json_texto(texto: Option<&str>) -> String {
    let Some(texto) = texto else {
        return "null".into();
    };
    let mut salida = String::new();
    for letra in serde_json::to_string(texto)
        .expect("serialización de texto")
        .chars()
    {
        match letra {
            '/' => salida.push_str("\\/"),
            letra if letra.is_ascii() => salida.push(letra),
            letra => {
                for &mut unidad in letra.encode_utf16(&mut [0; 2]) {
                    write!(salida, "\\u{unidad:04x}").unwrap();
                }
            }
        }
    }
    salida
}

fn huella(cabecera: &Cabecera<'_>, lineas: &[Partida]) -> String {
    // El orden de claves y las secuencias de escape conservan las huellas registradas por PHP.
    let mut json = format!(
        r#"[{{"fecha":{},"concepto":{},"referencia":{},"flujo":{}}},["#,
        php_json_texto(Some(cabecera.fecha)),
        php_json_texto(Some(cabecera.concepto)),
        php_json_texto(cabecera.referencia),
        php_json_texto(cabecera.flujo)
    );
    for (indice, partida) in lineas.iter().enumerate() {
        if indice != 0 {
            json.push(',');
        }
        write!(
            json,
            r#"{{"id_cuenta":{},"debe":{},"haber":{},"detalle":{},"movimiento_patrimonio":{}"#,
            partida.cuenta,
            partida.debe,
            partida.haber,
            php_json_texto(partida.detalle.as_deref()),
            php_json_texto(partida.patrimonio.as_deref())
        )
        .unwrap();
        if let Some(centro) = partida.centro {
            write!(json, ",\"id_centro_costo\":{centro}").unwrap();
        }
        json.push('}');
    }
    json.push_str("]]");
    format!("{:x}", Sha256::digest(json.as_bytes()))
}

fn registrar(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    datos: &Value,
) -> Result<(u64, bool), Error> {
    let cabecera = Cabecera {
        fecha: fecha(db, datos)?,
        concepto: descripcion(&datos["concepto"], "concepto", 250)?
            .ok_or(Error::Campo("concepto", "Ingresa el concepto."))?,
        referencia: descripcion(&datos["referencia"], "referencia", 120)?,
        flujo: opcion(&datos["flujo"], "flujo", FLUJOS)?,
    };
    let clave = opcional(&datos["clave_operacion"], "clave_operacion", 36)?
        .map(|valor| {
            if uuid_valido(valor) {
                Ok(valor.to_ascii_lowercase())
            } else {
                Err(Error::Campo(
                    "clave_operacion",
                    "La referencia de la operación no es válida.",
                ))
            }
        })
        .transpose()?;
    let mut partidas = entrada_partidas(datos)?;
    let huella = huella(&cabecera, &partidas);
    transaccion_empresa(db, empresa, |db| {
        if let Some(clave) = &clave {
            if let Some((id, anterior)) = db.exec_first::<(u64, Option<String>), _>(
                "SELECT id,huella FROM co_asientos WHERE id_empresa=? AND clave_operacion=?",
                (empresa, clave),
            )? {
                if anterior.as_deref() != Some(&huella) {
                    return Err(Error::Conflicto("La clave ya se utilizó con otro asiento."));
                }
                return Ok((id, true));
            }
        }
        validar_partidas(db, empresa, &mut partidas, cabecera.flujo)?;
        insertar(
            db,
            empresa,
            actor,
            &cabecera,
            &partidas,
            (clave.as_deref(), Some(&huella)),
            None,
        )
        .map(|id| (id, false))
    })
}

fn parametros_ids(empresa: u64, ids: &HashSet<u64>) -> (String, Params) {
    let marcas = vec!["?"; ids.len()].join(",");
    let parametros = Params::Positional(
        std::iter::once(empresa)
            .chain(ids.iter().copied())
            .map(Sql::from)
            .collect(),
    );
    (marcas, parametros)
}

fn validar_partidas(
    db: &mut Conexion,
    empresa: u64,
    partidas: &mut [Partida],
    flujo: Option<&str>,
) -> Result<(), Error> {
    let cuentas: HashSet<_> = partidas.iter().map(|linea| linea.cuenta).collect();
    if cuentas.len() < 2 {
        return Err(Error::Campo(
            "lineas",
            "Un asiento debe afectar al menos dos cuentas distintas.",
        ));
    }
    let (marcas, parametros) = parametros_ids(empresa, &cuentas);
    let cuentas: HashMap<_, _> = db
        .exec::<(u64, String, bool), _>(
            format!(
                "SELECT id,clase,efectivo FROM co_cuentas
        WHERE id_empresa=? AND activo AND auxiliar AND id IN ({marcas}) ORDER BY id FOR UPDATE"
            ),
            parametros,
        )?
        .into_iter()
        .map(|(id, clase, efectivo)| (id, (clase, efectivo)))
        .collect();
    let centros: HashSet<u64> = partidas.iter().filter_map(|linea| linea.centro).collect();
    if !centros.is_empty() {
        let (marcas, parametros) = parametros_ids(empresa, &centros);
        let validos: HashSet<u64> = db.exec::<u64, _>(format!("SELECT id FROM co_centros_costos WHERE id_empresa=? AND activo AND id IN ({marcas})"),parametros)?
            .into_iter().collect();
        if let Some(indice) = partidas.iter().position(|partida| {
            partida
                .centro
                .is_some_and(|centro| !validos.contains(&centro))
        }) {
            return Err(Error::CampoAnidado(
                format!("lineas.{indice}.id_centro_costo"),
                "Selecciona un centro de costos activo de tu empresa.",
            ));
        }
    }
    let (mut debe, mut haber, mut efectivo, mut lineas_efectivo) = (0, 0, 0i128, 0);
    for (indice, linea) in partidas.iter_mut().enumerate() {
        let (clase, es_efectivo) = cuentas.get(&linea.cuenta).ok_or_else(|| {
            Error::CampoAnidado(
                format!("lineas.{indice}.id_cuenta"),
                "Selecciona una cuenta auxiliar activa de tu empresa.",
            )
        })?;
        if (linea.debe > 0) == (linea.haber > 0) {
            return Err(Error::CampoAnidado(
                format!("lineas.{indice}.debe"),
                "Cada línea debe tener un importe positivo en Debe o en Haber.",
            ));
        }
        if flujo == Some("apertura") && matches!(clase.as_str(), "ingreso" | "gasto") {
            return Err(Error::Campo(
                "flujo",
                "Una apertura solo puede usar cuentas de activo, pasivo y patrimonio.",
            ));
        }
        if clase == "patrimonio" {
            linea.patrimonio.get_or_insert_with(|| {
                flujo
                    .filter(|flujo| *flujo == "apertura")
                    .unwrap_or("otro")
                    .into()
            });
        } else if linea.patrimonio.is_some() {
            return Err(Error::CampoAnidado(
                format!("lineas.{indice}.movimiento_patrimonio"),
                "La clasificación solo corresponde a cuentas de patrimonio.",
            ));
        }
        if *es_efectivo {
            lineas_efectivo += 1;
            efectivo += i128::from(linea.debe) - i128::from(linea.haber);
        }
        debe += linea.debe;
        haber += linea.haber;
    }
    if debe != haber {
        return Err(Error::Campo(
            "lineas",
            "El total del Debe debe ser igual al total del Haber.",
        ));
    }
    match (lineas_efectivo, efectivo, flujo) {
        (0, _, Some(flujo)) if flujo != "apertura" => Err(Error::Campo(
            "flujo",
            "Solo clasifica el flujo cuando el asiento afecta efectivo.",
        )),
        (n, 0, flujo) if n > 0 && (flujo != Some("traslado") || n != partidas.len()) => {
            Err(Error::Campo(
                "flujo",
                "Separa los movimientos compensados. Un traslado interno solo usa cuentas de efectivo y su flujo neto es cero.",
            ))
        }
        (_, neto, None | Some("traslado")) if neto != 0 => Err(Error::Campo(
            "flujo",
            "Clasifica el movimiento de efectivo como operación, inversión, financiación o apertura.",
        )),
        _ => Ok(()),
    }
}

fn registrar_reversion(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    id: u64,
    datos: &Value,
) -> Result<u64, Error> {
    let fecha = fecha(db, datos)?;
    let motivo = descripcion(&datos["motivo"], "motivo", 250)?
        .ok_or(Error::Campo("motivo", "Ingresa el motivo de reversión."))?;
    transaccion_empresa(db, empresa, |db| {
        let original = asiento(db, empresa, id)?;
        original.permitir_reversion()?;
        if fecha < original.fecha.as_str() {
            return Err(Error::Campo(
                "fecha",
                "La fecha de reversión debe ser igual o posterior al asiento original.",
            ));
        }
        if !super::control::asiento_consistente(db, empresa, id)? {
            return Err(Error::Conflicto(super::control::ASIENTO_NO_REVERSIBLE));
        }
        let lineas: Vec<_> = partidas(db, empresa, id)?
            .into_iter()
            .map(
                |(cuenta, debe, haber, detalle, patrimonio, centro, ..)| Partida {
                    cuenta,
                    debe: haber,
                    haber: debe,
                    detalle,
                    patrimonio,
                    centro,
                },
            )
            .collect();
        let referencia = format!("Reversión del asiento {}", original.numero);
        let cabecera = Cabecera {
            fecha,
            concepto: motivo,
            referencia: Some(&referencia),
            flujo: original.flujo.as_deref(),
        };
        insertar(
            db,
            empresa,
            actor,
            &cabecera,
            &lineas,
            (None, None),
            Some(id),
        )
    })
}

fn insertar(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    cabecera: &Cabecera<'_>,
    lineas: &[Partida],
    (clave, huella): (Option<&str>, Option<&str>),
    reversa: Option<u64>,
) -> Result<u64, Error> {
    if let Some(id)=reversa{
        if crate::modulos::comercial::fabricacion::parcial::fuente_asignada(db,empresa,id)? {
            return Err(Error::Conflicto("El asiento tiene costos asignados a fabricación. Revierte primero esas asignaciones."));
        }
        if crate::modulos::proyectos::costos::fuente_asignada(db,empresa,id)? {
            return Err(Error::Conflicto("El asiento tiene costos asignados a proyectos. Revierte primero esas asignaciones."));
        }
    }
    let periodo = db
        .exec_first::<(u64, bool), _>(
            "SELECT id,cerrado_at IS NULL FROM co_periodos
        WHERE id_empresa=? AND desde <= CAST(? AS DATE) AND hasta >= CAST(? AS DATE)
        ORDER BY id LIMIT 1 FOR UPDATE",
            (empresa, cabecera.fecha, cabecera.fecha),
        )?
        .filter(|(_, abierto)| *abierto)
        .map(|(id, _)| id)
        .ok_or(Error::Conflicto(
            "La fecha debe pertenecer a un período abierto.",
        ))?;
    let numero = db
        .exec_first::<u64, _>(
            "SELECT COALESCE(MAX(numero),0)+1 FROM co_asientos WHERE id_empresa=?",
            (empresa,),
        )?
        .ok_or(Error::Base)?;
    let total = lineas
        .iter()
        .try_fold(0_u64, |total, linea| total.checked_add(linea.debe))
        .ok_or(Error::Base)?;
    let id = insertar_id(db,"INSERT INTO co_asientos (id_empresa,id_periodo,numero,fecha,concepto,referencia,flujo,total,
        clave_operacion,huella,id_reversa_de,id_usuario_creacion,created_at,updated_at)
        VALUES (?,?,?,CAST(? AS DATE),?,?,?,?,?,?,?,?,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)",
        (empresa,periodo,numero,cabecera.fecha,cabecera.concepto,cabecera.referencia,cabecera.flujo,total,clave,huella,reversa,actor))?;
    insertar_partidas(db, empresa, id, lineas.iter().map(|linea| [
        linea.cuenta.into(), linea.debe.into(), linea.haber.into(),
        linea.detalle.as_deref().into(), linea.patrimonio.as_deref().into(), linea.centro.into(),
    ]))?;
    Ok(id)
}

pub(in crate::modulos) fn insertar_partidas(
    db: &mut Conexion, empresa: u64, asiento: u64, partidas: impl IntoIterator<Item = [Sql; 6]>,
) -> mysql::Result<()> {
    let mut partidas = partidas.into_iter().peekable();
    while partidas.peek().is_some() {
        let mut parametros = Vec::new();
        for partida in partidas.by_ref().take(100) {
            parametros.extend([empresa.into(), asiento.into()]);
            parametros.extend(partida);
        }
        let filas = vec!["(?,?,?,?,?,?,?,?)"; parametros.len() / 8].join(",");
        db.exec_drop(&format!("INSERT INTO co_lineas (id_empresa,id_asiento,id_cuenta,debe,haber,detalle,movimiento_patrimonio,id_centro_costo) VALUES {filas}"), Params::Positional(parametros))?;
    }
    Ok(())
}

const ORIGEN_INVENTARIO: &str = "inventario.movimiento";

pub(in crate::modulos) fn publicar_traslado(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    operacion: u64,
    valor: u64,
    (origen, destino): ((u64, String), (u64, String)),
) -> Result<(), Error> {
    let (fecha, _) = crate::modulos::panel::infraestructura::fecha(db)?;
    let vigente = db.exec_first::<bool, _>(
        "SELECT activa AND fecha_inicio IS NOT NULL AND fecha_inicio <= CAST(? AS DATE)
        FROM co_integraciones WHERE id_empresa=? FOR UPDATE",
        (&fecha, empresa),
    )?;
    if vigente != Some(true) {
        return Err(Error::Campo(
            "cuenta_origen",
            "La contabilización automática debe estar vigente en la fecha del movimiento.",
        ));
    }
    if valor == 0 {
        return Err(Error::Campo(
            "cantidad",
            "El movimiento debe tener un valor de al menos USD 0,01.",
        ));
    }
    for (cuenta, campo) in [(origen.0, "cuenta_origen"), (destino.0, "cuenta_destino")] {
        if db
            .exec_first::<u64, _>(
                "SELECT id FROM co_cuentas WHERE id_empresa=? AND id=? AND activo AND auxiliar
            AND clase='activo' AND NOT efectivo FOR UPDATE",
                (empresa, cuenta),
            )?
            .is_none()
        {
            return Err(Error::Campo(
                campo,
                "Selecciona una cuenta auxiliar de activo, activa y sin manejo de efectivo.",
            ));
        }
    }
    let lineas = [
        Partida {
            cuenta: destino.0,
            debe: valor,
            haber: 0,
            detalle: Some(destino.1),
            patrimonio: None,
            centro: None,
        },
        Partida {
            cuenta: origen.0,
            debe: 0,
            haber: valor,
            detalle: Some(origen.1),
            patrimonio: None,
            centro: None,
        },
    ];
    let id = insertar(
        db,
        empresa,
        actor,
        &Cabecera {
            fecha: &fecha,
            concepto: &format!("Transferencia de inventario N.º {operacion}"),
            referencia: Some(&format!("{ORIGEN_INVENTARIO}/{operacion}")),
            flujo: None,
        },
        &lineas,
        (None, None),
        None,
    )?;
    vincular_inventario(db, empresa, id, operacion)
}

pub(in crate::modulos) fn revertir_traslado(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    (original, retorno): (u64, u64),
    (completa, valor): (bool, u64),
    motivo: &str,
) -> Result<(), Error> {
    let Some(id) = db.exec_first::<u64, _>(
        "SELECT id FROM co_asientos WHERE id_empresa=? AND origen=? AND id_origen=?",
        (empresa, ORIGEN_INVENTARIO, original),
    )?
    else {
        return Ok(());
    };
    let asiento = asiento(db, empresa, id)?;
    if asiento.reversion.is_some() || asiento.reversa_de.is_some() {
        return Err(Error::Conflicto(
            "El asiento del traslado ya fue revertido.",
        ));
    }
    let (fecha, _) = crate::modulos::panel::infraestructura::fecha(db)?;
    if fecha < asiento.fecha {
        return Err(Error::Campo(
            "fecha",
            "La fecha de reversión debe ser igual o posterior al asiento original.",
        ));
    }
    if !completa && valor == 0 {
        return Ok(());
    }
    if !super::control::asiento_consistente(db, empresa, id)? {
        return Err(Error::Conflicto(super::control::ASIENTO_NO_REVERSIBLE));
    }
    let detalle_parcial = format!("Revierte asiento N.º {}", asiento.numero);
    let mut lineas: Vec<_> = partidas(db, empresa, id)?
        .into_iter()
        .map(|(cuenta, debe, haber, detalle, patrimonio, centro, ..)| {
            let (debe, haber, detalle) = if completa {
                (haber, debe, detalle)
            } else {
                (
                    if haber > 0 { valor } else { 0 },
                    if debe > 0 { valor } else { 0 },
                    Some(detalle_parcial.clone()),
                )
            };
            Partida {
                cuenta,
                debe,
                haber,
                detalle,
                patrimonio,
                centro,
            }
        })
        .collect();
    if !completa {
        validar_partidas(db, empresa, &mut lineas, asiento.flujo.as_deref())?;
    }
    let concepto: String = format!("Reversión de traslado {original} · {motivo}")
        .chars()
        .take(250)
        .collect();
    let referencia = if completa {
        format!("Reversión del asiento {}", asiento.numero)
    } else {
        format!("{ORIGEN_INVENTARIO}/{retorno}")
    };
    let reversa = insertar(
        db,
        empresa,
        actor,
        &Cabecera {
            fecha: &fecha,
            concepto: &concepto,
            referencia: Some(&referencia),
            flujo: asiento.flujo.as_deref(),
        },
        &lineas,
        (None, None),
        completa.then_some(id),
    )?;
    vincular_inventario(db, empresa, reversa, retorno)
}

fn vincular_inventario(
    db: &mut Conexion,
    empresa: u64,
    asiento: u64,
    operacion: u64,
) -> Result<(), Error> {
    db.exec_drop(
        "UPDATE co_asientos SET origen=?,id_origen=? WHERE id_empresa=? AND id=?",
        (ORIGEN_INVENTARIO, operacion, empresa, asiento),
    )?;
    Ok(())
}

#[cfg(test)]
pub(super) mod pruebas {
    use super::*;

    #[test]
    fn conserva_la_huella_de_laravel_con_unicode_y_barras() {
        let cabecera = Cabecera {
            fecha: "2026-01-17",
            concepto: "Revisión / $",
            referencia: None,
            flujo: Some("apertura"),
        };
        let lineas = entrada_partidas(&json!({"lineas":[
            {"id_cuenta":1,"debe":"13.58","detalle":"Café","id_centro_costo":3},
            {"id_cuenta":2,"haber":"13.58"}
        ]}))
        .unwrap();
        assert_eq!(
            huella(&cabecera, &lineas),
            "21a05dd694b61fada01862f03ed43b57dd9b7e6c3baebe40837bec05a609caa3"
        );
    }

    pub(in crate::modulos::contabilidad) fn asientos_web(
        db: &mut Conexion,
        pedir: &impl Fn(&str, &str, &str, &str, u16) -> String,
        empresa: u64,
        actor: u64,
        sesion: &str,
        otra_sesion: &str,
    ) {
        let hoy = fecha_corte(db, &HashMap::new()).unwrap();
        let anio = &hoy[..4];
        let periodo = db
            .exec_first::<u64, _>(
                "INSERT INTO co_periodos (id_empresa,nombre,desde,hasta)
            VALUES (?,'Período de asientos',CAST(? AS DATE),CAST(? AS DATE)) RETURNING id",
                (empresa, format!("{anio}-01-01"), format!("{anio}-12-31")),
            )
            .unwrap()
            .unwrap();
        let cuenta = |db: &mut Conexion, codigo, nombre, clase, efectivo| {
            db.exec_first::<u64,_>(
            "INSERT INTO co_cuentas (id_empresa,codigo,nombre,clase,efectivo) VALUES (?,?,?,?,?) RETURNING id",
            (empresa,codigo,nombre,clase,efectivo)).unwrap().unwrap()
        };
        let efectivo = cuenta(db, "M.01", "Efectivo manual", "activo", true);
        let patrimonio = cuenta(db, "M.02", "Patrimonio manual", "patrimonio", false);
        let centro = db
            .exec_first::<u64, _>(
                "INSERT INTO co_centros_costos (id_empresa,codigo,nombre)
            VALUES (?,'M.01','Centro del asiento') RETURNING id",
                (empresa,),
            )
            .unwrap()
            .unwrap();
        let crear = pedir("GET", &format!("{RUTA_ASIENTOS}/crear"), sesion, "", 200);
        assert!(
            crear.contains("Agregar partida")
                && crear.contains("Centro del asiento")
                && crear.contains("/comercial.js")
        );
        let opciones = pedir(
            "GET",
            &format!("{RUTA_ASIENTOS}/opciones/cuentas?q=Efectivo+manual"),
            sesion,
            "",
            200,
        );
        assert!(opciones.contains("M.01 · Efectivo manual"));
        let clave = "abcd002a-0111-4000-8888-000000000001";
        let datos = json!({"fecha":hoy,"concepto":"Aporte / caja","flujo":"financiacion","clave_operacion":clave,"lineas":[
            {"id_cuenta":efectivo,"debe":"10.15","id_centro_costo":centro,"detalle":"Recibido"},
            {"id_cuenta":patrimonio,"haber":10.15,"movimiento_patrimonio":"aporte"}]});
        let mut rechazado = datos.clone();
        rechazado["lineas"][0]["debe"] = json!("10.16");
        pedir("POST", RUTA_ASIENTOS, sesion, &rechazado.to_string(), 422);
        rechazado = datos.clone();
        rechazado["flujo"] = Value::Null;
        pedir("POST", RUTA_ASIENTOS, sesion, &rechazado.to_string(), 422);
        rechazado = datos.clone();
        rechazado["lineas"][0]["id_centro_costo"] = json!(98765432);
        pedir("POST", RUTA_ASIENTOS, sesion, &rechazado.to_string(), 422);
        rechazado = datos.clone();
        rechazado["fecha"] = json!("2020-06-01");
        pedir("POST", RUTA_ASIENTOS, sesion, &rechazado.to_string(), 409);
        pedir("POST", RUTA_ASIENTOS, otra_sesion, &datos.to_string(), 422);
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND clave_operacion=?",
                (empresa, clave)
            )
            .unwrap(),
            Some(0)
        );
        pedir("POST", RUTA_ASIENTOS, sesion, &datos.to_string(), 201);
        pedir("POST", RUTA_ASIENTOS, sesion, &datos.to_string(), 200);
        rechazado = datos.clone();
        rechazado["concepto"] = json!("Intento de reutilizar la referencia");
        pedir("POST", RUTA_ASIENTOS, sesion, &rechazado.to_string(), 409);
        let (id,debe,autor) = db.exec_first::<(u64,u64,u64),_>(
            "SELECT id,total,id_usuario_creacion FROM co_asientos WHERE id_empresa=? AND clave_operacion=?",
            (empresa,clave)).unwrap().unwrap();
        assert_eq!((debe, autor), (1015, actor));
        let ruta = format!("{RUTA_ASIENTOS}/{id}");
        let detalle = pedir("GET", &ruta, sesion, "", 200);
        assert!(
            detalle.contains("Aporte / caja")
                && detalle.contains("Centro del asiento")
                && detalle.contains("Revertir asiento")
        );
        assert!(
            pedir("GET", &format!("{RUTA_ASIENTOS}?q=Aporte"), sesion, "", 200)
                .contains("Aporte / caja")
        );
        pedir("GET", &ruta, otra_sesion, "", 404);
        let reversion = format!("{ruta}/revertir");
        pedir("GET", &reversion, sesion, "", 200);
        let fecha_antigua = json!({"fecha":"2020-06-01","motivo":"Prueba de fecha"});
        pedir("POST", &reversion, sesion, &fecha_antigua.to_string(), 422);
        let reversar = format!("fecha={hoy}&motivo=Reversion+de+prueba");
        db.exec_drop(
            "UPDATE co_asientos SET total=1014 WHERE id_empresa=? AND id=?",
            (empresa, id),
        ).unwrap();
        pedir("POST", &reversion, sesion, &reversar, 409);
        assert_eq!(db.exec_first::<u64, _>(
            "SELECT COUNT(*) FROM co_asientos WHERE id_empresa=? AND id_reversa_de=?",
            (empresa, id),
        ).unwrap(), Some(0));
        db.exec_drop(
            "UPDATE co_asientos SET total=1015 WHERE id_empresa=? AND id=?",
            (empresa, id),
        ).unwrap();
        db.exec_drop(
            "UPDATE co_cuentas SET activo=FALSE WHERE id_empresa=? AND id=?",
            (empresa, efectivo),
        )
        .unwrap();
        pedir("POST", &reversion, sesion, &reversar, 303);
        pedir("POST", &reversion, sesion, &reversar, 409);
        let (id_reversion, neto) = db
            .exec_first::<(u64, String), _>(
                "SELECT a.id,
            CAST(SUM(CAST(l.debe AS DECIMAL(30,0))-CAST(l.haber AS DECIMAL(30,0))) AS TEXT)
            FROM co_asientos a JOIN co_lineas l ON l.id_empresa=a.id_empresa AND l.id_asiento=a.id
            WHERE a.id_empresa=? AND a.id_reversa_de=? GROUP BY a.id",
                (empresa, id),
            )
            .unwrap()
            .unwrap();
        assert_eq!(neto, "0");
        assert_eq!(db.exec_first::<(u64,u64,u64),_>("SELECT debe,haber,id_centro_costo FROM co_lineas WHERE id_asiento=? AND id_cuenta=?",
            (id_reversion,efectivo)).unwrap(),Some((0,1015,centro)));
        pedir(
            "POST",
            &format!("{RUTA_ASIENTOS}/{id_reversion}/revertir"),
            sesion,
            &reversar,
            409,
        );
        let automatico = db.exec_first::<u64,_>("INSERT INTO co_asientos (id_empresa,id_periodo,numero,fecha,concepto,total,origen,id_origen)
            VALUES (?,?,100,CAST(? AS DATE),'Operación automática de prueba',1,'comercial.documento',98765432) RETURNING id",
            (empresa,periodo,&hoy)).unwrap().unwrap();
        pedir(
            "POST",
            &format!("{RUTA_ASIENTOS}/{automatico}/revertir"),
            sesion,
            &reversar,
            409,
        );
        // El formulario HTML también registra dos partidas y conserva el centro seleccionado.
        db.exec_drop(
            "UPDATE co_cuentas SET activo=TRUE WHERE id_empresa=? AND id=?",
            (empresa, efectivo),
        )
        .unwrap();
        let formulario = format!(
            "fecha={hoy}&concepto=Asiento+de+formulario&flujo=apertura&lineas%5B0%5D%5Bid_cuenta%5D={efectivo}&lineas%5B0%5D%5Bdebe%5D=3&lineas%5B0%5D%5Bid_centro_costo%5D={centro}&lineas%5B1%5D%5Bid_cuenta%5D={patrimonio}&lineas%5B1%5D%5Bhaber%5D=3"
        );
        pedir("POST", RUTA_ASIENTOS, sesion, &formulario, 303);
        assert_eq!(db.exec_first::<u64,_>("SELECT total FROM co_asientos WHERE id_empresa=? AND concepto='Asiento de formulario'",
            (empresa,)).unwrap(),Some(300));
        crate::modulos::contabilidad::integracion::pruebas::configuracion_web(
            db, pedir, empresa, actor, sesion, efectivo,
        );
    }
}
