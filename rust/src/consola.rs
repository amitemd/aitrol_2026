pub(crate) mod esquema;
mod geonames;
mod migraciones_datos;
mod recurrencias;
mod respaldo;
mod tokens;
mod usuarios;
mod vademecum;
mod zip_archivo;
#[cfg(test)]
pub(crate) use zip_archivo::zip_prueba;

use std::{
    env,
    ffi::{OsStr, OsString},
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

use crate::{nativo, persistencia::Conexion};

pub(crate) fn reconoce(comando: &OsStr) -> bool {
    comando == "esquema-postgresql"
        || comando == "respaldo-postgresql"
        || comando == "respaldo-integral"
        || comando == "aitrol:mantenimiento-procesar"
        || comando == "aitrol:importaciones-procesar"
        || comando == "aitrol:facturas-programar"
        || comando == "aitrol:enlace-recuperacion"
        || comando == "aitrol:menu"
        || comando == "aitrol:usuario-crear"
        || comando == "ubicaciones:importar"
        || comando == "ambulatorio:vademecum-fda"
        || comando.to_str().is_some_and(tokens::reconoce)
}

enum Tarea {
    Recurrencias,
    Credencial(tokens::Operacion),
    Vademecum(PathBuf),
    Recuperacion { correo: String, codigo: bool },
    Menu(bool),
    Usuario(usuarios::Solicitud, String),
    Ubicaciones(geonames::Solicitud),
}

pub(crate) fn ejecutar(
    comando: &OsStr,
    argumentos: impl Iterator<Item = OsString>,
) -> io::Result<ExitCode> {
    if comando == "esquema-postgresql" {
        return esquema::ejecutar(argumentos);
    }
    if comando == "respaldo-postgresql" {
        return respaldo::ejecutar(argumentos);
    }
    if comando == "respaldo-integral" {
        return respaldo::integral::ejecutar(argumentos);
    }
    if comando == "aitrol:mantenimiento-procesar" {
        return crate::modulos::configuracion::mantenimiento::procesar(argumentos);
    }
    if comando == "aitrol:importaciones-procesar" {
        return crate::modulos::configuracion::importaciones::procesar_cola(argumentos);
    }
    let mut no_interactivo = false;
    let argumentos = argumentos
        .filter(|valor| {
            if valor == "--no-interaction" || valor == "-n" {
                no_interactivo = true;
                false
            } else {
                true
            }
        })
        .map(|valor| {
            valor
                .into_string()
                .map_err(|_| entrada("Los argumentos deben ser texto válido."))
        })
        .collect::<io::Result<Vec<_>>>()?;
    let comando = comando
        .to_str()
        .ok_or_else(|| entrada("Comando desconocido."))?;
    if matches!(argumentos.as_slice(), [opcion] if matches!(opcion.as_str(), "--help" | "-h")) {
        let ejemplo = match comando {
            "aitrol:facturas-programar" => "aitrol:facturas-programar",
            "aitrol:enlace-recuperacion" => "aitrol:enlace-recuperacion <correo> [--codigo]",
            "ambulatorio:vademecum-fda" => "ambulatorio:vademecum-fda <ndctext.zip>",
            "aitrol:menu" => "aitrol:menu [--restaurar]",
            "aitrol:usuario-crear" => usuarios::USO,
            "ubicaciones:importar" => geonames::USO,
            _ => {
                let modulo = if comando.starts_with("comercial:") {
                    " <ventas|compras>"
                } else {
                    ""
                };
                if comando.ends_with(":revocar-token") {
                    writeln!(io::stdout().lock(), "Uso: {comando}{modulo} <correo> <id>")?;
                } else {
                    writeln!(
                        io::stdout().lock(),
                        "Uso: {comando}{modulo} <correo> <nombre> [--dias=N] [opciones del módulo]"
                    )?;
                }
                return Ok(ExitCode::SUCCESS);
            }
        };
        writeln!(io::stdout().lock(), "Uso: {ejemplo}")?;
        return Ok(ExitCode::SUCCESS);
    }
    let tarea = match comando {
        "aitrol:facturas-programar" if argumentos.is_empty() => Tarea::Recurrencias,
        "aitrol:facturas-programar" => return Err(entrada("Uso: aitrol:facturas-programar")),
        "aitrol:menu" if argumentos.is_empty() => Tarea::Menu(false),
        "aitrol:menu" if argumentos == ["--restaurar"] => Tarea::Menu(true),
        "aitrol:menu" => return Err(entrada("Uso: aitrol:menu [--restaurar]")),
        "aitrol:usuario-crear" => {
            let solicitud = usuarios::Solicitud::leer(&argumentos)?;
            let clave = solicitud.clave(no_interactivo)?;
            Tarea::Usuario(solicitud, clave)
        }
        "ubicaciones:importar" => Tarea::Ubicaciones(geonames::Solicitud::leer(&argumentos)?),
        "aitrol:enlace-recuperacion" => {
            let (correo, codigo) = match argumentos.as_slice() {
                [correo] => (correo, false),
                [correo, opcion] if opcion == "--codigo" => (correo, true),
                _ => {
                    return Err(entrada(
                        "Uso: aitrol:enlace-recuperacion <correo> [--codigo]",
                    ));
                }
            };
            let correo = correo.trim().to_ascii_lowercase();
            if !crate::credenciales::correo_valido(&correo) {
                return Err(entrada("Indica un correo electrónico válido."));
            }
            Tarea::Recuperacion { correo, codigo }
        }
        "ambulatorio:vademecum-fda" => {
            let [archivo] = argumentos.as_slice() else {
                return Err(entrada("Uso: ambulatorio:vademecum-fda <ndctext.zip>"));
            };
            Tarea::Vademecum(PathBuf::from(archivo))
        }
        _ => Tarea::Credencial(tokens::Operacion::interpretar(comando, argumentos)?),
    };
    let proyecto = env::var_os("AITROL_PROJECT_ROOT")
        .map(PathBuf::from)
        .map_or_else(env::current_dir, Ok)?;
    let perfil = nativo::leer_perfil(&nativo::perfil_local(&proyecto))?;
    let base = nativo::configurar_base(&perfil)?;
    let mut db = Conexion::abrir(base)
        .map_err(|_| io::Error::other("No se pudo conectar a la base de Aitrol."))?;
    let mensaje = match tarea {
        Tarea::Credencial(tarea) => tarea.ejecutar(&mut db)?,
        Tarea::Recuperacion { correo, codigo } => {
            let crate::credenciales::CodigoRecuperacion::Emitido(token) =
                crate::credenciales::emitir_recuperacion(&mut db, &correo, false)
                    .map_err(|_| falla_base())?
            else {
                return Err(entrada("No se encontró una cuenta activa con ese correo."));
            };
            if codigo {
                token
            } else {
                // El código sirve también cuando aún no se ha configurado el origen público.
                let origen = env::var("AITROL_PUBLIC_ORIGIN")
                    .ok()
                    .or_else(|| perfil.get("AITROL_PUBLIC_ORIGIN").cloned())
                    .filter(|o| o.starts_with("http://") || o.starts_with("https://"));
                match origen {
                    Some(origen) => format!(
                        "{}/reset-password/{}?email={}",
                        origen.trim_end_matches('/'),
                        token,
                        crate::correo::codificar(&correo)
                    ),
                    None => format!("Código de recuperación: {token}"),
                }
            }
        }
        Tarea::Recurrencias => {
            let (hoy, _) =
                crate::modulos::panel::infraestructura::fecha(&mut db).map_err(|_| falla_base())?;
            let total = recurrencias::generar(&mut db, &hoy)?;
            format!("Borradores preparados: {total}")
        }
        Tarea::Vademecum(archivo) => {
            let total = vademecum::importar(&mut db, &archivo)?;
            format!("Presentaciones FDA importadas o actualizadas: {total}.")
        }
        Tarea::Menu(restaurar) => {
            let (mensajes, completo) =
                crate::modulos::configuracion::admin_menu::diagnosticar_catalogo(
                    &mut db, restaurar,
                )?;
            for mensaje in mensajes {
                writeln!(io::stdout().lock(), "{mensaje}")?;
            }
            if !completo {
                return Ok(ExitCode::FAILURE);
            }
            "Las rutas y opciones de los módulos revisados están registradas.".into()
        }
        Tarea::Usuario(solicitud, clave) => {
            solicitud.ejecutar(&mut db, &clave, &proyecto, &perfil)?
        }
        Tarea::Ubicaciones(solicitud) => {
            let [paises, provincias, ciudades] = solicitud.ejecutar(&mut db, &proyecto)?;
            format!(
                "{paises} países, {provincias} provincias o estados y {ciudades} ciudades. Datos de GeoNames (CC BY 4.0)."
            )
        }
    };
    writeln!(io::stdout().lock(), "{mensaje}")?;
    Ok(ExitCode::SUCCESS)
}

fn entrada(mensaje: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, mensaje)
}

fn falla_base() -> io::Error {
    io::Error::other("No se pudo completar la operación en la base de Aitrol.")
}

fn transaccion<T>(
    db: &mut Conexion,
    operacion: impl FnOnce(&mut Conexion) -> io::Result<T>,
) -> io::Result<T> {
    struct ErrorOperacion(io::Error);
    impl From<mysql::Error> for ErrorOperacion {
        fn from(_: mysql::Error) -> Self {
            Self(falla_base())
        }
    }
    db.escritura(|db| operacion(db).map_err(ErrorOperacion))
        .map_err(|error| error.0)
}

#[cfg(test)]
mod pruebas;
