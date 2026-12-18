//! Registro documental por estancia. Nunca despacha órdenes, receta, autoriza
//! procedimientos ni sustituye las firmas de los módulos asistenciales.
use super::{
    CifradoClinico, Conexion, Consulta, Documento, Error, Sesion, Value, e, emergencia_008,
    identificador, msp, pdf, permiso, texto_mayusculo,
};
use std::fmt::Write;

pub(super) struct Esquema {
    pub codigo: &'static str,
    pub area: &'static str,
    formato: &'static Value,
}

pub(super) fn esquema(renglon: u8) -> Option<Esquema> {
    let codigo = msp::modelo_pdf(renglon)?.codigo;
    let area = match codigo {
        "013A" | "013B" => "laboratorio",
        "016" => "ucin",
        "ANEXO-2" => "emergencia",
        "002" | "028" | "028A" | "028A1" | "028A2" | "028A3" | "028A4" | "028B" | "028C"
        | "028D" | "051" | "051A" | "056" | "056A" | "056B" | "057" | "057A" | "ANEXO-1" => {
            "hospitalizacion"
        }
        _ => return None,
    };
    Some(Esquema {
        codigo,
        area,
        formato: pdf::FORMATOS.get(codigo)?,
    })
}

fn secciones(formato: &'static Value) -> impl Iterator<Item = (&'static str, &'static [Value])> {
    formato["secciones"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s[0].as_str()?, s[1].as_array()?.as_slice())))
}
fn celdas(filas: &'static [Value]) -> impl Iterator<Item = (&'static str, &'static str)> {
    filas
        .iter()
        .flat_map(|f| f.as_array().into_iter().flatten().skip(1))
        .filter_map(|c| Some((c[0].as_str()?, c[1].as_str()?)))
}
pub(super) fn claves(formato: &'static Value) -> impl Iterator<Item = &'static str> {
    secciones(formato).flat_map(|(_, filas)| celdas(filas).map(|(k, _)| k))
}

impl Esquema {
    pub(super) fn validar(&self, datos: &Value) -> Result<Value, Error> {
        let mut campos = serde_json::Map::new();
        for k in claves(self.formato) {
            if let Some(v) = texto_mayusculo(&datos["hosp_documento"], k, 3000)? {
                campos.insert(k.into(), Value::String(v));
            }
        }
        if campos.is_empty() {
            return Err(Error::Campo(
                "hosp_documento",
                "Registra al menos un dato del formulario.",
            ));
        }
        Ok(Value::Object(campos))
    }

    pub(super) fn mostrar(
        &self,
        html: &mut Documento,
        db: &mut Conexion,
        s: &Sesion,
        id: u64,
        ruta: &str,
        editable: bool,
        cifrado: Option<&CifradoClinico>,
    ) -> Result<(), Error> {
        if !permiso(s, self.area, "leer")
            || !crate::modulos::panel::infraestructura::existe(db, "hosp_registros_clinicos", None)?
        {
            return Ok(());
        }
        if editable && cifrado.is_some() && permiso(s, self.area, "actualizar") {
            let clave = identificador().ok_or(Error::Base)?;
            write!(html,r#"<form class="amb-form" action="{}" method="post"><input type="hidden" name="clave" value="{clave}"><p>Completa los campos que correspondan a esta atención. El registro quedará asociado a tu usuario y a esta estancia.</p>"#,e(ruta)).unwrap();
            for (titulo, filas) in secciones(self.formato) {
                write!(
                    html,
                    r#"<fieldset class="amb-record"><legend>{}</legend>"#,
                    e(titulo)
                )
                .unwrap();
                for (k, nombre) in celdas(filas) {
                    write!(html,r#"<label>{}<textarea name="hosp_documento[{}]" rows="2" maxlength="3000"></textarea></label>"#,e(nombre),e(k)).unwrap();
                }
                html.push_str("</fieldset>");
            }
            html.push_str(r#"<small>Las recetas y solicitudes se tramitan desde su servicio.</small><button type="submit" class="amb-btn hosp-btn-action">Guardar registro clínico</button></form>"#);
        }
        let local = emergencia_008::local(db, "r.created_at");
        let registros:Vec<(String,String,String)>=db.exec(format!("SELECT r.contenido,u.name,{local}
            FROM hosp_registros_clinicos r JOIN hosp_estancias h ON h.id=r.id_estancia JOIN users u ON u.id=r.id_usuario
            WHERE h.id_empresa=? AND r.id_estancia=? AND r.formulario=? ORDER BY r.id DESC"),(s.empresa,id,self.codigo))?;
        for (contenido, autor, fecha) in registros {
            let datos = cifrado
                .and_then(|c| c.abrir(&contenido).ok())
                .ok_or(Error::Conflicto(
                    "No se pudo leer el formulario clínico cifrado.",
                ))?;
            if let Some(pdf) = &mut html.pdf {
                pdf.fichas.push((fecha, autor, datos));
            } else {
                write!(
                    html,
                    r#"<article class="amb-record"><h3>{} · {}</h3>"#,
                    e(&fecha),
                    e(&autor)
                )
                .unwrap();
                for (_, filas) in secciones(self.formato) {
                    for (k, nombre) in celdas(filas) {
                        if let Some(v) = datos[k].as_str() {
                            write!(
                                html,
                                r#"<p class="hosp-registro-nota"><strong>{}</strong> {}</p>"#,
                                e(nombre),
                                e(v)
                            )
                            .unwrap();
                        }
                    }
                }
                html.push_str("</article>");
            }
        }
        Ok(())
    }
}
