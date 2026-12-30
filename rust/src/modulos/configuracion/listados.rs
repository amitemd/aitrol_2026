use std::collections::HashMap;

#[cfg(test)]
use axum::extract::Query;
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
#[cfg(test)]
use serde_json::Value;
use serde_json::json;

pub(in crate::modulos) fn cabeceras_listado(respuesta: &mut Response) {
    use axum::http::HeaderValue;
    respuesta
        .headers_mut()
        .append("vary", HeaderValue::from_static("X-Inertia"));
    respuesta.headers_mut().insert(
        "cache-control",
        HeaderValue::from_static("private, no-store"),
    );
}

pub(in crate::modulos) fn respuesta_listado(
    ruta: &str,
    filtros: &HashMap<String, String>,
    html: String,
    activo: bool,
) -> Response {
    let mut url = ruta.to_owned();
    for nombre in [
        "q",
        "desde",
        "hasta",
        "comprobante",
        "destino",
        "id_cuenta",
        "id_extracto",
        "conciliado",
        "abierta",
        "activo",
        "per_page",
        "page",
    ] {
        if let Some(valor) = filtros.get(nombre).filter(|v| !v.is_empty()) {
            url.push(if url.len() == ruta.len() { '?' } else { '&' });
            url.push_str(nombre);
            url.push('=');
            url.push_str(&crate::modulos::comercial::codificar_busqueda(valor));
        }
    }
    let mut respuesta = if activo {
        (
            [("x-inertia", "true")],
            Json(json!({
                "component": "Administracion/Listado",
                "version": crate::modulos::configuracion::vista::VERSION,
                "url": url, "props": {"ruta": ruta, "listado": html, "errors": {}}
            })),
        )
            .into_response()
    } else {
        (StatusCode::CONFLICT, [("x-inertia-location", url)]).into_response()
    };
    cabeceras_listado(&mut respuesta);
    respuesta
}

#[tokio::test]
async fn visitas_comerciales_preservan_filtros_y_descartan_datos_al_desactivar() {
    let filtros = HashMap::from([
        ("q".into(), "A&B".into()),
        ("comprobante".into(), "factura".into()),
        ("destino".into(), "gasto".into()),
        ("page".into(), "2".into()),
    ]);
    let ruta = "/compras/documentos";
    let respuesta = respuesta_listado(ruta, &filtros, "autorizado".into(), true);
    assert_eq!(respuesta.headers()["x-inertia"], "true");
    assert_eq!(respuesta.headers()["cache-control"], "private, no-store");
    let bytes = axum::body::to_bytes(respuesta.into_body(), 4096)
        .await
        .unwrap();
    let pagina: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(pagina["component"], "Administracion/Listado");
    assert_eq!(pagina["props"]["listado"], "autorizado");
    let url = pagina["url"].as_str().unwrap();
    let consulta = Query::<HashMap<String, String>>::try_from_uri(&url.parse().unwrap()).unwrap();
    assert_eq!(consulta.0, filtros);
    let recarga = respuesta_listado(ruta, &filtros, "privado".into(), false);
    assert_eq!(recarga.status(), StatusCode::CONFLICT);
    assert_eq!(recarga.headers()["x-inertia-location"], url);
    assert!(
        axum::body::to_bytes(recarga.into_body(), 4096)
            .await
            .unwrap()
            .is_empty()
    );
}
