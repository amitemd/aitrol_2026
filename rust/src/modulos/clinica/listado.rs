use std::{collections::HashMap, fmt::Write};

use mysql::Value;

use super::vista::{dia, icono, tarjeta};
use crate::{modulos::configuracion::administracion::Error, vista_acceso::escapar as e};

pub(super) const PACIENTE: &str = "LOWER(CONCAT_WS(' ',p.nombre,p.apellido,p.identificacion))";
pub(super) const CAMAS_ESTADOS: &[(&str, &str)] = &[
    ("disponible", "Disponible"),
    ("ocupada", "Ocupada"),
    ("limpieza", "En limpieza"),
    ("bloqueada", "Bloqueada"),
];
pub(super) const ESTANCIAS: &[(&str, &str)] = &[("activas", "Activas"), ("egresadas", "Egresadas")];

pub(crate) struct Filtros<'a> {
    pub q: &'a str,
    pub desde: &'a str,
    pub hasta: &'a str,
}

impl<'a> Filtros<'a> {
    pub(super) fn leer(parametros: &'a HashMap<String, String>) -> Result<Self, Error> {
        let valor = |clave| parametros.get(clave).map_or("", |v| v.trim());
        let q = valor("q");
        let desde = valor("desde");
        let hasta = valor("hasta");
        if q.chars().count() > 120 || q.contains('\0') {
            return Err(Error::Campo(
                "q",
                "Escribe hasta 120 caracteres para buscar.",
            ));
        }
        for (campo, fecha) in [("desde", desde), ("hasta", hasta)] {
            if !fecha.is_empty() && !aitrol::fiscal::fecha_iso_valida(fecha) {
                return Err(Error::Campo(campo, "Selecciona una fecha válida."));
            }
        }
        if !desde.is_empty() && !hasta.is_empty() && desde > hasta {
            return Err(Error::Campo(
                "hasta",
                "La fecha final debe ser igual o posterior a la inicial.",
            ));
        }
        Ok(Self { q, desde, hasta })
    }

    pub fn aplicar(
        &self,
        sql: &mut String,
        valores: &mut Vec<Value>,
        campo: &str,
        fecha: Option<&str>,
    ) {
        if !self.q.is_empty() {
            write!(sql, " AND {campo} LIKE ? ESCAPE '!'").unwrap();
            let texto = self
                .q
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            let patron = texto
                .replace('!', "!!")
                .replace('%', "!%")
                .replace('_', "!_");
            valores.push(format!("%{patron}%").into());
        }
        if let Some(fecha) = fecha {
            if !self.desde.is_empty() {
                write!(sql, " AND CAST({fecha} AS DATE) >= CAST(? AS DATE)").unwrap();
                valores.push(self.desde.into());
            }
            if !self.hasta.is_empty() {
                write!(sql, " AND CAST({fecha} AS DATE) <= CAST(? AS DATE)").unwrap();
                valores.push(self.hasta.into());
            }
        }
    }

    pub fn url(&self, ruta: &str, extras: &[(&str, &str)]) -> String {
        let mut url = format!("{ruta}?");
        for (campo, valor) in [("q", self.q), ("desde", self.desde), ("hasta", self.hasta)]
            .into_iter()
            .chain(extras.iter().copied())
            .filter(|(_, valor)| !valor.is_empty())
        {
            write!(url, "{campo}=").unwrap();
            for byte in valor.bytes() {
                if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                    url.push(char::from(byte));
                } else {
                    write!(url, "%{byte:02X}").unwrap();
                }
            }
            url.push_str("&amp;");
        }
        url
    }

    pub fn periodo(&self) -> String {
        match (self.desde, self.hasta) {
            ("", "") => String::new(),
            (desde, "") => format!("Desde {}", dia(desde)),
            ("", hasta) => format!("Hasta {}", dia(hasta)),
            (desde, hasta) => format!("{} – {}", dia(desde), dia(hasta)),
        }
    }
}

pub(super) fn opcion<'a>(
    parametros: &'a HashMap<String, String>,
    campo: &'static str,
    opciones: &[(&str, &str)],
) -> Result<&'a str, Error> {
    let valor = parametros.get(campo).map_or("", String::as_str);
    if valor.is_empty() || opciones.iter().any(|(clave, _)| *clave == valor) {
        Ok(valor)
    } else {
        Err(Error::Campo(campo, "Selecciona una opción válida."))
    }
}

pub(super) fn accesos(
    html: &mut String,
    principal: (&str, &str, &str),
    tarjetas: &[(&str, &str, &str, &str)],
) {
    let (titulo, detalle, simbolo) = principal;
    write!(html, r##"<section class="amb-agenda-cards hosp-listado-accesos" aria-label="Accesos del servicio">
        <a class="amb-calendar" href="#resultados-hospitalarios"><div class="amb-calendar-head">{}<strong>{}</strong></div><span>{}</span></a>
        <div class="amb-agenda-shortcuts">"##, icono(simbolo), e(titulo), e(detalle)).unwrap();
    for &(ruta, titulo, detalle, simbolo) in tarjetas {
        html.push_str(&tarjeta(ruta, &e(titulo), &e(detalle), simbolo));
    }
    html.push_str("</div></section>");
}

pub(super) fn filtros(
    html: &mut String,
    ruta: &str,
    filtro: &Filtros<'_>,
    busqueda: &str,
    fechas: bool,
    selectores: &[(&str, &str, &[(&str, &str)], &str)],
    estancia: Option<u64>,
) {
    let limpiar = estancia.map_or_else(|| ruta.to_owned(), |id| format!("{ruta}?estancia={id}"));
    write!(html, r#"<section class="amb-panel amb-filter-panel" id="filtros-hospitalarios">
        <div class="amb-panel-head"><h2>Filtros de búsqueda</h2><a class="amb-inline-action" href="{limpiar}">{} Limpiar filtros</a></div>
        <form method="get" action="{ruta}" class="amb-form amb-filters hosp-listado-filtros">"#, icono("x-circle")).unwrap();
    if let Some(id) = estancia {
        write!(
            html,
            r#"<input type="hidden" name="estancia" value="{id}">"#
        )
        .unwrap();
    }
    if fechas {
        write!(
            html,
            r#"<label>Desde<input name="desde" type="date" value="{}"></label>
            <label>Hasta<input name="hasta" type="date" value="{}"></label>"#,
            e(filtro.desde),
            e(filtro.hasta)
        )
        .unwrap();
    }
    write!(
        html,
        r#"<label>{}<input type="search" name="q" value="{}" maxlength="120"></label>"#,
        e(busqueda),
        e(filtro.q)
    )
    .unwrap();
    for &(campo, titulo, valores, seleccionado) in selectores {
        write!(html, r#"<label>{titulo}<select name="{campo}" data-minimum-results-for-search="8">"#).unwrap();
        for &(valor, etiqueta) in valores {
            write!(
                html,
                r#"<option value="{}"{}>{}</option>"#,
                e(valor),
                if valor == seleccionado {
                    " selected"
                } else {
                    ""
                },
                e(etiqueta)
            )
            .unwrap();
        }
        html.push_str("</select></label>");
    }
    write!(
        html,
        r#"<button class="amb-btn amb-primary">{} Buscar</button></form></section>"#,
        icono("search")
    )
    .unwrap();
}

pub(super) fn resultados(html: &mut String, titulo: &str, periodo: &str) {
    write!(html, r#"<section id="resultados-hospitalarios" class="amb-panel hosp-listado-resultados"><header class="amb-panel-head"><h2>{}</h2>"#, e(titulo)).unwrap();
    if !periodo.is_empty() {
        write!(html, "<span>{}</span>", e(periodo)).unwrap();
    }
    html.push_str("</header>");
}

pub(super) fn vacio(html: &mut String, mensaje: &str, simbolo: &str) {
    write!(
        html,
        r#"<div class="amb-empty"><span class="amb-icon-tile">{}</span><h3>{}</h3></div>"#,
        icono(simbolo),
        e(mensaje)
    )
    .unwrap();
}

pub(super) fn fecha_visible(valor: &str) -> String {
    if let Some((fecha, hora)) = valor.split_once([' ', 'T'])
        && aitrol::fiscal::fecha_iso_valida(fecha)
    {
        return format!("{} {}", dia(fecha), e(hora.get(..5).unwrap_or(hora)));
    }
    e(valor)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_filtros_conservan_los_valores_literales_y_la_paginacion() {
        let datos = HashMap::from([
            ("q".into(), "Ana & 50%_!".into()),
            ("desde".into(), "2026-12-01".into()),
        ]);
        let filtro = Filtros::leer(&datos).unwrap();
        let mut sql = String::new();
        let mut valores = Vec::new();
        filtro.aplicar(&mut sql, &mut valores, PACIENTE, Some("e.ingreso_at"));
        assert!(!sql.contains("Ana"));
        assert_eq!(
            valores,
            vec![Value::from("%ana & 50!%!_!!%"), Value::from("2026-12-01")]
        );
        let url = filtro.url("/hospital/servicios/emergencia", &[("fase", "atencion")]);
        assert_eq!(
            url,
            "/hospital/servicios/emergencia?q=Ana%20%26%2050%25_%21&amp;desde=2026-12-01&amp;fase=atencion&amp;"
        );
        let rango = HashMap::from([
            ("desde".into(), "2026-12-02".into()),
            ("hasta".into(), "2026-12-01".into()),
        ]);
        assert!(Filtros::leer(&rango).is_err());
    }
}
