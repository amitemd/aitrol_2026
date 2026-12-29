//! Preparación local de PostgreSQL a partir del esquema de referencia de Aitrol.
use std::{
    collections::{BTreeMap, HashSet},
    env,
    ffi::OsString,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

use mysql::{Params, Value as Sql};
use serde_json::Value;

use super::migraciones_datos::{self, ConfiguracionHistorica};

use crate::{
    credenciales, nativo,
    persistencia::{Conexion, Consulta},
};

const REFERENCIA: &str = include_str!("../../esquema-base-postgresql.json");
const ACTUALIZACIONES: &str = include_str!("../../esquema-actualizaciones-postgresql.json");
const NOMBRES_FISICOS: &str = include_str!("../../nombres-fisicos-postgresql.sql");
const RESTAURAR_NOMBRES: &str = include_str!("../../restaurar-nombres-postgresql.sql");
const USO: &str = "Uso: aitrol esquema-postgresql [perfil] [--estado | --estadisticas | --aplicar [--fresh [--confirmar-borrado=base]] [--nombres-fisicos] [--superadmin=correo] | --restaurar-nombres]";

#[derive(Default)]
struct Opciones {
    perfil: Option<PathBuf>,
    aplicar: bool,
    estado: bool,
    estadisticas: bool,
    fresh: bool,
    confirmar: Option<String>,
    nombres_fisicos: bool,
    restaurar: bool,
    superadmin: Option<String>,
    historica: ConfiguracionHistorica,
}

impl Opciones {
    fn leer(argumentos: impl Iterator<Item = OsString>) -> io::Result<Self> {
        let mut opciones = Self::default();
        for argumento in argumentos {
            let argumento = argumento.into_string().map_err(|_| error(USO))?;
            match argumento.as_str() {
                "--estado" if !opciones.estado => opciones.estado = true,
                "--estadisticas" if !opciones.estadisticas => opciones.estadisticas = true,
                "--aplicar" if !opciones.aplicar => opciones.aplicar = true,
                "--fresh" if !opciones.fresh => opciones.fresh = true,
                "--nombres-fisicos" if !opciones.nombres_fisicos => opciones.nombres_fisicos = true,
                "--restaurar-nombres" if !opciones.restaurar => opciones.restaurar = true,
                _ if argumento.starts_with("--confirmar-borrado=")
                    && opciones.confirmar.is_none() =>
                {
                    opciones.confirmar = argumento
                        .strip_prefix("--confirmar-borrado=")
                        .map(str::to_owned);
                }
                _ if argumento.starts_with("--superadmin=") && opciones.superadmin.is_none() => {
                    let correo = argumento
                        .trim_start_matches("--superadmin=")
                        .trim()
                        .to_ascii_lowercase();
                    if !credenciales::correo_valido(&correo) {
                        return Err(error(
                            "Indica un correo válido para el superadministrador inicial.",
                        ));
                    }
                    opciones.superadmin = Some(correo);
                }
                _ if !argumento.starts_with('-') && opciones.perfil.is_none() => {
                    opciones.perfil = Some(argumento.into());
                }
                _ => return Err(error(USO)),
            }
        }
        if [opciones.aplicar, opciones.estado, opciones.restaurar, opciones.estadisticas]
            .into_iter().filter(|accion| *accion).count() > 1
            || !opciones.aplicar
                && (opciones.fresh || opciones.nombres_fisicos || opciones.superadmin.is_some())
            || opciones.confirmar.is_some() && !opciones.fresh
        {
            return Err(error(USO));
        }
        Ok(opciones)
    }

    fn validar_base(&self, base: &str) -> io::Result<()> {
        if !matches!(base, "aitrol" | "aitrol_pruebas") {
            return Err(error(
                "La preparación requiere la base local aitrol o aitrol_pruebas.",
            ));
        }
        if self.fresh
            && (base != "aitrol_pruebas" || self.confirmar.is_some())
            && self.confirmar.as_deref() != Some(base)
        {
            return Err(error(format!(
                "El restablecimiento requiere --confirmar-borrado={base}."
            )));
        }
        Ok(())
    }
}

fn error(mensaje: impl Into<String>) -> io::Error {
    io::Error::other(mensaje.into())
}

fn fallo_base(_: mysql::Error) -> io::Error {
    error("No se pudo comprobar la base PostgreSQL. Revisa el perfil y el servicio.")
}

// La referencia está incorporada al binario y no contiene datos operativos de empresas.
struct Esquema {
    datos: Value,
}

impl Esquema {
    fn cargar() -> io::Result<Self> {
        let datos: Value = serde_json::from_str(REFERENCIA)
            .map_err(|_| error("El esquema de referencia incorporado es inválido."))?;
        if datos["formato"] != 1 {
            return Err(error("Formato de esquema de referencia desconocido."));
        }
        Ok(Self { datos })
    }

    fn lista(&self, clave: &str) -> &[Value] {
        self.datos[clave]
            .as_array()
            .expect("Lista de referencia incorporada")
    }

    fn textos(&self, clave: &str) -> Vec<&str> {
        self.lista(clave)
            .iter()
            .map(|v| v.as_str().expect("Texto incorporado"))
            .collect()
    }
}

#[derive(Debug)]
struct Estado {
    objetos: Vec<(String, String)>,
    fisico: bool,
    faltantes: Vec<String>,
    desconocidas: Vec<String>,
    tablas_faltantes: Vec<String>,
}

impl Estado {
    fn completo(&self) -> bool {
        self.faltantes.is_empty()
            && self.desconocidas.is_empty()
            && self.tablas_faltantes.is_empty()
    }

    fn leer(db: &mut Conexion, esquema: &Esquema) -> io::Result<Self> {
        let objetos: Vec<(String, String)> = db.exec(
            "SELECT c.relname,c.relkind::text FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
             WHERE n.nspname='public' AND c.relkind IN ('r','p','v','m','S','f') ORDER BY c.relname", (),
        ).map_err(fallo_base)?;
        let fisico = db
            .exec_first::<bool, _>(
                "SELECT to_regclass('aitrol_datos.sis_mapa_nombres') IS NOT NULL",
                (),
            )
            .map_err(fallo_base)?
            .unwrap_or(false);
        let migraciones = objetos
            .iter()
            .any(|(nombre, tipo)| nombre == "migrations" && matches!(tipo.as_str(), "r" | "v"));
        let aplicadas: HashSet<String> = if migraciones {
            db.exec::<String, _>("SELECT migration FROM public.migrations", ())
                .map_err(fallo_base)?
                .into_iter()
                .collect()
        } else {
            HashSet::new()
        };
        let esperadas = esquema.textos("migraciones");
        let esperadas_set: HashSet<&str> = esperadas.iter().copied().collect();
        let faltantes = esperadas
            .into_iter()
            .filter(|m| !aplicadas.contains(*m))
            .map(str::to_owned)
            .collect();
        let mut desconocidas: Vec<_> = aplicadas
            .into_iter()
            .filter(|m| !esperadas_set.contains(m.as_str()))
            .collect();
        desconocidas.sort();
        let relaciones: HashSet<_> = objetos
            .iter()
            .filter(|(_, tipo)| matches!(tipo.as_str(), "r" | "v" | "p"))
            .map(|(nombre, _)| nombre.as_str())
            .collect();
        let tablas_faltantes = esquema
            .textos("tablas")
            .into_iter()
            .filter(|t| !relaciones.contains(t))
            .map(str::to_owned)
            .collect();
        Ok(Self {
            objetos,
            fisico,
            faltantes,
            desconocidas,
            tablas_faltantes,
        })
    }

    fn informar(&self, esquema: &Esquema, salida: &mut impl Write) -> io::Result<()> {
        let total = esquema.lista("migraciones").len();
        let tablas = esquema.lista("tablas").len();
        writeln!(
            salida,
            "Migraciones de referencia: {}/{}",
            total - self.faltantes.len(),
            total
        )?;
        writeln!(
            salida,
            "Tablas lógicas del esquema: {}/{}",
            tablas - self.tablas_faltantes.len(),
            tablas
        )?;
        writeln!(
            salida,
            "Nombres físicos: {}",
            if self.fisico { "activos" } else { "no activos" }
        )?;
        if !self.objetos.is_empty() {
            for migracion in &self.faltantes {
                writeln!(salida, "Pendiente: {migracion}")?;
            }
        }
        for migracion in &self.desconocidas {
            writeln!(salida, "Migración fuera de esta referencia: {migracion}")?;
        }
        Ok(())
    }
}

struct ErrorOperacion(io::Error);

impl From<io::Error> for ErrorOperacion {
    fn from(error: io::Error) -> Self {
        Self(error)
    }
}

impl From<mysql::Error> for ErrorOperacion {
    fn from(error: mysql::Error) -> Self {
        Self(fallo_base(error))
    }
}

fn identificador(nombre: &str) -> String {
    format!("\"{}\"", nombre.replace('"', "\"\""))
}

fn public(nombre: &str) -> String {
    format!("public.{}", identificador(nombre))
}

fn ejecutar_sql(db: &mut Conexion, sql: &str) -> io::Result<()> {
    match db {
        #[cfg(any(windows, target_os = "linux"))]
        Conexion::Postgres(db) => {
            db.ejecutar(sql, &[])?;
            Ok(())
        }
        _ => Err(error("La preparación nativa requiere PostgreSQL.")),
    }
}

fn aplicar_ddl(db: &mut Conexion, esquema: &Esquema, fase: &str) -> io::Result<()> {
    for (i, sentencia) in esquema.textos(fase).into_iter().enumerate() {
        ejecutar_sql(db, sentencia).map_err(|_| {
            error(format!(
                "PostgreSQL rechazó la sentencia de esquema {fase} número {}.",
                i + 1
            ))
        })?;
    }
    Ok(())
}

fn cargar_catalogos(
    db: &mut Conexion,
    esquema: &Esquema,
    con_restricciones: bool,
) -> io::Result<()> {
    let dependencias: Vec<(String, String)> = if con_restricciones {
        db.exec(
            "SELECT t.relname,p.relname FROM pg_constraint c JOIN pg_class t ON t.oid=c.conrelid
            JOIN pg_class p ON p.oid=c.confrelid JOIN pg_namespace n ON n.oid=t.relnamespace
            WHERE n.nspname='public' AND c.contype='f' AND t.oid<>p.oid",
            (),
        )
        .map_err(fallo_base)?
    } else {
        Vec::new()
    };
    let mut pendientes: Vec<_> = esquema.lista("catalogos").iter().collect();
    while !pendientes.is_empty() {
        let posicion = pendientes
            .iter()
            .position(|catalogo| {
                let tabla = catalogo["tabla"].as_str().expect("Tabla incorporada");
                !dependencias.iter().any(|(hija, padre)| {
                    hija == tabla
                        && pendientes
                            .iter()
                            .any(|otro| otro["tabla"] == padre.as_str())
                })
            })
            .ok_or_else(|| error("Los catálogos iniciales tienen dependencias circulares."))?;
        let catalogo = pendientes.remove(posicion);
        insertar_catalogo(db, catalogo, None)?;
    }
    Ok(())
}

/// Para una fuente de vademécum incorporada por una migración, conserva los
/// registros anteriores y deja que PostgreSQL genere los nuevos identificadores.
fn insertar_catalogo(db: &mut Conexion, catalogo: &Value, fuente: Option<&str>) -> io::Result<()> {
    let tabla = catalogo["tabla"].as_str().expect("Tabla incorporada");
    let columnas = catalogo["columnas"]
        .as_array()
        .expect("Columnas incorporadas");
    let mut filas: Vec<_> = catalogo["filas"]
        .as_array()
        .expect("Filas de catálogo incorporadas")
        .iter()
        .collect();
    let mut indices: Vec<_> = (0..columnas.len()).collect();
    if let Some(fuente) = fuente {
        let id = columnas
            .iter()
            .position(|c| c == "id")
            .ok_or_else(|| error("Falta el identificador del vademécum."))?;
        let columna_fuente = columnas
            .iter()
            .position(|c| c == "fuente")
            .ok_or_else(|| error("Falta la fuente del vademécum."))?;
        filas.retain(|fila| fila[columna_fuente].as_str() == Some(fuente));
        filas.sort_by_key(|fila| fila[id].as_str().and_then(|v| v.parse::<u64>().ok()));
        indices.retain(|i| *i != id);
        if filas.is_empty() {
            return Err(error(format!(
                "No se encontró la fuente de referencia {fuente}."
            )));
        }
    }
    let columnas_sql = indices
        .iter()
        .map(|i| identificador(columnas[*i].as_str().expect("Nombre de columna")))
        .collect::<Vec<_>>()
        .join(",");
    let marcas = format!("({})", vec!["?"; indices.len()].join(","));
    for (i, lote) in filas.chunks(200).enumerate() {
        let mut parametros = Vec::with_capacity(indices.len() * lote.len());
        for fila in lote {
            let celdas = fila.as_array().expect("Fila incorporada");
            if celdas.len() != columnas.len() {
                return Err(error(format!(
                    "La fila de catálogo {tabla} tiene columnas inválidas."
                )));
            }
            parametros.extend(indices.iter().map(|indice| match &celdas[*indice] {
                Value::Null => Sql::NULL,
                Value::String(texto) => texto.as_str().into(),
                _ => unreachable!("Valores de referencia son texto o NULL"),
            }));
        }
        let marcas = vec![marcas.as_str(); lote.len()].join(",");
        db.exec_drop(
            &format!(
                "INSERT INTO {} ({columnas_sql}) VALUES {marcas}",
                public(tabla)
            ),
            Params::Positional(parametros),
        )
        .map_err(|_| {
            error(format!(
                "No se pudo instalar el catálogo {tabla}, lote {}.",
                i + 1
            ))
        })?;
    }
    Ok(())
}

fn establecer_secuencias(db: &mut Conexion, esquema: &Esquema) -> io::Result<()> {
    for secuencia in esquema.lista("secuencias") {
        let nombre = public(secuencia["nombre"].as_str().expect("Secuencia incorporada"));
        let valor = secuencia["valor"]
            .as_i64()
            .expect("Valor de secuencia incorporado");
        let utilizada = secuencia["utilizada"]
            .as_bool()
            .expect("Estado de secuencia incorporado");
        db.exec_drop(
            "SELECT setval(CAST(? AS regclass),?,?)",
            (&nombre, valor, utilizada),
        )
        .map_err(|_| error("No se pudo establecer la secuencia de un catálogo."))?;
    }
    Ok(())
}

fn instalar(db: &mut Conexion, esquema: &Esquema) -> io::Result<()> {
    aplicar_ddl(db, esquema, "ddl_antes")?;
    cargar_catalogos(db, esquema, false)?;
    aplicar_ddl(db, esquema, "ddl_despues")?;
    establecer_secuencias(db, esquema)
}

struct Actualizacion {
    migracion: String,
    sentencias: Vec<String>,
    datos: Option<DatosMigracion>,
    datos_antes: Option<DatosMigracion>,
}

#[derive(Clone, Copy)]
enum DatosMigracion {
    OrganizarClientes,
    IdentidadInicial,
    VerificarTenencia,
    AsignarTenencia,
    PlanEmpresaUno,
    CatalogosInventario,
    SerieSri,
    NormalizarClientes,
    ConfiguracionContable,
    SuperadministradorHistorico,
    CatalogosAgenda,
    Cie10,
    VademecumIeced,
    VademecumOms,
}

impl DatosMigracion {
    fn leer(valor: &Value) -> io::Result<Option<Self>> {
        match valor.as_str() {
            None if valor.is_null() => Ok(None),
            Some("organizar_clientes") => Ok(Some(Self::OrganizarClientes)),
            Some("identidad_inicial") => Ok(Some(Self::IdentidadInicial)),
            Some("verificar_tenencia") => Ok(Some(Self::VerificarTenencia)),
            Some("asignar_tenencia") => Ok(Some(Self::AsignarTenencia)),
            Some("plan_empresa_uno") => Ok(Some(Self::PlanEmpresaUno)),
            Some("catalogos_inventario") => Ok(Some(Self::CatalogosInventario)),
            Some("serie_sri") => Ok(Some(Self::SerieSri)),
            Some("normalizar_clientes") => Ok(Some(Self::NormalizarClientes)),
            Some("configuracion_contable") => Ok(Some(Self::ConfiguracionContable)),
            Some("superadministrador_historico") => Ok(Some(Self::SuperadministradorHistorico)),
            Some("catalogos_agenda") => Ok(Some(Self::CatalogosAgenda)),
            Some("cie10") => Ok(Some(Self::Cie10)),
            Some("vademecum_ieced") => Ok(Some(Self::VademecumIeced)),
            Some("vademecum_oms") => Ok(Some(Self::VademecumOms)),
            _ => Err(error(
                "El registro contiene una migración de datos desconocida.",
            )),
        }
    }

    fn aplicar(
        self,
        db: &mut Conexion,
        esquema: &Esquema,
        configuracion: &ConfiguracionHistorica,
    ) -> io::Result<()> {
        let (tabla, fuente) = match self {
            Self::OrganizarClientes => return migraciones_datos::organizar_clientes(db),
            Self::IdentidadInicial => return migraciones_datos::identidad_inicial(db),
            Self::VerificarTenencia => {
                return migraciones_datos::verificar_tenencia(db, configuracion);
            }
            Self::AsignarTenencia => return migraciones_datos::asignar_tenencia(db, configuracion),
            Self::PlanEmpresaUno => return migraciones_datos::plan_empresa_uno(db),
            Self::CatalogosInventario => return migraciones_datos::catalogos_inventario(db),
            Self::SerieSri => return migraciones_datos::serie_sri(db, configuracion),
            Self::NormalizarClientes => return migraciones_datos::normalizar_clientes(db),
            Self::ConfiguracionContable => return migraciones_datos::configuracion_contable(db),
            Self::SuperadministradorHistorico => {
                return migraciones_datos::superadministrador_historico(db, configuracion);
            }
            Self::CatalogosAgenda => return reconstruir_catalogos_agenda(db),
            Self::Cie10 => ("amb_cie10", None),
            Self::VademecumIeced => ("amb_vademecum", Some("IECED")),
            Self::VademecumOms => ("amb_vademecum", Some("OMS-2025")),
        };
        let catalogo = esquema
            .lista("catalogos")
            .iter()
            .find(|c| c["tabla"] == tabla)
            .ok_or_else(|| error(format!("Falta el catálogo de referencia {tabla}.")))?;
        insertar_catalogo(db, catalogo, fuente)
    }
}

fn reconstruir_catalogos_agenda(db: &mut Conexion) -> io::Result<()> {
    type Turno = (u64, u64, Option<String>, Option<String>, Option<String>);
    let mut ultimo = 0u64;
    loop {
        let turnos: Vec<Turno> = db.exec("SELECT id,id_empresa,consultorio,seguro,especialidad FROM amb_turnos WHERE id>? ORDER BY id LIMIT 300", (ultimo,)).map_err(fallo_base)?;
        if turnos.is_empty() {
            return Ok(());
        }
        let mut parametros = Vec::<Sql>::new();
        for (id, empresa, consultorio, seguro, especialidad) in turnos {
            ultimo = id;
            for (campo, nombre) in [
                ("consultorio", consultorio),
                ("seguro", seguro),
                ("especialidad", especialidad),
            ] {
                let Some(nombre) = nombre.as_deref().map(str::trim).filter(|n| !n.is_empty())
                else {
                    continue;
                };
                let normalizado = nombre.to_lowercase();
                let quirofano = campo == "consultorio"
                    && (normalizado.contains("quirofano") || normalizado.contains("quirófano"));
                parametros.extend([
                    empresa.into(),
                    campo.into(),
                    nombre.into(),
                    crate::modulos::clinica::clave_nombre(nombre).into(),
                    quirofano.into(),
                ]);
            }
        }
        if !parametros.is_empty() {
            let marcas = vec!["(?,?,?,?,?,CURRENT_TIMESTAMP AT TIME ZONE 'UTC',CURRENT_TIMESTAMP AT TIME ZONE 'UTC')"; parametros.len()/5].join(",");
            db.exec_drop(&format!("INSERT INTO public.amb_catalogos_agenda (id_empresa,campo,nombre,clave_nombre,es_quirofano,created_at,updated_at) VALUES {marcas} ON CONFLICT DO NOTHING"), Params::Positional(parametros)).map_err(fallo_base)?;
        }
    }
}

fn seleccionar_actualizaciones(estado: &Estado) -> io::Result<Vec<Actualizacion>> {
    let registro: Vec<Value> = serde_json::from_str(ACTUALIZACIONES)
        .map_err(|_| error("El registro de actualizaciones incorporado es inválido."))?;
    let mut disponibles: Vec<Actualizacion> = registro
        .iter()
        .map(|valor| {
            Ok(Actualizacion {
                migracion: valor["migracion"]
                    .as_str()
                    .expect("Migración incorporada")
                    .to_owned(),
                sentencias: valor["sentencias"]
                    .as_array()
                    .expect("Sentencias incorporadas")
                    .iter()
                    .map(|s| s.as_str().expect("Sentencia incorporada").to_owned())
                    .collect(),
                datos: DatosMigracion::leer(&valor["datos"])?,
                datos_antes: DatosMigracion::leer(&valor["datos_antes"])?,
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    if !estado.desconocidas.is_empty()
        || estado.faltantes.is_empty()
        || estado.faltantes.len() > disponibles.len()
    {
        return Err(error(
            "La revisión de la base no admite todavía una actualización nativa. Consulta --estado.",
        ));
    }
    let inicio = disponibles.len() - estado.faltantes.len();
    if !disponibles[inicio..]
        .iter()
        .map(|a| a.migracion.as_str())
        .eq(estado.faltantes.iter().map(String::as_str))
    {
        return Err(error(
            "Las migraciones pendientes no forman una secuencia de actualización nativa compatible.",
        ));
    }
    Ok(disponibles.split_off(inicio))
}

fn actualizar(
    db: &mut Conexion,
    esquema: &Esquema,
    actualizaciones: Vec<Actualizacion>,
    configuracion: &ConfiguracionHistorica,
) -> io::Result<()> {
    let lote = db
        .exec_first::<i64, _>("SELECT COALESCE(MAX(batch),0)+1 FROM public.migrations", ())
        .map_err(fallo_base)?
        .ok_or_else(|| error("No se pudo determinar el lote de actualización."))?;
    for actualizacion in actualizaciones {
        if let Some(datos) = actualizacion.datos_antes {
            datos.aplicar(db, esquema, configuracion).map_err(|e| {
                error(format!(
                    "Falló la preparación de datos {}: {e}",
                    actualizacion.migracion
                ))
            })?;
        }
        for (i, sentencia) in actualizacion.sentencias.iter().enumerate() {
            ejecutar_sql(db, sentencia).map_err(|_| {
                error(format!(
                    "Falló la actualización {} en la sentencia {}.",
                    actualizacion.migracion,
                    i + 1
                ))
            })?;
        }
        if let Some(datos) = actualizacion.datos {
            datos.aplicar(db, esquema, configuracion).map_err(|e| {
                error(format!(
                    "Falló la actualización de datos {}: {e}",
                    actualizacion.migracion
                ))
            })?;
        }
        db.exec_drop(
            "INSERT INTO public.migrations (migration,batch) VALUES (?,?)",
            (&actualizacion.migracion, lote),
        )
        .map_err(fallo_base)?;
    }
    if !estructura_coincide(db, esquema)? {
        return Err(error(
            "La actualización resultante difiere del esquema de referencia. Se conservará la revisión anterior.",
        ));
    }
    Ok(())
}

// Las tablas actuales solo pueden reutilizarse para restablecer los datos si sus
// definiciones, secuencias, restricciones e índices coinciden con la referencia.
fn estructura_coincide(db: &mut Conexion, esquema: &Esquema) -> io::Result<bool> {
    let especial = db.exec_first::<bool,_>("SELECT EXISTS(SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
        WHERE n.nspname='public' AND (c.relkind NOT IN ('r','i','S') OR c.relkind='r' AND (c.relpersistence<>'p' OR c.relrowsecurity OR c.relispartition)))
        OR EXISTS(SELECT 1 FROM pg_trigger t JOIN pg_class c ON c.oid=t.tgrelid JOIN pg_namespace n ON n.oid=c.relnamespace
        WHERE n.nspname='public' AND NOT t.tgisinternal)", ()).map_err(fallo_base)?.unwrap_or(true);
    if especial {
        eprintln!("Esquema PostgreSQL: se encontraron relaciones, tablas o disparadores fuera de la referencia admitida.");
        return Ok(false);
    }
    type Columna = (
        String,
        String,
        String,
        bool,
        Option<String>,
        String,
        String,
        bool,
    );
    let columnas: Vec<Columna> = db.exec("SELECT c.relname,a.attname,format_type(a.atttypid,a.atttypmod),a.attnotnull,
        pg_get_expr(d.adbin,d.adrelid),a.attidentity::text,a.attgenerated::text,a.attcollation=t.typcollation
        FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace JOIN pg_attribute a ON a.attrelid=c.oid
        JOIN pg_type t ON t.oid=a.atttypid LEFT JOIN pg_attrdef d ON d.adrelid=a.attrelid AND d.adnum=a.attnum
        WHERE n.nspname='public' AND c.relkind='r' AND a.attnum>0 AND NOT a.attisdropped ORDER BY c.relname,a.attnum", ()).map_err(fallo_base)?;
    let mut tablas = BTreeMap::<String, Vec<String>>::new();
    for (tabla, nombre, tipo, obligatoria, valor, identidad, generada, colacion_predeterminada) in
        columnas
    {
        if !identidad.is_empty() || !generada.is_empty() || !colacion_predeterminada {
            eprintln!("Esquema PostgreSQL: la columna {tabla}.{nombre} tiene una identidad, generación o colación distinta de la referencia.");
            return Ok(false);
        }
        let valor = valor.map_or(String::new(), |valor| format!(" DEFAULT {valor}"));
        let nulo = if obligatoria { " NOT NULL" } else { "" };
        tablas
            .entry(tabla)
            .or_default()
            .push(format!("{} {tipo}{valor}{nulo}", identificador(&nombre)));
    }
    let mut antes: HashSet<String> = tablas
        .into_iter()
        .map(|(tabla, columnas)| {
            format!(
                "CREATE TABLE {} (\n    {}\n)",
                public(&tabla),
                columnas.join(",\n    ")
            )
        })
        .collect();
    type Secuencia = (String, String, i64, i64, i64, i64, i64, bool);
    let secuencias: Vec<Secuencia> = db.exec("SELECT c.relname,format_type(s.seqtypid,NULL),s.seqstart,s.seqincrement,s.seqmin,s.seqmax,s.seqcache,s.seqcycle
        FROM pg_sequence s JOIN pg_class c ON c.oid=s.seqrelid JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname='public'", ()).map_err(fallo_base)?;
    for (nombre, tipo, inicio, incremento, minimo, maximo, cache, ciclo) in secuencias {
        let ciclo = if ciclo { "CYCLE" } else { "NO CYCLE" };
        antes.insert(format!("CREATE SEQUENCE {} AS {tipo} INCREMENT BY {incremento} MINVALUE {minimo} MAXVALUE {maximo} START WITH {inicio} CACHE {cache} {ciclo}", public(&nombre)));
    }
    let propiedades: Vec<(String,String,String)> = db.exec("SELECT s.relname,t.relname,a.attname FROM pg_depend d
        JOIN pg_class s ON s.oid=d.objid JOIN pg_namespace n ON n.oid=s.relnamespace JOIN pg_class t ON t.oid=d.refobjid
        JOIN pg_attribute a ON a.attrelid=t.oid AND a.attnum=d.refobjsubid WHERE d.classid='pg_class'::regclass
        AND d.refclassid='pg_class'::regclass AND s.relkind='S' AND n.nspname='public' AND d.deptype='a'", ()).map_err(fallo_base)?;
    for (nombre, tabla, columna) in propiedades {
        antes.insert(format!(
            "ALTER SEQUENCE {} OWNED BY {}.{}",
            public(&nombre),
            public(&tabla),
            identificador(&columna)
        ));
    }
    let esperadas_antes: HashSet<String> = esquema
        .textos("ddl_antes")
        .into_iter()
        .map(str::to_owned)
        .collect();
    if !comparar_definiciones("tablas y secuencias", &antes, &esperadas_antes) {
        return Ok(false);
    }
    let restricciones = restricciones_referencia(db)?;
    let mut despues: HashSet<String> = restricciones
        .into_iter()
        .map(|(tabla, nombre, definicion)| {
            format!(
                "ALTER TABLE {} ADD CONSTRAINT {} {definicion}",
                public(&tabla),
                identificador(&nombre)
            )
        })
        .collect();
    let indices: Vec<String> = db.exec("SELECT pg_get_indexdef(i.indexrelid) FROM pg_index i JOIN pg_class t ON t.oid=i.indrelid
        JOIN pg_namespace n ON n.oid=t.relnamespace WHERE n.nspname='public' AND NOT EXISTS
        (SELECT 1 FROM pg_constraint c WHERE c.conindid=i.indexrelid AND c.contype IN ('p','u','x'))", ()).map_err(fallo_base)?;
    despues.extend(indices);
    let esperadas_despues = esquema
        .textos("ddl_despues")
        .into_iter()
        .map(str::to_owned)
        .collect();
    Ok(comparar_definiciones("restricciones e índices", &despues, &esperadas_despues))
}

fn restricciones_referencia(db: &mut Conexion) -> io::Result<Vec<(String, String, String)>> {
    let version = db.exec_first::<u64,_>("SELECT current_setting('server_version_num')::bigint", ())
        .map_err(fallo_base)?
        .ok_or_else(|| error("No se pudo determinar la versión de PostgreSQL."))?;
    // Desde PostgreSQL 18 una restricción NOT NULL también tiene una fila en
    // pg_constraint. La referencia ya verifica esa obligación en pg_attribute.
    // Solo se omiten las entradas redundantes, locales, aplicadas y validadas.
    let filtro = if version >= 180000 {
        "AND NOT (c.contype = 'n' AND c.convalidated AND c.conenforced
            AND c.conislocal AND c.coninhcount = 0 AND NOT c.connoinherit
            AND NOT c.condeferrable AND cardinality(c.conkey) = 1
            AND EXISTS (SELECT 1 FROM pg_attribute a
                WHERE a.attrelid = c.conrelid AND a.attnum = c.conkey[1]
                AND a.attnotnull AND NOT a.attisdropped))"
    } else {
        ""
    };
    db.exec(format!("SELECT t.relname,c.conname,pg_get_constraintdef(c.oid)
        FROM pg_constraint c JOIN pg_class t ON t.oid=c.conrelid
        JOIN pg_namespace n ON n.oid=t.relnamespace WHERE n.nspname='public' {filtro}"), ())
        .map_err(fallo_base)
}

fn comparar_definiciones(
    grupo: &str,
    actuales: &HashSet<String>,
    esperadas: &HashSet<String>,
) -> bool {
    if actuales == esperadas {
        return true;
    }
    let mut faltan: Vec<_> = esperadas.difference(actuales).collect();
    let mut sobran: Vec<_> = actuales.difference(esperadas).collect();
    faltan.sort_unstable();
    sobran.sort_unstable();
    eprintln!("Esquema PostgreSQL ({grupo}): {} definiciones esperadas ausentes y {} definiciones distintas o adicionales.", faltan.len(), sobran.len());
    for definicion in faltan.iter().take(10) {
        eprintln!("Esquema esperado: {}", definicion.replace('\n', " "));
    }
    for definicion in sobran.iter().take(10) {
        eprintln!("Esquema encontrado: {}", definicion.replace('\n', " "));
    }
    false
}

fn restablecer_datos(db: &mut Conexion, esquema: &Esquema) -> io::Result<()> {
    let tablas = esquema
        .textos("tablas")
        .into_iter()
        .map(public)
        .collect::<Vec<_>>()
        .join(",");
    ejecutar_sql(
        db,
        &format!("TRUNCATE TABLE {tablas} RESTART IDENTITY RESTRICT"),
    )?;
    cargar_catalogos(db, esquema, true)?;
    establecer_secuencias(db, esquema)
}

fn vaciar(db: &mut Conexion, esquema: &Esquema, estado: &Estado) -> io::Result<()> {
    let tablas: HashSet<_> = esquema.textos("tablas").into_iter().collect();
    let secuencias: HashSet<_> = esquema
        .lista("secuencias")
        .iter()
        .map(|s| s["nombre"].as_str().expect("Secuencia incorporada"))
        .collect();
    for (nombre, tipo) in &estado.objetos {
        let conocido = match tipo.as_str() {
            "r" => tablas.contains(nombre.as_str()),
            "S" => secuencias.contains(nombre.as_str()),
            _ => false,
        };
        if !conocido {
            return Err(error(format!(
                "El restablecimiento encontró una relación ajena al esquema: {nombre}."
            )));
        }
    }
    let tablas: Vec<_> = estado
        .objetos
        .iter()
        .filter(|(_, tipo)| tipo == "r")
        .map(|(nombre, _)| public(nombre))
        .collect();
    if !tablas.is_empty() {
        ejecutar_sql(db, &format!("DROP TABLE {} RESTRICT", tablas.join(",")))?;
    }
    let restantes: Vec<String> = db.exec("SELECT c.relname FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname='public' AND c.relkind='S'", ()).map_err(fallo_base)?;
    let secuencias: Vec<_> = restantes.iter().map(|nombre| public(nombre)).collect();
    if !secuencias.is_empty() {
        ejecutar_sql(
            db,
            &format!("DROP SEQUENCE IF EXISTS {} RESTRICT", secuencias.join(",")),
        )?;
    }
    Ok(())
}

fn superadmin(db: &mut Conexion, correo: &str) -> io::Result<Option<String>> {
    let existente: Option<(bool, bool, bool)> = db.exec_first(
        "SELECT activo,is_admin,is_admin_global FROM public.users WHERE LOWER(email)=? FOR UPDATE", (correo,),
    ).map_err(fallo_base)?;
    if let Some((activo, admin, global)) = existente {
        if activo && admin && global {
            return Ok(None);
        }
        return Err(error(
            "El correo ya corresponde a una cuenta sin el perfil de superadministración activa.",
        ));
    }
    let mut aleatorio = [0u8; 18];
    getrandom::fill(&mut aleatorio)
        .map_err(|_| error("No se pudo generar la contraseña inicial."))?;
    let clave: String = aleatorio.iter().map(|byte| format!("{byte:02x}")).collect();
    super::usuarios::crear_en(
        db,
        correo,
        "Superadministrador Aitrol",
        &clave,
        true,
        true,
        true,
    )?;
    Ok(Some(clave))
}

fn preparar(
    db: &mut Conexion,
    esquema: &Esquema,
    opciones: &Opciones,
) -> io::Result<(Estado, Option<String>)> {
    if !opciones.aplicar && !opciones.restaurar {
        return Ok((Estado::leer(db, esquema)?, None));
    }
    db.escritura(|db| -> Result<_, ErrorOperacion> {
        db.exec_drop("SET LOCAL search_path TO public,pg_catalog", ())?;
        db.exec_drop("SET LOCAL lock_timeout = '15s'", ())?;
        db.exec_drop("SET LOCAL statement_timeout = '360s'", ())?;
        if db.exec_first::<bool, _>("SELECT pg_try_advisory_xact_lock(617241103192)", ())?
            != Some(true)
        {
            return Err(error("Ya hay una preparación de PostgreSQL en curso.").into());
        }
        let mut estado = Estado::leer(db, esquema)?;
        if opciones.restaurar {
            ejecutar_sql(db, RESTAURAR_NOMBRES)?;
            return Ok((Estado::leer(db, esquema)?, None));
        }
        let mantener_fisicos = estado.fisico || opciones.nombres_fisicos;
        if opciones.fresh {
            if estado.fisico {
                ejecutar_sql(db, RESTAURAR_NOMBRES)?;
                estado = Estado::leer(db, esquema)?;
            }
            if estado.completo() && estructura_coincide(db, esquema)? {
                restablecer_datos(db, esquema)?;
            } else {
                vaciar(db, esquema, &estado)?;
            }
            estado = Estado::leer(db, esquema)?;
        }
        if estado.objetos.is_empty() && !estado.fisico {
            instalar(db, esquema)?;
        } else if !estado.completo() {
            let actualizaciones = seleccionar_actualizaciones(&estado)?;
            if estado.fisico {
                ejecutar_sql(db, RESTAURAR_NOMBRES)?;
            }
            actualizar(db, esquema, actualizaciones, &opciones.historica)?;
        }
        let estado_instalado = Estado::leer(db, esquema)?;
        if !estado_instalado.completo() {
            return Err(error("La instalación no coincide con el esquema de referencia.").into());
        }
        let clave = match opciones.superadmin.as_deref() {
            Some(correo) => superadmin(db, correo)?,
            None => None,
        };
        if mantener_fisicos && !estado_instalado.fisico {
            ejecutar_sql(db, NOMBRES_FISICOS)?;
        }
        let finalizado = Estado::leer(db, esquema)?;
        if !finalizado.completo() || finalizado.fisico != mantener_fisicos {
            return Err(error("Falló la comprobación final del esquema PostgreSQL.").into());
        }
        Ok((finalizado, clave))
    })
    .map_err(|e| e.0)
}

// El trabajador de mantenimiento utiliza la conexión de la propia cola.
// No acepta una base alternativa, restablecimientos o creación de administradores.
pub(crate) fn aplicar_mantenimiento(db: &mut Conexion) -> io::Result<String> {
    if matches!(db, Conexion::Maria(_)) {
        return Err(error("La actualización requiere PostgreSQL."));
    }
    let proyecto = env::var_os("AITROL_PROJECT_ROOT")
        .map(PathBuf::from)
        .map_or_else(env::current_dir, Ok)?;
    let valores = nativo::leer_perfil(&nativo::perfil_local(&proyecto)).unwrap_or_default();
    let opciones = Opciones {
        aplicar: true,
        historica: ConfiguracionHistorica::leer(&proyecto, &valores, false),
        ..Opciones::default()
    };
    let base = db
        .exec_first::<String, _>("SELECT current_database()", ())
        .map_err(fallo_base)?
        .ok_or_else(|| error("No se pudo identificar la base de mantenimiento."))?;
    opciones.validar_base(&base)?;
    let esquema = Esquema::cargar()?;
    let (finalizado, _) = preparar(db, &esquema, &opciones)?;
    Ok(format!(
        "Esquema PostgreSQL comprobado. {} migraciones, {} tablas lógicas, nombres físicos {}.",
        esquema.lista("migraciones").len(),
        esquema.lista("tablas").len(),
        if finalizado.fisico {
            "activos"
        } else {
            "no activos"
        }
    ))
}

pub(crate) fn estadisticas_mantenimiento(db: &mut Conexion) -> io::Result<String> {
    let esquema = Esquema::cargar()?;
    let estado = Estado::leer(db, &esquema)?;
    let esperadas: HashSet<_> = esquema.textos("tablas").into_iter().collect();
    let tablas: Vec<(String, String, String)> = if estado.fisico {
        let mapa: Vec<(String, String)> = db.exec("SELECT sis_tabla_logica,sis_tabla_fisica FROM aitrol_datos.sis_mapa_nombres ORDER BY sis_tabla_logica", ()).map_err(fallo_base)?;
        mapa.into_iter()
            .filter(|(logica, _)| esperadas.contains(logica.as_str()))
            .map(|(logica, fisica)| (logica, "aitrol_datos".into(), fisica))
            .collect()
    } else {
        estado
            .objetos
            .into_iter()
            .filter(|(nombre, tipo)| tipo == "r" && esperadas.contains(nombre.as_str()))
            .map(|(nombre, _)| (nombre.clone(), "public".into(), nombre))
            .collect()
    };
    if tablas.is_empty() {
        return Err(error("No se encontraron tablas de Aitrol para analizar."));
    }
    for (analizadas, (logica, espacio, tabla)) in tablas.iter().enumerate() {
        let resultado = db.escritura(|db| -> Result<(), ErrorOperacion> {
            db.exec_drop("SET LOCAL lock_timeout = '10s'", ())?;
            db.exec_drop("SET LOCAL statement_timeout = '120s'", ())?;
            ejecutar_sql(db, &format!("ANALYZE {}.{}", identificador(espacio), identificador(tabla)))?;
            Ok(())
        });
        if resultado.is_err() {
            return Err(error(format!(
                "No se pudo analizar la tabla {logica}. Se actualizaron {analizadas} de {} tablas. Revisa los bloqueos, permisos o el tiempo de análisis.",
                tablas.len()
            )));
        }
    }
    Ok(format!(
        "Análisis de PostgreSQL ejecutado para {} tablas de Aitrol.",
        tablas.len()
    ))
}

pub(super) fn ejecutar(argumentos: impl Iterator<Item = OsString>) -> io::Result<ExitCode> {
    let mut argumentos = argumentos.peekable();
    if argumentos
        .peek()
        .is_some_and(|a| a == "--help" || a == "-h")
    {
        println!("{USO}");
        return Ok(ExitCode::SUCCESS);
    }
    let mut opciones = Opciones::leer(argumentos)?;
    let proyecto = env::var_os("AITROL_PROJECT_ROOT")
        .map(PathBuf::from)
        .map_or_else(env::current_dir, Ok)?;
    let perfil = opciones
        .perfil
        .clone()
        .unwrap_or_else(|| nativo::perfil_local(&proyecto));
    let valores = nativo::leer_perfil(&perfil)?;
    opciones.historica =
        ConfiguracionHistorica::leer(&proyecto, &valores, opciones.superadmin.is_none());
    if valores.get("DB_CONNECTION").map(String::as_str) != Some("pgsql") {
        return Err(error("La preparación requiere un perfil PostgreSQL local."));
    }
    let base = valores
        .get("DB_DATABASE")
        .map(String::as_str)
        .unwrap_or_default();
    opciones.validar_base(base)?;
    let mut db = Conexion::abrir(nativo::configurar_base(&valores)?).map_err(fallo_base)?;
    let destino = db
        .exec_first::<String, _>("SELECT current_database()", ())
        .map_err(fallo_base)?;
    if destino.as_deref() != Some(base) {
        return Err(error("La base conectada no coincide con el perfil."));
    }
    let version = db
        .exec_first::<u64, _>("SELECT current_setting('server_version_num')::bigint", ())
        .map_err(fallo_base)?
        .unwrap_or_default();
    if version < 150000 {
        return Err(error("La instalación requiere PostgreSQL 15 o posterior."));
    }
    if opciones.estadisticas {
        return Ok(match estadisticas_mantenimiento(&mut db) {
            Ok(detalle) => {
                println!("{detalle}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        });
    }
    let esquema = Esquema::cargar()?;
    let (estado, clave) = preparar(&mut db, &esquema, &opciones)?;
    let mut salida = io::stdout().lock();
    writeln!(salida, "Base PostgreSQL local: {base}.")?;
    estado.informar(&esquema, &mut salida)?;
    if let Some(correo) = opciones.superadmin {
        writeln!(salida, "Superadministrador activo: {correo}.")?;
        if let Some(clave) = clave {
            writeln!(
                salida,
                "Contraseña inicial, se muestra una sola vez: {clave}"
            )?;
            writeln!(salida, "Cambia esta contraseña al ingresar al sistema.")?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn exige_confirmacion_de_la_base_para_restablecer() {
        let opciones = |args: &[&str]| Opciones::leer(args.iter().copied().map(OsString::from));
        let fresh = opciones(&["--aplicar", "--fresh"]).unwrap();
        assert!(fresh.validar_base("aitrol").is_err());
        assert!(fresh.validar_base("aitrol_pruebas").is_ok());
        assert!(fresh.validar_base("otra_base").is_err());
        let confirmada = opciones(&["--aplicar", "--fresh", "--confirmar-borrado=aitrol"]).unwrap();
        assert!(confirmada.validar_base("aitrol").is_ok());
        assert!(confirmada.validar_base("aitrol_pruebas").is_err());
        assert!(opciones(&["--fresh"]).is_err());
        assert!(opciones(&["--aplicar", "--restaurar-nombres"]).is_err());
        assert!(opciones(&["--aplicar", "--superadmin=invalido"]).is_err());
        assert!(opciones(&["--estadisticas"]).unwrap().estadisticas);
        assert!(opciones(&["--estadisticas", "--aplicar"]).is_err());
        assert!(opciones(&["--estadisticas", "--fresh"]).is_err());
    }

    #[test]
    fn actualizaciones_exigen_un_historial_contiguo_y_conocido() {
        let esquema = Esquema::cargar().unwrap();
        let migraciones = esquema.textos("migraciones");
        let mut estado = Estado {
            objetos: Vec::new(),
            fisico: false,
            faltantes: migraciones[migraciones.len() - 3..]
                .iter()
                .map(|m| m.to_string())
                .collect(),
            desconocidas: Vec::new(),
            tablas_faltantes: Vec::new(),
        };
        assert_eq!(seleccionar_actualizaciones(&estado).unwrap().len(), 3);
        estado.faltantes.remove(0);
        assert_eq!(seleccionar_actualizaciones(&estado).unwrap().len(), 2);
        estado.faltantes.pop();
        assert!(seleccionar_actualizaciones(&estado).is_err());
        estado.faltantes = vec![migraciones.last().unwrap().to_string()];
        estado.desconocidas.push("revision-desconocida".into());
        assert!(seleccionar_actualizaciones(&estado).is_err());
        estado.desconocidas.clear();
        estado.faltantes = migraciones.iter().map(|m| m.to_string()).collect();
        assert_eq!(seleccionar_actualizaciones(&estado).unwrap().len(), migraciones.len());
        estado.faltantes.remove(1);
        assert!(seleccionar_actualizaciones(&estado).is_err());
    }

    #[test]
    #[ignore = "requiere una base PostgreSQL local descartable en la revisión 3, 10, 19 o 40"]
    fn actualiza_tenencia_identidad_y_sucursales_iniciales() {
        use crate::modulos::empresas::insertar_id;
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let revision = env::var("AITROL_PRUEBA_REVISION_HISTORICA")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!([3, 10, 19, 40].contains(&revision));
        let configuracion = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(configuracion["DB_HOST"], "127.0.0.1");
        assert_eq!(configuracion["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&configuracion).unwrap()).unwrap();
        assert_eq!(
            db.exec_first::<String, _>("SELECT current_database()", ())
                .unwrap()
                .as_deref(),
            Some("aitrol_pruebas")
        );
        let esquema = Esquema::cargar().unwrap();
        let anterior = Estado::leer(&mut db, &esquema).unwrap();
        assert_eq!(
            seleccionar_actualizaciones(&anterior).unwrap().len(),
            esquema.lista("migraciones").len() - revision
        );
        let usuario = insertar_id(&mut db,"INSERT INTO users(name,email,password) VALUES ('Usuario histórico','usuario-legado@example.invalid','hash de prueba')",()).unwrap();
        if revision >= 10 {
            db.exec_drop("UPDATE users SET is_admin=TRUE WHERE id=?", (usuario,))
                .unwrap();
        }
        let mut empresa = None;
        let mut cliente = None;
        let mut proveedor = None;
        let mut rol = None;
        let mut permiso = None;
        let mut bodegas = Vec::new();
        let mut banco = None;
        if [10, 19, 40].contains(&revision) {
            let id = insertar_id(&mut db,"INSERT INTO erp_empresas(ruc,razon_social) VALUES ('9900000000001','Empresa histórica')",()).unwrap();
            empresa = Some(id);
            if revision == 10 {
                cliente = Some(insertar_id(&mut db,"INSERT INTO erp_clientes(tipo_identificacion,identificacion,nombre,email,telefono) VALUES ('cedula','9999900001','Cliente histórico','cliente@example.invalid','0990000000')",()).unwrap());
                db.exec_drop("UPDATE menu SET nombre='Configuración personalizada' WHERE id=(SELECT padre_id FROM menu WHERE ruta='configuracion.menu.index')",()).unwrap();
                db.exec_drop(
                    "INSERT INTO menu(nombre,icono,orden) VALUES ('Inventarios','bi-star',91)",
                    (),
                )
                .unwrap();
            } else if revision == 19 {
                let usuario_persona = insertar_id(&mut db,"INSERT INTO personas(nombre,email) VALUES ('Usuario histórico','usuario-legado@example.invalid')",()).unwrap();
                db.exec_drop(
                    "UPDATE users SET id_persona=? WHERE id=?",
                    (usuario_persona, usuario),
                )
                .unwrap();
                let persona = insertar_id(&mut db,"INSERT INTO personas(nombre,id_tipo_identificacion,identificacion) VALUES ('Cliente y proveedor histórico',1,'9999900001')",()).unwrap();
                cliente = Some(insertar_id(&mut db,"INSERT INTO erp_clientes(id_persona,tipo_identificacion,identificacion,nombre) VALUES (?,'cedula','9999900001','Cliente histórico')",(persona,)).unwrap());
                proveedor = Some(insertar_id(&mut db,"INSERT INTO erp_proveedores(id_persona,tipo_identificacion,identificacion,nombre) VALUES (?,'cedula','9999900001','Proveedor histórico')",(persona,)).unwrap());
                let r = insertar_id(
                    &mut db,
                    "INSERT INTO roles(nombre) VALUES ('Rol histórico')",
                    (),
                )
                .unwrap();
                let p = db
                    .exec_first::<u64, _>(
                        "SELECT id FROM permisos WHERE opcion='clientes.lista' AND accion='leer'",
                        (),
                    )
                    .unwrap()
                    .unwrap();
                db.exec_drop(
                    "INSERT INTO rol_usuario(id_usuario,id_rol) VALUES (?,?)",
                    (usuario, r),
                )
                .unwrap();
                db.exec_drop(
                    "INSERT INTO permiso_rol(id_rol,id_permiso) VALUES (?,?)",
                    (r, p),
                )
                .unwrap();
                db.exec_drop("INSERT INTO permiso_usuario(id_usuario,id_permiso,permitido) VALUES (?,?,FALSE)",(usuario,p)).unwrap();
                rol = Some(r);
                permiso = Some(p);
            } else {
                let otra = insertar_id(&mut db,"INSERT INTO erp_empresas(ruc,razon_social) VALUES ('9900000000002','Otra empresa')",()).unwrap();
                for e in [id, otra] {
                    let b = insertar_id(&mut db,"INSERT INTO inv_bodegas(id_empresa,codigo,nombre) VALUES (?,'ALM','Almacén histórico')",(e,)).unwrap();
                    bodegas.push((e, b));
                }
                banco=Some(insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,codigo,nombre,tipo,moneda,saldo) VALUES (?,'BANCO','Banco histórico','banco','USD',12345)",(id,)).unwrap());
            }
        }
        if [10, 19].contains(&revision) {
            let opciones = Opciones {
                aplicar: true,
                ..Opciones::default()
            };
            let error = preparar(&mut db, &esquema, &opciones).unwrap_err();
            assert!(
                error.to_string().contains("AITROL_EMPRESA_INICIAL"),
                "{error}"
            );
            assert_eq!(
                Estado::leer(&mut db, &esquema).unwrap().faltantes,
                anterior.faltantes
            );
        }
        let valores = empresa
            .map(|e| {
                [("AITROL_EMPRESA_INICIAL".into(), e.to_string())]
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
        let opciones = Opciones {
            aplicar: true,
            nombres_fisicos: revision == 40,
            historica: ConfiguracionHistorica::de_prueba(valores),
            ..Opciones::default()
        };
        let (finalizado, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(finalizado.completo());
        if revision < 20 {
            assert_eq!(db.exec_first::<String,_>("SELECT p.nombre FROM personas p JOIN users u ON u.id_persona=p.id WHERE u.id=?",(usuario,)).unwrap().as_deref(),Some("Usuario histórico"));
            let tenencia: Option<u64> = db
                .exec_first(
                    "SELECT COALESCE(id_empresa,0) FROM users WHERE id=?",
                    (usuario,),
                )
                .unwrap();
            assert_eq!(tenencia, Some(empresa.unwrap_or(0)));
            assert_eq!(
                db.exec_first::<bool, _>(
                    "SELECT is_admin_global FROM users WHERE id=?",
                    (usuario,)
                )
                .unwrap(),
                Some(revision != 3)
            );
        }
        if let Some(c) = cliente {
            assert_eq!(
                db.exec_first::<u64, _>("SELECT id_empresa FROM erp_clientes WHERE id=?", (c,))
                    .unwrap(),
                empresa
            );
            let persona = db
                .exec_first::<u64, _>("SELECT id_persona FROM erp_clientes WHERE id=?", (c,))
                .unwrap()
                .unwrap();
            assert_eq!(
                db.exec_first::<String, _>(
                    "SELECT identificacion FROM personas WHERE id=?",
                    (persona,)
                )
                .unwrap()
                .as_deref(),
                Some("9999900001")
            );
            if let Some(p) = proveedor {
                assert_eq!(
                    db.exec_first::<(u64, u64), _>(
                        "SELECT id_empresa,id_persona FROM erp_proveedores WHERE id=?",
                        (p,)
                    )
                    .unwrap(),
                    Some((empresa.unwrap(), persona))
                );
            }
        }
        if let (Some(r), Some(p), Some(e)) = (rol, permiso, empresa) {
            assert_eq!(
                db.exec_first::<u64, _>("SELECT id_empresa FROM roles WHERE id=?", (r,))
                    .unwrap(),
                Some(e)
            );
            assert_eq!(
                db.exec_first::<u64, _>(
                    "SELECT id_empresa FROM permiso_rol WHERE id_rol=? AND id_permiso=?",
                    (r, p)
                )
                .unwrap(),
                Some(e)
            );
            assert_eq!(db.exec_first::<(u64,bool),_>("SELECT id_empresa,permitido FROM permiso_usuario WHERE id_usuario=? AND id_permiso=?",(usuario,p)).unwrap(),Some((e,false)));
        }
        if revision == 10 {
            assert_eq!(
                db.exec_first::<(String, i64), _>(
                    "SELECT icono,orden FROM menu WHERE nombre='Inventarios' AND ruta IS NULL",
                    ()
                )
                .unwrap(),
                Some(("bi-star".into(), 91))
            );
            assert_eq!(db.exec_first::<String,_>("SELECT p.nombre FROM menu m JOIN menu p ON p.id=m.padre_id WHERE m.ruta='configuracion.sucursales.index'",()).unwrap().as_deref(),Some("Configuración personalizada"));
        }
        for (e, b) in bodegas {
            assert_eq!(db.exec_first::<(u64,String),_>("SELECT s.id_empresa,s.codigo FROM inv_bodegas b JOIN erp_sucursales s ON s.id=b.id_sucursal WHERE b.id=? AND b.id_empresa=?",(b,e)).unwrap(),Some((e,"PRINCIPAL".into())));
        }
        if let Some(b) = banco {
            assert_eq!(db.exec_first::<(i64,String),_>("SELECT b.saldo,s.codigo FROM cb_cuentas b JOIN erp_sucursales s ON s.id=b.id_sucursal AND s.id_empresa=b.id_empresa WHERE b.id=?",(b,)).unwrap(),Some((12345,"PRINCIPAL".into())));
        }
        let (repetido, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(repetido.completo());
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM public.migrations", ())
                .unwrap(),
            Some(esquema.lista("migraciones").len() as u64)
        );
    }

    #[test]
    #[ignore = "requiere una base PostgreSQL local descartable en la revisión 50, 74 o 76"]
    fn actualiza_identidad_inventario_y_configuracion_contable_historica() {
        use crate::modulos::empresas::insertar_id;
        use serde_json::json;
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let revision = env::var("AITROL_PRUEBA_REVISION_HISTORICA")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!([50, 74, 76].contains(&revision));
        let configuracion = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(configuracion["DB_HOST"], "127.0.0.1");
        assert_eq!(configuracion["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&configuracion).unwrap()).unwrap();
        assert_eq!(
            db.exec_first::<String, _>("SELECT current_database()", ())
                .unwrap()
                .as_deref(),
            Some("aitrol_pruebas")
        );
        let esquema = Esquema::cargar().unwrap();
        let anterior = Estado::leer(&mut db, &esquema).unwrap();
        assert!(!anterior.fisico);
        assert_eq!(
            seleccionar_actualizaciones(&anterior).unwrap().len(),
            esquema.lista("migraciones").len() - revision
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM erp_empresas", ())
                .unwrap(),
            Some(0)
        );

        let empresa = |db: &mut Conexion, ruc: &str| {
            insertar_id(db,"INSERT INTO erp_empresas(ruc,razon_social,activo) VALUES (?,'Empresa descartable histórica',TRUE)",(ruc,)).unwrap()
        };
        let propia = empresa(&mut db, "9900000000001");
        let ajena = empresa(&mut db, "9900000000002");
        let incompatible = empresa(&mut db, "9900000000003");
        assert_eq!(propia, 1);
        let matriz = insertar_id(
            &mut db,
            "INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,'007','Matriz')",
            (propia,),
        )
        .unwrap();
        let otra = insertar_id(
            &mut db,
            "INSERT INTO erp_sucursales(id_empresa,codigo,nombre) VALUES (?,'M','Sucursal')",
            (propia,),
        )
        .unwrap();
        let periodo=insertar_id(&mut db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'Histórico','2000-01-01','2099-12-31')",(propia,)).unwrap();
        let cuenta = |db: &mut Conexion,
                      empresa,
                      codigo: &str,
                      nombre: &str,
                      clase: &str,
                      auxiliar,
                      efectivo| {
            insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,efectivo,activo) VALUES (?,?,?,?,?,?,TRUE)",(empresa,codigo,nombre,clase,auxiliar,efectivo)).unwrap()
        };
        let efectivo = cuenta(
            &mut db,
            propia,
            "110",
            "Banco personalizado",
            "activo",
            true,
            true,
        );
        let patrimonio = cuenta(
            &mut db,
            propia,
            "310",
            "Patrimonio personalizado",
            "patrimonio",
            true,
            false,
        );
        let ventas = cuenta(
            &mut db,
            propia,
            "410",
            "Ventas personalizadas",
            "ingreso",
            true,
            false,
        );
        let recepciones = cuenta(
            &mut db,
            propia,
            "2.01.01.06",
            "Proveedor configurado",
            "pasivo",
            true,
            false,
        );
        let grupo_incompatible = cuenta(
            &mut db,
            incompatible,
            "1",
            "Activo auxiliar existente",
            "activo",
            true,
            false,
        );
        let banco=insertar_id(&mut db,"INSERT INTO cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'BAN','Banco histórico','banco','USD',12345)",(propia,matriz)).unwrap();
        let asiento=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total) VALUES (?,?,1,'2026-12-01','Saldo legado',12345)",(propia,periodo)).unwrap();
        db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,12345,0),(?,?,?,0,12345)",(propia,asiento,efectivo,propia,asiento,patrimonio)).unwrap();
        db.exec_drop("INSERT INTO co_integraciones(id_empresa,activa,fecha_inicio,reglas,tesoreria) VALUES (?,TRUE,'2026-01-01',?,?)",(propia,json!({"proveedores":recepciones,"ventas":ventas}).to_string(),json!({(banco.to_string()):efectivo}).to_string())).unwrap();
        let bodega = |db: &mut Conexion, codigo: &str, activo| {
            insertar_id(db,"INSERT INTO inv_bodegas(id_empresa,id_sucursal,codigo,nombre,activo) VALUES (?,?,?,?,?)",(propia,matriz,codigo,codigo,activo)).unwrap()
        };
        let inactiva = bodega(&mut db, "INACTIVA", false);
        let principal = bodega(&mut db, "B1", true);
        let secundaria = bodega(&mut db, "B2", true);
        if revision >= 59 {
            db.exec_drop(
                "UPDATE inv_bodegas SET es_principal=TRUE WHERE id=?",
                (principal,),
            )
            .unwrap();
        }
        let producto = |db: &mut Conexion, codigo: &str, unidad: &str, marca: &str| {
            insertar_id(db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad,marca) VALUES (?,?,'Producto legado',?,?)",(propia,codigo,unidad,marca)).unwrap()
        };
        let p1 = producto(&mut db, "LEG-1", "  Unidad  ", " ACME  Labs ");
        let p2 = producto(&mut db, "LEG-2", "unidad", "acme labs");
        let cedula = db
            .exec_first::<u64, _>(
                "SELECT id FROM tipos_identificacion WHERE codigo='cedula'",
                (),
            )
            .unwrap()
            .unwrap();
        let persona=insertar_id(&mut db,"INSERT INTO personas(id_tipo_identificacion,identificacion,nombre) VALUES (?,'9999900001','Nombre maestro')",(cedula,)).unwrap();
        let (cliente, compartido, nuevo) = if revision < 75 {
            let datos = json!({"nombres":"Nombre antiguo","apellidos":"Apellido histórico","primer_nombre":"Ana","email":"historico@example.invalid","celular":"0990000000","fecha_nacimiento":"1980-01-01","credito":{"dias":30}});
            let cliente=insertar_id(&mut db,"INSERT INTO erp_clientes(id_empresa,id_persona,tipo_identificacion,identificacion,nombre,perfil,documentos) VALUES (?,?,'cedula','9999900001','Nombre anterior',?,'{\"contrato\":true}')",(propia,persona,datos.to_string())).unwrap();
            let compartido=insertar_id(&mut db,"INSERT INTO erp_clientes(id_empresa,tipo_identificacion,identificacion,nombre,email) VALUES (?,'cedula','9999900001','Otra ficha','otro@example.invalid')",(ajena,)).unwrap();
            let nuevo=insertar_id(&mut db,"INSERT INTO erp_clientes(id_empresa,tipo_identificacion,identificacion,nombre,perfil,created_at,updated_at) VALUES (?,'cedula','9999900002','Nuevo cliente',?,'2026-11-27 12:00:00','2026-11-27 12:00:00')",(propia,json!({"nombres":"Nombre nuevo","apellidos":"Apellido nuevo","segundo_nombre":"Luis","telefono":"123456","comercial":"conservar"}).to_string())).unwrap();
            if revision == 74 {
                let invalido=insertar_id(&mut db,"INSERT INTO erp_clientes(id_empresa,tipo_identificacion,identificacion,nombre) VALUES (?,'desconocido','INVALIDO','Identidad incompleta')",(propia,)).unwrap();
                let opciones = Opciones {
                    aplicar: true,
                    ..Opciones::default()
                };
                assert!(preparar(&mut db, &esquema, &opciones).is_err());
                let revertido = Estado::leer(&mut db, &esquema).unwrap();
                assert_eq!(revertido.faltantes, anterior.faltantes);
                assert_eq!(
                    db.exec_first::<bool, _>(
                        "SELECT email IS NULL FROM personas WHERE id=?",
                        (persona,)
                    )
                    .unwrap(),
                    Some(true)
                );
                assert_eq!(
                    db.exec_first::<String, _>(
                        "SELECT nombre FROM erp_clientes WHERE id=?",
                        (cliente,)
                    )
                    .unwrap()
                    .as_deref(),
                    Some("Nombre anterior")
                );
                db.exec_drop("DELETE FROM erp_clientes WHERE id=?", (invalido,))
                    .unwrap();
            }
            (cliente, Some(compartido), Some(nuevo))
        } else {
            let cliente = insertar_id(
                &mut db,
                "INSERT INTO erp_clientes(id_empresa,id_persona,perfil) VALUES (?,?,?)",
                (propia, persona, json!({"credito":{"dias":30}}).to_string()),
            )
            .unwrap();
            (cliente, None, None)
        };
        let hash = bcrypt::hash_with_result("Clave histórica descartable", 4)
            .unwrap()
            .format_for_version(bcrypt::Version::TwoY);
        let opciones = Opciones {
            aplicar: true,
            historica: ConfiguracionHistorica::de_prueba(
                [
                    ("SRI_PUNTO_EMISION".into(), "005".into()),
                    (
                        "AITROL_SUPERADMIN_EMAIL".into(),
                        "admin-legado@example.invalid".into(),
                    ),
                    ("AITROL_SUPERADMIN_PASSWORD_HASH".into(), hash.clone()),
                    ("AITROL_SUPERADMIN_EMPRESA_ID".into(), ajena.to_string()),
                ]
                .into_iter()
                .collect(),
            ),
            ..Opciones::default()
        };
        if revision != 74 {
            ejecutar_sql(&mut db, NOMBRES_FISICOS).unwrap();
        }
        let (finalizado, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(finalizado.completo());
        assert_eq!(finalizado.fisico, revision != 74);
        assert_eq!(
            db.exec_first::<i64, _>(
                "SELECT saldo FROM cb_cuentas WHERE id=? AND id_empresa=?",
                (banco, propia)
            )
            .unwrap(),
            Some(12345)
        );
        assert_eq!(db.exec_first::<(i64,i64),_>("SELECT CAST(SUM(debe) AS BIGINT),CAST(SUM(haber) AS BIGINT) FROM co_lineas WHERE id_asiento=? AND id_empresa=?",(asiento,propia)).unwrap(),Some((12345,12345)));
        let (reglas,tesoreria,activa,fecha):(String,String,bool,String)=db.exec_first("SELECT CAST(reglas AS TEXT),CAST(tesoreria AS TEXT),activa,CAST(fecha_inicio AS TEXT) FROM co_integraciones WHERE id_empresa=?",(propia,)).unwrap().unwrap();
        let reglas: Value = serde_json::from_str(&reglas).unwrap();
        let tesoreria: Value = serde_json::from_str(&tesoreria).unwrap();
        assert_eq!(reglas["ventas"], ventas);
        assert_eq!(reglas["proveedores"], recepciones);
        assert!(reglas["recepciones_por_facturar"].is_null());
        assert_eq!(tesoreria[banco.to_string()], efectivo);
        assert!(activa);
        assert_eq!(fecha, "2026-01-01");
        assert_eq!(
            db.exec_first::<bool, _>(
                "SELECT configuracion_inicial_pendiente FROM erp_empresas WHERE id=?",
                (propia,)
            )
            .unwrap(),
            Some(false)
        );
        assert_eq!(
            db.exec_first::<bool, _>(
                "SELECT configuracion_inicial_pendiente FROM erp_empresas WHERE id=?",
                (ajena,)
            )
            .unwrap(),
            Some(true)
        );
        let inicial:(bool,String,String)=db.exec_first("SELECT activa,CAST(reglas AS TEXT),CAST(tesoreria AS TEXT) FROM co_integraciones WHERE id_empresa=?",(ajena,)).unwrap().unwrap();
        assert!(inicial.0);
        assert_eq!(
            serde_json::from_str::<Value>(&inicial.1)
                .unwrap()
                .as_object()
                .unwrap()
                .len(),
            22
        );
        assert_eq!(
            serde_json::from_str::<Value>(&inicial.2)
                .unwrap()
                .as_object()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM erp_sucursales WHERE id_empresa=? AND codigo='MATRIZ'",
                (ajena,)
            )
            .unwrap(),
            Some(1)
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM inv_bodegas WHERE id_empresa=? AND es_principal",
                (ajena,)
            )
            .unwrap(),
            Some(1)
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM cb_cuentas WHERE id_empresa=? AND codigo='CAJA-GENERAL'",
                (ajena,)
            )
            .unwrap(),
            Some(1)
        );
        assert_eq!(
            db.exec_first::<(String, bool), _>(
                "SELECT nombre,auxiliar FROM co_cuentas WHERE id=?",
                (grupo_incompatible,)
            )
            .unwrap(),
            Some(("Activo auxiliar existente".into(), true))
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM co_cuentas WHERE id_empresa=? AND codigo LIKE '1.%'",
                (incompatible,)
            )
            .unwrap(),
            Some(0)
        );
        assert_eq!(
            db.exec_first::<bool, _>(
                "SELECT activa FROM co_integraciones WHERE id_empresa=?",
                (incompatible,)
            )
            .unwrap(),
            Some(false)
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM co_plan_cuentas_plantilla", ())
                .unwrap(),
            Some(139)
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM co_cuentas WHERE id_empresa=? AND codigo='3.03'",
                (ajena,)
            )
            .unwrap(),
            Some(1)
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM sri_codigos_retencion", ())
                .unwrap(),
            Some(63)
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT id_persona FROM erp_clientes WHERE id=? AND id_empresa=?",
                (cliente, propia)
            )
            .unwrap(),
            Some(persona)
        );
        if revision < 75 {
            let compartido = compartido.unwrap();
            let nuevo = nuevo.unwrap();
            assert_eq!(
                db.exec_first::<u64, _>(
                    "SELECT id_persona FROM erp_clientes WHERE id=? AND id_empresa=?",
                    (compartido, ajena)
                )
                .unwrap(),
                Some(persona)
            );
            assert_eq!(
                db.exec_first::<(String, String, String, String), _>(
                    "SELECT nombre,apellido,email,primer_nombre FROM personas WHERE id=?",
                    (persona,)
                )
                .unwrap(),
                Some((
                    "Nombre maestro".into(),
                    "Apellido histórico".into(),
                    "historico@example.invalid".into(),
                    "Ana".into()
                ))
            );
            let perfil: String = db
                .exec_first(
                    "SELECT CAST(perfil AS TEXT) FROM erp_clientes WHERE id=?",
                    (cliente,),
                )
                .unwrap()
                .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&perfil).unwrap(),
                json!({"credito":{"dias":30}})
            );
            let documentos: String = db
                .exec_first(
                    "SELECT CAST(documentos AS TEXT) FROM erp_clientes WHERE id=?",
                    (cliente,),
                )
                .unwrap()
                .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&documentos).unwrap(),
                json!({"contrato":true})
            );
            assert_eq!(db.exec_first::<(String,String,String,String),_>("SELECT p.nombre,p.apellido,p.telefono,CAST(p.created_at AS TEXT) FROM erp_clientes c JOIN personas p ON p.id=c.id_persona WHERE c.id=?",(nuevo,)).unwrap(),Some(("Nombre nuevo".into(),"Apellido nuevo".into(),"123456".into(),"2026-11-27 12:00:00".into())));
        }
        if revision == 50 {
            assert_eq!(
                db.exec_first::<(String, String), _>(
                    "SELECT establecimiento_sri,punto_emision_sri FROM erp_sucursales WHERE id=?",
                    (matriz,)
                )
                .unwrap(),
                Some(("007".into(), "005".into()))
            );
            assert_eq!(
                db.exec_first::<bool, _>(
                    "SELECT punto_emision_sri IS NULL FROM erp_sucursales WHERE id=?",
                    (otra,)
                )
                .unwrap(),
                Some(true)
            );
            assert_eq!(
                db.exec_first::<bool, _>(
                    "SELECT es_principal IS NULL FROM inv_bodegas WHERE id=?",
                    (inactiva,)
                )
                .unwrap(),
                Some(true)
            );
            assert_eq!(
                db.exec_first::<bool, _>(
                    "SELECT es_principal FROM inv_bodegas WHERE id=?",
                    (principal,)
                )
                .unwrap(),
                Some(true)
            );
            assert_eq!(
                db.exec_first::<bool, _>(
                    "SELECT es_principal IS NULL FROM inv_bodegas WHERE id=?",
                    (secundaria,)
                )
                .unwrap(),
                Some(true)
            );
            let ids = |db: &mut Conexion, id| {
                db.exec_first::<(u64, u64), _>(
                    "SELECT id_unidad,id_marca FROM inv_productos WHERE id=?",
                    (id,),
                )
                .unwrap()
                .unwrap()
            };
            let (unidad, marca) = ids(&mut db, p1);
            assert_eq!(ids(&mut db, p2), (unidad, marca));
            assert_eq!(
                db.exec_first::<String, _>("SELECT codigo FROM inv_unidades WHERE id=?", (unidad,))
                    .unwrap()
                    .as_deref(),
                Some("UND")
            );
            assert_eq!(
                db.exec_first::<String, _>(
                    "SELECT LOWER(nombre) FROM inv_marcas WHERE id=? AND id_empresa=?",
                    (marca, propia)
                )
                .unwrap()
                .as_deref(),
                Some("acme labs")
            );
            assert_eq!(
                db.exec_first::<u64, _>(
                    "SELECT count(*) FROM inv_unidades WHERE id_empresa=?",
                    (ajena,)
                )
                .unwrap(),
                Some(8)
            );
        }
        let admin:(u64,u64,bool,bool,String)=db.exec_first("SELECT id_empresa,id_persona,is_admin_global,debe_cambiar_clave,password FROM users WHERE email='admin-legado@example.invalid'",()).unwrap().unwrap();
        assert_eq!(admin.0, ajena);
        assert!(admin.1 > 0 && admin.2 && admin.3);
        assert_eq!(admin.4, hash);
        assert!(crate::credenciales::coincide(
            "Clave histórica descartable",
            &admin.4
        ));
        let (repetido, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(repetido.completo());
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM users WHERE email='admin-legado@example.invalid'",
                ()
            )
            .unwrap(),
            Some(1)
        );
    }

    #[test]
    #[ignore = "requiere una base PostgreSQL local descartable con una revisión histórica de referencia"]
    fn actualiza_revisiones_historicas_con_datos_contables_y_clinicos() {
        use crate::modulos::empresas::insertar_id;
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let revision = env::var("AITROL_PRUEBA_REVISION_HISTORICA")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!([83, 85, 92, 115].contains(&revision));
        let configuracion = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(configuracion["DB_HOST"], "127.0.0.1");
        assert_eq!(configuracion["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&configuracion).unwrap()).unwrap();
        assert_eq!(
            db.exec_first::<String, _>("SELECT current_database()", ())
                .unwrap()
                .as_deref(),
            Some("aitrol_pruebas")
        );
        let esquema = Esquema::cargar().unwrap();
        let anterior = Estado::leer(&mut db, &esquema).unwrap();
        let pendientes = esquema.textos("migraciones").len() - revision;
        assert_eq!(
            seleccionar_actualizaciones(&anterior).unwrap().len(),
            pendientes
        );
        assert!(!anterior.fisico);
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM erp_empresas", ())
                .unwrap(),
            Some(0)
        );
        let empresa = |db: &mut Conexion, ruc: &str| {
            insertar_id(db,"INSERT INTO erp_empresas (ruc,razon_social,configuracion_inicial_pendiente) VALUES (?,'Empresa histórica descartable',FALSE)",(ruc,)).unwrap()
        };
        let propia = empresa(&mut db, "9900000000001");
        let ajena = empresa(&mut db, "9900000000002");
        let sucursal = insertar_id(
            &mut db,
            "INSERT INTO erp_sucursales (id_empresa,codigo,nombre) VALUES (?,'M','Matriz')",
            (propia,),
        )
        .unwrap();
        let persona=insertar_id(&mut db,"INSERT INTO personas(nombre,email) VALUES ('Persona histórica','persona@example.invalid')",()).unwrap();
        let usuario = |db: &mut Conexion, empresa, correo: &str| {
            insertar_id(db,"INSERT INTO users(id_empresa,id_persona,name,email,password,is_admin,activo) VALUES (?,?,'Usuario histórico',?,'prueba',TRUE,TRUE)",(empresa,persona,correo)).unwrap()
        };
        let profesional = usuario(&mut db, propia, "historico@example.invalid");
        let profesional_ajeno = usuario(&mut db, ajena, "ajeno@example.invalid");
        let banco=insertar_id(&mut db,"INSERT INTO cb_cuentas (id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'BAN','Banco histórico','banco','USD',12345)",(propia,sucursal)).unwrap();
        let periodo=insertar_id(&mut db,"INSERT INTO co_periodos(id_empresa,nombre,desde,hasta) VALUES (?,'2026','2026-01-01','2026-12-31')",(propia,)).unwrap();
        let cuenta = |db: &mut Conexion, codigo: &str, clase: &str, efectivo| {
            insertar_id(db,"INSERT INTO co_cuentas(id_empresa,codigo,nombre,clase,auxiliar,activo,efectivo) VALUES (?,?,?,?,TRUE,TRUE,?)",(propia,codigo,codigo,clase,efectivo)).unwrap()
        };
        let efectivo = cuenta(&mut db, "110", "activo", true);
        let patrimonio = cuenta(&mut db, "310", "patrimonio", false);
        let asiento=insertar_id(&mut db,"INSERT INTO co_asientos(id_empresa,id_periodo,numero,fecha,concepto,total) VALUES (?,?,1,'2026-12-01','Saldo histórico',12345)",(propia,periodo)).unwrap();
        db.exec_drop("INSERT INTO co_lineas(id_empresa,id_asiento,id_cuenta,debe,haber) VALUES (?,?,?,12345,0),(?,?,?,0,12345)",(propia,asiento,efectivo,propia,asiento,patrimonio)).unwrap();
        let producto=insertar_id(&mut db,"INSERT INTO inv_productos(id_empresa,codigo,nombre,unidad) VALUES (?,'HIST','Producto histórico','UND')",(propia,)).unwrap();
        let empleado=insertar_id(&mut db,"INSERT INTO rh_empleados(id_empresa,id_sucursal,id_persona,codigo,nombre,ingreso) VALUES (?,?,?,'HIST-RH','Empleado histórico','2026-11-28')",(propia,sucursal,persona)).unwrap();
        let grupo = insertar_id(
            &mut db,
            "INSERT INTO menu(nombre,icono,orden) VALUES ('Compras personalizadas','bi-bag',55)",
            (),
        )
        .unwrap();
        db.exec_drop(
            "UPDATE menu SET padre_id=? WHERE ruta='compras.ordenes-compra.index'",
            (grupo,),
        )
        .unwrap();
        let menu_crm=insertar_id(&mut db,"INSERT INTO menu(nombre,ruta,icono,orden,activo) VALUES ('CRM personalizado','clientes.crm','bi-funnel',123,FALSE)",()).unwrap();
        db.exec_drop("INSERT INTO permisos(id_empresa,opcion,accion) VALUES (?,'compras.documentos.index','leer')",(propia,)).unwrap();

        if revision == 85 {
            for (empresa, profesional) in [(propia, profesional), (ajena, profesional_ajeno)] {
                let paciente = insertar_id(
                    &mut db,
                    "INSERT INTO amb_pacientes(id_empresa,id_persona) VALUES (?,?)",
                    (empresa, persona),
                )
                .unwrap();
                for consultorio in ["Quirófano Norte", "QUIRÓFANO NORTE"] {
                    db.exec_drop("INSERT INTO amb_turnos(id_empresa,id_paciente,id_profesional,id_creador,inicio,fin,tipo,estado,consultorio,seguro,especialidad) VALUES (?,?,?,?,'2026-12-01 09:00','2026-12-01 10:00','consulta','pendiente',?,'  Particular  ','Cardiología')",(empresa,paciente,profesional,profesional,consultorio)).unwrap();
                }
            }
        }
        if revision == 92 {
            for (empresa, habitacion, codigo) in [
                (propia, "A", "C1"),
                (propia, "A", "C2"),
                (propia, "B", "C3"),
                (ajena, "A", "C1"),
            ] {
                db.exec_drop("INSERT INTO hosp_camas(id_empresa,unidad,habitacion,codigo,estado) VALUES (?,'hospitalizacion',?,?,'disponible')",(empresa,habitacion,codigo)).unwrap();
            }
        }

        let opciones = Opciones {
            aplicar: true,
            ..Opciones::default()
        };
        if revision == 83 {
            ejecutar_sql(
                &mut db,
                "ALTER TABLE public.cb_cuentas ADD COLUMN prueba_discrepancia text",
            )
            .unwrap();
            assert!(preparar(&mut db, &esquema, &opciones).is_err());
            let revertida = Estado::leer(&mut db, &esquema).unwrap();
            assert_eq!(revertida.faltantes, anterior.faltantes);
            assert_eq!(revertida.tablas_faltantes, anterior.tablas_faltantes);
            assert_eq!(
                db.exec_first::<i64, _>("SELECT saldo FROM cb_cuentas WHERE id=?", (banco,))
                    .unwrap(),
                Some(12345)
            );
            ejecutar_sql(
                &mut db,
                "ALTER TABLE public.cb_cuentas DROP COLUMN prueba_discrepancia",
            )
            .unwrap();
        }
        if revision != 85 {
            ejecutar_sql(&mut db, NOMBRES_FISICOS).unwrap();
        }
        let (finalizado, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(finalizado.completo());
        assert_eq!(finalizado.fisico, revision != 85);
        assert_eq!(
            db.exec_first::<i64, _>(
                "SELECT saldo FROM cb_cuentas WHERE id=? AND id_empresa=?",
                (banco, propia)
            )
            .unwrap(),
            Some(12345)
        );
        assert_eq!(db.exec_first::<(i64,i64),_>("SELECT CAST(SUM(debe) AS BIGINT),CAST(SUM(haber) AS BIGINT) FROM co_lineas WHERE id_asiento=? AND id_empresa=?",(asiento,propia)).unwrap(),Some((12345,12345)));
        assert_eq!(
            db.exec_first::<String, _>(
                "SELECT nombre FROM inv_productos WHERE id=? AND id_empresa=?",
                (producto, propia)
            )
            .unwrap()
            .as_deref(),
            Some("Producto histórico")
        );
        assert_eq!(db.exec_first::<(u64,String),_>("SELECT id_persona,CAST(ingreso AS TEXT) FROM rh_empleados WHERE id=? AND id_empresa=?",(empleado,propia)).unwrap(),Some((persona,"2026-11-28".into())));
        assert_eq!(
            db.exec_first::<(String, bool, u64), _>(
                "SELECT nombre,activo,orden FROM menu WHERE id=?",
                (menu_crm,)
            )
            .unwrap(),
            Some(("CRM personalizado".into(), false, 123))
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM menu WHERE ruta='clientes.crm'", ())
                .unwrap(),
            Some(1)
        );
        for ruta in ["compras.acuerdos.index", "compras.importaciones.index"] {
            assert_eq!(
                db.exec_first::<u64, _>("SELECT padre_id FROM menu WHERE ruta=?", (ruta,))
                    .unwrap(),
                Some(grupo)
            );
        }
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM amb_cie10", ())
                .unwrap(),
            Some(18404)
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM amb_vademecum WHERE fuente='IECED'",
                ()
            )
            .unwrap(),
            Some(30)
        );
        assert_eq!(
            db.exec_first::<u64, _>(
                "SELECT count(*) FROM amb_vademecum WHERE fuente='OMS-2025'",
                ()
            )
            .unwrap(),
            Some(1012)
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM paises", ())
                .unwrap(),
            Some(249)
        );
        for empresa in [propia, ajena] {
            assert_eq!(db.exec_first::<u64,_>("SELECT count(*) FROM permisos WHERE id_empresa=? AND opcion='inventarios.fabricacion.index'",(empresa,)).unwrap(),Some(4));
            if revision < 103 {
                assert_eq!(db.exec_first::<u64,_>("SELECT count(*) FROM permisos WHERE id_empresa=? AND opcion='ambulatorio.triaje' AND accion='escribir'",(empresa,)).unwrap(),Some(1));
            }
            if revision < 105 {
                assert_eq!(db.exec_first::<u64,_>("SELECT count(*) FROM permisos WHERE id_empresa=? AND opcion IN ('disenador-formularios.index','formularios-dinamicos.index')",(empresa,)).unwrap(),Some(6));
            }
            if revision == 85 {
                assert_eq!(
                    db.exec_first::<u64, _>(
                        "SELECT count(*) FROM amb_catalogos_agenda WHERE id_empresa=?",
                        (empresa,)
                    )
                    .unwrap(),
                    Some(3)
                );
                assert_eq!(db.exec_first::<(String,bool),_>("SELECT nombre,es_quirofano FROM amb_catalogos_agenda WHERE id_empresa=? AND campo='consultorio' AND clave_nombre=?",(empresa,crate::modulos::clinica::clave_nombre("Quirófano Norte"))).unwrap(),Some(("Quirófano Norte".into(),true)));
            }
        }
        if revision == 92 {
            assert_eq!(
                db.exec_first::<u64, _>(
                    "SELECT count(*) FROM hosp_habitaciones WHERE id_empresa=?",
                    (propia,)
                )
                .unwrap(),
                Some(2)
            );
            assert_eq!(
                db.exec_first::<u64, _>(
                    "SELECT count(*) FROM hosp_habitaciones WHERE id_empresa=?",
                    (ajena,)
                )
                .unwrap(),
                Some(1)
            );
        }
        let (repetido, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(repetido.completo());
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM amb_vademecum", ())
                .unwrap(),
            Some(1042)
        );
    }

    #[test]
    #[ignore = "requiere una base exclusiva aitrol_pruebas en la revisión 130"]
    fn esquema_actualiza_postgresql_con_datos_sin_php() {
        let perfil = env::var("AITROL_PRUEBA_PERFIL_ESQUEMA")
            .expect("Perfil de una revisión anterior descartable");
        let configuracion = nativo::leer_perfil(&PathBuf::from(perfil)).unwrap();
        assert_eq!(
            configuracion.get("DB_DATABASE").map(String::as_str),
            Some("aitrol_pruebas")
        );
        let mut db = Conexion::abrir(nativo::configurar_base(&configuracion).unwrap()).unwrap();
        assert_eq!(
            db.exec_first::<String, _>("SELECT current_database()", ())
                .unwrap()
                .as_deref(),
            Some("aitrol_pruebas")
        );
        let esquema = Esquema::cargar().unwrap();
        let anterior = Estado::leer(&mut db, &esquema).unwrap();
        assert_eq!(seleccionar_actualizaciones(&anterior).unwrap().len(), esquema.lista("migraciones").len() - 130);
        assert!(
            !anterior.fisico,
            "La prueba prepara ambos formatos desde tablas lógicas"
        );
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM erp_empresas", ())
                .unwrap(),
            Some(0)
        );
        let empresa = crate::modulos::empresas::insertar_id(&mut db, "INSERT INTO erp_empresas (ruc,razon_social,configuracion_inicial_pendiente) VALUES ('9900000000001','Empresa de migración',FALSE)", ()).unwrap();
        let sucursal = crate::modulos::empresas::insertar_id(
            &mut db,
            "INSERT INTO erp_sucursales (id_empresa,codigo,nombre) VALUES (?,'M','Matriz')",
            (empresa,),
        )
        .unwrap();
        let banco = crate::modulos::empresas::insertar_id(&mut db, "INSERT INTO cb_cuentas (id_empresa,id_sucursal,codigo,nombre,tipo,moneda,saldo) VALUES (?,?,'BAN','Banco existente','banco','USD',12345)", (empresa,sucursal)).unwrap();
        let opciones = Opciones {
            aplicar: true,
            ..Opciones::default()
        };

        // Una estructura ajena demuestra que el lote completo se revierte ante una discrepancia.
        ejecutar_sql(
            &mut db,
            "ALTER TABLE public.cb_cuentas ADD COLUMN prueba_discrepancia text",
        )
        .unwrap();
        assert!(preparar(&mut db, &esquema, &opciones).is_err());
        let revertida = Estado::leer(&mut db, &esquema).unwrap();
        assert_eq!(revertida.faltantes, anterior.faltantes);
        assert_eq!(revertida.tablas_faltantes, anterior.tablas_faltantes);
        assert_eq!(
            db.exec_first::<i64, _>("SELECT saldo FROM cb_cuentas WHERE id=?", (banco,))
                .unwrap(),
            Some(12345)
        );
        ejecutar_sql(
            &mut db,
            "ALTER TABLE public.cb_cuentas DROP COLUMN prueba_discrepancia",
        )
        .unwrap();

        // Verifica también la actualización desde la representación física usada por las instalaciones.
        ejecutar_sql(&mut db, NOMBRES_FISICOS).unwrap();
        let (finalizado, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(finalizado.completo() && finalizado.fisico);
        assert_eq!(
            db.exec_first::<i64, _>(
                "SELECT saldo FROM cb_cuentas WHERE id=? AND id_empresa=?",
                (banco, empresa)
            )
            .unwrap(),
            Some(12345)
        );
        assert_eq!(db.exec_first::<u64, _>("SELECT count(*) FROM permisos WHERE id_empresa=? AND opcion='inventarios.fabricacion.index'", (empresa,)).unwrap(), Some(4));
        assert_eq!(
            db.exec_first::<bool, _>(
                "SELECT id_cuenta_bancaria IS NULL FROM cb_cuentas WHERE id=?",
                (banco,)
            )
            .unwrap(),
            Some(true)
        );
        let (repetida, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(repetida.completo() && repetida.fisico);
        assert_eq!(db.exec_first::<u64, _>("SELECT count(*) FROM permisos WHERE id_empresa=? AND opcion='inventarios.fabricacion.index'", (empresa,)).unwrap(), Some(4));
    }

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas de referencia en la revisión 143"]
    fn actualiza_planificacion_financiera_con_nombres_fisicos() {
        let perfil=PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let configuracion=nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(configuracion["DB_HOST"],"127.0.0.1");
        assert_eq!(configuracion["DB_DATABASE"],"aitrol_pruebas");
        let mut db=Conexion::abrir(nativo::configurar_base(&configuracion).unwrap()).unwrap();
        assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
        let esquema=Esquema::cargar().unwrap();
        let anterior=Estado::leer(&mut db,&esquema).unwrap();
        assert_eq!(anterior.faltantes,esquema.textos("migraciones")[143..]);
        let totales=|db:&mut Conexion|db.exec_first::<(u64,String,String),_>("SELECT COUNT(*),CAST(COALESCE(SUM(debe),0) AS TEXT),CAST(COALESCE(SUM(haber),0) AS TEXT) FROM co_lineas",()).unwrap().unwrap();
        let diario=totales(&mut db);
        if !anterior.fisico { ejecutar_sql(&mut db,NOMBRES_FISICOS).unwrap(); }
        let opciones=Opciones{aplicar:true,..Opciones::default()};
        let (finalizado,_)=preparar(&mut db,&esquema,&opciones).unwrap();
        assert!(finalizado.completo() && finalizado.fisico);
        assert_eq!(totales(&mut db),diario);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM co_presupuestos_financieros",()).unwrap(),Some(0));
        let (repetida,_)=preparar(&mut db,&esquema,&opciones).unwrap();
        assert!(repetida.completo() && repetida.fisico);
        assert_eq!(totales(&mut db),diario);
    }

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas de referencia en la revisión 144"]
    fn actualiza_registro_y_catastro_con_nombres_fisicos() {
        let perfil=PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let configuracion=nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(configuracion["DB_HOST"],"127.0.0.1");
        assert_eq!(configuracion["DB_DATABASE"],"aitrol_pruebas");
        let mut db=Conexion::abrir(nativo::configurar_base(&configuracion).unwrap()).unwrap();
        assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
        let esquema=Esquema::cargar().unwrap();
        let anterior=Estado::leer(&mut db,&esquema).unwrap();
        assert_eq!(anterior.faltantes,esquema.textos("migraciones")[144..]);
        let personas=db.exec_first::<u64,_>("SELECT COUNT(*) FROM personas",()).unwrap();
        let empresas=db.exec_first::<u64,_>("SELECT COUNT(*) FROM erp_empresas",()).unwrap();
        if !anterior.fisico { ejecutar_sql(&mut db,NOMBRES_FISICOS).unwrap(); }
        let opciones=Opciones{aplicar:true,..Opciones::default()};
        let (finalizado,_)=preparar(&mut db,&esquema,&opciones).unwrap();
        assert!(finalizado.completo() && finalizado.fisico);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM personas",()).unwrap(),personas);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM erp_empresas",()).unwrap(),empresas);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM saas_empresas",()).unwrap(),Some(0));
        let (repetida,_)=preparar(&mut db,&esquema,&opciones).unwrap();
        assert!(repetida.completo() && repetida.fisico);
    }

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas de referencia en la revisión 145"]
    fn actualiza_alta_guiada_con_nombres_fisicos() {
        let perfil=PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let configuracion=nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(configuracion["DB_HOST"],"127.0.0.1");
        assert_eq!(configuracion["DB_DATABASE"],"aitrol_pruebas");
        let mut db=Conexion::abrir(nativo::configurar_base(&configuracion).unwrap()).unwrap();
        assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(),Some("aitrol_pruebas"));
        let esquema=Esquema::cargar().unwrap();
        let anterior=Estado::leer(&mut db,&esquema).unwrap();
        assert_eq!(anterior.faltantes,esquema.textos("migraciones")[145..]);
        let totales=|db:&mut Conexion|db.exec_first::<(u64,u64,u64),_>("SELECT (SELECT COUNT(*) FROM saas_cuentas),(SELECT COUNT(*) FROM saas_empresas),(SELECT COUNT(*) FROM saas_pagos)",()).unwrap();
        let previos=totales(&mut db);
        if !anterior.fisico { ejecutar_sql(&mut db,NOMBRES_FISICOS).unwrap(); }
        let opciones=Opciones{aplicar:true,..Opciones::default()};
        let (finalizado,_)=preparar(&mut db,&esquema,&opciones).unwrap();
        assert!(finalizado.completo() && finalizado.fisico);
        assert_eq!(totales(&mut db),previos);
        assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM saas_cuentas WHERE registro_pendiente",()).unwrap(),Some(0));
        let (repetida,_)=preparar(&mut db,&esquema,&opciones).unwrap();
        assert!(repetida.completo() && repetida.fisico);
        assert_eq!(totales(&mut db),previos);
    }

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas con nombres físicos en la revisión 146"]
    fn actualiza_vigencias_de_iva_con_nombres_fisicos() {
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let config = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(config["DB_HOST"], "127.0.0.1");
        assert_eq!(config["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&config).unwrap()).unwrap();
        let esquema = Esquema::cargar().unwrap();
        let anterior = Estado::leer(&mut db, &esquema).unwrap();
        assert!(anterior.fisico);
        assert_eq!(anterior.faltantes, esquema.textos("migraciones")[146..]);
        let productos = db.exec_first::<u64, _>("SELECT COUNT(*) FROM inv_productos", ()).unwrap();
        let opciones = Opciones { aplicar: true, ..Opciones::default() };
        let (actualizado, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(actualizado.completo() && actualizado.fisico);
        assert_eq!(db.exec_first::<u64, _>("SELECT COUNT(*) FROM inv_productos WHERE NOT iva_turistico", ()).unwrap(), productos);
        let (repetida, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(repetida.completo() && repetida.fisico);
    }

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas descartable en la revisión 147"]
    fn actualiza_planes_comerciales_con_datos_anteriores() {
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let config = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(config["DB_HOST"], "127.0.0.1");
        assert_eq!(config["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&config).unwrap()).unwrap();
        let esquema = Esquema::cargar().unwrap();
        let anterior = Estado::leer(&mut db, &esquema).unwrap();
        assert_eq!(anterior.faltantes, esquema.textos("migraciones")[147..]);
        let totales = |db: &mut Conexion| {
            db.exec_first::<(u64, u64), _>(
                "SELECT (SELECT COUNT(*) FROM saas_planes),(SELECT COUNT(*) FROM saas_pagos)",
                (),
            ).unwrap().unwrap()
        };
        let previos = totales(&mut db);
        assert!(previos.0 > 0 && previos.1 > 0);
        if !anterior.fisico {
            ejecutar_sql(&mut db, NOMBRES_FISICOS).unwrap();
        }
        let opciones = Opciones { aplicar: true, ..Opciones::default() };
        for _ in 0..2 {
            let (estado, _) = preparar(&mut db, &esquema, &opciones).unwrap();
            assert!(estado.completo() && estado.fisico);
            assert_eq!(totales(&mut db), previos);
        }
        let heredados: (u64, u64) = db.exec_first(
            "SELECT (SELECT COUNT(*) FROM saas_planes WHERE condiciones_plan IS NULL), (SELECT COUNT(*) FROM saas_pagos WHERE condiciones_plan IS NULL)",
            (),
        ).unwrap().unwrap();
        assert_eq!(heredados, previos);
    }

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas descartable en la revisión 148"]
    fn actualiza_transferencias_y_conserva_ordenes_previas() {
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let config = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(config["DB_HOST"], "127.0.0.1");
        assert_eq!(config["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&config).unwrap()).unwrap();
        let esquema = Esquema::cargar().unwrap();
        let anterior = Estado::leer(&mut db, &esquema).unwrap();
        assert_eq!(anterior.faltantes, esquema.textos("migraciones")[148..]);
        let ordenes = |db: &mut Conexion| db.exec::<(String, String, u64), _>(
            "SELECT referencia,estado,monto FROM saas_pagos ORDER BY id", ()
        ).unwrap();
        let previas = ordenes(&mut db);
        assert!(!previas.is_empty());
        let opciones = Opciones { aplicar: true, ..Opciones::default() };
        let (estado, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(estado.completo());
        assert_eq!(estado.fisico, anterior.fisico);
        assert_eq!(ordenes(&mut db), previas);
        assert_eq!(db.exec_first::<u64, _>("SELECT COUNT(*) FROM saas_prueba_documentos", ()).unwrap(), Some(0));
    }

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas descartable en la revisión 151"]
    fn actualiza_el_registro_mensual_de_emisiones() {
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let config = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(config["DB_HOST"], "127.0.0.1");
        assert_eq!(config["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&config).unwrap()).unwrap();
        let esquema = Esquema::cargar().unwrap();
        let anterior = Estado::leer(&mut db, &esquema).unwrap();
        assert_eq!(anterior.faltantes, ["2026_12_29_130000_registrar_emisiones_mensuales_saas"]);
        let opciones = Opciones { aplicar: true, ..Opciones::default() };

        let (estado, _) = preparar(&mut db, &esquema, &opciones).unwrap();

        assert!(estado.completo());
        assert_eq!(estado.fisico, anterior.fisico);
        assert!(db.exec_first::<u64, _>("SELECT COUNT(*) FROM saas_emisiones", ()).unwrap().is_some());
    }

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas descartable en la revisión 150"]
    fn actualiza_campanas_sin_asignar_actividades_anteriores() {
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let config = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(config["DB_HOST"], "127.0.0.1");
        assert_eq!(config["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&config).unwrap()).unwrap();
        let esquema = Esquema::cargar().unwrap();
        let anterior = Estado::leer(&mut db, &esquema).unwrap();
        assert_eq!(anterior.faltantes, esquema.textos("migraciones")[150..]);
        let (usuario, _, _, sucursal) = crate::modulos::rrhh::pruebas::datos(&mut db);
        db.exec_drop(
            "INSERT INTO crm_oportunidades (id_empresa,id_sucursal,id_responsable,titulo,creado_por)
             SELECT id_empresa,?,id,'Migración de seguimiento',id FROM users WHERE id=?",
            (sucursal, usuario),
        ).unwrap();
        db.exec_drop(
            "INSERT INTO crm_actividades (id_empresa,id_sucursal,id_oportunidad,tipo,fecha,descripcion,creado_por)
             SELECT id_empresa,id_sucursal,id,'llamada',CURRENT_DATE,'Seguimiento individual',creado_por
             FROM crm_oportunidades WHERE creado_por=?",
            (usuario,),
        ).unwrap();
        let ids = |db: &mut Conexion| db.exec::<u64, _>(
            "SELECT id FROM crm_actividades ORDER BY id", (),
        ).unwrap();
        let originales = ids(&mut db);
        assert!(!originales.is_empty());
        let opciones = Opciones { aplicar: true, ..Opciones::default() };
        for _ in 0..2 {
            let (estado, _) = preparar(&mut db, &esquema, &opciones).unwrap();
            assert!(estado.completo());
            assert_eq!(estado.fisico, anterior.fisico);
            assert_eq!(ids(&mut db), originales);
            assert_eq!(db.exec_first::<u64, _>(
                "SELECT COUNT(*) FROM crm_actividades WHERE clave_campana IS NOT NULL", (),
            ).unwrap(), Some(0));
        }
    }

    #[test]
    #[ignore = "requiere PostgreSQL aitrol_pruebas descartable en la revisión 149"]
    fn actualiza_banco_receptor_y_conserva_transferencias() {
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let config = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(config["DB_HOST"], "127.0.0.1");
        assert_eq!(config["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&config).unwrap()).unwrap();
        let esquema = Esquema::cargar().unwrap();
        let anterior = Estado::leer(&mut db, &esquema).unwrap();
        assert_eq!(anterior.faltantes, esquema.textos("migraciones")[149..]);
        let transferencias = |db: &mut Conexion| db.exec::<(u64, String, String), _>(
            "SELECT id,estado,referencia_transferencia FROM saas_pagos WHERE modo='transfer' ORDER BY id",
            (),
        ).unwrap();
        let anteriores = transferencias(&mut db);
        assert!(!anteriores.is_empty());
        let opciones = Opciones { aplicar: true, ..Opciones::default() };
        let (estado, _) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(estado.completo());
        assert_eq!(estado.fisico, anterior.fisico);
        assert_eq!(transferencias(&mut db), anteriores);
        let sin_banco = db.exec_first::<u64, _>(
            "SELECT COUNT(*) FROM saas_pagos WHERE modo='transfer' AND id_banco_receptor IS NULL",
            (),
        ).unwrap();
        assert_eq!(sin_banco, Some(anteriores.len() as u64));
    }

    #[test]
    #[ignore = "requiere PostgreSQL 18 y una base aitrol_pruebas descartable con revisión 145"]
    fn postgres_18_valida_not_null_sin_contarlo_dos_veces() {
        let perfil = PathBuf::from(env::var_os("AITROL_PRUEBA_PERFIL_ESQUEMA").unwrap());
        let configuracion = nativo::leer_perfil(&perfil).unwrap();
        assert_eq!(configuracion["DB_HOST"], "127.0.0.1");
        assert_eq!(configuracion["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(nativo::configurar_base(&configuracion).unwrap()).unwrap();
        assert_eq!(db.exec_first::<String,_>("SELECT current_database()",()).unwrap().as_deref(), Some("aitrol_pruebas"));
        assert!(db.exec_first::<u64,_>("SELECT current_setting('server_version_num')::bigint",()).unwrap().unwrap() >= 180000);
        let esquema = Esquema::cargar().unwrap();
        let resultado = db.escritura(|db| -> Result<(), ErrorOperacion> {
            ejecutar_sql(db, RESTAURAR_NOMBRES)?;
            assert!(estructura_coincide(db, &esquema)?);
            let restricciones_not_null: u64 = db.exec_first(
                "SELECT COUNT(*) FROM pg_constraint WHERE conrelid='public.saas_planes'::regclass AND contype='n'", ())?.unwrap();
            assert!(restricciones_not_null > 0);
            db.exec_drop("ALTER TABLE public.saas_planes ALTER COLUMN meses DROP NOT NULL", ())?;
            assert!(!estructura_coincide(db, &esquema)?);
            db.exec_drop("ALTER TABLE public.saas_planes ADD CONSTRAINT prueba_meses_not_null NOT NULL meses NOT VALID", ())?;
            assert!(restricciones_referencia(db)?.iter().any(|(_, nombre, _)| nombre == "prueba_meses_not_null"));
            assert!(!estructura_coincide(db, &esquema)?);
            db.exec_drop("ALTER TABLE public.saas_planes VALIDATE CONSTRAINT prueba_meses_not_null", ())?;
            assert!(estructura_coincide(db, &esquema)?);
            Err(error("Revertir la modificación descartable de la prueba.").into())
        });
        assert_eq!(resultado.unwrap_err().0.to_string(), "Revertir la modificación descartable de la prueba.");
        assert!(Estado::leer(&mut db, &esquema).unwrap().completo());
    }

    #[test]
    #[ignore = "requiere una base PostgreSQL aitrol_pruebas vacía y exclusiva para el esquema"]
    fn esquema_instala_y_restablece_postgresql_sin_php() {
        let perfil = env::var("AITROL_PRUEBA_PERFIL_ESQUEMA")
            .expect("Perfil PostgreSQL descartable y vacío");
        let configuracion = nativo::leer_perfil(&PathBuf::from(perfil)).unwrap();
        assert_eq!(
            configuracion.get("DB_DATABASE").map(String::as_str),
            Some("aitrol_pruebas")
        );
        let mut db = Conexion::abrir(nativo::configurar_base(&configuracion).unwrap()).unwrap();
        assert_eq!(
            db.exec_first::<String, _>("SELECT current_database()", ())
                .unwrap()
                .as_deref(),
            Some("aitrol_pruebas")
        );
        let esquema = Esquema::cargar().unwrap();
        assert!(
            Estado::leer(&mut db, &esquema).unwrap().objetos.is_empty(),
            "La prueba requiere una base exclusiva vacía"
        );
        let opciones = Opciones {
            aplicar: true,
            nombres_fisicos: true,
            superadmin: Some("admin-esquema@example.invalid".into()),
            ..Opciones::default()
        };
        let (estado, clave) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(estado.completo() && estado.fisico);
        let clave = clave.expect("Contraseña inicial generada");
        let (hash, admin, global, cambiar): (String, bool, bool, bool) = db.exec_first("SELECT password,is_admin,is_admin_global,debe_cambiar_clave FROM public.users WHERE email=?", ("admin-esquema@example.invalid",)).unwrap().unwrap();
        assert!(bcrypt::verify(clave, &hash).unwrap() && admin && global && cambiar);
        for catalogo in esquema.lista("catalogos") {
            let tabla = catalogo["tabla"].as_str().unwrap();
            let total = catalogo["filas"].as_array().unwrap().len() as u64;
            assert_eq!(
                db.exec_first::<u64, _>(format!("SELECT count(*) FROM {}", public(tabla)), ())
                    .unwrap(),
                Some(total),
                "{tabla}"
            );
        }
        let (repetido, nueva) = preparar(&mut db, &esquema, &opciones).unwrap();
        assert!(repetido.completo() && repetido.fisico && nueva.is_none());
        let restaurar = Opciones {
            restaurar: true,
            ..Opciones::default()
        };
        let (restaurado, _) = preparar(&mut db, &esquema, &restaurar).unwrap();
        assert!(restaurado.completo() && !restaurado.fisico);
        assert!(
            estructura_coincide(&mut db, &esquema).unwrap(),
            "El esquema restaurado conserva las definiciones originales"
        );
        let fresh = Opciones {
            aplicar: true,
            fresh: true,
            confirmar: Some("aitrol_pruebas".into()),
            ..Opciones::default()
        };
        fresh.validar_base("aitrol_pruebas").unwrap();
        let (limpio, _) = preparar(&mut db, &esquema, &fresh).unwrap();
        assert!(limpio.completo() && !limpio.fisico);
        assert_eq!(
            db.exec_first::<u64, _>("SELECT count(*) FROM public.users", ())
                .unwrap(),
            Some(0)
        );
    }
}
