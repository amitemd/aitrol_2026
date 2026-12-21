//! Transformaciones de datos de las migraciones históricas de PostgreSQL.
use std::{collections::HashMap, env, io, path::Path};

use mysql::{Params, Value as Sql};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::{
    credenciales,
    modulos::empresas::insertar_id,
    persistencia::{Conexion, Consulta},
};

use super::{entrada, falla_base};

const MARCA: &str = "CURRENT_TIMESTAMP AT TIME ZONE 'UTC'";

#[derive(Default)]
pub(super) struct ConfiguracionHistorica {
    valores: HashMap<String, String>,
}

impl ConfiguracionHistorica {
    #[cfg(test)]
    pub(super) fn de_prueba(valores: HashMap<String, String>) -> Self {
        Self { valores }
    }

    pub(super) fn leer(
        proyecto: &Path,
        perfil: &HashMap<String, String>,
        permitir_admin: bool,
    ) -> Self {
        let local = dotenvy::from_path_iter(proyecto.join(".env"))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .collect::<HashMap<_, _>>();
        let mut valores = HashMap::new();
        let claves = ["SRI_PUNTO_EMISION", "AITROL_EMPRESA_INICIAL"];
        let admin = [
            "AITROL_SUPERADMIN_EMAIL",
            "AITROL_SUPERADMIN_PASSWORD_HASH",
            "AITROL_SUPERADMIN_EMPRESA_ID",
            "BCRYPT_ROUNDS",
        ];
        for clave in claves
            .into_iter()
            .chain(admin.into_iter().filter(|_| permitir_admin))
        {
            if let Some(valor) = env::var(clave)
                .ok()
                .or_else(|| perfil.get(clave).cloned())
                .or_else(|| local.get(clave).cloned())
            {
                valores.insert(clave.to_owned(), valor);
            }
        }
        Self { valores }
    }

    fn valor(&self, clave: &str) -> Option<&str> {
        self.valores.get(clave).map(String::as_str)
    }

    fn empresa_inicial(&self, db: &mut Conexion) -> io::Result<Option<u64>> {
        let Some(valor) = self
            .valor("AITROL_EMPRESA_INICIAL")
            .filter(|s| !s.trim().is_empty())
        else {
            return Ok(None);
        };
        let id = valor.trim().parse::<u64>().map_err(|_| {
            entrada("AITROL_EMPRESA_INICIAL debe identificar una empresa existente.")
        })?;
        db.exec_first::<u64, _>(
            "SELECT id FROM erp_empresas WHERE id=? AND deleted_at IS NULL",
            (id,),
        )
        .map_err(|_| falla_base())?
        .map(Some)
        .ok_or_else(|| entrada("AITROL_EMPRESA_INICIAL debe identificar una empresa existente."))
    }
}

const TABLAS_TENENCIA: [&str; 9] = [
    "users",
    "personal_access_tokens",
    "erp_clientes",
    "erp_proveedores",
    "roles",
    "permisos",
    "rol_usuario",
    "permiso_rol",
    "permiso_usuario",
];

pub(super) fn verificar_tenencia(
    db: &mut Conexion,
    configuracion: &ConfiguracionHistorica,
) -> io::Result<()> {
    if configuracion.empresa_inicial(db)?.is_some() {
        return Ok(());
    }
    for tabla in [
        "erp_clientes",
        "erp_proveedores",
        "roles",
        "rol_usuario",
        "permiso_rol",
        "permiso_usuario",
    ] {
        if db
            .exec_first::<bool, _>(&format!("SELECT EXISTS (SELECT 1 FROM public.{tabla})"), ())
            .map_err(|_| falla_base())?
            .unwrap_or(false)
        {
            return Err(entrada(
                "Hay datos históricos sin empresa. Define AITROL_EMPRESA_INICIAL antes de actualizar.",
            ));
        }
    }
    Ok(())
}

pub(super) fn asignar_tenencia(
    db: &mut Conexion,
    configuracion: &ConfiguracionHistorica,
) -> io::Result<()> {
    if let Some(empresa) = configuracion.empresa_inicial(db)? {
        for tabla in TABLAS_TENENCIA {
            db.exec_drop(
                &format!("UPDATE public.{tabla} SET id_empresa=? WHERE id_empresa IS NULL"),
                (empresa,),
            )
            .map_err(|_| falla_base())?;
        }
    }
    db.exec_drop("DELETE FROM public.permisos WHERE id_empresa IS NULL", ())
        .map_err(|_| falla_base())
}

pub(super) fn identidad_inicial(db: &mut Conexion) -> io::Result<()> {
    type Usuario = (u64, String, String, Option<String>, Option<String>);
    let mut ultimo = 0u64;
    loop {
        let usuarios: Vec<Usuario> = db.exec(
            "SELECT id,name,email,CAST(created_at AS TEXT),CAST(updated_at AS TEXT) FROM users WHERE id>? AND id_persona IS NULL ORDER BY id LIMIT 200",
            (ultimo,),
        ).map_err(|_| falla_base())?;
        if usuarios.is_empty() {
            break;
        }
        for (id, nombre, correo, creado, actualizado) in usuarios {
            ultimo = id;
            let persona = insertar_id(
                db,
                "INSERT INTO personas(nombre,email,created_at,updated_at) VALUES (?,?,?,?)",
                (nombre, correo, creado, actualizado),
            )
            .map_err(|_| falla_base())?;
            db.exec_drop("UPDATE users SET id_persona=? WHERE id=?", (persona, id))
                .map_err(|_| falla_base())?;
        }
    }
    type Cliente = (
        u64,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    ultimo = 0;
    loop {
        let clientes: Vec<Cliente> = db.exec(
            "SELECT id,tipo_identificacion,identificacion,nombre,email,telefono,direccion,CAST(created_at AS TEXT),CAST(updated_at AS TEXT) FROM erp_clientes WHERE id>? AND id_persona IS NULL ORDER BY id LIMIT 200",
            (ultimo,),
        ).map_err(|_| falla_base())?;
        if clientes.is_empty() {
            return Ok(());
        }
        for (id, tipo, identificacion, nombre, correo, telefono, direccion, creado, actualizado) in
            clientes
        {
            ultimo = id;
            let tipo = db
                .exec_first::<u64, _>(
                    "SELECT id FROM tipos_identificacion WHERE codigo=?",
                    (tipo,),
                )
                .map_err(|_| falla_base())?
                .ok_or_else(|| {
                    entrada("Un cliente histórico tiene un tipo de identificación desconocido.")
                })?;
            let persona = insertar_id(db,
                "INSERT INTO personas(id_tipo_identificacion,identificacion,nombre,email,telefono,direccion,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?)",
                (tipo, identificacion, nombre, correo, telefono, direccion, creado, actualizado),
            ).map_err(|_| falla_base())?;
            db.exec_drop(
                "UPDATE erp_clientes SET id_persona=? WHERE id=?",
                (persona, id),
            )
            .map_err(|_| falla_base())?;
        }
    }
}

pub(super) fn organizar_clientes(db: &mut Conexion) -> io::Result<()> {
    let lista: Option<(u64, Option<u64>, i64, bool, bool)> = db.exec_first(
        "SELECT id,padre_id,orden,activo,solo_administrador FROM menu WHERE ruta='clientes.index' ORDER BY id LIMIT 1",
        (),
    ).map_err(|_| falla_base())?;
    let (id_lista, ubicacion, orden, activo, admin) = lista
        .map(|(id, padre, orden, activo, admin)| (Some(id), padre, orden, activo, admin))
        .unwrap_or((None, None, 20, true, false));
    let grupo_actual = if let Some(padre) = ubicacion {
        db.exec_first::<u64, _>(
            "SELECT id FROM menu WHERE id=? AND nombre='Clientes' AND ruta IS NULL",
            (padre,),
        )
        .map_err(|_| falla_base())?
    } else {
        None
    };
    let grupo = match grupo_actual {
        Some(id) => id,
        None => match db.exec_first::<u64, _>(
            "SELECT id FROM menu WHERE padre_id IS NOT DISTINCT FROM CAST(? AS BIGINT) AND ruta IS NULL AND nombre='Clientes' ORDER BY id LIMIT 1",
            (ubicacion,),
        ).map_err(|_| falla_base())? {
            Some(id) => id,
            None => insertar_id(db,
                &format!("INSERT INTO menu(padre_id,nombre,icono,orden,activo,solo_administrador,created_at,updated_at) VALUES (?,'Clientes','bi-people',?,?,?,{MARCA},{MARCA})"),
                (ubicacion,orden,activo,admin),
            ).map_err(|_| falla_base())?,
        }
    };
    if let Some(id) = id_lista {
        db.exec_drop(&format!("UPDATE menu SET nombre='Lista de clientes',padre_id=?,orden=10,updated_at={MARCA} WHERE id=?"), (grupo,id))
            .map_err(|_| falla_base())?;
    } else {
        db.exec_drop(&format!("INSERT INTO menu(padre_id,nombre,ruta,icono,orden,created_at,updated_at) VALUES (?,'Lista de clientes','clientes.index','bi-list-ul',10,{MARCA},{MARCA})"), (grupo,))
            .map_err(|_| falla_base())?;
    }
    Ok(())
}

pub(super) fn serie_sri(
    db: &mut Conexion,
    configuracion: &ConfiguracionHistorica,
) -> io::Result<()> {
    let punto = configuracion.valor("SRI_PUNTO_EMISION").unwrap_or("001");
    if punto.len() != 3 || punto == "000" || !punto.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(());
    }
    db.exec_drop("UPDATE public.erp_sucursales SET establecimiento_sri=codigo,punto_emision_sri=? WHERE codigo ~ '^[0-9]{3}$' AND codigo<>'000'",(punto,)).map_err(|_|falla_base())
}

pub(super) fn superadministrador_historico(
    db: &mut Conexion,
    configuracion: &ConfiguracionHistorica,
) -> io::Result<()> {
    let Some(hash) = configuracion
        .valor("AITROL_SUPERADMIN_PASSWORD_HASH")
        .filter(|s| !s.trim().is_empty())
    else {
        return Ok(());
    };
    let correo = configuracion
        .valor("AITROL_SUPERADMIN_EMAIL")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let maximo = configuracion
        .valor("BCRYPT_ROUNDS")
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(12);
    if !credenciales::correo_valido(&correo)
        || !hash.starts_with("$2y$")
        || !hash
            .parse::<bcrypt::HashParts>()
            .is_ok_and(|p| (4..=maximo.min(31)).contains(&p.get_cost()))
    {
        return Err(entrada(
            "La configuración del superadministrador histórico requiere un correo y un hash bcrypt válidos.",
        ));
    }
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM public.users WHERE LOWER(email)=? FOR UPDATE",
            (&correo,),
        )
        .map_err(|_| falla_base())?
        .is_some()
    {
        return Ok(());
    }
    let empresa = configuracion
        .valor("AITROL_SUPERADMIN_EMPRESA_ID")
        .filter(|s| !s.trim().is_empty())
        .map(|texto| -> io::Result<u64> {
            let id = texto.parse::<u64>().map_err(|_| {
                entrada(
                    "La empresa configurada del superadministrador debe existir y estar activa.",
                )
            })?;
            db.exec_first::<u64, _>(
                "SELECT id FROM public.erp_empresas WHERE id=? AND activo AND deleted_at IS NULL",
                (id,),
            )
            .map_err(|_| falla_base())?
            .ok_or_else(|| {
                entrada(
                    "La empresa configurada del superadministrador debe existir y estar activa.",
                )
            })
        })
        .transpose()?;
    let persona=insertar_id(db,&format!("INSERT INTO public.personas(nombre,email,created_at,updated_at) VALUES ('Superadministrador Aitrol',?,{MARCA},{MARCA})"),(&correo,)).map_err(|_|falla_base())?;
    db.exec_drop(&format!("INSERT INTO public.users(id_persona,id_empresa,name,email,password,activo,is_admin,is_admin_global,debe_cambiar_clave,created_at,updated_at) VALUES (?,?,'Superadministrador Aitrol',?,?,TRUE,TRUE,TRUE,TRUE,{MARCA},{MARCA})"),(persona,empresa,&correo,hash)).map_err(|_|falla_base())
}

pub(super) fn plan_empresa_uno(db: &mut Conexion) -> io::Result<()> {
    if let Some(empresa) = db
        .exec_first::<u64, _>(
            "SELECT id FROM public.erp_empresas WHERE id=1 AND deleted_at IS NULL FOR UPDATE",
            (),
        )
        .map_err(|_| falla_base())?
    {
        copiar_plan(db, empresa, false)?;
    }
    Ok(())
}

/// Copia grupos antes de sus subcuentas, respetando cada cuenta existente.
fn copiar_plan(db: &mut Conexion, empresa: u64, omitir_incompatibles: bool) -> io::Result<()> {
    type Plantilla = (String, String, String, Option<String>, bool, bool);
    let plantilla:Vec<Plantilla>=db.exec("SELECT codigo,nombre,clase,codigo_padre,auxiliar,efectivo FROM public.co_plan_cuentas_plantilla ORDER BY codigo",()).map_err(|_|falla_base())?;
    if plantilla.is_empty() {
        return Err(entrada(
            "La plantilla histórica del plan de cuentas está vacía.",
        ));
    }
    let existentes: HashMap<String, (u64, String, bool)> = db
        .exec::<(String, u64, String, bool), _>(
            "SELECT codigo,id,clase,auxiliar FROM public.co_cuentas WHERE id_empresa=?",
            (empresa,),
        )
        .map_err(|_| falla_base())?
        .into_iter()
        .map(|(c, id, clase, auxiliar)| (c, (id, clase, auxiliar)))
        .collect();
    let mut cuentas = HashMap::<String, u64>::new();
    for (codigo, nombre, clase, padre, auxiliar, efectivo) in plantilla {
        if let Some((id, _, _)) = existentes.get(&codigo) {
            cuentas.insert(codigo, *id);
            continue;
        }
        let padre = if let Some(padre) = padre {
            let incompatible = existentes
                .get(&padre)
                .is_some_and(|(_, clase_padre, auxiliar)| *auxiliar || clase_padre != &clase);
            let Some(id) = cuentas.get(&padre).copied().filter(|_| !incompatible) else {
                if omitir_incompatibles {
                    continue;
                }
                return Err(entrada(&format!(
                    "La cuenta {padre} de la empresa {empresa} debe ser un grupo de clase {clase}."
                )));
            };
            Some(id)
        } else {
            None
        };
        let id=insertar_id(db, &format!("INSERT INTO public.co_cuentas (id_empresa,codigo,nombre,clase,id_padre,auxiliar,efectivo,activo,created_at,updated_at) VALUES (?,?,?,?,?,?,?,TRUE,{MARCA},{MARCA})"),(empresa,&codigo,nombre,clase,padre,auxiliar,efectivo)).map_err(|_|falla_base())?;
        cuentas.insert(codigo, id);
    }
    Ok(())
}

pub(super) fn catalogos_inventario(db: &mut Conexion) -> io::Result<()> {
    let mut ultimo = 0u64;
    loop {
        let empresas: Vec<u64> = db
            .exec(
                "SELECT id FROM public.erp_empresas WHERE id>? ORDER BY id LIMIT 100",
                (ultimo,),
            )
            .map_err(|_| falla_base())?;
        if empresas.is_empty() {
            return Ok(());
        }
        for empresa in empresas {
            ultimo = empresa;
            db.exec_drop(&format!("INSERT INTO public.inv_unidades (id_empresa,codigo,nombre,created_at,updated_at) SELECT ?,u.codigo,u.nombre,{MARCA},{MARCA} FROM (VALUES ('UND','Unidad'),('CJ','Caja'),('GAL','Galón'),('G','Gramo'),('KG','Kilogramo'),('L','Litro'),('ML','Mililitro'),('M','Metro')) u(codigo,nombre) ON CONFLICT DO NOTHING"),(empresa,)).map_err(|_|falla_base())?;
            for (tabla, campo) in [("inv_marcas", "marca"), ("inv_unidades", "unidad")] {
                let mut ids: HashMap<String, u64> = db
                    .exec::<(String, u64), _>(
                        format!(
                            "SELECT nombre,id FROM public.{tabla} WHERE id_empresa=? ORDER BY id"
                        ),
                        (empresa,),
                    )
                    .map_err(|_| falla_base())?
                    .into_iter()
                    .map(|(nombre, id)| (nombre.to_lowercase(), id))
                    .collect();
                let valores:Vec<String>=db.exec(format!("SELECT DISTINCT {campo} FROM public.inv_productos WHERE id_empresa=? AND {campo} IS NOT NULL ORDER BY {campo}"),(empresa,)).map_err(|_|falla_base())?;
                for valor in valores {
                    let nombre = valor.split_whitespace().collect::<Vec<_>>().join(" ");
                    if nombre.is_empty() {
                        continue;
                    }
                    let clave = nombre.to_lowercase();
                    let id = if let Some(&id) = ids.get(&clave) {
                        id
                    } else {
                        let huella = format!("{:x}", Sha256::digest(clave.as_bytes()));
                        let id=insertar_id(db,&format!("INSERT INTO public.{tabla}(id_empresa,nombre,codigo,created_at,updated_at) VALUES (?,?,?,{MARCA},{MARCA})"),(empresa,&nombre,format!("LEG-{}",&huella[..24]))).map_err(|_|falla_base())?;
                        ids.insert(clave, id);
                        id
                    };
                    db.exec_drop(&format!("UPDATE public.inv_productos SET id_{campo}=? WHERE id_empresa=? AND {campo}=?"),(id,empresa,valor)).map_err(|_|falla_base())?;
                }
            }
        }
    }
}

const PERFIL_PERSONAL: &[&str] = &[
    "primer_nombre",
    "segundo_nombre",
    "primer_apellido",
    "segundo_apellido",
    "celular",
    "id_ciudad",
    "fecha_nacimiento",
    "observacion",
    "urbanizacion",
    "etapa",
    "manzana",
    "villa",
    "referencia",
];
const IDENTIDAD_DUPLICADA: &[&str] = &[
    "tipo_identificacion",
    "identificacion",
    "nombre",
    "email",
    "telefono",
    "direccion",
];

fn parsear_objeto(texto: &str) -> io::Result<Value> {
    serde_json::from_str(texto).map_err(|_| entrada("Una ficha histórica contiene JSON inválido."))
}

fn blanco(valor: &Value) -> bool {
    match valor {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

fn valor_sql(valor: &Value) -> io::Result<Sql> {
    match valor {
        Value::Null => Ok(Sql::NULL),
        Value::String(s) => Ok(s.as_str().into()),
        Value::Number(n) => Ok(n.to_string().into()),
        Value::Bool(b) => Ok(b.into()),
        _ => Err(entrada(
            "Una ficha histórica contiene un campo personal no escalar.",
        )),
    }
}

fn persistir_persona(
    db: &mut Conexion,
    id: Option<u64>,
    datos: &Map<String, Value>,
) -> io::Result<u64> {
    // Los nombres de columnas provienen exclusivamente de las listas fijas de la migración.
    let mut columnas = Vec::with_capacity(datos.len());
    let mut parametros = Vec::with_capacity(datos.len() + 1);
    for (columna, valor) in datos {
        columnas.push(format!("\"{columna}\""));
        parametros.push(valor_sql(valor)?);
    }
    if let Some(id) = id {
        if !columnas.is_empty() {
            let asignaciones = columnas
                .iter()
                .map(|c| format!("{c}=?"))
                .collect::<Vec<_>>()
                .join(",");
            parametros.push(id.into());
            db.exec_drop(
                &format!("UPDATE public.personas SET {asignaciones} WHERE id=?"),
                Params::Positional(parametros),
            )
            .map_err(|_| falla_base())?;
        }
        Ok(id)
    } else {
        let marcas = vec!["?"; columnas.len()].join(",");
        insertar_id(
            db,
            &format!(
                "INSERT INTO public.personas({}) VALUES ({marcas})",
                columnas.join(",")
            ),
            Params::Positional(parametros),
        )
        .map_err(|_| falla_base())
    }
}

/// Traslada la identificación y las propiedades personales del cliente antes de
/// que la migración elimine las columnas duplicadas del directorio comercial.
pub(super) fn normalizar_clientes(db: &mut Conexion) -> io::Result<()> {
    let tipos: HashMap<String, u64> = db
        .exec::<(String, u64), _>("SELECT codigo,id FROM public.tipos_identificacion", ())
        .map_err(|_| falla_base())?
        .into_iter()
        .collect();
    let mut ultimo = 0u64;
    loop {
        let clientes:Vec<(u64,String)>=db.exec("SELECT id,CAST(row_to_json(c) AS TEXT) FROM public.erp_clientes c WHERE id>? ORDER BY id LIMIT 250",(ultimo,)).map_err(|_|falla_base())?;
        if clientes.is_empty() {
            return Ok(());
        }
        for (id, json) in clientes {
            ultimo = id;
            let cliente = parsear_objeto(&json)?;
            let perfil = cliente["perfil"].clone();
            let mut datos: Map<String, Value> = PERFIL_PERSONAL
                .iter()
                .filter_map(|campo| perfil.get(*campo).map(|v| ((*campo).to_owned(), v.clone())))
                .collect();
            for (campo, alternativas) in [
                ("nombre", &["nombres", "nombre"][..]),
                ("apellido", &["apellidos", "apellido"][..]),
                ("email", &["email"][..]),
                ("telefono", &["telefono"][..]),
                ("direccion", &["direccion"][..]),
            ] {
                let valor = alternativas
                    .iter()
                    .find_map(|k| perfil.get(*k).filter(|v| !v.is_null()))
                    .unwrap_or(&cliente[campo]);
                datos.insert(campo.into(), valor.clone());
            }
            let tipo = cliente["tipo_identificacion"]
                .as_str()
                .and_then(|c| tipos.get(c).copied());
            let identificacion = cliente["identificacion"].as_str();
            let enlace = cliente["id_persona"].as_u64();
            let persona: Option<(u64, String)> = if let Some(persona) = enlace {
                db.exec_first("SELECT id,CAST(row_to_json(p) AS TEXT) FROM public.personas p WHERE id=? FOR UPDATE",(persona,)).map_err(|_|falla_base())?
            } else if let (Some(tipo), Some(identificacion)) = (tipo, identificacion) {
                db.exec_first("SELECT id,CAST(row_to_json(p) AS TEXT) FROM public.personas p WHERE id_tipo_identificacion=? AND identificacion=? ORDER BY id LIMIT 1 FOR UPDATE",(tipo,identificacion)).map_err(|_|falla_base())?
            } else {
                None
            };
            let (id_persona, previa) = match persona {
                Some((id, json)) => (Some(id), parsear_objeto(&json)?),
                None => (None, Value::Null),
            };
            if id_persona.is_none()
                || previa["id_tipo_identificacion"].is_null()
                || blanco(&previa["identificacion"])
            {
                let tipo_anterior = previa["id_tipo_identificacion"].as_u64();
                let identificacion_anterior = previa["identificacion"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty());
                let Some((tipo, identificacion)) = tipo
                    .zip(identificacion.filter(|s| !s.trim().is_empty()))
                    .filter(|(tipo, ident)| {
                        tipo_anterior.is_none_or(|t| t == *tipo)
                            && identificacion_anterior.is_none_or(|i| i == *ident)
                    })
                else {
                    return Err(entrada(&format!(
                        "El cliente {id} tiene una identificación incompleta o incompatible."
                    )));
                };
                datos.insert("id_tipo_identificacion".into(), tipo.into());
                datos.insert("identificacion".into(), identificacion.into());
            }
            if id_persona.is_some() {
                datos.retain(|campo, valor| !blanco(valor) && blanco(&previa[campo]));
            } else {
                datos.insert("created_at".into(), cliente["created_at"].clone());
                datos.insert("updated_at".into(), cliente["updated_at"].clone());
            }
            let persona = persistir_persona(db, id_persona, &datos)?;
            if enlace != Some(persona) {
                db.exec_drop(
                    "UPDATE public.erp_clientes SET id_persona=? WHERE id=?",
                    (persona, id),
                )
                .map_err(|_| falla_base())?;
            }
            if let Value::Object(mut comercial) = perfil {
                let cantidad = comercial.len();
                comercial.retain(|k, _| {
                    !PERFIL_PERSONAL.contains(&k.as_str())
                        && !IDENTIDAD_DUPLICADA.contains(&k.as_str())
                        && !["id_tipo_identificacion", "apellido", "nombres", "apellidos"]
                            .contains(&k.as_str())
                });
                if comercial.len() != cantidad {
                    let perfil =
                        (!comercial.is_empty()).then(|| Value::Object(comercial).to_string());
                    db.exec_drop(
                        "UPDATE public.erp_clientes SET perfil=? WHERE id=?",
                        (perfil, id),
                    )
                    .map_err(|_| falla_base())?;
                }
            }
        }
    }
}

fn periodo(db: &mut Conexion, empresa: u64, hoy: &str, anio: u16) -> io::Result<bool> {
    if let Some(abierto)=db.exec_first::<bool,_>("SELECT cerrado_at IS NULL FROM public.co_periodos WHERE id_empresa=? AND desde<=? AND hasta>=? ORDER BY id LIMIT 1",(empresa,hoy,hoy)).map_err(|_|falla_base())? {return Ok(abierto);}
    let desde = format!("{anio}-01-01");
    let hasta = format!("{anio}-12-31");
    if db.exec_first::<u64,_>("SELECT id FROM public.co_periodos WHERE id_empresa=? AND desde<=? AND hasta>=? LIMIT 1",(empresa,&hasta,&desde)).map_err(|_|falla_base())?.is_some(){return Ok(false);}
    db.exec_drop(&format!("INSERT INTO public.co_periodos(id_empresa,nombre,desde,hasta,created_at,updated_at) VALUES (?,?,?,?,{MARCA},{MARCA})"),(empresa,format!("Ejercicio {anio}"),desde,hasta)).map_err(|_|falla_base())?;
    Ok(true)
}

fn operacion(db: &mut Conexion, empresa: u64) -> io::Result<Option<u64>> {
    let sucursales: Vec<u64> = db
        .exec(
            "SELECT id FROM public.erp_sucursales WHERE id_empresa=? ORDER BY id LIMIT 2",
            (empresa,),
        )
        .map_err(|_| falla_base())?;
    let sucursal=match sucursales.as_slice() {
        []=>insertar_id(db,&format!("INSERT INTO public.erp_sucursales(id_empresa,codigo,nombre,created_at,updated_at) VALUES (?,'MATRIZ','Matriz',{MARCA},{MARCA})"),(empresa,)).map_err(|_|falla_base())?,
        [sucursal]=>*sucursal,
        _=>return Ok(None),
    };
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM public.inv_bodegas WHERE id_empresa=? LIMIT 1",
            (empresa,),
        )
        .map_err(|_| falla_base())?
        .is_none()
    {
        db.exec_drop(&format!("INSERT INTO public.inv_bodegas(id_empresa,id_sucursal,codigo,nombre,es_principal,created_at,updated_at) VALUES (?,?,'PRINCIPAL','Bodega principal',TRUE,{MARCA},{MARCA})"),(empresa,sucursal)).map_err(|_|falla_base())?;
    }
    if db
        .exec_first::<u64, _>(
            "SELECT id FROM public.cb_cuentas WHERE id_empresa=? LIMIT 1",
            (empresa,),
        )
        .map_err(|_| falla_base())?
        .is_none()
    {
        return insertar_id(db,&format!("INSERT INTO public.cb_cuentas(id_empresa,id_sucursal,codigo,nombre,tipo,moneda,created_at,updated_at) VALUES (?,?,'CAJA-GENERAL','Caja general','caja','USD',{MARCA},{MARCA})"),(empresa,sucursal)).map(Some).map_err(|_|falla_base());
    }
    db.exec_first("SELECT id FROM public.cb_cuentas WHERE id_empresa=? AND id_sucursal=? AND codigo='CAJA-GENERAL' AND tipo='caja' AND moneda='USD' AND activo",(empresa,sucursal)).map_err(|_|falla_base())
}

fn mapa(texto: Option<String>) -> io::Result<Map<String, Value>> {
    match parsear_objeto(texto.as_deref().unwrap_or("{}"))? {
        Value::Object(mapa) => Ok(mapa),
        Value::Array(lista) => Ok(lista
            .into_iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect()),
        _ => Err(entrada(
            "La integración contable histórica contiene un mapa inválido.",
        )),
    }
}

fn cuenta_id(valor: Option<&Value>) -> Option<u64> {
    valor.and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
}

fn preparar_contabilidad(
    db: &mut Conexion,
    empresa: u64,
    reglas_configuradas: &Map<String, Value>,
) -> io::Result<()> {
    copiar_plan(db, empresa, true)?;
    let (hoy, anio) =
        crate::modulos::panel::infraestructura::fecha(db).map_err(|_| falla_base())?;
    let abierto = periodo(db, empresa, &hoy, anio)?;
    let caja = operacion(db, empresa)?;
    let cuentas:HashMap<String,(u64,String,bool)>=db.exec::<(String,u64,String,bool),_>("SELECT codigo,id,clase,efectivo FROM public.co_cuentas WHERE id_empresa=? AND activo AND auxiliar",(empresa,)).map_err(|_|falla_base())?.into_iter().map(|(c,id,clase,efectivo)|(c,(id,clase,efectivo))).collect();
    let mut reglas = Map::new();
    for (regla, datos) in reglas_configuradas {
        let codigo = datos[0].as_str().ok_or_else(falla_base)?;
        if let Some((id, clase, false)) = cuentas.get(codigo)
            && datos[1].as_str().is_none_or(|c| c == clase)
        {
            reglas.insert(regla.clone(), (*id).into());
        }
    }
    let previo:Option<(Option<String>,Option<String>)>=db.exec_first("SELECT CAST(reglas AS TEXT),CAST(tesoreria AS TEXT) FROM public.co_integraciones WHERE id_empresa=? FOR UPDATE",(empresa,)).map_err(|_|falla_base())?;
    let (guardadas, tesoreria_guardada) = match &previo {
        Some((reglas, tesoreria)) => (mapa(reglas.clone())?, mapa(tesoreria.clone())?),
        None => (Map::new(), Map::new()),
    };
    for (guardada, nueva) in [
        ("proveedores", "recepciones_por_facturar"),
        ("recepciones_por_facturar", "proveedores"),
    ] {
        if cuenta_id(guardadas.get(guardada))
            .zip(cuenta_id(reglas.get(nueva)))
            .is_some_and(|(a, b)| a == b)
        {
            reglas.remove(nueva);
        }
    }
    let completa = reglas.len() == reglas_configuradas.len();
    let mut combinadas = guardadas.clone();
    for (clave, id) in reglas {
        combinadas.entry(clave).or_insert(id);
    }
    let mut tesoreria = tesoreria_guardada.clone();
    if let (Some(caja), Some((cuenta, clase, true))) = (caja, cuentas.get("1.01.01.01"))
        && clase == "activo"
        && !tesoreria.contains_key(&caja.to_string())
        && !tesoreria
            .values()
            .any(|id| cuenta_id(Some(id)) == Some(*cuenta))
    {
        tesoreria.insert(caja.to_string(), (*cuenta).into());
    }
    if previo.is_none() {
        let activa = abierto && completa;
        db.exec_drop(&format!("INSERT INTO public.co_integraciones(id_empresa,activa,fecha_inicio,reglas,tesoreria,created_at,updated_at) VALUES (?,?,?,?,?,{MARCA},{MARCA})"),(empresa,activa,activa.then_some(hoy),Value::Object(combinadas).to_string(),Value::Object(tesoreria).to_string())).map_err(|_|falla_base())?;
    } else if combinadas != guardadas || tesoreria != tesoreria_guardada {
        db.exec_drop(&format!("UPDATE public.co_integraciones SET reglas=?,tesoreria=?,updated_at={MARCA} WHERE id_empresa=?"),(Value::Object(combinadas).to_string(),Value::Object(tesoreria).to_string(),empresa)).map_err(|_|falla_base())?;
    }
    Ok(())
}

pub(super) fn configuracion_contable(db: &mut Conexion) -> io::Result<()> {
    let configuracion: Value =
        serde_json::from_str(include_str!("../modulos/empresa-inicial.json"))
            .map_err(|_| falla_base())?;
    let reglas = configuracion["reglas"].as_object().ok_or_else(falla_base)?;
    let mut ultimo = 0u64;
    loop {
        let empresas:Vec<u64>=db.exec("SELECT id FROM public.erp_empresas WHERE id>? AND activo AND deleted_at IS NULL ORDER BY id LIMIT 100 FOR UPDATE",(ultimo,)).map_err(|_|falla_base())?;
        if empresas.is_empty() {
            return Ok(());
        }
        for empresa in empresas {
            ultimo = empresa;
            preparar_contabilidad(db, empresa, reglas)?;
        }
    }
}
