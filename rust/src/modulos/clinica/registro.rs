use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::persistencia::{Conexion, Consulta};

use super::{
    cifrado::CifradoClinico,
    consulta::{Error, bloquear_turno, uuid_valido},
    dominio::{PanelFicha, SECCIONES_CLINICAS},
    perfil,
};

pub(super) const MEDICIONES: &[(&str, &str, &str)] = &[
    ("amb_presion_sistolica", "Presión sistólica", "mmHg"),
    ("amb_presion_diastolica", "Presión diastólica", "mmHg"),
    ("amb_frecuencia_cardiaca", "Frecuencia cardíaca", "lpm"),
    (
        "amb_frecuencia_respiratoria",
        "Frecuencia respiratoria",
        "rpm",
    ),
    ("amb_saturacion", "Saturación de oxígeno", "%"),
    ("amb_temperatura", "Temperatura", "°C"),
    ("amb_peso", "Peso", "kg"),
    ("amb_talla", "Talla", "cm"),
];
pub(super) const COBERTURA: &[(&str, &str)] = &[
    ("amb_entidad_derivadora", "Entidad derivadora"),
    (
        "amb_referencia_derivacion",
        "Referencia / derivación (053, si aplica)",
    ),
    ("amb_codigo_validacion", "Código de validación IESS / RPIS"),
    ("amb_poliza", "Póliza o contrato"),
    ("amb_autorizacion", "Autorización o preautorización"),
    ("amb_factura", "Factura o comprobante"),
    ("amb_reclamo", "Número de reclamo o trámite"),
];
pub(super) const RESPALDOS: &[(&str, &str)] = &[
    ("derivacion", "Referencia o derivación"),
    ("validacion", "Validación o constancia de cobertura"),
    ("autorizacion", "Autorización o preautorización"),
    ("reembolso", "Formulario de reembolso"),
    ("factura", "Factura, RIDE o desglose"),
    ("informe", "Informe o resultado de respaldo"),
    ("otro", "Otro respaldo"),
];
pub(super) const SUBTIPOS: &[(&str, &str)] = &[
    ("endoscopico", "Endoscópico"),
    ("funcional", "Funcional"),
    ("ecografia", "Ecografía"),
    ("otro", "Otro procedimiento"),
];
pub(super) const CATEGORIAS: &[(&str, &str)] = &[
    ("patologicos", "Patológicos"),
    ("familiares", "Familiares"),
    ("quirurgicos", "Quirúrgicos"),
    ("ginecologicos", "Ginecológicos"),
    ("pediatricos", "Pediátricos"),
    ("farmacologicos", "Farmacológicos"),
    ("clinicos", "Clínicos"),
    ("traumatologicos", "Traumatológicos"),
    ("otros", "Otros antecedentes"),
    ("habitos", "Hábitos"),
    ("observaciones_generales", "Observaciones generales"),
    (
        "observaciones_administrativas",
        "Observaciones administrativas",
    ),
];
pub(super) const TIPOS_ALERGIA: &[(&str, &str)] = &[
    ("medicamentos", "Medicamentos"),
    ("alimentos", "Alimentos"),
    ("ambientales", "Ambientales"),
    ("contacto", "De contacto"),
    ("picaduras", "Picaduras de insectos"),
    ("otras", "Otras"),
];
pub(super) const GRAVEDADES_ALERGIA: &[(&str, &str)] = &[
    ("leve", "Leve"), ("moderada", "Moderada"), ("grave", "Grave"),
];
pub(super) const VERIFICACIONES_ALERGIA: &[(&str, &str)] = &[
    ("informada", "Informada por el paciente"), ("verificada", "Verificada por el profesional"),
];
pub(super) const MAX_ARCHIVO: usize = 1536 * 1024;

pub(super) fn titulo_alergia(datos: &Value) -> Option<String> {
    let alergeno = datos["amb_titulo"].as_str().map(str::trim).filter(|texto| !texto.is_empty())?;
    Some(opcion(datos, "amb_tipo_alergia", TIPOS_ALERGIA)
        .map_or_else(|| alergeno.to_owned(), |(_, tipo)| format!("{tipo} · {alergeno}")))
}

pub(super) fn clasificacion_alergia(datos: &Value) -> Vec<String> {
    [("amb_gravedad_alergia", GRAVEDADES_ALERGIA), ("amb_verificacion_alergia", VERIFICACIONES_ALERGIA)]
        .into_iter().filter_map(|(campo, opciones)| opcion(datos, campo, opciones))
        .map(|(_, nombre)| nombre.to_owned()).collect()
}

pub(super) fn resumen_alergias(
    repo: &mut super::persistencia::DatosClinicos<'_>,
    cifrado: &CifradoClinico,
    empresa: u64,
    turno: u64,
) -> Result<Vec<String>, Error> {
    let mut legado_incluido = false;
    let mut alergias = Vec::new();
    for (tipo, contenido) in repo.alergias(empresa, turno)? {
        if tipo != "alergias" {
            if legado_incluido {
                continue;
            }
            legado_incluido = true;
        }
        let datos = cifrado.abrir(&contenido).map_err(|_| Error::Cifrado)?;
        let detalle = datos["amb_detalle"].as_str().or_else(|| datos["amb_observacion"].as_str())
            .filter(|texto| !texto.is_empty());
        let resumen = titulo_alergia(&datos).into_iter().chain(clasificacion_alergia(&datos)).chain(detalle.map(str::to_owned))
            .collect::<Vec<_>>().join(" · ");
        if !resumen.is_empty() {
            alergias.push(resumen);
        }
    }
    Ok(alergias)
}

pub(super) fn permitido(tipo: &str, estado: &str) -> bool {
    match tipo {
        "antecedentes" | "alergias" | "datos_clinicos" | "cobertura" | "respaldo_cobertura" => matches!(
            estado,
            "agendado" | "confirmado" | "espera" | "atencion" | "atendido"
        ),
        "triaje" => matches!(estado, "espera" | "atencion"),
        "resultado_lab" | "resultado_imagen" | "procedimiento" | "biopsia"
        | "resultado_externo" | "evolucion_proc" | "imagen_clinica" | "estudio" => {
            matches!(estado, "atencion" | "atendido")
        }
        _ => estado == "atencion",
    }
}

pub(super) fn orden_de(tipo: &str) -> Option<&'static str> {
    match tipo {
        "resultado_lab" => Some("orden_lab"),
        "resultado_imagen" => Some("orden_imagen"),
        "procedimiento" => Some("orden_proc"),
        "biopsia" => Some("orden_biopsia"),
        _ => None,
    }
}

pub(super) fn requiere_procedimiento(tipo: &str) -> bool {
    matches!(
        tipo,
        "evolucion_proc" | "orden_biopsia" | "imagen_clinica" | "estudio"
    )
}

pub(super) fn admite_archivo(tipo: &str) -> bool {
    matches!(
        tipo,
        "resultado_lab"
            | "resultado_imagen"
            | "procedimiento"
            | "biopsia"
            | "resultado_externo"
            | "epicrisis"
            | "protocolo"
            | "imagen_clinica"
            | "estudio"
            | "respaldo_cobertura"
    )
}

pub(super) fn requiere_archivo(tipo: &str) -> bool {
    matches!(tipo, "imagen_clinica" | "respaldo_cobertura")
}

#[derive(Default)]
pub(super) struct Opciones {
    pub titulos: Vec<(u64, String, String)>,
    pub cobertura: Option<(u64, Value)>,
    pub antecedentes: Vec<(u64, String, Value)>,
}

impl Opciones {
    pub(super) fn cargar(
        db: &mut Conexion,
        cifrado: &CifradoClinico,
        empresa: u64,
        turno: u64,
        tipos: &[&str],
    ) -> Result<Self, Error> {
        let mut opciones = Self::default();
        if tipos
            .iter()
            .any(|tipo| orden_de(tipo).is_some() || requiere_procedimiento(tipo))
        {
            let registros: Vec<(u64, String, String)> = db.exec(
                "SELECT r.id, r.tipo, r.contenido FROM amb_registros r JOIN amb_turnos t ON t.id = r.id_turno
                 WHERE t.id_empresa = ? AND t.id = ? AND NOT r.incompleto
                   AND (r.tipo = 'procedimiento' OR (r.tipo IN ('orden_lab','orden_imagen','orden_proc','orden_biopsia')
                   AND NOT EXISTS (SELECT 1 FROM amb_registros resultado WHERE resultado.id_orden = r.id)))
                 ORDER BY r.id DESC",
                (empresa, turno),
            )?;
            opciones.titulos = registros
                .into_iter()
                .filter_map(|(id, tipo, contenido)| {
                    let datos = cifrado.abrir(&contenido).ok()?;
                    Some((id, tipo, datos["amb_titulo"].as_str()?.to_owned()))
                })
                .collect();
        }
        if tipos.contains(&"cobertura") {
            opciones.cobertura = db.exec_first::<(u64, String), _>(
                "SELECT r.id, r.contenido FROM amb_registros r JOIN amb_turnos t ON t.id = r.id_turno
                 WHERE t.id_empresa = ? AND t.id = ? AND r.tipo = 'cobertura' AND NOT r.incompleto
                 ORDER BY r.id DESC LIMIT 1", (empresa, turno),
            )?.map(|(id, contenido)| cifrado.abrir(&contenido).map(|datos| (id, datos)).map_err(|_| Error::Cifrado)).transpose()?;
        }
        if tipos.contains(&"antecedentes") {
            opciones.antecedentes = super::persistencia::DatosClinicos(db)
                .antecedentes(empresa, turno)?
                .into_iter()
                .filter_map(|(id, categoria, contenido)| {
                    cifrado
                        .abrir(&contenido)
                        .ok()
                        .map(|datos| (id, categoria, datos))
                })
                .collect();
        }
        Ok(opciones)
    }

    pub(super) fn del_tipo<'a>(
        &'a self,
        tipo: &'a str,
    ) -> impl Iterator<Item = (u64, &'a str)> + Clone {
        self.titulos
            .iter()
            .filter(move |(_, clase, _)| clase == tipo)
            .map(|(id, _, nombre)| (*id, nombre.as_str()))
    }
}

pub(super) struct Solicitud {
    pub panel: PanelFicha,
    tipo: &'static str,
    clave: String,
    campos: Vec<(&'static str, Value)>,
    orden: Option<u64>,
    procedimiento: Option<u64>,
    categoria: Option<&'static str>,
    revision: u64,
    adjunto: Option<Adjunto>,
}

impl Solicitud {
    pub(super) fn con_seleccion(mut self, seleccion: Value, detalle: String) -> Self {
        self.campos.push(("amb_seleccion", seleccion));
        self.campos.push(("amb_detalle", json!(detalle)));
        self
    }

    pub(super) fn leer(datos: Value) -> Result<Self, Error> {
        let nombre = datos["tipo_registro"].as_str().unwrap_or_default();
        let panel = datos["panel_registro"].as_str();
        let (seccion, tipo) = SECCIONES_CLINICAS
            .iter().filter(|seccion| Some(seccion.clave) == panel)
            .chain(SECCIONES_CLINICAS.iter())
            .find_map(|seccion| {
                seccion
                    .tipos
                    .iter()
                    .find(|&&tipo| tipo == nombre)
                    .map(|&tipo| (seccion, tipo))
            })
            .filter(|(_, tipo)| !matches!(*tipo, "consulta" | "evolucion"))
            .ok_or(Error::Campo(
                "tipo_registro",
                "Selecciona un tipo de registro disponible.",
            ))?;
        let clave = datos["clave"]
            .as_str()
            .filter(|clave| uuid_valido(clave))
            .ok_or(Error::Campo(
                "clave",
                "La referencia del registro es inválida.",
            ))?
            .to_ascii_lowercase();
        let orden = match orden_de(tipo) {
            Some(_) => referencia(&datos, "id_orden", tipo != "procedimiento")?,
            None => None,
        };
        let procedimiento = if requiere_procedimiento(tipo) {
            referencia(&datos, "id_procedimiento", true)?
        } else {
            None
        };
        let adjunto = Adjunto::leer(tipo, &datos["archivo_clinico"])?;
        let campo_revision = match tipo {
            "cobertura" => Some("amb_revision_cobertura"),
            "antecedentes" => Some("revision"),
            "datos_clinicos" => Some("amb_revision_datos_clinicos"),
            _ => None,
        };
        let revision = if let Some(campo) = campo_revision {
            datos[campo]
                .as_str()
                .and_then(|valor| valor.parse::<u64>().ok())
                .or_else(|| datos[campo].as_u64())
                .ok_or(Error::Campo(
                    campo,
                    "Recarga la sección para obtener la revisión actual.",
                ))?
        } else {
            0
        };
        let mut categoria = None;
        let mut campos = Vec::new();
        match tipo {
            "datos_clinicos" => {
                let sexo = texto(&datos, "amb_sexo_registrado", 20, false)?;
                let sangre = texto(&datos, "amb_grupo_sanguineo", 3, false)?;
                if sexo.is_some_and(|sexo| !perfil::SEXOS.iter().any(|(clave, _)| *clave == sexo)) {
                    return Err(Error::Campo(
                        "amb_sexo_registrado",
                        "Selecciona un sexo registrado válido.",
                    ));
                }
                if sangre.is_some_and(|sangre| !perfil::GRUPOS.contains(&sangre)) {
                    return Err(Error::Campo(
                        "amb_grupo_sanguineo",
                        "Selecciona un grupo sanguíneo válido.",
                    ));
                }
                if revision == 0 && sexo.is_none() && sangre.is_none() {
                    return Err(Error::Campo(
                        "amb_sexo_registrado",
                        "Registra el sexo o el grupo sanguíneo disponible.",
                    ));
                }
                let fuente = if sangre.is_some() {
                    texto(&datos, "amb_fuente_sangre", 200, true)?
                } else {
                    None
                };
                campos.extend([
                    ("amb_revision_datos_clinicos", json!(revision.to_string())),
                    ("amb_sexo_registrado", json!(sexo)),
                    ("amb_grupo_sanguineo", json!(sangre)),
                    ("amb_fuente_sangre", json!(fuente)),
                ]);
            }
            "triaje" => {
                for &(campo, _, _) in MEDICIONES {
                    if let Some(valor) = texto(&datos, campo, 64, false)? {
                        let numero = valor
                            .parse::<f64>()
                            .ok()
                            .filter(|numero| numero.is_finite() && *numero > 0.0)
                            .ok_or(Error::Campo(campo, "Ingresa una medición mayor que cero."))?;
                        if campo == "amb_saturacion" && numero > 100.0 {
                            return Err(Error::Campo(
                                campo,
                                "La saturación debe ser de hasta 100 %.",
                            ));
                        }
                        campos.push((campo, json!(valor)));
                    }
                }
                campos.push((
                    "amb_detalle",
                    json!(texto(&datos, "amb_detalle", 16000, false)?),
                ));
                exigir_contenido(&campos, "Registra al menos una medición o una observación.")?;
            }
            "cobertura" => {
                for &(campo, _) in COBERTURA {
                    campos.push((campo, json!(texto(&datos, campo, 120, false)?)));
                }
                campos.push((
                    "amb_detalle",
                    json!(texto(&datos, "amb_detalle", 16000, false)?),
                ));
                exigir_contenido(
                    &campos,
                    "Registra al menos una referencia o una observación de cobertura.",
                )?;
                campos.push(("amb_revision_cobertura", json!(revision.to_string())));
            }
            "respaldo_cobertura" => {
                let (clave, etiqueta) = opcion(&datos, "amb_tipo_respaldo", RESPALDOS).ok_or(
                    Error::Campo("amb_tipo_respaldo", "Selecciona el tipo de respaldo."),
                )?;
                campos.push(("amb_tipo_respaldo", json!(clave)));
                campos.push(("amb_titulo", json!(etiqueta)));
                campos.push((
                    "amb_detalle",
                    json!(texto(&datos, "amb_detalle", 16000, false)?),
                ));
            }
            "antecedentes" => {
                let (clave, etiqueta) = opcion(&datos, "categoria", CATEGORIAS).ok_or(
                    Error::Campo("categoria", "Selecciona la categoría de antecedentes."),
                )?;
                categoria = Some(clave);
                campos.push(("amb_categoria", json!(clave)));
                campos.push(("amb_titulo", json!(etiqueta)));
                campos.push((
                    "amb_observacion",
                    json!(
                        texto(&datos, "amb_detalle", 16000, false)?
                            .unwrap_or_default()
                            .to_uppercase()
                    ),
                ));
            }
            "alergias" if datos.get("amb_tipo_alergia").is_some() => {
                let (tipo, _) = opcion(&datos, "amb_tipo_alergia", TIPOS_ALERGIA)
                    .ok_or(Error::Campo("amb_tipo_alergia", "Selecciona el tipo de alergia."))?;
                campos.push(("amb_tipo_alergia", json!(tipo)));
                campos.push(("amb_titulo", json!(texto(&datos, "amb_titulo", 180, true)?)));
                campos.push(("amb_detalle", json!(texto(&datos, "amb_detalle", 2000, false)?)));
                for (campo, opciones) in [("amb_gravedad_alergia", GRAVEDADES_ALERGIA), ("amb_verificacion_alergia", VERIFICACIONES_ALERGIA)] {
                    if let Some(valor) = texto(&datos, campo, 24, false)? {
                        let (codigo, _) = opciones.iter().find(|(codigo, _)| *codigo == valor).ok_or(
                            Error::Campo(campo, "Selecciona una opción de alergia válida."),
                        )?;
                        campos.push((campo, json!(codigo)));
                    }
                }
            }
            "receta" if datos["amb_medicamento"].as_str().is_some_and(|s|!s.trim().is_empty()) =>
                super::receta::pauta(&datos,&mut campos)?,
            _ => {
                campos.push(("amb_titulo", json!(texto(&datos, "amb_titulo", 180, true)?)));
                campos.push((
                    "amb_detalle",
                    json!(texto(&datos, "amb_detalle", 16000, true)?),
                ));
                if tipo == "procedimiento"
                    && datos["subtipo_procedimiento"]
                        .as_str()
                        .is_some_and(|valor| !valor.is_empty())
                {
                    let (clave, _) =
                        opcion(&datos, "subtipo_procedimiento", SUBTIPOS).ok_or(Error::Campo(
                            "subtipo_procedimiento",
                            "Selecciona un subtipo de procedimiento válido.",
                        ))?;
                    campos.push(("subtipo_procedimiento", json!(clave)));
                }
            }
        }
        Ok(Self {
            panel: PanelFicha::Seccion(seccion),
            tipo,
            clave,
            campos,
            orden,
            procedimiento,
            categoria,
            revision,
            adjunto,
        })
    }
}

pub(super) fn texto<'a>(
    datos: &'a Value,
    campo: &'static str,
    maximo: usize,
    requerido: bool,
) -> Result<Option<&'a str>, Error> {
    let valor = match datos.get(campo) {
        None | Some(Value::Null) => "",
        Some(valor) => valor
            .as_str()
            .ok_or(Error::Campo(campo, "Ingresa un texto válido."))?
            .trim(),
    };
    if valor.chars().count() > maximo || (requerido && valor.is_empty()) {
        return Err(Error::Campo(
            campo,
            "Completa el campo dentro del límite indicado.",
        ));
    }
    Ok(Some(valor).filter(|valor| !valor.is_empty()))
}

fn opcion(
    datos: &Value,
    campo: &str,
    opciones: &'static [(&'static str, &'static str)],
) -> Option<(&'static str, &'static str)> {
    opciones
        .iter()
        .copied()
        .find(|(clave, _)| datos[campo].as_str() == Some(clave))
}

#[cfg(test)]
mod pruebas_alergias {
    use super::*;

    #[test]
    fn la_alergia_tipificada_requiere_categoria_y_alergeno() {
        let mut datos = json!({
            "tipo_registro": "alergias", "clave": "aaaa0000-0000-4000-a000-000000000023",
            "amb_tipo_alergia": "contacto", "amb_titulo": "  Látex  "
        });
        let registro = Solicitud::leer(datos.clone()).unwrap();
        assert_eq!(registro.campos, vec![
            ("amb_tipo_alergia", json!("contacto")), ("amb_titulo", json!("Látex")),
            ("amb_detalle", Value::Null),
        ]);
        assert_eq!(titulo_alergia(&datos).as_deref(), Some("De contacto · Látex"));
        datos["amb_gravedad_alergia"] = json!("grave");
        datos["amb_verificacion_alergia"] = json!("verificada");
        let con_clasificacion = Solicitud::leer(datos.clone()).unwrap();
        assert!(con_clasificacion.campos.contains(&("amb_gravedad_alergia", json!("grave"))));
        assert_eq!(clasificacion_alergia(&datos), ["Grave", "Verificada por el profesional"]);
        datos["amb_gravedad_alergia"] = json!("inventada");
        assert!(matches!(Solicitud::leer(datos.clone()), Err(Error::Campo("amb_gravedad_alergia", _))));
        datos.as_object_mut().unwrap().remove("amb_gravedad_alergia");
        assert!(permitido("alergias", "atendido"));
        assert!(!permitido("alergias", "cancelado"));
        datos["amb_tipo_alergia"] = json!("inventado");
        assert!(matches!(Solicitud::leer(datos.clone()), Err(Error::Campo("amb_tipo_alergia", _))));
        datos["amb_tipo_alergia"] = json!("contacto");
        datos["amb_titulo"] = json!("");
        assert!(matches!(Solicitud::leer(datos), Err(Error::Campo("amb_titulo", _))));
        assert_eq!(titulo_alergia(&json!({"amb_titulo":"Registro anterior"})).as_deref(), Some("Registro anterior"));
    }
}

fn referencia(datos: &Value, campo: &'static str, requerido: bool) -> Result<Option<u64>, Error> {
    if !requerido && (datos[campo].is_null() || datos[campo].as_str() == Some("")) {
        return Ok(None);
    }
    datos[campo]
        .as_str()
        .and_then(|valor| valor.parse::<u64>().ok())
        .or_else(|| datos[campo].as_u64())
        .filter(|&valor| (1..=i64::MAX as u64).contains(&valor))
        .map(Some)
        .ok_or(Error::Campo(
            campo,
            "Selecciona un registro de esta atención.",
        ))
}

fn exigir_contenido(campos: &[(&str, Value)], mensaje: &'static str) -> Result<(), Error> {
    if campos.iter().any(|(_, valor)| !valor.is_null()) {
        return Ok(());
    }
    Err(Error::Campo("amb_detalle", mensaje))
}

struct Adjunto {
    mime: &'static str,
    huella: String,
    base64: String,
}

impl Adjunto {
    fn leer(tipo: &str, valor: &Value) -> Result<Option<Self>, Error> {
        let error = Error::Campo(
            "archivo_clinico",
            "Selecciona un archivo clínico permitido de hasta 1,5 MB.",
        );
        if valor.is_null() {
            return if requiere_archivo(tipo) {
                Err(error)
            } else {
                Ok(None)
            };
        }
        if !admite_archivo(tipo) {
            return Err(error);
        }
        let base64 = valor
            .as_str()
            .filter(|texto| texto.len() <= MAX_ARCHIVO.div_ceil(3) * 4)
            .ok_or(error)?;
        let (mime, bytes) =
            validar_archivo(base64, tipo == "imagen_clinica").ok_or(Error::Campo(
                "archivo_clinico",
                "El archivo debe ser PDF, JPG o PNG. En el banco de imágenes usa JPG o PNG.",
            ))?;
        let huella = format!("{:x}", Sha256::digest(&bytes));
        Ok(Some(Self {
            mime,
            huella,
            base64: base64.into(),
        }))
    }
}

fn validar_archivo(base64: &str, solo_imagen: bool) -> Option<(&'static str, Vec<u8>)> {
    let bytes = STANDARD.decode(base64).ok()?;
    if bytes.len() > MAX_ARCHIVO {
        return None;
    }
    let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16) == Some(b"IHDR") {
        "image/png"
    } else if bytes.starts_with(b"\xff\xd8\xff") && bytes.ends_with(b"\xff\xd9") {
        "image/jpeg"
    } else if !solo_imagen && bytes.starts_with(b"%PDF-") {
        "application/pdf"
    } else {
        return None;
    };
    Some((mime, bytes))
}

pub(super) fn guardar(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    turno: u64,
    actor: u64,
    administrador: bool,
    triaje_delegado: bool,
    mut solicitud: Solicitud,
) -> Result<(), Error> {
    db.escritura(|db| {
        let estado = bloquear_turno(
            db, empresa, turno, actor, administrador || (triaje_delegado && solicitud.tipo == "triaje"),
        )?;
        let referencia = db.sql("?", "CAST(? AS UUID)");
        let anterior = db.exec_first::<(String, Option<u64>, Option<u64>, Option<String>, String, Option<String>), _>(
            format!("SELECT r.tipo, r.id_orden, r.id_procedimiento, r.categoria_antecedente, r.contenido, a.huella
                FROM amb_registros r LEFT JOIN amb_adjuntos a ON a.id_registro = r.id
                WHERE r.id_turno = ? AND r.id_usuario = ? AND r.clave = {referencia}"),
            (turno, actor, &solicitud.clave),
        )?;
        if let Some((tipo, orden, procedimiento, categoria, datos, huella)) = anterior {
            let datos = cifrado.abrir(&datos).map_err(|_| Error::Cifrado)?;
            let mismo = datos.as_object().is_some_and(|datos| {
                (solicitud.categoria.is_some() || datos.len() == solicitud.campos.len() ||
                    (solicitud.tipo == "receta" && datos.contains_key("medicamento")
                     && datos.len() == solicitud.campos.len()+2)) &&
                    solicitud.campos.iter().all(|(campo, valor)| datos.get(*campo) == Some(valor))
            });
            if mismo && tipo == solicitud.tipo && orden == solicitud.orden && procedimiento == solicitud.procedimiento
                && categoria.as_deref() == solicitud.categoria
                && huella.as_deref() == solicitud.adjunto.as_ref().map(|adjunto| adjunto.huella.as_str())
            {
                return Ok(());
            }
            return Err(Error::Campo("clave", "El registro ya se guardó con otros datos. Recarga la ficha."));
        }
        if !permitido(solicitud.tipo, &estado) {
            return Err(Error::Campo("tipo_registro", "El estado del turno no permite agregar este registro."));
        }
        if let Some(orden) = solicitud.orden
            && db.exec_first::<u64, _>(
                "SELECT o.id FROM amb_registros o WHERE o.id = ? AND o.id_turno = ? AND o.tipo = ? AND NOT o.incompleto
                 AND NOT EXISTS (SELECT 1 FROM amb_registros r WHERE r.id_orden = o.id)",
                (orden, turno, orden_de(solicitud.tipo)),
            )?.is_none()
        {
            return Err(Error::Campo("id_orden", "Selecciona una orden pendiente de esta atención."));
        }
        if let Some(procedimiento) = solicitud.procedimiento
            && db.exec_first::<u64, _>(
                "SELECT id FROM amb_registros WHERE id = ? AND id_turno = ? AND tipo = 'procedimiento' AND NOT incompleto",
                (procedimiento, turno),
            )?.is_none()
        {
            return Err(Error::Campo("id_procedimiento", "Selecciona un procedimiento de esta atención."));
        }
        if solicitud.tipo == "cobertura" {
            let actual = db.exec_first::<u64, _>(
                "SELECT id FROM amb_registros WHERE id_turno = ? AND tipo = 'cobertura' ORDER BY id DESC LIMIT 1", (turno,),
            )?.unwrap_or_default();
            if actual != solicitud.revision {
                return Err(Error::Campo("amb_revision_cobertura", "La cobertura cambió. Recarga la ficha antes de guardar."));
            }
        }
        if let Some(categoria) = solicitud.categoria {
            let paciente = db.exec_first::<u64, _>(
                "SELECT p.id FROM amb_turnos t JOIN amb_pacientes p ON p.id = t.id_paciente AND p.id_empresa = t.id_empresa
                 WHERE t.id_empresa = ? AND t.id = ?",
                (empresa, turno),
            )?.ok_or(Error::NoEncontrado)?;
            db.exec_drop(db.sql(
                "INSERT INTO amb_recursos_agenda (id_empresa, recurso) VALUES (?, ?) ON DUPLICATE KEY UPDATE recurso = VALUES(recurso)",
                "INSERT INTO amb_recursos_agenda (id_empresa, recurso) VALUES (?, ?) ON CONFLICT (id_empresa, recurso) DO UPDATE SET recurso = EXCLUDED.recurso",
            ), (empresa, format!("antecedente:{paciente}:{categoria}")))?;
            let actual = db.exec_first::<(u64, String), _>(
                "SELECT r.id, r.contenido FROM amb_registros r JOIN amb_turnos t ON t.id = r.id_turno
                 WHERE t.id_empresa = ? AND t.id_paciente = ? AND r.categoria_antecedente = ? AND NOT r.incompleto
                 ORDER BY r.id DESC LIMIT 1", (empresa, paciente, categoria),
            )?;
            if actual.as_ref().map_or(0, |(id, _)| *id) != solicitud.revision {
                return Err(Error::Campo("revision", "El antecedente cambió. Recarga la ficha antes de guardar."));
            }
            if !solicitud.campos.iter().any(|(campo,_)|*campo=="amb_seleccion") {
            let actual = actual.map(|(_, cifrado_anterior)| cifrado.abrir(&cifrado_anterior).map_err(|_| Error::Cifrado))
                .transpose()?.unwrap_or(Value::Null);
            let seleccion = actual.get("amb_seleccion").cloned().unwrap_or_else(|| json!([]));
            let observacion = solicitud.campos.iter().find(|(campo, _)| *campo == "amb_observacion")
                .and_then(|(_, dato)| dato.as_str()).unwrap_or_default();
            let detalle = if seleccion.as_object().is_some_and(|datos| !datos.is_empty())
                || seleccion.as_array().is_some_and(|datos| !datos.is_empty())
            {
                let resumen = actual["amb_detalle"].as_str().unwrap_or_default();
                let previo = actual["amb_observacion"].as_str().unwrap_or_default();
                let catalogo = resumen.strip_suffix(previo).unwrap_or(resumen).trim_end_matches('\n');
                [catalogo, observacion].into_iter().filter(|texto| !texto.is_empty()).collect::<Vec<_>>().join("\n")
            } else {
                observacion.to_owned()
            };
            if detalle.is_empty() && solicitud.revision == 0 {
                return Err(Error::Campo("amb_detalle", "Ingresa una observación para registrar el antecedente."));
            }
            solicitud.campos.push(("amb_detalle", json!(detalle)));
            solicitud.campos.push(("amb_seleccion", seleccion));
            }
        }
        if solicitud.tipo == "datos_clinicos" {
            perfil::guardar(db, cifrado, empresa, turno, actor, solicitud.revision, &solicitud.campos)?;
        }
        if let Some(selector) = solicitud.campos.iter().find(|(campo,_)|*campo=="amb_medicamento")
            .and_then(|(_,valor)|valor.as_str()) {
            let medicamento=super::receta::medicamento(db,empresa,actor,selector)?;
            solicitud.campos.push(("amb_titulo",medicamento["nombre"].clone()));
            solicitud.campos.push(("medicamento",medicamento));
        }
        let contenido = cifrado.sellar(solicitud.campos.iter().map(|(campo, valor)| (*campo, valor)))
            .map_err(|_| Error::Cifrado)?;
        let ahora = db.sql("UTC_TIMESTAMP()", "CURRENT_TIMESTAMP AT TIME ZONE 'UTC'");
        db.exec_drop(
            &format!("INSERT INTO amb_registros (id_turno, id_usuario, tipo, clave, contenido, id_orden,
                id_procedimiento, categoria_antecedente, created_at)
                VALUES (?, ?, ?, {referencia}, ?, ?, ?, ?, {ahora})"),
            (turno, actor, solicitud.tipo, &solicitud.clave, contenido, solicitud.orden, solicitud.procedimiento, solicitud.categoria),
        )?;
        if let Some(adjunto) = solicitud.adjunto.take() {
            let contenido = cifrado.cifrar(adjunto.base64.into_bytes()).map_err(|_| Error::Cifrado)?;
            db.exec_drop(
                &format!("INSERT INTO amb_adjuntos (id_registro, mime, huella, contenido)
                 SELECT id, ?, ?, ? FROM amb_registros WHERE id_turno = ? AND id_usuario = ? AND clave = {referencia}"),
                (adjunto.mime, adjunto.huella, contenido, turno, actor, &solicitud.clave),
            )?;
        }
        Ok(())
    })
}

pub(super) fn adjunto(
    db: &mut Conexion,
    cifrado: &CifradoClinico,
    empresa: u64,
    turno: u64,
    registro: u64,
) -> Result<(&'static str, Vec<u8>), Error> {
    let (mime, huella, contenido) = db.exec_first::<(String, String, String), _>(
        "SELECT a.mime, a.huella, a.contenido FROM amb_adjuntos a JOIN amb_registros r ON r.id = a.id_registro
         JOIN amb_turnos t ON t.id = r.id_turno WHERE t.id_empresa = ? AND t.id = ? AND r.id = ? AND NOT r.incompleto",
        (empresa, turno, registro),
    )?.ok_or(Error::NoEncontrado)?;
    let datos = cifrado
        .descifrar(&contenido, 4 * 1024 * 1024)
        .map_err(|_| Error::Cifrado)?;
    let base64 = std::str::from_utf8(&datos).map_err(|_| Error::Cifrado)?;
    let (tipo, bytes) = validar_archivo(base64, false).ok_or(Error::Cifrado)?;
    if tipo != mime || format!("{:x}", Sha256::digest(&bytes)) != huella {
        return Err(Error::Cifrado);
    }
    Ok((tipo, bytes))
}
