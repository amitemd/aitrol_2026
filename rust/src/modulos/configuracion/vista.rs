use std::fmt::Write;

use crate::{modulos::panel::Cabecera, vista_acceso::escapar};

use super::{
    EstadoInicial, PASOS, Paso, RUTA,
    persistencia::{CUENTAS_PRODUCTO, Ficha, Opciones},
};

fn encabezado(titulo: &str, icono: &str) -> String {
    format!(
        r#"<div class="app-content-header"><div class="container-fluid">
      <div class="d-flex align-items-center gap-2 gap-md-3 listado-cabecera-titulo">
        <span class="clientes-icono" aria-hidden="true"><i class="bi {icono}"></i></span>
        <div><h1 class="mb-0 fs-3 fw-semibold">{titulo}</h1><p class="mb-0 text-body-secondary">Configuración</p></div>
      </div></div></div><div class="app-content"><div class="container-fluid">"#
    )
}

fn aviso(html: &mut String, mensaje: &str) {
    write!(
        html,
        r#"<div class="alert alert-warning" role="alert">{}</div>"#,
        escapar(mensaje)
    )
    .unwrap();
}

pub fn inicio(estado: Option<&EstadoInicial>, arranque: bool, error: Option<&str>) -> String {
    let titulo = if arranque {
        "Configuración inicial"
    } else {
        "Importaciones"
    };
    let mut html = encabezado(
        titulo,
        if arranque {
            "bi-list-check"
        } else {
            "bi-cloud-arrow-up"
        },
    );
    let Some(estado) = estado else {
        html.push_str(r#"<div class="alert alert-info" role="status">Pide a un administrador que complete la configuración inicial de tu empresa. Después podrás entrar al panel general.</div></div></div>"#);
        return html;
    };

    if let Some(error) = error {
        aviso(&mut html, error);
    }
    if arranque {
        let total = PASOS.len();
        let completos = estado.completos();
        let porcentaje = 100 * completos / total;
        let frase = if completos == total {
            "Tu empresa está lista para operar"
        } else {
            "Completa los pasos pendientes"
        };
        write!(html, r#"<section class="card mb-4" aria-labelledby="configuracion-avance"><div class="card-body">
            <div class="d-flex flex-wrap align-items-start justify-content-between gap-3"><div>
              <h2 id="configuracion-avance" class="h5 mb-1">{frase}</h2>
              <p class="text-body-secondary mb-0">{completos} de {total} pasos configurados.</p></div>"#).unwrap();
        if completos == total {
            write!(html, r#"<form method="post" action="{RUTA}/finalizar"><button class="btn btn-primary">Entrar al sistema <i class="bi bi-arrow-right" aria-hidden="true"></i></button></form>"#).unwrap();
        }
        write!(html, r#"</div><div class="progress mt-3" role="progressbar" aria-labelledby="configuracion-avance"
           aria-valuenow="{completos}" aria-valuemin="0" aria-valuemax="{total}">
           <div class="progress-bar" style="width:{porcentaje}%"></div></div></div></section>"#).unwrap();
    }

    html.push_str(r#"<div class="row row-cols-1 row-cols-md-2 g-3 mb-4">"#);
    let productos = match estado.productos {
        0 => "Sin registros activos".into(),
        1 => "1 registro activo".into(),
        n => format!("{n} registros activos"),
    };
    tarjeta(
        &mut html,
        "Productos y servicios",
        "bi-box-seam",
        &productos,
        estado.productos > 0,
        "Llena la plantilla Excel con los códigos, unidades y precios del catálogo de tu empresa.",
        Some((
            "Importar productos",
            super::importaciones::PRODUCTOS,
            "configuracion.importaciones.productos.index",
        )),
    );
    if let Some(personas) = estado.personas {
        tarjeta(
            &mut html,
            "Personas",
            "bi-person-vcard",
            if personas {
                "Catálogo con registros"
            } else {
                "Sin personas identificadas"
            },
            personas,
            "Carga el catálogo global de personas desde Excel. Esta importación es opcional.",
            Some((
                "Importar personas",
                super::importaciones::PERSONAS,
                "configuracion.personas.importaciones.index",
            )),
        );
    }
    html.push_str(r#"</div><section class="card"><div class="card-header"><h2 class="h5 mb-0">Datos para empezar a operar</h2></div>
        <div class="list-group list-group-flush">"#);
    for (paso, (listo, detalle)) in PASOS.into_iter().zip(&estado.pasos) {
        let (color, estado) = if *listo {
            ("success", "Configurado")
        } else {
            ("warning", "Pendiente")
        };
        write!(html, r#"<a class="list-group-item list-group-item-action d-flex justify-content-between align-items-center gap-3" href="{RUTA}/{}">
          <span><strong class="d-block">{}</strong><small class="text-body-secondary">{}</small></span>
          <span class="d-flex align-items-center gap-2"><span class="badge text-bg-{color}">{estado}</span><i class="bi bi-chevron-right" aria-hidden="true"></i></span></a>"#,
          paso.clave(), paso.titulo(), escapar(detalle)).unwrap();
    }
    html.push_str("</div></section></div></div>");
    html
}

fn tarjeta(
    html: &mut String,
    titulo: &str,
    icono: &str,
    estado: &str,
    listo: bool,
    descripcion: &str,
    accion: Option<(&str, &str, &str)>,
) {
    let color = if listo { "success" } else { "warning" };
    write!(html, r#"<div class="col"><section class="card h-100"><div class="card-body d-flex flex-column align-items-start gap-2">
          <div class="d-flex flex-wrap align-items-center gap-2"><h2 class="h5 mb-0"><i class="bi {icono} me-2" aria-hidden="true"></i>{titulo}</h2>
          <span class="badge text-bg-{color}">{estado}</span></div><p class="text-body-secondary">{descripcion}</p>"#).unwrap();
    if let Some((texto, destino, clave)) = accion {
        write!(
            html,
            r#"<a class="btn btn-primary mt-auto" href="{destino}" data-workspace-link="{clave}" data-workspace-label="{texto}" data-workspace-forward>{texto}</a>"#
        )
        .unwrap();
    }
    html.push_str("</div></section></div>");
}

pub fn editar(paso: Paso, ficha: &Ficha, cabecera: &Cabecera, error: Option<&str>) -> String {
    let mut html = encabezado(paso.titulo(), "bi-list-check");
    write!(html, r#"<a class="btn btn-outline-secondary btn-sm mb-3" href="{RUTA}"><i class="bi bi-arrow-left me-1" aria-hidden="true"></i>Volver a Configuración inicial</a>"#).unwrap();
    if paso == Paso::Productos {
        let ruta = super::importaciones::PRODUCTOS;
        html.push_str(&format!(r#"<a class="btn btn-outline-primary btn-sm mb-3 ms-2" href="{ruta}"
            data-workspace-link="configuracion.importaciones.productos.index" data-workspace-label="Importar productos" data-workspace-forward>
            <i class="bi bi-upload me-1" aria-hidden="true"></i>Importar productos</a>"#));
    }
    if let Some(error) = error {
        aviso(&mut html, error);
    }
    if paso == Paso::Sucursales && !cabecera.sucursales.is_empty() {
        let sucursales = cabecera
            .sucursales
            .iter()
            .map(|s| (s.id, s.nombre.clone()))
            .collect();
        html.push_str(r#"<section class="card mb-3"><div class="card-body"><form method="post" action="/contexto" class="row g-3 align-items-end">"#);
        seleccionar(
            &mut html,
            "id_sucursal",
            "Sucursal activa",
            &sucursales,
            cabecera.sucursal,
            "Selecciona una sucursal",
        );
        write!(html, r#"<input type="hidden" name="periodo" value="{}"><div class="col-12"><button class="btn btn-outline-primary">Seleccionar sucursal</button></div></form></div></section>"#, cabecera.periodo).unwrap();
    }
    if !ficha.registros.is_empty() {
        html.push_str(r#"<section class="card mb-3"><div class="card-header">Registros</div><ul class="list-group list-group-flush">"#);
        for (id, nombre) in &ficha.registros {
            let nombre = escapar(nombre);
            if ficha.categorias_inactivas.contains(id) {
                write!(html, r#"<li class="list-group-item d-flex justify-content-between align-items-center gap-2"><span>{nombre}
                    <small class="badge text-bg-secondary">Inactiva</small></span>
                    <form method="post" action="{RUTA}/categorias">
                    <button class="btn btn-outline-primary btn-sm" name="activar" value="{id}" type="submit">Activar</button></form></li>"#).unwrap();
            } else {
                write!(html, r#"<li class="list-group-item">{nombre}</li>"#).unwrap();
            }
        }
        html.push_str("</ul></section>");
    }
    if cabecera.sucursal.is_none() && matches!(paso, Paso::Bodegas | Paso::Tesoreria) {
        write!(html, r#"<div class="alert alert-info">Selecciona una sucursal para continuar. <a href="{RUTA}/sucursales">Ir a sucursales</a></div></div></div>"#).unwrap();
        return html;
    }
    let accion = paso.clave();
    write!(
        html,
        r#"<section class="card"><div class="card-body">
        <form method="post" action="{RUTA}/{accion}" class="row g-3">"#
    )
    .unwrap();
    match paso {
        Paso::Sucursales | Paso::Bodegas | Paso::Marcas | Paso::Unidades => {
            codigo_nombre(&mut html, true)
        }
        Paso::Periodos => {
            campo(
                &mut html,
                "nombre",
                "Nombre",
                "text",
                r#"maxlength="100" required"#,
            );
            campo(&mut html, "desde", "Desde", "date", "required");
            campo(&mut html, "hasta", "Hasta", "date", "required");
        }
        Paso::Categorias => {
            codigo_nombre(&mut html, true);
            seleccionar(
                &mut html,
                "plantilla",
                "Plantilla contable",
                &ficha.plantillas,
                None,
                "Sin plantilla",
            );
        }
        Paso::Plantillas => {
            seleccionar(
                &mut html,
                "categoria",
                "Categoría",
                &ficha.categorias,
                None,
                "Selecciona una categoría",
            );
            seleccionar(
                &mut html,
                "plantilla",
                "Plantilla contable",
                &ficha.plantillas,
                None,
                "Crear una plantilla",
            );
            codigo_nombre(&mut html, false);
            for (clave, etiqueta, clase) in CUENTAS_PRODUCTO {
                let cuentas = opciones_cuentas(ficha, Some(clase), false);
                seleccionar(
                    &mut html,
                    clave,
                    etiqueta,
                    &cuentas,
                    None,
                    "Selecciona una cuenta",
                );
            }
        }
        Paso::Productos => {
            codigo_nombre(&mut html, true);
            seleccionar(
                &mut html,
                "categoria",
                "Categoría",
                &ficha.categorias,
                None,
                "Selecciona una categoría",
            );
            seleccionar(
                &mut html,
                "unidad",
                "Unidad de medida",
                &ficha.unidades,
                None,
                "Selecciona una unidad",
            );
            html.push_str(r#"<div class="col-md-6"><label class="form-label" for="tipo">Tipo de producto</label><select class="form-select" id="tipo" name="tipo">
                <option value="producto">Producto inventariable</option><option value="no_inventariable">Producto no inventariable</option><option value="servicio">Servicio sin inventario</option></select></div>"#);
            campo(
                &mut html,
                "precio",
                "Precio de venta",
                "number",
                r#"step="0.01" min="0" max="1000000" required"#,
            );
        }
        Paso::Integracion => {
            let activa = if ficha.integracion.activa {
                "checked"
            } else {
                ""
            };
            write!(html, r#"<div class="col-md-6"><div class="form-check">
                <input class="form-check-input" type="checkbox" id="activa" name="activa" value="1" {activa}>
                <label class="form-check-label" for="activa">Activar contabilización automática</label></div></div>"#).unwrap();
            let fecha = escapar(ficha.integracion.fecha.as_deref().unwrap_or(""));
            campo(
                &mut html,
                "desde",
                "Fecha de inicio",
                "date",
                &format!(r#"value="{fecha}""#),
            );
            for (regla, clase) in &ficha.reglas {
                let cuentas = opciones_cuentas(ficha, clase.as_deref(), false);
                let seleccion = ficha
                    .integracion
                    .reglas
                    .get(regla)
                    .and_then(serde_json::Value::as_u64);
                seleccionar(
                    &mut html,
                    regla,
                    &regla.replace('_', " "),
                    &cuentas,
                    seleccion,
                    "Selecciona una cuenta",
                );
            }
        }
        Paso::Tesoreria => {
            seleccionar(
                &mut html,
                "caja",
                "Caja o banco en USD",
                &ficha.tesoreria,
                None,
                "Registrar una caja o banco",
            );
            codigo_nombre(&mut html, false);
            html.push_str(r#"<div class="col-md-6"><label class="form-label" for="tipo">Tipo</label><select class="form-select" id="tipo" name="tipo"><option value="caja">Caja</option><option value="banco">Banco</option></select></div>"#);
            let cuentas = opciones_cuentas(ficha, Some("activo"), true);
            seleccionar(
                &mut html,
                "cuenta",
                "Cuenta contable de efectivo",
                &cuentas,
                None,
                "Selecciona una cuenta de efectivo",
            );
        }
    }
    html.push_str(r#"<div class="col-12"><button class="btn btn-primary">Guardar</button></div></form></div></section></div></div>"#);
    html
}

fn codigo_nombre(html: &mut String, requerido: bool) {
    let requerido = if requerido { "required" } else { "" };
    campo(
        html,
        "codigo",
        "Código",
        "text",
        &format!(r#"maxlength="60" {requerido}"#),
    );
    campo(
        html,
        "nombre",
        "Nombre",
        "text",
        &format!(r#"maxlength="160" {requerido}"#),
    );
}

fn campo(html: &mut String, clave: &str, etiqueta: &str, tipo: &str, atributos: &str) {
    write!(
        html,
        r#"<div class="col-md-6"><label class="form-label" for="{clave}">{etiqueta}</label>
        <input class="form-control" id="{clave}" name="{clave}" type="{tipo}" {atributos}></div>"#
    )
    .unwrap();
}

fn seleccionar(
    html: &mut String,
    clave: &str,
    etiqueta: &str,
    opciones: &Opciones,
    actual: Option<u64>,
    vacio: &str,
) {
    write!(
        html,
        r#"<div class="col-md-6"><label class="form-label" for="{clave}">{}</label>
        <select class="form-select" id="{clave}" name="{clave}"><option value="">{vacio}</option>"#,
        escapar(etiqueta)
    )
    .unwrap();
    for (id, nombre) in opciones {
        let seleccionado = if actual == Some(*id) { "selected" } else { "" };
        write!(
            html,
            r#"<option value="{id}" {seleccionado}>{}</option>"#,
            escapar(nombre)
        )
        .unwrap();
    }
    html.push_str("</select></div>");
}

fn opciones_cuentas(ficha: &Ficha, clase: Option<&str>, efectivo: bool) -> Opciones {
    ficha
        .cuentas
        .iter()
        .filter(|c| clase.is_none_or(|clase| c.2 == clase) && c.3 == efectivo)
        .map(|c| (c.0, c.1.clone()))
        .collect()
}
