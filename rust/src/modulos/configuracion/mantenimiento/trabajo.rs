//! Trabajador de la cola de mantenimiento del motor nativo.
use std::{
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Output, Stdio},
    thread,
    time::{Duration, Instant, SystemTime},
};

use crate::{
    consola::esquema, modulos::panel::infraestructura::Cuenta, nativo, persistencia::Conexion,
};

use super::{
    RECEPTOR, SERVICIO, SOLICITUD,
    cola::{self, Configuracion, Solicitud},
    estado_unidad, problema_reinicio, registrar_solicitud, systemctl, systemd_disponible,
};

fn fallo(_: mysql::Error) -> io::Error {
    io::Error::other("No se pudo procesar la cola de mantenimiento en PostgreSQL.")
}

fn denegado(mensaje: &str) -> io::Error {
    io::Error::other(mensaje)
}

fn ejecutar_solicitud(
    db: &mut Conexion,
    proyecto: &Path,
    configuracion: Configuracion,
    solicitud: &Solicitud,
) -> io::Result<String> {
    let autorizado = match solicitud.usuario {
        Some(usuario) => Cuenta::cargar(db, usuario)
            .map_err(fallo)?
            .is_some_and(|c| c.es_global()),
        None => false,
    };
    if !autorizado {
        return Err(denegado(
            "El usuario ya no tiene autorización para administrar el servidor.",
        ));
    }
    if solicitud.accion == "reiniciar" {
        if !configuracion.web {
            return Err(denegado("El reinicio desde la cola fue deshabilitado."));
        }
        return reiniciar();
    }
    let accion = cola::accion(&solicitud.accion).ok_or_else(|| {
        denegado(
            "Esta acción corresponde al mantenimiento de Laravel o ya no está disponible en Rust.",
        )
    })?;
    if !configuracion.permite(accion) {
        return Err(denegado(
            "Esta acción fue deshabilitada antes de ejecutarse.",
        ));
    }
    match accion.clave {
        "migrar" => esquema::aplicar_mantenimiento(db),
        "estadisticas" => esquema::estadisticas_mantenimiento(db),
        "git" => actualizar_codigo(proyecto),
        _ => Err(denegado("Acción de mantenimiento desconocida.")),
    }
}

fn procesar_cola(
    db: &mut Conexion,
    proyecto: &Path,
    configuracion: Configuracion,
) -> io::Result<Option<(u64, bool, String)>> {
    if !cola::disponible(db).map_err(fallo)? {
        return Ok(None);
    }
    let Some(solicitud) = cola::tomar(db).map_err(fallo)? else {
        return Ok(None);
    };
    let (correcto, detalle) = match ejecutar_solicitud(db, proyecto, configuracion, &solicitud) {
        Ok(detalle) => (true, detalle),
        Err(error) => (false, error.to_string()),
    };
    if !cola::finalizar(db, solicitud.id, correcto, &detalle).map_err(fallo)? {
        return Err(denegado(
            "La solicitud perdió su reserva. Comprueba su estado antes de reintentar.",
        ));
    }
    Ok(Some((solicitud.id, correcto, detalle)))
}

pub(crate) fn procesar(argumentos: impl Iterator<Item = OsString>) -> io::Result<ExitCode> {
    let argumentos: Vec<_> = argumentos
        .filter(|a| a != "--no-interaction" && a != "-n")
        .collect();
    if matches!(argumentos.as_slice(), [opcion] if opcion == "--help" || opcion == "-h") {
        println!("Uso: aitrol aitrol:mantenimiento-procesar");
        return Ok(ExitCode::SUCCESS);
    }
    if !argumentos.is_empty() {
        return Err(denegado("Uso: aitrol aitrol:mantenimiento-procesar"));
    }
    let proyecto = env::var_os("AITROL_PROJECT_ROOT")
        .map(PathBuf::from)
        .map_or_else(env::current_dir, Ok)?;
    let configuracion = Configuracion::leer(&proyecto);
    let perfil = nativo::leer_perfil(&nativo::perfil_local(&proyecto))?;
    let base = nativo::configurar_base(&perfil)?;
    if base.es_maria() {
        return Err(denegado(cola::POSTGRESQL_REQUERIDO));
    }
    let mut db = Conexion::abrir(base).map_err(fallo)?;
    let resultado = procesar_cola(&mut db, &proyecto, configuracion);
    if configuracion.web && systemd_disponible() {
        if let Err(error) = publicar_estado(&proyecto) {
            eprintln!("Mantenimiento: no se pudo publicar el estado del servicio: {error}");
        }
    }
    if let Some((id, correcto, detalle)) = resultado? {
        println!(
            "Solicitud de mantenimiento #{id} ({}). {detalle}",
            if correcto { "completada" } else { "fallida" }
        );
    }
    Ok(ExitCode::SUCCESS)
}

#[derive(Debug)]
struct Unidad {
    carga: String,
    estado: String,
    invocacion: Option<String>,
}

impl Unidad {
    fn leer(salida: &str) -> Option<Self> {
        let campo = |nombre: &str| {
            salida
                .lines()
                .filter_map(|linea| linea.split_once('='))
                .find_map(|(clave, valor)| (clave == nombre).then(|| valor.trim().to_owned()))
        };
        let invocacion = campo("InvocationID").filter(|id| {
            id.len() == 32
                && id.bytes().all(|b| b.is_ascii_hexdigit())
                && id.bytes().any(|b| b != b'0')
        });
        Some(Self {
            carga: campo("LoadState")?,
            estado: campo("ActiveState")?,
            invocacion,
        })
    }

    fn verificable(&self) -> bool {
        self.carga == "loaded"
            && (matches!(self.estado.as_str(), "inactive" | "failed")
                || self.estado == "active" && self.invocacion.is_some())
    }

    fn nueva_invocacion(&self, anterior: &Self, pendiente: bool) -> bool {
        !pendiente
            && self.verificable()
            && self.estado == "active"
            && self.invocacion != anterior.invocacion
    }
}

fn unidad_principal() -> Option<Unidad> {
    if !systemd_disponible() {
        return None;
    }
    let salida = systemctl(&[
        "--no-pager",
        "show",
        "--property=LoadState,ActiveState,InvocationID",
        SERVICIO,
    ])
    .ok()?;
    if !salida.status.success() {
        return None;
    }
    Unidad::leer(&String::from_utf8(salida.stdout).ok()?)
}

fn reiniciar() -> io::Result<String> {
    let ruta = Path::new(SOLICITUD);
    let anterior = unidad_principal()
        .filter(Unidad::verificable)
        .ok_or_else(|| {
            denegado("Espera a que systemd informe un estado estable de Aitrol Rust.")
        })?;
    if let Some(problema) = problema_reinicio(
        ruta,
        Some(&(anterior.carga.clone(), anterior.estado.clone())),
    ) {
        return Err(denegado(problema));
    }
    registrar_solicitud(ruta).map_err(|_| {
        denegado("No se pudo registrar el reinicio. Comprueba si existe una solicitud pendiente.")
    })?;
    let limite = Instant::now() + Duration::from_secs(90);
    while Instant::now() < limite {
        thread::sleep(Duration::from_millis(500));
        if unidad_principal().is_some_and(|actual| {
            actual.nueva_invocacion(&anterior, ruta.symlink_metadata().is_ok())
        }) {
            return Ok("Reinicio verificado. Aitrol Rust está activo con una nueva ejecución del servicio.".into());
        }
    }
    Err(denegado(
        "No se pudo confirmar el reinicio. Revisa aitrol-rust.service y el receptor antes de reintentar.",
    ))
}

fn publicar_estado(proyecto: &Path) -> io::Result<()> {
    let principal = unidad_principal();
    let solicitud = Path::new(SOLICITUD);
    let canal = if !principal.as_ref().is_some_and(Unidad::verificable) {
        "unidad"
    } else if !estado_unidad(RECEPTOR)
        .is_some_and(|(carga, estado)| carga == "loaded" && estado == "active")
    {
        "receptor"
    } else if problema_reinicio(solicitud, estado_unidad(SERVICIO).as_ref()).is_some() {
        "permisos"
    } else if solicitud.symlink_metadata().is_ok() {
        "pendiente"
    } else {
        "listo"
    };
    let estado = principal.as_ref().map_or("unknown", |u| u.estado.as_str());
    let ts = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs();
    let datos = serde_json::json!({"servicio":SERVICIO,"ts":ts,"estado":estado,"canal":canal});
    let ruta = proyecto.join("storage/framework/aitrol-rust.json");
    let temporal = ruta.with_extension(format!(
        "json.{}",
        crate::modulos::configuracion::importaciones::identificador()
            .ok_or_else(|| denegado("No se pudo reservar el informe."))?
    ));
    let mut opciones = OpenOptions::new();
    opciones.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opciones.mode(0o644);
    }
    let mut archivo = opciones.open(&temporal)?;
    let resultado = (|| -> io::Result<()> {
        archivo.write_all(datos.to_string().as_bytes())?;
        archivo.sync_all()?;
        drop(archivo);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temporal, fs::Permissions::from_mode(0o644))?;
        }
        fs::rename(&temporal, &ruta)
    })();
    if resultado.is_err() {
        let _ = fs::remove_file(&temporal);
    }
    resultado
}

fn nombre_git(nombre: &str, rama: bool) -> bool {
    !nombre.is_empty()
        && nombre.len() <= 128
        && nombre.as_bytes()[0].is_ascii_alphanumeric()
        && nombre.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-') || rama && b == b'/'
        })
}

fn git(proyecto: &Path, argumentos: &[&str], segundos: u16) -> io::Result<Output> {
    #[cfg(target_os = "linux")]
    let mut orden = {
        let mut orden = Command::new("/usr/bin/timeout");
        orden.args(["--kill-after=2s", &format!("{segundos}s"), "/usr/bin/git"]);
        orden
    };
    #[cfg(not(target_os = "linux"))]
    let mut orden = {
        let _ = segundos;
        Command::new("git")
    };
    orden
        .args(argumentos)
        .current_dir(proyecto)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "Never")
        .stdin(Stdio::null())
        .output()
}

fn valor_git(salida: Output, fallo: &str) -> io::Result<String> {
    if !salida.status.success() {
        return Err(denegado(fallo));
    }
    String::from_utf8(salida.stdout)
        .map(|v| v.trim().to_owned())
        .map_err(|_| denegado(fallo))
}

fn actualizar_codigo(proyecto: &Path) -> io::Result<String> {
    if !estado_unidad("aitrol-rust-actualizar.timer")
        .is_some_and(|(carga, estado)| carga == "loaded" && estado == "active")
    {
        return Err(denegado(
            "El actualizador de Rust no está activo. Habilita aitrol-rust-actualizar.timer antes de actualizar el código.",
        ));
    }
    let entorno: std::collections::HashMap<_, _> = dotenvy::from_path_iter(proyecto.join(".env"))
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .collect();
    let obtener = |clave: &str, predeterminado: &str| {
        env::var(clave)
            .ok()
            .or_else(|| entorno.get(clave).cloned())
            .unwrap_or_else(|| predeterminado.into())
    };
    actualizar_git(
        proyecto,
        &obtener("AITROL_DEPLOY_REMOTO", "origin"),
        &obtener("AITROL_DEPLOY_RAMA", "main"),
        Some(Path::new(
            "/var/cache/aitrol-rust-actualizar/actualizacion.lock",
        )),
    )
}

fn actualizar_git(
    proyecto: &Path,
    remoto: &str,
    rama: &str,
    bloqueo: Option<&Path>,
) -> io::Result<String> {
    if !nombre_git(remoto, false) || !nombre_git(rama, true) {
        return Err(denegado(
            "La rama o el remoto de despliegue no son válidos.",
        ));
    }
    let ejecutar =
        |args: &[&str], segundos, fallo| valor_git(git(proyecto, args, segundos)?, fallo);
    let raiz = ejecutar(
        &["rev-parse", "--show-toplevel"],
        15,
        "Git no pudo comprobar la raíz del repositorio.",
    )?;
    if Path::new(&raiz).canonicalize()? != proyecto.canonicalize()? {
        return Err(denegado(
            "La carpeta de Aitrol debe ser la raíz del repositorio.",
        ));
    }
    if ejecutar(
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
        15,
        "Git no pudo identificar la rama activa.",
    )? != rama
    {
        return Err(denegado(
            "La rama activa debe coincidir con la configurada para el despliegue.",
        ));
    }
    ejecutar(
        &["remote", "get-url", remoto],
        15,
        "El remoto configurado no existe.",
    )?;
    if !ejecutar(
        &["status", "--porcelain", "--untracked-files=normal"],
        15,
        "Git no pudo comprobar los cambios locales.",
    )?
    .is_empty()
    {
        return Err(denegado(
            "El repositorio contiene cambios locales. Resuélvelos antes de actualizar.",
        ));
    }
    ejecutar(
        &["fetch", "--no-tags", remoto, &format!("refs/heads/{rama}")],
        90,
        "Git no pudo descargar la revisión autorizada.",
    )?;
    let revision = ejecutar(
        &["rev-parse", "--verify", "FETCH_HEAD^{commit}"],
        15,
        "Git no pudo identificar la revisión descargada.",
    )?;
    if !matches!(revision.len(), 40 | 64) || !revision.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(denegado("La revisión descargada no es válida."));
    }
    ejecutar(
        &["merge-base", "--is-ancestor", "HEAD", &revision],
        15,
        "La actualización requiere resolver una divergencia de la rama.",
    )?;
    let cambios = ejecutar(
        &[
            "diff",
            "--name-only",
            "HEAD",
            &revision,
            "--",
            "composer.json",
            "composer.lock",
            "package.json",
            "package-lock.json",
        ],
        15,
        "Git no pudo comprobar los cambios de dependencias.",
    )?;
    if !cambios.is_empty() {
        return Err(denegado(
            "La revisión cambia dependencias del proyecto. Usa el procedimiento de despliegue que prepara los recursos.",
        ));
    }
    if let Some(bloqueo) = bloqueo {
        let resultado = Command::new("/usr/bin/timeout")
            .args([
                "--kill-after=2s",
                "100s",
                "/usr/bin/flock",
                "-x",
                "-w",
                "15",
            ])
            .arg(bloqueo)
            .args(["/usr/bin/git", "merge", "--ff-only", "--no-edit", &revision])
            .current_dir(proyecto)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "Never")
            .stdin(Stdio::null())
            .output()?;
        valor_git(
            resultado,
            "No se pudo aplicar el avance rápido. El actualizador podría estar compilando esta instalación.",
        )?;
    } else {
        ejecutar(
            &["merge", "--ff-only", "--no-edit", &revision],
            90,
            "Git descargó la revisión, pero no pudo aplicar el avance rápido.",
        )?;
    }
    Ok(format!(
        "Código actualizado a {}. El actualizador de Rust compilará la revisión, comprobará PostgreSQL y publicará el binario al finalizar.",
        &revision[..12]
    ))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::{modulos::empresas::insertar_id, persistencia::Consulta};

    #[test]
    fn reinicio_exige_una_nueva_invocacion_y_el_retiro_de_la_solicitud() {
        let leer = |estado, id| {
            Unidad::leer(&format!(
                "LoadState=loaded\nActiveState={estado}\nInvocationID={id}\n"
            ))
            .unwrap()
        };
        let anterior = leer("active", "00000000000000000000000000000001");
        let nueva = leer("active", "00000000000000000000000000000002");
        assert!(!anterior.nueva_invocacion(&anterior, false));
        assert!(!nueva.nueva_invocacion(&anterior, true));
        assert!(nueva.nueva_invocacion(&anterior, false));
        assert!(!leer("active", "00000000000000000000000000000000").verificable());
        assert!(!leer("activating", "00000000000000000000000000000003").verificable());
    }

    #[test]
    fn la_actualizacion_solo_admite_ramas_y_remotos_configurados() {
        assert!(nombre_git("main", true) && nombre_git("release/2026.12", true));
        assert!(nombre_git("origin", false));
        assert!(!nombre_git("--upload-pack=otro", false));
        assert!(!nombre_git("otra/rama", false));
        assert!(!nombre_git("main; comando", true));
    }

    #[test]
    #[ignore = "requiere una base PostgreSQL aitrol_pruebas exclusiva y con el esquema actualizado"]
    fn trabajador_nativo_revalida_el_usuario_y_procesa_la_cola_en_postgresql() {
        let perfil = nativo::leer_perfil(&PathBuf::from(
            env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap(),
        ))
        .unwrap();
        assert_eq!(
            perfil.get("DB_DATABASE").map(String::as_str),
            Some("aitrol_pruebas")
        );
        let base = nativo::configurar_base(&perfil).unwrap();
        let mut db = Conexion::abrir(base.clone()).unwrap();
        assert_eq!(
            db.exec_first::<String, _>("SELECT current_database()", ())
                .unwrap()
                .as_deref(),
            Some("aitrol_pruebas")
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM ejecuciones_mantenimiento WHERE bloqueo=1",
                ()
            )
            .unwrap(),
            Some(0)
        );
        let usuario = |db: &mut Conexion, correo: &str, global: bool| {
            insertar_id(db,
            "INSERT INTO users(name,email,password,is_admin,is_admin_global,activo,debe_cambiar_clave) VALUES ('Prueba mantenimiento',?,'prueba',TRUE,?,TRUE,FALSE)", (correo, global)).unwrap()
        };
        let administrador = usuario(&mut db, "mantenimiento-global@example.invalid", true);
        let normal = usuario(&mut db, "mantenimiento-normal@example.invalid", false);
        let configuracion = Configuracion::desde(|clave| {
            (clave == "AITROL_MANTENIMIENTO_WEB").then(|| "true".into())
        });
        let proyecto = env::current_dir().unwrap();
        let migrar = cola::accion("migrar").unwrap();

        let id = cola::registrar(&mut db, migrar, administrador)
            .unwrap()
            .unwrap();
        assert!(cola::registrar(&mut db, migrar, normal).unwrap().is_none());
        let barrera = std::sync::Arc::new(std::sync::Barrier::new(2));
        let tomar = || {
            let base = base.clone();
            let barrera = barrera.clone();
            thread::spawn(move || {
                let mut db = Conexion::abrir(base).unwrap();
                barrera.wait();
                cola::tomar(&mut db).unwrap().map(|s| s.id)
            })
        };
        let a = tomar();
        let b = tomar();
        let reclamadas: Vec<_> = [a.join().unwrap(), b.join().unwrap()]
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(reclamadas, [id]);
        assert!(cola::finalizar(&mut db, id, true, "Prueba de concurrencia").unwrap());
        assert!(!cola::finalizar(&mut db, id, true, "Reintento").unwrap());

        let id = cola::registrar(&mut db, migrar, normal).unwrap().unwrap();
        let resultado = procesar_cola(&mut db, &proyecto, configuracion)
            .unwrap()
            .unwrap();
        assert_eq!((resultado.0, resultado.1), (id, false));
        assert!(resultado.2.contains("autorización"));
        let id = cola::registrar(&mut db, migrar, administrador)
            .unwrap()
            .unwrap();
        db.exec_drop("UPDATE users SET activo=FALSE WHERE id=?", (administrador,))
            .unwrap();
        let resultado = procesar_cola(&mut db, &proyecto, configuracion)
            .unwrap()
            .unwrap();
        assert_eq!((resultado.0, resultado.1), (id, false));
        db.exec_drop("UPDATE users SET activo=TRUE WHERE id=?", (administrador,))
            .unwrap();

        let id = cola::registrar(&mut db, migrar, administrador)
            .unwrap()
            .unwrap();
        let resultado = procesar_cola(&mut db, &proyecto, Configuracion::default())
            .unwrap()
            .unwrap();
        assert_eq!((resultado.0, resultado.1), (id, false));
        let id = cola::registrar(&mut db, migrar, administrador)
            .unwrap()
            .unwrap();
        let mut bloqueo = Conexion::abrir(base).unwrap();
        bloqueo
            .exec_drop("SELECT pg_advisory_lock(617241103192)", ())
            .unwrap();
        let resultado = procesar_cola(&mut db, &proyecto, configuracion)
            .unwrap()
            .unwrap();
        assert_eq!((resultado.0, resultado.1), (id, false));
        assert!(resultado.2.contains("en curso"));
        bloqueo
            .exec_drop("SELECT pg_advisory_unlock(617241103192)", ())
            .unwrap();
        let id = cola::registrar(&mut db, migrar, administrador)
            .unwrap()
            .unwrap();
        let resultado = procesar_cola(&mut db, &proyecto, configuracion)
            .unwrap()
            .unwrap();
        assert_eq!((resultado.0, resultado.1), (id, true), "{}", resultado.2);
        assert!(resultado.2.contains("migraciones"));

        let estadisticas = cola::accion("estadisticas").unwrap();
        let id = cola::registrar(&mut db, estadisticas, administrador)
            .unwrap()
            .unwrap();
        let resultado = procesar_cola(&mut db, &proyecto, configuracion)
            .unwrap()
            .unwrap();
        assert_eq!((resultado.0, resultado.1), (id, true), "{}", resultado.2);
        assert!(resultado.2.contains("tablas de Aitrol"));
        db.exec_drop("INSERT INTO ejecuciones_mantenimiento(id_usuario,accion,estado,bloqueo,detalle,created_at) VALUES (?,'vistas','pendiente',1,'Solicitud histórica',CURRENT_TIMESTAMP AT TIME ZONE 'UTC')", (administrador,)).unwrap();
        let resultado = procesar_cola(&mut db, &proyecto, configuracion)
            .unwrap()
            .unwrap();
        assert!(!resultado.1 && resultado.2.contains("Laravel"));
        assert!(
            procesar_cola(&mut db, &proyecto, configuracion)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM ejecuciones_mantenimiento WHERE bloqueo=1",
                ()
            )
            .unwrap(),
            Some(0)
        );
    }

    #[test]
    #[ignore = "requiere Git local y un directorio descartable de prueba"]
    fn git_solo_actualiza_por_avance_rapido_y_con_directorio_limpio() {
        let raiz = PathBuf::from(env::var_os("AITROL_PRUEBA_GIT_DIR").unwrap())
            .canonicalize()
            .unwrap();
        let carpeta = raiz.join(format!("aitrol-git-{}", std::process::id()));
        fs::create_dir(&carpeta).unwrap();
        let origen = carpeta.join("origen");
        let copia = carpeta.join("copia");
        fs::create_dir(&origen).unwrap();
        let ejecutar = |ruta: &Path, argumentos: &[&str]| {
            let resultado = git(ruta, argumentos, 15).unwrap();
            assert!(
                resultado.status.success(),
                "Git de prueba falló: {}",
                String::from_utf8_lossy(&resultado.stderr)
            );
        };
        ejecutar(&origen, &["init", "--initial-branch=main"]);
        ejecutar(
            &origen,
            &["config", "user.email", "pruebas@example.invalid"],
        );
        ejecutar(&origen, &["config", "user.name", "Pruebas"]);
        ejecutar(&origen, &["config", "commit.gpgsign", "false"]);
        fs::write(origen.join("version.txt"), "1").unwrap();
        ejecutar(&origen, &["add", "version.txt"]);
        ejecutar(&origen, &["commit", "-m", "Inicial"]);
        ejecutar(&carpeta, &["clone", "--local", "origen", "copia"]);
        fs::write(origen.join("version.txt"), "2").unwrap();
        ejecutar(&origen, &["add", "version.txt"]);
        ejecutar(&origen, &["commit", "-m", "Avance"]);
        assert!(actualizar_git(&copia, "origin", "otra", None).is_err());
        fs::write(copia.join("local.txt"), "cambio").unwrap();
        assert!(actualizar_git(&copia, "origin", "main", None).is_err());
        assert_eq!(fs::read_to_string(copia.join("version.txt")).unwrap(), "1");
        fs::remove_file(copia.join("local.txt")).unwrap();
        let resultado = actualizar_git(&copia, "origin", "main", None).unwrap();
        assert!(resultado.contains("Código actualizado"));
        assert_eq!(fs::read_to_string(copia.join("version.txt")).unwrap(), "2");
        fs::write(origen.join("package.json"), "{}").unwrap();
        ejecutar(&origen, &["add", "package.json"]);
        ejecutar(&origen, &["commit", "-m", "Dependencias"]);
        assert!(
            actualizar_git(&copia, "origin", "main", None)
                .unwrap_err()
                .to_string()
                .contains("dependencias")
        );
        assert!(!copia.join("package.json").exists());
        let verificada = carpeta.canonicalize().unwrap();
        assert_eq!(verificada.parent(), Some(raiz.as_path()));
        fs::remove_dir_all(verificada).unwrap();
    }
}
