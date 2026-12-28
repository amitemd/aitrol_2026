use super::{
    RUTA, RUTA_ALTA, RUTA_INGRESO,
    datos::{Cuenta, Empresa, Pago, Plan},
};
use crate::vista_acceso::{self, escapar as e};
use axum::response::Html;
use std::fmt::Write;

fn acceso(idioma: &str, titulo: &str, cuerpo: &str) -> Html<String> {
    vista_acceso::pagina(
        idioma,
        titulo,
        &format!(
            r#"<header class="access-heading"><h1 id="access-title">{}</h1></header>{cuerpo}"#,
            e(titulo)
        ),
        "",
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

pub(super) fn retorno(idioma: &str, _referencia: Option<&str>) -> Html<String> {
    acceso(
        idioma,
        "Regreso de PayPhone",
        r#"<p>Confirma tu correo para retomar el registro y verificar el pago.</p><a class="btn btn-primary access-button" href="/registro">Continuar registro</a><a class="access-back" href="/registro/ingresar">Ya tengo una cuenta</a>"#,
    )
}

fn dinero(n: u64) -> String {
    format!("{}.{:02}", n / 100, n % 100)
}
fn plan_nombre(meses: u16) -> &'static str {
    if meses == 1 { "Mensual" } else { "Anual" }
}

pub(super) fn contratar(idioma: &str, c: &Cuenta, planes: &[Plan], modo: &str) -> Html<String> {
    let activos: Vec<_> = planes.iter().filter(|p| p.activo).collect();
    if activos.is_empty() {
        return aviso(idioma, "Todavía no hay planes de contratación disponibles.");
    }
    let mut html = format!(
        r#"<p><i class="bi bi-check-circle"></i> Correo confirmado <strong>{}</strong></p><form method="post" action="/registro/empresas" class="access-form"><fieldset class="border rounded p-3"><legend class="fs-6 fw-semibold">Elige tu plan</legend>"#,
        e(&c.correo)
    );
    for (i, p) in activos.iter().enumerate() {
        write!(html,r#"<label class="d-flex align-items-center justify-content-between gap-3 border rounded p-2 mb-2"><span><input class="form-check-input me-2" type="radio" name="plan" value="{}" required {}><strong>{}</strong></span><span class="text-nowrap">USD {} / {}</span></label>"#,e(&p.codigo),if i==0{"checked"}else{""},plan_nombre(p.meses),dinero(p.monto),if p.meses==1{"mes"}else{"año"}).unwrap();
    }
    html.push_str(r#"</fieldset><div class="access-field"><label for="documento">Cédula o RUC del pagador</label><input id="documento" name="documento" class="form-control" inputmode="numeric" maxlength="13" pattern="[0-9]{10}([0-9]{3})?" required><small class="access-field-help">Datos necesarios para PayPhone. Registra tu empresa después del pago.</small></div><button class="btn btn-primary access-button">Continuar a PayPhone</button></form>"#);
    if modo != "live" {
        html.push_str(r#"<p class="access-status">Pasarela en pruebas. El pago simulado permite comprobar el proceso, la activación comercial requiere un pago real.</p>"#);
    }
    html.push_str(r#"<form method="post" action="/logout" class="mt-3"><button class="btn btn-outline-secondary w-100">Cerrar sesión</button></form>"#);
    acceso(idioma, "Elige tu plan", &html)
}

pub(super) fn pago_pendiente(idioma: &str, p: &Pago) -> Html<String> {
    acceso(
        idioma,
        "Completa tu pago",
        &format!(
            r#"<p class="text-body-secondary">Plan {} · <strong>USD {}</strong></p><form method="post" action="/registro/pagos/{}/iniciar" class="access-form"><button class="btn btn-primary access-button">Continuar a PayPhone</button></form><form method="post" action="/registro/pagos/{}/consultar" class="mt-3"><button class="btn btn-outline-primary w-100">Ya pagué, comprobar pago</button></form><form method="post" action="/logout" class="mt-3"><button class="btn btn-outline-secondary w-100">Cerrar sesión</button></form>"#,
            plan_nombre(p.meses),
            dinero(p.monto),
            p.id,
            p.id
        ),
    )
}

pub(super) fn completar(
    idioma: &str,
    c: &Cuenta,
    id: u64,
    datos: &std::collections::HashMap<String, String>,
    error: Option<&str>,
) -> Html<String> {
    let campos = if c.registro_pendiente {
        r#"<div class="access-field"><label for="nombre_titular">Tu nombre completo</label><input id="nombre_titular" name="nombre_titular" class="form-control" autocomplete="name" maxlength="160" required></div><div class="access-field"><label for="password">Crea tu contraseña</label><input id="password" name="password" class="form-control" type="password" autocomplete="new-password" minlength="12" maxlength="72" required><small class="access-field-help">Mínimo 12 caracteres.</small></div><div class="access-field"><label for="password_confirmation">Confirma tu contraseña</label><input id="password_confirmation" name="password_confirmation" class="form-control" type="password" autocomplete="new-password" minlength="12" maxlength="72" required></div>"#
    } else {
        ""
    };
    let ruta = format!("/registro/completar/{id}");
    vista_acceso::empresa_formulario(idioma, datos, error.map(|m| ("", m)), Some((&ruta, campos)))
}

fn pagina(titulo: &str, contenido: &str) -> Html<String> {
    Html(format!(
        r#"<!doctype html><html lang="es"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>{} · Aitrol</title><link rel="icon" href="/favicon.ico">{}<link rel="stylesheet" href="/aitrol-brand.css"></head><body class="bg-body-tertiary"><header class="border-bottom bg-body"><div class="container py-3 d-flex align-items-center justify-content-between gap-3"><div class="d-flex align-items-center gap-2"><img src="/aitrol-icon.png" width="40" height="40" alt="Aitrol"><strong class="fs-5">AITROL</strong></div><form method="post" action="/logout"><button class="btn btn-outline-secondary btn-sm">Cerrar sesión</button></form></div></header><main class="container py-4">{contenido}</main><script src="/aitrol-brand.js" defer></script></body></html>"#,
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
) -> Html<String> {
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
        } else if let Some(pago) = empresa.pendiente {
            write!(html,r#"<div class="d-grid gap-2"><form method="post" action="/registro/pagos/{pago}/iniciar"><button class="btn btn-outline-primary w-100">Continuar pago</button></form><form method="post" action="/registro/pagos/{pago}/consultar"><button class="btn btn-outline-secondary w-100"><i class="bi bi-arrow-repeat me-1"></i>Comprobar pago</button></form></div>"#).unwrap();
        } else if empresa.ruc.is_empty() && disponible && hay_planes {
            html.push_str(r#"<a class="btn btn-primary w-100" href="/registro/nueva-empresa">Elegir plan</a>"#);
        } else if empresa.id > 0 && disponible && hay_planes {
            write!(html,r#"<form method="post" action="/registro/empresas/{}/renovar" class="d-grid gap-2"><label class="form-label mb-0">{}</label>"#,empresa.id,if empresa.empresa.is_some(){"Renovar o ampliar vigencia"}else{"Completar registro"}).unwrap();
            for (i, p) in planes.iter().filter(|p| p.activo).enumerate() {
                write!(html,r#"<label class="small"><input type="radio" name="plan" value="{}" required {}> {} · USD {}</label>"#,e(&p.codigo),if i==0{"checked"}else{""},plan_nombre(p.meses),dinero(p.monto)).unwrap();
            }
            html.push_str(r#"<button class="btn btn-outline-primary w-100">Pagar con PayPhone</button></form>"#);
        }
        html.push_str("</div></section></div>");
    }
    if empresas.is_empty() {
        html.push_str(r#"<div class="col-12"><section class="card text-center py-5"><div class="card-body"><i class="bi bi-buildings text-primary fs-1"></i><h2 class="h5 mt-3">Todavía no tienes empresas</h2><p class="text-body-secondary">Registra el RUC de tu primera empresa y elige el plan que deseas contratar.</p>"#);
        if disponible && hay_planes {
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
            "prueba" => "Prueba confirmada",
            "rejected" => "Rechazado",
            "canceled" => "Cancelado",
            _ => "En espera de confirmación",
        };
        write!(
            html,
            r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>"#,
            e(&p.ruc),
            plan_nombre(p.meses),
            dinero(p.monto),
            estado
        )
        .unwrap();
        if !matches!(
            p.estado.as_str(),
            "aplicado" | "pagado" | "prueba" | "rejected" | "canceled"
        ) {
            write!(html,r#"<form method="post" action="/registro/pagos/{}/consultar"><button class="btn btn-sm btn-outline-secondary">Comprobar</button></form>"#,p.id).unwrap();
        }
        html.push_str("</td></tr>");
    }
    if pagos.is_empty() {
        html.push_str(r#"<tr><td colspan="5" class="text-center text-body-secondary py-4">Todavía no hay pagos de contratación.</td></tr>"#);
    }
    html.push_str("</tbody></table></div></section>");
    pagina("Mis empresas", &html)
}

pub(super) fn planes(
    origen_publico: &str,
    planes: &[Plan],
    correo_disponible: bool,
    pasarela_disponible: bool,
    modo: &str,
) -> Html<String> {
    let hay_planes = planes.iter().any(|p| p.activo);
    let mut html = format!(
        r#"<div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-4"><div><h1 class="h3 fw-semibold">Registro y planes de Aitrol</h1><p class="text-body-secondary mb-0">Configura el registro de cuentas y la contratación por empresa.</p></div><a class="btn btn-outline-secondary" href="{RUTA}">Mis empresas</a></div><section class="card mb-4"><div class="card-header fw-semibold">Estado del registro público</div><div class="card-body"><p class="fw-semibold">{}</p><div class="list-group list-group-flush">"#,
        if correo_disponible && pasarela_disponible {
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
        html.push_str(r#"<div class="alert alert-warning mt-3 mb-0"><strong>Configuración del servidor Rust</strong><p class="mb-2">Edita el perfil de Aitrol (<code>/etc/aitrol/rust.env</code> en la instalación Linux) con los datos de tus servicios.</p>"#);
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
    }
    let enlace = e(&format!("{origen_publico}/registro"));
    write!(html, r#"<div class="mt-3"><span class="small text-body-secondary">Enlace de registro para compartir</span><div class="font-monospace text-break"><a href="{enlace}">{enlace}</a></div></div></div></section><div class="row g-3">"#).unwrap();
    for (codigo, meses) in [("mensual", 1), ("anual", 12)] {
        let p = planes.iter().find(|p| p.codigo == codigo);
        write!(html,r#"<div class="col-md-6"><section class="card h-100"><div class="card-header fw-semibold">Plan {}</div><form method="post" action="/registro/planes" class="card-body"><input type="hidden" name="codigo" value="{codigo}"><label class="form-label" for="{codigo}-monto">Precio total (USD)</label><input id="{codigo}-monto" class="form-control mb-2" name="monto" type="number" min="0" max="10000" step="0.01" required value="{}"><label class="form-label" for="{codigo}-gravado">Base gravada (USD)</label><input id="{codigo}-gravado" class="form-control mb-2" name="gravado" type="number" min="0" max="10000" step="0.01" required value="{}"><label class="form-label" for="{codigo}-impuesto">Impuesto (USD)</label><input id="{codigo}-impuesto" class="form-control mb-3" name="impuesto" type="number" min="0" max="10000" step="0.01" required value="{}"><div class="form-check form-switch mb-3"><input type="checkbox" class="form-check-input" id="{codigo}-activo" name="activo" value="1" {}><label class="form-check-label" for="{codigo}-activo">Disponible para contratación</label></div><button class="btn btn-primary">Guardar precio</button></form></section></div>"#,plan_nombre(meses),dinero(p.map_or(0,|p|p.monto)),dinero(p.map_or(0,|p|p.gravado)),dinero(p.map_or(0,|p|p.impuesto)),if p.is_some_and(|p|p.activo){"checked"}else{""}).unwrap();
    }
    html.push_str("</div>");
    pagina("Planes de Aitrol", &html)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn registro_y_planes_muestran_la_configuracion_real() {
        let pendiente = planes("https://aitrol.example", &[], false, false, "").0;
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
            codigo: "mensual".into(),
            meses: 1,
            monto: 1000,
            gravado: 0,
            impuesto: 0,
            activo: true,
        };
        let listo = planes("https://aitrol.example", &[plan], true, true, "live").0;
        assert!(listo.contains("El formulario de registro está habilitado"));
        assert_eq!(listo.matches("text-bg-success").count(), 3);
        assert!(!listo.contains("AITROL_PASARELA_TOKEN"));
        assert!(listo.contains("href=\"https://aitrol.example/registro\""));
        assert!(
            registro("es", true)
                .0
                .contains("action=\"/registro/codigo\"")
        );
    }
}
