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
pub(super) const COLORES_HABITACION: &[(&str, &str)] = &[
    ("automatico", "Automático"),
    ("coral", "Coral"),
    ("azul", "Azul"),
    ("violeta", "Violeta"),
    ("turquesa", "Turquesa"),
    ("dorado", "Dorado"),
    ("verde", "Verde"),
    ("gris", "Gris"),
];
pub(super) const ESTADOS_OPERATIVOS: &[(&str, &str)] = &[
    ("bloqueada", "Bloqueada"),
    ("limpieza", "En limpieza"),
    ("disponible", "Disponible"),
];

pub(super) struct Permisos {
    pub crear: bool,
    pub actualizar: bool,
    pub consulta_estancia: bool,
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
    color: Option<String>,
    camas: Vec<Cama>,
}

struct Cama {
    id: u64,
    codigo: String,
    estado: String,
}

fn clave_codigo(codigo: &str) -> Vec<(bool, usize, Vec<u8>)> {
    codigo
        .to_lowercase()
        .as_bytes()
        .chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit())
        .map(|tramo| {
            if tramo[0].is_ascii_digit() {
                let inicio = tramo
                    .iter()
                    .position(|&digito| digito != b'0')
                    .unwrap_or(tramo.len());
                let digitos = &tramo[inicio..];
                (false, digitos.len(), digitos.to_vec())
            } else {
                (true, 0, tramo.to_vec())
            }
        })
        .collect()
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
            Option<String>,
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
             SELECT h.id,h.id_piso,h.unidad,h.nombre,h.tipo,h.color,c.id,c.codigo,c.estado
             FROM hosp_habitaciones h
             LEFT JOIN camas c ON c.id_empresa=h.id_empresa AND c.unidad=h.unidad AND c.habitacion=h.nombre
             WHERE h.id_empresa=?
             UNION ALL
             SELECT NULL,NULL,c.unidad,c.habitacion,'habitacion',NULL,c.id,c.codigo,c.estado
             FROM camas c WHERE NOT EXISTS
                (SELECT 1 FROM hosp_habitaciones h WHERE h.id_empresa=c.id_empresa
                 AND h.unidad=c.unidad AND h.nombre=c.habitacion)",
            (empresa, empresa),
        )?;
        let mut espacios = BTreeMap::new();
        for (id, piso, unidad, nombre, tipo, color, cama, codigo, estado) in filas {
            let espacio = espacios
                .entry((piso, unidad.clone(), nombre.clone()))
                .or_insert_with(|| Espacio {
                    id,
                    piso,
                    unidad,
                    nombre,
                    tipo,
                    color,
                    camas: Vec::new(),
                });
            if let (Some(id), Some(codigo), Some(estado)) = (cama, codigo, estado) {
                espacio.camas.push(Cama { id, codigo, estado });
            }
        }
        let mut espacios: Vec<_> = espacios.into_values().collect();
        for espacio in &mut espacios {
            espacio
                .camas
                .sort_by_cached_key(|cama| (clave_codigo(&cama.codigo), cama.id));
        }
        Ok(Self { pisos, espacios })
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
    resumen_ocupacion(&mut html, mapa, estado);
    html.push_str(&super::hospital::formulario_busqueda());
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
    write!(html, r#"<section id="resultados-hospitalarios" class="amb-panel hosp-listado-resultados hosp-bed-map">
        <header class="amb-panel-head"><h2>{} Mapa de camas</h2></header>"#, icono("grid")).unwrap();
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
            <header class="hosp-bed-floor-head"><div class="hosp-bed-floor-heading"><h3><span>{}</span>{nombre}</h3>
            <div class="hosp-bed-floor-stats"><small>{visibles} {}</small><small data-estado="disponible">{libres} disponibles</small>
            <small data-estado="ocupada">{ocupadas} ocupadas</small></div></div>"#,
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
        write!(
            html,
            r#"<div class="hosp-bed-board" data-hosp-bed-board>
            <div class="hosp-bed-map-toolbar"><span>{} Pisos</span>
            <nav class="hosp-bed-floors" aria-label="Ir a un piso">{navegacion}</nav></div>"#,
            icono("hospital")
        )
        .unwrap();
        dialogo_detalle(&mut html);
        if permisos.consulta_estancia {
            html.push_str(r#"<aside class="hosp-bed-preview" id="vista-rapida-cama" data-hosp-bed-preview role="tooltip" popover="manual">
                <small>Estancia activa</small><strong data-cama-paciente></strong>
                <dl><div><dt>Ubicación</dt><dd data-cama-ubicacion></dd></div>
                <div><dt>Ingreso</dt><dd data-cama-ingreso></dd></div>
                <div><dt>Procedencia</dt><dd data-cama-procedencia></dd></div></dl>
                <p class="amb-filiacion-estado amb-filiacion-estado--cama" data-cama-filiacion hidden></p>
                <small>Selecciona la cama para abrir su ficha</small></aside>"#);
        }
        if movimientos_visibles {
            write!(html, r#"<p class="hosp-bed-instructions">{} Selecciona una cama para ver su ficha. Arrástrala o usa «Mover» para reubicarla.</p>"#, icono("grip")).unwrap();
            dialogo_movimiento(&mut html, mapa);
        }
        html.push_str(&tablero);
        html.push_str("</div>");
    }
    html.push_str("</section></section></main>");
    documento("Gestión de camas", html)
}

fn resumen_ocupacion(html: &mut String, mapa: &Mapa, estado: &str) {
    let indicadores = [
        ("disponible", "Disponibles", "bed"),
        ("ocupada", "Ocupadas", "users"),
        ("limpieza", "En limpieza", "clock"),
        ("bloqueada", "Bloqueadas", "x-circle"),
    ];
    let mut conteos = HashMap::new();
    for cama in mapa.espacios.iter().flat_map(|espacio| &espacio.camas) {
        *conteos.entry(cama.estado.as_str()).or_insert(0u64) += 1;
    }
    let total = conteos.values().sum::<u64>();
    let ocupadas = conteos.get("ocupada").copied().unwrap_or(0);
    let porcentaje = (ocupadas * 100 + total / 2).checked_div(total).unwrap_or(0);
    write!(
        html,
        r#"<section class="hosp-bed-overview" aria-labelledby="hosp-bed-overview-title">
        <div class="hosp-bed-overview-primary">
            <h2 id="hosp-bed-overview-title">{} Ocupación hospitalaria</h2>
            <div class="hosp-bed-capacity"><strong>{porcentaje}<small>%</small></strong>
            <span>{ocupadas} de {total} camas ocupadas</span></div>
            <div class="hosp-bed-segments" aria-hidden="true">"#,
        icono("hospital")
    )
    .unwrap();
    for (clave, _, _) in indicadores {
        if let Some(cantidad) = conteos.get(clave) {
            write!(
                html,
                r#"<span data-estado="{clave}" style="--hosp-bed-share:{cantidad}"></span>"#
            )
            .unwrap();
        }
    }
    html.push_str(
        r#"</div></div><nav class="hosp-bed-metrics" aria-label="Filtrar camas por estado">"#,
    );
    for (clave, titulo, simbolo) in indicadores {
        let cantidad = conteos.get(clave).copied().unwrap_or(0);
        let activo = if estado == clave {
            r#" aria-current="true""#
        } else {
            ""
        };
        write!(html, r##"<a class="hosp-bed-metric" href="{RUTA}?estado={clave}#resultados-hospitalarios" data-estado="{clave}"{activo}>
            <span class="hosp-bed-metric-icons"><span>{}</span>{}</span>
            <strong>{cantidad}</strong><span>{titulo}</span></a>"##,
            icono(simbolo), icono("arrow-right")).unwrap();
    }
    html.push_str("</nav></section>");
}

fn formularios(html: &mut String, pisos: &[Piso]) {
    write!(html, r#"<div class="hosp-bed-create">
        <details class="amb-panel" id="nuevo-piso"{}><summary><span class="hosp-bed-create-icon">{}</span> Nuevo piso {}</summary>
            <form class="amb-form" method="post" action="/hospital/configuracion/pisos">
                <label>Nombre del piso<input name="nombre_piso" maxlength="40" required></label>
                <label>Orden en el mapa<input type="number" name="orden" min="0" max="9999" value="0" required></label>
                <button class="amb-btn hosp-btn-action" type="submit">Registrar piso</button>
            </form>
        </details>
        <details class="amb-panel" id="nueva-habitacion"><summary><span class="hosp-bed-create-icon">{}</span> Nueva sala o habitación {}</summary>"#,
        if pisos.is_empty() { " open" } else { "" }, icono("plus"), icono("chevron-down"), icono("grid"), icono("chevron-down")).unwrap();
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
        html.push_str(r#"</select></label><label>Nombre<input name="nombre_habitacion" maxlength="40" required></label>"#);
        selector_color_habitacion(html, None);
        html.push_str(r#"<button class="amb-btn hosp-btn-action" type="submit">Registrar sala o habitación</button></form>"#);
    }
    html.push_str("</details></div>");
}

fn selector_color_habitacion(html: &mut String, color: Option<&str>) {
    let elegido = color.unwrap_or("automatico");
    html.push_str(
        r#"<fieldset class="hosp-room-color-picker"><legend>Color de la habitación</legend>
        <div class="hosp-room-color-palette">"#,
    );
    for &(valor, nombre) in COLORES_HABITACION {
        let marcado = if elegido == valor { " checked" } else { "" };
        write!(
            html,
            r#"<label data-hosp-color="{valor}">
            <input type="radio" name="color" value="{valor}"{marcado} required>
            <span aria-hidden="true"></span>{nombre}</label>"#
        )
        .unwrap();
    }
    html.push_str("</div></fieldset>");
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
    let destino = espacio.id.map_or_else(String::new, |id| {
        format!(r#" id="habitacion-{id}" data-hosp-bed-room="{id}""#)
    });
    let es_quirofano = espacio
        .nombre
        .split(|caracter: char| !caracter.is_alphanumeric())
        .find(|palabra| !palabra.is_empty())
        .is_some_and(|palabra| {
            matches!(
                palabra.to_lowercase().as_str(),
                "quirófano" | "quirófanos" | "quirofano" | "quirofanos"
            )
        });
    let area_color = if es_quirofano {
        "quirofano"
    } else {
        &espacio.unidad
    };
    let color = espacio.color.as_deref().map_or_else(String::new, |color| {
        format!(r#" data-hosp-color="{}""#, e(color))
    });
    let simbolo = match espacio.unidad.as_str() {
        "emergencia" => "ambulance",
        "uci" | "ucin" => "hospital",
        "cirugia" => "medkit",
        _ => "bed",
    };
    write!(
        html,
        r#"<article class="hosp-bed-room" data-hosp-espacio="{}"{color}{destino}><header><span class="hosp-bed-room-icon">{}</span>
        <div class="hosp-bed-room-title"><small>{}</small><h4>{}</h4></div>
        <span class="hosp-area-badge">{}</span>
        <small class="hosp-bed-occupancy">{ocupadas}/{total} ocupadas</small>
        <small class="hosp-bed-drop-label">Suelta para mover</small></header>"#,
        e(area_color),
        icono(simbolo),
        e(etiqueta(TIPOS, &espacio.tipo)),
        e(&espacio.nombre),
        e(etiqueta(UNIDADES, &espacio.unidad))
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
        if permisos.actualizar {
            write!(html, r#"<details class="hosp-bed-action hosp-room-color-edit"><summary>Cambiar color</summary>
                <form class="amb-form" method="post" action="/hospital/configuracion/habitaciones/{id}/color">"#).unwrap();
            selector_color_habitacion(html, espacio.color.as_deref());
            html.push_str(r#"<button class="amb-btn hosp-btn-action" type="submit">Guardar color</button></form></details>"#);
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
        html.push_str(r#"</select></label>"#);
        selector_color_habitacion(html, None);
        html.push_str(r#"<button class="amb-btn hosp-btn-action" type="submit">Registrar ubicación</button></form></details>"#);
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
        <div class="hosp-bed-tile"{arrastre}><button class="hosp-bed-open" type="button" data-hosp-bed-detail="{}"
            data-codigo="{}" aria-haspopup="dialog" aria-label="Ver detalle de la cama {}">
            <span class="hosp-bed-icon">{}</span><span class="hosp-bed-label"><strong>{}</strong><small>{}</small></span>
            <span class="hosp-bed-view-icon">{}</span></button>"#,
        cama.id,
        e(&cama.estado),
        cama.id,
        e(&cama.codigo),
        e(&cama.codigo),
        icono("bed"),
        e(&cama.codigo),
        e(estado),
        icono("eye")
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
            r#"<details class="hosp-bed-action" data-hosp-bed-state><summary>Cambiar estado</summary>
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

fn dialogo_detalle(html: &mut String) {
    write!(html, r#"<dialog class="hosp-bed-dialog hosp-bed-info" data-hosp-bed-info aria-labelledby="hosp-bed-detail-title">
        <header class="hosp-bed-info-head"><span class="hosp-bed-icon">{}</span>
            <div><small>Detalle de cama</small><h3 id="hosp-bed-detail-title">Cama</h3></div>
            <form method="dialog"><button class="amb-btn amb-small amb-btn-on-blue" type="submit">Cerrar</button></form>
        </header>
        <div class="hosp-bed-info-body">
            <p role="status" data-hosp-bed-detail-status>Cargando información…</p>
            <div data-hosp-bed-detail-content hidden>
                <p class="hosp-bed-state-pill" data-hosp-bed-estado></p>
                <dl class="hosp-bed-info-grid">
                    <div><dt>Piso</dt><dd data-hosp-bed-piso></dd></div>
                    <div><dt>Sala o habitación</dt><dd data-hosp-bed-habitacion></dd></div>
                    <div><dt>Unidad</dt><dd data-hosp-bed-unidad></dd></div>
                    <div data-hosp-bed-actualizado-group><dt>Última actualización</dt><dd data-hosp-bed-actualizado></dd></div>
                </dl>
                <section class="hosp-bed-current-stay" data-hosp-bed-estancia hidden aria-label="Estancia activa">
                    <small>Estancia activa</small><strong data-hosp-bed-paciente></strong><span data-hosp-bed-ingreso></span>
                    <p class="amb-filiacion-estado amb-filiacion-estado--cama" data-cama-filiacion hidden></p>
                    <a class="amb-btn amb-small" data-hosp-bed-estancia-link>Abrir ficha de estancia</a>
                </section>
                <div class="hosp-bed-info-actions" data-hosp-bed-detail-actions hidden>
                    <button class="amb-btn amb-small" type="button" data-hosp-bed-detail-state hidden>Cambiar estado</button>
                    <button class="amb-btn hosp-btn-action amb-small" type="button" data-hosp-bed-detail-move hidden>Mover cama</button>
                </div>
            </div>
        </div>
    </dialog>"#, icono("bed")).unwrap();
}

fn dialogo_movimiento(html: &mut String, mapa: &Mapa) {
    html.push_str(r#"<dialog class="hosp-bed-dialog" data-hosp-bed-dialog aria-labelledby="hosp-bed-move-title">
        <form class="amb-form" method="post">
            <h3 id="hosp-bed-move-title">Mover cama</h3>
            <p data-hosp-bed-move-context></p>
            <input type="hidden" name="unidad_origen">
            <input type="hidden" name="habitacion_origen">
            <label>Sala o habitación de destino<select name="id_habitacion" required>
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
    fn ordena_codigos_por_numero_sin_distinguir_mayusculas() {
        let mut camas = [
            (1, "Emer-001"),
            (4, "Emer-004"),
            (2, "emer-002"),
            (9, "EMER-10"),
        ];
        camas.sort_by_cached_key(|(id, codigo)| (clave_codigo(codigo), *id));
        assert_eq!(
            camas.map(|(_, codigo)| codigo),
            ["Emer-001", "emer-002", "Emer-004", "EMER-10"]
        );
        assert_eq!(clave_codigo("EMER-002"), clave_codigo("emer-2"));
    }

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
                    color: Some("verde".into()),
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
                    nombre: "Quirófanos".into(),
                    tipo: "sala".into(),
                    color: None,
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
                consulta_estancia: true,
            },
        )
        .0;
        assert!(html.contains("Sala &lt;Norte&gt;"));
        assert!(html.contains("NORTE-2") && !html.contains("NORTE-1"));
        assert!(html.contains("Confirmar limpieza y liberar") && html.contains("Agregar cama"));
        assert!(html.contains(r#"data-hosp-move="10""#));
        assert!(html.contains(r#"<option value="11">Hospitalización · Quirófanos</option>"#));
        assert!(!html.contains("/hospital/estancias/"));
        assert!(html.contains("data-hosp-bed-preview"));

        let consulta = vista(
            "Usuario",
            false,
            &mapa,
            &filtro,
            ("", "", ""),
            Permisos {
                crear: false,
                actualizar: false,
                consulta_estancia: false,
            },
        )
        .0;
        assert!(consulta.contains(r#"id="cama-9" data-estado="ocupada""#));
        assert!(consulta.contains(r#"data-hosp-bed-detail="9""#));
        assert!(
            consulta
                .contains(r#"data-hosp-espacio="uci" data-hosp-color="verde" id="habitacion-8""#)
        );
        assert!(consulta.contains(r#"data-hosp-espacio="quirofano" id="habitacion-11""#));
        assert!(!consulta.contains("<summary>Cambiar color"));
        assert!(!consulta.contains("data-hosp-bed-dialog"));
        assert!(!consulta.contains("data-hosp-bed-preview"));
        assert!(!consulta.contains("<summary>Agregar cama"));
        assert!(!consulta.contains(" data-hosp-bed-state>"));
        assert!(consulta.contains("data-hosp-bed-detail-state hidden"));
        let edicion = vista(
            "Usuario",
            false,
            &mapa,
            &filtro,
            ("", "", ""),
            Permisos {
                crear: false,
                actualizar: true,
                consulta_estancia: true,
            },
        )
        .0;
        assert!(
            edicion.contains(r#"data-hosp-move="10""#)
                && !edicion.contains(r#"data-hosp-move="9""#)
        );
        assert!(edicion.contains("1/2 ocupadas"));
        assert!(edicion.contains(r#"action="/hospital/configuracion/habitaciones/8/color""#));
        assert!(edicion.contains(r#"name="color" value="verde" checked"#));
    }
}
