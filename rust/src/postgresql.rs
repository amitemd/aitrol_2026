use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    io,
    path::{Path, PathBuf},
    ptr::{self, NonNull},
};

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(nombre: *const u16, archivo: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(modulo: *mut c_void, nombre: *const c_char) -> *mut c_void;
    fn FreeLibrary(modulo: *mut c_void) -> c_int;
}

#[cfg(target_os = "linux")]
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(nombre: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(modulo: *mut c_void, nombre: *const c_char) -> *mut c_void;
    fn dlclose(modulo: *mut c_void) -> c_int;
}

type Conectar =
    unsafe extern "C" fn(*const *const c_char, *const *const c_char, c_int) -> *mut c_void;
type Estado = unsafe extern "C" fn(*const c_void) -> c_int;
type Liberar = unsafe extern "C" fn(*mut c_void);
type Ejecutar = unsafe extern "C" fn(
    *mut c_void,
    *const c_char,
    c_int,
    *const u32,
    *const *const c_char,
    *const c_int,
    *const c_int,
    c_int,
) -> *mut c_void;
type Celda = unsafe extern "C" fn(*const c_void, c_int, c_int) -> *const c_char;
type EsNula = unsafe extern "C" fn(*const c_void, c_int, c_int) -> c_int;
type Tipo = unsafe extern "C" fn(*const c_void, c_int) -> u32;

pub(crate) struct Biblioteca(NonNull<c_void>);

impl Biblioteca {
    #[cfg(windows)]
    fn abrir(ruta: &Path) -> io::Result<Self> {
        Self::abrir_nativa(ruta, "libpq.dll")
    }

    #[cfg(windows)]
    pub(crate) fn abrir_nativa(ruta: &Path, nombre: &str) -> io::Result<Self> {
        if !ruta.is_absolute() || !ruta.is_file() {
            return Err(io::Error::other(
                format!("Indica una ruta absoluta a {nombre}"),
            ));
        }
        let ruta = ruta.canonicalize()?;
        let ruta: Vec<_> = ruta.as_os_str().encode_wide().chain([0]).collect();
        if ruta[..ruta.len() - 1].contains(&0) {
            return Err(io::Error::other("Ruta de biblioteca inválida"));
        }
        // La ruta es explícita y las dependencias se buscan junto a ella y en System32.
        let modulo = unsafe { LoadLibraryExW(ruta.as_ptr(), ptr::null_mut(), 0x100 | 0x800) };
        NonNull::new(modulo)
            .map(Self)
            .ok_or_else(io::Error::last_os_error)
    }

    #[cfg(target_os = "linux")]
    fn abrir(ruta: &Path) -> io::Result<Self> {
        Self::abrir_nativa(ruta, "libpq.so.5")
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn abrir_nativa(ruta: &Path, sistema: &str) -> io::Result<Self> {
        use std::os::unix::ffi::OsStrExt;

        let nombre = if ruta == Path::new(sistema) {
            CString::new(sistema).map_err(|_| io::Error::other("Nombre de biblioteca inválido"))?
        } else {
            if !ruta.is_absolute() || !ruta.is_file() {
                return Err(io::Error::other(
                    "La biblioteca debe indicar una ruta absoluta",
                ));
            }
            CString::new(ruta.canonicalize()?.as_os_str().as_bytes())
                .map_err(|_| io::Error::other("Ruta de biblioteca inválida"))?
        };
        // RTLD_NOW resuelve los símbolos al cargar. El ámbito local es el predeterminado.
        let modulo = unsafe { dlopen(nombre.as_ptr(), 2) };
        NonNull::new(modulo).map(Self).ok_or_else(|| {
            io::Error::other(format!("No se pudo cargar {sistema}"))
        })
    }

    pub(crate) fn simbolo(&self, nombre: &CStr) -> io::Result<NonNull<c_void>> {
        // El módulo vive durante toda la invocación de sus símbolos.
        #[cfg(windows)]
        let puntero = unsafe { GetProcAddress(self.0.as_ptr(), nombre.as_ptr()) };
        #[cfg(target_os = "linux")]
        let puntero = unsafe { dlsym(self.0.as_ptr(), nombre.as_ptr()) };
        NonNull::new(puntero)
            .ok_or_else(|| io::Error::other("La biblioteca no exporta el símbolo requerido"))
    }
}

impl Drop for Biblioteca {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            FreeLibrary(self.0.as_ptr())
        };
        #[cfg(target_os = "linux")]
        unsafe {
            dlclose(self.0.as_ptr())
        };
    }
}

macro_rules! funcion {
    ($biblioteca:expr, $nombre:literal, $tipo:ty) => {{
        let direccion = $biblioteca.simbolo($nombre)?;
        // Cada invocación declara la firma C correspondiente al símbolo oficial.
        unsafe { std::mem::transmute::<*mut c_void, $tipo>(direccion.as_ptr()) }
    }};
}

#[derive(Clone)]
pub struct Configuracion {
    pub biblioteca: PathBuf,
    pub host: String,
    pub puerto: u16,
    pub base: String,
    pub usuario: String,
    pub clave: String,
    pub ssl: String,
}

struct Recurso {
    puntero: NonNull<c_void>,
    liberar: Liberar,
}

impl Drop for Recurso {
    fn drop(&mut self) {
        unsafe { (self.liberar)(self.puntero.as_ptr()) };
    }
}

pub struct Conexion {
    // Los campos se destruyen en orden. PQfinish se ejecuta antes de liberar libpq.
    conexion: Recurso,
    biblioteca: Biblioteca,
}

impl Conexion {
    pub fn abrir(config: &Configuracion) -> io::Result<Self> {
        let biblioteca = Biblioteca::abrir(&config.biblioteca)?;
        let conectar = funcion!(biblioteca, c"PQconnectdbParams", Conectar);
        let estado = funcion!(biblioteca, c"PQstatus", Estado);
        let liberar = funcion!(biblioteca, c"PQfinish", Liberar);
        let valores = [
            config.host.as_str(),
            config.host.as_str(),
            &config.puerto.to_string(),
            &config.base,
            &config.usuario,
            &config.clave,
            &config.ssl,
            "3",
            "UTF8",
            "-c search_path=pg_catalog,public -c statement_timeout=5000",
        ];
        let valores = valores
            .into_iter()
            .map(CString::new)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| io::Error::other("Configuración PostgreSQL inválida"))?;
        let valores: Vec<_> = valores
            .iter()
            .map(|v| v.as_ptr())
            .chain([ptr::null()])
            .collect();
        let claves = [
            c"host".as_ptr(),
            c"hostaddr".as_ptr(),
            c"port".as_ptr(),
            c"dbname".as_ptr(),
            c"user".as_ptr(),
            c"password".as_ptr(),
            c"sslmode".as_ptr(),
            c"connect_timeout".as_ptr(),
            c"client_encoding".as_ptr(),
            c"options".as_ptr(),
            ptr::null(),
        ];
        // Las dos listas terminan en NULL. expand_dbname=0 trata la base como valor literal.
        let puntero = NonNull::new(unsafe { conectar(claves.as_ptr(), valores.as_ptr(), 0) })
            .ok_or_else(|| io::Error::other("No se pudo inicializar la conexión PostgreSQL"))?;
        let conexion = Recurso { puntero, liberar };
        if unsafe { estado(puntero.as_ptr()) } != 0 {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionRefused,
                "PostgreSQL no aceptó la conexión. Revisa el servidor, la base y las credenciales",
            ));
        }
        Ok(Self {
            conexion,
            biblioteca,
        })
    }

    pub fn ejecutar(
        &mut self,
        sql: &str,
        parametros: &[Option<CString>],
    ) -> io::Result<Vec<Vec<mysql::Value>>> {
        let sql =
            CString::new(sql).map_err(|_| io::Error::other("Consulta PostgreSQL inválida"))?;
        let ejecutar = funcion!(self.biblioteca, c"PQexecParams", Ejecutar);
        let liberar = funcion!(self.biblioteca, c"PQclear", Liberar);
        let estado = funcion!(self.biblioteca, c"PQresultStatus", Estado);
        let numero_filas = funcion!(self.biblioteca, c"PQntuples", Estado);
        let numero_campos = funcion!(self.biblioteca, c"PQnfields", Estado);
        let tipo = funcion!(self.biblioteca, c"PQftype", Tipo);
        let valor = funcion!(self.biblioteca, c"PQgetvalue", Celda);
        let nulo = funcion!(self.biblioteca, c"PQgetisnull", EsNula);
        let parametros: Vec<_> = parametros
            .iter()
            .map(|v| v.as_ref().map_or(ptr::null(), |v| v.as_ptr()))
            .collect();
        let cantidad = c_int::try_from(parametros.len()).map_err(io::Error::other)?;
        // libpq infiere los tipos de parámetros. Los valores y la respuesta usan formato texto.
        let puntero = NonNull::new(unsafe {
            ejecutar(
                self.conexion.puntero.as_ptr(),
                sql.as_ptr(),
                cantidad,
                ptr::null(),
                parametros.as_ptr(),
                ptr::null(),
                ptr::null(),
                0,
            )
        })
        .ok_or_else(|| io::Error::other("PostgreSQL no devolvió un resultado"))?;
        let resultado = Recurso { puntero, liberar };
        let p = resultado.puntero.as_ptr();
        match unsafe { estado(p) } {
            1 => return Ok(Vec::new()), // PGRES_COMMAND_OK
            2 => {}                     // PGRES_TUPLES_OK
            _ => return Err(io::Error::other("PostgreSQL rechazó la consulta de Aitrol")),
        }
        let campos = unsafe { numero_campos(p) };
        let tipos: Vec<_> = (0..campos).map(|i| unsafe { tipo(p, i) }).collect();
        let filas = (0..unsafe { numero_filas(p) })
            .map(|fila| {
                tipos
                    .iter()
                    .enumerate()
                    .map(|(columna, tipo)| {
                        let columna = columna as c_int;
                        if unsafe { nulo(p, fila, columna) } == 1 {
                            return mysql::Value::NULL;
                        }
                        // Los índices proceden de PGresult y CStr se copia antes de PQclear.
                        let bytes = unsafe { CStr::from_ptr(valor(p, fila, columna)) }.to_bytes();
                        if *tipo == 16 {
                            mysql::Value::Int(i64::from(bytes == b"t"))
                        } else {
                            mysql::Value::Bytes(bytes.to_vec())
                        }
                    })
                    .collect()
            })
            .collect();
        Ok(filas)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    #[ignore = "requiere la DLL local indicada en AITROL_LIBPQ"]
    fn carga_el_controlador_y_reporta_un_destino_sin_postgresql() {
        let biblioteca = PathBuf::from(std::env::var_os("AITROL_LIBPQ").unwrap());
        let puerto_reservado = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let puerto = puerto_reservado.local_addr().unwrap().port();
        // El socket de prueba acepta la conexión y la cierra sin enviar un saludo PostgreSQL.
        let servidor = std::thread::spawn(move || drop(puerto_reservado.accept()));
        let resultado = Conexion::abrir(&Configuracion {
            biblioteca,
            host: "127.0.0.1".into(),
            puerto,
            base: "aitrol_prueba".into(),
            usuario: "aitrol_prueba".into(),
            clave: "solo_datos_de_prueba".into(),
            ssl: "disable".into(),
        });
        // Si la DLL no carga, se libera el hilo de la prueba antes de mostrar el error.
        let _ = std::net::TcpStream::connect(("127.0.0.1", puerto));
        servidor.join().unwrap();
        match resultado {
            Ok(_) => panic!("El socket de prueba no implementa PostgreSQL"),
            Err(error) => assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused, "{error}"),
        }
    }
}
