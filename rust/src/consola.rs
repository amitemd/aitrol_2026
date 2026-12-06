mod recurrencias;
mod tokens;
mod vademecum;

use std::{
    env,
    ffi::{OsStr, OsString},
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

use crate::{nativo, persistencia::Conexion};

pub(crate) fn reconoce(comando: &OsStr) -> bool {
    comando == "aitrol:facturas-programar"
        || comando == "ambulatorio:vademecum-fda"
        || comando.to_str().is_some_and(tokens::reconoce)
}

enum Tarea {
    Recurrencias,
    Credencial(tokens::Operacion),
    Vademecum(PathBuf),
}

pub(crate) fn ejecutar(
    comando: &OsStr,
    argumentos: impl Iterator<Item = OsString>,
) -> io::Result<ExitCode> {
    let argumentos = argumentos
        .filter(|valor| valor != "--no-interaction" && valor != "-n")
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
            "ambulatorio:vademecum-fda" => "ambulatorio:vademecum-fda <ndctext.zip>",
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
