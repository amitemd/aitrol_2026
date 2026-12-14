use std::{collections::HashMap, fmt::Write as _, io::Write as _};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::Value;

use super::{FICHA, pdf::envolver, permiso, vista_pdf};
use crate::{
    modulos::{
        configuracion::administracion::{self, Acceso, Error, Sesion},
        inventarios::guia_pdf::{literal, win_ansi},
    },
    nativo::Estado,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

#[derive(Clone, Copy)]
pub(super) enum Formato {
    Laboratorio,
    Imagenes,
    Procedimientos,
}

impl Formato {
    pub(super) fn area(area: &str) -> Option<Self> {
        match area {
            "laboratorio" => Some(Self::Laboratorio),
            "imagenes" => Some(Self::Imagenes),
            "procedimientos" => Some(Self::Procedimientos),
            _ => None,
        }
    }

    pub(super) fn codigo(self) -> &'static str {
        match self {
            Self::Laboratorio => "010A",
            Self::Imagenes => "012A",
            Self::Procedimientos => "053",
        }
    }

    fn titulo(self) -> &'static str {
        match self {
            Self::Laboratorio => "Orden de laboratorio",
            Self::Imagenes => "Orden de imágenes",
            Self::Procedimientos => "Orden de procedimientos · Referencia y anexo",
        }
    }

    fn modelo(self) -> &'static [u8] {
        match self {
            Self::Laboratorio => include_bytes!("modelos/010A.pdf"),
            Self::Imagenes => include_bytes!("modelos/012A.pdf"),
            Self::Procedimientos => include_bytes!("modelos/053.pdf"),
        }
    }
}

pub(super) fn listado(db: &mut Conexion, s: &Sesion, estancia: u64) -> Result<String, Error> {
    let fecha = fecha_orden_sql(db);
    let filas: Vec<(u64, String, String, String)> = db.exec(
        format!(
            "SELECT o.id,o.area,o.estado,{fecha}
         FROM hosp_solicitudes o JOIN hosp_estancias h ON h.id=o.id_estancia
         WHERE h.id_empresa=? AND h.id=? AND o.area IN ('laboratorio','imagenes','procedimientos')
         ORDER BY o.id DESC"
        ),
        (s.empresa, estancia),
    )?;
    let mut html = String::new();
    for (id, area, estado, fecha) in filas {
        let Some(formato) = Formato::area(&area).filter(|_| permiso(s, &area, "leer")) else {
            continue;
        };
        if html.is_empty() {
            html.push_str("<section data-hosp-doc-grupo><h3>Órdenes registradas</h3><ul>");
        }
        let url = format!("/hospital/estancias/{estancia}/ordenes/{id}");
        let titulo = format!("{} · #{id}", formato.titulo());
        let fecha = super::super::listado::fecha_visible(&fecha);
        let anulada = if estado == "cancelada" {
            " · Anulada"
        } else {
            ""
        };
        let buscar =
            super::normalizar_busqueda(&format!("{} {titulo} {fecha} {anulada}", formato.codigo()));
        write!(html,r#"<li data-hosp-doc-fila="{}"><div><span class="hosp-doc-codigo">{}</span> <strong>{}</strong>
            <small>{}{anulada}</small></div><div class="hosp-doc-acciones">
            <a class="amb-btn" href="{url}?pdf=1" data-hosp-doc-ver="{url}?pdf=1" data-hosp-doc-titulo="{}">Ver orden aquí</a>
            <a class="amb-btn" href="{url}?pdf=1" target="_blank" rel="noopener">Abrir PDF para imprimir</a></div></li>"#,
            e(&buscar),formato.codigo(),e(&titulo),e(&fecha),e(&titulo)).unwrap();
    }
    if !html.is_empty() {
        html.push_str("</ul></section>");
    }
    Ok(html)
}

fn fecha_orden_sql(db: &Conexion) -> &'static str {
    db.sql(
        "DATE_FORMAT(DATE_SUB(o.created_at, INTERVAL 5 HOUR), '%Y-%m-%d %H:%i')",
        "to_char(o.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD HH24:MI')",
    )
}

pub(super) async fn ver(
    State(estado): State<Estado>,
    headers: HeaderMap,
    Path((estancia, orden)): Path<(u64, u64)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let cifrado = estado.cifrado_clinico.clone();
    administracion::ejecutar(estado, headers, Acceso::Lectura(FICHA), false, move |db, s| {
        let fecha_sql = fecha_orden_sql(db);
        let (area, estado, prioridad, carga, fecha, autor, cedula, nombres_autor, apellidos_autor): (String,String,String,String,String,String,String,String,String) = db.exec_first(
            format!("SELECT o.area,o.estado,o.prioridad,o.contenido,{fecha_sql},u.name,COALESCE(pro.identificacion,''),COALESCE(pro.nombre,''),COALESCE(pro.apellido,'')
             FROM hosp_solicitudes o JOIN hosp_estancias h ON h.id=o.id_estancia
             JOIN users u ON u.id=o.id_usuario LEFT JOIN personas pro ON pro.id=u.id_persona
             WHERE h.id_empresa=? AND h.id=? AND o.id=?"), (s.empresa, estancia, orden),
        )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let formato = Formato::area(&area).ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        if !permiso(&s,&area,"leer") { return Err(Error::Estado(StatusCode::FORBIDDEN)); }
        let ruta = format!("/hospital/estancias/{estancia}/ordenes/{orden}");
        let titulo = format!("{} {} · #{orden}", formato.titulo(), formato.codigo());
        if q.get("pdf").map(String::as_str) != Some("1") {
            return Ok(vista_pdf(&titulo, &format!("{ruta}?pdf=1"), &format!("/hospital/servicios/{area}/solicitudes/{orden}")));
        }
        let datos = cifrado.as_ref().and_then(|c| c.abrir(&carga).ok())
            .ok_or(Error::Conflicto("No se pudo consultar el contenido cifrado de esta orden."))?;
        let (empresa, identificacion, nombres, apellidos, sexo, nacimiento): (String,String,String,String,String,String) = db.exec_first(
            "SELECT COALESCE(NULLIF(e.nombre_comercial,''),e.razon_social), COALESCE(p.identificacion,''),
                COALESCE(p.nombre,''),COALESCE(p.apellido,''),COALESCE(h.sexo_registrado,''),CONCAT_WS('',p.fecha_nacimiento)
             FROM hosp_estancias h JOIN erp_empresas e ON e.id=h.id_empresa JOIN personas p ON p.id=h.id_persona
             WHERE h.id_empresa=? AND h.id=?", (s.empresa, estancia),
        )?.ok_or(Error::Estado(StatusCode::NOT_FOUND))?;
        let orden = Orden { numero: orden, estancia, estado, prioridad, fecha, autor, cedula, nombres_autor, apellidos_autor, empresa, identificacion, nombres, apellidos, sexo, nacimiento, datos };
        let pdf = generar(formato, &orden).ok_or(Error::Base)?;
        Ok(([(header::CONTENT_TYPE,"application/pdf".to_owned()),
            (header::CONTENT_DISPOSITION,format!("inline; filename=aitrol-{}-orden-{}.pdf",formato.codigo(),orden.numero)),
            (header::CACHE_CONTROL,"private, no-store".to_owned()),
            (header::X_CONTENT_TYPE_OPTIONS,"nosniff".to_owned())],pdf).into_response())
    }).await
}

struct Orden {
    numero: u64,
    estancia: u64,
    estado: String,
    prioridad: String,
    fecha: String,
    autor: String,
    cedula: String,
    nombres_autor: String,
    apellidos_autor: String,
    empresa: String,
    identificacion: String,
    nombres: String,
    apellidos: String,
    sexo: String,
    nacimiento: String,
    datos: Value,
}

// Coordenadas del modelo A4, medidas desde el borde superior a 110 ppp.
const ESCALA: f32 = 72.0 / 110.0;

fn texto(capa: &mut Vec<u8>, x: f32, y: f32, tam: f32, valor: &str) {
    if valor.is_empty() {
        return;
    }
    write!(
        capa,
        "BT /OrdenFont {tam} Tf 0 g {:.2} {:.2} Td ",
        x * ESCALA,
        841.89 - y * ESCALA
    )
    .unwrap();
    literal(capa, &valor.chars().map(win_ansi).collect::<Vec<_>>());
    capa.extend_from_slice(b" Tj ET\n");
}

fn breve(capa: &mut Vec<u8>, x: f32, y: f32, ancho: f32, valor: &str) {
    for (i, linea) in envolver(valor, ancho * ESCALA, 8.0)
        .iter()
        .take(2)
        .enumerate()
    {
        texto(capa, x, y + i as f32 * 10.0, 8.0, linea);
    }
}

fn escrito(capa: &mut Vec<u8>, x: f32, y: f32, lineas: impl IntoIterator<Item = String>) {
    for (i, linea) in lineas.into_iter().enumerate() {
        texto(capa, x, y + i as f32 * 14.0, 8.0, &linea);
    }
}

fn campo_lineas(rotulo: &str, valor: &Value) -> Vec<String> {
    valor
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .map_or_else(Vec::new, |valor| texto_lineas(rotulo, valor))
}

fn texto_lineas(rotulo: &str, valor: &str) -> Vec<String> {
    envolver(&format!("{rotulo}: {valor}"), 535.0, 8.0)
}

fn generar(formato: Formato, orden: &Orden) -> Option<Vec<u8>> {
    let mut primera = Vec::new();
    let mut items_primera = Vec::new();
    let mut anexo = Vec::new();
    let datos = &orden.datos;
    let campos = &datos["campos"];
    let fecha = super::super::listado::fecha_visible(&orden.fecha);
    let (dia, hora) = fecha.split_once(' ').unwrap_or((&fecha, ""));
    let (apellido, segundo_apellido) = orden
        .apellidos
        .split_once(' ')
        .unwrap_or((&orden.apellidos, ""));
    let (nombre, segundo_nombre) = orden
        .nombres
        .split_once(' ')
        .unwrap_or((&orden.nombres, ""));
    let seleccionado = datos["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(format!(
                        "{} · {}",
                        item["nombre"].as_str()?,
                        item["grupo"].as_str()?
                    ))
                })
                .collect::<Vec<_>>()
        })
        .filter(|items| !items.is_empty())
        .unwrap_or_else(|| vec![datos["titulo"].as_str().unwrap_or_default().to_owned()]);
    let mut items: Vec<String> = seleccionado
        .iter()
        .enumerate()
        .flat_map(|(i, item)| envolver(&format!("{}. {item}", i + 1), 535.0, 8.0))
        .collect();
    let prioridad = orden.prioridad.to_uppercase();
    let y_anexo;
    if matches!(formato, Formato::Procedimientos) {
        texto(
            &mut primera,
            323.0,
            123.0,
            7.0,
            envolver(&orden.empresa, 82.0, 7.0)
                .first()
                .map(String::as_str)
                .unwrap_or(""),
        );
        breve(&mut primera, 596.0, 123.0, 124.0, &orden.identificacion);
        breve(
            &mut primera,
            420.0,
            55.0,
            432.0,
            &format!("{} {}", orden.nombres, orden.apellidos),
        );
        let mut resumen = campo_lineas("Motivo clínico", &datos["detalle"]);
        resumen.extend(campo_lineas("Resumen clínico", &campos["resumen"]));
        escrito(
            &mut primera,
            53.0,
            325.0,
            resumen.drain(..resumen.len().min(2)),
        );
        texto(&mut primera, 53.0, 499.0, 7.0, dia);
        texto(&mut primera, 220.0, 499.0, 7.0, hora);
        let (apellido_autor, segundo_autor) = orden
            .apellidos_autor
            .split_once(' ')
            .unwrap_or((&orden.apellidos_autor, ""));
        for (x, valor) in [
            (378.0, orden.nombres_autor.as_str()),
            (541.0, apellido_autor),
            (704.0, segundo_autor),
        ] {
            texto(
                &mut primera,
                x,
                499.0,
                7.0,
                envolver(valor, 100.0, 7.0)
                    .first()
                    .map(String::as_str)
                    .unwrap_or(""),
            );
        }
        texto(&mut primera, 54.0, 532.0, 8.0, &orden.cedula);
        y_anexo = 1111.0;
        anexo.push("Procedimientos solicitados".into());
        anexo.append(&mut items);
        if !resumen.is_empty() {
            anexo.push("Motivo y resumen clínico (continuación)".into());
            anexo.extend(resumen);
        }
        anexo.extend(campo_lineas(
            "Diagnóstico registrado",
            &campos["diagnostico"],
        ));
        anexo.extend(campo_lineas(
            "Requiere valoración cardiológica",
            &campos["cardiologia"],
        ));
        anexo.extend(texto_lineas("Profesional solicitante", &orden.autor));
        anexo.extend(texto_lineas("Establecimiento de origen", &orden.empresa));
        if !orden.nacimiento.is_empty() {
            anexo.extend(texto_lineas("Fecha de nacimiento", &orden.nacimiento));
        }
        if !orden.sexo.is_empty() {
            anexo.extend(texto_lineas("Sexo registrado", &orden.sexo));
        }
    } else {
        // Sustituye los rótulos de plantilla vacía y conserva el trazado del formulario.
        primera.extend_from_slice(b"1 g 22 693 542 10 re f 436 708 133 11 re f\n");
        breve(&mut primera, 39.0, 82.0, 800.0, &orden.empresa);
        for (x, valor) in [
            (39.0, apellido),
            (249.0, segundo_apellido),
            (459.0, nombre),
            (669.0, segundo_nombre),
        ] {
            breve(&mut primera, x, 151.0, 196.0, valor);
        }
        breve(&mut primera, 39.0, 201.0, 400.0, &orden.identificacion);
        texto(&mut primera, 460.0, 201.0, 8.0, &orden.estancia.to_string());
        texto(
            &mut primera,
            669.0,
            201.0,
            8.0,
            &format!("ORDEN #{}", orden.numero),
        );
        texto(&mut primera, 39.0, 284.0, 8.0, &prioridad);
        let (y_items, disponibles, y_firma) = match formato {
            Formato::Laboratorio => (433.0, 13, 695.0),
            _ => (349.0, 3, 782.0),
        };
        escrito(
            &mut items_primera,
            39.0,
            y_items,
            items.drain(..items.len().min(disponibles)),
        );
        if !items.is_empty() {
            anexo.push("Ítems solicitados (continuación)".into());
            anexo.append(&mut items);
        }
        texto(&mut primera, 39.0, y_firma, 8.0, dia);
        texto(&mut primera, 181.0, y_firma, 8.0, hora);
        breve(&mut primera, 319.0, y_firma, 540.0, &orden.autor);
        texto(&mut primera, 39.0, y_firma + 57.0, 8.0, &orden.cedula);
        if matches!(formato, Formato::Imagenes) {
            let mut motivo = datos["detalle"]
                .as_str()
                .map_or_else(Vec::new, |valor| envolver(valor, 535.0, 8.0));
            escrito(
                &mut primera,
                39.0,
                446.0,
                motivo.drain(..motivo.len().min(3)),
            );
            if !motivo.is_empty() {
                anexo.push("Motivo clínico (continuación)".into());
                anexo.extend(motivo);
            }
            anexo.extend(campo_lineas("Embarazo declarado", &campos["embarazo"]));
            anexo.extend(campo_lineas("Modalidad y región", &campos["modalidad"]));
            y_anexo = 949.0;
        } else {
            anexo.extend(campo_lineas(
                "Motivo clínico e indicaciones",
                &datos["detalle"],
            ));
            anexo.extend(campo_lineas("Tipo de muestra", &campos["muestra"]));
            y_anexo = 863.0;
        }
        anexo.extend(campo_lineas("Referencia", &campos["referencia"]));
    }

    let disponibles = ((1238.0 - y_anexo) / 14.0) as usize + 1;
    let hojas = anexo.len().max(1).div_ceil(disponibles);
    let mut capas = Vec::with_capacity(hojas);
    for hoja in 0..hojas {
        let mut capa = primera.clone();
        if hoja == 0 {
            capa.extend_from_slice(&items_primera);
        }
        let estado = if orden.estado == "cancelada" {
            " · ANULADA"
        } else {
            ""
        };
        texto(
            &mut capa,
            39.0,
            y_anexo - 18.0,
            9.0,
            &format!(
                "ORDEN #{} · HOJA {}/{}{estado}",
                orden.numero,
                hoja + 1,
                hojas
            ),
        );
        escrito(
            &mut capa,
            39.0,
            y_anexo,
            anexo
                .iter()
                .skip(hoja * disponibles)
                .take(disponibles)
                .cloned(),
        );
        capas.push(capa);
    }
    sobre_modelo(formato.modelo(), capas)
}

pub(super) fn referencias(
    paciente: &super::pdf::Paciente,
    movimientos: &[super::episodio::Movimiento],
) -> Option<Vec<u8>> {
    let mut cabecera = Vec::new();
    breve(
        &mut cabecera,
        420.0,
        55.0,
        430.0,
        &format!("{} {}", paciente.nombres, paciente.apellidos),
    );
    texto(
        &mut cabecera,
        323.0,
        123.0,
        7.0,
        envolver(&paciente.empresa, 82.0, 7.0)
            .first()
            .map(String::as_str)
            .unwrap_or(""),
    );
    breve(&mut cabecera, 596.0, 123.0, 124.0, &paciente.identificacion);
    if let Some(ultimo) = movimientos.iter().rev().find(|m| m.traslado || m.externo) {
        texto(&mut cabecera, 53.0, 324.0, 8.0, &ultimo.titulo);
        if let Some((_, resumen)) = ultimo.campos.iter().find(|(etiqueta, _)| {
            matches!(
                *etiqueta,
                "Resumen y alertas" | "Resumen registrado al egreso"
            )
        }) {
            if let Some(linea) = envolver(resumen, 520.0, 8.0).first() {
                texto(&mut cabecera, 53.0, 337.0, 8.0, linea);
            }
        }
    }
    let mut lineas = vec![format!("Establecimiento: {}", paciente.empresa)];
    if !paciente.nacimiento.is_empty() {
        lineas.push(format!("Nacimiento: {}", paciente.nacimiento));
    }
    if !paciente.sexo.is_empty() {
        lineas.push(format!("Sexo registrado: {}", paciente.sexo));
    }
    let mut hay_traslado = false;
    for registro in movimientos.iter().filter(|m| m.traslado || m.externo) {
        hay_traslado = true;
        lineas.push(String::new());
        lineas.push(format!(
            "{} · {} · {}",
            super::super::listado::fecha_visible(&registro.fecha),
            registro.titulo,
            registro.actor
        ));
        for (etiqueta, valor) in &registro.campos {
            lineas.push(format!("{etiqueta}: {valor}"));
        }
    }
    if !hay_traslado {
        lineas.push("Sin traslados registrados en este episodio.".into());
    }
    lineas.push("Los traslados internos se documentan como antecedentes.".into());
    lineas.push("Referencia o derivación: requiere registro específico.".into());
    let lineas = envolver(&lineas.join("\n"), 535.0, 8.0);
    let hojas = lineas.len().div_ceil(11);
    let capas = lineas
        .chunks(11)
        .enumerate()
        .map(|(i, lineas)| {
            let mut capa = cabecera.clone();
            texto(
                &mut capa,
                48.0,
                1090.0,
                9.0,
                &format!(
                    "EPISODIO #{} · TRASLADOS REGISTRADOS · HOJA {}/{hojas}",
                    paciente.estancia.unwrap_or_default(),
                    i + 1
                ),
            );
            escrito(&mut capa, 48.0, 1107.0, lineas.iter().cloned());
            capa
        })
        .collect();
    sobre_modelo(Formato::Procedimientos.modelo(), capas)
}

fn sobre_modelo(modelo: &[u8], capas: Vec<Vec<u8>>) -> Option<Vec<u8>> {
    // Los tres modelos versionados comparten el árbol de páginas y los recursos.
    // Se añade una revisión incremental, sin modificar su contenido ni sus fuentes.
    let marca = modelo
        .windows(9)
        .rposition(|ventana| ventana == b"startxref")?;
    let anterior = std::str::from_utf8(&modelo[marca + 9..])
        .ok()?
        .split_whitespace()
        .next()?
        .parse::<usize>()
        .ok()?;
    if !modelo.get(anterior..)?.starts_with(b"xref")
        || !modelo.windows(8).any(|parte| parte == b"/Size 23")
    {
        return None;
    }
    let mut pdf = modelo.to_vec();
    let mut objetos = Vec::new();
    let mut agregar = |numero: usize, cuerpo: &[u8]| {
        objetos.push((numero, pdf.len()));
        writeln!(pdf, "{numero} 0 obj").unwrap();
        pdf.extend_from_slice(cuerpo);
        pdf.extend_from_slice(b"\nendobj\n");
    };
    let paginas: Vec<usize> = (0..capas.len())
        .map(|i| if i == 0 { 4 } else { 24 + 2 * i })
        .collect();
    let hijos = paginas
        .iter()
        .map(|p| format!("{p} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    agregar(
        2,
        format!(
            "<< /Type /Pages /Count {} /Kids [{hijos}] >>",
            paginas.len()
        )
        .as_bytes(),
    );
    agregar(
        23,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    );
    for (i, capa) in capas.into_iter().enumerate() {
        let contenido = 25 + 2 * i;
        agregar(paginas[i],format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595.28 841.89] /Contents [5 0 R {contenido} 0 R] \
             /Resources << /ProcSet 6 0 R /Font << /F1 7 0 R /F2 14 0 R /OrdenFont 23 0 R >> /ExtGState << /GS1 21 0 R /GS2 22 0 R >> >> >>"
        ).as_bytes());
        let mut flujo = format!("<< /Length {} >>\nstream\n", capa.len()).into_bytes();
        flujo.extend_from_slice(&capa);
        flujo.extend_from_slice(b"\nendstream");
        agregar(contenido, &flujo);
    }
    objetos.sort_unstable();
    let xref = pdf.len();
    pdf.extend_from_slice(b"xref\n");
    for (numero, desplazamiento) in &objetos {
        write!(pdf, "{numero} 1\n{desplazamiento:010} 00000 n \n").unwrap();
    }
    let cantidad = objetos.last()?.0 + 1;
    write!(pdf,"trailer\n<< /Size {cantidad} /Root 3 0 R /Info 1 0 R /Prev {anterior} >>\nstartxref\n{xref}\n%%EOF\n").unwrap();
    Some(pdf)
}
