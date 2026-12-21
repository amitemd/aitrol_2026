//! Respaldo de una instalación detenida, incluyendo la base y sus archivos privados.
use std::collections::BTreeMap;
use std::path::Component;

use serde_json::{Value, json};

use super::*;

const USO_INTEGRAL: &str = "Uso: aitrol respaldo-integral <crear|verificar|restaurar> <directorio> [perfil] [--servicios-detenidos]";
const BASE: &str = "base.dump";
const ARCHIVOS: &str = "archivos";
const INVENTARIO: &str = "inventario.json";

type Arbol = BTreeMap<String, Value>;

fn directorio_seguro(ruta: &Path) -> io::Result<()> {
    let metadata = ruta.symlink_metadata()?;
    if !metadata.is_dir() || enlace(&metadata) {
        return Err(error(
            "El respaldo integral requiere directorios ordinarios, sin enlaces.",
        ));
    }
    Ok(())
}

fn enlace(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Incluye puntos de montaje y junctions.
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn crear_directorio(ruta: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(ruta)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir(ruta)
    }
}

fn nuevo_archivo(ruta: &Path) -> io::Result<File> {
    let mut opciones = OpenOptions::new();
    opciones.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opciones.mode(0o600);
    }
    opciones.open(ruta)
}

fn nombre_relativo(ruta: &Path) -> io::Result<String> {
    ruta.components()
        .map(|c| match c {
            Component::Normal(nombre) => nombre
                .to_str()
                .filter(|s| !s.contains(['\\', ':']))
                .ok_or_else(|| error("Hay un nombre de archivo incompatible con la recuperación.")),
            _ => Err(error("El respaldo contiene una ruta relativa inválida.")),
        })
        .collect::<io::Result<Vec<_>>>()
        .map(|partes| partes.join("/"))
}

fn huella_json(informe: &Informe) -> Value {
    json!({"bytes":informe.bytes,"sha256":informe.sha256})
}

fn explorar(origen: &Path, destino: Option<&Path>) -> io::Result<Arbol> {
    directorio_seguro(origen)?;
    let mut pendientes = vec![PathBuf::new()];
    let mut inventario = BTreeMap::new();
    while let Some(actual) = pendientes.pop() {
        for elemento in fs::read_dir(origen.join(&actual))? {
            let elemento = elemento?;
            let relativa = actual.join(elemento.file_name());
            let nombre = nombre_relativo(&relativa)?;
            let ruta = elemento.path();
            let metadata = ruta.symlink_metadata()?;
            if enlace(&metadata) {
                return Err(error(
                    "Hay enlaces en los archivos privados. Retíralos del origen de la copia.",
                ));
            }
            if metadata.is_dir() {
                if let Some(destino) = destino {
                    crear_directorio(&destino.join(&relativa))?;
                }
                inventario.insert(nombre, json!({"tipo":"directorio"}));
                pendientes.push(relativa);
            } else if metadata.is_file() {
                let informe = if let Some(destino) = destino {
                    let copia = destino.join(&relativa);
                    let mut archivo = nuevo_archivo(&copia)?;
                    io::copy(&mut File::open(&ruta)?, &mut archivo)?;
                    archivo.sync_all()?;
                    huella(&copia)?
                } else {
                    huella(&ruta)?
                };
                inventario.insert(
                    nombre,
                    json!({"tipo":"archivo","bytes":informe.bytes,"sha256":informe.sha256}),
                );
            } else {
                return Err(error("Hay un objeto especial entre los archivos privados."));
            }
        }
    }
    Ok(inventario)
}

fn raiz_privada(proyecto: &Path, crear: bool) -> io::Result<PathBuf> {
    let mut raiz = proyecto.canonicalize()?;
    for componente in ["storage", "app", "private"] {
        raiz.push(componente);
        match raiz.symlink_metadata() {
            Ok(_) => directorio_seguro(&raiz)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound && crear => crear_directorio(&raiz)?,
            Err(e) => return Err(e),
        }
    }
    Ok(raiz)
}

fn huella_claves(proyecto: &Path, perfil: &HashMap<String, String>) -> Value {
    let local = dotenvy::from_path_iter(proyecto.join(".env"))
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .collect::<HashMap<_, _>>();
    let obtener = |clave: &str| {
        env::var(clave)
            .ok()
            .or_else(|| perfil.get(clave).cloned())
            .or_else(|| local.get(clave).cloned())
            .unwrap_or_default()
    };
    let clave = obtener("APP_KEY");
    let anteriores = obtener("APP_PREVIOUS_KEYS");
    if clave.is_empty() && anteriores.is_empty() {
        return Value::Null;
    }
    let mut hash = Sha256::new();
    hash.update((clave.len() as u64).to_be_bytes());
    hash.update(clave.as_bytes());
    hash.update((anteriores.len() as u64).to_be_bytes());
    hash.update(anteriores.as_bytes());
    Value::String(format!("{:x}", hash.finalize()))
}

fn sin_conexiones(destino: &mut Destino) -> io::Result<()> {
    if destino.conexion.exec_first::<bool,_>(
        "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND pid<>pg_backend_pid() AND backend_type='client backend')", (),
    ).map_err(fallo_db)? != Some(false) {
        return Err(error("Hay otras conexiones a la base. Detén Aitrol y sus trabajadores antes de continuar."));
    }
    Ok(())
}

fn abrir_inventario(ruta: &Path) -> io::Result<Value> {
    directorio_seguro(ruta)?;
    let archivo = ruta.join(INVENTARIO);
    let meta = archivo.symlink_metadata()?;
    if !meta.is_file() || enlace(&meta) {
        return Err(error(
            "El inventario del respaldo no es un archivo ordinario.",
        ));
    }
    let documento: Value = serde_json::from_reader(File::open(archivo)?)
        .map_err(|_| error("El inventario del respaldo integral es inválido."))?;
    if documento["version"] != 1
        || !documento["archivos"].is_object()
        || !documento
            .get("cifrado")
            .is_some_and(|v| v.is_null() || v.is_string())
    {
        return Err(error(
            "La versión o los datos del respaldo son incompatibles.",
        ));
    }
    Ok(documento)
}

fn comprobar(herramientas: &Herramientas, directorio: &Path) -> io::Result<(Value, Arbol)> {
    let inventario = abrir_inventario(directorio)?;
    let archivo = directorio.join(BASE);
    if enlace(&archivo.symlink_metadata()?) {
        return Err(error("El archivo de base del respaldo es un enlace."));
    }
    contiene_esquema_aitrol(herramientas, &archivo)?;
    let informe = verificar_archivo(herramientas, &archivo)?;
    if inventario["base"] != huella_json(&informe) {
        return Err(error(
            "La base incluida difiere del inventario del respaldo.",
        ));
    }
    let arbol = explorar(&directorio.join(ARCHIVOS), None)?;
    if inventario["archivos"] != json!(arbol) {
        return Err(error(
            "Los archivos privados difieren del inventario del respaldo.",
        ));
    }
    Ok((inventario, arbol))
}

fn crear_integral(
    origen: &mut Destino,
    herramientas: &Herramientas,
    proyecto: &Path,
    directorio: &Path,
) -> io::Result<usize> {
    origen.bloqueo(false)?;
    sin_conexiones(origen)?;
    let privada = raiz_privada(proyecto, false)?;
    let padre = directorio
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let padre = padre.canonicalize()?;
    if padre.starts_with(&privada) {
        return Err(error(
            "Elige una carpeta de respaldo fuera de los archivos privados.",
        ));
    }
    crear_directorio(directorio)?;
    let archivos = directorio.join(ARCHIVOS);
    crear_directorio(&archivos)?;
    let arbol = explorar(&privada, Some(&archivos))?;
    let informe = crear_bloqueado(origen, herramientas, &directorio.join(BASE))?;
    sin_conexiones(origen)?;
    if explorar(&privada, None)? != arbol || explorar(&archivos, None)? != arbol {
        return Err(error(
            "Los archivos cambiaron durante el respaldo. Repite con los servicios detenidos.",
        ));
    }
    let inventario = json!({"version":1,"base":huella_json(&informe),"archivos":arbol,"cifrado":huella_claves(proyecto,&origen.perfil)});
    let mut archivo = nuevo_archivo(&directorio.join(INVENTARIO))?;
    serde_json::to_writer_pretty(&mut archivo, &inventario).map_err(io::Error::other)?;
    archivo.sync_all()?;
    Ok(arbol.len())
}

fn preparar_archivos(proyecto: &Path, respaldo: &Path, arbol: &Arbol) -> io::Result<()> {
    let privada = raiz_privada(proyecto, true)?;
    let actual = explorar(&privada, None)?;
    if &actual == arbol {
        return Ok(()); // permite reintentar tras un fallo de la restauración de PostgreSQL
    }
    if !actual.is_empty() {
        return Err(error(
            "La carpeta de archivos privados contiene datos distintos del respaldo.",
        ));
    }
    let padre = privada
        .parent()
        .ok_or_else(|| error("La carpeta privada no tiene directorio padre."))?;
    let mut aleatorio = [0u8; 16];
    getrandom::fill(&mut aleatorio)
        .map_err(|_| error("No se pudo preparar la carpeta temporal."))?;
    let nombre = aleatorio
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let temporal = padre.join(format!(".aitrol-recuperacion-{nombre}"));
    crear_directorio(&temporal)?;
    if explorar(respaldo, Some(&temporal))? != *arbol {
        return Err(error(
            "Los archivos del respaldo cambiaron durante la recuperación.",
        ));
    }
    fs::remove_dir(&privada)?;
    fs::rename(&temporal, &privada)?;
    Ok(())
}

fn restaurar_integral(
    destino: &mut Destino,
    herramientas: &Herramientas,
    proyecto: &Path,
    directorio: &Path,
) -> io::Result<usize> {
    destino.bloqueo(false)?;
    sin_conexiones(destino)?;
    if !destino.vacia()? {
        return Err(error(
            "La base de destino debe estar vacía para recuperar el respaldo integral.",
        ));
    }
    let (inventario, arbol) = comprobar(herramientas, directorio)?;
    if inventario["cifrado"] != huella_claves(proyecto, &destino.perfil) {
        return Err(error(
            "Configura las mismas claves APP_KEY y APP_PREVIOUS_KEYS de la instalación de origen.",
        ));
    }
    let archivos = directorio.join(ARCHIVOS);
    preparar_archivos(proyecto, &archivos, &arbol)?;
    sin_conexiones(destino)?;
    let base = directorio.join(BASE);
    if huella_json(&huella(&base)?) != inventario["base"] {
        return Err(error("El archivo de base cambió durante la recuperación."));
    }
    restaurar_bloqueado(destino, herramientas, &base)?;
    Ok(arbol.len())
}

pub(in crate::consola) fn ejecutar(
    argumentos: impl Iterator<Item = OsString>,
) -> io::Result<ExitCode> {
    let mut detenido = false;
    let argumentos: Vec<_> = argumentos
        .filter(|a| {
            if a == "--servicios-detenidos" {
                detenido = true;
                false
            } else {
                true
            }
        })
        .collect();
    if matches!(argumentos.as_slice(),[a] if a=="--help" || a=="-h") {
        println!("{USO_INTEGRAL}");
        return Ok(ExitCode::SUCCESS);
    }
    let (accion, directorio, perfil) = match argumentos.as_slice() {
        [accion, directorio] => (accion, PathBuf::from(directorio), None),
        [accion, directorio, perfil] => (
            accion,
            PathBuf::from(directorio),
            Some(PathBuf::from(perfil)),
        ),
        _ => return Err(error(USO_INTEGRAL)),
    };
    if !matches!(accion.to_str(), Some("crear" | "verificar" | "restaurar")) {
        return Err(error(USO_INTEGRAL));
    }
    if accion != "verificar" && !detenido {
        return Err(error(
            "Detén los servicios web y los trabajadores de Aitrol. Después utiliza --servicios-detenidos.",
        ));
    }
    let proyecto = env::var_os("AITROL_PROJECT_ROOT")
        .map(PathBuf::from)
        .map_or_else(env::current_dir, Ok)?;
    let perfil = perfil.unwrap_or_else(|| nativo::perfil_local(&proyecto));
    let perfil = if accion == "verificar" && !perfil.exists() {
        HashMap::new()
    } else {
        nativo::leer_perfil(&perfil)?
    };
    let herramientas = Herramientas::leer(&perfil);
    let cantidad = match accion.to_str() {
        Some("crear") => crear_integral(
            &mut Destino::abrir(perfil)?,
            &herramientas,
            &proyecto,
            &directorio,
        )?,
        Some("restaurar") => restaurar_integral(
            &mut Destino::abrir(perfil)?,
            &herramientas,
            &proyecto,
            &directorio,
        )?,
        Some("verificar") => comprobar(&herramientas, &directorio)?.1.len(),
        _ => unreachable!(),
    };
    println!("Operación integral completada. {cantidad} archivos y directorios verificados.");
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn inventario_usa_rutas_relativas_sin_componentes_de_escape() {
        assert_eq!(
            nombre_relativo(Path::new("expedientes/documento.pdf")).unwrap(),
            "expedientes/documento.pdf"
        );
        assert!(nombre_relativo(Path::new("../documento.pdf")).is_err());
        assert!(nombre_relativo(Path::new("/documento.pdf")).is_err());
    }

    #[test]
    #[ignore = "requiere dos bases PostgreSQL locales descartables y herramientas de respaldo"]
    fn recupera_archivos_y_base_integral_con_verificacion() {
        let leer =
            |clave| nativo::leer_perfil(&PathBuf::from(env::var_os(clave).unwrap())).unwrap();
        let mut datos_origen = leer("AITROL_PRUEBA_PERFIL_RESPALDO_ORIGEN");
        let mut datos_destino = leer("AITROL_PRUEBA_PERFIL_RESPALDO_DESTINO");
        for datos in [&datos_origen, &datos_destino] {
            assert_eq!(datos["DB_HOST"], "127.0.0.1");
            assert_eq!(datos["DB_DATABASE"], "aitrol_pruebas");
        }
        assert_ne!(datos_origen["DB_PORT"], datos_destino["DB_PORT"]);
        let clave = "clave-de-prueba-integral-descartable";
        datos_origen.insert("APP_KEY".into(), clave.into());
        datos_destino.insert("APP_KEY".into(), clave.into());
        let herramientas = Herramientas::leer(&datos_origen);
        let mut origen = Destino::abrir(datos_origen).unwrap();
        let mut destino = Destino::abrir(datos_destino).unwrap();
        assert!(destino.vacia().unwrap());
        assert!(origen.es_aitrol().unwrap());
        let db = &mut origen.conexion;
        use crate::modulos::empresas::insertar_id;
        let empresa = insertar_id(db,
            "INSERT INTO erp_empresas(ruc,razon_social) VALUES ('9900000000133','Respaldo integral descartable')",()).unwrap();
        let ubicacion = PathBuf::from(env::var_os("AITROL_PRUEBA_RESPALDO_DIR").unwrap());
        let ruta = ubicacion.join(format!("integral-{}", std::process::id()));
        crear_directorio(&ruta).unwrap();
        let proyecto_origen = ruta.join("origen");
        let proyecto_destino = ruta.join("destino");
        crear_directorio(&proyecto_origen).unwrap();
        crear_directorio(&proyecto_destino).unwrap();
        let archivos = raiz_privada(&proyecto_origen, true).unwrap();
        let carpeta = archivos.join("expedientes");
        crear_directorio(&carpeta).unwrap();
        crear_directorio(&carpeta.join("vacia")).unwrap();
        let datos = b"%PDF-1.4\nDocumento descartable\0\xff";
        fs::write(carpeta.join("documento.pdf"), datos).unwrap();
        fs::write(archivos.join("foto.jpg"), "imagen sintética".as_bytes()).unwrap();
        let respaldo = ruta.join("respaldo");
        let conexion_activa =
            Conexion::abrir(nativo::configurar_base(&origen.perfil).unwrap()).unwrap();
        assert!(crear_integral(&mut origen, &herramientas, &proyecto_origen, &respaldo).is_err());
        assert!(!respaldo.exists());
        drop(conexion_activa);
        let total =
            crear_integral(&mut origen, &herramientas, &proyecto_origen, &respaldo).unwrap();
        assert_eq!(total, 4);
        assert_eq!(comprobar(&herramientas, &respaldo).unwrap().1.len(), total);
        assert!(
            !fs::read_to_string(respaldo.join(INVENTARIO))
                .unwrap()
                .contains(clave)
        );
        assert!(crear_integral(&mut origen, &herramientas, &proyecto_origen, &respaldo).is_err());
        let copia = respaldo.join(ARCHIVOS).join("expedientes/documento.pdf");
        fs::write(&copia, b"manipulado").unwrap();
        assert!(comprobar(&herramientas, &respaldo).is_err());
        assert!(
            restaurar_integral(&mut destino, &herramientas, &proyecto_destino, &respaldo).is_err()
        );
        assert!(destino.vacia().unwrap());
        fs::write(&copia, datos).unwrap();
        let anterior = destino.perfil.insert("APP_KEY".into(), "otra clave".into());
        assert!(
            restaurar_integral(&mut destino, &herramientas, &proyecto_destino, &respaldo).is_err()
        );
        destino.perfil.insert("APP_KEY".into(), anterior.unwrap());
        let restaurados = raiz_privada(&proyecto_destino, true).unwrap();
        fs::write(restaurados.join("existente.txt"), b"no reemplazar").unwrap();
        assert!(
            restaurar_integral(&mut destino, &herramientas, &proyecto_destino, &respaldo).is_err()
        );
        assert_eq!(
            fs::read(restaurados.join("existente.txt")).unwrap(),
            b"no reemplazar"
        );
        fs::remove_file(restaurados.join("existente.txt")).unwrap();
        assert!(destino.vacia().unwrap());
        let arbol = comprobar(&herramientas, &respaldo).unwrap().1;
        preparar_archivos(&proyecto_destino, &respaldo.join(ARCHIVOS), &arbol).unwrap();
        preparar_archivos(&proyecto_destino, &respaldo.join(ARCHIVOS), &arbol).unwrap();
        assert_eq!(
            restaurar_integral(&mut destino, &herramientas, &proyecto_destino, &respaldo).unwrap(),
            total
        );
        assert_eq!(
            explorar(&archivos, None).unwrap(),
            explorar(&restaurados, None).unwrap()
        );
        assert_eq!(
            destino
                .conexion
                .exec_first::<String, _>(
                    "SELECT razon_social FROM erp_empresas WHERE id=?",
                    (empresa,)
                )
                .unwrap()
                .as_deref(),
            Some("Respaldo integral descartable")
        );
        assert!(
            restaurar_integral(&mut destino, &herramientas, &proyecto_destino, &respaldo).is_err()
        );
        assert_eq!(
            fs::read(restaurados.join("expedientes/documento.pdf")).unwrap(),
            datos
        );
    }
}
