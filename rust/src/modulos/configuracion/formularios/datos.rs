use std::collections::HashSet;

use serde_json::{Map, Value, json};

use crate::{
    modulos::clinica::{ErrorCatalogo, asignar_especialidad, guardar_catalogo_formulario, profesionales},
    persistencia::{Conexion, Consulta},
};

use super::super::administracion::{Error, Sesion};

pub(super) const CATALOGOS: &[(&str, &str)] = &[
    ("especialidad", "Especialidades de Ambulatorio"),
    ("consultorio", "Consultorios y quirófanos"),
    ("seguro", "Seguros y convenios"),
];

pub(super) const NOMBRE: &str = "especialidades.nombre";
pub(super) const REGISTRO: &str = "especialidades.registro";
const QUIROFANO: &str = "espacios.quirofano";
pub(super) const PROFESIONAL: &str = "profesionales.registro";
pub(super) const ESPECIALIDAD: &str = "profesionales.especialidad";
const CATALOGO: &str = "amb_catalogos_agenda";
const PROFESIONALES: &str = "users";
const PRODUCTOS: &str = "inv_productos";
const PRODUCTO: &str = "productos.registro";
const CODIGO: &str = "productos.codigo";
const PRODUCTO_NOMBRE: &str = "productos.nombre";
const PRODUCTO_UNIDAD: &str = "productos.unidad";
const PRODUCTO_CATEGORIA: &str = "productos.categoria";
const PRODUCTO_DESCRIPCION: &str = "productos.descripcion";

pub(super) struct Vinculo {
    pub alias: &'static str,
    pub columna: &'static str,
    pub etiqueta: &'static str,
    pub control: &'static str,
}

pub(super) const VINCULOS: &[Vinculo] = &[
    Vinculo { alias: NOMBRE, columna: "nombre", etiqueta: "Nombre", control: "texto" },
    Vinculo { alias: REGISTRO, columna: "id", etiqueta: "Registro a modificar", control: "opciones" },
    Vinculo { alias: QUIROFANO, columna: "es_quirofano", etiqueta: "Es quirófano", control: "check" },
    Vinculo { alias: PROFESIONAL, columna: "id", etiqueta: "Profesional a modificar", control: "opciones" },
    Vinculo { alias: ESPECIALIDAD, columna: "id_especialidad_ambulatoria", etiqueta: "Especialidad asignada", control: "opciones" },
    Vinculo { alias: PRODUCTO, columna: "id", etiqueta: "Producto a modificar", control: "opciones" },
    Vinculo { alias: CODIGO, columna: "codigo", etiqueta: "Código del producto", control: "texto" },
    Vinculo { alias: PRODUCTO_NOMBRE, columna: "nombre", etiqueta: "Nombre del producto", control: "texto" },
    Vinculo { alias: PRODUCTO_UNIDAD, columna: "id_unidad", etiqueta: "Unidad de medida", control: "opciones" },
    Vinculo { alias: PRODUCTO_CATEGORIA, columna: "id_categoria", etiqueta: "Categoría del producto", control: "opciones" },
    Vinculo { alias: PRODUCTO_DESCRIPCION, columna: "descripcion", etiqueta: "Descripción del producto", control: "parrafo" },
];

pub(super) struct Operacion {
    pub id: &'static str,
    pub etiqueta: &'static str,
    pub tabla: &'static str,
    pub categoria: &'static str,
    pub requeridos: &'static [&'static str],
    pub opcionales: &'static [&'static str],
    pub modificar: bool,
}

impl Operacion {
    pub fn permite(&self, alias: &str) -> bool {
        self.requeridos.contains(&alias) || self.opcionales.contains(&alias)
    }

    pub fn permitida(&self, sesion: &Sesion) -> bool {
        let opcion = if self.tabla == PRODUCTOS { "inventarios.productos.index" } else { "configuracion.catalogos-ambulatorio.index" };
        let permiso = if self.modificar { "actualizar" } else { "escribir" };
        sesion.cuenta.permiso(opcion, "leer") && sesion.cuenta.permiso(opcion, permiso)
            && (self.tabla != PROFESIONALES || (sesion.cuenta.usuario.administrador
                && sesion.cuenta.permiso(opcion, "escribir")))
    }
}

const fn catalogo(id: &'static str, etiqueta: &'static str, categoria: &'static str, modificar: bool, tipo_espacio: bool) -> Operacion {
    Operacion { id, etiqueta, tabla: CATALOGO, categoria, modificar,
        requeridos: if modificar { &[REGISTRO, NOMBRE] } else { &[NOMBRE] },
        opcionales: if tipo_espacio { &[QUIROFANO] } else { &[] },
    }
}

pub(super) const OPERACIONES: &[Operacion] = &[
    catalogo("crear_especialidad", "Agregar especialidad", "especialidad", false, false),
    catalogo("editar_especialidad", "Modificar especialidad", "especialidad", true, false),
    catalogo("crear_espacio", "Agregar consultorio o quirófano", "consultorio", false, true),
    catalogo("editar_espacio", "Modificar consultorio o quirófano", "consultorio", true, true),
    catalogo("crear_seguro", "Agregar seguro o convenio", "seguro", false, false),
    catalogo("editar_seguro", "Modificar seguro o convenio", "seguro", true, false),
    Operacion { id: "asignar_especialidad", etiqueta: "Asignar especialidad", tabla: PROFESIONALES,
        categoria: "", modificar: true, requeridos: &[PROFESIONAL, ESPECIALIDAD], opcionales: &[] },
    Operacion { id: "crear_producto", etiqueta: "Crear producto", tabla: PRODUCTOS, categoria: "producto",
        modificar: false, requeridos: &[CODIGO, PRODUCTO_NOMBRE, PRODUCTO_UNIDAD], opcionales: &[PRODUCTO_CATEGORIA, PRODUCTO_DESCRIPCION] },
    Operacion { id: "editar_producto", etiqueta: "Actualizar producto", tabla: PRODUCTOS, categoria: "producto",
        modificar: true, requeridos: &[PRODUCTO], opcionales: &[PRODUCTO_NOMBRE, PRODUCTO_UNIDAD, PRODUCTO_CATEGORIA, PRODUCTO_DESCRIPCION] },
];

pub(super) fn destino(id: &str) -> Option<&'static Operacion> {
    OPERACIONES.iter().find(|op| op.id == id)
}

pub(super) fn origen(id: &str, vinculo: &str) -> Option<&'static str> {
    match vinculo {
        REGISTRO => destino(id).map(|op| op.categoria).filter(|categoria| !categoria.is_empty()),
        PROFESIONAL => Some("profesional"),
        ESPECIALIDAD => Some("especialidad"),
        PRODUCTO => Some("producto"),
        PRODUCTO_UNIDAD => Some("unidad_inventario"),
        PRODUCTO_CATEGORIA => Some("categoria_inventario"),
        _ => None,
    }
}

fn error_destino(mensaje: &str) -> Error {
    Error::CampoDetallado("vinculo".into(), mensaje.into())
}

pub(super) fn validar_operacion(operacion: &str, campos: &[Value]) -> Result<(), Error> {
    let mut usados = HashSet::new();
    let destino = destino(operacion);
    if !operacion.is_empty() && destino.is_none() {
        return Err(error_destino("Selecciona un destino disponible para el formulario."));
    }
    for alias in campos.iter().filter_map(|campo| campo["vinculo"].as_str()) {
        if !destino.is_some_and(|op| op.permite(alias)) || !usados.insert(alias) {
            return Err(error_destino("Vincula cada columna una sola vez y usa los campos de la operación seleccionada."));
        }
    }
    Ok(())
}

pub(super) fn validar_vinculos_completos(campos: &[Value]) -> Result<(), Error> {
    let operacion = operacion(campos);
    validar_operacion(operacion, campos)?;
    let Some(destino) = destino(operacion) else {
        return Ok(());
    };
    let faltantes: Vec<_> = destino.requeridos.iter()
        .filter(|alias| !campos.iter().any(|campo| campo["vinculo"].as_str() == Some(**alias)))
        .filter_map(|alias| VINCULOS.iter().find(|vinculo| vinculo.alias == *alias).map(|vinculo| vinculo.etiqueta))
        .collect();
    if !faltantes.is_empty() {
        return Err(error_destino(&format!("Falta vincular {}. Completa los vínculos en el diseñador.", faltantes.join(", "))));
    }
    Ok(())
}

pub(super) fn autorizar(campos: &[Value], sesion: &Sesion) -> Result<(), Error> {
    let id = operacion(campos);
    if !id.is_empty() && !destino(id).is_some_and(|destino| destino.permitida(sesion)) {
        return Err(Error::Estado(axum::http::StatusCode::FORBIDDEN));
    }
    super::consultas::autorizar(campos, sesion)
}

pub(super) fn operacion(campos: &[Value]) -> &str {
    campos.first().and_then(|campo| campo["lienzo"]["operacion"].as_str()).unwrap_or("")
}

pub(super) fn validar_destino(campos: &[Value], respuestas: &Value) -> Result<(), Error> {
    validar_vinculos_completos(campos)?;
    let Some(destino) = destino(operacion(campos)) else { return Ok(()) };
    if destino.tabla == CATALOGO {
        let nombre = valor_vinculado(campos, respuestas, NOMBRE).unwrap_or("");
        let maximo = if destino.categoria == "consultorio" { 80 } else { 100 };
        if nombre.is_empty() || nombre.chars().count() > maximo || nombre.chars().any(char::is_control) {
            return Err(error_destino(&format!("Escribe un nombre válido de hasta {maximo} caracteres.")));
        }
    }
    Ok(())
}

pub(super) fn escribir_destino(
    db: &mut Conexion, sesion: &Sesion, campos: &[Value], respuestas: &Value,
) -> Result<(), Error> {
    let Some(destino) = destino(operacion(campos)) else { return Ok(()) };
    autorizar(campos, sesion)?;
    validar_destino(campos, respuestas)?;
    let id = |alias| valor_vinculado(campos, respuestas, alias)
        .and_then(|valor| valor.parse::<u64>().ok()).filter(|id| *id > 0)
        .ok_or_else(|| error_destino("Selecciona un registro de la empresa activa."));
    if destino.tabla == PRODUCTOS {
        let registro = destino.modificar.then(|| id(PRODUCTO)).transpose()?;
        let mut producto = Map::new();
        for (alias, clave) in [(CODIGO,"codigo"), (PRODUCTO_NOMBRE,"nombre"), (PRODUCTO_UNIDAD,"id_unidad"),
            (PRODUCTO_CATEGORIA,"id_categoria"), (PRODUCTO_DESCRIPCION,"descripcion")] {
            if let Some(valor) = valor_vinculado(campos, respuestas, alias) {
                producto.insert(clave.into(), json!(valor));
            }
        }
        return crate::modulos::inventarios::productos::guardar_vinculado(db, sesion.empresa,
            sesion.cuenta.usuario.id, registro, &Value::Object(producto));
    }
    let resultado = if destino.tabla == PROFESIONALES {
        asignar_especialidad(db, sesion.empresa, id(PROFESIONAL)?, Some(id(ESPECIALIDAD)?))
    } else {
        let registro = if destino.modificar { Some(id(REGISTRO)?) } else { None };
        let nombre = valor_vinculado(campos, respuestas, NOMBRE).ok_or(Error::Base)?;
        let quirofano = valor_vinculado(campos, respuestas, QUIROFANO).map(|valor| valor == "1");
        guardar_catalogo_formulario(db, sesion.empresa, destino.categoria, registro, nombre, quirofano)
    };
    resultado.map_err(|error| match error {
        ErrorCatalogo::Campo(mensaje) => error_destino(mensaje),
        ErrorCatalogo::Base => Error::Base,
    })
}

fn valor_vinculado<'a>(campos: &[Value], respuestas: &'a Value, clave: &str) -> Option<&'a str> {
    let indice = campos.iter().position(|campo| campo["vinculo"] == clave)?;
    respuestas[indice].as_str()
}

pub(super) fn clave_valida(clave: &str) -> bool {
    clave.len() <= 48
        && clave.bytes().next().is_some_and(|c| c.is_ascii_lowercase())
        && clave.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

pub(super) fn longitud_mascara(campo: &Value) -> Option<usize> {
    match campo["mascara_captura"].as_str() {
        Some("identificacion") => Some(10),
        Some("ruc") => Some(13),
        _ => None,
    }
}

pub(super) fn cargar_catalogos(
    db: &mut Conexion,
    sesion: &Sesion,
    campos: &mut [Value],
) -> Result<(), Error> {
    for campo in campos.iter_mut() {
        if let Some(consulta) = campo.get("consulta_sql") {
            if super::consultas::remoto(campo) { continue; }
            let (opciones, filas) = super::consultas::opciones(db, sesion, consulta)?;
            campo["filas_consulta"] = filas;
            incorporar_opciones(campo, opciones);
        }
    }
    if !campos.iter().any(|campo| campo["origen"].is_string()) {
        return Ok(());
    }
    let empresa = sesion.empresa;
    for (origen, tabla) in [("producto", PRODUCTOS), ("unidad_inventario", "inv_unidades"), ("categoria_inventario", "inv_categorias")] {
        if !campos.iter().any(|campo| campo["origen"] == origen) { continue; }
        let filas: Vec<(u64, String)> = db.exec(format!("SELECT id,CONCAT(codigo,' · ',nombre) FROM {tabla}
            WHERE id_empresa=? AND activo=TRUE ORDER BY nombre,id"), (empresa,))?;
        let opciones: Vec<_> = filas.into_iter().map(|(id, etiqueta)| (id.to_string(), etiqueta)).collect();
        for campo in campos.iter_mut().filter(|campo| campo["origen"] == origen) {
            incorporar_opciones(campo, opciones.clone());
        }
    }
    if !campos.iter().any(|campo| matches!(campo["origen"].as_str(), Some("especialidad" | "consultorio" | "seguro" | "profesional"))) {
        return Ok(());
    }
    let filas: Vec<(u64, String, String)> = db.exec(
        "SELECT id, campo, nombre FROM amb_catalogos_agenda
         WHERE id_empresa = ? AND campo IN ('especialidad','consultorio','seguro')
         ORDER BY nombre, id",
        (empresa,),
    )?;
    let profesionales = if campos.iter().any(|campo| campo["origen"] == "profesional") {
        profesionales(db, empresa, "%%")?
    } else { Vec::new() };
    for campo in campos {
        let Some(origen @ ("especialidad" | "consultorio" | "seguro" | "profesional")) = campo["origen"].as_str() else { continue };
        let opciones: Vec<_> = if origen == "profesional" {
            profesionales.iter().map(|(id, nombre)| (id.to_string(), nombre.clone())).collect()
        } else {
            filas.iter().filter(|(_, tipo, _)| tipo == origen)
                .map(|(id, _, nombre)| (id.to_string(), nombre.clone())).collect()
        };
        incorporar_opciones(campo, opciones);
    }
    Ok(())
}

pub(super) fn incorporar_opciones(campo: &mut Value, opciones: Vec<(String, String)>) {
    campo["opciones"] = json!(opciones.iter().map(|(id, _)| id).collect::<Vec<_>>());
    campo["etiquetas_catalogo"] = Value::Object(opciones.into_iter().map(|(id, nombre)| (id, json!(nombre))).collect());
}

pub(super) fn vincular(campos: &[Value], respuestas: Value) -> Value {
    let mut datos = Map::new();
    let mut etiquetas = Map::new();
    for (indice, campo) in campos.iter().enumerate() {
        if let Some(clave) = campo["clave_dato"].as_str() {
            datos.insert(clave.to_owned(), respuestas[indice].clone());
        }
        if let Some(etiqueta) = respuestas[indice].as_str()
            .and_then(|valor| campo["etiquetas_catalogo"].get(valor))
        {
            etiquetas.insert(indice.to_string(), etiqueta.clone());
        }
    }
    if datos.is_empty() && etiquetas.is_empty() {
        respuestas
    } else {
        json!({"valores": respuestas, "datos": datos, "etiquetas": etiquetas})
    }
}

pub(super) fn respuesta_visible(contenido: &Value, indice: usize, campo: &Value) -> String {
    let clave = indice.to_string();
    let valores = contenido.get("valores").unwrap_or(contenido);
    let Some(valor) = valores.get(indice).or_else(|| valores.get(&clave)).and_then(Value::as_str)
        .filter(|valor| !valor.is_empty()) else {
        return "Sin respuesta".into();
    };
    match campo["mascara_historial"].as_str() {
        Some("oculto") => return "••••".into(),
        Some("ultimos4") => {
            let caracteres = valor.chars().count();
            return if caracteres > 4 {
                format!("••••{}", valor.chars().skip(caracteres - 4).collect::<String>())
            } else {
                "••••".into()
            };
        }
        _ => {}
    }
    match (campo["control"].as_str(), valor) {
        (Some("check"), "1") => "Sí".into(),
        (Some("check"), "0") => "No".into(),
        _ => contenido["etiquetas"][clave].as_str().unwrap_or(valor).to_owned(),
    }
}
