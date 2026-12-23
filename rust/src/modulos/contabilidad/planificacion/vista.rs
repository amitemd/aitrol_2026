use std::fmt::Write;

use crate::{
    modulos::{
        configuracion::{administracion::Error, importaciones::identificador},
        panel::presentacion::cabecera_listado,
    },
    vista_acceso::escapar as e,
};

use super::super::balance::{celda_csv, decimal};
use super::{
    RUTA,
    datos::{Comparacion, Filtros, Importes, Informe, Linea, Opcion, Plan},
};

const MESES: [&str; 12] = [
    "Ene", "Feb", "Mar", "Abr", "May", "Jun", "Jul", "Ago", "Sep", "Oct", "Nov", "Dic",
];

fn opciones(html: &mut String, filas: &[Opcion], seleccion: Option<u64>, vacio: &str) {
    write!(html, "<option value=\"\">{}</option>", e(vacio)).unwrap();
    for (id, nombre) in filas {
        write!(
            html,
            "<option value=\"{id}\"{}>{}</option>",
            if Some(*id) == seleccion {
                " selected"
            } else {
                ""
            },
            e(nombre)
        )
        .unwrap();
    }
}

fn centro_nombre(centros: &[Opcion], id: Option<u64>) -> &str {
    id.and_then(|id| {
        centros
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, n)| n.as_str())
    })
    .unwrap_or("Toda la empresa")
}

fn importe(valor: Option<i128>) -> String {
    valor.map(decimal).unwrap_or_else(|| "—".into())
}
fn signo(valor: i128) -> &'static str {
    if valor < 0 {
        "text-danger"
    } else if valor > 0 {
        "text-success"
    } else {
        "text-body-secondary"
    }
}

fn tarjeta(
    html: &mut String,
    titulo: &str,
    valor: i128,
    anterior: i128,
    presupuesto: Option<i128>,
    delta_favorable: i128,
) {
    write!(html,r#"<div class="col-6 col-xl-3"><section class="card h-100 mb-0"><div class="card-body"><div class="small text-body-secondary">{titulo}</div><div class="fs-4 fw-semibold">$ {}</div><div class="small text-body-secondary mt-2">Año anterior $ {}</div>"#,decimal(valor),decimal(anterior)).unwrap();
    if let Some(presupuesto) = presupuesto {
        write!(html,r#"<div class="small">Presupuesto $ {}</div><div class="small fw-semibold {}">Desviación favorable $ {}</div>"#,decimal(presupuesto),signo(delta_favorable),decimal(delta_favorable)).unwrap();
    }
    html.push_str("</div></section></div>");
}

fn tabla_iniciar(html: &mut String, titulos: &[&str]) {
    html.push_str(r#"<div class="table-responsive"><table class="table table-hover align-middle mb-0"><thead class="table-light"><tr>"#);
    for titulo in titulos {
        write!(html, "<th scope=\"col\">{}</th>", e(titulo)).unwrap();
    }
    html.push_str("</tr></thead><tbody>");
}

fn tabla_fin(html: &mut String) {
    html.push_str("</tbody></table></div>");
}

fn barra(html: &mut String, valor: i128, maximo: u128, clase: &str) {
    write!(html,r#"<div class="d-flex flex-column gap-1"><div class="progress" style="height:8px" aria-hidden="true"><div class="progress-bar {clase}" style="width:{:.2}%"></div></div><span class="small text-nowrap {}">$ {}</span></div>"#,valor.unsigned_abs() as f64*100.0/maximo as f64,if valor<0 {"text-danger"}else{""},decimal(valor)).unwrap();
}

pub(super) fn indice(
    f: &Filtros,
    informe: &Informe,
    planes: &[Plan],
    centros: &[Opcion],
    crear: bool,
) -> Result<String, Error> {
    let hay_plan = f.plan.is_some();
    let query = e(&f.consulta());
    let mut html = cabecera_listado(
        "Planificación financiera",
        "Contabilidad · Inteligencia empresarial · USD",
        "bi-graph-up-arrow",
        &format!(
            r#"<a class="btn btn-outline-primary" href="{RUTA}/exportar?{query}"><i class="bi bi-file-earmark-spreadsheet me-1"></i>Exportar CSV</a>"#
        ),
    );
    html.push_str(r#"<main class="app-content"><div class="container-fluid"><section class="card mb-3"><div class="card-body">"#);
    write!(html,r#"<form method="get" action="{RUTA}" class="row g-2 align-items-end"><label class="col-6 col-md-2">Ejercicio<input class="form-control" name="anio" type="number" min="1901" max="9998" value="{}" required></label><label class="col-6 col-md-2">Hasta el mes<select class="form-select" name="mes_hasta">"#,f.anio).unwrap();
    for (i, mes) in MESES.iter().enumerate() {
        write!(
            html,
            "<option value=\"{}\"{}>{mes}</option>",
            i + 1,
            if usize::from(f.mes) == i + 1 {
                " selected"
            } else {
                ""
            }
        )
        .unwrap();
    }
    html.push_str(r#"</select></label><label class="col-md-5">Centro de costos<select class="form-select" name="id_centro_costo">"#);
    opciones(&mut html, centros, f.centro, "Toda la empresa");
    html.push_str(r#"</select></label><div class="col-md-auto"><button class="btn btn-outline-primary"><i class="bi bi-funnel me-1"></i>Consultar</button></div></form>"#);
    write!(html,r#"<form method="get" action="{RUTA}" class="row g-2 align-items-end mt-2 border-top pt-2"><input type="hidden" name="anio" value="{}"><input type="hidden" name="mes_hasta" value="{}"><input type="hidden" name="id_centro_costo" value="{}"><label class="col-md-7">Escenario presupuestario<select class="form-select" name="id_presupuesto">"#,f.anio,f.mes,f.centro.map(|id|id.to_string()).unwrap_or_default()).unwrap();
    let opciones_planes: Vec<_> = planes
        .iter()
        .filter(|p| p.centro == f.centro)
        .map(|p| {
            (
                p.id,
                format!(
                    "{} · {}",
                    p.nombre,
                    if p.estado == "aprobado" {
                        "Aprobado"
                    } else {
                        "Borrador"
                    }
                ),
            )
        })
        .collect();
    opciones(
        &mut html,
        &opciones_planes,
        f.plan.as_ref().map(|p| p.id),
        "Sin escenario · Comparar con el año anterior",
    );
    html.push_str(r#"</select></label><div class="col-md-auto"><button class="btn btn-primary">Comparar</button></div></form></div></section>"#);
    if let Some(plan) = &f.plan {
        write!(html,r#"<div class="alert {}"><i class="bi bi-journal-check me-1"></i>{} · <a href="{RUTA}/presupuestos/{}">Ver presupuesto</a>{}</div>"#,if plan.estado=="aprobado"{"alert-light"}else{"alert-warning"},e(&plan.nombre),plan.id,if plan.estado=="aprobado"{""}else{" · Simulación en borrador, pendiente de aprobación."}).unwrap();
    }
    let t = informe.total;
    let plan = |valor| hay_plan.then_some(valor);
    html.push_str(r#"<div class="row g-3 mb-3">"#);
    tarjeta(
        &mut html,
        "Ingresos",
        t.real.ingresos,
        t.anterior.ingresos,
        plan(t.presupuesto.ingresos),
        t.real.ingresos - t.presupuesto.ingresos,
    );
    tarjeta(
        &mut html,
        "Costos y gastos",
        t.real.gastos,
        t.anterior.gastos,
        plan(t.presupuesto.gastos),
        t.presupuesto.gastos - t.real.gastos,
    );
    tarjeta(
        &mut html,
        "Resultado del período",
        t.real.resultado(),
        t.anterior.resultado(),
        plan(t.presupuesto.resultado()),
        t.real.resultado() - t.presupuesto.resultado(),
    );
    let margen = |i: super::datos::Importes| {
        if i.ingresos > 0 {
            format!("{:.1} %", i.resultado() as f64 * 100.0 / i.ingresos as f64)
        } else {
            "—".into()
        }
    };
    write!(html,r#"<div class="col-6 col-xl-3"><section class="card h-100 mb-0"><div class="card-body"><div class="small text-body-secondary">Margen neto</div><div class="fs-4 fw-semibold">{}</div><div class="small text-body-secondary mt-2">Año anterior {}</div>{}</div></section></div></div>"#,margen(t.real),margen(t.anterior),if hay_plan {format!("<div class=\"small\">Presupuesto {}</div>",margen(t.presupuesto))}else{String::new()}).unwrap();
    html.push_str(r#"<section class="card mb-3"><div class="card-header fw-semibold"><i class="bi bi-bar-chart-line me-2"></i>Evolución mensual del resultado</div>"#);
    let meses = &informe.meses[..usize::from(f.mes)];
    let maximo = meses
        .iter()
        .flat_map(|m| {
            [
                m.real.resultado(),
                m.anterior.resultado(),
                if hay_plan {
                    m.presupuesto.resultado()
                } else {
                    0
                },
            ]
        })
        .map(i128::unsigned_abs)
        .max()
        .unwrap_or(0)
        .max(1);
    let mut titulos = vec!["Mes", "Año anterior", "Contabilizado"];
    if hay_plan {
        titulos.extend(["Presupuesto", "Desviación favorable"]);
    }
    tabla_iniciar(&mut html, &titulos);
    for (i, m) in meses.iter().enumerate() {
        write!(html, "<tr><th scope=\"row\">{}</th><td>", MESES[i]).unwrap();
        barra(&mut html, m.anterior.resultado(), maximo, "bg-secondary");
        html.push_str("</td><td>");
        barra(&mut html, m.real.resultado(), maximo, "bg-primary");
        html.push_str("</td>");
        if hay_plan {
            html.push_str("<td>");
            barra(&mut html, m.presupuesto.resultado(), maximo, "bg-info");
            html.push_str("</td>");
            let d = m.real.resultado() - m.presupuesto.resultado();
            write!(
                html,
                "<td class=\"text-end {}\">$ {}</td>",
                signo(d),
                decimal(d)
            )
            .unwrap();
        }
        html.push_str("</tr>");
    }
    tabla_fin(&mut html);
    html.push_str(r#"<div class="card-footer text-body-secondary small">Los resultados se calculan con los ingresos y gastos del diario, incluidas las reversiones según su fecha contable.</div></section>"#);
    html.push_str(r#"<section class="card mb-3"><div class="card-header d-flex flex-wrap justify-content-between align-items-center gap-2"><span class="fw-semibold"><i class="bi bi-list-check me-2"></i>Desviaciones por cuenta contable</span>"#);
    if let Some(centro) = f.centro {
        write!(html,r#"<a class="btn btn-sm btn-outline-primary" href="/contabilidad/reportes/movimientos-centros-costos?desde={}-01-01&amp;hasta={}&amp;id_centro_costo={centro}">Movimientos del centro</a>"#,f.anio,f.hasta()).unwrap();
    } else {
        write!(html,r#"<a class="btn btn-sm btn-outline-primary" href="/contabilidad/reportes/estado-resultados?desde={}-01-01&amp;hasta={}">Estado de resultados</a>"#,f.anio,f.hasta()).unwrap();
    }
    html.push_str("</div>");
    let mut titulos = vec![
        "Código",
        "Cuenta",
        "Naturaleza",
        "Año anterior",
        "Contabilizado",
    ];
    if hay_plan {
        titulos.extend([
            "Presupuesto al mes",
            "Desviación favorable",
            "Presupuesto anual",
        ]);
    }
    tabla_iniciar(&mut html, &titulos);
    for c in &informe.cuentas {
        let nombre = if f.centro.is_none() {
            format!(
                r#"<a href="/contabilidad/reportes/mayorizacion?desde={}-01-01&amp;hasta={}&amp;id_cuenta={}">{}</a>"#,
                f.anio,
                f.hasta(),
                c.id,
                e(&c.nombre)
            )
        } else {
            e(&c.nombre)
        };
        write!(html,"<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td><td class=\"text-end\">{}</td><td class=\"text-end\">{}</td>",e(&c.codigo),nombre,if c.clase=="ingreso"{"Ingreso"}else{"Gasto"},decimal(c.anterior),decimal(c.real)).unwrap();
        if hay_plan {
            write!(html,"<td class=\"text-end\">{}</td><td class=\"text-end {}\">{}</td><td class=\"text-end\">{}</td>",importe(c.presupuesto),signo(c.desviacion()),decimal(c.desviacion()),importe(c.anual)).unwrap();
        }
        html.push_str("</tr>");
    }
    if informe.cuentas.is_empty() {
        write!(html,"<tr><td colspan=\"{}\" class=\"text-center py-5 text-body-secondary\">No hay movimientos ni cuentas presupuestadas en este período.</td></tr>",titulos.len()).unwrap();
    }
    tabla_fin(&mut html);
    if hay_plan {
        write!(html,r#"<div class="card-footer small text-body-secondary">Presupuesto anual de ingresos USD {} · gastos USD {} · resultado USD {}. Las cuentas sin partida presupuestaria se identifican con —; su importe real participa en la desviación.</div>"#,decimal(informe.anual.ingresos),decimal(informe.anual.gastos),decimal(informe.anual.resultado())).unwrap();
    }
    html.push_str("</section>");
    html.push_str(r#"<section class="card mb-3"><div class="card-header fw-semibold"><i class="bi bi-journal-text me-2"></i>Presupuestos y escenarios del ejercicio</div>"#);
    if crear {
        let clave = identificador().ok_or(Error::Base)?;
        write!(html,r#"<form method="post" action="{RUTA}/presupuestos" class="card-body row g-2 align-items-end border-bottom"><input type="hidden" name="clave_operacion" value="{}"><input type="hidden" name="anio" value="{}"><label class="col-md-5">Nombre del presupuesto<input class="form-control" name="nombre" maxlength="160" placeholder="Presupuesto anual / Pronóstico actualizado" required></label><label class="col-md-5">Centro de costos<select class="form-select" name="id_centro_costo">"#,e(&clave),f.anio).unwrap();
        opciones(&mut html, centros, f.centro, "Toda la empresa");
        html.push_str(r#"</select></label><div class="col-md-auto"><button class="btn btn-primary"><i class="bi bi-plus-lg me-1"></i>Crear</button></div></form>"#);
    }
    tabla_iniciar(
        &mut html,
        &[
            "Presupuesto",
            "Centro de costos",
            "Estado",
            "Creado por",
            "Acciones",
        ],
    );
    for p in planes {
        write!(html,r#"<tr><td><a href="{RUTA}/presupuestos/{}">{}</a></td><td>{}</td><td><span class="badge {}">{}</span></td><td>{}</td><td><a class="btn btn-sm btn-outline-primary" href="{RUTA}/presupuestos/{}"><i class="bi bi-eye"></i> Abrir</a></td></tr>"#,p.id,e(&p.nombre),e(centro_nombre(centros,p.centro)),if p.estado=="aprobado"{"text-bg-success"}else{"text-bg-secondary"},if p.estado=="aprobado"{"Aprobado"}else{"Borrador"},e(&p.creador),p.id).unwrap();
    }
    if planes.is_empty() {
        html.push_str(r#"<tr><td colspan="5" class="text-center text-body-secondary py-4">Todavía no hay presupuestos financieros para este ejercicio.</td></tr>"#);
    }
    tabla_fin(&mut html);
    html.push_str("</section></div></main>");
    Ok(html)
}

pub(super) fn detalle(
    p: &Plan,
    lineas: &[Linea],
    cuentas: &[Opcion],
    seleccion: Option<u64>,
    editar: bool,
    aprobar: bool,
    crear: bool,
) -> Result<String, Error> {
    let ruta = format!("{RUTA}/presupuestos/{}", p.id);
    let centro = p.centro.map(|v| v.to_string()).unwrap_or_default();
    let enlace = format!(
        "{RUTA}?anio={}&id_centro_costo={centro}&id_presupuesto={}",
        p.anio, p.id
    );
    let mut html = cabecera_listado(
        &p.nombre,
        &format!("Presupuesto financiero · {} · USD", p.anio),
        "bi-journal-check",
        &format!(
            r#"<a class="btn btn-outline-secondary" href="{RUTA}?anio={}"><i class="bi bi-arrow-left me-1"></i>Planificación</a><a class="btn btn-primary" href="{}"><i class="bi bi-bar-chart-line me-1"></i>Comparar ejecución</a>"#,
            p.anio,
            e(&enlace)
        ),
    );
    write!(html,r#"<main class="app-content"><div class="container-fluid"><section class="card mb-3"><div class="card-body d-flex flex-wrap align-items-center justify-content-between gap-3"><div><span class="badge {}">{}</span><div class="mt-2 small">Creado por {}{}</div>{}</div>"#,if p.estado=="aprobado"{"text-bg-success"}else{"text-bg-secondary"},if p.estado=="aprobado"{"Aprobado"}else{"Borrador"},e(&p.creador),p.aprobador.as_ref().map(|a|format!(" · Aprobado por {} · {}",e(a),e(p.aprobado.as_deref().unwrap_or_default()))).unwrap_or_default(),p.origen.map(|id|format!(r#"<a class="small" href="{RUTA}/presupuestos/{id}">Ver presupuesto anterior</a>"#)).unwrap_or_default()).unwrap();
    if p.estado == "borrador" && aprobar {
        write!(html,r#"<form action="{ruta}/aprobar" method="post"><input type="hidden" name="revision" value="{}"><button class="btn btn-success"{}><i class="bi bi-check2-circle me-1"></i>Aprobar presupuesto</button></form>"#,p.revision,if lineas.is_empty(){" disabled"}else{""}).unwrap();
    }
    html.push_str("</div></section>");
    if p.estado == "borrador" && editar {
        let previa = seleccion.and_then(|id| lineas.iter().find(|l| l.id == id));
        write!(html,r#"<section class="card mb-3"><div class="card-header fw-semibold">{}</div><form action="{ruta}/cuentas" method="post" class="card-body"><input type="hidden" name="revision" value="{}"><div class="row g-3"><label class="col-12">Cuenta auxiliar de ingresos o gastos"#,if previa.is_some(){"Modificar cuenta presupuestada"}else{"Agregar cuenta al presupuesto"},p.revision).unwrap();
        if let Some(l) = previa {
            write!(html,r#"<input type="hidden" name="id_cuenta" value="{}"><input class="form-control" value="{}" readonly>"#,l.id,e(&format!("{} · {}",l.codigo,l.nombre))).unwrap();
        } else {
            html.push_str(r#"<select class="form-select" name="id_cuenta" required>"#);
            let nuevas: Vec<_> = cuentas
                .iter()
                .filter(|(id, _)| !lineas.iter().any(|l| l.id == *id))
                .cloned()
                .collect();
            opciones(&mut html, &nuevas, None, "Seleccionar una cuenta");
            html.push_str("</select>");
        }
        html.push_str("</label>");
        for (i, mes) in MESES.iter().enumerate() {
            write!(html,r#"<label class="col-6 col-sm-4 col-lg-2">{mes}<input class="form-control text-end" type="number" name="mes_{}" min="0" max="1000000000000" step="0.01" value="{}"></label>"#,i+1,decimal(i128::from(previa.map_or(0,|l|l.meses[i])))).unwrap();
        }
        write!(html,r#"<div class="col-12 d-flex justify-content-end gap-2">{}<button class="btn btn-primary"><i class="bi bi-save me-1"></i>Guardar cuenta</button></div></div></form></section>"#,if previa.is_some(){format!(r#"<a class="btn btn-outline-secondary" href="{ruta}">Cancelar edición</a>"#)}else{String::new()}).unwrap();
    }
    html.push_str(r#"<section class="card mb-3"><div class="card-header fw-semibold">Detalle mensual del presupuesto (USD)</div>"#);
    let mut titulos = vec!["Código", "Cuenta"];
    titulos.extend(MESES);
    titulos.push("Total anual");
    if p.estado == "borrador" && editar {
        titulos.push("Acción");
    }
    tabla_iniciar(&mut html, &titulos);
    for l in lineas {
        write!(
            html,
            "<tr><th scope=\"row\">{}</th><td class=\"text-nowrap\">{}</td>",
            e(&l.codigo),
            e(&l.nombre)
        )
        .unwrap();
        for monto in l.meses {
            write!(
                html,
                "<td class=\"text-end\">{}</td>",
                decimal(i128::from(monto))
            )
            .unwrap();
        }
        write!(
            html,
            "<td class=\"text-end fw-semibold\">{}</td>",
            decimal(l.total())
        )
        .unwrap();
        if p.estado == "borrador" && editar {
            write!(html,r#"<td><div class="d-flex gap-1"><a href="{ruta}?id_cuenta={}" class="btn btn-sm btn-outline-primary" aria-label="Editar {}"><i class="bi bi-pencil"></i></a><form method="post" action="{ruta}/cuentas/{}/quitar"><input type="hidden" name="revision" value="{}"><button class="btn btn-sm btn-outline-danger" aria-label="Quitar {}" title="Quitar cuenta del borrador"><i class="bi bi-trash"></i></button></form></div></td>"#,l.id,e(&l.nombre),l.id,p.revision,e(&l.nombre)).unwrap();
        }
        html.push_str("</tr>");
    }
    if lineas.is_empty() {
        write!(html,"<tr><td colspan=\"{}\" class=\"text-center py-4 text-body-secondary\">Agrega la primera cuenta del presupuesto.</td></tr>",titulos.len()).unwrap();
    }
    for (clase, etiqueta) in [("ingreso", "Total ingresos"), ("gasto", "Total gastos")] {
        write!(
            html,
            "<tr class=\"table-light fw-semibold\"><th colspan=\"2\">{etiqueta}</th>"
        )
        .unwrap();
        let mut total = 0_i128;
        for i in 0..12 {
            let mes: i128 = lineas
                .iter()
                .filter(|l| l.clase == clase)
                .map(|l| i128::from(l.meses[i]))
                .sum();
            total += mes;
            write!(html, "<td class=\"text-end\">{}</td>", decimal(mes)).unwrap();
        }
        write!(
            html,
            "<td class=\"text-end\">{}</td>{}</tr>",
            decimal(total),
            if p.estado == "borrador" && editar {
                "<td></td>"
            } else {
                ""
            }
        )
        .unwrap();
    }
    tabla_fin(&mut html);
    html.push_str("</section>");
    if p.estado == "aprobado" && crear {
        let clave = identificador().ok_or(Error::Base)?;
        write!(html,r#"<section class="card mb-3"><div class="card-header fw-semibold">Crear una revisión del presupuesto</div><form action="{RUTA}/presupuestos" method="post" class="card-body row g-2 align-items-end"><input type="hidden" name="clave_operacion" value="{}"><input type="hidden" name="anio" value="{}"><input type="hidden" name="id_centro_costo" value="{centro}"><input type="hidden" name="id_revision_de" value="{}"><label class="col-md-8">Nombre de la nueva revisión<input class="form-control" name="nombre" required maxlength="160" placeholder="Pronóstico revisado"></label><div class="col-auto"><button class="btn btn-primary"><i class="bi bi-copy me-1"></i>Crear revisión</button></div></form></section>"#,e(&clave),p.anio,p.id).unwrap();
    }
    html.push_str("</div></main>");
    Ok(html)
}

fn cifra_csv(
    c: Comparacion,
    documentado: bool,
    valor: impl Fn(super::datos::Importes) -> i128,
) -> String {
    let real = valor(c.real);
    let anterior = valor(c.anterior);
    let presupuesto = valor(c.presupuesto);
    format!(
        "{};{};{};{}",
        decimal(real),
        decimal(anterior),
        if documentado {
            decimal(presupuesto)
        } else {
            String::new()
        },
        if documentado {
            decimal(real - presupuesto)
        } else {
            String::new()
        }
    )
}

pub(super) fn csv(f: &Filtros, i: &Informe) -> String {
    let mut csv = String::from(
        "\u{feff}Sección;Ejercicio;Mes;Código;Concepto;Naturaleza;Real;Año anterior;Presupuesto;Diferencia real menos presupuesto;Presupuesto anual\n",
    );
    for (mes, m) in i.meses.iter().take(usize::from(f.mes)).enumerate() {
        let indicadores: [(&str, fn(Importes) -> i128); 3] = [
            ("Ingresos", |x| x.ingresos),
            ("Gastos", |x| x.gastos),
            ("Resultado", |x| x.resultado()),
        ];
        for (etiqueta, valor) in indicadores {
            writeln!(
                csv,
                "Mensual;{};{};;{etiqueta};;{};",
                f.anio,
                mes + 1,
                cifra_csv(*m, f.plan.is_some(), valor)
            )
            .unwrap();
        }
    }
    for c in &i.cuentas {
        let pres = c.presupuesto.map(decimal).unwrap_or_default();
        let delta = if f.plan.is_some() {
            decimal(c.real - c.presupuesto.unwrap_or(0))
        } else {
            String::new()
        };
        writeln!(
            csv,
            "Cuenta;{};;{};{};{};{};{};{};{};{}",
            f.anio,
            celda_csv(&c.codigo),
            celda_csv(&c.nombre),
            c.clase,
            decimal(c.real),
            decimal(c.anterior),
            pres,
            delta,
            c.anual.map(decimal).unwrap_or_default()
        )
        .unwrap();
    }
    csv
}
