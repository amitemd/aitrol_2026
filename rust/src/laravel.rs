use std::{io, net::SocketAddr, time::Duration};

use axum::{
    body::Body,
    extract::Request,
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, Version, header},
    response::{IntoResponse, Response},
};
use hyper_util::{
    client::legacy::{Client, connect::HttpConnector},
    rt::TokioExecutor,
};

#[derive(Clone)]
pub struct Laravel {
    address: SocketAddr,
    client: Client<HttpConnector, Body>,
}

impl Laravel {
    pub fn new(listener: SocketAddr, address: SocketAddr) -> io::Result<Self> {
        if !address.ip().is_loopback()
            || !listener.ip().is_loopback()
            || address.port() == 0
            || address.port() == listener.port()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Rust y Laravel deben usar direcciones locales y puertos distintos",
            ));
        }

        let mut connector = HttpConnector::new();
        connector.set_connect_timeout(Some(Duration::from_secs(5)));

        Ok(Self {
            address,
            client: Client::builder(TokioExecutor::new())
                .pool_max_idle_per_host(0)
                .build(connector),
        })
    }

    pub async fn forward(&self, peer: SocketAddr, original: Uri, mut request: Request) -> Response {
        if request.method() == Method::CONNECT || request.headers().contains_key(header::UPGRADE) {
            return StatusCode::NOT_IMPLEMENTED.into_response();
        }

        let Ok(target) = upstream_uri(self.address, &original) else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        *request.uri_mut() = target;
        *request.version_mut() = Version::HTTP_11;

        let headers = request.headers_mut();
        remove_connection_headers(headers);
        // PHP's local server closes the upstream connection after each response.
        headers.insert(header::CONNECTION, HeaderValue::from_static("close"));
        headers.remove("forwarded");
        for name in ["x-forwarded-for", "x-forwarded-host", "x-forwarded-port", "x-forwarded-prefix", "x-forwarded-proto", "x-real-ip"] {
            headers.remove(name);
        }
        if let Ok(value) = HeaderValue::from_str(&peer.ip().to_string()) {
            headers.insert("x-forwarded-for", value);
        }
        headers.insert("x-forwarded-proto", HeaderValue::from_static("http"));

        match self.client.request(request).await {
            Ok(response) => {
                let (mut parts, body) = response.into_parts();
                remove_connection_headers(&mut parts.headers);
                Response::from_parts(parts, Body::new(body))
            }
            Err(_) => (StatusCode::BAD_GATEWAY, "Laravel no está disponible en el puerto interno.").into_response(),
        }
    }
}

fn upstream_uri(address: SocketAddr, original: &Uri) -> Result<Uri, axum::http::Error> {
    Uri::builder()
        .scheme("http")
        .authority(address.to_string())
        .path_and_query(original.path_and_query().map_or("/", |value| value.as_str()))
        .build()
}

fn remove_connection_headers(headers: &mut HeaderMap) {
    let nominated: Vec<HeaderName> = headers.get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|name| HeaderName::from_bytes(name.trim().as_bytes()).ok())
        .collect();
    for name in nominated {
        headers.remove(name);
    }
    for name in ["connection", "keep-alive", "proxy-authenticate", "proxy-authorization", "proxy-connection", "te", "trailer", "transfer-encoding", "upgrade"] {
        headers.remove(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::to_bytes, routing::post};
    use tokio::net::TcpListener;

    #[test]
    fn sends_original_path_and_query_only_to_the_configured_address() {
        let address = "127.0.0.1:8082".parse().unwrap();
        let original = "http://otro.local/aitrol/archivo%2F1?q=a%20b&q=c".parse().unwrap();
        let target = upstream_uri(address, &original).unwrap();
        assert_eq!(target.to_string(), "http://127.0.0.1:8082/aitrol/archivo%2F1?q=a%20b&q=c");
    }

    #[test]
    fn preserves_sessions_and_laravel_response_headers() {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONNECTION, HeaderValue::from_static("keep-alive, X-Interno"));
        headers.insert("x-interno", HeaderValue::from_static("solo un salto"));
        headers.append(header::SET_COOKIE, HeaderValue::from_static("session=one; HttpOnly"));
        headers.append(header::SET_COOKIE, HeaderValue::from_static("XSRF-TOKEN=two"));
        headers.insert(header::LOCATION, HeaderValue::from_static("http://127.0.0.1:8081/login"));
        headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("script-src 'nonce-test'"));
        remove_connection_headers(&mut headers);

        assert!(headers.get(header::CONNECTION).is_none());
        assert!(headers.get("x-interno").is_none());
        assert_eq!(headers.get_all(header::SET_COOKIE).iter().count(), 2);
        assert_eq!(headers[header::LOCATION], "http://127.0.0.1:8081/login");
        assert_eq!(headers[header::CONTENT_SECURITY_POLICY], "script-src 'nonce-test'");
    }

    #[tokio::test]
    async fn forwards_upload_and_session_cookie_without_following_redirect() {
        async fn backend(request: Request) -> Response {
            assert_eq!(request.uri().query(), Some("id=123"));
            assert_eq!(request.headers()[header::CONNECTION], "close");
            assert_eq!(request.headers()[header::HOST], "127.0.0.1:8081");
            assert_eq!(request.headers()[header::COOKIE], "session=antigua");
            assert_eq!(request.headers()["x-forwarded-for"], "127.0.0.1");
            assert_eq!(request.headers()[header::CONTENT_TYPE], "application/xml");
            let body = to_bytes(request.into_body(), 64).await.unwrap();
            assert_eq!(body.as_ref(), b"<factura/>");

            let mut response = StatusCode::SEE_OTHER.into_response();
            response.headers_mut().insert(header::LOCATION, HeaderValue::from_static("/facturas/123"));
            response.headers_mut().append(header::SET_COOKIE, HeaderValue::from_static("session=nueva; HttpOnly"));
            response
        }

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let gateway = Laravel::new("127.0.0.1:0".parse().unwrap(), address).unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, Router::new().route("/facturas/archivo", post(backend))).await.unwrap();
        });
        let original: Uri = "/facturas/archivo?id=123".parse().unwrap();
        let request = axum::http::Request::builder()
            .method(Method::POST)
            .uri(original.clone())
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::CONTENT_TYPE, "application/xml")
            .header(header::COOKIE, "session=antigua")
            .header("x-forwarded-for", "192.0.2.123")
            .body(Body::from("<factura/>"))
            .unwrap();
        let response = gateway.forward("127.0.0.1:12345".parse().unwrap(), original, request).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()[header::LOCATION], "/facturas/123");
        assert_eq!(response.headers()[header::SET_COOKIE], "session=nueva; HttpOnly");
        server.abort();
    }
}
