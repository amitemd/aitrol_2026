use std::{collections::BTreeMap, fmt::Write};

use axum::http::StatusCode;
use serde_json::{Map, Value, json};

use crate::{
    modulos::panel::{infraestructura::Cuenta, presentacion::ESTILOS_BASE},
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::{Error, Sesion, consultas};

pub(in crate::modulos) const RECURSOS: &str = concat!(
    r#"<link rel="stylesheet" href="/formularios-lienzo.css?v=11">"#,
    r#"<script src="/formularios-dinamicos.js?v=7" defer></script>"#,
);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::modulos) enum Base {
    Compra,
    Venta,
    OrdenCompra,
    RetencionCompra,
    RetencionVenta,
}

impl Base {
    pub(super) const ACTIVAS: &[Self] = &[
        Self::Compra,
        Self::OrdenCompra,
        Self::RetencionCompra,
        Self::Venta,
        Self::RetencionVenta,
    ];

    pub(super) fn desde(clave: &str) -> Option<Self> {
        Self::ACTIVAS
            .iter()
            .copied()
            .find(|base| base.clave() == clave)
    }

    pub(super) fn clave(self) -> &'static str {
        match self {
            Self::Compra => "compra",
            Self::Venta => "venta",
            Self::OrdenCompra => "orden-compra",
            Self::RetencionCompra => "retencion-compra",
            Self::RetencionVenta => "retencion-venta",
        }
    }

    pub(super) fn ruta(self) -> Option<&'static str> {
        crate::modulos::panel::ruta_nativa(&format!("{}.create", self.permiso().trim_end_matches(".index")))
    }

    pub(super) fn titulo(self) -> &'static str {
        match self {
            Self::Compra => "Compras · Nueva compra",
            Self::Venta => "Ventas · Nueva factura",
            Self::OrdenCompra => "Compras · Nueva orden de compra",
            Self::RetencionCompra => "Compras · Nueva retención",
            Self::RetencionVenta => "Ventas · Registrar retención recibida",
        }
    }

    pub(super) fn permiso(self) -> &'static str {
        match self {
            Self::Compra => "compras.documentos.index",
            Self::Venta => "ventas.documentos.index",
            Self::OrdenCompra => "compras.ordenes-compra.index",
            Self::RetencionCompra => "compras.retenciones.index",
            Self::RetencionVenta => "ventas.retenciones.index",
        }
    }

    pub(super) fn plantilla(self) -> Value {
        let componentes = match self {
            Self::Compra => {
                json!([{"tipo":"texto","etiqueta":"Orden de compra del cliente","clave_dato":"orden_cliente","ancho":4,"zona":"cabecera"}])
            }
            _ => json!([]),
        };
        json!({"base":self.clave(),"ancho":1080,"alto":240,"elementos":componentes})
    }

    pub(super) fn zonas(self) -> [(&'static str, &'static str); 4] {
        let (cabecera, lineas, pie) = match self {
            Self::Compra => (
                "Datos del comprobante",
                "Productos y servicios",
                "Pago y observación",
            ),
            Self::Venta => (
                "Cliente y comprobante",
                "Productos y servicios",
                "Pago y observación",
            ),
            Self::OrdenCompra => (
                "Proveedor y datos de la orden",
                "Productos y servicios",
                "Observación",
            ),
            Self::RetencionCompra => (
                "Sustento tributario",
                "Conceptos de retención",
                "Observación",
            ),
            Self::RetencionVenta => (
                "Factura de origen y retención",
                "Conceptos de retención",
                "Antes de registrar",
            ),
        };
        [
            ("cabecera", cabecera),
            ("lineas", lineas),
            ("pie", pie),
            ("adicional", "Datos adicionales"),
        ]
    }

    pub(super) fn vista_previa(self, hoy: &str, periodo: u16, lienzo: &Value, cuenta: &Cuenta) -> String {
        use crate::modulos::comercial::{orden, vista};
        let campos = super::lienzo::guardar(&json!({"lienzo":lienzo})).ok();
        let extension = Secciones {
            revision: None,
            zonas: self.zonas().into_iter().map(|(clave, etiqueta)| {
                let bloque = campos.as_ref().and_then(Value::as_array).map_or_else(String::new,
                    |campos| super::lienzo::renderizar_extension(campos, "vista-original", clave));
                (clave, format!(
                    r#"<p class="small text-primary-emphasis border border-primary-subtle rounded p-2 mt-2 mb-0">{etiqueta} · Editar zona en el lienzo</p>{bloque}"#
                ))
            }).collect(),
        };
        let controles = match self {
            Self::Compra => vista::formulario_compra(hoy, periodo, vista::OpcionesFormularioCompra {
                puede_cotejar: cuenta.permiso("compras.ordenes-compra.index", "leer"),
                puede_editar_proveedor: cuenta.permiso("proveedores.lista", "actualizar"),
                puede_crear_proveedor: cuenta.permiso("proveedores.lista", "escribir"),
                puede_crear_producto: cuenta.permiso("inventarios.productos.index", "escribir"),
                puede_proyectos: cuenta.permiso("proyectos.index", "leer"),
                ..Default::default()
            }, &extension, &extension),
            Self::Venta => vista::formulario_venta(hoy, periodo, &[], &extension,
                cuenta.permiso("clientes.lista", "escribir"),cuenta.permiso("proyectos.index","leer")),
            Self::OrdenCompra => orden::formulario(hoy, periodo, &extension),
            Self::RetencionCompra => vista::formulario_retencion(hoy, periodo, None, &extension),
            Self::RetencionVenta => {
                vista::formulario_retencion_recibida(hoy, periodo, None, &extension)
            }
        };
        // Las líneas que el formulario crea al cargar también se muestran en la vista estática.
        let controles = if let Some((inicio, plantilla)) =
            controles.split_once("<template data-compra-plantilla>")
            && let Some((fila, fin)) = plantilla.split_once("</template>")
        {
            format!("{inicio}{fila}{fin}")
        } else {
            controles
        };
        format!(
            r#"<!doctype html><html lang="es" data-bs-theme="light"><head><meta charset="utf-8">
            <meta name="viewport" content="width=device-width, initial-scale=1">
            {ESTILOS_BASE}
            <link rel="stylesheet" href="/aitrol-brand.css"><link rel="stylesheet" href="/aitrol-shell.css">
            <link rel="stylesheet" href="/clientes.css"><link rel="stylesheet" href="/formularios-lienzo.css?v=11">
            </head><body class="aitrol-shell"><main class="p-2" inert>{controles}</main></body></html>"#
        )
    }
}

#[derive(Default)]
pub(in crate::modulos) struct Secciones {
    revision: Option<u64>,
    zonas: BTreeMap<&'static str, String>,
}

impl Secciones {
    pub(in crate::modulos) fn zona(&self, clave: &str) -> &str {
        self.zonas.get(clave).map_or("", String::as_str)
    }

    pub(in crate::modulos) fn al_final(&self) -> String {
        let contenido = self.zona("adicional");
        let mut html = if contenido.is_empty() {
            String::new()
        } else {
            format!(
                r#"<section class="ficha-bloque"><h2 class="h6 mb-3">Datos adicionales</h2>{contenido}</section>"#
            )
        };
        if let Some(revision) = self.revision {
            write!(
                html,
                r#"<input type="hidden" name="revision_campos" value="{revision}">"#
            )
            .unwrap();
        }
        html
    }

    pub(in crate::modulos) fn recursos(&self) -> &'static str {
        if self.revision.is_some() {
            RECURSOS
        } else {
            ""
        }
    }
}

pub(super) fn validar(
    base: Base,
    campos: &[Value],
    nodos: &[Value],
    diseno: &Value,
) -> Result<(), Error> {
    if diseno["menu"] == true
        || diseno["pagina"].as_str().is_some_and(|v| !v.is_empty())
        || diseno["operacion"].as_str().is_some_and(|v| !v.is_empty())
        || ["html", "css"]
            .into_iter()
            .any(|c| diseno["codigo"][c].as_str().is_some_and(|v| !v.is_empty()))
        || diseno["codigo"]["archivos"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
    {
        return Err(Error::Campo(
            "lienzo",
            "Los componentes de un formulario predeterminado se publican dentro del módulo original.",
        ));
    }
    let nodos = nodos.iter().chain(
        nodos
            .iter()
            .flat_map(|n| n["hijos"].as_array().into_iter().flatten()),
    );
    if nodos.clone().any(|n| n["tipo"] == "boton")
        || campos
            .iter()
            .any(|c| c["vinculo"].is_string() || c["origen"].is_string())
    {
        return Err(Error::Campo(
            "lienzo",
            "Usa campos adicionales, selectores, paneles y contenido. La acción de guardar pertenece al formulario original.",
        ));
    }
    if campos.iter().any(|c| c["clave_dato"].as_str().is_none()) {
        return Err(Error::Campo(
            "lienzo",
            "Asigna una clave para guardar a cada campo adicional.",
        ));
    }
    if base == Base::Compra
        && campos
            .iter()
            .any(|c| c["clave_dato"] == "orden_cliente" && c["tipo"] != "texto")
    {
        return Err(Error::Campo(
            "orden_cliente",
            "Configura Orden del cliente como campo de texto.",
        ));
    }
    Ok(())
}

pub(super) fn base_de(campos: &[Value]) -> Option<Base> {
    Base::desde(campos.first()?["lienzo"]["base"].as_str()?)
}

pub(super) fn solo_diseno(campos: &[Value]) -> bool {
    matches!(campos, [campo] if campo.get("tipo").is_none()) && base_de(campos).is_some()
}

pub(super) fn autorizar_diseno(campos: &[Value], sesion: &Sesion) -> Result<(), Error> {
    if base_de(campos).is_some_and(|base| !sesion.cuenta.permiso(base.permiso(), "actualizar")) {
        return Err(Error::Estado(StatusCode::FORBIDDEN));
    }
    Ok(())
}

pub(super) fn columna_base(db: &Conexion, alias: &str) -> String {
    if db.sql("maria", "pg") == "maria" {
        format!("JSON_UNQUOTE(JSON_EXTRACT({alias}.campos, '$[0].lienzo.base'))")
    } else {
        format!("CAST({alias}.campos AS JSON)->0->'lienzo'->>'base'")
    }
}

pub(super) fn id_borrador(
    db: &mut Conexion,
    empresa: u64,
    base: Base,
) -> Result<Option<u64>, Error> {
    let columna = columna_base(db, "f");
    Ok(db.exec_first(
        format!(
            "SELECT f.id FROM formularios_dinamicos f WHERE f.id_empresa=? AND {columna}=?
        ORDER BY f.id LIMIT 1"
        ),
        (empresa, base.clave()),
    )?)
}

pub(super) fn exclusion(db: &Conexion, alias: &str) -> String {
    format!(" AND COALESCE({},'')=''", columna_base(db, alias))
}

pub(super) struct Extension {
    revision: u64,
    campos: Vec<Value>,
}

impl Extension {
    pub(super) fn campo(&self, indice: usize, revision: u64) -> Result<&Value, Error> {
        if self.revision != revision {
            return Err(Error::Conflicto(
                "Vuelve a abrir el formulario. Se publicaron nuevos campos.",
            ));
        }
        self.campos
            .get(indice)
            .ok_or(Error::Estado(StatusCode::NOT_FOUND))
    }
}

pub(super) fn cargar(db: &mut Conexion, empresa: u64, base: Base) -> Result<Extension, Error> {
    let columna = columna_base(db, "v");
    let publicada: Option<(u64, String)> =
        if crate::modulos::panel::infraestructura::existe(db, "formularios_versiones", None)? {
            db.exec_first(
                format!(
                    "SELECT v.id,v.campos
        FROM formularios_versiones v JOIN formularios_dinamicos f ON f.id=v.id_formulario
        WHERE f.id_empresa=? AND {columna}=? ORDER BY v.id DESC LIMIT 1"
                ),
                (empresa, base.clave()),
            )?
        } else {
            None
        };
    if let Some((revision, campos)) = publicada {
        let campos = serde_json::from_str(&campos).map_err(|_| Error::Base)?;
        return Ok(Extension { revision, campos });
    }
    let campos = if base == Base::Compra {
        super::lienzo::guardar(&json!({"lienzo":base.plantilla()}))?
            .as_array()
            .cloned()
            .ok_or(Error::Base)?
    } else {
        Vec::new()
    };
    Ok(Extension {
        revision: 0,
        campos,
    })
}

pub(in crate::modulos) fn renderizar(
    db: &mut Conexion,
    empresa: u64,
    cuenta: &Cuenta,
    base: Base,
    instancia: &str,
) -> Result<Secciones, Error> {
    let Extension {
        revision,
        mut campos,
    } = cargar(db, empresa, base)?;
    if campos.is_empty() {
        return Ok(Secciones::default());
    }
    consultas::cargar_predefinidas(db, empresa, cuenta, &mut campos)?;
    let ruta = super::DISENO;
    for (i, campo) in campos
        .iter_mut()
        .enumerate()
        .filter(|(_, c)| consultas::remoto(c))
    {
        campo["url_busqueda"] = json!(format!(
            "{ruta}/predeterminados/{}/opciones/{i}?revision={revision}",
            base.clave()
        ));
    }
    let zonas = base
        .zonas()
        .into_iter()
        .filter_map(|(zona, _)| {
            let html = super::lienzo::renderizar_extension(&campos, instancia, zona);
            (!html.is_empty()).then_some((zona, html))
        })
        .collect();
    Ok(Secciones {
        revision: Some(revision),
        zonas,
    })
}

pub(in crate::modulos) fn capturar(
    db: &mut Conexion,
    empresa: u64,
    usuario: u64,
    base: Base,
    entrada: &Map<String, Value>,
    fiscal: &mut Value,
) -> Result<(), Error> {
    let Extension {
        revision,
        mut campos,
    } = cargar(db, empresa, base)?;
    if let Some(enviada) = entrada.get("revision_campos") {
        if super::entero(enviada) != Some(revision) {
            return Err(Error::Conflicto(
                "Vuelve a abrir el formulario. Se publicaron nuevos campos.",
            ));
        }
    }
    let mut valores = match entrada.get("campos_personalizados") {
        None | Some(Value::Null) => Map::new(),
        Some(v) => v.as_object().cloned().ok_or(Error::Campo(
            "campos_personalizados",
            "Revisa los campos adicionales.",
        ))?,
    };
    for (nombre, valor) in entrada
        .iter()
        .filter(|(nombre, _)| nombre.starts_with("campos_personalizados["))
    {
        let clave = nombre
            .strip_prefix("campos_personalizados[")
            .and_then(|v| v.strip_suffix(']'))
            .ok_or(Error::Campo(
                "campos_personalizados",
                "Revisa los campos adicionales.",
            ))?;
        if valores.insert(clave.to_owned(), valor.clone()).is_some() {
            return Err(Error::Campo(
                "campos_personalizados",
                "Envía un solo valor por campo adicional.",
            ));
        }
    }
    if valores.keys().any(|clave| {
        !campos
            .iter()
            .any(|campo| campo["clave_dato"] == clave.as_str())
    }) {
        return Err(Error::Campo(
            "campos_personalizados",
            "Hay un campo adicional que no está definido en este formulario.",
        ));
    }
    if solo_diseno(&campos) {
        return Ok(());
    }
    let respuestas = Value::Array(
        campos
            .iter()
            .map(|campo| {
                let clave = campo["clave_dato"].as_str().ok_or(Error::Base)?;
                match valores.get(clave) {
                    None | Some(Value::Null) => Ok(Value::Null),
                    Some(valor @ Value::String(_)) => Ok(valor.clone()),
                    Some(Value::Number(n))
                        if matches!(campo["tipo"].as_str(), Some("numero" | "opciones")) =>
                    {
                        Ok(json!(n.to_string()))
                    }
                    Some(Value::Bool(b)) if campo["control"] == "check" => {
                        Ok(json!(if *b { "1" } else { "0" }))
                    }
                    _ => Err(Error::CampoDetallado(
                        format!("campos_personalizados.{clave}"),
                        "Revisa el tipo del valor ingresado.".into(),
                    )),
                }
            })
            .collect::<Result<_, _>>()?,
    );
    if campos.iter().any(|campo| campo["consulta_sql"].is_object()) {
        let cuenta = Cuenta::cargar(db, usuario)?
            .filter(|c| c.empresa.is_some_and(|e| e.id == empresa))
            .ok_or(Error::Estado(StatusCode::FORBIDDEN))?;
        super::consultas::cargar_predefinidas(db, empresa, &cuenta, &mut campos)?;
        consultas::recuperar(db, empresa, &cuenta, &mut campos, &respuestas)?;
    }
    let respuestas = super::validar_respuestas(&respuestas, &campos)?;
    let datos: Vec<_> = campos
        .iter()
        .enumerate()
        .filter_map(|(i, campo)| {
            let valor = respuestas[i].as_str()?;
            if campo["control"] == "check"
                && valor == "0"
                && entrada.get("revision_campos").is_none()
                && valores.is_empty()
            {
                return None;
            }
            let etiqueta = campo["etiqueta"].as_str()?;
            let clave = campo["clave_dato"].as_str()?;
            let visible = if campo["control"] == "check" {
                if valor == "1" { "Sí" } else { "No" }
            } else {
                campo["etiquetas_catalogo"][valor].as_str().unwrap_or(valor)
            };
            let visible = match campo["mascara_historial"].as_str() {
                Some("oculto") => "••••".into(),
                Some("ultimos4") if visible.chars().count() > 4 => {
                    format!(
                        "••••{}",
                        visible
                            .chars()
                            .skip(visible.chars().count() - 4)
                            .collect::<String>()
                    )
                }
                Some("ultimos4") => "••••".into(),
                _ => visible.to_owned(),
            };
            Some(json!({"clave":clave,"etiqueta":etiqueta,"valor":valor,"texto":visible}))
        })
        .collect();
    if !datos.is_empty() {
        fiscal["campos_personalizados"] = json!({"revision":revision,"valores":datos});
    }
    Ok(())
}

pub(in crate::modulos) fn detalle(html: &mut String, fiscal: &Value) {
    let Some(campos) = fiscal["campos_personalizados"]["valores"]
        .as_array()
        .filter(|v| !v.is_empty())
    else {
        return;
    };
    html.push_str(
        r#"<div class="visor-factura__dato"><strong>Campos adicionales</strong><dl class="mb-0">"#,
    );
    for campo in campos {
        if let (Some(etiqueta), Some(valor)) = (campo["etiqueta"].as_str(), campo["texto"].as_str())
        {
            write!(html, "<dt>{}</dt><dd>{}</dd>", e(etiqueta), e(valor)).unwrap();
        }
    }
    html.push_str("</dl></div>");
}
