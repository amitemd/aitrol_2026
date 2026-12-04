use std::io::{self, Read, Write};

use aitrol::accesos::{
    ContextoAutorizado, Credencial, Empresa, OrigenPermiso, ReglaPermiso, UsuarioAutenticado,
};
use serde_json::{Map, Value};

pub fn resolver(entrada: impl Read, salida: impl Write) -> io::Result<()> {
    let mut datos = Vec::new();
    entrada.take(1_048_577).read_to_end(&mut datos)?;
    if datos.len() > 1_048_576 {
        return Err(entrada_invalida());
    }
    let solicitud: Value = serde_json::from_slice(&datos).map_err(|_| entrada_invalida())?;
    serde_json::to_writer(salida, &calcular(&solicitud)?)?;
    Ok(())
}

fn calcular(solicitud: &Value) -> io::Result<Value> {
    let usuario = solicitud["usuario"]
        .as_u64()
        .filter(|&id| id > 0)
        .ok_or_else(entrada_invalida)?;
    let empresa = solicitud["empresa"]
        .as_u64()
        .filter(|&id| id > 0)
        .ok_or_else(entrada_invalida)?;
    let contexto = ContextoAutorizado::validar(
        UsuarioAutenticado {
            id: usuario,
            id_empresa: Some(empresa),
            administrador: false,
            debe_cambiar_clave: false,
        },
        Some(Empresa {
            id: empresa,
            configuracion_inicial_pendiente: false,
        }),
        Credencial::SesionWeb,
        None,
        "dashboard",
    )
    .map_err(|_| entrada_invalida())?;
    let mut reglas = Vec::new();
    for (campo, origen) in [
        ("directos", OrigenPermiso::Directo),
        ("roles", OrigenPermiso::Rol),
    ] {
        let grupos = &solicitud[campo];
        if grupos.as_array().is_some_and(Vec::is_empty) {
            continue;
        }
        for (opcion, acciones) in grupos.as_object().ok_or_else(entrada_invalida)? {
            for (accion, permitido) in acciones.as_object().ok_or_else(entrada_invalida)? {
                reglas.push(ReglaPermiso {
                    id_usuario: usuario,
                    id_empresa: empresa,
                    opcion,
                    accion,
                    origen,
                    permitido: permitido.as_bool().ok_or_else(entrada_invalida)?,
                });
            }
        }
    }

    let mut efectivos = Map::new();
    for regla in &reglas {
        if let Value::Object(acciones) = efectivos
            .entry(regla.opcion)
            .or_insert_with(|| Value::Object(Map::new()))
        {
            acciones.entry(regla.accion).or_insert_with(|| {
                Value::Bool(contexto.permite(regla.opcion, regla.accion, &reglas))
            });
        }
    }
    Ok(Value::Object(efectivos))
}

fn entrada_invalida() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "Entrada de permisos inválida")
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    #[test]
    fn deniega_por_regla_directa_padre_aunque_el_rol_permitiera_el_hijo() {
        let permisos = calcular(&json!({
            "usuario": 1, "empresa": 2,
            "directos": {"ventas": {"leer": false}, "ventas.facturas.crear": {"leer": true}},
            "roles": {"ventas.facturas": {"leer": true, "escribir": true}}
        }))
        .unwrap();
        assert_eq!(
            permisos,
            json!({
                "ventas": {"leer": false},
                "ventas.facturas": {"leer": false, "escribir": true},
                "ventas.facturas.crear": {"leer": true}
            })
        );
    }

    #[test]
    fn sin_reglas_devuelve_un_mapa_vacio_y_rechaza_reglas_malformadas() {
        assert_eq!(
            calcular(&json!({"usuario": 1, "empresa": 2, "directos": [], "roles": []})).unwrap(),
            json!({})
        );
        assert!(calcular(&json!({"usuario": 1, "empresa": 2, "directos": {"ventas": {"leer": 1}}, "roles": []})).is_err());
    }
}
