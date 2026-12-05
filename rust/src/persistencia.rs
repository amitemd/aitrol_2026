use std::io;

use mysql::{
    Conn, Opts, Params, Value,
    prelude::{FromRow, FromValue, Queryable},
};

#[derive(Clone)]
pub enum Base {
    Maria(Opts),
    #[cfg(any(windows, target_os = "linux"))]
    Postgres(crate::postgresql::Configuracion),
}

impl Base {
    pub fn es_maria(&self) -> bool {
        matches!(self, Self::Maria(_))
    }

    pub fn maria(self) -> mysql::Result<Opts> {
        match self {
            Self::Maria(opciones) => Ok(opciones),
            #[cfg(any(windows, target_os = "linux"))]
            Self::Postgres(_) => Err(mysql::Error::IoError(io::Error::new(
                io::ErrorKind::Unsupported,
                "Esta operación todavía requiere MariaDB",
            ))),
        }
    }
}

pub enum Conexion {
    Maria(Conn),
    #[cfg(any(windows, target_os = "linux"))]
    Postgres(crate::postgresql::Conexion),
}

impl Conexion {
    pub fn abrir(base: Base) -> mysql::Result<Self> {
        match base {
            Base::Maria(opciones) => Conn::new(opciones).map(Self::Maria),
            #[cfg(any(windows, target_os = "linux"))]
            Base::Postgres(opciones) => crate::postgresql::Conexion::abrir(&opciones)
                .map(Self::Postgres)
                .map_err(mysql::Error::IoError),
        }
    }

    pub fn lectura<T, E: From<mysql::Error>>(
        &mut self,
        consulta: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        if let Self::Maria(db) = self {
            db.query_drop("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")?;
        }
        let sql = self.sql(
            "START TRANSACTION READ ONLY",
            "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY",
        );
        self.control_transaccion(sql)?;
        match consulta(self) {
            Ok(valor) => {
                self.control_transaccion("COMMIT")?;
                Ok(valor)
            }
            Err(error) => {
                let _ = self.control_transaccion("ROLLBACK");
                Err(error)
            }
        }
    }

    fn control_transaccion(&mut self, sql: &str) -> mysql::Result<()> {
        match self {
            Self::Maria(db) => db.query_drop(sql),
            #[cfg(any(windows, target_os = "linux"))]
            Self::Postgres(_) => self.exec_drop(sql, ()),
        }
    }

    pub fn escritura<T, E: From<mysql::Error>>(
        &mut self,
        operacion: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        self.control_transaccion("START TRANSACTION")?;
        match operacion(self) {
            Ok(valor) => {
                self.control_transaccion("COMMIT")?;
                Ok(valor)
            }
            Err(error) => {
                let _ = self.control_transaccion("ROLLBACK");
                Err(error)
            }
        }
    }
}

pub trait Consulta {
    fn sql<'a>(&self, maria: &'a str, _postgres: &'a str) -> &'a str {
        maria
    }
    fn exec<R: Fila, P: Into<Params>>(
        &mut self,
        sql: impl AsRef<str>,
        parametros: P,
    ) -> mysql::Result<Vec<R>>;
    fn exec_drop<P: Into<Params>>(&mut self, sql: &str, parametros: P) -> mysql::Result<()>;

    fn exec_first<R: Fila, P: Into<Params>>(
        &mut self,
        sql: impl AsRef<str>,
        parametros: P,
    ) -> mysql::Result<Option<R>> {
        Ok(self.exec(sql, parametros)?.into_iter().next())
    }
}

impl Consulta for Conn {
    fn exec<R: Fila, P: Into<Params>>(
        &mut self,
        sql: impl AsRef<str>,
        parametros: P,
    ) -> mysql::Result<Vec<R>> {
        self.exec_opt(sql, parametros)?
            .into_iter()
            .map(|fila| fila.map_err(|error| mysql::Error::FromRowError(error.0)))
            .collect()
    }

    fn exec_drop<P: Into<Params>>(&mut self, sql: &str, parametros: P) -> mysql::Result<()> {
        Queryable::exec_drop(self, sql, parametros)
    }
}

impl Consulta for Conexion {
    fn sql<'a>(&self, maria: &'a str, _postgres: &'a str) -> &'a str {
        match self {
            Self::Maria(_) => maria,
            #[cfg(any(windows, target_os = "linux"))]
            Self::Postgres(_) => _postgres,
        }
    }

    fn exec<R: Fila, P: Into<Params>>(
        &mut self,
        sql: impl AsRef<str>,
        parametros: P,
    ) -> mysql::Result<Vec<R>> {
        match self {
            Self::Maria(db) => Consulta::exec(db, sql, parametros),
            #[cfg(any(windows, target_os = "linux"))]
            Self::Postgres(db) => {
                let (sql, parametros) = preparar(sql.as_ref(), parametros.into())?;
                db.ejecutar(&sql, &parametros)?
                    .into_iter()
                    .map(|fila| R::convertir(fila).map_err(mysql::Error::IoError))
                    .collect()
            }
        }
    }

    fn exec_drop<P: Into<Params>>(&mut self, sql: &str, parametros: P) -> mysql::Result<()> {
        match self {
            Self::Maria(db) => Consulta::exec_drop(db, sql, parametros),
            #[cfg(any(windows, target_os = "linux"))]
            Self::Postgres(db) => {
                let (sql, parametros) = preparar(sql, parametros.into())?;
                db.ejecutar(&sql, &parametros)?;
                Ok(())
            }
        }
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn preparar(sql: &str, parametros: Params) -> io::Result<(String, Vec<Option<std::ffi::CString>>)> {
    use std::{ffi::CString, fmt::Write};

    let parametros = match parametros {
        Params::Empty => Vec::new(),
        Params::Positional(valores) => valores,
        Params::Named(_) => {
            return Err(io::Error::other(
                "La consulta requiere parámetros posicionales",
            ));
        }
    };
    let mut resultado = String::new();
    let mut indice = 0;
    // Las sentencias compartidas reservan cada ? como marcador de parámetro.
    for (posicion, fragmento) in sql.split('?').enumerate() {
        if posicion != 0 {
            indice += 1;
            write!(resultado, "{}{indice}", '$').expect("escritura en String");
        }
        resultado.push_str(fragmento);
    }
    if indice != parametros.len() {
        return Err(io::Error::other("Número de parámetros SQL incorrecto"));
    }
    let parametros = parametros
        .into_iter()
        .map(|valor| {
            let bytes = match valor {
                Value::NULL => return Ok(None),
                Value::Bytes(bytes) => bytes,
                Value::Int(valor) => valor.to_string().into_bytes(),
                Value::UInt(valor) => valor.to_string().into_bytes(),
                Value::Float(valor) => valor.to_string().into_bytes(),
                Value::Double(valor) => valor.to_string().into_bytes(),
                _ => {
                    return Err(io::Error::other(
                        "Tipo de parámetro PostgreSQL no implementado",
                    ));
                }
            };
            CString::new(bytes).map(Some).map_err(io::Error::other)
        })
        .collect::<io::Result<_>>()?;
    Ok((resultado, parametros))
}

pub trait Fila: FromRow + Sized {
    fn convertir(valores: Vec<Value>) -> io::Result<Self>;
}

fn celda<T: FromValue>(valores: &mut impl Iterator<Item = Value>) -> io::Result<T> {
    T::from_value_opt(valores.next().ok_or_else(fila_invalida)?).map_err(|_| fila_invalida())
}

macro_rules! escalar {
    ($($tipo:ty),+) => {$(
        impl Fila for $tipo {
            fn convertir(valores: Vec<Value>) -> io::Result<Self> {
                let mut valores = valores.into_iter();
                let resultado = celda(&mut valores)?;
                if valores.next().is_some() { return Err(fila_invalida()); }
                Ok(resultado)
            }
        }
    )+};
}

escalar!(bool, u64, String);

macro_rules! tupla {
    ($($tipo:ident),+) => {
        impl<$($tipo: FromValue),+> Fila for ($($tipo,)+) where ($($tipo,)+): FromRow {
            fn convertir(valores: Vec<Value>) -> io::Result<Self> {
                let mut valores = valores.into_iter();
                let resultado = ($(celda::<$tipo>(&mut valores)?,)+);
                if valores.next().is_some() { return Err(fila_invalida()); }
                Ok(resultado)
            }
        }
    };
}

tupla!(A, B);
tupla!(A, B, C);
tupla!(A, B, C, D);
tupla!(A, B, C, D, E);
tupla!(A, B, C, D, E, F);
tupla!(A, B, C, D, E, F, G);
tupla!(A, B, C, D, E, F, G, H);
tupla!(A, B, C, D, E, F, G, H, I);
tupla!(A, B, C, D, E, F, G, H, I, J);
tupla!(A, B, C, D, E, F, G, H, I, J, K);
tupla!(A, B, C, D, E, F, G, H, I, J, K, L);

fn fila_invalida() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "La base devolvió una fila fuera del contrato de Aitrol",
    )
}

#[cfg(all(test, windows))]
mod pruebas {
    use super::*;

    #[test]
    fn mantiene_valores_fuera_del_sql_y_conserva_nulos() {
        let (sql, parametros) = preparar("SELECT ?, ?, ?", ("a'b", None::<i64>, 7).into()).unwrap();
        assert_eq!(sql, "SELECT $1, $2, $3");
        assert_eq!(parametros[0].as_ref().unwrap().to_bytes(), b"a'b");
        assert!(parametros[1].is_none());
        assert_eq!(parametros[2].as_ref().unwrap().to_bytes(), b"7");
        assert!(preparar("SELECT ?", Params::Empty).is_err());
    }
}
