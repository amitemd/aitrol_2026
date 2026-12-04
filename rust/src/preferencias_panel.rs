use std::io::{self, Read, Write};

use serde_json::{Map, Value, json};

use crate::preferencias_mysql::PreferenciasMysql;

pub(crate) const GRAFICO_INICIAL: &str = "area";

pub fn procesar(mut entrada: impl Read, salida: impl Write) -> io::Result<()> {
    let mut datos = Vec::new();
    entrada.by_ref().take(8193).read_to_end(&mut datos)?;
    if datos.len() > 8192 {
        return Err(entrada_invalida());
    }
    let mut solicitud: Value = serde_json::from_slice(&datos).map_err(|_| entrada_invalida())?;
    let resultado = if let Some(base) = solicitud.get("base") {
        let empresa = id(&solicitud, "empresa")?;
        let usuario = id(&solicitud, "usuario")?;
        let mut repositorio = PreferenciasMysql::conectar(base)?;
        let mut resultado = match solicitud["modo"].as_str() {
            Some("leer") => {
                solicitud["preferencias"] = repositorio.leer(empresa, usuario)?;
                resolver(&solicitud)?
            }
            Some("guardar") => {
                let resultado = resolver(&solicitud)?;
                repositorio.guardar(empresa, usuario, &resultado)?;
                resultado
            }
            _ => return Err(entrada_invalida()),
        };
        resultado["almacenamiento"] = json!("mysql");
        resultado
    } else {
        resolver(&solicitud)?
    };
    serde_json::to_writer(salida, &resultado)?;
    Ok(())
}

fn id(solicitud: &Value, campo: &str) -> io::Result<u64> {
    solicitud[campo]
        .as_u64()
        .filter(|&id| id != 0)
        .ok_or_else(entrada_invalida)
}

pub(crate) fn resolver(solicitud: &Value) -> io::Result<Value> {
    let guardar = match solicitud["modo"].as_str() {
        Some("leer") => false,
        Some("guardar") => true,
        _ => return Err(entrada_invalida()),
    };
    let grupos = solicitud["orden"]
        .as_object()
        .ok_or_else(entrada_invalida)?;
    let graficos = solicitud["graficos"]
        .as_array()
        .ok_or_else(entrada_invalida)?;
    let preferencias = &solicitud["preferencias"];
    let solicitado = preferencias["distribucion"].as_object();
    if guardar && !solicitado.is_some_and(|distribucion| distribucion.len() == grupos.len()) {
        return Err(entrada_invalida());
    }

    let mut distribucion = Map::new();
    for (grupo, catalogo) in grupos {
        let permitidos = catalogo.as_array().ok_or_else(entrada_invalida)?;
        let seleccion = solicitado
            .and_then(|valor| valor.get(grupo))
            .and_then(Value::as_array);
        let mut orden = Vec::with_capacity(permitidos.len());
        if let Some(seleccion) = seleccion {
            for valor in seleccion {
                if permitidos.contains(valor) && !orden.contains(valor) {
                    orden.push(valor.clone());
                }
            }
        }

        if guardar
            && !seleccion.is_some_and(|valores| {
                valores.len() == permitidos.len() && valores.len() == orden.len()
            })
        {
            return Err(entrada_invalida());
        }
        for valor in permitidos {
            if !orden.contains(valor) {
                orden.push(valor.clone());
            }
        }
        distribucion.insert(grupo.clone(), Value::Array(orden));
    }

    let grafico = &preferencias["grafico"];
    let grafico = if graficos.contains(grafico) {
        grafico.clone()
    } else if guardar {
        return Err(entrada_invalida());
    } else if graficos
        .iter()
        .any(|tipo| tipo.as_str() == Some(GRAFICO_INICIAL))
    {
        json!(GRAFICO_INICIAL)
    } else {
        json!("line")
    };
    Ok(json!({ "distribucion": distribucion, "grafico": grafico }))
}

fn entrada_invalida() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Preferencias del panel inválidas",
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn conserva_el_orden_guardado_y_rellena_elementos_nuevos() {
        let solicitud = json!({
            "modo": "leer",
            "orden": {"indicadores": ["ventas", "compras", "bancos"], "paneles": ["alertas"]},
            "graficos": ["line", "bar"],
            "preferencias": {
                "distribucion": {"indicadores": ["compras", "obsoleto", "compras"], "paneles": null},
                "grafico": "obsoleto"
            }
        });
        assert_eq!(
            resolver(&solicitud).unwrap(),
            json!({
                "distribucion": { "indicadores": ["compras", "ventas", "bancos"], "paneles": ["alertas"] },
                "grafico": "line"
            })
        );
    }

    #[test]
    fn inicia_en_area_y_conserva_un_tipo_guardado() {
        let mut solicitud = json!({
            "modo": "leer",
            "orden": {"paneles": ["tendencia"]},
            "graficos": ["line", "bar", "scatter", "area"],
        });
        assert_eq!(resolver(&solicitud).unwrap()["grafico"], "area");

        solicitud["preferencias"] = json!({"grafico": "line"});
        assert_eq!(resolver(&solicitud).unwrap()["grafico"], "line");
    }

    #[test]
    fn guardar_exige_una_permutacion_completa_y_un_grafico_valido() {
        let solicitud = json!({
            "modo": "guardar",
            "orden": {"indicadores": ["ventas", "compras"], "paneles": ["alertas"]},
            "graficos": ["line", "bar"],
            "preferencias": {"distribucion": {"indicadores": ["compras", "ventas"], "paneles": ["alertas"]}, "grafico": "bar"}
        });
        assert_eq!(resolver(&solicitud).unwrap(), solicitud["preferencias"]);

        let mut duplicada = solicitud.clone();
        duplicada["preferencias"]["distribucion"]["indicadores"] = json!(["compras", "compras"]);
        let mut incompleta = solicitud.clone();
        incompleta["preferencias"]["distribucion"]["paneles"] = json!([]);
        let mut grupo_ajeno = solicitud.clone();
        grupo_ajeno["preferencias"]["distribucion"]["otros"] = json!([]);
        let mut grafico_invalido = solicitud;
        grafico_invalido["preferencias"]["grafico"] = json!("otro");
        for invalida in [duplicada, incompleta, grupo_ajeno, grafico_invalido] {
            assert_eq!(
                resolver(&invalida).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }
}
