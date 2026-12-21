use std::fmt::Write;

use serde_json::Value;

use super::{RUTA, datos::Grupo};
use crate::{
    modulos::{
        configuracion::{administracion::Error, importaciones::identificador},
        panel::presentacion::cabecera_listado,
    },
    vista_acceso::escapar as e,
};

const MONEDAS: &[&str] = &[
    "USD", "EUR", "GBP", "CAD", "COP", "PEN", "MXN", "BRL", "CHF", "JPY", "CNY",
];
const CLASES: &[(&str, &str)] = &[
    ("activo", "Activo"),
    ("pasivo", "Pasivo"),
    ("patrimonio", "Patrimonio"),
    ("ingreso", "Ingreso"),
    ("gasto", "Costo y gasto"),
];
const FLUJOS: &[(&str, &str)] = &[
    ("operacion", "Operación"),
    ("inversion", "Inversión"),
    ("financiacion", "Financiación"),
    ("apertura", "Apertura"),
    ("traslado", "Traslado interno"),
];

fn texto(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn entero(v: &Value) -> u64 {
    v.as_u64().unwrap_or(0)
}
fn importe(v: &Value) -> String {
    super::super::balance::decimal(i128::from(v.as_i64().unwrap_or(0)))
}
fn dinero(v: u64) -> String {
    super::super::balance::decimal(i128::from(v))
}
fn fecha(nombre: &str, valor: &str) -> String {
    format!(
        r#"<input type="date" name="{nombre}" value="{}" class="form-control" required>"#,
        e(valor)
    )
}
fn campo(nombre: &str, etiqueta: &str, tipo: &str, valor: &str, atributos: &str) -> String {
    format!(
        r#"<label class="w-100"><span class="form-label d-block">{}</span><input name="{nombre}" class="form-control" type="{tipo}" value="{}" {atributos}></label>"#,
        e(etiqueta),
        e(valor)
    )
}
fn seleccionar(
    nombre: &str,
    opciones: impl IntoIterator<Item = (String, String)>,
    opcional: bool,
) -> String {
    let mut html = format!(
        r#"<select class="form-select" name="{nombre}" {}><option value="">Seleccionar</option>"#,
        if opcional { "" } else { "required" }
    );
    for (valor, texto) in opciones {
        write!(
            html,
            r#"<option value="{}">{}</option>"#,
            e(&valor),
            e(&texto)
        )
        .unwrap();
    }
    html.push_str("</select>");
    html
}
fn selector(nombre: &str, url: &str, opcional: bool) -> String {
    format!(
        r#"<select name="{nombre}" class="form-select" data-select2-url="{}" data-select2-min="0" data-select2-placeholder="Buscar o seleccionar" {}><option value=""></option></select>"#,
        e(url),
        if opcional { "" } else { "required" }
    )
}
fn formulario(destino: &str, clave: bool) -> Result<String, Error> {
    let mut html = format!(
        r#"<form class="row g-3 align-items-end" method="post" action="{}">"#,
        e(destino)
    );
    if clave {
        let clave = identificador().ok_or(Error::Base)?;
        write!(
            html,
            r#"<input type="hidden" name="clave_operacion" value="{}">"#,
            e(&clave)
        )
        .unwrap();
    }
    Ok(html)
}
fn titulo_seccion(html: &mut String, titulo: &str, icono: &str) {
    write!(html,r#"<section class="card clientes-directorio mb-3"><div class="card-header bg-body"><span class="fw-semibold"><i class="bi {icono} me-2"></i>{}</span></div><div class="card-body">"#,e(titulo)).unwrap();
}
fn tabla(html: &mut String, encabezados: &[&str]) {
    html.push_str(r#"<div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="table-light"><tr>"#);
    for h in encabezados {
        write!(html, "<th>{}</th>", e(h)).unwrap();
    }
    html.push_str("</tr></thead><tbody>");
}
fn sin_datos(html: &mut String, numero: usize, mensaje: &str) {
    write!(
        html,
        r#"<tr><td colspan="{numero}" class="text-center text-body-secondary py-4">{}</td></tr>"#,
        e(mensaje)
    )
    .unwrap();
}
const FIN_TABLA: &str = "</tbody></table></div>";
const FIN_SECCION: &str = "</div></section>";

pub(super) fn indice(
    grupos: &[(u64, String, String, String, String)],
    empresas: &[(u64, String)],
    hoy: &str,
) -> String {
    let mut html = cabecera_listado(
        "Consolidación financiera",
        "Contabilidad · Grupos de empresas",
        "bi-diagram-3",
        r##"<a class="btn btn-primary" href="#nuevo"><i class="bi bi-plus-lg"></i> Nuevo grupo</a>"##,
    );
    html.push_str(r#"<div class="app-content"><div class="container-fluid"><section class="card clientes-directorio mb-3">"#);
    tabla(
        &mut html,
        &["Código", "Grupo", "Matriz", "Moneda", "Acciones"],
    );
    if grupos.is_empty() {
        sin_datos(&mut html, 5, "Todavía no hay grupos de consolidación.");
    }
    for (id, codigo, nombre, moneda, matriz) in grupos {
        write!(html,r#"<tr><td><a href="{RUTA}/{id}">{}</a></td><td>{}</td><td>{}</td><td>{}</td><td><a href="{RUTA}/{id}" class="btn btn-outline-primary btn-sm" aria-label="Ver grupo" title="Ver grupo"><i class="bi bi-eye"></i></a></td></tr>"#,e(codigo),e(nombre),e(matriz),e(moneda)).unwrap();
    }
    write!(html,r#"{FIN_TABLA}<div class="card-footer small text-body-secondary">{} grupos</div></section><section id="nuevo" class="card clientes-directorio"><div class="card-header fw-semibold">Nuevo grupo consolidado</div><div class="card-body"><form class="row g-3 align-items-end" method="post" action="{RUTA}"><div class="col-md-4">{}</div><div class="col-md-8">{}</div><div class="col-md-6"><label class="form-label">Empresa matriz</label>{}</div><div class="col-md-3"><label class="form-label">Moneda de presentación</label>{}</div><div class="col-md-3"><label class="form-label">Inicio del perímetro</label>{}</div><div class="col-12"><button class="btn btn-primary"><i class="bi bi-check2-circle"></i> Crear grupo</button></div></form></div></section></div></div>"#,grupos.len(),campo("codigo","Código","text","","required maxlength=40"),campo("nombre","Nombre del grupo","text","","required maxlength=160"),seleccionar("id_matriz",empresas.iter().map(|(id,n)|(id.to_string(),n.clone())),false),seleccionar("moneda",MONEDAS.iter().map(|m|(m.to_string(),m.to_string())),false),fecha("desde",hoy)).unwrap();
    html
}

pub(super) fn grupo(g: &Grupo, d: &Value) -> Result<String, Error> {
    let ruta = format!("{RUTA}/{}", g.id);
    let accion = format!("{ruta}/acciones");
    let hoy = texto(&d["hoy"]);
    let entidades = d["entidades"].as_array().ok_or(Error::Base)?;
    let mut html = cabecera_listado(
        &g.nombre,
        &format!("{} · Presentación {}", g.codigo, g.moneda),
        "bi-diagram-3",
        &format!(
            r#"<a class="btn btn-outline-secondary" href="{RUTA}"><i class="bi bi-arrow-left"></i> Grupos</a>"#
        ),
    );
    html.push_str(r#"<div class="app-content"><div class="container-fluid">"#);
    titulo_seccion(
        &mut html,
        "Generar estados consolidados",
        "bi-file-earmark-bar-graph",
    );
    write!(html,r#"<p class="text-body-secondary">Revisa el perímetro, mapea las cuentas de cada empresa y registra las eliminaciones antes de generar un cierre. Se conservará una instantánea de las partidas, tasas y ajustes para revisión.</p>{}<div class="col-md-5"><label class="form-label">Desde</label>{}</div><div class="col-md-5"><label class="form-label">Hasta</label>{}</div><div class="col-md-2"><button class="btn btn-primary w-100"><i class="bi bi-file-earmark-check"></i> Generar</button></div></form>"#,formulario(&format!("{accion}/cierre"),true)?,fecha("desde",&format!("{}-01-01",hoy.get(..4).unwrap_or("2026"))),fecha("hasta",hoy)).unwrap();
    tabla(&mut html, &["Desde", "Hasta", "Moneda", "Estado", "Acción"]);
    let cierres = d["cierres"].as_array().ok_or(Error::Base)?;
    if cierres.is_empty() {
        sin_datos(&mut html, 5, "No hay cierres generados.");
    }
    for c in cierres {
        write!(html,r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td><a class="btn btn-outline-primary btn-sm" title="Ver estados" aria-label="Ver estados" href="{ruta}/cierres/{}"><i class="bi bi-eye"></i></a></td></tr>"#,e(texto(&c[1])),e(texto(&c[2])),e(texto(&c[3])),if texto(&c[4])=="publicado"{"Publicado"}else{"Borrador"},entero(&c[0])).unwrap();
    }
    html.push_str(FIN_TABLA);
    html.push_str(FIN_SECCION);
    titulo_seccion(
        &mut html,
        "Entidades y equivalencias contables",
        "bi-buildings",
    );
    tabla(
        &mut html,
        &[
            "Empresa",
            "Participación",
            "Desde",
            "Hasta",
            "Cuentas sin mapear",
        ],
    );
    for f in entidades {
        write!(
            html,
            "<tr><td>{}</td><td>{} %</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            e(texto(&f[1])),
            dinero(entero(&f[2])),
            e(texto(&f[3])),
            e(f[4].as_str().unwrap_or("Vigente")),
            entero(&f[5])
        )
        .unwrap();
    }
    html.push_str(FIN_TABLA);
    let nuevas = d["empresas"].as_array().ok_or(Error::Base)?;
    write!(html,r#"<details class="border rounded p-3 my-3"><summary class="fw-semibold">Agregar entidad controlada</summary><p class="small text-body-secondary mt-2">El porcentaje representa participación económica. Incluye únicamente entidades sobre las que existe control. Si cambia el perímetro durante el período, prepara cierres por intervalo y los ajustes de adquisición o disposición.</p>{}<div class="col-md-5"><label class="form-label">Empresa</label>{}</div><div class="col-md-2">{}</div><div class="col-md-2"><label class="form-label">Desde</label>{}</div><div class="col-md-2"><label class="form-label">Hasta (opcional)</label><input class="form-control" type="date" name="hasta"></div><div class="col-12"><button class="btn btn-primary">Agregar entidad</button></div></form></details>"#,formulario(&format!("{accion}/entidad"),false)?,seleccionar("id_empresa",nuevas.iter().filter(|a|!entidades.iter().any(|b|b[0]==a[0])).map(|a|(entero(&a[0]).to_string(),texto(&a[1]).into())),false),campo("participacion","Participación (%)","number","100","min=0.01 max=100 step=0.01 required"),fecha("desde",hoy)).unwrap();
    for f in entidades {
        let id = entero(&f[0]);
        write!(html,r#"<details class="border rounded p-3 mb-2"><summary class="fw-semibold">Mapear cuentas de {}</summary><div class="d-flex flex-wrap align-items-end gap-2 mt-3"><form method="post" action="{accion}/mapear-codigos"><input type="hidden" name="id_empresa" value="{id}"><button class="btn btn-outline-primary"><i class="bi bi-link-45deg"></i> Vincular códigos equivalentes</button></form></div><hr>{}<input type="hidden" name="id_empresa" value="{id}"><div class="col-md-5"><label class="form-label">Cuenta de origen</label>{}</div><div class="col-md-5"><label class="form-label">Cuenta consolidada</label>{}</div><div class="col-md-2"><button class="btn btn-primary">Mapear</button></div></form></details>"#,e(texto(&f[1])),formulario(&format!("{accion}/mapear"),false)?,selector("id_cuenta",&format!("{ruta}/opciones/locales?id_empresa={id}"),false),selector("id_consolidada",&format!("{ruta}/opciones/cuentas"),false)).unwrap();
    }
    html.push_str(FIN_SECCION);
    titulo_seccion(&mut html, "Plan de cuentas consolidado", "bi-journal-text");
    let cuentas = d["cuentas"].as_array().ok_or(Error::Base)?;
    write!(html,r#"<details class="border rounded p-3 mb-3"><summary class="fw-semibold">Nueva cuenta consolidada</summary>{}<div class="col-md-3">{}</div><div class="col-md-5">{}</div><div class="col-md-4"><label class="form-label">Clase</label>{}</div><div class="col-md-6"><label><input class="form-check-input me-2" type="checkbox" name="efectivo" value="1"> Cuenta de efectivo</label></div><div class="col-12"><button class="btn btn-primary">Agregar cuenta</button></div></form></details><details><summary>Consultar plan de cuentas ({} cuentas)</summary>"#,formulario(&format!("{accion}/cuenta"),false)?,campo("codigo","Código","text","","required maxlength=40"),campo("nombre","Nombre","text","","required maxlength=160"),seleccionar("clase",CLASES.iter().map(|(k,v)|(k.to_string(),v.to_string())),false),cuentas.len()).unwrap();
    tabla(&mut html, &["Código", "Cuenta", "Clase", "Efectivo"]);
    for f in cuentas {
        write!(
            html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            e(texto(&f[1])),
            e(texto(&f[2])),
            e(texto(&f[3])),
            if f[4].as_bool() == Some(true) {
                "Sí"
            } else {
                "—"
            }
        )
        .unwrap();
    }
    html.push_str(FIN_TABLA);
    html.push_str("</details>");
    html.push_str(FIN_SECCION);
    if g.moneda != "USD" {
        titulo_seccion(
            &mut html,
            "Tipos de cambio históricos",
            "bi-currency-exchange",
        );
        write!(html,r#"<p class="text-body-secondary">Registra unidades de {} por cada USD y la fuente de la cotización. Se usan fechas de transacción para ingresos, gastos y patrimonio histórico y la tasa de cierre para activos y pasivos.</p>{}<div class="col-md-3"><label class="form-label">Fecha</label>{}</div><div class="col-md-3">{}</div><div class="col-md-4">{}</div><div class="col-md-2"><button class="btn btn-primary">Registrar</button></div></form>"#,e(&g.moneda),formulario(&format!("{accion}/tasa"),false)?,fecha("fecha",hoy),campo("tasa","Tasa por USD","number","","required min=0.000001 step=0.000001"),campo("fuente","Fuente de la tasa","text","","required maxlength=160")).unwrap();
        tabla(&mut html, &["Fecha", "Tasa", "Fuente"]);
        for t in d["tasas"].as_array().ok_or(Error::Base)? {
            let n = entero(&t[1]);
            write!(
                html,
                "<tr><td>{}</td><td>{}.{:06}</td><td>{}</td></tr>",
                e(texto(&t[0])),
                n / 1_000_000,
                n % 1_000_000,
                e(texto(&t[2]))
            )
            .unwrap();
        }
        html.push_str(FIN_TABLA);
        html.push_str(FIN_SECCION);
    }
    titulo_seccion(
        &mut html,
        "Conciliación y eliminaciones intercompañía",
        "bi-arrow-left-right",
    );
    write!(html,r#"<details class="border rounded p-3 mb-3"><summary class="fw-semibold">Conciliar dos partidas de origen</summary>{}<div class="col-md-6"><label class="form-label">Partida deudora</label>{}</div><div class="col-md-6"><label class="form-label">Partida acreedora</label>{}</div><div class="col-md-3"><label class="form-label">Fecha de eliminación</label>{}</div><div class="col-md-3">{}</div><div class="col-md-6">{}</div><div class="col-12"><button class="btn btn-primary">Registrar eliminación</button></div></form></details>"#,formulario(&format!("{accion}/conciliar"),true)?,selector("id_linea_debe",&format!("{ruta}/opciones/partidas-debe"),false),selector("id_linea_haber",&format!("{ruta}/opciones/partidas-haber"),false),fecha("fecha",hoy),campo("importe_usd","Importe de origen (USD)","number","","required min=0.01 step=0.01"),campo("concepto","Sustento de la correspondencia","text","","required maxlength=250")).unwrap();
    write!(html,r#"<details class="border rounded p-3 mb-3"><summary class="fw-semibold">Ajuste de consolidación manual</summary>{}<div class="col-md-3"><label class="form-label">Fecha</label>{}</div><div class="col-md-4"><label class="form-label">Tipo</label>{}</div><div class="col-md-5"><label class="form-label">Flujo de efectivo, si aplica</label>{}</div><div class="col-12">{}</div><div class="col-12"><p class="text-body-secondary small">Importes expresados en {}. La atribución de resultados y patrimonio a una entidad determina la participación no controladora.</p>"#,formulario(&format!("{accion}/ajuste"),true)?,fecha("fecha",hoy),seleccionar("tipo",[("eliminacion","Eliminación"),("inversion","Inversión en subsidiaria"),("utilidad_no_realizada","Utilidad no realizada"),("reclasificacion","Reclasificación"),("adquisicion","Adquisición o disposición")].map(|(a,b)|(a.into(),b.into())),false),seleccionar("flujo",FLUJOS.iter().map(|(a,b)|(a.to_string(),b.to_string())),true),campo("concepto","Motivo o referencia de soporte","text","","required maxlength=250"),e(&g.moneda)).unwrap();
    tabla(
        &mut html,
        &["Cuenta", "Entidad atribuida (opcional)", "Debe", "Haber"],
    );
    for _ in 0..10 {
        write!(html,r#"<tr><td style="min-width:220px">{}</td><td>{}</td><td><input class="form-control text-end" name="debe[]" type="number" step="0.01" min="0" value="0"></td><td><input class="form-control text-end" name="haber[]" type="number" step="0.01" min="0" value="0"></td></tr>"#,selector("cuenta[]",&format!("{ruta}/opciones/cuentas"),true),seleccionar("empresa[]",entidades.iter().map(|a|(entero(&a[0]).to_string(),texto(&a[1]).into())),true)).unwrap();
    }
    write!(html,r#"{FIN_TABLA}</div><div class="col-12"><button class="btn btn-primary"><i class="bi bi-check2-circle"></i> Registrar ajuste</button></div></form></details>"#).unwrap();
    let ajustes = d["ajustes"].as_array().ok_or(Error::Base)?;
    tabla(
        &mut html,
        &[
            "Número",
            "Fecha",
            "Concepto",
            "Tipo",
            "Importe",
            "Reversión",
        ],
    );
    if ajustes.is_empty() {
        sin_datos(&mut html, 6, "No hay eliminaciones ni ajustes.");
    }
    for a in ajustes {
        let id = entero(&a[0]);
        let mut reversa = String::new();
        if a[5].is_null() && !ajustes.iter().any(|v| entero(&v[5]) == id) {
            write!(reversa,r#"<details><summary>Revertir</summary>{}<input type="hidden" name="id_ajuste" value="{id}"><div class="col-12">{}</div><div class="col-12">{}</div><div class="col-12"><button class="btn btn-outline-danger btn-sm">Confirmar</button></div></form></details>"#,formulario(&format!("{accion}/revertir"),true)?,fecha("fecha",hoy),campo("concepto","Motivo","text","","required maxlength=160")).unwrap();
        }
        write!(
            html,
            "<tr><td>{id}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{reversa}</td></tr>",
            e(texto(&a[1])),
            e(texto(&a[2])),
            e(texto(&a[3])),
            dinero(entero(&a[4]))
        )
        .unwrap();
    }
    html.push_str(FIN_TABLA);
    html.push_str(FIN_SECCION);
    html.push_str("</div></div>");
    Ok(html)
}

pub(super) fn informe(g: &Grupo, id: u64, d: &Value) -> String {
    let ruta = format!("{RUTA}/{}/cierres/{id}", g.id);
    let acciones = format!(
        r#"<a href="{RUTA}/{}" class="btn btn-outline-secondary"><i class="bi bi-arrow-left"></i> Grupo</a> <a href="{ruta}/exportar" class="btn btn-outline-primary"><i class="bi bi-filetype-csv"></i> Detalle CSV</a>"#,
        g.id
    );
    let mut html = cabecera_listado(
        "Estados financieros consolidados",
        &format!(
            "{} · {} a {} · {}",
            g.nombre,
            texto(&d["desde"]),
            texto(&d["hasta"]),
            texto(&d["moneda"])
        ),
        "bi-file-earmark-bar-graph",
        &acciones,
    );
    html.push_str(r#"<div class="app-content"><div class="container-fluid">"#);
    let publicado = texto(&d["estado"]) == "publicado";
    write!(html,r#"<div class="card clientes-directorio mb-3"><div class="card-body d-flex flex-wrap gap-3 align-items-center justify-content-between"><div><span class="badge text-bg-{}">{}</span> <span class="text-body-secondary">{} partidas de la instantánea</span></div>"#,if publicado{"success"}else{"warning"},if publicado{"Publicado"}else{"Borrador"},entero(&d["registros"])).unwrap();
    if !publicado {
        write!(html,r#"<form method="post" action="{ruta}/publicar"><button class="btn btn-primary"><i class="bi bi-check2-circle"></i> Publicar estados</button></form>"#).unwrap();
    }
    html.push_str("</div></div>");
    html.push_str(r#"<div class="row g-3 mb-3">"#);
    let s = &d["situacion"];
    let r = &d["resultados"];
    let f = &d["flujo"];
    let p = &d["patrimonio"];
    for (titulo, valor, icono) in [
        ("Activos", &s["activos"], "bi-wallet2"),
        ("Pasivos", &s["pasivos"], "bi-receipt"),
        ("Patrimonio", &s["patrimonio"], "bi-bank"),
        ("Resultado del período", &r["resultado"], "bi-graph-up"),
    ] {
        write!(html,r#"<div class="col-xl-3 col-sm-6"><div class="card h-100 clientes-directorio"><div class="card-body"><div class="text-body-secondary"><i class="bi {icono} me-2"></i>{titulo}</div><div class="fs-3 fw-semibold">{}</div></div></div></div>"#,importe(valor)).unwrap();
    }
    html.push_str("</div>");
    for (titulo, icono, valores) in [
        (
            "Estado de situación financiera",
            "bi-bank",
            vec![
                ("Activos", &s["activos"]),
                ("Pasivos", &s["pasivos"]),
                ("Patrimonio registrado", &s["patrimonio_registrado"]),
                ("Resultado acumulado", &s["resultado_acumulado"]),
                (
                    "Patrimonio de la controladora",
                    &s["patrimonio_controladora"],
                ),
                (
                    "Participación no controladora",
                    &s["participacion_no_controladora"],
                ),
                ("Total pasivo y patrimonio", &s["pasivo_patrimonio"]),
                ("Diferencia de comprobación", &s["diferencia"]),
            ],
        ),
        (
            "Estado de resultados",
            "bi-graph-up",
            vec![
                ("Ingresos", &r["ingresos"]),
                ("Costos y gastos", &r["gastos"]),
                ("Resultado del período", &r["resultado"]),
                ("Resultado de la controladora", &r["resultado_controladora"]),
                (
                    "Resultado no controlador",
                    &r["participacion_no_controladora"],
                ),
            ],
        ),
        (
            "Estado de cambios en el patrimonio",
            "bi-diagram-3",
            vec![
                ("Saldo inicial", &p["apertura"]),
                ("Resultado del período", &p["resultado"]),
                (
                    "Otros movimientos y variaciones de conversión",
                    &p["otros_movimientos"],
                ),
                (
                    "Diferencia de conversión acumulada",
                    &p["conversion_acumulada"],
                ),
                ("Saldo final", &p["cierre"]),
                ("Participación no controladora inicial", &p["nci_apertura"]),
                ("Resultado no controlador", &p["nci_resultado"]),
                ("Otros movimientos no controladores", &p["nci_otros"]),
                ("Participación no controladora final", &p["nci_cierre"]),
            ],
        ),
        (
            "Estado de flujo de efectivo",
            "bi-cash-stack",
            vec![
                ("Efectivo inicial", &f["apertura"]),
                ("Flujo neto", &f["movimiento"]),
                ("Efecto de tipos de cambio", &f["conversion"]),
                ("Efectivo final", &f["cierre"]),
            ],
        ),
    ] {
        titulo_seccion(&mut html, titulo, icono);
        tabla(&mut html, &["Concepto", "Importe"]);
        for (concepto, v) in valores {
            write!(
                html,
                r#"<tr><td>{concepto}</td><td class="text-end fw-semibold">{}</td></tr>"#,
                importe(v)
            )
            .unwrap();
        }
        html.push_str(FIN_TABLA);
        if titulo == "Estado de flujo de efectivo" {
            tabla(&mut html, &["Actividad", "Entradas", "Salidas", "Neto"]);
            for a in f["actividades"].as_array().into_iter().flatten() {
                let actividad = FLUJOS
                    .iter()
                    .find(|(k, _)| *k == texto(&a["tipo"]))
                    .map_or("Sin clasificar", |(_, v)| v);
                write!(html,r#"<tr><td>{actividad}</td><td class="text-end">{}</td><td class="text-end">{}</td><td class="text-end">{}</td></tr>"#,importe(&a["entradas"]),importe(&a["salidas"]),importe(&a["neto"])).unwrap();
            }
            html.push_str(FIN_TABLA);
        }
        html.push_str(FIN_SECCION);
    }
    titulo_seccion(
        &mut html,
        "Balance de comprobación consolidado",
        "bi-journal-check",
    );
    tabla(
        &mut html,
        &[
            "Código",
            "Cuenta",
            "Apertura",
            "Debe",
            "Haber",
            "Eliminaciones (saldo)",
            "Variación de conversión",
            "Cierre",
        ],
    );
    for a in d["cuentas"].as_array().into_iter().flatten() {
        write!(
            html,
            "<tr><td>{}</td><td>{}</td>",
            e(texto(&a["codigo"])),
            e(texto(&a["nombre"]))
        )
        .unwrap();
        for campo in [
            "apertura",
            "debe",
            "haber",
            "eliminacion",
            "variacion_conversion",
            "cierre",
        ] {
            write!(html, r#"<td class="text-end">{}</td>"#, importe(&a[campo])).unwrap();
        }
        html.push_str("</tr>");
    }
    html.push_str(FIN_TABLA);
    html.push_str(FIN_SECCION);
    titulo_seccion(&mut html, "Participaciones por entidad", "bi-buildings");
    tabla(
        &mut html,
        &[
            "Entidad",
            "Participación",
            "Resultado",
            "Patrimonio atribuido",
            "Participación no controladora",
        ],
    );
    for a in d["entidades"].as_array().into_iter().flatten() {
        write!(
            html,
            "<tr><td>{}</td><td>{} %</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            e(texto(&a["nombre"])),
            dinero(entero(&a["participacion"])),
            importe(&a["resultado"]),
            importe(&a["patrimonio_cierre"]),
            importe(&a["nci_cierre"])
        )
        .unwrap();
    }
    html.push_str(FIN_TABLA);
    html.push_str(FIN_SECCION);
    html.push_str("</div></div>");
    html
}
