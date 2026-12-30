use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::persistencia::{Conexion, Consulta};

pub struct Campo {
    pub clave: &'static str,
    pub etiqueta: &'static str,
    pub tipo: &'static str,
    pub limite: usize,
    pub requerido: bool,
}

pub const CAMPOS: [Campo; 6] = [
    Campo {
        clave: "ruc",
        etiqueta: "RUC",
        tipo: "text",
        limite: 13,
        requerido: true,
    },
    Campo {
        clave: "razon_social",
        etiqueta: "Razón social",
        tipo: "text",
        limite: 160,
        requerido: true,
    },
    Campo {
        clave: "nombre_comercial",
        etiqueta: "Nombre comercial",
        tipo: "text",
        limite: 160,
        requerido: false,
    },
    Campo {
        clave: "email",
        etiqueta: "Correo de la empresa",
        tipo: "email",
        limite: 254,
        requerido: false,
    },
    Campo {
        clave: "telefono",
        etiqueta: "Teléfono",
        tipo: "tel",
        limite: 30,
        requerido: false,
    },
    Campo {
        clave: "direccion",
        etiqueta: "Dirección",
        tipo: "text",
        limite: 255,
        requerido: false,
    },
];

pub struct Registro<'a> {
    ruc: &'a str,
    razon_social: &'a str,
    nombre_comercial: Option<&'a str>,
    correo: Option<&'a str>,
    telefono: Option<&'a str>,
    direccion: Option<&'a str>,
}

impl<'a> Registro<'a> {
    pub fn validar(
        datos: &'a HashMap<String, String>,
    ) -> Result<Self, (&'static str, &'static str)> {
        let leer = |clave| datos.get(clave).map_or("", |s| s.trim());
        for campo in &CAMPOS {
            let valor = leer(campo.clave);
            if (campo.requerido && valor.is_empty())
                || valor.chars().count() > campo.limite
                || valor.chars().any(char::is_control)
            {
                return Err((campo.clave, "Revisa este campo y su longitud."));
            }
        }
        let ruc = leer("ruc");
        if !crate::identificacion::formato_valido("ruc", ruc).unwrap_or(false) {
            return Err(("ruc", "El RUC debe tener exactamente 13 dígitos."));
        }
        let correo = leer("email");
        if !correo.is_empty()
            && !correo.split_once('@').is_some_and(|(nombre, dominio)| {
                !nombre.is_empty()
                    && dominio.contains('.')
                    && !dominio.contains('@')
                    && !correo.chars().any(char::is_whitespace)
            })
        {
            return Err(("email", "Ingresa un correo electrónico válido."));
        }
        let opcional = |clave| Some(leer(clave)).filter(|valor| !valor.is_empty());
        Ok(Self {
            ruc,
            razon_social: leer("razon_social"),
            nombre_comercial: opcional("nombre_comercial"),
            correo: opcional("email"),
            telefono: opcional("telefono"),
            direccion: opcional("direccion"),
        })
    }
}

#[derive(Debug)]
pub enum Error {
    CuentaInvalida,
    RucDuplicado,
    Persistencia,
}

impl From<mysql::Error> for Error {
    fn from(_: mysql::Error) -> Self {
        Self::Persistencia
    }
}

pub fn registrar(db: &mut Conexion, usuario: u64, datos: Registro<'_>) -> Result<(), Error> {
    db.escritura(|db| {
        if super::saas::datos::es_cuenta(db,usuario)? && !db.exec_first::<bool, _>(
            "SELECT is_admin AND is_admin_global FROM users WHERE id=? AND activo AND NOT debe_cambiar_clave FOR UPDATE",
            (usuario,),
        )?.unwrap_or(false) {
            return Err(Error::CuentaInvalida);
        }
        if super::saas::datos::ruc_reservado(db,datos.ruc)? {
            return Err(Error::CuentaInvalida);
        }
        registrar_en(db, usuario, datos)
    })
}

pub(crate) fn registrar_en(db: &mut Conexion, usuario: u64, datos: Registro<'_>) -> Result<(), Error> {
    let cuenta: Option<(u64, Option<u64>)> = db.exec_first(
        "SELECT id, id_empresa FROM users WHERE id = ? AND activo AND NOT debe_cambiar_clave FOR UPDATE", (usuario,),
    )?;
    let (_, empresa) = cuenta.ok_or(Error::CuentaInvalida)?;
    if empresa.is_some() {
        return Ok(());
    }

    let marca = db.sql("UTC_TIMESTAMP()", "(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')");
    let insercion = format!(
        "INSERT INTO erp_empresas (ruc, razon_social, nombre_comercial, email, telefono, direccion,
            configuracion_inicial_pendiente, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, TRUE, {marca}, {marca})"
    );
    let parametros = (
        datos.ruc,
        datos.razon_social,
        datos.nombre_comercial,
        datos.correo,
        datos.telefono,
        datos.direccion,
    );
    let empresa = if matches!(db, Conexion::Maria(_)) {
        match insertar_id(db, &insercion, parametros) {
            Err(mysql::Error::MySqlError(error)) if error.code == 1062 => {
                return Err(Error::RucDuplicado);
            }
            resultado => resultado?,
        }
    } else {
        db.exec_first::<u64, _>(
            format!("{insercion} ON CONFLICT (ruc) DO NOTHING RETURNING id"),
            parametros,
        )?
        .ok_or(Error::RucDuplicado)?
    };

    preparar(db, empresa, usuario, marca)?;
    db.exec_drop(
        &format!(
            "UPDATE users SET id_empresa = ?, is_admin = TRUE, updated_at = {marca} WHERE id = ?"
        ),
        (empresa, usuario),
    )?;
    Ok(())
}

pub(crate) fn insertar_id(
    db: &mut Conexion,
    sql: &str,
    parametros: impl Into<mysql::Params>,
) -> mysql::Result<u64> {
    match db {
        Conexion::Maria(maria) => {
            Consulta::exec_drop(maria, sql, parametros)?;
            Ok(maria.last_insert_id())
        }
        #[cfg(any(windows, target_os = "linux"))]
        Conexion::Postgres(_) => db
            .exec_first(format!("{sql} RETURNING id"), parametros)?
            .ok_or_else(|| {
                mysql::Error::IoError(std::io::Error::other("No se generó el identificador"))
            }),
    }
}

fn preparar(db: &mut Conexion, empresa: u64, usuario: u64, marca: &str) -> Result<(), Error> {
    let (hoy, anio) = super::panel::infraestructura::fecha(db)?;
    let sucursal = insertar_id(db, &format!(
        "INSERT INTO erp_sucursales (id_empresa, codigo, nombre, id_usuario_creacion, created_at, updated_at)
         VALUES (?, 'MATRIZ', 'Matriz', ?, {marca}, {marca})"), (empresa, usuario))?;
    db.exec_drop(&format!(
        "INSERT INTO inv_bodegas (id_empresa, id_sucursal, codigo, nombre, es_principal, id_usuario_creacion, created_at, updated_at)
         VALUES (?, ?, 'PRINCIPAL', 'Bodega principal', TRUE, ?, {marca}, {marca})"), (empresa, sucursal, usuario))?;
    let caja = insertar_id(db, &format!(
        "INSERT INTO cb_cuentas (id_empresa, id_sucursal, codigo, nombre, tipo, moneda, id_usuario_creacion, created_at, updated_at)
         VALUES (?, ?, 'CAJA-GENERAL', 'Caja general', 'caja', 'USD', ?, {marca}, {marca})"), (empresa, sucursal, usuario))?;
    db.exec_drop(&format!(
        "INSERT INTO co_periodos (id_empresa, nombre, desde, hasta, id_usuario_creacion, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, {marca}, {marca})"),
        (empresa, format!("Ejercicio {anio}"), format!("{anio}-01-01"), format!("{anio}-12-31"), usuario))?;

    for (codigo, nombre) in [
        ("UND", "Unidad"),
        ("CJ", "Caja"),
        ("GAL", "Galón"),
        ("G", "Gramo"),
        ("KG", "Kilogramo"),
        ("L", "Litro"),
        ("ML", "Mililitro"),
        ("M", "Metro"),
    ] {
        db.exec_drop(
            &format!(
                "INSERT INTO inv_unidades (id_empresa, codigo, nombre, created_at, updated_at)
             VALUES (?, ?, ?, {marca}, {marca})"
            ),
            (empresa, codigo, nombre),
        )?;
    }

    // Catálogo derivado de config/accesos.php y ConfiguracionContableInicial en Laravel.
    let catalogo: Value = serde_json::from_str(include_str!("empresa-inicial.json"))
        .map_err(|_| Error::Persistencia)?;
    let mut permisos = Vec::new();
    for opcion in catalogo["permisos"].as_array().ok_or(Error::Persistencia)? {
        let opcion = opcion.as_str().ok_or(Error::Persistencia)?;
        let acciones: &[&str] = match opcion {
            "auditoria.logs.index" => &["leer"],
            "compras.aprobaciones.index" => &["actualizar"],
            _ => &["leer", "escribir", "actualizar", "eliminar"],
        };
        for accion in acciones {
            permisos.extend([
                mysql::Value::from(empresa),
                mysql::Value::from(opcion),
                mysql::Value::from(*accion),
            ]);
        }
    }
    let filas = vec!["(?, ?, ?)"; permisos.len() / 3].join(", ");
    db.exec_drop(
        &format!("INSERT INTO permisos (id_empresa, opcion, accion) VALUES {filas}"),
        mysql::Params::Positional(permisos),
    )?;

    let plantilla = db.exec::<(String, String, String, Option<String>, bool, bool), _>(
        "SELECT codigo, nombre, clase, codigo_padre, auxiliar, efectivo FROM co_plan_cuentas_plantilla ORDER BY codigo", (),
    )?;
    if plantilla.is_empty() {
        return Err(Error::Persistencia);
    }
    let mut cuentas = HashMap::new();
    let logico = db.sql("?", "CAST(? AS boolean)");
    let insertar_cuenta = format!(
        "INSERT INTO co_cuentas (id_empresa, codigo, nombre, clase, id_padre, auxiliar, efectivo, activo,
            id_usuario_creacion, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, {logico}, {logico}, TRUE, ?, {marca}, {marca})");
    for (codigo, nombre, clase, padre, auxiliar, efectivo) in plantilla {
        let padre = padre
            .as_ref()
            .map(|codigo| {
                cuentas
                    .get(codigo)
                    .map(|&(id, ..): &(u64, String, bool, bool)| id)
                    .ok_or(Error::Persistencia)
            })
            .transpose()?;
        let id = insertar_id(
            db,
            &insertar_cuenta,
            (
                empresa, &codigo, &nombre, &clase, padre, auxiliar, efectivo, usuario,
            ),
        )?;
        cuentas.insert(codigo, (id, clase, auxiliar, efectivo));
    }
    let configuradas = catalogo["reglas"].as_object().ok_or(Error::Persistencia)?;
    let mut reglas = Map::new();
    for (regla, datos) in configuradas {
        let codigo = datos[0].as_str().ok_or(Error::Persistencia)?;
        if let Some((id, clase, true, false)) = cuentas.get(codigo)
            && datos[1].as_str().is_none_or(|esperada| clase == esperada)
        {
            reglas.insert(regla.clone(), Value::from(*id));
        }
    }
    let mut tesoreria = Map::new();
    if let Some((id, clase, true, true)) = cuentas.get("1.01.01.01")
        && clase == "activo"
    {
        tesoreria.insert(caja.to_string(), Value::from(*id));
    }
    let completa = reglas.len() == configuradas.len();
    db.exec_drop(&format!(
        "INSERT INTO co_integraciones (id_empresa, activa, fecha_inicio, reglas, tesoreria, id_usuario_creacion, created_at, updated_at)
         VALUES (?, {logico}, ?, ?, ?, ?, {marca}, {marca})"),
        (empresa, completa, completa.then_some(hoy), Value::Object(reglas).to_string(),
            Value::Object(tesoreria).to_string(), usuario))?;
    Ok(())
}

#[cfg(all(test, windows))]
mod pruebas {
    use super::*;

    #[test]
    #[ignore = "requiere el perfil de la base PostgreSQL local de pruebas"]
    fn alta_inicial_postgresql() {
        use crate::{
            credenciales::{self, CambioInicial},
            persistencia::Base,
            postgresql::Configuracion,
        };

        let perfil = std::env::var_os("AITROL_PRUEBA_PERFIL_POSTGRES").unwrap();
        let valores: HashMap<_, _> = dotenvy::from_path_iter(perfil)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(valores["DB_HOST"], "127.0.0.1");
        assert_eq!(valores["DB_DATABASE"], "aitrol_pruebas");
        let mut db = Conexion::abrir(Base::Postgres(Configuracion {
            biblioteca: valores["AITROL_LIBPQ"].clone().into(),
            host: valores["DB_HOST"].clone(),
            puerto: valores["DB_PORT"].parse().unwrap(),
            base: valores["DB_DATABASE"].clone(),
            usuario: valores["DB_USERNAME"].clone(),
            clave: valores["DB_PASSWORD"].clone(),
            ssl: valores
                .get("DB_SSLMODE")
                .cloned()
                .unwrap_or_else(|| "prefer".into()),
        }))
        .unwrap();

        db.exec_drop("CREATE TEMP SEQUENCE registros_prueba", ())
            .unwrap();
        for tabla in [
            "users",
            "personal_access_tokens",
            "erp_empresas",
            "erp_sucursales",
            "inv_bodegas",
            "cb_cuentas",
            "co_periodos",
            "inv_unidades",
            "inv_categorias",
            "inv_plantillas_contables",
            "inv_productos",
            "permisos",
            "co_cuentas",
            "co_integraciones",
        ] {
            db.exec_drop(&format!("CREATE TEMP TABLE {tabla} (LIKE public.{tabla} INCLUDING DEFAULTS INCLUDING CONSTRAINTS INCLUDING INDEXES)"), ()).unwrap();
            db.exec_drop(&format!("ALTER TABLE pg_temp.{tabla} ALTER COLUMN id SET DEFAULT nextval('pg_temp.registros_prueba')"), ()).unwrap();
        }
        db.exec_drop("CREATE TEMP TABLE password_reset_tokens (LIKE public.password_reset_tokens INCLUDING ALL)", ()).unwrap();

        let crear_usuario = |db: &mut Conexion, correo| {
            insertar_id(db,
            "INSERT INTO users (name, email, password, activo, debe_cambiar_clave) VALUES ('Prueba', ?, 'sin uso', TRUE, FALSE)",
            (correo,)).unwrap()
        };
        let usuario = crear_usuario(&mut db, "registro@example.test");
        let otro = crear_usuario(&mut db, "otro@example.test");
        let datos = [
            ("ruc".into(), "0000000000001".into()),
            ("razon_social".into(), "Empresa de prueba".into()),
        ]
        .into();
        let inicial = "Temporal-para-pruebas";
        let nueva = "Definitiva-para-pruebas";
        let hash = bcrypt::hash_with_result(inicial, 4)
            .unwrap()
            .format_for_version(bcrypt::Version::TwoY);
        db.exec_drop(
            "UPDATE pg_temp.users SET password = ?, debe_cambiar_clave = TRUE WHERE id = ?",
            (&hash, usuario),
        )
        .unwrap();
        assert!(matches!(
            registrar(&mut db, usuario, Registro::validar(&datos).unwrap()),
            Err(Error::CuentaInvalida)
        ));
        assert!(matches!(
            credenciales::cambiar_inicial(&mut db, usuario, "incorrecta", nueva).unwrap(),
            CambioInicial::Incorrecta
        ));
        assert!(matches!(
            credenciales::cambiar_inicial(&mut db, usuario, inicial, nueva).unwrap(),
            CambioInicial::Guardado
        ));
        assert!(matches!(
            credenciales::cambiar_inicial(&mut db, usuario, inicial, nueva).unwrap(),
            CambioInicial::SesionVencida
        ));
        let (hash, pendiente): (String, bool) = db
            .exec_first(
                "SELECT password, debe_cambiar_clave FROM pg_temp.users WHERE id = ?",
                (usuario,),
            )
            .unwrap()
            .unwrap();
        assert!(!pendiente);
        assert!(credenciales::coincide(nueva, &hash));
        assert!(!credenciales::coincide(inicial, &hash));
        registrar(&mut db, usuario, Registro::validar(&datos).unwrap()).unwrap();
        registrar(&mut db, usuario, Registro::validar(&datos).unwrap()).unwrap();
        assert!(matches!(
            registrar(&mut db, otro, Registro::validar(&datos).unwrap()),
            Err(Error::RucDuplicado)
        ));
        let resultado: Option<(bool, bool, u64, u64, u64, u64, u64)> = db.exec_first(
            "SELECT u.is_admin, e.configuracion_inicial_pendiente,
             (SELECT COUNT(*) FROM pg_temp.erp_empresas),
             (SELECT COUNT(*) FROM pg_temp.erp_sucursales WHERE id_empresa = e.id AND nombre = 'Matriz'),
             (SELECT COUNT(*) FROM pg_temp.inv_unidades WHERE id_empresa = e.id),
             (SELECT COUNT(*) FROM pg_temp.co_cuentas WHERE id_empresa = e.id),
             (SELECT COUNT(*) FROM pg_temp.co_integraciones WHERE id_empresa = e.id)
             FROM pg_temp.users u JOIN pg_temp.erp_empresas e ON e.id = u.id_empresa WHERE u.id = ?",
            (usuario,),
        ).unwrap();
        let plantilla: u64 = db
            .exec_first("SELECT COUNT(*) FROM public.co_plan_cuentas_plantilla", ())
            .unwrap()
            .unwrap();
        assert_eq!(resultado, Some((true, true, 1, 1, 8, plantilla, 1)));

        use crate::modulos::configuracion::{Paso, persistencia, vista};
        let (empresa, sucursal): (u64, u64) = db.exec_first("SELECT u.id_empresa, s.id FROM pg_temp.users u JOIN pg_temp.erp_sucursales s ON s.id_empresa = u.id_empresa WHERE u.id = ?", (usuario,)).unwrap().unwrap();
        let (hoy, _) = crate::modulos::panel::infraestructura::fecha(&mut db).unwrap();
        let consultar = |db: &mut Conexion| {
            persistencia::consultar(db, empresa, Some(sucursal), 1, Some("Matriz"), &hoy, false)
                .unwrap()
        };
        let estado = consultar(&mut db);
        assert_eq!(estado.completos(), 5);
        assert!(!vista::inicio(Some(&estado), true, None, "es").contains("Entrar al sistema"));
        assert!(matches!(
            persistencia::finalizar(&mut db, empresa, &estado),
            Err(persistencia::Error::Datos(_))
        ));
        let guiado = db.escritura(|db| -> Result<(), persistencia::Error> {
            persistencia::preparar_recomendada(db, empresa, usuario)?;
            persistencia::preparar_recomendada(db, empresa, usuario)?;
            let estado = persistencia::consultar(db, empresa, Some(sucursal), 1, Some("Matriz"), &hoy, false)?;
            assert!(estado.listo_para_operar());
            assert_eq!(estado.requeridos_completos(), 7);
            assert_eq!(estado.productos, 0);
            assert!(vista::inicio(Some(&estado), true, None, "en").contains("Open the system"));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_categorias WHERE id_empresa=?", (empresa,))?, Some(2));
            assert_eq!(db.exec_first::<u64,_>("SELECT COUNT(*) FROM inv_plantillas_contables WHERE id_empresa=?", (empresa,))?, Some(2));
            let ficha = persistencia::ficha(db, empresa, Paso::Productos)?;
            let unidad = ficha.unidad_sugerida.unwrap().0.to_string();
            let categoria_servicio = ficha.categoria_servicio.unwrap().0;
            persistencia::finalizar(db, empresa, &estado)?;
            let datos = [("nombre".into(), "Servicio de prueba".into()), ("tipo".into(), "servicio".into()), ("unidad".into(), unidad), ("precio".into(), "12.50".into())].into();
            persistencia::guardar(db, empresa, Some(sucursal), usuario, Paso::Productos, &datos, &[])?;
            let producto: Option<(String,u64)> = db.exec_first("SELECT codigo,id_categoria FROM inv_productos WHERE id_empresa=?", (empresa,))?;
            assert!(producto.is_some_and(|(codigo, categoria)| codigo.starts_with("P-") && categoria == categoria_servicio));
            Err(persistencia::Error::Datos("revertir escenario guiado"))
        });
        assert!(matches!(guiado, Err(persistencia::Error::Datos("revertir escenario guiado"))), "{guiado:?}");
        assert_eq!(consultar(&mut db).completos(), 5);
        let guardar = |db: &mut Conexion, paso, datos: &[(&str, &str)]| {
            let datos = datos
                .iter()
                .map(|(clave, valor)| (clave.to_string(), valor.to_string()))
                .collect();
            db.escritura(|db| {
                persistencia::guardar(db, empresa, Some(sucursal), usuario, paso, &datos, &[])
            })
            .unwrap();
        };
        guardar(
            &mut db,
            Paso::Categorias,
            &[("codigo", "PRUEBA"), ("nombre", "Categoría de prueba")],
        );
        let categoria = db
            .exec_first::<u64, _>(
                "SELECT id FROM pg_temp.inv_categorias WHERE id_empresa = ?",
                (empresa,),
            )
            .unwrap()
            .unwrap()
            .to_string();
        let unidad = db
            .exec_first::<u64, _>(
                "SELECT id FROM pg_temp.inv_unidades WHERE id_empresa = ? AND codigo = 'UND'",
                (empresa,),
            )
            .unwrap()
            .unwrap()
            .to_string();
        guardar(
            &mut db,
            Paso::Productos,
            &[
                ("codigo", "ART-1"),
                ("nombre", "Producto de prueba"),
                ("categoria", &categoria),
                ("unidad", &unidad),
                ("tipo", "producto"),
                ("precio", "12.30"),
            ],
        );
        let estado = consultar(&mut db);
        assert_eq!(estado.completos(), 7);
        assert!(!estado.pasos[4].0);
        let cuenta = db
            .exec_first::<u64, _>(
                "SELECT id FROM pg_temp.co_cuentas WHERE id_empresa = ? AND codigo = '1.01.03.01'",
                (empresa,),
            )
            .unwrap()
            .unwrap()
            .to_string();
        let nueva_categoria = |db: &mut Conexion, empresa, codigo: &str, activa| {
            insertar_id(db, "INSERT INTO pg_temp.inv_categorias (id_empresa,codigo,nombre,activo)
                VALUES (?,?,?,?)", (empresa, codigo, codigo, activa)).unwrap().to_string()
        };
        let segunda = nueva_categoria(&mut db, empresa, "SEGUNDA", true);
        let tercera = nueva_categoria(&mut db, empresa, "TERCERA", true);
        let inactiva = nueva_categoria(&mut db, empresa, "INACTIVA", false);
        let ajena = nueva_categoria(&mut db, empresa + 1, "AJENA", true);
        let datos_plantilla = [
            ("codigo".into(), "PL-1".into()),
            ("nombre".into(), "Plantilla de prueba".into()),
            ("inventario".into(), cuenta),
        ].into();
        let asignar = |db: &mut Conexion, datos: &HashMap<String, String>, categorias: &[String]| {
            db.escritura(|db| {
                persistencia::guardar(db, empresa, Some(sucursal), usuario, Paso::Plantillas, datos, categorias)
            })
        };

        for invalida in [inactiva, ajena] {
            assert!(matches!(
                asignar(&mut db, &datos_plantilla, &[categoria.clone(), invalida]),
                Err(persistencia::Error::Datos(_)),
            ));
        }
        assert_eq!(db.exec_first::<u64,_>(
            "SELECT COUNT(*) FROM pg_temp.inv_plantillas_contables WHERE id_empresa = ?",
            (empresa,),
        ).unwrap(), Some(0));

        asignar(&mut db, &datos_plantilla, &[categoria.clone(), segunda]).unwrap();
        let plantilla: u64 = db.exec_first(
            "SELECT id FROM pg_temp.inv_plantillas_contables WHERE id_empresa = ? AND codigo = 'PL-1'",
            (empresa,),
        ).unwrap().unwrap();
        let vinculadas = |db: &mut Conexion| db.exec_first::<u64,_>(
            "SELECT COUNT(*) FROM pg_temp.inv_categorias WHERE id_empresa = ? AND id_plantilla_contable = ?",
            (empresa, plantilla),
        ).unwrap();
        assert_eq!(vinculadas(&mut db), Some(2));
        assert!(persistencia::ficha(&mut db, empresa, Paso::Plantillas).unwrap().registros.is_empty());
        let existentes = [("plantilla".into(), plantilla.to_string())].into();
        let opciones = |db: &mut Conexion, catalogo, patron| {
            persistencia::buscar_opciones(db, empresa, Some(sucursal), catalogo, &HashMap::new(), patron, 0)
                .unwrap().unwrap().into_iter().map(|(id, _)| id.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(opciones(&mut db, "categorias-sin-plantilla", "%"), [tercera.clone()]);
        assert!(opciones(&mut db, "categorias-sin-plantilla", "%prueba%").is_empty());
        assert!(opciones(&mut db, "categorias", "%prueba%").contains(&categoria));

        assert!(matches!(
            asignar(&mut db, &existentes, &[categoria, tercera.clone()]),
            Err(persistencia::Error::Datos(_)),
        ));
        assert_eq!(vinculadas(&mut db), Some(2));
        asignar(&mut db, &existentes, &[tercera]).unwrap();
        assert_eq!(vinculadas(&mut db), Some(3));
        assert!(opciones(&mut db, "categorias-sin-plantilla", "%").is_empty());
        let estado = consultar(&mut db);
        assert_eq!(estado.completos(), 8);
        assert!(vista::inicio(Some(&estado), true, None, "es").contains("Entrar al sistema"));
        let ficha = persistencia::ficha(&mut db, empresa, Paso::Integracion).unwrap();
        let mut mapeo: HashMap<String, String> = ficha
            .integracion
            .reglas
            .into_iter()
            .map(|(regla, id)| (regla, id.to_string()))
            .collect();
        mapeo.insert("activa".into(), "1".into());
        mapeo.insert("desde".into(), hoy.clone());
        db.escritura(|db| {
            persistencia::guardar(
                db,
                empresa,
                Some(sucursal),
                usuario,
                Paso::Integracion,
                &mapeo,
                &[],
            )
        })
        .unwrap();
        let caja = persistencia::ficha(&mut db, empresa, Paso::Tesoreria).unwrap();
        let (id_caja, id_cuenta) = caja.integracion.tesoreria.iter().next().unwrap();
        guardar(
            &mut db,
            Paso::Tesoreria,
            &[("caja", id_caja), ("cuenta", &id_cuenta.to_string())],
        );
        let estado = consultar(&mut db);
        assert_eq!(estado.completos(), 8);
        assert!(persistencia::finalizar(&mut db, empresa, &estado).is_ok());
        assert_eq!(
            db.exec_first::<bool, _>(
                "SELECT configuracion_inicial_pendiente FROM pg_temp.erp_empresas WHERE id = ?",
                (empresa,)
            )
            .unwrap(),
            Some(false)
        );
    }
}
