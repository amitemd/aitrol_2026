use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write,
};

use axum::response::Html;

use crate::{
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{
    hospital::{UNIDADES, etiqueta, opciones},
    listado::{self, CAMAS_ESTADOS, Filtros},
    vista::{documento, entrada_listado, icono},
};

pub(super) const RUTA: &str = "/hospital/recepcion";
pub(super) const TIPOS: &[(&str, &str)] = &[("habitacion", "Habitación"), ("sala", "Sala")];
pub(super) const ESTADOS_OPERATIVOS: &[(&str, &str)] = &[
    ("bloqueada", "Bloqueada"),
    ("limpieza", "En limpieza"),
    ("disponible", "Disponible"),
];

pub(super) struct Permisos {
    pub crear: bool,
    pub actualizar: bool,
}

struct Piso {
    id: u64,
    nombre: String,
    orden: u64,
}

struct Espacio {
    id: Option<u64>,
    piso: Option<u64>,
    unidad: String,
    nombre: String,
    tipo: String,
    camas: Vec<Cama>,
}

struct Cama {
    id: u64,
    codigo: String,
    estado: String,
}

pub(super) struct Mapa {
    pisos: Vec<Piso>,
    espacios: Vec<Espacio>,
}

impl Mapa {
    pub fn cargar(db: &mut Conexion, empresa: u64) -> mysql::Result<Self> {
        let pisos: Vec<(u64, String, u64)> = db.exec(
            "SELECT id,nombre,orden FROM hosp_pisos WHERE id_empresa=? ORDER BY orden,nombre,id",
            (empresa,),
        )?;
        let pisos = pisos
            .into_iter()
            .map(|(id, nombre, orden)| Piso { id, nombre, orden })
            .collect();
        type Fila = (
            Option<u64>,
            Option<u64>,
            String,
            String,
            String,
            Option<u64>,
            Option<String>,
            Option<String>,
        );
        let filas: Vec<Fila> = db.exec(
            "WITH camas AS (
                 SELECT c.id,c.id_empresa,c.unidad,c.habitacion,c.codigo,
                        CASE WHEN EXISTS (SELECT 1 FROM hosp_estancias e WHERE e.id_empresa=c.id_empresa
                            AND e.id_cama=c.id AND e.egreso_at IS NULL) THEN 'ocupada' ELSE c.estado END AS estado
                 FROM hosp_camas c WHERE c.id_empresa=?
             )
             SELECT h.id,h.id_piso,h.unidad,h.nombre,h.tipo,c.id,c.codigo,c.estado
             FROM hosp_habitaciones h
             LEFT JOIN camas c ON c.id_empresa=h.id_empresa AND c.unidad=h.unidad AND c.habitacion=h.nombre
             WHERE h.id_empresa=?
             UNION ALL
             SELECT NULL,NULL,c.unidad,c.habitacion,'habitacion',c.id,c.codigo,c.estado
             FROM camas c WHERE NOT EXISTS
                (SELECT 1 FROM hosp_habitaciones h WHERE h.id_empresa=c.id_empresa
                 AND h.unidad=c.unidad AND h.nombre=c.habitacion)
             ORDER BY 3,4,7,6",
            (empresa, empresa),
        )?;
        let mut espacios = BTreeMap::new();
        for (id, piso, unidad, nombre, tipo, cama, codigo, estado) in filas {
            let espacio = espacios
                .entry((piso, unidad.clone(), nombre.clone()))
                .or_insert_with(|| Espacio {
                    id,
                    piso,
                    unidad,
                    nombre,
                    tipo,
                    camas: Vec::new(),
                });
            if let (Some(id), Some(codigo), Some(estado)) = (cama, codigo, estado) {
                espacio.camas.push(Cama { id, codigo, estado });
            }
        }
        Ok(Self {
            pisos,
            espacios: espacios.into_values().collect(),
        })
    }

    pub fn validar_piso<'a>(&self, filtros: &'a HashMap<String, String>) -> Option<&'a str> {
        let valor = filtros.get("piso").map_or("", String::as_str);
        if matches!(valor, "" | "sin-piso")
            || valor
                .parse::<u64>()
                .ok()
                .is_some_and(|id| self.pisos.iter().any(|piso| piso.id == id))
        {
            Some(valor)
        } else {
            None
        }
    }
}

fn opciones_pisos(html: &mut String, pisos: &[Piso], seleccionado: Option<u64>) {
    for piso in pisos {
        let marcado = if seleccionado == Some(piso.id) {
            " selected"
        } else {
            ""
        };
        write!(
            html,
            r#"<option value="{}"{marcado}>{}</option>"#,
            piso.id,
            e(&piso.nombre)
        )
        .unwrap();
    }
}

pub(super) fn vista(
    usuario: &str,
    ambulatorio: bool,
    mapa: &Mapa,
    filtro: &Filtros<'_>,
    (piso, unidad, estado): (&str, &str, &str),
    permisos: Permisos,
) -> Html<String> {
    let mut html = entrada_listado(
        usuario,
        ambulatorio,
        "recepcion",
        "Recepción y gestión de camas",
    );
    let mut conteos = HashMap::new();
    for cama in mapa.espacios.iter().flat_map(|espacio| &espacio.camas) {
        *conteos.entry(cama.estado.as_str()).or_insert(0u64) += 1;
    }
    let disponibles = format!(
        "{} disponibles",
        conteos.get("disponible").copied().unwrap_or(0)
    );
    let ocupadas = format!("{} ocupadas", conteos.get("ocupada").copied().unwrap_or(0));
    let limpieza = format!(
        "{} en limpieza",
        conteos.get("limpieza").copied().unwrap_or(0)
    );
    let bloqueadas = format!(
        "{} bloqueadas",
        conteos.get("bloqueada").copied().unwrap_or(0)
    );
    let mut accesos = vec![
        (
            "/hospital/recepcion?estado=disponible",
            "Camas disponibles",
            disponibles.as_str(),
            "bed",
        ),
        (
            "/hospital/recepcion?estado=ocupada",
            "Camas ocupadas",
            ocupadas.as_str(),
            "users",
        ),
        (
            "/hospital/recepcion?estado=limpieza",
            "En limpieza",
            limpieza.as_str(),
            "clock",
        ),
        (
            "/hospital/recepcion?estado=bloqueada",
            "Camas bloqueadas",
            bloqueadas.as_str(),
            "x-circle",
        ),
    ];
    if permisos.crear {
        accesos.push(("#nuevo-piso", "Nuevo piso", "Registrar un piso", "plus"));
        accesos.push((
            "#nueva-habitacion",
            "Nueva sala o habitación",
            "Agregar un espacio al mapa",
            "grid",
        ));
    }
    listado::accesos(
        &mut html,
        (
            "Ocupación hospitalaria",
            "Disponibilidad de camas por piso y unidad",
            "bed",
        ),
        &accesos,
    );
    if permisos.crear {
        formularios(&mut html, &mapa.pisos);
    }

    let piso_ids: Vec<_> = mapa.pisos.iter().map(|piso| piso.id.to_string()).collect();
    let pisos: Vec<_> = [("", "Todos"), ("sin-piso", "Sin piso asignado")]
        .into_iter()
        .chain(
            piso_ids
                .iter()
                .zip(&mapa.pisos)
                .map(|(id, piso)| (id.as_str(), piso.nombre.as_str())),
        )
        .collect();
    let unidades: Vec<_> = [("", "Todas")]
        .into_iter()
        .chain(UNIDADES.iter().copied())
        .collect();
    let estados: Vec<_> = [("", "Todos")]
        .into_iter()
        .chain(CAMAS_ESTADOS.iter().copied())
        .collect();
    listado::filtros(
        &mut html,
        RUTA,
        filtro,
        "Cama, habitación o piso",
        false,
        &[
            ("piso", "Piso", &pisos, piso),
            ("unidad", "Unidad", &unidades, unidad),
            ("estado", "Estado", &estados, estado),
        ],
        None,
    );
    listado::resultados(&mut html, "Mapa de camas", "");

    let consulta = filtro
        .q
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let filtro_activo = !consulta.is_empty() || !unidad.is_empty() || !estado.is_empty();
    let mut pisos_visibles = 0;
    for nivel in mapa.pisos.iter().map(Some).chain(std::iter::once(None)) {
        let id_piso = nivel.map(|nivel| nivel.id);
        let nombre = nivel.map_or("Sin piso asignado", |nivel| nivel.nombre.as_str());
        if !piso.is_empty()
            && !match id_piso {
                Some(id) => piso.parse::<u64>() == Ok(id),
                None => piso == "sin-piso",
            }
        {
            continue;
        }
        let mut habitaciones = String::new();
        let mut visibles = 0;
        for espacio in mapa.espacios.iter().filter(|espacio| {
            espacio.piso == id_piso && (unidad.is_empty() || espacio.unidad == unidad)
        }) {
            let ubicacion = format!("{} {nombre}", espacio.nombre).to_lowercase();
            let coincide = ubicacion.contains(&consulta);
            let camas: Vec<_> = espacio
                .camas
                .iter()
                .filter(|cama| {
                    (estado.is_empty() || estado == cama.estado)
                        && (coincide
                            || format!("{} {ubicacion}", cama.codigo.to_lowercase())
                                .contains(&consulta))
                })
                .collect();
            if camas.is_empty() && (!coincide || !estado.is_empty() || !espacio.camas.is_empty()) {
                continue;
            }
            visibles += camas.len();
            tarjeta_espacio(&mut habitaciones, espacio, &mapa.pisos, &camas, &permisos);
        }
        if habitaciones.is_empty() && (nivel.is_none() || filtro_activo) {
            continue;
        }
        pisos_visibles += 1;
        let destino = id_piso.map_or_else(|| "sin-piso".into(), |id| format!("piso-{id}"));
        write!(
            html,
            r#"<section class="hosp-bed-floor" id="{destino}">
            <header class="hosp-bed-floor-head"><div><h3>{} {}</h3><small>{visibles} {}</small></div>"#,
            icono("hospital"),
            e(nombre),
            if visibles == 1 { "cama" } else { "camas" }
        )
        .unwrap();
        if let Some(nivel) = nivel.filter(|_| permisos.actualizar) {
            write!(html, r#"<details class="hosp-bed-action"><summary>Editar piso</summary>
                <form class="amb-form" method="post" action="/hospital/configuracion/pisos/{}">
                    <label>Nombre del piso<input name="nombre_piso" maxlength="40" value="{}" required></label>
                    <label>Orden en el mapa<input type="number" name="orden" min="0" max="9999" value="{}" required></label>
                    <button class="amb-button amb-button--primary">Guardar piso</button>
                </form></details>"#, nivel.id, e(&nivel.nombre), nivel.orden).unwrap();
        }
        html.push_str("</header>");
        if habitaciones.is_empty() {
            html.push_str(
                r#"<p class="hosp-bed-empty">Este piso aún no tiene salas ni habitaciones.</p>"#,
            );
        } else {
            write!(html, r#"<div class="hosp-bed-rooms">{habitaciones}</div>"#).unwrap();
        }
        html.push_str("</section>");
    }
    if pisos_visibles == 0 {
        listado::vacio(&mut html, "Sin camas para estos filtros", "bed");
    }
    html.push_str("</section></section></main>");
    documento("Gestión de camas", html)
}

fn formularios(html: &mut String, pisos: &[Piso]) {
    write!(html, r#"<div class="hosp-bed-create">
        <details class="amb-panel" id="nuevo-piso"{}><summary>{} Nuevo piso</summary>
            <form class="amb-form" method="post" action="/hospital/configuracion/pisos">
                <label>Nombre del piso<input name="nombre_piso" maxlength="40" required></label>
                <label>Orden en el mapa<input type="number" name="orden" min="0" max="9999" value="0" required></label>
                <button class="amb-button amb-button--primary">Registrar piso</button>
            </form>
        </details>
        <details class="amb-panel" id="nueva-habitacion"><summary>{} Nueva sala o habitación</summary>"#,
        if pisos.is_empty() { " open" } else { "" }, icono("plus"), icono("plus")).unwrap();
    if pisos.is_empty() {
        html.push_str(r#"<p class="hosp-bed-empty">Registra un piso para agregar sus salas o habitaciones.</p>"#);
    } else {
        html.push_str(
            r#"<form class="amb-form" method="post" action="/hospital/configuracion/habitaciones">
            <label>Piso<select name="id_piso" required><option value="">Selecciona</option>"#,
        );
        opciones_pisos(html, pisos, None);
        html.push_str(
            r#"</select></label><label>Unidad<select name="unidad_habitacion" required>"#,
        );
        opciones(html, UNIDADES);
        html.push_str(r#"</select></label><label>Tipo<select name="tipo_habitacion" required>"#);
        opciones(html, TIPOS);
        html.push_str(r#"</select></label><label>Nombre<input name="nombre_habitacion" maxlength="40" required></label>
            <button class="amb-button amb-button--primary">Registrar sala o habitación</button></form>"#);
    }
    html.push_str("</details></div>");
}

fn tarjeta_espacio(
    html: &mut String,
    espacio: &Espacio,
    pisos: &[Piso],
    camas: &[&Cama],
    permisos: &Permisos,
) {
    write!(
        html,
        r#"<article class="hosp-bed-room"><header><span class="hosp-bed-room-icon">{}</span>
        <div><small>{} · {}</small><h4>{}</h4></div></header>"#,
        icono("grid"),
        e(etiqueta(TIPOS, &espacio.tipo)),
        e(etiqueta(UNIDADES, &espacio.unidad)),
        e(&espacio.nombre)
    )
    .unwrap();
    if camas.is_empty() {
        html.push_str(r#"<p class="hosp-bed-empty">Sin camas registradas.</p>"#);
    } else {
        html.push_str(r#"<ul class="hosp-bed-grid">"#);
        for cama in camas {
            tarjeta_cama(html, cama, permisos.actualizar);
        }
        html.push_str("</ul>");
    }
    if let Some(id) = espacio.id {
        if permisos.crear {
            write!(
                html,
                r#"<details class="hosp-bed-action"><summary>Agregar cama</summary>
                <form class="amb-form" method="post" action="/hospital/recepcion/camas">
                    <input type="hidden" name="id_habitacion" value="{id}">
                    <label>Código de la cama<input name="codigo" maxlength="30" required></label>
                    <label>Estado inicial<select name="estado_inicial" required>"#
            )
            .unwrap();
            opciones(html, ESTADOS_OPERATIVOS);
            html.push_str(r#"</select></label><button class="amb-button amb-button--primary">Registrar cama</button></form></details>"#);
        }
        if permisos.actualizar && !pisos.is_empty() {
            write!(html, r#"<details class="hosp-bed-action"><summary>Editar ubicación</summary>
                <form class="amb-form" method="post" action="/hospital/configuracion/habitaciones/{id}">
                    <label>Piso<select name="id_piso" required><option value="">Selecciona</option>"#).unwrap();
            opciones_pisos(html, pisos, espacio.piso);
            html.push_str(r#"</select></label><button class="amb-button amb-button--primary">Guardar ubicación</button></form></details>"#);
        }
    } else if permisos.crear && !pisos.is_empty() {
        write!(
            html,
            r#"<details class="hosp-bed-action"><summary>Registrar ubicación</summary>
            <form class="amb-form" method="post" action="/hospital/configuracion/habitaciones">
                <input type="hidden" name="unidad_habitacion" value="{}">
                <input type="hidden" name="nombre_habitacion" value="{}">
                <label>Piso<select name="id_piso" required><option value="">Selecciona</option>"#,
            e(&espacio.unidad),
            e(&espacio.nombre)
        )
        .unwrap();
        opciones_pisos(html, pisos, None);
        html.push_str(r#"</select></label><label>Tipo<select name="tipo_habitacion" required>"#);
        opciones(html, TIPOS);
        html.push_str(r#"</select></label><button class="amb-button amb-button--primary">Registrar ubicación</button></form></details>"#);
    }
    html.push_str("</article>");
}

fn tarjeta_cama(html: &mut String, cama: &Cama, actualizar: bool) {
    let estado = etiqueta(CAMAS_ESTADOS, &cama.estado);
    write!(
        html,
        r#"<li class="hosp-bed" id="cama-{}" data-estado="{}">
        <span class="hosp-bed-icon">{}</span><strong>{}</strong><small>{}</small>"#,
        cama.id,
        e(&cama.estado),
        icono("bed"),
        e(&cama.codigo),
        e(estado)
    )
    .unwrap();
    if actualizar && cama.estado != "ocupada" {
        if cama.estado == "limpieza" {
            write!(html, r#"<form class="hosp-bed-release" method="post" action="/hospital/recepcion/camas/{}">
                <input type="hidden" name="estado_anterior" value="limpieza">
                <input type="hidden" name="estado" value="disponible">
                <button class="amb-button" type="submit">Confirmar limpieza y liberar</button>
            </form>"#, cama.id).unwrap();
        }
        write!(
            html,
            r#"<details class="hosp-bed-action"><summary>Cambiar estado</summary>
            <form method="post" action="/hospital/recepcion/camas/{}">
            <input type="hidden" name="estado_anterior" value="{}">
            <label>Estado<select name="estado" data-minimum-results-for-search="8" required>"#,
            cama.id,
            e(&cama.estado)
        )
        .unwrap();
        for &(valor, texto) in ESTADOS_OPERATIVOS
            .iter()
            .filter(|&&(valor, _)| cama.estado != "limpieza" || valor != "disponible")
        {
            let seleccionado = if valor == cama.estado {
                " selected"
            } else {
                ""
            };
            write!(
                html,
                r#"<option value="{valor}"{seleccionado}>{texto}</option>"#
            )
            .unwrap();
        }
        html.push_str(r#"</select></label><button class="amb-button" type="submit">Actualizar</button></form></details>"#);
    }
    html.push_str("</li>");
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_mapa_filtra_camas_y_muestra_solo_las_acciones_autorizadas() {
        let mapa = Mapa {
            pisos: vec![Piso {
                id: 7,
                nombre: "Segundo piso".into(),
                orden: 2,
            }],
            espacios: vec![Espacio {
                id: Some(8),
                piso: Some(7),
                unidad: "uci".into(),
                nombre: "Sala <Norte>".into(),
                tipo: "sala".into(),
                camas: vec![
                    Cama {
                        id: 9,
                        codigo: "NORTE-1".into(),
                        estado: "ocupada".into(),
                    },
                    Cama {
                        id: 10,
                        codigo: "NORTE-2".into(),
                        estado: "limpieza".into(),
                    },
                ],
            }],
        };
        let filtro = Filtros {
            q: "",
            desde: "",
            hasta: "",
        };
        let html = vista(
            "Usuario",
            false,
            &mapa,
            &filtro,
            ("7", "uci", "limpieza"),
            Permisos {
                crear: true,
                actualizar: true,
            },
        )
        .0;
        assert!(html.contains("Sala &lt;Norte&gt;"));
        assert!(html.contains("NORTE-2") && !html.contains("NORTE-1"));
        assert!(html.contains("Confirmar limpieza y liberar") && html.contains("Agregar cama"));
        assert!(!html.contains("/hospital/estancias/"));

        let consulta = vista(
            "Usuario",
            false,
            &mapa,
            &filtro,
            ("", "", ""),
            Permisos {
                crear: false,
                actualizar: false,
            },
        )
        .0;
        assert!(consulta.contains(r#"id="cama-9" data-estado="ocupada""#));
        assert!(
            !consulta.contains("<summary>Agregar cama") && !consulta.contains("Cambiar estado")
        );
    }
}
