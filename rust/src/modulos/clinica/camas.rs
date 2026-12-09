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
    let destinos = if permisos.actualizar {
        mapa.espacios
            .iter()
            .filter(|espacio| espacio.id.is_some())
            .count()
    } else {
        0
    };

    let consulta = filtro
        .q
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let filtro_activo = !consulta.is_empty() || !unidad.is_empty() || !estado.is_empty();
    let mut navegacion = String::new();
    let mut tablero = String::new();
    let mut movimientos_visibles = false;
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
        let mut libres = 0;
        let mut ocupadas = 0;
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
            libres += camas
                .iter()
                .filter(|cama| cama.estado == "disponible")
                .count();
            ocupadas += camas.iter().filter(|cama| cama.estado == "ocupada").count();
            let permite_mover = destinos > usize::from(espacio.id.is_some());
            movimientos_visibles |=
                permite_mover && camas.iter().any(|cama| cama.estado != "ocupada");
            tarjeta_espacio(
                &mut habitaciones,
                espacio,
                &mapa.pisos,
                &camas,
                &permisos,
                permite_mover,
            );
        }
        if habitaciones.is_empty() && (nivel.is_none() || filtro_activo) {
            continue;
        }
        let destino = id_piso.map_or_else(|| "sin-piso".into(), |id| format!("piso-{id}"));
        let nombre = e(nombre);
        write!(
            navegacion,
            r##"<a class="amb-btn amb-small" href="#{destino}">{nombre}</a>"##
        )
        .unwrap();
        write!(
            tablero,
            r#"<section class="hosp-bed-floor" id="{destino}">
            <header class="hosp-bed-floor-head"><div class="hosp-bed-floor-heading"><h3>{} {nombre}</h3>
            <div class="hosp-bed-floor-stats"><small>{visibles} {}</small><small>{libres} disponibles</small>
            <small>{ocupadas} ocupadas</small></div></div>"#,
            icono("hospital"),
            if visibles == 1 { "cama" } else { "camas" }
        )
        .unwrap();
        if let Some(nivel) = nivel.filter(|_| permisos.actualizar) {
            write!(tablero, r#"<details class="hosp-bed-action"><summary>Editar piso</summary>
                <form class="amb-form" method="post" action="/hospital/configuracion/pisos/{}">
                    <label>Nombre del piso<input name="nombre_piso" maxlength="40" value="{}" required></label>
                    <label>Orden en el mapa<input type="number" name="orden" min="0" max="9999" value="{}" required></label>
                    <button class="amb-btn hosp-btn-action" type="submit">Guardar piso</button>
                </form></details>"#, nivel.id, e(&nivel.nombre), nivel.orden).unwrap();
        }
        tablero.push_str("</header>");
        if habitaciones.is_empty() {
            tablero.push_str(
                r#"<p class="hosp-bed-empty">Este piso aún no tiene salas ni habitaciones.</p>"#,
            );
        } else {
            write!(
                tablero,
                r#"<div class="hosp-bed-rooms">{habitaciones}</div>"#
            )
            .unwrap();
        }
        tablero.push_str("</section>");
    }
    if tablero.is_empty() {
        listado::vacio(&mut html, "Sin camas para estos filtros", "bed");
    } else {
        html.push_str(r#"<div class="hosp-bed-board" data-hosp-bed-board>"#);
        if movimientos_visibles {
            html.push_str(r#"<p class="hosp-bed-instructions">Arrastra una cama sin paciente a otra habitación o usa «Mover cama».</p>"#);
            dialogo_movimiento(&mut html, mapa);
        }
        write!(html, r#"<nav class="hosp-bed-floors" aria-label="Ir a un piso">{navegacion}</nav>{tablero}</div>"#).unwrap();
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
                <button class="amb-btn hosp-btn-action" type="submit">Registrar piso</button>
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
            <button class="amb-btn hosp-btn-action" type="submit">Registrar sala o habitación</button></form>"#);
    }
    html.push_str("</details></div>");
}

fn tarjeta_espacio(
    html: &mut String,
    espacio: &Espacio,
    pisos: &[Piso],
    camas: &[&Cama],
    permisos: &Permisos,
    permite_mover: bool,
) {
    let total = espacio.camas.len();
    let ocupadas = espacio
        .camas
        .iter()
        .filter(|cama| cama.estado == "ocupada")
        .count();
    let destino = espacio
        .id
        .map_or_else(String::new, |id| format!(r#" data-hosp-bed-room="{id}""#));
    write!(
        html,
        r#"<article class="hosp-bed-room"{destino}><header><span class="hosp-bed-room-icon">{}</span>
        <div class="hosp-bed-room-title"><small>{} · {}</small><h4>{}</h4></div>
        <small class="hosp-bed-occupancy">{ocupadas}/{total} ocupadas</small></header>"#,
        icono("grid"),
        e(etiqueta(TIPOS, &espacio.tipo)),
        e(etiqueta(UNIDADES, &espacio.unidad)),
        e(&espacio.nombre)
    )
    .unwrap();
    if total > 0 {
        write!(html, r#"<meter class="hosp-bed-meter" min="0" max="{total}" value="{ocupadas}" aria-label="Ocupación de la sala">{ocupadas} de {total}</meter>"#).unwrap();
    }
    if camas.is_empty() {
        html.push_str(r#"<p class="hosp-bed-empty">Sin camas registradas.</p>"#);
    } else {
        html.push_str(r#"<ul class="hosp-bed-grid">"#);
        for cama in camas {
            tarjeta_cama(html, cama, espacio, permisos.actualizar, permite_mover);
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
            html.push_str(r#"</select></label><button class="amb-btn hosp-btn-action" type="submit">Registrar cama</button></form></details>"#);
        }
        if permisos.actualizar && !pisos.is_empty() {
            write!(html, r#"<details class="hosp-bed-action"><summary>Editar ubicación</summary>
                <form class="amb-form" method="post" action="/hospital/configuracion/habitaciones/{id}">
                    <label>Piso<select name="id_piso" required><option value="">Selecciona</option>"#).unwrap();
            opciones_pisos(html, pisos, espacio.piso);
            html.push_str(r#"</select></label><button class="amb-btn hosp-btn-action" type="submit">Guardar ubicación</button></form></details>"#);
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
        html.push_str(r#"</select></label><button class="amb-btn hosp-btn-action" type="submit">Registrar ubicación</button></form></details>"#);
    }
    html.push_str("</article>");
}

fn tarjeta_cama(
    html: &mut String,
    cama: &Cama,
    espacio: &Espacio,
    actualizar: bool,
    permite_mover: bool,
) {
    let estado = etiqueta(CAMAS_ESTADOS, &cama.estado);
    let movible = permite_mover && cama.estado != "ocupada";
    let arrastre = if movible { r#" draggable="true""# } else { "" };
    write!(
        html,
        r#"<li class="hosp-bed" id="cama-{}" data-estado="{}" tabindex="-1">
        <div class="hosp-bed-tile"{arrastre}><span class="hosp-bed-icon">{}</span>
        <div class="hosp-bed-label"><strong>{}</strong><small>{}</small></div>"#,
        cama.id,
        e(&cama.estado),
        icono("bed"),
        e(&cama.codigo),
        e(estado)
    )
    .unwrap();
    if movible {
        write!(html, r#"<button class="amb-btn amb-small hosp-bed-move" type="button" data-hosp-move="{}"
            data-codigo="{}" data-unidad="{}" data-habitacion="{}" aria-label="Mover cama {}">{} Mover</button>"#,
            cama.id, e(&cama.codigo), e(&espacio.unidad), e(&espacio.nombre), e(&cama.codigo), icono("grip")).unwrap();
    }
    html.push_str("</div>");
    if actualizar && cama.estado != "ocupada" {
        if cama.estado == "limpieza" {
            write!(html, r#"<form class="hosp-bed-release" method="post" action="/hospital/recepcion/camas/{}">
                <input type="hidden" name="estado_anterior" value="limpieza">
                <input type="hidden" name="estado" value="disponible">
                <button class="amb-btn hosp-btn-action" type="submit">Confirmar limpieza y liberar</button>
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
        html.push_str(r#"</select></label><button class="amb-btn hosp-btn-action" type="submit">Actualizar</button></form></details>"#);
    }
    html.push_str("</li>");
}

fn dialogo_movimiento(html: &mut String, mapa: &Mapa) {
    html.push_str(r#"<dialog class="hosp-bed-dialog" data-hosp-bed-dialog aria-labelledby="hosp-bed-move-title">
        <form class="amb-form" method="post">
            <h3 id="hosp-bed-move-title">Mover cama</h3>
            <p data-hosp-bed-move-context></p>
            <input type="hidden" name="unidad_origen">
            <input type="hidden" name="habitacion_origen">
            <label>Sala o habitación de destino<select name="id_habitacion" data-select2-nativo required>
                <option value="">Selecciona un destino</option>"#);
    for piso in mapa.pisos.iter().map(Some).chain(std::iter::once(None)) {
        let mut habitaciones = mapa
            .espacios
            .iter()
            .filter(|espacio| espacio.piso == piso.map(|piso| piso.id))
            .filter_map(|espacio| espacio.id.map(|id| (id, espacio)))
            .peekable();
        if habitaciones.peek().is_none() {
            continue;
        }
        write!(
            html,
            r#"<optgroup label="{}">"#,
            e(piso.map_or("Sin piso asignado", |piso| piso.nombre.as_str()))
        )
        .unwrap();
        for (id, espacio) in habitaciones {
            write!(
                html,
                r#"<option value="{id}">{} · {}</option>"#,
                e(etiqueta(UNIDADES, &espacio.unidad)),
                e(&espacio.nombre)
            )
            .unwrap();
        }
        html.push_str("</optgroup>");
    }
    html.push_str(r#"</select></label><p role="alert" class="hosp-bed-move-error" data-hosp-bed-move-error hidden></p>
        <div class="hosp-bed-dialog-actions"><button class="amb-btn" type="button" data-hosp-bed-cancel>Cancelar</button>
        <button class="amb-btn hosp-btn-action" type="submit">Mover cama</button></div></form></dialog>"#);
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
            espacios: vec![
                Espacio {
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
                },
                Espacio {
                    id: Some(11),
                    piso: None,
                    unidad: "hospitalizacion".into(),
                    nombre: "Sala Sur".into(),
                    tipo: "sala".into(),
                    camas: Vec::new(),
                },
            ],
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
        assert!(html.contains(r#"data-hosp-move="10""#));
        assert!(html.contains(r#"<option value="11">Hospitalización · Sala Sur</option>"#));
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
        assert!(!consulta.contains("data-hosp-bed-dialog"));
        assert!(
            !consulta.contains("<summary>Agregar cama") && !consulta.contains("Cambiar estado")
        );
        let edicion = vista(
            "Usuario",
            false,
            &mapa,
            &filtro,
            ("", "", ""),
            Permisos {
                crear: false,
                actualizar: true,
            },
        )
        .0;
        assert!(
            edicion.contains(r#"data-hosp-move="10""#)
                && !edicion.contains(r#"data-hosp-move="9""#)
        );
        assert!(edicion.contains("1/2 ocupadas"));
    }
}
