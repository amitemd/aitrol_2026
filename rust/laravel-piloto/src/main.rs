mod catalogo;

use laravel::http::IntoResponse;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use std::process::ExitCode;

struct Paginas;
impl inertia::Middleware for Paginas {}

fn main() -> ExitCode {
    Application::configure()
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(Paginas));
            });
        })
        .with_routing(|routing, _| {
            routing.web(rutas);
        })
        .run()
}

fn rutas(router: &mut Router) {
    router.get("/", listado);
    router.get("/piloto.js", async || {
        (
            [("content-type", "text/javascript; charset=utf-8")],
            include_str!("../public/inertia-formularios.js"),
        )
            .into_response()
    });
    router.get("/piloto.css", async || {
        (
            [("content-type", "text/css; charset=utf-8")],
            include_str!("../../../public/adminlte/css/adminlte.min.css"),
        )
            .into_response()
    });
}

async fn listado(request: Request) -> laravel::Result<inertia::Response> {
    let catalogo::Pagina {
        q,
        tipo,
        estado,
        filas,
        enlaces,
    } = catalogo::buscar(|clave| request.query(clave));
    inertia::render(
        "Formularios/Buscar",
        props! {
            ruta => "/",
            q, tipo, estado, filas, enlaces,
            tipos => [("", "Todos los tipos"), ("sistema", "Plantillas del sistema"), ("clinico", "Formularios clínicos")],
            estados => [("", "Todos los estados"), ("original", "Original")],
            biblioteca => "",
            nueva => ""
        },
    )
}
