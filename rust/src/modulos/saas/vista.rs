use super::{
    ESTILOS_SUSCRIPCION, RUTA, RUTA_ACCESO_CUENTA, RUTA_ALTA, RUTA_INGRESO,
    datos::{Cuenta, Empresa, Pago, Plan},
    planes::{Condiciones, Opcion},
};
use crate::vista_acceso::{self, escapar as e};
use axum::response::Html;
use std::{collections::BTreeMap, fmt::Write};

fn acceso(idioma: &str, titulo: &str, cuerpo: &str) -> Html<String> {
    vista_acceso::pagina(
        idioma,
        titulo,
        &format!(
            r#"<header class="access-heading"><h1 id="access-title">{}</h1></header>{cuerpo}"#,
            e(titulo)
        ),
        ESTILOS_SUSCRIPCION,
    )
}

pub(super) fn registro(idioma: &str, disponible: bool) -> Html<String> {
    let contenido = if disponible {
        r#"<p class="mb-3 text-body-secondary">Ingresa tu correo. Te enviaremos un código para empezar o continuar tu registro.</p><form method="post" action="/registro/codigo" class="access-form"><div class="access-field"><label for="email">Correo electrónico</label><input id="email" name="email" type="email" autocomplete="email" placeholder="nombre@empresa.com" maxlength="255" required autofocus></div><button type="submit" class="btn btn-primary access-button">Enviar código</button></form>"#
    } else {
        r#"<p role="status" class="access-status access-status-info">El registro de nuevas cuentas todavía no está habilitado. Comunícate con el administrador de Aitrol.</p>"#
    };
    acceso(
        idioma,
        "Registra tu empresa",
        &format!(
            r#"{contenido}<div class="mt-3"><a class="btn btn-outline-primary w-100" href="{RUTA_INGRESO}">Ya tengo cuenta</a><p class="small text-body-secondary mt-2 mb-0">Inicia sesión para agregar la empresa a tu cuenta.</p></div>"#
        ),
    )
}

pub(super) fn codigo(
    idioma: &str,
    desafio: &str,
    correo: &str,
    vinculada: bool,
    agregar_empresa: bool,
    aviso: &str,
) -> Html<String> {
    let alerta = if aviso.is_empty() {
        String::new()
    } else {
        format!(r#"<p class="access-error" role="alert">{}</p>"#, e(aviso))
    };
    let campo = if agregar_empresa {
        r#"<input type="hidden" name="agregar_empresa" value="1">"#
    } else {
        ""
    };
    let acceso_existente = if vinculada {
        ""
    } else {
        r#"<a class="access-back d-block mt-2" href="/registro/ingresar">Ya tengo cuenta. Iniciar sesión</a>"#
    };
    acceso(
        idioma,
        "Confirma tu correo",
        &format!(
            r#"{alerta}<p>Ingresa el código de 6 dígitos enviado a <strong>{}</strong>. Vence en 10 minutos.</p><form method="post" action="/registro/confirmar" class="access-form"><input type="hidden" name="desafio" value="{}"><input type="hidden" name="email" value="{}">{campo}<div class="access-field"><label for="codigo">Código de verificación</label><input id="codigo" name="codigo" inputmode="numeric" autocomplete="one-time-code" maxlength="6" pattern="[0-9]{{6}}" required autofocus></div><button type="submit" class="btn btn-primary access-button">Confirmar y continuar</button></form><a class="access-back" href="{}">Solicitar otro código</a>{acceso_existente}"#,
            e(correo),
            e(desafio),
            e(correo),
            if agregar_empresa {
                RUTA_ALTA
            } else if vinculada {
                RUTA
            } else {
                "/registro"
            }
        ),
    )
}

pub(super) fn vincular(
    idioma: &str,
    c: &Cuenta,
    disponible: bool,
    agregar_empresa: bool,
) -> Html<String> {
    let accion = if disponible {
        format!(
            r#"<form method="post" action="/registro/codigo" class="access-form">{}<button type="submit" class="btn btn-primary access-button">Enviar código</button></form>"#,
            if agregar_empresa {
                r#"<input type="hidden" name="agregar_empresa" value="1">"#
            } else {
                ""
            }
        )
    } else {
        r#"<p class="access-status access-status-info" role="status">El correo saliente o la pasarela aún no están configurados.</p>"#.into()
    };
    acceso(
        idioma,
        if agregar_empresa {
            "Confirma tu correo"
        } else {
            "Mis empresas"
        },
        &format!(
            r#"<p>Confirma tu correo <strong>{}</strong> una sola vez para administrar empresas y sus planes.</p>{accion}{}<a class="access-back" href="/">Volver al ERP</a>"#,
            e(&c.correo),
            if c.global && !agregar_empresa {
                r#"<a class="btn btn-outline-primary w-100 mt-2" href="/registro/planes">Configurar registro y planes</a>"#
            } else {
                ""
            }
        ),
    )
}

pub(super) fn aviso(idioma: &str, mensaje: &str) -> Html<String> {
    acceso(
        idioma,
        "Registro y suscripciones",
        &format!(
            r#"<p class="access-error" role="alert">{}</p><a class="btn btn-primary access-button" href="{RUTA}">Mis empresas</a><a class="access-back" href="/login">Volver al inicio de sesión</a>"#,
            e(mensaje)
        ),
    )
}

pub(super) fn aviso_revision_pago(idioma: &str, pago: &Pago, mensaje: &str, reintentar: bool) -> Html<String> {
    let contenido = bloque_payphone(&contenido_pago_payphone(pago, false, reintentar), mensaje);
    acceso(idioma, "Estado del pago", &format!(
        r#"{contenido}<a class="access-back" href="{RUTA}">Volver a Mis empresas</a>{SCRIPT_PAGO}"#,
    ))
}

pub(super) fn retorno(idioma: &str, _referencia: Option<&str>) -> Html<String> {
    acceso(
        idioma,
        "Regreso de PayPhone",
        r#"<p>Confirma tu correo para retomar el registro y verificar el pago.</p><a class="btn btn-primary access-button" href="/registro">Continuar registro</a><a class="access-back" href="/registro/ingresar">Ya tengo una cuenta</a>"#,
    )
}

pub(super) fn abrir_payphone(idioma: &str, url: &str) -> Html<String> {
    acceso(
        idioma,
        "Abriendo PayPhone",
        &format!(
            r#"<p>Si el pago no se abre automáticamente, usa el botón para continuar.</p>
            <a class="btn btn-primary access-button" href="{}" target="_top" data-payphone-continuar>Continuar a PayPhone</a>
            <script src="/suscripcion-payphone.js" defer></script>"#,
            e(url),
        ),
    )
}

pub(super) const SCRIPT_PAGO: &str = r#"<script src="/suscripcion-pago.js?v=estado-del-enlace" defer></script>"#;

fn bloque_payphone(contenido: &str, mensaje: &str) -> String {
    let oculto = if mensaje.is_empty() { " hidden" } else { "" };
    format!(
        r#"<section data-payphone>
            <div data-payphone-contenido>{contenido}</div>
            <p class="small mt-3 mb-0" role="status" data-payphone-mensaje{oculto}>{}</p>
            <div class="mt-2" data-payphone-destino hidden><a class="btn btn-outline-primary w-100"></a></div>
        </section>"#,
        e(mensaje),
    )
}

pub(super) fn dinero(n: u64) -> String {
    format!("{}.{:02}", n / 100, n % 100)
}
fn periodicidad(meses: u16) -> &'static str {
    if meses == 1 { "mes" } else { "año" }
}

fn resumen_plan(condiciones: &Condiciones) -> String {
    let usuarios = condiciones.usuarios.map_or_else(
        || "Usuarios sin límite".into(),
        |n| format!("Hasta {n} usuarios"),
    );
    let documentos = match condiciones.documentos {
        None => "Documentos electrónicos sin límite".into(),
        Some(0) => "Sin documentos electrónicos".into(),
        Some(n) => format!("Hasta {n} documentos electrónicos por mes"),
    };
    format!("{usuarios} · {documentos}")
}

fn mostrar_condiciones(html: &mut String, condiciones: &Condiciones) {
    write!(html, r#"<p class="small text-body-secondary mb-1">{}</p>"#, resumen_plan(condiciones)).unwrap();
    mostrar_modulos(html, condiciones, &[]);
}

#[derive(Default)]
struct Rama<'a> {
    incluida: bool,
    hijas: BTreeMap<&'a str, Rama<'a>>,
}

impl Rama<'_> {
    fn mostrar_hijas(&self, html: &mut String) {
        html.push_str(r#"<ul class="suscripcion-arbol">"#);
        for (nombre, rama) in &self.hijas {
            let nombre = e(nombre);
            if rama.hijas.is_empty() {
                write!(html, "<li>{nombre}</li>").unwrap();
            } else {
                write!(html, "<li><details><summary>{nombre}</summary>").unwrap();
                if rama.incluida {
                    html.push_str(r#"<p class="small text-body-secondary mb-1">Incluye todas las opciones de este grupo.</p>"#);
                }
                rama.mostrar_hijas(html);
                html.push_str("</details></li>");
            }
        }
        html.push_str("</ul>");
    }
}

fn mostrar_modulos(html: &mut String, condiciones: &Condiciones, detalle: &[String]) {
    if condiciones.opciones.is_none() {
        html.push_str(r#"<p class="suscripcion-modulos-nota text-body-secondary">Todos los módulos</p>"#);
    }
    if condiciones.opciones.is_some() || !detalle.is_empty() {
        let mut arbol = Rama::default();
        let opciones = condiciones.opciones.as_deref().unwrap_or_default();
        for nombre in detalle.iter().chain(opciones.iter().filter(|_| detalle.is_empty()).map(|(_, nombre)| nombre)) {
            let mut rama = &mut arbol;
            for parte in nombre.split(" / ") {
                rama = rama.hijas.entry(parte).or_default();
            }
            rama.incluida = opciones.iter().any(|(_, elegida)| elegida == nombre);
        }
        if arbol.hijas.is_empty() {
            html.push_str(r#"<p class="suscripcion-modulos-nota text-body-secondary">Sin módulos adicionales</p>"#);
            return;
        }
        html.push_str(r#"<details class="suscripcion-modulos"><summary>Módulos y submódulos incluidos</summary><div class="suscripcion-ramas">"#);
        arbol.mostrar_hijas(html);
        html.push_str("</div></details>");
    }
}

pub(super) fn contratar(idioma: &str, c: &Cuenta, planes: &[Plan], modo: &str, banco: bool) -> Html<String> {
    let mut html = format!(
        r#"<p><i class="bi bi-check-circle"></i> Correo confirmado <strong>{}</strong></p>"#,
        e(&c.correo)
    );
    html.push_str(&formulario_planes(planes, modo, None));
    if planes.iter().any(|p| p.activo) {
        html.push_str(&super::transferencias::enlace(banco, None));
    }
    html.push_str(r#"<form method="post" action="/logout" class="mt-3"><button class="btn btn-outline-secondary w-100">Cerrar sesión</button></form>"#);
    html.push_str(SCRIPT_PAGO);
    acceso(idioma, "Elige tu plan", &html)
}

pub(super) fn formulario_planes(planes: &[Plan], modo: &str, renovar: Option<u64>) -> String {
    if !planes.iter().any(|plan| plan.activo) {
        return r#"<p class="text-body-secondary mb-0">Todavía no hay planes disponibles.</p>"#.into();
    }
    let accion = renovar.map_or_else(|| RUTA.to_owned(), |id| format!("{RUTA}/{id}/renovar"));
    let mut html = format!(r#"<form method="post" action="{accion}" class="access-form d-grid gap-3" target="_blank" rel="noopener" data-payphone-accion="iniciar">"#);
    html.push_str(&opciones_planes(planes));
    if renovar.is_none() {
        html.push_str(&documento_pagador("documento"));
    }
    if modo != "live" {
        html.push_str(r#"<p class="small text-body-secondary mb-0">Ambiente de pruebas. Los pagos de prueba no activan la suscripción.</p>"#);
    }
    html.push_str(r#"<button class="btn btn-primary access-button" type="submit"><i class="bi bi-credit-card me-2" aria-hidden="true"></i>Pagar con PayPhone</button></form>"#);
    bloque_payphone(&html, "")
}

pub(super) fn documento_pagador(id: &str) -> String {
    let id = e(id);
    format!(r#"<div class="access-field"><label class="form-label fw-semibold" for="{id}">Identificación de quien realiza el pago</label><input id="{id}" name="documento" class="form-control" inputmode="numeric" autocomplete="off" maxlength="13" pattern="[0-9]{{10}}([0-9]{{3}})?" aria-describedby="{id}-ayuda" required><p id="{id}-ayuda" class="form-text mb-0">Ingresa la cédula de la persona o el RUC de la empresa que hará el pago.</p></div>"#)
}

pub(super) fn opciones_planes(planes: &[Plan]) -> String {
    opciones_planes_con(planes, None)
}

pub(super) fn opciones_planes_con(planes: &[Plan], seleccion: Option<&str>) -> String {
    let mut html = String::from(r#"<fieldset><legend class="visually-hidden">Planes disponibles</legend><div class="suscripcion-planes">"#);
    let planes = planes_por_precio(planes);
    let seleccion = planes.iter().find(|p| Some(p.codigo.as_str()) == seleccion).or_else(|| planes.last());
    for p in &planes {
        tarjeta_plan(&mut html, p, Some(seleccion.is_some_and(|plan| plan.codigo == p.codigo)));
    }
    html.push_str("</div></fieldset>");
    html
}

fn planes_por_precio(planes: &[Plan]) -> Vec<&Plan> {
    let mut planes: Vec<_> = planes.iter().filter(|plan| plan.activo).collect();
    planes.sort_by_key(|plan| std::cmp::Reverse(plan.monto));
    planes
}

pub(super) fn con_comparacion(pago: &Pago, planes: &[Plan], cobro: String) -> String {
    let alternativas = alternativas_plan(pago, planes, true);
    if alternativas.is_empty() {
        return cobro;
    }
    format!(r#"<div class="suscripcion-distribucion"><div class="suscripcion-cobro">{cobro}</div>{alternativas}</div>"#)
}

fn alternativas_plan(pago: &Pago, planes: &[Plan], panel: bool) -> String {
    let mut alternativas = planes_por_precio(planes).into_iter().filter(|p| p.codigo != pago.codigo_plan).peekable();
    if alternativas.peek().is_none() {
        return String::new();
    }
    let id = pago.id;
    let encabezado = if panel { "suscripcion-otros-planes".to_owned() } else { format!("suscripcion-otros-planes-{id}") };
    let clase = if panel { "suscripcion-comparacion" } else { "mt-3" };
    let mut html = format!(r#"<section class="{clase}" aria-labelledby="{encabezado}">
        <h3 id="{encabezado}" class="h6">Otros planes disponibles</h3>"#);
    let cambiar = pago.modo != "transfer";
    if cambiar {
        write!(html, r#"<form method="post" action="/registro/pagos/{id}/cambiar-plan" data-suscripcion-cambiar-plan><p class="small text-body-secondary">Puedes cambiar de plan cuando la orden anterior se haya cerrado sin cobro.</p>"#).unwrap();
        if panel {
            html.push_str(r#"<input type="hidden" name="destino" value="panel">"#);
        }
    }
    html.push_str(r#"<div class="suscripcion-planes">"#);
    for plan in alternativas {
        tarjeta_plan_con_cambio(&mut html, plan, None, cambiar);
    }
    html.push_str("</div>");
    if cambiar {
        html.push_str("</form>");
    }
    html.push_str("</section>");
    html
}

pub(super) const PLAN_PAGO_ABIERTO: &str = "La orden de PayPhone sigue abierta";
pub(super) const PLAN_PAGO_PENDIENTE: &str = "Comprueba el estado de la orden. Podrás cambiar de plan cuando PayPhone confirme la cancelación o el enlace venza sin cobro.";
pub(super) const PAGO_VENCIDO: &str = "El enlace de PayPhone venció";
pub(super) const PAGO_VENCIDO_POR_REVISAR: &str = "El enlace de PayPhone venció. El resultado del cobro sigue por confirmar. Comparte el número de orden con el administrador para que lo revise en PayPhone.";
pub(super) const PAGO_VENCIDO_SIN_COBRO: &str = "El enlace de PayPhone venció y la consulta no encontró un cobro. Genera otro enlace o elige transferencia si está disponible.";

pub(super) fn mensaje_vencido(pago: &Pago) -> &'static str {
    if pago.estado == "vencido_transferible" {
        "El enlace de PayPhone venció. Puedes continuar por transferencia o depósito si está disponible."
    } else {
        PAGO_VENCIDO_POR_REVISAR
    }
}

pub(super) fn plan_con_pago_en_curso(destino: &str, titulo: &str, mensaje: &str) -> Html<String> {
    pagina("Cambiar de plan", &format!(r#"<section class="card card-body p-4"><h1 class="h4">{}</h1><p>{}</p><a class="btn btn-outline-primary align-self-start" href="{}">Volver a los planes</a></section>"#, e(titulo), e(mensaje), e(destino)))
}

fn tarjeta_plan(html: &mut String, plan: &Plan, seleccion: Option<bool>) {
    tarjeta_plan_con_cambio(html, plan, seleccion, false);
}

fn tarjeta_plan_con_cambio(html: &mut String, plan: &Plan, seleccion: Option<bool>, cambiar: bool) {
    let nombre = e(plan.condiciones.nombre(plan.meses));
    let periodo = periodicidad(plan.meses);
    html.push_str(r#"<article class="suscripcion-plan border rounded-3 p-3">"#);
    if let Some(seleccionado) = seleccion {
        let marcado = if seleccionado { " checked" } else { "" };
        write!(html,r#"<label class="suscripcion-plan-selector"><input class="form-check-input" type="radio" name="plan" value="{}" required{marcado}><strong>{nombre}</strong></label>"#, e(&plan.codigo)).unwrap();
    } else {
        write!(html, r#"<h4 class="suscripcion-plan-nombre">{nombre}</h4>"#).unwrap();
    }
    write!(html,r#"<p class="suscripcion-plan-precio"><span>USD</span> <strong>{}</strong> <span>/ {periodo}</span></p>"#, dinero(plan.monto)).unwrap();
    ficha_plan(html, &plan.condiciones, &plan.detalle);
    if cambiar {
        write!(html, r#"<button class="btn btn-outline-primary btn-sm w-100 suscripcion-elegir-plan" name="plan" value="{}" aria-label="Cambiar al plan {nombre}">Elegir este plan</button>"#, e(&plan.codigo)).unwrap();
    }
    html.push_str("</article>");
}

fn ficha_plan(html: &mut String, condiciones: &Condiciones, detalle: &[String]) {
    let usuarios = condiciones.usuarios.map_or_else(|| "Sin límite".into(), |n| format!("Hasta {n}"));
    let documentos = match condiciones.documentos {
        None => "Sin límite".into(),
        Some(0) => "0".into(),
        Some(n) => format!("{n} por mes"),
    };
    write!(html,r#"<dl class="suscripcion-cupos"><div><dt><i class="bi bi-people" aria-hidden="true"></i> Usuarios</dt><dd>{usuarios}</dd></div>
        <div><dt><i class="bi bi-file-earmark-text" aria-hidden="true"></i> Documentos electrónicos</dt><dd>{documentos}</dd></div></dl>"#).unwrap();
    mostrar_modulos(html, condiciones, detalle);
}

pub(super) fn pago_pendiente(idioma: &str, p: &Pago, banco: bool, planes: &[Plan]) -> Html<String> {
    let formulario = formulario_pago_pendiente(p);
    let transferencia = super::transferencias::enlace(banco && p.modo != "transfer", None);
    let alternativas = alternativas_plan(p, planes, false);
    acceso(idioma, "Completa tu pago", &format!(
        r#"{formulario}{transferencia}{alternativas}<form method="post" action="/logout" class="mt-3"><button class="btn btn-outline-secondary w-100">Cerrar sesión</button></form>{SCRIPT_PAGO}"#,
    ))
}

pub(super) fn formulario_pago_pendiente(p: &Pago) -> String {
    if p.modo == "transfer" {
        return r#"<p>Recibimos tu comprobante. La suscripción se activará cuando se confirme el abono.</p>"#.into();
    }
    let mensaje = match p.estado.as_str() {
        "created" => "Tu orden está lista para pagar con PayPhone.",
        "preparing" | "pending" | "review" => "El pago todavía está pendiente de confirmación.",
        "vencido_revision" | "vencido_transferible" => mensaje_vencido(p),
        "cerrado_revision" => "La revisión confirmó el cierre sin cobro. Puedes elegir cómo continuar.",
        "vencido" => PAGO_VENCIDO_SIN_COBRO,
        _ => "",
    };
    let puede_preparar = !p.vencido_por_revisar() && !matches!(p.estado.as_str(), "pending" | "review" | "cerrado_revision" | "vencido" | "vencido_transferencia");
    let reintentar = matches!(p.estado.as_str(), "pending" | "review" | "cerrado_revision" | "vencido");
    bloque_payphone(&contenido_pago_payphone(p, puede_preparar, reintentar), mensaje)
}

fn acciones_payphone(id: u64, puede_preparar: bool, seguimiento: bool) -> String {
    let preparar = if puede_preparar {
        format!(r#"<form method="post" action="/registro/pagos/{id}/iniciar" target="_blank" rel="noopener" data-payphone-accion="iniciar"><button class="btn btn-primary w-100 access-button"><i class="bi bi-credit-card me-2" aria-hidden="true"></i>Pagar con PayPhone</button></form>"#)
    } else {
        String::new()
    };
    let seguimiento = if seguimiento { " data-payphone-seguimiento" } else { "" };
    format!(
        r#"<div class="suscripcion-acciones d-grid gap-2 mt-3">{preparar}
            <form method="post" action="/registro/pagos/{id}/consultar" data-payphone-accion="consultar"{seguimiento}><button class="btn btn-outline-primary w-100">Comprobar pago</button></form>
        </div>"#
    )
}

pub(super) fn contenido_pago_payphone(p: &Pago, puede_preparar: bool, reintentar: bool) -> String {
    let mut condiciones = String::new();
    ficha_plan(&mut condiciones, &p.condiciones, &[]);
    let acciones = if matches!(p.estado.as_str(), "pagado" | "aplicado" | "prueba" | "rejected" | "canceled" | "cerrado_revision" | "cobro_en_revision" | "vencido" | "vencido_transferencia" | "cambiado_transferencia") {
        String::new()
    } else {
        acciones_payphone(p.id, puede_preparar, p.admite_seguimiento())
    };
    let nuevo_enlace = if reintentar {
        format!(r#"<form method="post" action="/registro/pagos/{}/reintentar" target="_blank" rel="noopener" data-payphone-accion="reintentar" class="mt-2"><button class="btn btn-primary w-100">Generar nuevo enlace</button></form>"#, p.id)
    } else {
        String::new()
    };
    let referencia = if p.vencido_por_revisar() || matches!(p.estado.as_str(), "pending" | "review" | "cobro_en_revision") {
        format!(r#"<p class="small text-body-secondary mt-2 mb-0">Orden Aitrol <strong>#{}</strong>. Comparte este número con el administrador si necesitas una revisión.</p>"#, p.id)
    } else {
        String::new()
    };
    format!(
        r#"<div class="suscripcion-resumen"><p class="suscripcion-importe"><strong>Plan {}</strong> <span><strong>USD {}</strong> / {}</span></p>{condiciones}</div><div class="suscripcion-opciones-pago">{acciones}{nuevo_enlace}{referencia}</div>"#,
        e(p.condiciones.nombre(p.meses)),
        dinero(p.monto),
        periodicidad(p.meses),
    )
}

pub(super) fn completar(
    idioma: &str,
    c: &Cuenta,
    pago: &Pago,
    datos: &std::collections::HashMap<String, String>,
    error: Option<(&str, &str)>,
) -> Html<String> {
    let ruta = format!("/registro/completar/{}", pago.id);
    let alta = vista_acceso::AltaContratada {
        accion: &ruta,
        correo: &c.correo,
        prueba: pago.estado == "transferencia",
    };
    vista_acceso::empresa_formulario(idioma, datos, error, Some(alta))
}

pub(super) fn configurar_acceso(idioma: &str, c: &Cuenta, nombre: &str, aviso: Option<&str>) -> Html<String> {
    let error = aviso.map_or_else(String::new, |m| format!(r#"<p class="access-error" role="alert">{}</p>"#, e(m)));
    acceso(idioma, "Configura tu acceso", &format!(
        r#"{error}<p>Tu empresa está registrada. Crea una contraseña para volver a entrar con <strong class="text-break">{}</strong>.</p>
        <form method="post" action="{RUTA_ACCESO_CUENTA}" class="access-form">
            <div class="access-field"><label for="nombre_titular">Tu nombre completo</label><input id="nombre_titular" name="nombre_titular" value="{}" autocomplete="name" maxlength="160" required></div>
            <div class="access-field"><label for="password">Contraseña</label><input id="password" name="password" type="password" autocomplete="new-password" minlength="12" maxlength="72" aria-describedby="requisito-clave" required><small id="requisito-clave" class="access-field-help">Mínimo 12 caracteres.</small></div>
            <div class="access-field"><label for="password_confirmation">Confirma tu contraseña</label><input id="password_confirmation" name="password_confirmation" type="password" autocomplete="new-password" minlength="12" maxlength="72" required></div>
            <button class="btn btn-primary access-button" type="submit">Guardar y entrar</button>
        </form>
        <a class="access-back d-inline-block mt-3" href="/">Configurar más tarde</a>"#,
        e(&c.correo), e(nombre),
    ))
}

pub(super) fn pagina(titulo: &str, contenido: &str) -> Html<String> {
    Html(format!(
        r#"<!doctype html><html lang="es"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>{} · Aitrol</title><link rel="icon" href="/favicon.ico">{}<link rel="stylesheet" href="/aitrol-brand.css">{ESTILOS_SUSCRIPCION}</head><body class="bg-body-tertiary"><header class="border-bottom bg-body"><div class="container py-3 d-flex align-items-center justify-content-between gap-3"><div class="d-flex align-items-center gap-2"><img src="/aitrol-icon.png" width="40" height="40" alt="Aitrol"><strong class="fs-5">AITROL</strong></div><form method="post" action="/logout"><button class="btn btn-outline-secondary btn-sm">Cerrar sesión</button></form></div></header><main class="container py-4">{contenido}</main><script src="/aitrol-brand.js" defer></script></body></html>"#,
        e(titulo),
        crate::modulos::panel::presentacion::ESTILOS_BASE
    ))
}

pub(super) fn panel(
    _idioma: &str,
    c: &Cuenta,
    empresas: &[Empresa],
    planes: &[Plan],
    pagos: &[Pago],
    disponible: bool,
    modo: &str,
    banco: bool,
) -> Html<String> {
    let venta_disponible = disponible || banco;
    let hay_planes = planes.iter().any(|p| p.activo);
    let mut html = format!(
        r#"<div class="d-flex flex-wrap justify-content-between align-items-start gap-3 mb-4"><div><h1 class="h3 fw-semibold mb-1">Mis empresas</h1><p class="text-body-secondary mb-0">{} · {} · <span class="text-success"><i class="bi bi-check-circle"></i> Correo verificado</span></p></div><div class="d-flex flex-wrap gap-2">{}{}<a class="btn btn-outline-secondary" href="/">Panel general</a></div></div>"#,
        e(&c.nombre),
        e(&c.correo),
        if disponible && hay_planes {
            r#"<a class="btn btn-primary" href="/registro/nueva-empresa"><i class="bi bi-plus-lg"></i> Registrar empresa</a>"#
        } else {
            ""
        },
        if c.global {
            r#"<a class="btn btn-outline-primary" href="/registro/planes">Configurar registro y planes</a>"#
        } else {
            ""
        }
    );
    if c.puede_configurar_acceso() {
        write!(html, r#"<p><a class="btn btn-outline-primary" href="{RUTA_ACCESO_CUENTA}">Configurar contraseña de acceso</a></p>"#).unwrap();
    }
    if !disponible || !hay_planes {
        html.push_str(r#"<div class="alert alert-warning">La contratación de nuevas empresas estará disponible cuando se habiliten la pasarela y los planes.</div>"#);
    } else if modo != "live" {
        html.push_str(r#"<div class="alert alert-info">Pasarela en pruebas. Las confirmaciones de prueba no habilitan suscripciones comerciales.</div>"#);
    }
    html.push_str(r#"<div class="row g-3 mb-4">"#);
    for empresa in empresas {
        let (etiqueta, clase) = if empresa.pagado.is_some() {
            ("Pago confirmado", "text-bg-success")
        } else if empresa.vigente {
            ("Disponible", "text-bg-success")
        } else if empresa.empresa.is_some() {
            ("Vencida", "text-bg-danger")
        } else {
            ("Pendiente de pago", "text-bg-warning")
        };
        write!(html,r#"<div class="col-sm-6 col-xl-4"><section class="card h-100"><div class="card-body"><div class="d-flex justify-content-between gap-2 mb-3"><span class="rounded bg-primary-subtle p-2 text-primary"><i class="bi bi-building fs-4"></i></span><span class="badge {clase} align-self-start">{etiqueta}</span></div><h2 class="h5 text-break">{}</h2><p class="text-body-secondary">RUC {}</p>"#,e(&empresa.nombre),e(&empresa.ruc)).unwrap();
        if let Some(vence) = &empresa.vence {
            write!(
                html,
                r#"<p><i class="bi bi-calendar3 me-1"></i> Vence el {}</p>"#,
                e(vence)
            )
            .unwrap();
        }
        if let Some(id) = empresa.empresa.filter(|_| empresa.vigente) {
            write!(html,r#"<form method="post" action="/registro/empresas/cambiar" class="mb-2"><input type="hidden" name="id_empresa" value="{id}"><button class="btn btn-primary w-100"><i class="bi bi-box-arrow-in-right me-1"></i>{}</button></form>"#,if empresa.usuario==Some(c.usuario){"Abrir empresa"}else{"Cambiar a esta empresa"}).unwrap();
        }
        if let Some(pago) = empresa.pagado {
            write!(html,r#"<a class="btn btn-primary w-100" href="/registro/completar/{pago}">Completar registro</a>"#).unwrap();
        } else if empresa.transferencia_pendiente {
            html.push_str(r#"<p class="small text-body-secondary mb-0">Transferencia en revisión</p>"#);
        } else if let Some(pago) = empresa.pendiente {
            let pendiente = pagos.iter().find(|p| p.id == pago);
            if let Some(orden) = pendiente.filter(|orden| orden.vencido_por_revisar()) {
                html.push_str(&formulario_pago_pendiente(orden));
            } else {
                let seguimiento = pendiente.is_some_and(Pago::admite_seguimiento);
                html.push_str(&bloque_payphone(&acciones_payphone(pago, true, seguimiento), ""));
            }
            let renovacion = empresa.empresa.map(|_| empresa.id);
            html.push_str(&super::transferencias::enlace(banco, renovacion));
            if let Some(pago) = pagos.iter().find(|p| p.id == pago) {
                html.push_str(&alternativas_plan(pago, planes, false));
            }
        } else if let Some(id) = empresa.orden_cerrada {
            if let Some(pago) = pagos.iter().find(|p| p.id == id) {
                html.push_str(&formulario_pago_pendiente(pago));
                html.push_str(&alternativas_plan(pago, planes, false));
            }
            if empresa.empresa.is_none() {
                html.push_str(&super::transferencias::enlace(banco, None));
            }
        } else if empresa.ruc.is_empty() && venta_disponible && hay_planes {
            html.push_str(r#"<a class="btn btn-primary w-100" href="/registro/nueva-empresa">Elegir plan</a>"#);
        } else if empresa.id > 0 && disponible && hay_planes {
            let mut formulario = format!(r#"<form method="post" action="/registro/empresas/{}/renovar" class="d-grid gap-2" target="_blank" rel="noopener" data-payphone-accion="iniciar"><label class="form-label mb-0">{}</label>"#,empresa.id,if empresa.empresa.is_some(){"Renovar o ampliar vigencia"}else{"Completar registro"});
            formulario.push_str(&opciones_planes(planes));
            formulario.push_str(r#"<button class="btn btn-outline-primary w-100">Pagar con PayPhone</button></form>"#);
            html.push_str(&bloque_payphone(&formulario, ""));
        }
        if empresa.id > 0 && empresa.empresa.is_some() && empresa.pendiente.is_none() && hay_planes {
            html.push_str(&super::transferencias::enlace(banco, Some(empresa.id)));
        }
        html.push_str("</div></section></div>");
    }
    if empresas.is_empty() {
        html.push_str(r#"<div class="col-12"><section class="card text-center py-5"><div class="card-body"><i class="bi bi-buildings text-primary fs-1"></i><h2 class="h5 mt-3">Todavía no tienes empresas</h2><p class="text-body-secondary">Registra el RUC de tu primera empresa y elige el plan que deseas contratar.</p>"#);
        if venta_disponible && hay_planes {
            html.push_str(r#"<a class="btn btn-primary" href="/registro/nueva-empresa">Registrar mi primera empresa</a>"#);
        }
        html.push_str("</div></section></div>");
    }
    html.push_str("</div>");
    html.push_str(r#"<section class="card"><div class="card-header"><h2 class="h5 mb-0">Historial de contratación</h2></div><div class="table-responsive"><table class="table align-middle table-hover mb-0"><thead class="table-light"><tr><th>RUC</th><th>Plan</th><th>Importe USD</th><th>Estado</th><th>Acciones</th></tr></thead><tbody>"#);
    for p in pagos {
        let estado = match p.estado.as_str() {
            "aplicado" => "Aprobado · Activado",
            "pagado" => "Pago confirmado · Completa el registro",
            "transferencia" => "Transferencia en revisión",
            "prueba" => "Prueba confirmada",
            "rejected" => "Rechazado",
            "canceled" => "Cancelado",
            "vencido_revision" => "Enlace vencido · cobro por revisar",
            "vencido_transferible" => "Enlace vencido · admite transferencia",
            "vencido_transferencia" => "Enlace vencido · cambió a transferencia",
            "cambiado_transferencia" => "Cambió a transferencia",
            "cerrado_revision" => "Cerrado por revisión",
            "vencido" if p.id_pago.is_some() => "Enlace vencido · sin cobro detectado",
            "vencido" => "Orden reemplazada",
            "cobro_en_revision" => "Cobro por conciliar",
            _ => "En espera de confirmación",
        };
        write!(
            html,
            r#"<tr><td>{}</td><td><strong>{}</strong>"#,
            e(&p.ruc),
            e(p.condiciones.nombre(p.meses)),
        )
        .unwrap();
        mostrar_condiciones(&mut html, &p.condiciones);
        write!(html, "</td><td>{}</td><td>{estado}</td><td>", dinero(p.monto)).unwrap();
        if !matches!(
            p.estado.as_str(),
            "aplicado" | "pagado" | "prueba" | "rejected" | "canceled" | "transferencia" | "cerrado_revision" | "cobro_en_revision" | "vencido" | "vencido_transferencia" | "cambiado_transferencia"
        ) {
            write!(html,r#"<form method="post" action="/registro/pagos/{}/consultar"><button class="btn btn-sm btn-outline-secondary">Comprobar</button></form>"#,p.id).unwrap();
        }
        html.push_str("</td></tr>");
    }
    if pagos.is_empty() {
        html.push_str(r#"<tr><td colspan="5" class="text-center text-body-secondary py-4">Todavía no hay pagos de contratación.</td></tr>"#);
    }
    html.push_str("</tbody></table></div></section>");
    html.push_str(SCRIPT_PAGO);
    pagina("Mis empresas", &html)
}

pub(super) fn planes(
    origen_publico: &str,
    planes: &[Plan],
    correo_disponible: bool,
    pasarela_disponible: bool,
    modo: &str,
    banco_disponible: bool,
    diagnostico: Option<(&str, &str)>,
) -> Html<String> {
    let hay_planes = planes.iter().any(|p| p.activo);
    let mut html = format!(
        r#"<div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-4"><div><h1 class="h3 fw-semibold">Registro y planes de Aitrol</h1><p class="text-body-secondary mb-0">Configura el registro de cuentas y la contratación por empresa.</p></div><a class="btn btn-outline-secondary" href="{RUTA}">Mis empresas</a></div><section class="card mb-4"><div class="card-header fw-semibold">Estado del registro público</div><div class="card-body"><p class="fw-semibold">{}</p><div class="list-group list-group-flush">"#,
        if correo_disponible && (pasarela_disponible || banco_disponible) {
            "El formulario de registro está habilitado."
        } else {
            "Completa la configuración para habilitar el registro."
        }
    );
    for (titulo, listo, detalle) in [
        (
            "Correo de verificación",
            correo_disponible,
            "Envío de códigos de confirmación por correo.",
        ),
        (
            "Pasarela PayPhone",
            pasarela_disponible,
            "Conexión con la API de pagos de Aitrol.",
        ),
        (
            "Planes de contratación",
            hay_planes,
            "Activa al menos un plan con su precio para contratar empresas.",
        ),
    ] {
        write!(html, r#"<div class="list-group-item px-0 d-flex align-items-center justify-content-between gap-3"><div><strong>{titulo}</strong><div class="small text-body-secondary">{detalle}</div></div><span class="badge {}">{}</span></div>"#,
            if listo { "text-bg-success" } else { "text-bg-warning" },
            if listo { "Configurado" } else { "Pendiente" }).unwrap();
    }
    html.push_str("</div>");
    if !correo_disponible || !pasarela_disponible {
        html.push_str(r#"<div class="alert alert-warning mt-3 mb-0"><strong>Configuración del servidor Rust</strong><p class="mb-2">Configura los servicios en el archivo <code>.env</code> de la raíz del proyecto. Si el servidor usa un perfil separado, revisa la ruta indicada por <code>AITROL_CONFIG_NATIVA</code>.</p>"#);
        if !correo_disponible {
            html.push_str(r#"<p class="mb-2"><strong>Correo:</strong> para Microsoft 365, configura <code>MAIL_MAILER=microsoft-graph</code>, <code>MAIL_FROM_ADDRESS</code>, <code>MICROSOFT_GRAPH_TENANT_ID</code>, <code>MICROSOFT_GRAPH_CLIENT_ID</code> y <code>MICROSOFT_GRAPH_CLIENT_SECRET</code>. Usa <code>MICROSOFT_GRAPH_SENDER_USER_ID</code> si el buzón tiene un identificador distinto de la dirección remitente.</p>
            <p class="mb-2">Para otros proveedores usa <code>MAIL_MAILER=smtp</code> con los datos SMTP, o <code>MAIL_MAILER=sendmail</code> con un servicio local.</p>"#);
        }
        if !pasarela_disponible {
            html.push_str(r#"<p class="mb-2"><strong>PayPhone:</strong> configura <code>AITROL_PASARELA_URL</code>, <code>AITROL_PASARELA_TOKEN</code> y <code>AITROL_PASARELA_MODO=live</code> con el token de plataforma de Aitrol en la pasarela.</p>"#);
        }
        html.push_str(r#"<p class="mb-0">Reinicia <code>aitrol-rust.service</code> después de guardar y vuelve a esta página.</p></div>"#);
    }
    if pasarela_disponible {
        write!(
            html,
            r#"<p class="small text-body-secondary mt-3 mb-0">Ambiente de pagos: {}.</p>"#,
            e(modo)
        )
        .unwrap();
        html.push_str(r#"<div class="d-flex flex-wrap gap-2 mt-2"><form method="post" action="/registro/planes/comprobar-payphone"><button class="btn btn-sm btn-outline-primary">Comprobar conexión de PayPhone</button></form><a class="btn btn-sm btn-outline-secondary" href="/registro/planes/payphone">Revisar pagos PayPhone</a></div>"#);
    }
    if let Some((clase, mensaje)) = diagnostico {
        write!(html, r#"<p class="alert alert-{} mt-3 mb-0" role="status">{}</p>"#, e(clase), e(mensaje)).unwrap();
    }
    let banco_ruta = super::bancos::RUTA;
    write!(html, r#"<p class="small text-body-secondary mt-3 mb-1">Transferencia bancaria · {}</p>
        <div class="d-flex flex-wrap gap-2"><a class="btn btn-sm btn-outline-primary" href="{banco_ruta}">Configurar cuenta receptora</a><a class="btn btn-sm btn-outline-secondary" href="/registro/transferencias/revision">Revisar transferencias</a></div>"#,
        if banco_disponible { "Habilitada" } else { "Deshabilitada" }).unwrap();
    let enlace = e(&format!("{origen_publico}/registro"));
    write!(html, r#"<div class="mt-3"><span class="small text-body-secondary">Enlace de registro para compartir</span><div class="font-monospace text-break"><a href="{enlace}">{enlace}</a></div></div></div></section>
        <section class="card"><div class="card-header d-flex flex-wrap gap-2 justify-content-between align-items-center"><h2 class="h5 mb-0">Planes de contratación</h2><a class="btn btn-primary" href="/registro/planes?editar=nuevo"><i class="bi bi-plus-lg me-1" aria-hidden="true"></i> Nuevo plan</a></div>
        <div class="table-responsive"><table class="table align-middle mb-0"><thead><tr><th scope="col">Plan</th><th scope="col">Precio</th><th scope="col">Estado</th><th scope="col">Acciones</th></tr></thead><tbody>"#).unwrap();
    for p in planes {
        write!(html, "<tr><td><strong>{}</strong>", e(p.condiciones.nombre(p.meses))).unwrap();
        mostrar_condiciones(&mut html, &p.condiciones);
        let (estado, clase) = if p.activo { ("Disponible", "success") } else { ("Inactivo", "secondary") };
        write!(html, r#"</td><td class="text-nowrap">USD {} / {}</td><td><span class="badge text-bg-{clase}">{estado}</span></td><td><a class="btn btn-sm btn-outline-primary" href="/registro/planes?editar={}">Editar</a></td></tr>"#,
            dinero(p.monto), periodicidad(p.meses), e(&p.codigo)).unwrap();
    }
    if planes.is_empty() {
        html.push_str(r#"<tr><td colspan="4" class="py-4 text-center text-body-secondary">Todavía no hay planes.</td></tr>"#);
    }
    html.push_str("</tbody></table></div></section>");
    pagina("Planes de Aitrol", &html)
}

pub(super) fn editar_plan(plan: Option<&Plan>, catalogo: &[Opcion]) -> Html<String> {
    let titulo = if plan.is_some() { "Editar plan" } else { "Nuevo plan" };
    let vacias = Condiciones::default();
    let condiciones = plan.map_or(&vacias, |p| &p.condiciones);
    let codigo = plan.map_or("", |p| p.codigo.as_str());
    let nombre = plan.map_or("", |p| condiciones.nombre(p.meses));
    let meses = plan.map_or(1, |p| p.meses);
    let periodo_fijo = matches!(codigo, "mensual" | "anual");
    let mut html = format!(r#"<div class="d-flex flex-wrap gap-2 align-items-center justify-content-between mb-3"><h1 class="h3 mb-0">{titulo}</h1><a class="btn btn-outline-secondary" href="/registro/planes">Volver a planes</a></div>
        <form method="post" action="/registro/planes" class="card"><div class="card-body"><input type="hidden" name="codigo" value="{}">
        <div class="row g-3"><div class="col-md-7"><label class="form-label" for="plan-nombre">Nombre del plan</label><input id="plan-nombre" name="nombre" class="form-control" maxlength="100" value="{}" placeholder="Por ejemplo, Profesional" required></div>
        <fieldset class="col-md-5"><legend class="form-label float-none fs-6">Vigencia</legend>"#, e(codigo), e(nombre));
    for (valor, etiqueta) in [(1, "Mensual"), (12, "Anual")] {
        if !periodo_fijo || valor == meses {
            write!(html, r#"<label class="form-check form-check-inline"><input class="form-check-input" type="radio" name="meses" value="{valor}" required {}> {etiqueta}</label>"#,
                if valor == meses { "checked" } else { "" }).unwrap();
        }
    }
    html.push_str("</fieldset>");
    for (campo, etiqueta, importe) in [
        ("monto", "Precio total (USD)", plan.map_or(0, |p| p.monto)),
        ("gravado", "Base gravada (USD)", plan.map_or(0, |p| p.gravado)),
        ("impuesto", "Impuesto (USD)", plan.map_or(0, |p| p.impuesto)),
    ] {
        write!(html, r#"<div class="col-md-4"><label class="form-label" for="plan-{campo}">{etiqueta}</label><input id="plan-{campo}" name="{campo}" class="form-control" type="number" min="0" max="10000" step="0.01" value="{}" required></div>"#, dinero(importe)).unwrap();
    }
    for (campo, etiqueta, cantidad, min, max) in [
        ("usuarios", "Usuarios activos por empresa", condiciones.usuarios, 1, 100_000),
        ("documentos", "Documentos electrónicos por mes", condiciones.documentos, 0, 10_000_000),
    ] {
        write!(html, r#"<div class="col-md-6"><label class="form-label" for="plan-{campo}">{etiqueta}</label><input id="plan-{campo}" name="{campo}" class="form-control" type="number" min="{min}" max="{max}" step="1" placeholder="Sin límite" value="{}"></div>"#,
            cantidad.map_or_else(String::new, |n| n.to_string())).unwrap();
    }
    html.push_str(r#"</div><fieldset class="border rounded p-3 my-3"><legend class="float-none w-auto px-1 fs-6 fw-semibold">Módulos incluidos</legend>"#);
    for (valor, etiqueta, activo) in [
        ("todos", "Todos los módulos", condiciones.opciones.is_none()),
        ("seleccion", "Solo los seleccionados", condiciones.opciones.is_some()),
    ] {
        write!(html, r#"<label class="form-check form-check-inline"><input class="form-check-input" type="radio" name="modulos" value="{valor}" required {}> {etiqueta}</label>"#,
            if activo { "checked" } else { "" }).unwrap();
    }
    html.push_str(r#"<p class="small text-body-secondary mt-2">Marca un módulo completo o elige submódulos por separado."#);
    if plan.is_some() {
        html.push_str(" Los cambios de módulos se aplican al plan vigente. El precio y los cupos se aplican a los nuevos contratos y renovaciones.");
    }
    html.push_str(r#"</p><div class="row g-2">"#);
    let seleccion = condiciones.opciones.as_deref().unwrap_or_default();
    for raiz in catalogo.iter().filter(|opcion| opcion.padre.is_none()) {
        html.push_str(r#"<div class="col-md-6"><div class="border rounded p-2 h-100">"#);
        if catalogo.iter().any(|opcion| opcion.padre == Some(raiz.id)) {
            let prefijo = format!("{} / ", raiz.nombre);
            let abierto = seleccion.iter().any(|(_, nombre)| nombre.starts_with(&prefijo));
            write!(html, "<details {}><summary>{}</summary>", if abierto { "open" } else { "" }, e(&raiz.nombre)).unwrap();
            opcion_plan(&mut html, raiz, "Incluir módulo completo", seleccion);
            submodulos_plan(&mut html, catalogo, raiz.id, seleccion);
            html.push_str("</details>");
        } else {
            opcion_plan(&mut html, raiz, &raiz.nombre, seleccion);
        }
        html.push_str("</div></div>");
    }
    write!(html, r#"</div></fieldset><div class="form-check form-switch"><input id="plan-activo" name="activo" value="1" type="checkbox" class="form-check-input" {}><label class="form-check-label" for="plan-activo">Disponible para contratación</label></div>
        </div><div class="card-footer text-end"><button class="btn btn-primary" type="submit">Guardar plan</button></div></form>"#,
        if plan.is_some_and(|p| p.activo) { "checked" } else { "" }).unwrap();
    pagina(titulo, &html)
}

fn opcion_plan(html: &mut String, opcion: &Opcion, nombre: &str, seleccion: &[(u64, String)]) {
    write!(html, r#"<label class="form-check mb-1"><input type="checkbox" name="opcion_{}" value="1" class="form-check-input" {}> {}</label>"#,
        opcion.id, if seleccion.iter().any(|(id, _)| *id == opcion.id) { "checked" } else { "" }, e(nombre)).unwrap();
}

fn submodulos_plan(html: &mut String, catalogo: &[Opcion], padre: u64, seleccion: &[(u64, String)]) {
    for opcion in catalogo.iter().filter(|opcion| opcion.padre == Some(padre)) {
        html.push_str(r#"<div class="ms-3">"#);
        opcion_plan(html, opcion, &opcion.nombre, seleccion);
        submodulos_plan(html, catalogo, opcion.id, seleccion);
        html.push_str("</div>");
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn compara_precios_y_agrupa_los_submodulos_escapando_sus_nombres() {
        let plan = |codigo: &str, monto, activo| Plan {
            detalle: Vec::new(),
            codigo: codigo.into(), meses: 12, monto, activo, gravado: 0, impuesto: 0,
            condiciones: Condiciones {
                nombre: codigo.into(), usuarios: Some(4), documentos: Some(20),
                opciones: Some(vec![(1, "Compras / Documentos / Facturas".into()),
                    (2, "Compras / Documentos / Retenciones <prueba>".into())]),
            },
        };
        let planes = [plan("basico", 3000, true), plan("full", 9000, true), plan("archivado", 5000, false)];
        let html = opciones_planes(&planes);

        assert!(html.find("value=\"full\"").unwrap() < html.find("value=\"basico\"").unwrap());
        assert!(html.contains("value=\"basico\" required checked"));
        assert!(!html.contains("archivado"));
        assert_eq!(html.matches("<summary>Compras</summary>").count(), 2);
        assert_eq!(html.matches("<summary>Documentos</summary>").count(), 2);
        assert!(html.contains("Retenciones &lt;prueba&gt;"));
        assert!(html.contains("20 por mes"));
    }

    #[test]
    fn modulos_de_planes_incluyen_descendientes_sin_ampliar_la_seleccion() {
        let catalogo = [(1, None, "Ventas"), (2, Some(1), "Facturas"), (3, Some(2), "Notas"),
            (4, None, "Compras"), (5, Some(4), "Órdenes")].map(|(id, padre, nombre)| Opcion { id, padre, nombre: nombre.into() });
        for (opciones, ventas, compras) in [
            (None, true, true), (Some(vec![(1, "Ventas".into())]), true, false),
            (Some(vec![(5, "Compras / Órdenes".into())]), false, true), (Some(vec![]), false, false),
        ] {
            let condiciones = Condiciones { opciones, ..Default::default() };
            let detalle = super::super::planes::detalle_modulos(&catalogo, &condiciones);
            let mut html = String::new();
            mostrar_modulos(&mut html, &condiciones, &detalle);
            assert_eq!(html.contains("<summary>Ventas</summary>"), ventas);
            assert_eq!(html.contains("<li>Notas</li>"), ventas);
            assert_eq!(html.contains("<li>Órdenes</li>"), compras);
        }
    }

    #[test]
    fn registro_y_planes_muestran_la_configuracion_real() {
        let pendiente = planes("https://aitrol.example", &[], false, false, "", false, None).0;
        assert!(pendiente.contains("Completa la configuración"));
        assert!(pendiente.contains("MAIL_MAILER=smtp"));
        assert!(pendiente.contains("MAIL_MAILER=microsoft-graph"));
        assert!(pendiente.contains("AITROL_PASARELA_TOKEN"));
        assert!(
            !registro("es", false)
                .0
                .contains("action=\"/registro/codigo\"")
        );

        let plan = Plan {
            detalle: Vec::new(),
            codigo: "mensual".into(),
            meses: 1,
            monto: 1000,
            gravado: 0,
            impuesto: 0,
            activo: true,
            condiciones: Condiciones::default(),
        };
        let listo = planes("https://aitrol.example", &[plan], true, true, "live", false, None).0;
        assert!(listo.contains("El formulario de registro está habilitado"));
        assert_eq!(listo.matches(">Configurado</span>").count(), 3);
        assert!(!listo.contains("AITROL_PASARELA_TOKEN"));
        assert!(listo.contains("href=\"https://aitrol.example/registro\""));
        assert!(
            registro("es", true)
                .0
                .contains("action=\"/registro/codigo\"")
        );
    }
}
