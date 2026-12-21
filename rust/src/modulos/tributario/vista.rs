use super::datos::Papel;
use super::*;
use crate::{modulos::panel::presentacion::cabecera_listado, vista_acceso::escapar as e};
use std::fmt::Write;

fn moneda(n: i64) -> String {
    let v = n.unsigned_abs();
    format!("{}{}.{:02}", if n < 0 { "-" } else { "" }, v / 100, v % 100)
}
fn etiqueta(clave: &str) -> &str {
    match clave {
        "borrador" => "Borrador",
        "revisado" => "Revisado",
        "entregado" => "Entrega registrada",
        "presentado" => "Presentación registrada",
        "revisar" => "Marcar como revisado",
        "reabrir" => "Reabrir",
        "registrar-entrega" => "Registrar constancia",
        "nomina_actualizada" => "Nómina actualizada",
        "preparado" => "Preparado",
        "respaldo_adjunto" => "Respaldo adjunto",
        "acuse" => "Acuse",
        "respaldo" => "Respaldo",
        "xml" => "XML",
        "iva_ventas" => "IVA en ventas",
        "iva_compras" => "IVA en compras",
        "iva_reembolsos_sin_credito" => "IVA de reembolsos contabilizado en gasto",
        "iva_retenido_compras" => "IVA retenido en compras",
        "iva_retenido_ventas" => "IVA retenido en ventas",
        "renta_retenida" => "Renta retenida",
        "base_registrada" => "Base registrada",
        "trabajadores" => "Trabajadores",
        "comprobantes" => "Comprobantes",
        "anulados" => "Anulados",
        "sin_identificacion" => "Sin identificación",
        _ => clave,
    }
}
fn atajo(ruta: &str, titulo: &str) -> String {
    format!(r#"<a class="btn btn-outline-primary btn-sm" href="{ruta}">{titulo}</a>"#)
}
fn boton(ruta: &str, nombre: &str) -> String {
    format!(
        r#"<a class="btn btn-primary btn-sm" data-ajax-open="{nombre}" href="{ruta}">{nombre}</a>"#
    )
}
fn titulo(f: &str) -> &'static str {
    FORMATOS
        .into_iter()
        .find(|x| x.clave == f)
        .map_or("Declaración", |x| x.titulo)
}

// Solo se interpolan las cuatro claves constantes que autoriza la sesión.
fn permitidos(s: &Sesion, sec: Seccion) -> String {
    let claves = FORMATOS
        .into_iter()
        .filter(|f| (!sec.formato() || sec.clave == f.clave) && s.cuenta.permiso(f.permiso, "leer"))
        .map(|f| format!("'{}'", f.clave))
        .collect::<Vec<_>>();
    if claves.is_empty() {
        "NULL".into()
    } else {
        claves.join(",")
    }
}
fn rango(s: &Sesion, sec: Seccion) -> String {
    format!(
        "d.id_empresa=? AND d.desde>=? AND d.hasta<=? AND d.formato IN ({})",
        permitidos(s, sec)
    )
}
fn paginacion(html: &mut String, pagina: usize, mas: bool, base: &str) {
    if pagina == 1 && !mas {
        return;
    }
    html.push_str(r#"<div class="card-footer d-flex gap-3 align-items-center">"#);
    if pagina > 1 {
        write!(
            html,
            r#"<a href="{base}pagina={}">Anterior</a>"#,
            pagina - 1
        )
        .unwrap();
    }
    write!(html, "Página {pagina}").unwrap();
    if mas {
        write!(
            html,
            r#"<a href="{base}pagina={}">Siguiente</a>"#,
            pagina + 1
        )
        .unwrap();
    }
    html.push_str("</div>");
}
fn tabla(html: &mut String, encabezado: &str, filas: &str) {
    write!(html,r#"<div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="table-light"><tr>{encabezado}</tr></thead><tbody>"#).unwrap();
    if filas.is_empty() {
        html.push_str(r#"<tr><td class="text-body-secondary text-center py-4" colspan="12">Sin registros para esta selección.</td></tr>"#);
    }
    html.push_str(filas);
    html.push_str("</tbody></table></div>");
}
fn cabecera(sec: Seccion, anio: u16, acciones: &str) -> String {
    let mut html = cabecera_listado(
        sec.titulo,
        &format!("Tributario · Ejercicio {anio} · Todas las sucursales"),
        sec.icono,
        acciones,
    );
    html.push_str(r#"<div class="app-content"><div class="container-fluid">"#);
    html
}
pub(super) fn listado(
    db: &mut Conexion,
    s: &Sesion,
    anio: u16,
    sec: Seccion,
    q: &Filtros,
) -> Result<String, Error> {
    let pagina = q
        .get("pagina")
        .and_then(|x| x.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 1_000_000);
    let limite = format!("LIMIT 26 OFFSET {}", (pagina - 1) * 25);
    let mut acciones = String::new();
    let ruta = sec.ruta;
    let crear = s.cuenta.permiso(sec.permiso, "escribir");
    if sec.clave == "formulario-107" {
        acciones.push_str(&atajo(NOMINA.ruta, "Nómina anual"));
    }
    if sec.clave == "nomina" {
        acciones.push_str(&atajo(FORMATOS[2].ruta, "Formulario 107"));
    }
    if matches!(sec.clave, "documentos" | "procesos")
        && s.cuenta.permiso(DOCUMENTOS.permiso, "leer")
    {
        acciones.push_str(&atajo(
            "/tributario/comprobantes-electronicos",
            "Comprobantes electrónicos",
        ));
    }
    if crear && (sec.formato() || matches!(sec.clave, "documentos" | "nomina")) {
        let nombre = match sec.clave {
            "nomina" => "Registrar trabajador",
            "documentos" => "Añadir respaldo",
            _ => "Preparar borrador",
        };
        acciones.push_str(&boton(&format!("{ruta}/crear"), nombre));
    }
    let mut html = cabecera(sec, anio, &acciones);
    html.push_str(r#"<section class="card clientes-directorio" data-ajax-list>"#);
    let mut filas = String::new();
    let mut base = format!("{ruta}?");
    let t = db.sql("CHAR", "TEXT");
    let condicion = rango(s, sec);
    let periodo = (s.empresa, format!("{anio}-01-01"), format!("{anio}-12-31"));
    let (encabezado, mas) = match sec.clave {
        "nomina" => {
            type Fila = (u64, String, String, i64, i64, i64, i64);
            let registros:Vec<Fila>=db.exec(format!("SELECT id,identificacion,nombre,ingresos_gravados,ingresos_exentos,aporte_personal,retencion
                FROM tr_nomina WHERE id_empresa=? AND ejercicio=? ORDER BY nombre,id {limite}"),(s.empresa,anio))?;
            let mas = registros.len() > 25;
            for (id, ident, nombre, g, x, a, r) in registros.into_iter().take(25) {
                let editar = if crear && s.cuenta.permiso(sec.permiso, "actualizar") {
                    boton(&format!("{ruta}/crear?id={id}"), "Editar")
                } else {
                    String::new()
                };
                write!(filas,r#"<tr><td>{}</td><td>{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td><td>{editar}</td></tr>"#,
                    e(&ident),e(&nombre),moneda(g),moneda(x),moneda(a),moneda(r)).unwrap();
            }
            (
                "<th>Identificación</th><th>Trabajador</th><th>Gravados</th><th>Exentos</th><th>Aporte personal</th><th>Retención</th><th>Acciones</th>",
                mas,
            )
        }
        "documentos" | "procesos" => {
            let docs = sec.clave == "documentos";
            let (origen, campos) = if docs {
                ("tr_documentos", "r.tipo,r.nombre")
            } else {
                ("tr_eventos", "r.accion,r.detalle")
            };
            type Registro = (
                u64,
                u64,
                String,
                String,
                String,
                Option<String>,
                Option<String>,
                Option<String>,
            );
            let registros:Vec<Registro>=db.exec(format!("SELECT r.id,d.id,d.formato,CAST(d.desde AS {t}),{campos},CAST(r.created_at AS {t}),u.name
                FROM {origen} r JOIN tr_declaraciones d ON d.id_empresa=r.id_empresa AND d.id=r.id_declaracion
                LEFT JOIN users u ON u.id=r.id_usuario_creacion AND u.id_empresa=d.id_empresa
                WHERE {condicion} ORDER BY r.id DESC {limite}"),periodo)?;
            let mas = registros.len() > 25;
            for (id, papel, clave, desde, tipo, nombre, fecha, autor) in
                registros.into_iter().take(25)
            {
                let link = if docs {
                    atajo(&format!("{ruta}/{id}/descargar"), "Descargar")
                } else {
                    atajo(&format!("/tributario/{clave}/{papel}"), "Ver detalle")
                };
                write!(filas,"<tr><td>{}</td><td>{} #{papel} · {}</td><td>{}</td><td>{}</td><td>{}</td><td>{link}</td></tr>",
                    e(&fecha.unwrap_or_default()),titulo(&clave),e(&desde),e(etiqueta(&tipo)),e(&nombre.unwrap_or_default()),e(&autor.unwrap_or_default())).unwrap();
            }
            (
                "<th>Registro</th><th>Papel de trabajo</th><th>Tipo</th><th>Detalle</th><th>Responsable</th><th>Acciones</th>",
                mas,
            )
        }
        _ => {
            let estado = q.get("estado").map_or("", String::as_str);
            let mut opciones = String::new();
            let estados = ["borrador", "revisado", "presentado", "entregado"];
            if !estado.is_empty() && !estados.contains(&estado) {
                return Err(Error::Campo("estado", "Estado no válido."));
            }
            for clave in estados {
                write!(
                    opciones,
                    r#"<option value="{clave}" {}>{}</option>"#,
                    if clave == estado { "selected" } else { "" },
                    etiqueta(clave)
                )
                .unwrap();
            }
            base = format!("{ruta}?estado={estado}&amp;");
            write!(html,r#"<div class="card-body"><form action="{ruta}" method="get" class="d-flex flex-wrap align-items-center gap-2">
                <label for="tr-estado">Estado</label><select class="form-select w-auto" id="tr-estado" name="estado"><option value="">Todos</option>{opciones}</select>
                <button class="btn btn-outline-primary">Filtrar</button></form>
                <p class="text-body-secondary small mb-0 mt-2">Papeles de trabajo internos en USD. La presentación ante el SRI se realiza por separado.</p></div>"#).unwrap();
            let registros:Vec<(u64,String,String,String,String,Option<String>)>=db.exec(format!("SELECT d.id,d.formato,CAST(d.desde AS {t}),CAST(d.hasta AS {t}),d.estado,d.referencia_externa
                FROM tr_declaraciones d WHERE {condicion} AND (CAST(? AS {t})='' OR d.estado=?) ORDER BY d.desde DESC,d.id DESC {limite}"),
                (periodo.0,periodo.1,periodo.2,estado,estado))?;
            let mas = registros.len() > 25;
            for (id, f, desde, hasta, estado, referencia) in registros.into_iter().take(25) {
                let color = match estado.as_str() {
                    "revisado" => "primary",
                    "presentado" | "entregado" => "success",
                    _ => "secondary",
                };
                write!(filas,r#"<tr><td>#{id} · {}</td><td>{} – {}</td><td><span class="badge text-bg-{color}">{}</span></td><td>{}</td><td class="text-end">
                    <a class="btn btn-sm btn-outline-secondary" href="{ruta}/{id}" aria-label="Ver detalle"><i class="bi bi-eye"></i></a>
                    <a class="btn btn-sm btn-outline-primary" href="{ruta}/{id}/exportar">CSV</a></td></tr>"#,
                    titulo(&f),e(&desde),e(&hasta),e(etiqueta(&estado)),e(&referencia.unwrap_or_default())).unwrap();
            }
            (
                "<th>Documento</th><th>Período</th><th>Estado</th><th>Referencia externa</th><th class=\"text-end\">Acciones</th>",
                mas,
            )
        }
    };
    tabla(&mut html, encabezado, &filas);
    paginacion(&mut html, pagina, mas, &base);
    html.push_str("</section></div></div>");
    Ok(html)
}

fn formulario(
    s: &Sesion,
    anio: u16,
    ruta: &str,
    volver: &str,
    contenido: &str,
    titulo: &str,
    archivo: bool,
) -> String {
    let modo = if archivo {
        "data-ajax-archivos-json"
    } else {
        "data-ajax-urlencoded"
    };
    format!(
        r#"<form action="{ruta}" method="post" class="card" data-ajax-form data-ajax-action {modo} data-ajax-destino="{volver}">
        <input type="hidden" name="empresa" value="{}"><input type="hidden" name="ejercicio" value="{anio}">
        <div class="card-body"><div class="row g-3">{contenido}</div></div>
        <div class="card-footer d-flex gap-2 justify-content-end"><button class="btn btn-primary">{titulo}</button></div></form>"#,
        s.empresa
    )
}
fn campo(k: &str, label: &str, valor: &str, attr: &str) -> String {
    format!(
        r#"<div class="col-md-6"><label for="tr-{k}" class="form-label">{label}</label>
        <input id="tr-{k}" name="{k}" class="form-control" value="{}" {attr}></div>"#,
        e(valor)
    )
}
const IMPORTE: &str = r#"type="number" min="0" max="1000000000" step="0.01" required"#;
pub(super) fn crear(
    db: &mut Conexion,
    s: &Sesion,
    anio: u16,
    sec: Seccion,
    q: &Filtros,
) -> Result<String, Error> {
    let mut body = format!(
        r#"<div class="col-12 fw-semibold">{} · {anio}</div>"#,
        sec.titulo
    );
    let id = q.get("id").and_then(|x| x.parse::<u64>().ok());
    let mut guardar = "Preparar borrador";
    match sec.clave {
        "nomina" => {
            guardar = "Guardar trabajador";
            let (ident, nombre, g, x, a, r): (String, String, i64, i64, i64, i64) = if let Some(
                id,
            ) = id
            {
                if !s.cuenta.permiso(sec.permiso, "actualizar") {
                    return Err(Error::Estado(StatusCode::FORBIDDEN));
                }
                db.exec_first("SELECT identificacion,nombre,ingresos_gravados,ingresos_exentos,aporte_personal,retencion FROM tr_nomina
                    WHERE id_empresa=? AND ejercicio=? AND id=?",(s.empresa,anio,id))?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?
            } else {
                Default::default()
            };
            if id.is_some() {
                body.push_str(&campo("identificacion","Identificación",&ident,"required readonly"));
            } else {
                body.push_str(r#"<div class="col-md-6"><label for="tr-identificacion" class="form-label">Identificación</label>
                    <div data-selector-persona="/personas/formularios/nomina-tributaria" data-persona-permitir-existente>
                    <input id="tr-identificacion" name="identificacion" class="form-control" maxlength="30" required autocomplete="off" data-identificacion-persona>
                    <div class="list-group mt-1" data-persona-resultados hidden></div><p class="form-text mb-0" data-persona-estado role="status" hidden></p></div></div>"#);
            }
            body.push_str(&campo(
                "nombre",
                "Trabajador",
                &nombre,
                "maxlength=180 required",
            ));
            for (k, label, valor) in [
                ("ingresos_gravados", "Ingresos gravados", g),
                ("ingresos_exentos", "Ingresos exentos", x),
                ("aporte_personal", "Aporte personal", a),
                ("retencion", "Retención", r),
            ] {
                body.push_str(&campo(k, label, &moneda(valor), IMPORTE));
            }
        }
        "documentos" => {
            guardar = "Guardar respaldo";
            let t = db.sql("CHAR", "TEXT");
            let opciones: Vec<(u64, String, String, String, String)> = db.exec(
                format!(
                    "SELECT d.id,d.formato,CAST(d.desde AS {t}),CAST(d.hasta AS {t}),d.estado
                FROM tr_declaraciones d WHERE {} ORDER BY d.desde DESC,d.id DESC",
                    rango(s, sec)
                ),
                (s.empresa, format!("{anio}-01-01"), format!("{anio}-12-31")),
            )?;
            body.push_str(r#"<div class="col-12"><label for="tr-papel" class="form-label">Papel de trabajo</label><select name="id_declaracion" id="tr-papel" class="form-select" required><option value="">Selecciona un registro</option>"#);
            for (numero, clave, desde, hasta, estado) in opciones {
                write!(
                    body,
                    r#"<option value="{numero}" {}>#{numero} · {} · {} – {} · {}</option>"#,
                    if id == Some(numero) { "selected" } else { "" },
                    titulo(&clave),
                    e(&desde),
                    e(&hasta),
                    e(etiqueta(&estado))
                )
                .unwrap();
            }
            body.push_str(r#"</select></div><div class="col-md-6"><label for="tr-tipo" class="form-label">Tipo</label><select name="tipo" class="form-select" id="tr-tipo">
            <option value="respaldo">Documento de respaldo</option><option value="acuse">Acuse o constancia</option><option value="xml">XML recibido</option></select></div>"#);
            body.push_str(&campo(
                "nombre",
                "Nombre del respaldo",
                "",
                "required maxlength=180",
            ));
            body.push_str(r#"<div class="col-12"><label for="tr-archivo" class="form-label">PDF, XML, CSV o XLSX · Hasta 10 MB</label>
            <input type="file" class="form-control" id="tr-archivo" name="archivo" accept=".pdf,.xml,.csv,.xlsx" data-adjunto-max="10485760" required></div>"#);
        }
        clave => {
            if clave != "formulario-107" {
                body.push_str(r#"<div class="col-md-6"><label for="tr-mes" class="form-label">Mes</label><select class="form-select" name="mes" id="tr-mes" required><option value="">Selecciona el mes</option>"#);
                for (i, mes) in [
                    "Enero",
                    "Febrero",
                    "Marzo",
                    "Abril",
                    "Mayo",
                    "Junio",
                    "Julio",
                    "Agosto",
                    "Septiembre",
                    "Octubre",
                    "Noviembre",
                    "Diciembre",
                ]
                .iter()
                .enumerate()
                {
                    write!(body, r#"<option value="{}">{mes}</option>"#, i + 1).unwrap();
                }
                body.push_str("</select></div>");
            }
            if clave == "formulario-103" {
                body.push_str(&campo("base_nomina", "Base de nómina", "0.00", IMPORTE));
                body.push_str(&campo(
                    "retencion_nomina",
                    "Retención de nómina",
                    "0.00",
                    IMPORTE,
                ));
            }
            if clave == "formulario-104" {
                body.push_str(r#"<div class="col-md-6 align-self-end"><label><input class="form-check-input" type="checkbox" name="semestral" value="1"> Semestral (enero o julio)</label></div>"#);
            }
            body.push_str(r#"<p class="small text-body-secondary mb-0">Si existe un borrador del mismo período se volverá a calcular con los datos actuales de la empresa.</p>"#);
        }
    }
    Ok(formulario(
        s,
        anio,
        sec.ruta,
        sec.ruta,
        &body,
        guardar,
        sec.clave == "documentos",
    ))
}

pub(super) fn transicion(
    s: &Sesion,
    sec: Seccion,
    p: &Papel,
    accion: &str,
) -> Result<String, Error> {
    if !s.cuenta.permiso(p.formato.permiso, "actualizar") {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    datos::destino(p, accion)?;
    let mut body = format!(
        r#"<div class="col-12">{} #{} · {} – {}</div>"#,
        p.formato.titulo,
        p.id,
        e(&p.desde),
        e(&p.hasta)
    );
    if accion == "registrar-entrega" {
        body.push_str(&campo(
            "referencia_externa",
            "Referencia externa",
            "",
            "maxlength=100 required",
        ));
        body.push_str(&campo(
            "fecha_externa",
            "Fecha de entrega",
            "",
            "type=date required",
        ));
        body.push_str(r#"<small>Registra una entrega ya realizada. Adjunta primero el acuse en Gestión documental.</small>"#);
    } else {
        body.push_str(&campo("motivo", "Motivo", "", "required maxlength=250"));
    }
    let url = format!("{}/{}", sec.ruta, p.id);
    Ok(formulario(
        s,
        p.desde[..4].parse().map_err(|_| Error::Base)?,
        &format!("{url}/{accion}"),
        &url,
        &body,
        etiqueta(accion),
        false,
    ))
}

fn columnas(clave: &str) -> &'static [(&'static str, &'static str)] {
    match clave {
        "formulario-103" => &[
            ("codigo", "Código"),
            ("tasa", "Porcentaje"),
            ("base", "Base"),
            ("retenido", "Retenido"),
        ],
        "formulario-104" => &[
            ("modulo", "Origen"),
            ("tasa", "Tarifa (%)"),
            ("base", "Base neta"),
            ("impuesto", "IVA"),
        ],
        "formulario-107" => &[
            ("identificacion", "Identificación"),
            ("nombre", "Trabajador"),
            ("ingresos_gravados", "Ingresos gravados"),
            ("ingresos_exentos", "Ingresos exentos"),
            ("aporte_personal", "Aporte personal"),
            ("retencion", "Retención"),
        ],
        _ => &[
            ("fecha", "Fecha"),
            ("modulo", "Origen"),
            ("tipo", "Tipo"),
            ("numero", "Comprobante"),
            ("identificacion", "Identificación"),
            ("tipo_identificacion", "Tipo de identificación"),
            ("tercero", "Tercero"),
            ("documento_origen", "Documento de origen"),
            ("codigo_reembolso", "Código de reembolso"),
            ("comprobantes_reembolso", "Claves de sustento de reembolso"),
            ("base", "Base"),
            ("impuesto", "Impuesto"),
            ("total", "Total"),
            ("anulado_at", "Anulado el"),
        ],
    }
}
fn valor(k: &str, v: &Value) -> String {
    if let Some(n) = v.as_i64() {
        if matches!(
            k,
            "trabajadores" | "anulados" | "comprobantes" | "sin_identificacion"
        ) {
            return n.to_string();
        }
        return moneda(n);
    }
    v.as_str().unwrap_or_default().to_owned()
}
pub(super) fn detalle(
    db: &mut Conexion,
    s: &Sesion,
    sec: Seccion,
    p: &Papel,
) -> Result<String, Error> {
    let url = format!("{}/{}", sec.ruta, p.id);
    let mut html = cabecera(
        p.formato,
        s.periodo(db)?,
        &atajo(sec.ruta, "Volver al listado"),
    );
    write!(html,r#"<section class="card" data-ajax-list><div class="card-header d-flex gap-2 flex-wrap align-items-center">
        <strong class="me-auto">#{} · {} – {} · {}</strong>{}"#,p.id,e(&p.desde),e(&p.hasta),e(etiqueta(&p.estado)),atajo(&format!("{url}/exportar"),"Exportar CSV")).unwrap();
    if s.cuenta.permiso(sec.permiso, "actualizar")
        && s.cuenta.permiso(p.formato.permiso, "actualizar")
    {
        for accion in ["revisar", "reabrir", "registrar-entrega"] {
            if datos::destino(p, accion).is_ok() {
                html.push_str(&boton(&format!("{url}/{accion}"), etiqueta(accion)));
            }
        }
    }
    if s.cuenta.permiso(DOCUMENTOS.permiso, "leer")
        && s.cuenta.permiso(DOCUMENTOS.permiso, "escribir")
    {
        html.push_str(&boton(
            &format!("/tributario/documentos/crear?id={}", p.id),
            "Añadir respaldo",
        ));
    }
    html.push_str(r#"</div><div class="card-body"><div class="row g-3">"#);
    for (clave, v) in p.resumen.as_object().ok_or(Error::Base)? {
        write!(
            html,
            r#"<div class="col-sm"><small>{}</small><div class="fw-semibold">{}</div></div>"#,
            e(etiqueta(clave)),
            e(&valor(clave, v))
        )
        .unwrap();
    }
    html.push_str("</div>");
    if let Some(r) = &p.referencia {
        write!(
            html,
            "<p>Referencia externa · {} · {}</p>",
            e(r),
            e(p.fecha_externa.as_deref().unwrap_or_default())
        )
        .unwrap();
    }
    for nota in &p.observaciones {
        write!(
            html,
            r#"<p class="small text-body-secondary mb-0 mt-2">{}</p>"#,
            e(nota)
        )
        .unwrap();
    }
    html.push_str("</div>");
    let cols = columnas(p.formato.clave);
    let cab = cols
        .iter()
        .map(|(_, v)| format!("<th>{v}</th>"))
        .collect::<String>();
    let mut filas = String::new();
    for fila in &p.detalle {
        filas.push_str("<tr>");
        for &(k, _) in cols {
            write!(filas, "<td>{}</td>", e(&valor(k, &fila[k]))).unwrap();
        }
        filas.push_str("</tr>");
    }
    tabla(&mut html, &cab, &filas);
    if s.cuenta.permiso(DOCUMENTOS.permiso, "leer") {
        let adjuntos:Vec<(u64,String,String)>=db.exec("SELECT id,tipo,nombre FROM tr_documentos WHERE id_empresa=? AND id_declaracion=? ORDER BY id DESC",(s.empresa,p.id))?;
        for (id, tipo, nombre) in adjuntos {
            write!(html,r#"<div class="card-footer"><a href="/tributario/documentos/{id}/descargar">{} · {}</a></div>"#,e(etiqueta(&tipo)),e(&nombre)).unwrap();
        }
    }
    html.push_str("</section></div></div>");
    Ok(html)
}
fn csv(v: &str) -> String {
    let prefijo =
        if v.trim_start().starts_with(['=', '+', '-', '@']) || v.starts_with(['\r', '\n', '\t']) {
            "'"
        } else {
            ""
        };
    format!("\"{prefijo}{}\"", v.replace('"', "\"\""))
}
pub(super) fn exportar(p: &Papel) -> Result<Response, Error> {
    let cols = columnas(p.formato.clave);
    let mut salida = format!(
        "\u{feff}{}\r\n",
        cols.iter()
            .map(|(_, nombre)| csv(nombre))
            .collect::<Vec<_>>()
            .join(";")
    );
    for fila in &p.detalle {
        let campos = cols
            .iter()
            .map(|&(k, _)| {
                let v = valor(k, &fila[k]);
                if fila[k].is_i64() { v } else { csv(&v) }
            })
            .collect::<Vec<_>>();
        salida.push_str(&campos.join(";"));
        salida.push_str("\r\n");
    }
    Ok((
        [
            ("content-type", "text/csv; charset=utf-8"),
            ("cache-control", "private, no-store"),
            (
                "content-disposition",
                &format!("attachment; filename=\"{}-{}.csv\"", p.formato.clave, p.id),
            ),
        ],
        salida,
    )
        .into_response())
}
#[test]
fn csv_seguro_y_montos() {
    assert_eq!(csv(" =1+3"), "\"' =1+3\"");
    assert_eq!(csv("a\"b"), "\"a\"\"b\"");
    assert_eq!(moneda(-125), "-1.25");
}
