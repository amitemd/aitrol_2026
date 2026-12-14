use std::fmt::Write;

use axum::{
    Json,
    response::{Html, IntoResponse, Response},
};
use serde_json::{Value, json};

use super::{
    cifrado::CifradoClinico,
    consulta::{Error, bloquear_turno},
};
use crate::{
    modulos::{
        comercial::compra::numero, configuracion::persistencia::marca, empresas::insertar_id,
        panel::infraestructura::fecha,
    },
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

pub(super) const UNIDADES: &[(&str, &str)] = &[
    ("tabletas", "Tabletas"),
    ("capsulas", "Cápsulas"),
    ("mililitros", "Mililitros"),
    ("miligramos", "Miligramos"),
    ("gramos", "Gramos"),
    ("gotas", "Gotas"),
    ("inhalaciones", "Inhalaciones"),
    ("unidades", "Unidades"),
    ("sobres", "Sobres"),
    ("ampollas", "Ampollas"),
    ("frascos", "Frascos"),
    ("cajas", "Cajas"),
    ("parches", "Parches"),
];

pub(super) fn campos_pauta(html: &mut String, clase: &str) {
    write!(html,r#"<div class="{clase}" data-pauta-receta>
        <label>Dosis por toma<input type="number" name="amb_dosis" min="0.001" max="999999" step="0.001" required></label>
        <label>Unidad de dosis<select name="amb_unidad_dosis" data-select2-notificar required><option value="">Selecciona</option>"#).unwrap();
    for (codigo, etiqueta) in UNIDADES {
        write!(html,r#"<option value="{codigo}">{etiqueta}</option>"#).unwrap();
    }
    html.push_str(r#"</select></label><label>Vía de administración<input name="amb_via" maxlength="80" required></label>
        <label>Frecuencia<select name="amb_frecuencia_tipo" data-select2-notificar><option value="horas">Cada cierto número de horas</option><option value="personalizada">Personalizada</option></select></label>
        <label data-pauta-horas>Intervalo en horas<input type="number" name="amb_intervalo_horas" min="1" max="8760" required></label>
        <label data-pauta-personalizada hidden>Frecuencia indicada<input name="amb_frecuencia" maxlength="200" disabled></label>
        <label data-pauta-personalizada hidden>Total de tomas<input type="number" name="amb_total_tomas" min="1" max="87600" disabled></label>
        <label>Duración en días<input type="number" name="amb_duracion_dias" min="1" max="3650" required></label></div>
        <p class="amb-inline-status" role="status" data-pauta-total></p>"#);
}

pub(super) fn pauta(datos: &Value, campos: &mut Vec<(&'static str, Value)>) -> Result<(), Error> {
    let medicamento = super::registro::texto(datos, "amb_medicamento", 28, true)?.unwrap();
    seleccion(medicamento)?;
    let dosis = entero(datos, "amb_dosis", 3, 999_999_000)?;
    let dias = entero(datos, "amb_duracion_dias", 0, 3650)?;
    let unidad = super::registro::texto(datos, "amb_unidad_dosis", 20, true)?.unwrap();
    if !UNIDADES.iter().any(|(clave, _)| *clave == unidad) {
        return Err(Error::Campo(
            "amb_unidad_dosis",
            "Selecciona una unidad de dosis válida.",
        ));
    }
    let via = super::registro::texto(datos, "amb_via", 80, true)?
        .unwrap()
        .to_uppercase();
    let modalidad =
        super::registro::texto(datos, "amb_frecuencia_tipo", 20, false)?.unwrap_or("horas");
    let (intervalo, frecuencia, tomas) = match modalidad {
        "horas" => {
            let intervalo = entero(datos, "amb_intervalo_horas", 0, 8760)?;
            let horas = dias * 24;
            if horas % intervalo != 0 {
                return Err(Error::Campo(
                    "amb_intervalo_horas",
                    "El intervalo debe producir un número entero de tomas durante la duración indicada.",
                ));
            }
            (intervalo.to_string(), String::new(), horas / intervalo)
        }
        "personalizada" => {
            let frecuencia = super::registro::texto(datos, "amb_frecuencia", 200, true)?
                .unwrap()
                .to_uppercase();
            (
                String::new(),
                frecuencia,
                entero(datos, "amb_total_tomas", 0, 87600)?,
            )
        }
        _ => {
            return Err(Error::Campo(
                "amb_frecuencia_tipo",
                "Selecciona una frecuencia válida.",
            ));
        }
    };
    let total = dosis * tomas;
    if total == 0 || total > 999_999_000 {
        return Err(Error::Campo(
            "amb_dosis",
            "Revisa la pauta. La cantidad total debe estar entre 0,001 y 999.999.",
        ));
    }
    let cantidad = decimal(total);
    let descripcion = super::registro::texto(datos, "amb_detalle", 16000, false)?
        .unwrap_or_default()
        .to_uppercase();
    campos.extend([
        ("amb_medicamento", json!(medicamento)),
        ("amb_dosis", json!(decimal(dosis))),
        ("amb_unidad_dosis", json!(unidad)),
        ("amb_via", json!(via)),
        ("amb_frecuencia_tipo", json!(modalidad)),
        ("amb_intervalo_horas", json!(intervalo)),
        ("amb_frecuencia", json!(frecuencia)),
        (
            "amb_total_tomas",
            json!(if modalidad == "personalizada" {
                tomas.to_string()
            } else {
                String::new()
            }),
        ),
        ("amb_duracion_dias", json!(dias.to_string())),
        ("amb_cantidad", json!(cantidad)),
        ("amb_unidad_cantidad", json!(unidad)),
        ("amb_cantidad_letras", json!(en_letras(total))),
        ("amb_detalle", json!(descripcion)),
    ]);
    Ok(())
}

fn entero(datos: &Value, campo: &'static str, escala: u32, maximo: u64) -> Result<u64, Error> {
    numero(datos.get(campo), escala)
        .filter(|n| (1..=maximo).contains(n))
        .ok_or(Error::Campo(
            campo,
            "Ingresa una cantidad válida para la pauta.",
        ))
}

fn decimal(milesimas: u64) -> String {
    if milesimas % 1000 == 0 {
        return (milesimas / 1000).to_string();
    }
    format!("{}.{:03}", milesimas / 1000, milesimas % 1000)
        .trim_end_matches('0')
        .to_owned()
}
fn en_letras(n: u64) -> String {
    const UNIDADES: [&str; 30] = [
        "CERO",
        "UNO",
        "DOS",
        "TRES",
        "CUATRO",
        "CINCO",
        "SEIS",
        "SIETE",
        "OCHO",
        "NUEVE",
        "DIEZ",
        "ONCE",
        "DOCE",
        "TRECE",
        "CATORCE",
        "QUINCE",
        "DIECISÉIS",
        "DIECISIETE",
        "DIECIOCHO",
        "DIECINUEVE",
        "VEINTE",
        "VEINTIUNO",
        "VEINTIDÓS",
        "VEINTITRÉS",
        "VEINTICUATRO",
        "VEINTICINCO",
        "VEINTISÉIS",
        "VEINTISIETE",
        "VEINTIOCHO",
        "VEINTINUEVE",
    ];
    fn palabras(n: usize) -> String {
        match n {
            0..=29 => UNIDADES[n].into(),
            30..=99 => {
                let decena = [
                    "",
                    "",
                    "",
                    "TREINTA",
                    "CUARENTA",
                    "CINCUENTA",
                    "SESENTA",
                    "SETENTA",
                    "OCHENTA",
                    "NOVENTA",
                ][n / 10];
                if n % 10 == 0 {
                    decena.into()
                } else {
                    format!("{decena} Y {}", UNIDADES[n % 10])
                }
            }
            100 => "CIEN".into(),
            101..=999 => {
                let centena = [
                    "",
                    "CIENTO",
                    "DOSCIENTOS",
                    "TRESCIENTOS",
                    "CUATROCIENTOS",
                    "QUINIENTOS",
                    "SEISCIENTOS",
                    "SETECIENTOS",
                    "OCHOCIENTOS",
                    "NOVECIENTOS",
                ][n / 100];
                if n % 100 == 0 {
                    centena.into()
                } else {
                    format!("{centena} {}", palabras(n % 100))
                }
            }
            _ => {
                let millar = if n / 1000 == 1 {
                    "MIL".into()
                } else {
                    let cantidad = palabras(n / 1000);
                    let cantidad = if let Some(raiz) = cantidad.strip_suffix("VEINTIUNO") {
                        format!("{raiz}VEINTIÚN")
                    } else if let Some(raiz) = cantidad.strip_suffix("UNO") {
                        format!("{raiz}UN")
                    } else {
                        cantidad
                    };
                    format!("{cantidad} MIL")
                };
                if n % 1000 == 0 {
                    millar
                } else {
                    format!("{millar} {}", palabras(n % 1000))
                }
            }
        }
    }
    let entero = palabras((n / 1000) as usize);
    if n % 1000 == 0 {
        entero
    } else {
        let decimales = format!("{:03}", n % 1000);
        let fraccion = decimales
            .trim_end_matches('0')
            .bytes()
            .map(|b| UNIDADES[usize::from(b - b'0')])
            .collect::<Vec<_>>()
            .join(" ");
        format!("{entero} COMA {fraccion}")
    }
}

fn seleccion(valor: &str) -> Result<(&str, u64), Error> {
    valor
        .split_once(':')
        .and_then(|(origen, id)| {
            if !matches!(origen, "producto" | "vademecum")
                || id.len() > 18
                || id.starts_with('0')
                || !id.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            Some((origen, id.parse::<u64>().ok().filter(|n| *n > 0)?))
        })
        .ok_or(Error::Campo(
            "amb_medicamento",
            "Selecciona un medicamento del catálogo.",
        ))
}

pub(super) fn buscar(
    db: &mut Conexion,
    empresa: u64,
    q: &str,
    pagina: u64,
) -> Result<Response, Error> {
    let termino = q
        .replace(['%', '_', '\\'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase();
    if termino.chars().count() < 2 {
        return Ok(Json(json!({"results":[],"pagination":{"more":false}})).into_response());
    }
    let (hoy, _) = fecha(db)?;
    let mut condicion = String::new();
    let mut parametros = vec![
        mysql::Value::from(empresa),
        format!("%{termino}%").into(),
        hoy.into(),
        empresa.into(),
    ];
    for palabra in termino.split_whitespace() {
        let alternativa = match palabra {
            "PARACE" | "PARACETAMOL" => "ACETAMINOPHEN",
            "ACETAMINOFEN" | "ACETAMINOPHEN" => "PARACETAMOL",
            _ => palabra,
        };
        condicion.push_str(" AND (UPPER(m.nombre) LIKE ? OR UPPER(m.generico) LIKE ? OR UPPER(m.generico) LIKE ? OR UPPER(m.referencia) LIKE ?)");
        parametros.extend([
            format!("%{palabra}%").into(),
            format!("%{alternativa}%").into(),
            format!("%{palabra}%").into(),
            format!("{palabra}%").into(),
        ]);
    }
    parametros.push(((pagina - 1) * 20).into());
    type Opcion = (
        u64,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let filas:Vec<Opcion>=db.exec(format!("SELECT id,nombre,fuente,referencia,presentacion,concentracion,forma,laboratorio FROM (
        SELECT id,nombre,'producto' fuente,codigo referencia,descripcion presentacion,NULL concentracion,NULL forma,NULL laboratorio,0 prioridad
        FROM inv_productos WHERE id_empresa=? AND activo AND id_vademecum IS NULL AND UPPER(categoria)='MEDICAMENTOS' AND UPPER(nombre) LIKE ?
        UNION ALL
        SELECT m.id,m.nombre,m.fuente,m.referencia,m.presentacion,m.concentracion,m.forma,m.laboratorio,CASE WHEN m.fuente='IECED' THEN 1 ELSE 2 END
        FROM amb_vademecum m WHERE m.vigente AND (m.fin_comercializacion IS NULL OR m.fin_comercializacion>?)
        AND NOT EXISTS(SELECT 1 FROM inv_productos p WHERE p.id_empresa=? AND p.id_vademecum=m.id AND NOT p.activo)
        {condicion}) catalogo ORDER BY prioridad,nombre,id LIMIT 21 OFFSET ?"),mysql::Params::Positional(parametros))?;
    let resultados:Vec<_>=filas.iter().take(20).map(|(id,nombre,fuente,referencia,presentacion,concentracion,forma,laboratorio)| {
        let local=fuente=="producto";
        let fuente=if local {"Inventario de la empresa".into()}else{format!("{fuente} {referencia}")};
        let presentacion:String=presentacion.as_deref().unwrap_or_default().chars().take(100).collect();
        let etiqueta=[nombre.as_str(),concentracion.as_deref().unwrap_or(""),forma.as_deref().unwrap_or(""),
            presentacion.as_str(),laboratorio.as_deref().unwrap_or(""),fuente.as_str()].into_iter().filter(|s|!s.is_empty()).collect::<Vec<_>>().join(" · ");
        json!({"id":format!("{}:{id}",if local{"producto"}else{"vademecum"}),"text":etiqueta})
    }).collect();
    Ok(Json(json!({"results":resultados,"pagination":{"more":filas.len()>20}})).into_response())
}

pub(super) fn medicamento(
    db: &mut Conexion,
    empresa: u64,
    actor: u64,
    valor: &str,
) -> Result<Value, Error> {
    let (origen, id) = seleccion(valor)?;
    if origen == "producto" {
        let nombre:String=db.exec_first("SELECT nombre FROM inv_productos WHERE id_empresa=? AND id=? AND activo AND UPPER(categoria)='MEDICAMENTOS' FOR UPDATE",
            (empresa,id))?.ok_or(Error::Campo("amb_medicamento","Selecciona un medicamento disponible en tu empresa."))?;
        return Ok(json!({"nombre":nombre,"referencia":"","producto":id}));
    }
    let (hoy, _) = fecha(db)?;
    type Medicamento = (
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let (nombre,fuente,referencia,concentracion,presentacion,composicion,generico,comercial,laboratorio,forma,via,atc):Medicamento=
        db.exec_first("SELECT nombre,fuente,referencia,concentracion,presentacion,composicion,generico,comercial,laboratorio,forma,via,atc
        FROM amb_vademecum WHERE id=? AND vigente AND (fin_comercializacion IS NULL OR fin_comercializacion>?)",(id,hoy))?
        .ok_or(Error::Campo("amb_medicamento","Selecciona un medicamento vigente del vademécum."))?;
    let nombre = if concentracion.is_empty()
        || nombre
            .to_uppercase()
            .contains(&concentracion.to_uppercase())
    {
        nombre
    } else {
        format!("{nombre} · {concentracion}")
    };
    let marca = marca(db);
    db.exec_drop(db.sql(
        "INSERT INTO amb_recursos_agenda (id_empresa,recurso) VALUES (?,'categoria:medicamentos') ON DUPLICATE KEY UPDATE recurso=VALUES(recurso)",
        "INSERT INTO amb_recursos_agenda (id_empresa,recurso) VALUES (?,'categoria:medicamentos') ON CONFLICT (id_empresa,recurso) DO UPDATE SET recurso=EXCLUDED.recurso"),(empresa,))?;
    let previo: Option<(u64, bool)> = db.exec_first(
        "SELECT id,activo FROM inv_productos WHERE id_empresa=? AND id_vademecum=? FOR UPDATE",
        (empresa, id),
    )?;
    let producto = match previo {
        Some((id, true)) => id,
        Some((_, false)) => {
            return Err(Error::Campo(
                "amb_medicamento",
                "El producto vinculado está inactivo en tu empresa.",
            ));
        }
        None => {
            let categoria: Option<(u64, String, bool)> = db.exec_first(
                "SELECT id,nombre,activo FROM inv_categorias WHERE id_empresa=?
                AND UPPER(nombre)='MEDICAMENTOS' ORDER BY id LIMIT 1 FOR UPDATE",
                (empresa,),
            )?;
            let (categoria, nombre_categoria) = match categoria {
                Some((id, nombre, true)) => (id, nombre),
                Some((_, _, false)) => {
                    return Err(Error::Campo(
                        "amb_medicamento",
                        "Activa la categoría MEDICAMENTOS en Inventarios.",
                    ));
                }
                None => {
                    let plantilla: Option<u64> = db.exec_first(
                        "SELECT id FROM inv_plantillas_contables WHERE id_empresa=? AND activo
                        AND UPPER(nombre)='MEDICAMENTOS' ORDER BY id LIMIT 1",
                        (empresa,),
                    )?;
                    (insertar_id(db,&format!("INSERT INTO inv_categorias (id_empresa,codigo,nombre,id_plantilla_contable,created_at,updated_at)
                        VALUES (?,'MEDICAMENTOS','MEDICAMENTOS',?,{marca},{marca})"),(empresa,plantilla))?,"MEDICAMENTOS".into())
                }
            };
            let etiqueta = format!("{fuente} {referencia}");
            let descripcion: String = [
                composicion.as_str(),
                presentacion.as_str(),
                etiqueta.as_str(),
            ]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
            .chars()
            .take(500)
            .collect();
            insertar_id(db,&format!("INSERT INTO inv_productos (id_empresa,id_vademecum,id_categoria,categoria,codigo,nombre,descripcion,
                unidad,tipo_producto,id_usuario_creacion,created_at,updated_at) VALUES (?,?,?,?,?,?,?,'Unidad','producto',?,{marca},{marca})"),
                (empresa,id,categoria,nombre_categoria,format!("MED-{fuente}-{referencia}"),nombre.chars().take(160).collect::<String>(),descripcion,actor))?
        }
    };
    Ok(
        json!({"nombre":nombre,"referencia":format!("{fuente} {referencia}"),"producto":producto,
        "presentacion":presentacion,"composicion":composicion,"concentracion":concentracion,"generico":generico,
        "comercial":comercial,"laboratorio":laboratorio,"forma":forma,"via":via,"atc":atc}),
    )
}

pub(super) fn retirar(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    turno: u64,
    id: u64,
    actor: u64,
    administrador: bool,
) -> Result<(), Error> {
    db.escritura(|db| {
        let turno_estado=bloquear_turno(db,empresa,turno,actor,administrador)?;
        if !super::registro::permitido("receta",&turno_estado) {
            return Err(Error::Campo("receta","Solo puedes retirar medicamentos durante la atención."));
        }
        let (tipo,contenido):(String,String)=db.exec_first("SELECT tipo,contenido FROM amb_registros WHERE id=? AND id_turno=?
            AND (id_usuario=? OR ?) AND tipo IN ('receta','receta_eliminada') FOR UPDATE",(id,turno,actor,administrador))?
            .ok_or(Error::NoEncontrado)?;
        if tipo=="receta_eliminada" {return Ok(());}
        if crate::modulos::panel::infraestructura::existe(db,super::dispensacion::TABLA,None)?
            && db.exec_first::<u64,_>("SELECT id FROM hosp_dispensaciones WHERE id_registro=?",(id,))?.is_some() {
            return Err(Error::Campo("receta","Farmacia ya entregó este medicamento. Conserva la prescripción en el historial."));
        }
        let mut contenido=cifrado.abrir(&contenido).map_err(|_|Error::Cifrado)?;
        let ahora=db.sql("DATE_FORMAT(UTC_TIMESTAMP(),'%Y-%m-%dT%H:%i:%s+00:00')","to_char(CURRENT_TIMESTAMP AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS') || '+00:00'");
        let fecha:String=db.exec_first(format!("SELECT {ahora}"),())?.ok_or(Error::Base)?;
        let mapa=contenido.as_object_mut().ok_or(Error::Cifrado)?;
        mapa.insert("eliminacion".into(),json!({"id_usuario":actor,"fecha":fecha}));
        let contenido=cifrado.sellar_valor(&contenido).map_err(|_|Error::Cifrado)?;
        db.exec_drop("UPDATE amb_registros SET tipo='receta_eliminada',incompleto=TRUE,contenido=? WHERE id=? AND id_turno=?",
            (contenido,id,turno))?;
        Ok(())
    })
}

pub(super) fn detalle_pauta(html: &mut String, datos: &Value) {
    let texto = |campo| datos[campo].as_str().unwrap_or_default();
    if texto("amb_cantidad").is_empty() {
        return;
    }
    html.push_str(r#"<dl class="amb-record-body">"#);
    for (etiqueta, valor) in administracion(datos) {
        campo_receta(html, etiqueta, &valor);
    }
    campo_receta(
        html,
        "Cantidad a dispensar",
        &cantidad_con_unidad(datos, "amb_cantidad", "amb_unidad_cantidad"),
    );
    campo_receta(html, "Cantidad en letras", texto("amb_cantidad_letras"));
    html.push_str("</dl>");
}

pub(super) fn cantidad_con_unidad(datos: &Value, campo: &str, campo_unidad: &str) -> String {
    let cantidad = datos[campo].as_str().unwrap_or_default();
    if cantidad.is_empty() {
        return String::new();
    }
    let unidad = UNIDADES
        .iter()
        .find(|(codigo, _)| Some(*codigo) == datos[campo_unidad].as_str())
        .map_or_else(String::new, |(_, etiqueta)| etiqueta.to_lowercase());
    [cantidad, unidad.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn administracion(datos: &Value) -> [(&'static str, String); 4] {
    let texto = |campo| datos[campo].as_str().unwrap_or_default();
    let frecuencia = if !texto("amb_frecuencia").is_empty() {
        texto("amb_frecuencia").to_owned()
    } else if !texto("amb_intervalo_horas").is_empty() {
        format!("Cada {} horas", texto("amb_intervalo_horas"))
    } else {
        String::new()
    };
    let duracion = match texto("amb_duracion_dias") {
        "" => String::new(),
        "1" => "1 día".into(),
        dias => format!("{dias} días"),
    };
    [
        (
            "Dosis por toma",
            cantidad_con_unidad(datos, "amb_dosis", "amb_unidad_dosis"),
        ),
        ("Vía", texto("amb_via").to_owned()),
        ("Frecuencia", frecuencia),
        ("Duración", duracion),
    ]
}

pub(super) fn campo_receta(html: &mut String, etiqueta: &str, valor: &str) {
    if !valor.is_empty() {
        write!(html, "<div><dt>{etiqueta}</dt><dd>{}</dd></div>", e(valor)).unwrap();
    }
}

pub(super) fn imprimir(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    turno: u64,
) -> Result<Response, Error> {
    let visita = db.sql(
        "DATE_FORMAT(t.inicio,'%d/%m/%Y')",
        "TO_CHAR(t.inicio, 'DD/MM/YYYY')",
    );
    type Encabezado = (
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let (paciente, documento, empresa_nombre, estado, visita, direccion, telefono, correo, mime, logo): Encabezado = db.exec_first(format!(
        "SELECT TRIM(CONCAT_WS(' ',p.nombre,p.apellido)),p.identificacion,COALESCE(NULLIF(em.nombre_comercial,''),em.razon_social),
        t.estado,{visita},em.direccion,em.telefono,em.email,identidad.logo_mime,identidad.logo
        FROM amb_turnos t JOIN erp_empresas em ON em.id=t.id_empresa JOIN amb_pacientes ap ON ap.id=t.id_paciente AND ap.id_empresa=t.id_empresa
        JOIN personas p ON p.id=ap.id_persona LEFT JOIN erp_identidad_empresas identidad ON identidad.id_empresa=em.id
        WHERE t.id_empresa=? AND t.id=?"),(empresa,turno))?.ok_or(Error::NoEncontrado)?;
    let fecha = db.sql(
        "DATE_FORMAT(r.created_at - INTERVAL 5 HOUR,'%d/%m/%Y')",
        "TO_CHAR(r.created_at - INTERVAL '5 hours','DD/MM/YYYY')",
    );
    let filas:Vec<(u64,String,String,String)>=db.exec(format!("SELECT r.id_usuario,u.name,{fecha},r.contenido
        FROM amb_registros r JOIN users u ON u.id=r.id_usuario WHERE r.id_turno=? AND r.tipo='receta' AND NOT r.incompleto
        ORDER BY r.id_usuario,r.id"),(turno,))?;
    if filas.is_empty() {
        return Err(Error::NoEncontrado);
    }
    let aviso = if estado == "atendido" {
        ""
    } else {
        r#"<p class="receta-aviso">Vista previa · Atención en curso</p>"#
    };
    let edad = super::persistencia::DatosClinicos(db)
        .identidad_clinica(empresa, turno)?
        .and_then(|identidad| identidad.meses_edad)
        .map_or_else(
            || "Sin registrar".into(),
            |meses| {
                let anios = meses / 12;
                if anios < 5 {
                    format!("{anios} años, {} meses", meses % 12)
                } else {
                    format!("{anios} años")
                }
            },
        );
    let mut html = format!(
        r#"<!doctype html><html lang="es"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
        <meta name="referrer" content="no-referrer"><title>Receta ambulatoria · Turno {turno}</title>
        <link rel="stylesheet" href="/receta-impresion.css?v=2"><script defer src="/ambulatorio-nativo.js"></script></head><body>
        <nav class="receta-toolbar" aria-label="Acciones de impresión">
        <a href="/ambulatorio/turnos/{turno}?panel=recetas#panel-clinico">Volver a recetas</a>
        <button type="button" data-imprimir-receta>Imprimir / Guardar como PDF</button></nav>
        <main class="receta-hoja" aria-label="Receta ambulatoria">"#
    );
    let logo = crate::modulos::configuracion::empresas::url_logo(mime.as_deref(), logo.as_deref());
    let logo_html = |clase| {
        logo.as_ref().map_or_else(String::new, |url| {
            format!(r#"<img class="{clase}" src="{}" alt="">"#, e(url))
        })
    };
    let mut cabecera = format!(
        r#"<header class="receta-encabezado">
        {}<p class="receta-empresa">{}</p></header>{aviso}
        <dl class="receta-datos" aria-label="Datos del paciente">"#,
        logo_html("receta-logo"),
        e(&empresa_nombre)
    );
    campo_receta(&mut cabecera, "Fecha de atención", &visita);
    campo_receta(&mut cabecera, "Turno", &turno.to_string());
    campo_receta(&mut cabecera, "Paciente", &paciente);
    campo_receta(&mut cabecera, "Identificación", &documento);
    campo_receta(&mut cabecera, "Edad", &edad);
    let alergias = super::registro::resumen_alergias(
        &mut super::persistencia::DatosClinicos(db),
        cifrado,
        empresa,
        turno,
    )?;
    let consulta:Option<String>=db.exec_first("SELECT contenido FROM amb_registros WHERE id_turno=? AND tipo='consulta' AND NOT incompleto ORDER BY id DESC LIMIT 1",(turno,))?;
    let abrir = |contenido: Option<String>| {
        contenido
            .map(|texto| cifrado.abrir(&texto).map_err(|_| Error::Cifrado))
            .transpose()
            .map(Option::unwrap_or_default)
    };
    let nota = abrir(consulta)?;
    let codigos = super::consulta::lista_codigos(&nota);
    let diagnostico = nota["amb_diagnostico"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("Sin registrar");
    let complemento = if codigos.is_empty() {
        String::new()
    } else {
        format!(" ({})", codigos.join(", "))
    };
    campo_receta(
        &mut cabecera,
        "Diagnóstico",
        &format!("{diagnostico}{complemento}"),
    );
    if let Some((_, tipo)) = super::consulta::TIPOS_DIAGNOSTICO
        .iter()
        .find(|(clave, _)| nota["amb_tipo_diagnostico"].as_str() == Some(clave))
    {
        campo_receta(&mut cabecera, "Tipo de diagnóstico", tipo);
    }
    let resumen_alergias = if alergias.is_empty() {
        "Sin información registrada".into()
    } else {
        alergias.join(" · ")
    };
    campo_receta(&mut cabecera, "Alergias", &resumen_alergias);
    cabecera.push_str("</dl>");
    let [mut dispensacion, mut indicaciones] = ["Rp:", "Prescripción:"].map(|titulo| {
        format!(
            r#"<article class="receta-mitad">{marca}{cabecera}<h1>{titulo}</h1>"#,
            marca = logo_html("receta-marca-agua")
        )
    });
    const FIRMA: &str = r#"</ol><footer class="receta-firma"><span>Ciudad y fecha de prescripción</span><span>Vigencia</span>
        <span>Registro profesional ACESS</span><span>Firma y sello del prescriptor</span></footer></section>"#;
    let mut anterior = None;
    for (autor, nombre, fecha, contenido) in filas {
        let datos = cifrado.abrir(&contenido).map_err(|_| Error::Cifrado)?;
        if anterior != Some(autor) {
            for mitad in [&mut dispensacion, &mut indicaciones] {
                if anterior.is_some() {
                    mitad.push_str(FIRMA);
                }
                write!(mitad, r#"<section class="receta-prescripcion"><h2>Prescriptor · {}</h2><ol class="receta-medicamentos">"#, e(&nombre)).unwrap();
            }
            anterior = Some(autor);
        }
        let ficha = &datos["medicamento"];
        let nombre = ficha["generico"]
            .as_str()
            .filter(|v| !v.is_empty())
            .or_else(|| datos["amb_titulo"].as_str())
            .unwrap_or("Medicamento");
        let mut presentacion = Vec::new();
        for campo in ["concentracion", "forma", "presentacion"] {
            if let Some(valor) = ficha[campo].as_str().filter(|s| !s.is_empty())
                && !presentacion.contains(&valor)
            {
                presentacion.push(valor);
            }
        }
        let presentacion = presentacion.join(" · ");
        for mitad in [&mut dispensacion, &mut indicaciones] {
            write!(mitad, "<li><h3>{}</h3>", e(nombre)).unwrap();
            if !presentacion.is_empty() {
                write!(
                    mitad,
                    r#"<p class="receta-presentacion">{}</p>"#,
                    e(&presentacion)
                )
                .unwrap();
            }
        }
        let cantidad = cantidad_con_unidad(&datos, "amb_cantidad", "amb_unidad_cantidad");
        if !cantidad.is_empty() {
            let letras = datos["amb_cantidad_letras"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map_or_else(String::new, |s| format!(" ({})", e(s)));
            write!(dispensacion, r#"<p class="receta-cantidad"><strong>Cantidad a dispensar</strong> {}{letras}</p>"#, e(&cantidad)).unwrap();
        }
        let campos = administracion(&datos);
        if campos.iter().any(|(_, valor)| !valor.is_empty()) {
            indicaciones.push_str(r#"<dl class="receta-pauta">"#);
            for (etiqueta, valor) in campos {
                campo_receta(&mut indicaciones, etiqueta, &valor);
            }
            indicaciones.push_str("</dl>");
        }
        if let Some(texto) = datos["amb_detalle"].as_str().filter(|t| !t.is_empty()) {
            write!(indicaciones, r#"<p class="receta-indicaciones"><strong>Indicaciones adicionales</strong><br>{}</p>"#, e(texto)).unwrap();
            if cantidad.is_empty() {
                write!(
                    dispensacion,
                    r#"<p class="receta-indicaciones">{}</p>"#,
                    e(texto)
                )
                .unwrap();
            }
        }
        for mitad in [&mut dispensacion, &mut indicaciones] {
            write!(mitad, "<small>Registrado el {}</small></li>", e(&fecha)).unwrap();
        }
    }
    let contacto = [direccion.as_deref(), telefono.as_deref(), correo.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    for mitad in [dispensacion, indicaciones] {
        html.push_str(&mitad);
        html.push_str(FIRMA);
        if !contacto.is_empty() {
            write!(
                html,
                r#"<footer class="receta-contacto">{}</footer>"#,
                e(&contacto)
            )
            .unwrap();
        }
        html.push_str("</article>");
    }
    html.push_str("</main></body></html>");
    Ok((
        [
            ("cache-control", "private, no-store"),
            ("x-robots-tag", "noindex, nofollow"),
        ],
        Html(html),
    )
        .into_response())
}
