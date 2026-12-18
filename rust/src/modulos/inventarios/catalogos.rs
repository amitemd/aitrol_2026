use std::collections::{BTreeSet, HashMap};

use axum::{
    Json, Router,
    extract::{OriginalUri, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Redirect, Response},
    routing::{get, patch},
};
use mysql::{Params, Value as Sql};
use serde_json::{Map, Value, json};

use super::id;
use crate::{
    modulos::{
        configuracion::{
            administracion::{self, Acceso, Error, Sesion, bandera, entero, opcional},
            persistencia::{CUENTAS_PRODUCTO, marca},
        },
        contabilidad::{api::{self, Accion}, transaccion_empresa},
        panel::infraestructura::Cuenta,
        empresas::insertar_id,
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

#[path = "catalogos_vista.rs"]
mod vista;

#[derive(Clone, Copy)]
struct Catalogo {
    tabla: &'static str,
    clave: &'static str,
    titulo: &'static str,
    icono: &'static str,
    singular: &'static str,
    maximo: usize,
    ruta: &'static str,
    permiso: &'static str,
}
macro_rules! catalogo {
    ($c:literal,$titulo:literal,$icono:literal,$singular:literal,$tabla:literal,$max:literal) => {
        Catalogo {
            clave: $c,
            tabla: $tabla,
            titulo: $titulo,
            icono: $icono,
            singular: $singular,
            maximo: $max,
            ruta: concat!("/inventarios/", $c),
            permiso: concat!("inventarios.", $c, ".index"),
        }
    };
}
const CATALOGOS: &[Catalogo] = &[
    catalogo!(
        "bodegas",
        "Bodegas",
        "bi-building",
        "bodega",
        "inv_bodegas",
        160
    ),
    catalogo!(
        "categorias",
        "Categorías",
        "bi-diagram-3",
        "categoría",
        "inv_categorias",
        100
    ),
    catalogo!(
        "marcas",
        "Marcas",
        "bi-bookmark",
        "marca",
        "inv_marcas",
        100
    ),
    catalogo!(
        "unidades",
        "Unidades de medida",
        "bi-rulers",
        "unidad",
        "inv_unidades",
        30
    ),
    catalogo!(
        "plantillas-contables",
        "Plantillas contables",
        "bi-journal-bookmark",
        "plantilla contable",
        "inv_plantillas_contables",
        160
    ),
];

pub(in crate::modulos) fn icono_menu(permiso: &str) -> Option<&'static str> {
    if permiso == "inventarios.productos.index" {
        return Some("bi-box-seam");
    }
    CATALOGOS
        .iter()
        .find(|c| c.permiso == permiso)
        .map(|c| c.icono)
}

const NO_ENCONTRADO: Error = Error::Estado(StatusCode::NOT_FOUND);

pub(super) fn rutas() -> Router<Estado> {
    Router::new()
        .route("/api/v1/inventarios/bodegas",get(api_listado).post(api_crear))
        .route("/api/v1/inventarios/bodegas/{registro}",get(api_detalle).put(api_actualizar))
        .route("/api/v1/inventarios/categorias",get(api_listado).post(api_crear))
        .route("/api/v1/inventarios/categorias/{registro}",get(api_detalle).put(api_actualizar))
        .route("/api/v1/inventarios/marcas",get(api_listado).post(api_crear))
        .route("/api/v1/inventarios/marcas/{registro}",get(api_detalle).put(api_actualizar))
        .route("/api/v1/inventarios/unidades",get(api_listado).post(api_crear))
        .route("/api/v1/inventarios/unidades/{registro}",get(api_detalle).put(api_actualizar))
        .route("/api/v1/inventarios/plantillas-contables",get(api_listado).post(api_crear))
        .route("/api/v1/inventarios/plantillas-contables/{registro}",get(api_detalle).put(api_actualizar))
        .route("/inventarios/bodegas", get(listado).post(crear))
        .route("/inventarios/bodegas/crear", get(formulario_nuevo))
        .route("/inventarios/bodegas/opciones/{catalogo}", get(opciones))
        .route(
            "/inventarios/bodegas/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route(
            "/inventarios/bodegas/{registro}/editar",
            get(formulario_editar),
        )
        .route(
            "/inventarios/bodegas/{registro}/estado",
            patch(estado_catalogo).post(estado_catalogo),
        )
        .route("/inventarios/categorias", get(listado).post(crear))
        .route("/inventarios/categorias/crear", get(formulario_nuevo))
        .route("/inventarios/categorias/opciones/{catalogo}", get(opciones))
        .route(
            "/inventarios/categorias/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route(
            "/inventarios/categorias/{registro}/editar",
            get(formulario_editar),
        )
        .route(
            "/inventarios/categorias/{registro}/estado",
            patch(estado_catalogo).post(estado_catalogo),
        )
        .route("/inventarios/marcas", get(listado).post(crear))
        .route("/inventarios/marcas/crear", get(formulario_nuevo))
        .route("/inventarios/marcas/opciones/{catalogo}", get(opciones))
        .route(
            "/inventarios/marcas/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route(
            "/inventarios/marcas/{registro}/editar",
            get(formulario_editar),
        )
        .route(
            "/inventarios/marcas/{registro}/estado",
            patch(estado_catalogo).post(estado_catalogo),
        )
        .route("/inventarios/unidades", get(listado).post(crear))
        .route("/inventarios/unidades/crear", get(formulario_nuevo))
        .route("/inventarios/unidades/opciones/{catalogo}", get(opciones))
        .route(
            "/inventarios/unidades/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route(
            "/inventarios/unidades/{registro}/editar",
            get(formulario_editar),
        )
        .route(
            "/inventarios/unidades/{registro}/estado",
            patch(estado_catalogo).post(estado_catalogo),
        )
        .route(
            "/inventarios/plantillas-contables",
            get(listado).post(crear),
        )
        .route(
            "/inventarios/plantillas-contables/crear",
            get(formulario_nuevo),
        )
        .route(
            "/inventarios/plantillas-contables/opciones/{catalogo}",
            get(opciones),
        )
        .route(
            "/inventarios/plantillas-contables/{registro}",
            get(detalle).put(actualizar).post(actualizar),
        )
        .route(
            "/inventarios/plantillas-contables/{registro}/editar",
            get(formulario_editar),
        )
        .route(
            "/inventarios/plantillas-contables/{registro}/estado",
            patch(estado_catalogo).post(estado_catalogo),
        )
}

fn desde_uri(uri: &Uri) -> Catalogo {
    let clave = uri.path().split('/').nth(2).unwrap_or_default();
    *CATALOGOS
        .iter()
        .find(|c| c.clave == clave)
        .expect("catálogo registrado")
}

impl Catalogo {
    fn bodega(self) -> bool {
        self.clave == "bodegas"
    }
    fn categoria(self) -> bool {
        self.clave == "categorias"
    }
    fn plantilla(self) -> bool {
        self.clave == "plantillas-contables"
    }

    fn acceso(self, accion: &'static str) -> Acceso {
        if self.bodega() {
            Acceso::Operativo(self.permiso, accion)
        } else {
            Acceso::Permiso(self.permiso, accion)
        }
    }

    fn alcance(self, sesion: &Sesion) -> Result<Alcance, Error> {
        Ok(Alcance {
            empresa: sesion.empresa,
            usuario: sesion.cuenta.usuario.id,
            sucursal: if self.bodega() {
                Some(sesion.sucursal()?)
            } else {
                None
            },
        })
    }
}

#[derive(Clone, Copy)]
struct Alcance {
    empresa: u64,
    usuario: u64,
    sucursal: Option<u64>,
}

impl Alcance {
    fn condicion(self, alias: &str) -> (String, Vec<Sql>) {
        let mut sql = format!("{alias}id_empresa = ?");
        let mut params = vec![self.empresa.into()];
        if let Some(sucursal) = self.sucursal {
            sql.push_str(&format!(" AND {alias}id_sucursal = ?"));
            params.push(sucursal.into());
        }
        (sql, params)
    }
}

struct Filtro<'a> {
    q: &'a str,
    activo: Option<bool>,
    pagina: u64,
    cantidad: u64,
}

impl<'a> Filtro<'a> {
    fn leer(datos: &'a HashMap<String, String>, fijo: bool) -> Result<Self, Error> {
        let q = datos.get("q").map_or("", |q| q.trim());
        if q.chars().count() > 120 || q.contains('\0') {
            return Err(Error::Campo("q", "Ingresa hasta 120 caracteres."));
        }
        let activo = match datos.get("activo").map(String::as_str).unwrap_or("") {
            "" => None,
            "1" => Some(true),
            "0" => Some(false),
            _ => return Err(Error::Campo("activo", "Elige un estado válido.")),
        };
        let numero = |campo: &'static str, defecto, maximo| {
            datos
                .get(campo)
                .filter(|p| !p.is_empty())
                .map_or(Ok(defecto), |p| {
                    p.parse::<u64>()
                        .ok()
                        .filter(|p| (1..=maximo).contains(p))
                        .ok_or(Error::Campo(
                            campo,
                            "Ingresa un valor dentro del rango permitido.",
                        ))
                })
        };
        Ok(Self {
            q,
            activo,
            pagina: numero("page", 1, 100_000)?,
            cantidad: if fijo {
                20
            } else {
                numero("per_page", 20, 100)?
            },
        })
    }

    fn condicion(&self, a: Alcance) -> (String, Vec<Sql>) {
        let (mut sql, mut params) = a.condicion("r.");
        if !self.q.is_empty() {
            sql.push_str(" AND (LOWER(r.codigo) LIKE LOWER(?) OR LOWER(r.nombre) LIKE LOWER(?))");
            let patron = format!("%{}%", self.q);
            params.extend([Sql::from(&patron), Sql::from(patron)]);
        }
        if let Some(activo) = self.activo {
            sql.push_str(" AND r.activo = ?");
            params.push(activo.into());
        }
        (sql, params)
    }
}

async fn listado(
    State(estado): State<Estado>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let c = desde_uri(&uri);
    administracion::ejecutar(
        estado,
        headers,
        c.acceso("leer"),
        false,
        move |db, sesion| {
            let filtros = Filtro::leer(&query, false)?;
            let a = c.alcance(&sesion)?;
            let (condicion, mut params) = filtros.condicion(a);
            let total = db
                .exec_first::<u64, _>(
                    format!("SELECT COUNT(*) FROM {} r WHERE {condicion}", c.tabla),
                    Params::Positional(params.clone()),
                )?
                .unwrap_or_default();
            params.extend([
                filtros.cantidad.into(),
                ((filtros.pagina - 1) * filtros.cantidad).into(),
            ]);
            let filas = filas(
                db,
                c,
                &format!("{condicion} ORDER BY r.nombre, r.id LIMIT ? OFFSET ?"),
                params,
            )?;
            let html = vista::listado(
                c,
                &sesion,
                &filas,
                total,
                &filtros,
                query.get("nueva").is_some_and(|v| v == "1" || v == "true"),
            );
            sesion.pagina(db, &format!("{} | Inventarios", c.titulo), c.permiso, &html)
        },
    )
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Path(registro): Path<String>,
) -> Response {
    let c = desde_uri(&uri);
    administracion::ejecutar(
        estado,
        headers,
        c.acceso("leer"),
        false,
        move |db, sesion| {
            let a = c.alcance(&sesion)?;
            let fila = fila(db, c, a, id(&registro)?)?;
            let html = vista::detalle(db, a, c, &fila)?;
            sesion.pagina(db, "Detalle de inventario", c.permiso, &html)
        },
    )
    .await
}

async fn formulario_nuevo(
    State(estado): State<Estado>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
) -> Response {
    formulario(estado, headers, desde_uri(&uri), None).await
}

async fn formulario_editar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Path(registro): Path<String>,
) -> Response {
    formulario(estado, headers, desde_uri(&uri), Some(registro)).await
}

async fn formulario(
    estado: Estado,
    headers: HeaderMap,
    c: Catalogo,
    registro: Option<String>,
) -> Response {
    let editar = registro.is_some();
    administracion::ejecutar(
        estado,
        headers,
        c.acceso(if editar { "actualizar" } else { "escribir" }),
        false,
        move |db, sesion| {
            let a = c.alcance(&sesion)?;
            let fila = registro
                .as_deref()
                .map(|r| fila(db, c, a, id(r)?))
                .transpose()?;
            let titulo = format!("{} {}", if editar { "Editar" } else { "Nueva" }, c.singular);
            let html = vista::formulario(db, c, a, &sesion, &titulo, fila.as_ref())?;
            sesion.pagina(db, &titulo, c.permiso, &html)
        },
    )
    .await
}

async fn crear(
    State(estado): State<Estado>,
    OriginalUri(uri): OriginalUri,
    req: Request,
) -> Response {
    guardar(estado, desde_uri(&uri), None, false, req).await
}

async fn actualizar(
    State(estado): State<Estado>,
    OriginalUri(uri): OriginalUri,
    Path(registro): Path<String>,
    req: Request,
) -> Response {
    guardar(estado, desde_uri(&uri), Some(registro), false, req).await
}

async fn estado_catalogo(
    State(estado): State<Estado>,
    OriginalUri(uri): OriginalUri,
    Path(registro): Path<String>,
    req: Request,
) -> Response {
    guardar(estado, desde_uri(&uri), Some(registro), true, req).await
}

async fn guardar(
    estado: Estado,
    c: Catalogo,
    registro: Option<String>,
    solo_estado: bool,
    req: Request,
) -> Response {
    let headers = req.headers().clone();
    let datos = match administracion::datos(req).await {
        Ok(datos) => datos,
        Err(resp) => return resp,
    };
    administracion::ejecutar(
        estado,
        headers,
        c.acceso(if registro.is_some() {
            "actualizar"
        } else {
            "escribir"
        }),
        true,
        move |db, sesion| {
            let a = c.alcance(&sesion)?;
            let id = registro.as_deref().map(id).transpose()?;
            let (_, estado) = transaccion_empresa(db, a.empresa, |db| {
                escribir(db, c, a, &sesion.cuenta, id, solo_estado, &datos)
            })?;
            let mensaje = if solo_estado {
                if estado {
                    "Registro activado."
                } else {
                    "Registro desactivado."
                }
            } else {
                "Registro guardado."
            };
            Ok(if sesion.json {
                (
                    if id.is_some() {
                        StatusCode::OK
                    } else {
                        StatusCode::CREATED
                    },
                    Json(json!({"message":mensaje})),
                )
                    .into_response()
            } else {
                Redirect::to(c.ruta).into_response()
            })
        },
    )
    .await
}

async fn opciones(
    State(estado): State<Estado>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Path(origen): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let c = desde_uri(&uri);
    administracion::ejecutar(
        estado,
        headers,
        c.acceso("leer"),
        false,
        move |db, sesion| {
            let tabla = match origen.as_str() {
                "productos" => "inv_productos",
                "bodegas" => "inv_bodegas",
                _ => return Err(NO_ENCONTRADO),
            };
            let a = Alcance {
                empresa: sesion.empresa,
                usuario: sesion.cuenta.usuario.id,
                sucursal: if origen == "bodegas" {
                    Some(sesion.sucursal()?)
                } else {
                    None
                },
            };
            let f = Filtro::leer(&query, true)?;
            let (sql, mut params) = f.condicion(a);
            params.push(((f.pagina - 1) * f.cantidad).into());
            let encontrados: Vec<(u64, String, String)> = db.exec(
                format!(
                    "SELECT r.id,r.codigo,r.nombre FROM {tabla} r
            WHERE {sql} ORDER BY r.nombre,r.id LIMIT 21 OFFSET ?"
                ),
                Params::Positional(params),
            )?;
            let mas = encontrados.len() > 20;
            let resultados: Vec<_> = encontrados
                .into_iter()
                .take(20)
                .map(|(id, codigo, nombre)| json!({"id":id,"text":format!("{codigo} · {nombre}")}))
                .collect();
            Ok(Json(json!({"results":resultados,"pagination":{"more":mas}})).into_response())
        },
    )
    .await
}

fn filas(
    db: &mut Conexion,
    c: Catalogo,
    condicion: &str,
    params: Vec<Sql>,
) -> Result<Vec<Value>, Error> {
    let extra = if c.bodega() {
        ",'es_principal',r.es_principal"
    } else if c.categoria() {
        ",'id_plantilla_contable',r.id_plantilla_contable"
    } else if c.plantilla() {
        ",'cuentas',r.cuentas"
    } else {
        ""
    };
    let (funcion, creada, editada) = if db.sql("maria", "pg") == "pg" {
        (
            "json_build_object",
            "CAST((r.created_at - INTERVAL '5 hours')::date AS TEXT)",
            "CAST((r.updated_at - INTERVAL '5 hours')::date AS TEXT)",
        )
    } else {
        (
            "JSON_OBJECT",
            "DATE(DATE_SUB(r.created_at, INTERVAL 5 HOUR))",
            "DATE(DATE_SUB(r.updated_at, INTERVAL 5 HOUR))",
        )
    };
    let campos = format!("'id',r.id,'codigo',r.codigo,'nombre',r.nombre,'descripcion',r.descripcion,'activo',r.activo,
        'creado_por',creador.name,'modificado_por',editor.name,'creado_el',{creada},
        'modificado_el',CASE WHEN r.id_usuario_modificacion IS NULL AND r.updated_at = r.created_at THEN NULL ELSE {editada} END{extra}");
    let seleccion = if funcion == "json_build_object" {
        format!("CAST({funcion}({campos}) AS TEXT)")
    } else {
        format!("{funcion}({campos})")
    };
    let sql = format!("SELECT {seleccion} FROM {} r LEFT JOIN users creador ON creador.id = r.id_usuario_creacion AND creador.id_empresa = r.id_empresa
        LEFT JOIN users editor ON editor.id = r.id_usuario_modificacion AND editor.id_empresa = r.id_empresa WHERE {condicion}",c.tabla);
    db.exec::<String, _>(sql, Params::Positional(params))?
        .into_iter()
        .map(|s| serde_json::from_str(&s).map_err(|_| Error::Base))
        .collect()
}

fn fila(db: &mut Conexion, c: Catalogo, a: Alcance, id: u64) -> Result<Value, Error> {
    let (mut condicion, mut params) = a.condicion("r.");
    condicion.push_str(" AND r.id = ?");
    params.push(id.into());
    filas(db, c, &condicion, params)?
        .into_iter()
        .next()
        .ok_or(NO_ENCONTRADO)
}

fn opcional_id(dato: &Value, campo: &'static str) -> Result<Option<u64>, Error> {
    if dato.is_null() || dato.as_str().is_some_and(|s| s.trim().is_empty()) {
        return Ok(None);
    }
    entero(dato)
        .filter(|id| *id > 0 && *id <= i64::MAX as u64)
        .map(Some)
        .ok_or(Error::Campo(campo, "Selecciona un registro válido."))
}

fn escribir(
    db: &mut Conexion,
    c: Catalogo,
    a: Alcance,
    cuenta: &Cuenta,
    id: Option<u64>,
    solo_estado: bool,
    datos: &Value,
) -> Result<(u64,bool), Error> {
    let anterior = id.map(|id| fila(db, c, a, id)).transpose()?;
    let activo = if datos.get("activo").is_some() || id.is_some() {
        bandera(&datos["activo"]).ok_or(Error::Campo("activo", "Selecciona un estado válido."))?
    } else {
        true
    };
    if solo_estado
        && anterior
            .as_ref()
            .is_some_and(|r| bandera(&r["activo"]) == Some(activo))
    {
        return Ok((id.ok_or(Error::Base)?,activo));
    }
    let mut campos = vec![("activo", activo.into())];
    if !solo_estado {
        let codigo = opcional(&datos["codigo"], "codigo", 60)?
            .ok_or(Error::Campo("codigo", "Ingresa el código."))?
            .to_uppercase();
        if codigo.chars().count() > 60 {
            return Err(Error::Campo(
                "codigo",
                "El código debe tener hasta 60 caracteres en mayúsculas.",
            ));
        }
        let nombre = opcional(&datos["nombre"], "nombre", c.maximo)?
            .ok_or(Error::Campo("nombre", "Ingresa el nombre."))?;
        let descripcion = descripcion(&datos["descripcion"])?;
        validar_unico(db, c, a, id, &codigo, nombre)?;
        campos.extend([("codigo", codigo.into()), ("nombre", nombre.into())]);
        if datos.get("descripcion").is_some() {
            campos.push(("descripcion", descripcion.into()));
        }

        if c.categoria() {
            let anterior = anterior
                .as_ref()
                .and_then(|r| entero(&r["id_plantilla_contable"]));
            let plantilla = if let Some(dato) = datos.get("id_plantilla_contable") {
                opcional_id(dato, "id_plantilla_contable")?
            } else {
                anterior
            };
            if let Some(plantilla) = plantilla {
                let existe = db.exec_first::<bool, _>(
                    "SELECT activo FROM inv_plantillas_contables WHERE id_empresa = ? AND id = ?",
                    (a.empresa, plantilla),
                )?;
                if existe != Some(true) && (existe.is_none() || Some(plantilla) != anterior) {
                    return Err(Error::Campo(
                        "id_plantilla_contable",
                        "Selecciona un registro activo de esta empresa.",
                    ));
                }
            }
            campos.push(("id_plantilla_contable", plantilla.into()));
        }
        if c.plantilla() {
            campos.push((
                "cuentas",
                validar_cuentas(db, a.empresa, &datos["cuentas"])?
                    .to_string()
                    .into(),
            ));
        }
    }
    if c.bodega() {
        let marcar = if !solo_estado && datos.get("es_principal").is_some() {
            bandera(&datos["es_principal"]).ok_or(Error::Campo(
                "es_principal",
                "Selecciona una opción válida.",
            ))?
        } else {
            false
        };
        let principal = bodega_principal(db, a, id, activo, marcar)?;
        campos.push((
            "es_principal",
            if principal { true.into() } else { Sql::NULL },
        ));
    }
    let marca = marca(db);
    let registro = if let Some(id) = id {
        let (condicion, filtro) = a.condicion("");
        let asignaciones = campos
            .iter()
            .map(|(campo, _)| format!("{campo} = ?"))
            .collect::<Vec<_>>()
            .join(",");
        let mut params: Vec<Sql> = campos.iter().map(|(_, valor)| valor.clone()).collect();
        params.push(a.usuario.into());
        params.extend(filtro);
        params.push(id.into());
        db.exec_drop(&format!("UPDATE {} SET {asignaciones}, id_usuario_modificacion = ?, updated_at = {marca} WHERE {condicion} AND id = ?",c.tabla),
            Params::Positional(params))?;
        id
    } else {
        let mut columnas = vec!["id_empresa", "id_usuario_creacion"];
        let mut params = vec![a.empresa.into(), a.usuario.into()];
        if let Some(sucursal) = a.sucursal {
            columnas.push("id_sucursal");
            params.push(sucursal.into());
        }
        columnas.extend(campos.iter().map(|(campo, _)| *campo));
        params.extend(campos.iter().map(|(_, valor)| valor.clone()));
        let signos = vec!["?"; params.len()].join(",");
        insertar_id(
            db,
            &format!(
                "INSERT INTO {} ({},created_at,updated_at) VALUES ({signos},{marca},{marca})",
                c.tabla,
                columnas.join(",")
            ),
            Params::Positional(params),
        )?
    };
    if !solo_estado && id.is_some() {
        let nombre = opcional(&datos["nombre"], "nombre", c.maximo)?.unwrap_or_default();
        let producto = match c.clave {
            "categorias" => Some("categoria"),
            "marcas" => Some("marca"),
            "unidades" => Some("unidad"),
            _ => None,
        };
        if let Some(campo) = producto.filter(|_| {
            anterior
                .as_ref()
                .is_some_and(|r| r["nombre"].as_str() != Some(nombre))
        }) {
            db.exec_drop(
                &format!(
                    "UPDATE inv_productos SET {campo} = ? WHERE id_empresa = ? AND id_{campo} = ?"
                ),
                (nombre, a.empresa, registro),
            )?;
        }
    }
    if c.plantilla()
        && !solo_estado
        && let Some(categorias) = datos.get("id_categorias")
    {
        if !cuenta.permiso("inventarios.categorias.index", "actualizar")
        {
            return Err(Error::Estado(StatusCode::FORBIDDEN));
        }
        asignar_categorias(db, a, registro, activo, categorias)?;
    }
    Ok((registro,activo))
}

fn catalogo_api(uri:&Uri)->Catalogo {
    let clave=uri.path().split('/').nth(4).unwrap_or_default();
    *CATALOGOS.iter().find(|c|c.clave==clave).expect("catálogo API registrado")
}

fn alcance_api(db:&mut Conexion,c:Catalogo,contexto:&api::Contexto<'_>,datos:&Value)->Result<Alcance,Error> {
    let sucursal=if c.bodega() {
        let sucursales=contexto.cuenta.sucursales(db)?;
        let elegida=if datos["id_sucursal"].is_null()&&sucursales.len()==1{Some(sucursales[0].id)}else{entero(&datos["id_sucursal"])};
        Some(elegida.filter(|id|sucursales.iter().any(|s|s.id==*id)).ok_or(Error::Campo("id_sucursal","Selecciona una sucursal de tu empresa."))?)
    } else {None};
    Ok(Alcance{empresa:contexto.empresa,usuario:contexto.usuario,sucursal})
}

fn filas_api(db:&mut Conexion,c:Catalogo,condicion:&str,params:Vec<Sql>)->Result<Vec<Value>,Error> {
    let extra=if c.bodega(){",'id_sucursal',r.id_sucursal,'es_principal',r.es_principal"}else if c.categoria(){",'id_plantilla_contable',r.id_plantilla_contable"}else if c.plantilla(){",'cuentas',r.cuentas"}else{""};
    let objeto=db.sql("JSON_OBJECT","json_build_object");let texto=db.sql("CHAR","TEXT");
    let seleccion=format!("CAST({objeto}('id',r.id,'id_empresa',r.id_empresa,'codigo',r.codigo,'nombre',r.nombre,'descripcion',r.descripcion,'activo',r.activo,
        'id_usuario_creacion',r.id_usuario_creacion,'id_usuario_modificacion',r.id_usuario_modificacion,'created_at',CAST(r.created_at AS {texto}),'updated_at',CAST(r.updated_at AS {texto}){extra}) AS {texto})");
    let filas:Vec<String>=db.exec(format!("SELECT {seleccion} FROM {} r WHERE {condicion}",c.tabla),Params::Positional(params))?;
    filas.into_iter().map(|texto| {
        let mut fila:Value=serde_json::from_str(&texto).map_err(|_|Error::Base)?;
        if let Some(cuentas)=fila["cuentas"].as_str(){fila["cuentas"]=serde_json::from_str(cuentas).map_err(|_|Error::Base)?;}
        if let Some(activo)=bandera(&fila["activo"]){fila["activo"]=json!(activo);}
        if c.bodega(){fila["es_principal"]=json!(bandera(&fila["es_principal"]).unwrap_or(false));}
        Ok(fila)
    }).collect()
}

fn fila_api(db:&mut Conexion,c:Catalogo,a:Alcance,id:u64)->Result<Value,Error> {
    let(mut condicion,mut params)=a.condicion("r.");condicion.push_str(" AND r.id=?");params.push(id.into());
    filas_api(db,c,&condicion,params)?.into_iter().next().ok_or(NO_ENCONTRADO)
}

async fn api_listado(State(estado):State<Estado>,headers:HeaderMap,OriginalUri(uri):OriginalUri,Query(query):Query<HashMap<String,String>>)->Response {
    let c=catalogo_api(&uri);
    api::ejecutar_con_alcance(estado,headers,c.permiso,Accion::Leer,"inventarios:leer",move|db,contexto|{
        let filtros=Filtro::leer(&query,false)?;let a=alcance_api(db,c,&contexto,&json!(query))?;
        let(condicion,mut params)=filtros.condicion(a);
        let total=db.exec_first::<u64,_>(format!("SELECT COUNT(*) FROM {} r WHERE {condicion}",c.tabla),Params::Positional(params.clone()))?.unwrap_or_default();
        params.extend([filtros.cantidad.into(),((filtros.pagina-1)*filtros.cantidad).into()]);
        let filas=filas_api(db,c,&format!("{condicion} ORDER BY r.nombre,r.id LIMIT ? OFFSET ?"),params)?;
        let ruta=format!("{}/api/v1{}",contexto.origen,c.ruta);
        let mut pares:Vec<_>=query.iter().filter(|(clave,_)|clave.as_str()!="page").collect();
        pares.sort_unstable_by_key(|(clave,_)|*clave);
        let consulta=pares.into_iter().map(|(clave,valor)|format!("{}={}&",super::vista::url(clave),super::vista::url(valor))).collect::<String>();
        Ok(Json(api::paginado(filtros.pagina,filtros.cantidad,total,&ruta,&consulta,filas)).into_response())
    }).await
}

async fn api_detalle(State(estado):State<Estado>,headers:HeaderMap,OriginalUri(uri):OriginalUri,Path(registro):Path<String>,Query(query):Query<HashMap<String,String>>)->Response {
    let c=catalogo_api(&uri);
    api::ejecutar_con_alcance(estado,headers,c.permiso,Accion::Leer,"inventarios:leer",move|db,contexto|{
        let a=alcance_api(db,c,&contexto,&json!(query))?;
        Ok(Json(json!({"data":fila_api(db,c,a,id(&registro)?)?})).into_response())
    }).await
}

async fn api_crear(State(estado):State<Estado>,OriginalUri(uri):OriginalUri,Query(query):Query<HashMap<String,String>>,req:Request)->Response {
    api_guardar(estado,catalogo_api(&uri),None,query,req).await
}

async fn api_actualizar(State(estado):State<Estado>,OriginalUri(uri):OriginalUri,Path(registro):Path<String>,Query(query):Query<HashMap<String,String>>,req:Request)->Response {
    api_guardar(estado,catalogo_api(&uri),Some(registro),query,req).await
}

async fn api_guardar(estado:Estado,c:Catalogo,registro:Option<String>,query:HashMap<String,String>,req:Request)->Response {
    let headers=req.headers().clone();
    let mut datos=match api::documento(req).await{Ok(v)=>v,Err(r)=>return r};
    if datos["id_sucursal"].is_null()&&let Some(sucursal)=query.get("id_sucursal"){datos["id_sucursal"]=json!(sucursal);}
    if let Some(objeto)=datos.as_object_mut(){objeto.remove("id_categorias");}
    let accion=if registro.is_some(){Accion::Actualizar}else{Accion::Escribir};
    api::ejecutar_con_alcance(estado,headers,c.permiso,accion,"inventarios:escribir",move|db,contexto| {
        let a=alcance_api(db,c,&contexto,&datos)?;let registro=registro.as_deref().map(id).transpose()?;
        let fila=transaccion_empresa(db,a.empresa,|db| {
            let(id,_)=escribir(db,c,a,contexto.cuenta,registro,false,&datos)?;
            fila_api(db,c,a,id)
        })?;
        let id=fila["id"].as_u64().ok_or(Error::Base)?;
        Ok(api::registro(fila,registro.is_none().then_some((contexto.origen,c.ruta,id))))
    }).await
}

fn descripcion(valor: &Value) -> Result<Option<&str>, Error> {
    if valor.is_null() {
        return Ok(None);
    }
    let texto = valor
        .as_str()
        .map(str::trim)
        .filter(|v| v.chars().count() <= 500 && !v.contains('\0'))
        .ok_or(Error::Campo(
            "descripcion",
            "La descripción admite hasta 500 caracteres.",
        ))?;
    Ok((!texto.is_empty()).then_some(texto))
}

fn validar_unico(
    db: &mut Conexion,
    c: Catalogo,
    a: Alcance,
    id: Option<u64>,
    codigo: &str,
    nombre: &str,
) -> Result<(), Error> {
    let existente = db
        .exec_first::<u64, _>(
            format!(
                "SELECT id FROM {} WHERE id_empresa = ? AND codigo = ? AND id <> ?",
                c.tabla
            ),
            (a.empresa, codigo, id.unwrap_or(0)),
        )?
        .is_some();
    if existente {
        return Err(if c.categoria() {
            Error::Campo(
                "codigo",
                "Ya existe una categoría con este código en tu empresa.",
            )
        } else {
            Error::Conflicto("El código o código de barras ya existe en esta empresa.")
        });
    }
    if c.categoria() {
        let normalizar = |s: &str| {
            s.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        let nombres: Vec<String> = db.exec(
            "SELECT nombre FROM inv_categorias WHERE id_empresa = ? AND id <> ?",
            (a.empresa, id.unwrap_or(0)),
        )?;
        let buscado = normalizar(nombre);
        if nombres.iter().any(|n| normalizar(n) == buscado) {
            return Err(Error::Campo(
                "nombre",
                "Ya existe una categoría con este nombre en tu empresa.",
            ));
        }
    } else if matches!(c.clave, "marcas" | "unidades")
        && db
            .exec_first::<u64, _>(
                format!(
                    "SELECT id FROM {} WHERE id_empresa = ? AND nombre = ? AND id <> ?",
                    c.tabla
                ),
                (a.empresa, nombre, id.unwrap_or(0)),
            )?
            .is_some()
    {
        return Err(Error::Campo(
            "nombre",
            "Ya existe un registro con este nombre en tu empresa.",
        ));
    }
    Ok(())
}

fn bodega_principal(
    db: &mut Conexion,
    a: Alcance,
    id: Option<u64>,
    activa: bool,
    marcar: bool,
) -> Result<bool, Error> {
    let principal = db.exec_first::<u64, _>(
        "SELECT id FROM inv_bodegas WHERE id_empresa = ? AND es_principal = TRUE",
        (a.empresa,),
    )?;
    if !activa {
        if let Some(id) = id {
            if db.exec_first::<u64,_>("SELECT id FROM inv_existencias WHERE id_empresa = ? AND id_bodega = ? AND cantidad > 0 LIMIT 1",(a.empresa,id))?.is_some() {
                return Err(Error::Campo("activo","Lleva la existencia a cero antes de cambiar este campo."));
            }
        }
        if marcar || (id.is_some() && principal == id) {
            return Err(Error::Campo(
                "es_principal",
                "La bodega principal debe estar activa. Designa otra bodega antes de desactivarla.",
            ));
        }
        if id.is_none() && principal.is_none() {
            return Err(Error::Campo(
                "activo",
                "Registra una bodega activa para que pueda ser la principal de la empresa.",
            ));
        }
        return Ok(false);
    }
    let nueva_principal = marcar || principal.is_none() || principal == id;
    if nueva_principal && let Some(anterior) = principal.filter(|p| Some(*p) != id) {
        let marca = marca(db);
        db.exec_drop(&format!("UPDATE inv_bodegas SET es_principal = NULL,id_usuario_modificacion = ?,updated_at = {marca}
            WHERE id_empresa = ? AND id = ?"),(a.usuario,a.empresa,anterior))?;
    }
    Ok(nueva_principal)
}

fn validar_cuentas(db: &mut Conexion, empresa: u64, datos: &Value) -> Result<Value, Error> {
    let entrada = datos.as_object().ok_or(Error::Campo(
        "cuentas",
        "Selecciona al menos una cuenta contable.",
    ))?;
    let mut salida = Map::new();
    for (rol, valor) in entrada {
        let Some((clave, _, clase)) = CUENTAS_PRODUCTO.iter().find(|(clave, _, _)| rol == clave)
        else {
            return Err(Error::Campo(
                "cuentas",
                "El tipo de cuenta no está disponible.",
            ));
        };
        let Some(id) = opcional_id(valor, "cuentas")
            .map_err(|err| err.con_ruta(format!("cuentas.{clave}")))?
        else {
            continue;
        };
        if db.exec_first::<u64,_>("SELECT id FROM co_cuentas WHERE id_empresa = ? AND id = ? AND clase = ? AND activo = TRUE AND auxiliar = TRUE",
            (empresa,id,clase))?.is_none() {
            return Err(Error::Campo("cuentas","Selecciona una cuenta auxiliar activa, de la clase indicada y de esta empresa.")
                .con_ruta(format!("cuentas.{clave}")));
        }
        salida.insert(rol.clone(), json!(id));
    }
    if salida.is_empty() {
        return Err(Error::Campo(
            "cuentas",
            "Selecciona al menos una cuenta contable.",
        ));
    }
    Ok(Value::Object(salida))
}

fn asignar_categorias(
    db: &mut Conexion,
    a: Alcance,
    plantilla: u64,
    activa: bool,
    datos: &Value,
) -> Result<(), Error> {
    let invalida = || {
        Error::Campo(
            "id_categorias",
            "Elige categorías activas de tu empresa que estén libres o ya vinculadas a esta plantilla. La plantilla debe estar activa para agregar categorías.",
        )
    };
    let mut deseadas = BTreeSet::new();
    for valor in datos.as_array().ok_or_else(invalida)? {
        let Some(id) = opcional_id(valor, "id_categorias")? else {
            continue;
        };
        if !deseadas.insert(id) {
            return Err(invalida());
        }
    }
    let filas: Vec<(u64, bool, Option<u64>)> = db.exec(
        "SELECT id,activo,id_plantilla_contable FROM inv_categorias WHERE id_empresa = ? AND
        (id_plantilla_contable = ? OR (id_plantilla_contable IS NULL AND activo = TRUE))",
        (a.empresa, plantilla),
    )?;
    if deseadas.iter().any(|id| {
        !filas.iter().any(|(fila, vigente, actual)| {
            fila == id && (*actual == Some(plantilla) || (activa && *vigente && actual.is_none()))
        })
    }) {
        return Err(invalida());
    }
    let marca = marca(db);
    let sql = format!("UPDATE inv_categorias SET id_plantilla_contable = ?, id_usuario_modificacion = ?, updated_at = {marca}
        WHERE id_empresa = ? AND id = ?");
    for (id, _, actual) in filas {
        let siguiente = deseadas.contains(&id).then_some(plantilla);
        if siguiente != actual {
            db.exec_drop(&sql, (siguiente, a.usuario, a.empresa, id))?;
        }
    }
    Ok(())
}
