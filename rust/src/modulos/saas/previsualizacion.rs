use std::fmt::Write;

use axum::{
    extract::{Request, State},
    http::{Method, StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Redirect, Response},
};

use crate::{
    modulos::panel::{Cabecera, infraestructura, presentacion},
    nativo::{self, Estado},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    Error, RUTA, bancos,
    datos::{self, AccesoLimitado},
    planes::Condiciones,
    transferencias, vista,
};

pub(crate) async fn limitar_operacion(
    State(estado): State<Estado>,
    req: Request,
    next: Next,
) -> Response {
    let ruta = req.uri().path();
    if matches!(*req.method(), Method::GET | Method::HEAD)
        && crate::recursos_publicos::es_recurso_adminlte(ruta)
    {
        return next.run(req).await;
    }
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
        if !selector && let Some(empresa) = db.exec_first::<u64, _>(
            "SELECT id_empresa FROM users WHERE id=? AND activo AND id_empresa IS NOT NULL
             AND NOT (is_admin AND is_admin_global)",
            (usuario,),
        )? && let Some(alcance) = super::prueba::Alcance::vigente(&mut db, empresa)?
            && !alcance.permite(&ruta)
        {
            return Ok(Some("Esta opción no está incluida en el plan de tu empresa."));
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
        Ok(vista) => {
            let cabecera = cabecera_previa(db, usuario, vista.plan.as_ref())?;
            pagina(&cabecera, vista.titulo, &vista.contenido, idioma).into_response()
        }
        Err(error) => error.respuesta(idioma),
    };
    respuesta.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok(Some(respuesta))
}

fn cabecera_previa(
    db: &mut Conexion,
    usuario: u64,
    plan: Option<&Condiciones>,
) -> mysql::Result<Cabecera> {
    let (nombre, correo): (String, String) = db
        .exec_first("SELECT name, email FROM users WHERE id = ? AND activo", (usuario,))?
        .unwrap_or_default();
    let (_, anio) = infraestructura::fecha(db)?;
    let mut menu = infraestructura::catalogo_menu(db)?;
    let padres_catalogo = infraestructura::padres_menu(&menu);
    menu.retain(|opcion| !opcion.solo_administrador
        && !matches!(opcion.ruta.as_deref(), Some("ambulatorio.index" | "hospitalizacion.index")));
    let seleccion = plan.map_or(Some(&[][..]), |plan| plan.opciones.as_deref());
    if let Some(seleccion) = seleccion {
        infraestructura::filtrar_menu_por_plan(&mut menu, &padres_catalogo, seleccion);
    }
    Ok(Cabecera {
        clave_espacio: String::new(),
        ambulatorio: false,
        hospitalizacion: false,
        configuracion_inicial_pendiente: false,
        nombre,
        correo,
        tiene_foto: false,
        administrador: false,
        superadministrador: false,
        cambiar_empresa: false,
        empresa: None,
        sucursales: Vec::new(),
        sucursal: None,
        periodo: anio,
        anio,
        menu,
        formularios: Vec::new(),
        ordenar_menu: false,
    })
}

struct VistaPrevia {
    titulo: &'static str,
    contenido: String,
    plan: Option<Condiciones>,
}

impl VistaPrevia {
    fn nueva(titulo: &'static str, contenido: impl Into<String>, plan: Option<Condiciones>) -> Self {
        Self { titulo, contenido: contenido.into(), plan }
    }
}

fn opciones_pago(
    db: &mut Conexion,
    estado: &Estado,
    usuario: u64,
    acceso: AccesoLimitado,
) -> Result<VistaPrevia, Error> {
    if matches!(acceso, AccesoLimitado::Vencido(_))
        && !datos::es_cuenta(db, usuario)?
        && !datos::es_secundaria(db, usuario)?
    {
        return Ok(VistaPrevia::nueva(
            "Suscripción vencida",
            "<p>Contacta al administrador de tu empresa para renovar el acceso.</p>",
            None,
        ));
    }
    let cuenta = datos::cuenta(db, usuario)?;
    if !cuenta.verificada {
        return Ok(VistaPrevia::nueva(
            "Confirma tu correo",
            format!(
                r#"<p>Confirma tu correo para continuar con la contratación.</p><a class="btn btn-primary" href="{RUTA}">Confirmar correo</a>"#
            ),
            None,
        ));
    }
    let empresas = datos::empresas(db, &cuenta)?;
    let empresa = empresas.iter().find(|e| match acceso {
        AccesoLimitado::Alta => e.empresa.is_none(),
        AccesoLimitado::Vencido(id) => e.empresa == Some(id),
    });
    if let Some(id) = empresa.and_then(|e| e.pagado) {
        return Ok(VistaPrevia::nueva(
            "Completa el registro",
            format!(
                r#"<p>Tu pago está confirmado. Ingresa los datos de tu empresa para abrir Aitrol.</p><a class="btn btn-primary" href="/registro/completar/{id}">Registrar empresa</a>"#
            ),
            Some(datos::pago(db, &cuenta, id)?.condiciones),
        ));
    }
    if let Some(id) = empresa.and_then(|e| e.pendiente.or(e.cerrado_en_revision)) {
        let pago = datos::pago(db, &cuenta, id)?;
        let planes = datos::planes(db)?;
        let mut contenido = vista::formulario_pago_pendiente(&pago);
        if pago.modo == "transfer" {
            if matches!(acceso, AccesoLimitado::Alta)
                && pago.prueba_hasta.unwrap_or(0) > datos::ahora(db)?
            {
                write!(contenido, r#"<a class="btn btn-primary" href="/registro/completar/{id}">Configurar empresa y empezar la prueba</a>"#).unwrap();
            } else {
                contenido.push_str("<p>El acceso temporal ha terminado.</p>");
            }
            return Ok(VistaPrevia::nueva(
                "Transferencia en revisión",
                vista::con_comparacion(&pago, &planes, contenido),
                Some(pago.condiciones),
            ));
        }
        let renovacion = empresa.filter(|e| e.empresa.is_some()).map(|e| e.id);
        contenido.push_str(&transferencias::enlace(bancos::vigente(db)?.is_some(), renovacion));
        return Ok(VistaPrevia::nueva(
            "Completa tu pago",
            vista::con_comparacion(&pago, &planes, contenido),
            Some(pago.condiciones),
        ));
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
    Ok(VistaPrevia::nueva(titulo, contenido, None))
}

fn pagina(cabecera: &Cabecera, titulo: &str, contenido: &str, idioma: &str) -> Html<String> {
    let panel = presentacion::dashboard_suscripcion(cabecera, idioma, titulo);
    let titulo = e(titulo);
    let script = vista::SCRIPT_PAGO;
    let contenido = format!(
        r#"{panel}
    <dialog id="suscripcion-dialogo" class="cliente-dialog cliente-dialog-redisenado suscripcion-dialogo" aria-labelledby="suscripcion-titulo" open>
        <header class="cliente-dialog-cabecera suscripcion-dialogo-cabecera">
            <span class="clientes-icono" aria-hidden="true"><i class="bi bi-credit-card"></i></span>
            <h2 id="suscripcion-titulo">{titulo}</h2>
            <form method="dialog"><button type="submit" class="cliente-dialog-cerrar" aria-label="Cerrar" autofocus><span aria-hidden="true">×</span></button></form>
        </header>
        <div class="cliente-dialog-cuerpo suscripcion-dialogo-cuerpo">{contenido}</div>
    </dialog>{script}"#
    );
    presentacion::shell_suscripcion(cabecera, idioma, &contenido)
}
