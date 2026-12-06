use std::collections::HashMap;

use axum::{
    Extension, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
};
use serde_json::{Value, json};

use super::{
    Seccion,
    api::{self, Accion},
    bandera, codigo, convertir, persistir_en, transaccion_empresa, validar_id,
};
use crate::{
    modulos::configuracion::administracion::Error,
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

pub(super) fn rutas() -> Router<Estado> {
    let cuentas = Router::new()
        .route("/api/v1/contabilidad/cuentas", get(indice).post(guardar))
        .route(
            "/api/v1/contabilidad/cuentas/{registro}",
            get(detalle).put(actualizar),
        )
        .layer(Extension(Seccion::Cuentas));
    let periodos = Router::new()
        .route("/api/v1/contabilidad/periodos", get(indice).post(guardar))
        .route("/api/v1/contabilidad/periodos/{registro}", get(detalle))
        .route(
            "/api/v1/contabilidad/periodos/{registro}/cerrar",
            post(actualizar),
        )
        .layer(Extension(Seccion::Periodos));
    let centros = Router::new()
        .route(
            "/api/v1/contabilidad/centros-costos",
            get(indice).post(guardar),
        )
        .route(
            "/api/v1/contabilidad/centros-costos/{registro}",
            get(detalle).put(actualizar),
        )
        .layer(Extension(Seccion::Centros));
    cuentas
        .merge(periodos)
        .merge(centros)
        .layer(DefaultBodyLimit::max(128 * 1024))
}

fn consulta(db: &Conexion, seccion: Seccion) -> (String, String) {
    let tabla = seccion.tabla();
    let objeto = db.sql("JSON_OBJECT", "json_build_object");
    let texto = db.sql("CHAR", "TEXT");
    let campos = match seccion {
        Seccion::Cuentas => "'codigo',r.codigo,'clase',r.clase,'id_padre',r.id_padre,'auxiliar',r.auxiliar,
            'efectivo',r.efectivo,'activo',r.activo,'codigo_padre',padre.codigo,'padre',padre.nombre".into(),
        Seccion::Periodos => format!("'desde',r.desde,'hasta',r.hasta,'cerrado_at',CAST(r.cerrado_at AS {texto}),'motivo_cierre',r.motivo_cierre"),
        Seccion::Centros => "'codigo',r.codigo,'descripcion',r.descripcion,'activo',r.activo".into(),
    };
    let columnas = format!("CAST({objeto}('id',r.id,'id_empresa',r.id_empresa,'nombre',r.nombre,
        'id_usuario_creacion',r.id_usuario_creacion,'id_usuario_modificacion',r.id_usuario_modificacion,
        'created_at',CAST(r.created_at AS {texto}),'updated_at',CAST(r.updated_at AS {texto}),{campos}) AS {texto})");
    let union = if seccion == Seccion::Cuentas {
        "LEFT JOIN co_cuentas padre ON padre.id_empresa=r.id_empresa AND padre.id=r.id_padre"
    } else {
        ""
    };
    (
        columnas,
        format!("FROM {tabla} r {union} WHERE r.id_empresa=?"),
    )
}

fn presentar(mut datos: Value) -> Value {
    for campo in ["activo", "auxiliar", "efectivo"] {
        if let Some(valor) = datos.get_mut(campo) {
            *valor = json!(bandera(valor).unwrap_or(false));
        }
    }
    datos
}

fn ficha(db: &mut Conexion, empresa: u64, seccion: Seccion, id: u64) -> Result<Value, Error> {
    validar_id(id).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    let (columnas, fuente) = consulta(db, seccion);
    let dato: String = db
        .exec_first(
            format!("SELECT {columnas} {fuente} AND r.id=?"),
            (empresa, id),
        )?
        .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
    Ok(presentar(convertir(&dato)?))
}

async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(seccion): Extension<Seccion>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    api::ejecutar(
        estado,
        headers,
        seccion.permiso(),
        Accion::Leer,
        move |db, contexto| {
            let lista = api::Lista::leer(&q)?;
            let (columnas, mut fuente) = consulta(db, seccion);
            let mut parametros = vec![contexto.empresa.into()];
            if !lista.busqueda.is_empty() {
                let patron = format!("%{}%", lista.busqueda.to_lowercase());
                if seccion == Seccion::Periodos {
                    fuente.push_str(" AND LOWER(r.nombre) LIKE ?");
                } else {
                    fuente.push_str(" AND (LOWER(r.codigo) LIKE ? OR LOWER(r.nombre) LIKE ?)");
                    parametros.push(patron.clone().into());
                }
                parametros.push(patron.into());
            }
            let orden = if seccion == Seccion::Periodos {
                "r.desde DESC,r.id DESC"
            } else {
                "r.codigo,r.id"
            };
            let (total, datos) = lista.consultar(db, &columnas, &fuente, orden, parametros)?;
            Ok(lista.pagina_json(
                contexto.origen,
                seccion.ruta(),
                total,
                datos.into_iter().map(presentar).collect(),
                None,
            ))
        },
    )
    .await
}

async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(seccion): Extension<Seccion>,
    Path(registro): Path<String>,
) -> Response {
    api::leer(estado, headers, seccion.permiso(), move |db, empresa, _| {
        let id = api::id_ruta(&registro)?;
        Ok(api::registro(ficha(db, empresa, seccion, id)?, None))
    })
    .await
}

async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(seccion): Extension<Seccion>,
    request: Request,
) -> Response {
    recibir(estado, headers, seccion, None, request).await
}

async fn actualizar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Extension(seccion): Extension<Seccion>,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    recibir(estado, headers, seccion, Some(registro), request).await
}

async fn recibir(
    estado: Estado,
    headers: HeaderMap,
    seccion: Seccion,
    registro: Option<String>,
    request: Request,
) -> Response {
    let datos = match api::documento(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    let accion = if registro.is_some() {
        Accion::Actualizar
    } else {
        Accion::Escribir
    };
    api::ejecutar(
        estado,
        headers,
        seccion.permiso(),
        accion,
        move |db, contexto| {
            let id = registro.as_deref().map(api::id_ruta).transpose()?;
            if seccion == Seccion::Cuentas && id.is_none() {
                codigo(&datos)?;
            }
            let (id, ficha) = transaccion_empresa(db, contexto.empresa, |db| {
                let (id, _) =
                    persistir_en(db, seccion, contexto.empresa, contexto.usuario, id, &datos)?;
                Ok((id, ficha(db, contexto.empresa, seccion, id)?))
            })?;
            Ok(api::registro(
                ficha,
                registro
                    .is_none()
                    .then_some((contexto.origen, seccion.ruta(), id)),
            ))
        },
    )
    .await
}
