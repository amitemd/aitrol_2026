use std::collections::HashMap;

use serde_json::{Value, json};

use crate::persistencia::{Conexion, Consulta};

use super::Error;

pub(super) struct Opcion {
    pub id: u64,
    pub padre: Option<u64>,
    pub nombre: String,
}

pub(super) fn catalogo(db: &mut Conexion) -> Result<Vec<Opcion>, Error> {
    Ok(db
        .exec::<(u64, Option<u64>, String), _>(
            "SELECT id,padre_id,nombre FROM menu WHERE activo ORDER BY orden,id",
            (),
        )?
        .into_iter()
        .map(|(id, padre, nombre)| Opcion { id, padre, nombre })
        .collect())
}

#[derive(Clone, Default)]
pub(super) struct Condiciones {
    pub nombre: String,
    pub usuarios: Option<u32>,
    pub documentos: Option<u32>,
    pub opciones: Option<Vec<(u64, String)>>,
}

// Solo para la presentación. Los permisos y las condiciones guardadas conservan sus IDs.
pub(super) fn detalle_modulos(catalogo: &[Opcion], condiciones: &Condiciones) -> Vec<String> {
    let por_id: HashMap<_, _> = catalogo.iter().map(|o| (o.id, o)).collect();
    let mut detalle = Vec::new();
    for opcion in catalogo {
        let mut ruta = Vec::new();
        let mut incluida = condiciones.opciones.is_none();
        let mut actual = Some(opcion.id);
        while let Some(id) = actual {
            let Some(nodo) = por_id.get(&id) else { break };
            if ruta.len() >= catalogo.len() { break; }
            incluida |= condiciones.opciones.as_ref().is_some_and(|lista| lista.iter().any(|(clave, _)| *clave == id));
            ruta.push(nodo.nombre.as_str());
            actual = nodo.padre;
        }
        if actual.is_none() && incluida {
            ruta.reverse();
            detalle.push(ruta.join(" / "));
        }
    }
    detalle
}

impl Condiciones {
    pub fn nombre(&self, meses: u16) -> &str {
        if self.nombre.is_empty() {
            if meses == 1 { "Mensual" } else { "Anual" }
        } else {
            &self.nombre
        }
    }

    pub fn desde_formulario(
        datos: &HashMap<String, String>,
        catalogo: &[Opcion],
    ) -> Result<Self, Error> {
        let nombre = datos.get("nombre").map_or("", |valor| valor.trim());
        if nombre.is_empty() || nombre.chars().count() > 100 || nombre.chars().any(char::is_control)
        {
            return Err(Error::Campo(
                "Escribe un nombre de hasta 100 caracteres para el plan.",
            ));
        }
        let usuarios = cupo(datos, "usuarios", 1..=100_000).map_err(|_| {
            Error::Campo("Ingresa entre 1 y 100.000 usuarios o deja el campo vacío.")
        })?;
        let documentos = cupo(datos, "documentos", 0..=10_000_000).map_err(|_| {
            Error::Campo("Ingresa entre 0 y 10.000.000 documentos o deja el campo vacío.")
        })?;
        let opciones = match datos.get("modulos").map(String::as_str) {
            Some("todos") => None,
            Some("seleccion") => Some(opciones_elegidas(datos, catalogo)?),
            _ => return Err(Error::Campo("Indica qué módulos incluye el plan.")),
        };
        Ok(Self {
            nombre: nombre.to_owned(),
            usuarios,
            documentos,
            opciones,
        })
    }

    pub fn guardar(&self) -> String {
        json!({
            "nombre": self.nombre,
            "usuarios": self.usuarios,
            "documentos": self.documentos,
            "opciones": self.opciones,
        })
        .to_string()
    }

    pub fn leer(datos: Option<&str>) -> Self {
        let Some(datos) = datos.and_then(|texto| serde_json::from_str::<Value>(texto).ok()) else {
            return Self::default();
        };
        let cantidad = |clave: &str| datos[clave].as_u64().and_then(|n| u32::try_from(n).ok());
        Self {
            nombre: datos["nombre"].as_str().unwrap_or_default().to_owned(),
            usuarios: cantidad("usuarios"),
            documentos: cantidad("documentos"),
            opciones: Self::leer_opciones(&datos["opciones"]),
        }
    }

    pub fn con_modulos_del_catalogo(mut self, actuales: Option<&str>) -> Self {
        if let Some(actuales) = actuales.and_then(|texto| serde_json::from_str::<Value>(texto).ok())
            && let Some(opciones) = actuales.get("opciones")
            && (opciones.is_null() || opciones.is_array())
        {
            self.opciones = Self::leer_opciones(opciones);
        }
        self
    }

    fn leer_opciones(datos: &Value) -> Option<Vec<(u64, String)>> {
        datos.as_array().map(|filas| {
            filas.iter()
                .filter_map(|fila| Some((fila[0].as_u64()?, fila[1].as_str()?.to_owned())))
                .collect()
        })
    }
}

fn cupo(
    datos: &HashMap<String, String>,
    campo: &str,
    rango: std::ops::RangeInclusive<u32>,
) -> Result<Option<u32>, ()> {
    match datos.get(campo).map_or("", |valor| valor.trim()) {
        "" => Ok(None),
        valor => valor
            .parse()
            .ok()
            .filter(|n| rango.contains(n))
            .map(Some)
            .ok_or(()),
    }
}

fn opciones_elegidas(
    datos: &HashMap<String, String>,
    catalogo: &[Opcion],
) -> Result<Vec<(u64, String)>, Error> {
    let opciones: HashMap<_, _> = catalogo.iter().map(|opcion| (opcion.id, opcion)).collect();
    let mut seleccion = Vec::new();
    for (clave, valor) in datos {
        let Some(id) = clave.strip_prefix("opcion_") else {
            continue;
        };
        let opcion = id
            .parse::<u64>()
            .ok()
            .and_then(|id| opciones.get(&id))
            .filter(|_| valor == "1")
            .ok_or(Error::Campo(
                "Una opción del menú ya no está disponible. Revisa tu selección.",
            ))?;
        let mut nombres = vec![opcion.nombre.as_str()];
        let mut padre = opcion.padre;
        while let Some(superior) = padre.and_then(|id| opciones.get(&id)) {
            if nombres.len() >= catalogo.len() {
                return Err(Error::Campo(
                    "Revisa la jerarquía de las opciones del menú.",
                ));
            }
            nombres.push(&superior.nombre);
            padre = superior.padre;
        }
        nombres.reverse();
        seleccion.push((opcion.id, nombres.join(" / ")));
    }
    if seleccion.is_empty() {
        return Err(Error::Campo("Selecciona al menos un módulo o submódulo."));
    }
    seleccion.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    seleccion.dedup_by_key(|(id, _)| *id);
    Ok(seleccion)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_catalogo_solo_actualiza_modulos_si_tiene_una_seleccion_explicita() {
        let pago = Condiciones::leer(Some(
            r#"{"nombre":"Básico","usuarios":2,"documentos":100,"opciones":[[1,"Compras"]]}"#,
        ));
        for datos in [None, Some(""), Some("{}"), Some(r#"{"opciones":false}"#)] {
            let actual = pago.clone().con_modulos_del_catalogo(datos);
            assert_eq!(actual.guardar(), pago.guardar());
        }
        let actual = pago.clone().con_modulos_del_catalogo(Some(
            r#"{"nombre":"Nuevo","usuarios":10,"documentos":400,"opciones":[[2,"Ventas"]]}"#,
        ));
        assert_eq!(actual.nombre, pago.nombre);
        assert_eq!(actual.usuarios, pago.usuarios);
        assert_eq!(actual.documentos, pago.documentos);
        assert_eq!(actual.opciones, Some(vec![(2, "Ventas".into())]));
        let todos = pago.con_modulos_del_catalogo(Some(r#"{"opciones":null}"#));
        assert!(todos.opciones.is_none());
    }

    #[test]
    fn los_cupos_y_modulos_se_validan_y_distinguen_cero_de_sin_limite() {
        let catalogo = [
            Opcion {
                id: 1,
                padre: None,
                nombre: "Ventas".into(),
            },
            Opcion {
                id: 2,
                padre: Some(1),
                nombre: "Facturas".into(),
            },
        ];
        let mut datos = HashMap::from([
            ("nombre".into(), "Plan básico".into()),
            ("usuarios".into(), "".into()),
            ("documentos".into(), "0".into()),
            ("modulos".into(), "seleccion".into()),
            ("opcion_2".into(), "1".into()),
        ]);
        let guardado = Condiciones::desde_formulario(&datos, &catalogo)
            .unwrap()
            .guardar();
        let plan = Condiciones::leer(Some(&guardado));
        assert_eq!(plan.usuarios, None);
        assert_eq!(plan.documentos, Some(0));
        assert_eq!(plan.opciones, Some(vec![(2, "Ventas / Facturas".into())]));

        datos.insert("usuarios".into(), "0".into());
        assert!(Condiciones::desde_formulario(&datos, &catalogo).is_err());
        datos.remove("usuarios");
        datos.insert("opcion_999".into(), "1".into());
        assert!(Condiciones::desde_formulario(&datos, &catalogo).is_err());
        datos.remove("opcion_999");
        datos.remove("opcion_2");
        assert!(Condiciones::desde_formulario(&datos, &catalogo).is_err());
        datos.insert("modulos".into(), "todos".into());
        assert!(
            Condiciones::desde_formulario(&datos, &catalogo)
                .unwrap()
                .opciones
                .is_none()
        );
    }
}
