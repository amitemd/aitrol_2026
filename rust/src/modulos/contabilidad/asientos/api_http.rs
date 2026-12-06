use std::collections::HashMap;

use axum::{
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde_json::{Value, json};

use super::{
    super::{
        api::{self, Accion},
        balance::decimal,
        convertir,
    },
    ASIENTOS, CLAVE, RUTA_ASIENTOS, registrar, registrar_reversion,
};
use crate::{
    modulos::{configuracion::administracion::Error, panel::infraestructura},
    nativo::Estado,
    persistencia::{Conexion, Consulta},
};

fn columnas(db: &Conexion) -> String {
    let objeto = db.sql("JSON_OBJECT", "json_build_object");
    let texto = db.sql("CHAR", "TEXT");
    format!("CAST({objeto}('id',a.id,'id_empresa',a.id_empresa,'id_periodo',a.id_periodo,
        'id_reversa_de',a.id_reversa_de,'numero',a.numero,'fecha',a.fecha,'concepto',a.concepto,
        'referencia',a.referencia,'flujo',a.flujo,'total',a.total,'clave_operacion',a.clave_operacion,
        'origen',a.origen,'id_origen',a.id_origen,'id_usuario_creacion',a.id_usuario_creacion,
        'id_usuario_modificacion',a.id_usuario_modificacion,'created_at',CAST(a.created_at AS {texto}),
        'updated_at',CAST(a.updated_at AS {texto}),'periodo',p.nombre,'id_reversion',r.id,
        'numero_reversion',r.numero) AS {texto})")
}

fn presentar(mut registro: Value) -> Result<Value, Error> {
    let total = registro["total"].as_u64().ok_or(Error::Base)?;
    registro["total"] = json!(decimal(i128::from(total)));
    Ok(registro)
}

fn ficha(db: &mut Conexion, empresa: u64, id: u64) -> Result<Value, Error> {
    let columnas = columnas(db);
    let texto = db.sql("CHAR", "TEXT");
    let metadatos = api::metadatos_partida(db);
    db.lectura(|db| {
        let cabecera: String = db.exec_first(format!("SELECT {columnas} {ASIENTOS} AND a.id=?"), (empresa, id))?
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let mut cabecera = presentar(convertir(&cabecera)?)?;
        let partidas: Vec<(String, u64, String, String, String, u64, u64, String)> = db.exec(
            format!("SELECT CAST(a.fecha AS {texto}),a.numero,a.concepto,c.codigo,c.nombre,l.debe,l.haber,{metadatos}
                FROM co_lineas l JOIN co_asientos a ON a.id_empresa=l.id_empresa AND a.id=l.id_asiento
                JOIN co_cuentas c ON c.id_empresa=l.id_empresa AND c.id=l.id_cuenta
                LEFT JOIN co_centros_costos cc ON cc.id_empresa=l.id_empresa AND cc.id=l.id_centro_costo
                WHERE l.id_empresa=? AND l.id_asiento=? ORDER BY l.id"), (empresa, id),
        )?;
        let lineas = partidas.into_iter().map(|(fecha, numero, concepto, codigo, cuenta, debe, haber, extra)| {
            let mut linea = api::leer_metadatos(&extra)?;
            linea["fecha"] = json!(fecha);
            linea["numero"] = json!(numero);
            linea["concepto"] = json!(concepto);
            linea["codigo"] = json!(codigo);
            linea["cuenta"] = json!(cuenta);
            linea["debe"] = json!(decimal(i128::from(debe)));
            linea["haber"] = json!(decimal(i128::from(haber)));
            Ok(linea)
        }).collect::<Result<Vec<_>, Error>>()?;
        cabecera["lineas"] = json!(lineas);
        Ok(cabecera)
    })
}

pub(super) async fn indice(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    api::leer(estado, headers, CLAVE, move |db, empresa, origen| {
        let lista = api::Lista::leer(&q)?;
        let mut fuente = ASIENTOS.to_owned();
        let mut parametros = vec![empresa.into()];
        let periodo = if let Some(periodo) = q.get("periodo") {
            let (_, anio) = infraestructura::fecha(db)?;
            let periodo = periodo
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|periodo| (1900..=anio + 1).contains(periodo))
                .ok_or(Error::Campo("periodo", "Selecciona un período válido."))?;
            fuente.push_str(" AND a.fecha>=CAST(? AS DATE) AND a.fecha<CAST(? AS DATE)");
            parametros.extend([
                format!("{periodo:04}-01-01").into(),
                format!("{:04}-01-01", periodo + 1).into(),
            ]);
            Some(periodo)
        } else {
            None
        };
        if !lista.busqueda.is_empty() {
            let patron = format!("%{}%", lista.busqueda.to_lowercase());
            fuente.push_str(" AND (LOWER(a.concepto) LIKE ? OR LOWER(a.referencia) LIKE ?)");
            parametros.extend([patron.clone().into(), patron.into()]);
        }
        let columnas = columnas(db);
        let (total, datos) = lista.consultar(
            db,
            &columnas,
            &fuente,
            "a.fecha DESC,a.numero DESC",
            parametros,
        )?;
        let datos = datos
            .into_iter()
            .map(presentar)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(lista.pagina_json(origen, RUTA_ASIENTOS, total, datos, periodo))
    })
    .await
}

pub(super) async fn detalle(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
) -> Response {
    api::leer(estado, headers, CLAVE, move |db, empresa, _| {
        Ok(api::registro(
            ficha(db, empresa, api::id_ruta(&registro)?)?,
            None,
        ))
    })
    .await
}

pub(super) async fn guardar(
    State(estado): State<Estado>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let datos = match api::documento(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    api::ejecutar(
        estado,
        headers,
        CLAVE,
        Accion::Escribir,
        move |db, contexto| {
            let (id, repetido) = registrar(db, contexto.empresa, contexto.usuario, &datos)?;
            Ok(api::registro(
                ficha(db, contexto.empresa, id)?,
                (!repetido).then_some((contexto.origen, RUTA_ASIENTOS, id)),
            ))
        },
    )
    .await
}

pub(super) async fn revertir(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path(registro): Path<String>,
    request: Request,
) -> Response {
    let datos = match api::documento(request).await {
        Ok(datos) => datos,
        Err(error) => return error,
    };
    api::ejecutar(
        estado,
        headers,
        CLAVE,
        Accion::Actualizar,
        move |db, contexto| {
            let id = registrar_reversion(
                db,
                contexto.empresa,
                contexto.usuario,
                api::id_ruta(&registro)?,
                &datos,
            )?;
            Ok(api::registro(ficha(db, contexto.empresa, id)?, None))
        },
    )
    .await
}
