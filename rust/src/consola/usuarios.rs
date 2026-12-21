use std::{
    collections::HashMap,
    env,
    io::{self, IsTerminal, Write},
    path::Path,
};

use crate::{
    correo, credenciales,
    modulos::empresas::insertar_id,
    nativo,
    persistencia::{Conexion, Consulta},
};

use super::{entrada, falla_base, transaccion};

pub(super) const USO: &str =
    "aitrol:usuario-crear <correo> <nombre> [--administrador [--clave-inicial]]";

pub(super) struct Solicitud {
    correo: String,
    nombre: String,
    administrador: bool,
    temporal: bool,
}

impl Solicitud {
    pub(super) fn leer(argumentos: &[String]) -> io::Result<Self> {
        let mut posicionales = Vec::new();
        let mut administrador = false;
        let mut temporal = false;
        for argumento in argumentos {
            match argumento.as_str() {
                "--administrador" if !administrador => administrador = true,
                "--clave-inicial" if !temporal => temporal = true,
                texto if !texto.starts_with('-') => posicionales.push(texto),
                _ => return Err(entrada(USO)),
            }
        }
        let [direccion, nombre] = posicionales.as_slice() else {
            return Err(entrada(USO));
        };
        let correo = direccion.trim().to_ascii_lowercase();
        let nombre = nombre.trim().to_owned();
        if !credenciales::correo_valido(&correo) {
            return Err(entrada("Indica un correo electrónico válido."));
        }
        if nombre.is_empty() || nombre.chars().count() > 255 || nombre.chars().any(char::is_control)
        {
            return Err(entrada("Ingresa un nombre de hasta 255 caracteres."));
        }
        if temporal && !administrador {
            return Err(entrada(
                "La opción --clave-inicial requiere --administrador.",
            ));
        }
        Ok(Self {
            correo,
            nombre,
            administrador,
            temporal,
        })
    }

    pub(super) fn clave(&self, no_interactivo: bool) -> io::Result<String> {
        if !self.administrador {
            return credenciales::secreto_recuperacion().map_err(|_| falla_base());
        }
        if no_interactivo || !io::stdin().is_terminal() {
            return Err(entrada(
                "Ejecuta el comando en una terminal interactiva para ingresar la contraseña.",
            ));
        }
        let clave = leer_secreto("Contraseña")?;
        let confirmacion = leer_secreto("Repite la contraseña")?;
        validar_clave(&clave, &confirmacion, self.temporal)?;
        Ok(clave)
    }

    pub(super) fn ejecutar(
        self,
        db: &mut Conexion,
        clave: &str,
        proyecto: &Path,
        perfil: &HashMap<String, String>,
    ) -> io::Result<String> {
        transaccion(db, |db| {
            crear_en(
                db,
                &self.correo,
                &self.nombre,
                clave,
                self.administrador,
                false,
                self.temporal || !self.administrador,
            )
        })?;
        if self.administrador {
            return Ok("Administrador creado.".into());
        }
        let local = dotenvy::from_path_iter(proyecto.join(".env"))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|(clave, _)| {
                matches!(
                    clave.as_str(),
                    "MAIL_MAILER"
                        | "MAIL_FROM_ADDRESS"
                        | "AITROL_SENDMAIL_PATH"
                        | "AITROL_PUBLIC_ORIGIN"
                )
            })
            .collect::<HashMap<_, _>>();
        let valor = |clave: &str| {
            env::var(clave)
                .ok()
                .or_else(|| perfil.get(clave).cloned())
                .or_else(|| local.get(clave).cloned())
                .unwrap_or_default()
        };
        let transporte = correo::Configuracion::leer(&valor);
        let mensaje = if !transporte.disponible() {
            "Configura el correo saliente para enviar la invitación."
        } else if let Ok((_, origen)) = nativo::origen_publico(&valor("AITROL_PUBLIC_ORIGIN")) {
            transporte.invitar(db, &self.correo, &origen).unwrap_or(
                "La invitación quedó pendiente. Puedes reenviarla desde la lista de usuarios.",
            )
        } else {
            "Configura AITROL_PUBLIC_ORIGIN para enviar el enlace de invitación."
        };
        Ok(format!("Usuario creado. {mensaje}"))
    }
}

fn validar_clave(clave: &str, confirmacion: &str, temporal: bool) -> io::Result<()> {
    if !temporal || clave.chars().count() >= 12 {
        return credenciales::validar_nueva(clave, confirmacion)
            .map_err(|(_, mensaje)| entrada(mensaje));
    }
    if clave.chars().count() < 8 || clave.len() > 72 || clave.contains('\0') {
        return Err(entrada(
            "Usa al menos 8 caracteres para una contraseña temporal, hasta 72 bytes.",
        ));
    }
    if clave != confirmacion {
        return Err(entrada("Las contraseñas no coinciden."));
    }
    Ok(())
}

/// Persiste la persona y su cuenta de forma conjunta. El llamante abre la transacción.
pub(super) fn crear_en(
    db: &mut Conexion,
    correo: &str,
    nombre: &str,
    clave: &str,
    administrador: bool,
    global: bool,
    temporal: bool,
) -> io::Result<u64> {
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM users WHERE LOWER(email)=? FOR UPDATE",
            (correo,),
        )
        .map_err(|_| falla_base())?
        .is_some()
    {
        return Err(entrada("Ya existe una cuenta con ese correo electrónico."));
    }
    let hash = bcrypt::hash_with_result(clave, 12)
        .map_err(|_| entrada("No se pudo proteger la contraseña."))?
        .format_for_version(bcrypt::Version::TwoY);
    let marca = db.sql("UTC_TIMESTAMP()", "CURRENT_TIMESTAMP AT TIME ZONE 'UTC'");
    let persona = insertar_id(
        db,
        &format!(
            "INSERT INTO personas(nombre,email,created_at,updated_at) VALUES (?,?,{marca},{marca})"
        ),
        (nombre, correo),
    )
    .map_err(|_| falla_base())?;
    insertar_id(db, &format!("INSERT INTO users(id_persona,name,email,password,activo,is_admin,is_admin_global,debe_cambiar_clave,created_at,updated_at)
        VALUES (?,?,?,?,TRUE,?,?,?,{marca},{marca})"), (persona,nombre,correo,hash,administrador,global,temporal)).map_err(|_| falla_base())
}

fn leer_secreto(mensaje: &str) -> io::Result<String> {
    eprint!("{mensaje}: ");
    io::stderr().flush()?;
    let modo = OcultarEntrada::nuevo()?;
    let mut clave = String::new();
    let resultado = io::stdin().read_line(&mut clave);
    drop(modo);
    eprintln!();
    if resultado? == 0 {
        return Err(entrada("No se recibió una contraseña."));
    }
    if clave.ends_with('\n') {
        clave.pop();
    }
    if clave.ends_with('\r') {
        clave.pop();
    }
    Ok(clave)
}

#[cfg(unix)]
struct OcultarEntrada(String);

#[cfg(unix)]
impl OcultarEntrada {
    fn nuevo() -> io::Result<Self> {
        use std::process::{Command, Stdio};
        let estado = Command::new("/usr/bin/stty")
            .arg("-g")
            .stdin(Stdio::inherit())
            .output()?;
        if !estado.status.success() {
            return Err(entrada("No se pudo proteger la entrada de contraseña."));
        }
        let estado = String::from_utf8(estado.stdout)
            .map_err(io::Error::other)?
            .trim()
            .to_owned();
        let guardia = Self(estado);
        if !Command::new("/usr/bin/stty")
            .arg("-echo")
            .status()?
            .success()
        {
            return Err(entrada("No se pudo proteger la entrada de contraseña."));
        }
        Ok(guardia)
    }
}

#[cfg(unix)]
impl Drop for OcultarEntrada {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/usr/bin/stty")
            .arg(&self.0)
            .status();
    }
}

#[cfg(windows)]
type Manija = *mut std::ffi::c_void;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(n: u32) -> Manija;
    fn GetConsoleMode(manija: Manija, modo: *mut u32) -> i32;
    fn SetConsoleMode(manija: Manija, modo: u32) -> i32;
}

#[cfg(windows)]
struct OcultarEntrada(Manija, u32);

#[cfg(windows)]
impl OcultarEntrada {
    fn nuevo() -> io::Result<Self> {
        let manija = unsafe { GetStdHandle(-10i32 as u32) };
        let mut modo = 0;
        if unsafe { GetConsoleMode(manija, &mut modo) } == 0
            || unsafe { SetConsoleMode(manija, modo & !4) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(manija, modo))
    }
}

#[cfg(windows)]
impl Drop for OcultarEntrada {
    fn drop(&mut self) {
        unsafe {
            SetConsoleMode(self.0, self.1);
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn exige_datos_y_contrasenas_validas() {
        let leer = |args: &[&str]| {
            Solicitud::leer(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
        };
        let solicitud = leer(&[
            "ADMIN@EXAMPLE.INVALID",
            "Nombre",
            "--administrador",
            "--clave-inicial",
        ])
        .unwrap();
        assert_eq!(solicitud.correo, "admin@example.invalid");
        assert!(solicitud.clave(true).is_err());
        assert!(leer(&["admin@example.invalid", "Nombre", "--clave-inicial"]).is_err());
        assert!(leer(&["dato inválido", "Nombre"]).is_err());
        assert!(leer(&["a@example.invalid", " "]).is_err());
        assert!(validar_clave("ocho1234", "ocho1234", true).is_ok());
        assert!(validar_clave("ocho1234", "ocho1234", false).is_err());
        assert!(validar_clave("ocho1234", "otro1234", true).is_err());
    }
}
