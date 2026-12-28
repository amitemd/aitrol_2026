use std::fmt::Write;

use axum::{
    extract::{Request, State},
    http::{Method, StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Redirect, Response},
};

use crate::{
    modulos::panel::presentacion::ESTILOS_BASE,
    nativo::{self, Estado},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    Error, RUTA, bancos,
    datos::{self, AccesoLimitado},
    transferencias, vista,
};

pub(crate) async fn limitar_operacion(
    State(estado): State<Estado>,
    req: Request,
    next: Next,
) -> Response {
    let ruta = req.uri().path();
    if matches!(
        ruta,
        "/" | "/idioma" | "/logout" | "/login" | "/panel-anterior" | "/registro"
    ) || ruta.starts_with("/registro/")
    {
        return next.run(req).await;
    }
    let Some(usuario) = nativo::id_sesion(&estado, req.headers()) else {
        return next.run(req).await;
    };
    let base = estado.base.clone();
    let ruta = ruta.to_owned();
    let selector = req.method() == Method::GET
        && (ruta.starts_with("/selectores/") || ruta.starts_with("/configuracion/selectores/"));
    let acceso = tokio::task::spawn_blocking(move || -> mysql::Result<Option<&'static str>> {
        let mut db = Conexion::abrir(base)?;
        if datos::acceso_limitado(&mut db, usuario)?.is_some() {
            return Ok(Some("Activa la suscripción para usar esta opción."));
        }
        if let Some(empresa) = db.exec_first::<u64, _>(
            "SELECT id_empresa FROM users WHERE id=? AND activo AND id_empresa IS NOT NULL",
            (usuario,),
        )? && let Some(prueba) = super::prueba::activa(&mut db, empresa)?
            && let Some(alcance) = prueba.alcance(&mut db)?
            && !selector
            && !alcance.permite(&ruta)
        {
            return Ok(Some("Esta opción no está incluida en tu plan de prueba."));
        }
        Ok(None)
    })
    .await;
    match acceso {
        Ok(Ok(None)) => next.run(req).await,
        Ok(Ok(Some(_))) if req.method() == Method::GET && !nativo::espera_json(req.headers()) => {
            Redirect::to("/").into_response()
        }
        Ok(Ok(Some(mensaje))) => nativo::error_json(StatusCode::FORBIDDEN, "suscripcion", mensaje),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub(crate) fn panel_previo(
    db: &mut Conexion,
    estado: &Estado,
    usuario: u64,
    idioma: &str,
) -> mysql::Result<Option<Response>> {
    let Some(acceso) = datos::acceso_limitado(db, usuario)? else {
        return Ok(None);
    };
    let mut respuesta = match opciones_pago(db, estado, usuario, acceso) {
        Ok((titulo, contenido)) => pagina(titulo, &contenido, idioma).into_response(),
        Err(error) => error.respuesta(idioma),
    };
    respuesta.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok(Some(respuesta))
}

fn opciones_pago(
    db: &mut Conexion,
    estado: &Estado,
    usuario: u64,
    acceso: AccesoLimitado,
) -> Result<(&'static str, String), Error> {
    if matches!(acceso, AccesoLimitado::Vencido(_))
        && !datos::es_cuenta(db, usuario)?
        && !datos::es_secundaria(db, usuario)?
    {
        return Ok((
            "Suscripción vencida",
            "<p>Contacta al administrador de tu empresa para renovar el acceso.</p>".into(),
        ));
    }
    let cuenta = datos::cuenta(db, usuario)?;
    if !cuenta.verificada {
        return Ok((
            "Confirma tu correo",
            format!(
                r#"<p>Confirma tu correo para continuar con la contratación.</p><a class="btn btn-primary" href="{RUTA}">Confirmar correo</a>"#
            ),
        ));
    }
    let empresas = datos::empresas(db, &cuenta)?;
    let empresa = empresas.iter().find(|e| match acceso {
        AccesoLimitado::Alta => e.empresa.is_none(),
        AccesoLimitado::Vencido(id) => e.empresa == Some(id),
    });
    if let Some(id) = empresa.and_then(|e| e.pagado) {
        return Ok((
            "Completa el registro",
            format!(
                r#"<p>Tu pago está confirmado. Ingresa los datos de tu empresa para abrir Aitrol.</p><a class="btn btn-primary" href="/registro/completar/{id}">Registrar empresa</a>"#
            ),
        ));
    }
    if let Some(id) = empresa.and_then(|e| e.pendiente) {
        let pago = datos::pago(db, &cuenta, id)?;
        let mut contenido = vista::formulario_pago_pendiente(&pago);
        if pago.modo == "transfer" {
            if matches!(acceso, AccesoLimitado::Alta)
                && pago.prueba_hasta.unwrap_or(0) > datos::ahora(db)?
            {
                write!(contenido, r#"<a class="btn btn-primary" href="/registro/completar/{id}">Configurar empresa y empezar la prueba</a>"#).unwrap();
            } else {
                contenido.push_str("<p>El acceso temporal ha terminado.</p>");
            }
            return Ok(("Transferencia en revisión", contenido));
        }
        return Ok(("Completa tu pago", contenido));
    }
    let renovacion = match acceso {
        AccesoLimitado::Alta => None,
        AccesoLimitado::Vencido(_) => Some(empresa.ok_or(Error::Prohibido)?.id),
    };
    let titulo = if renovacion.is_some() {
        "Renueva tu plan"
    } else {
        "Elige tu plan"
    };
    let planes = datos::planes(db)?;
    let banco = bancos::vigente(db)?.is_some();
    let mut contenido = if estado.registro.disponible() {
        vista::formulario_planes(&planes, estado.registro.modo(), renovacion)
    } else if banco {
        format!(
            "<fieldset disabled>{}</fieldset>",
            vista::opciones_planes(&planes)
        )
    } else {
        "<p>Los pagos con PayPhone todavía no están disponibles.</p>".into()
    };
    if planes.iter().any(|p| p.activo) {
        contenido.push_str(&transferencias::enlace(banco, renovacion));
    }
    Ok((titulo, contenido))
}

fn pagina(titulo: &str, contenido: &str, idioma: &str) -> Html<String> {
    let mut indicadores = String::new();
    for (icono, etiqueta) in [
        ("bi-cart3", "Ventas netas"),
        ("bi-bag-check", "Compras netas"),
        ("bi-bank", "Caja y bancos"),
        ("bi-receipt", "Cartera vencida"),
        ("bi-wallet2", "Cuentas por pagar"),
    ] {
        write!(indicadores, r#"<article class="dashboard-card dashboard-metric"><div class="dashboard-metric-heading"><i class="bi {icono}" aria-hidden="true"></i><h2>{etiqueta}</h2></div><div class="dashboard-value"><span aria-hidden="true">—</span><span class="visually-hidden">Sin datos</span></div></article>"#).unwrap();
    }
    let titulo = e(titulo);
    Html(format!(
        r#"<!doctype html><html lang="{idioma}"><head>
    <meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Panel general · Aitrol</title><link rel="icon" href="/favicon.ico">{ESTILOS_BASE}
    <link rel="stylesheet" href="/aitrol-brand.css"><link rel="stylesheet" href="/panel-administrativo.css">
    <link rel="stylesheet" href="/suscripcion-panel.css"><script src="/suscripcion-panel.js" defer></script>
    </head><body class="suscripcion-panel bg-body-tertiary">
    <header class="suscripcion-barra"><div class="container-fluid d-flex align-items-center justify-content-between gap-2">
        <a class="suscripcion-marca" href="/"><img src="/aitrol-icon.png" width="36" height="36" alt=""><strong>AITROL</strong></a>
        <form method="post" action="/logout"><button class="btn btn-outline-light btn-sm">Cerrar sesión</button></form>
    </div></header>
    <main class="container-fluid suscripcion-contenido">
        <header class="dashboard-heading"><div><h1>Panel general</h1><p>Vista de solo lectura</p></div>
        <button class="btn btn-primary" type="button" data-suscripcion-abrir aria-haspopup="dialog" aria-controls="suscripcion-dialogo">{titulo}</button></header>
        <section class="dashboard-metrics" aria-label="Indicadores">{indicadores}</section>
        <section class="dashboard-card dashboard-panel suscripcion-evolucion"><header class="dashboard-panel-heading"><h2><i class="bi bi-graph-up me-2" aria-hidden="true"></i>Evolución mensual</h2></header>
        <div class="suscripcion-grafico"><p class="mb-0">Aquí aparecerán los movimientos de tu empresa.</p></div></section>
    </main>
    <dialog id="suscripcion-dialogo" class="suscripcion-dialogo" aria-labelledby="suscripcion-titulo" open>
        <div class="suscripcion-dialogo-cabecera"><span class="suscripcion-dialogo-icono"><i class="bi bi-credit-card" aria-hidden="true"></i></span>
        <h2 id="suscripcion-titulo" class="mb-0 fs-4">{titulo}</h2>
        <form method="dialog" class="ms-auto"><button type="submit" class="btn-close" aria-label="Cerrar" autofocus></button></form></div>
        <div class="suscripcion-dialogo-cuerpo">{contenido}</div>
    </dialog></body></html>"#
    ))
}
