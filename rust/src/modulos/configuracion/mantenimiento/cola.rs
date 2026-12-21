use std::{collections::HashMap, fmt::Write, path::Path};

use serde_json::{Map, Value, json};

use crate::{
    modulos::panel::infraestructura::existe,
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar as e,
};

use super::super::persistencia::marca;

const TABLA: &str = "ejecuciones_mantenimiento";
pub(super) const SIN_TABLA: &str = "La tabla de mantenimiento todavía no está disponible.";
pub(super) const POSTGRESQL_REQUERIDO: &str =
    "El mantenimiento nativo requiere la conexión PostgreSQL de Aitrol.";

#[derive(Clone, Copy, Default)]
pub(crate) struct Configuracion {
    pub(super) web: bool,
    git: bool,
}

impl Configuracion {
    pub(crate) fn leer(proyecto: &Path) -> Self {
        let entorno: HashMap<_, _> = dotenvy::from_path_iter(proyecto.join(".env"))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|(clave, _)| {
                matches!(
                    clave.as_str(),
                    "APP_ENV" | "AITROL_MANTENIMIENTO_WEB" | "AITROL_MANTENIMIENTO_GIT"
                )
            })
            .collect();
        Self::desde(|clave| {
            std::env::var(clave)
                .ok()
                .or_else(|| entorno.get(clave).cloned())
        })
    }

    pub(crate) fn desde(valor: impl Fn(&str) -> Option<String>) -> Self {
        let bandera = |valor: &str| {
            matches!(
                valor.trim().to_ascii_lowercase().as_str(),
                "true" | "(true)" | "1"
            )
        };
        let web = valor("AITROL_MANTENIMIENTO_WEB").map_or_else(
            || valor("APP_ENV").as_deref() == Some("local"),
            |valor| bandera(&valor),
        );
        let git = valor("AITROL_MANTENIMIENTO_GIT").is_some_and(|valor| bandera(&valor));
        Self { web, git }
    }

    pub(super) fn permite(self, accion: &Accion) -> bool {
        self.web && (accion.clave != "git" || self.git)
    }
}

pub(super) struct Accion {
    pub(super) clave: &'static str,
    titulo: &'static str,
    descripcion: &'static str,
    icono: &'static str,
    confirmar: bool,
}

const ACCIONES: &[Accion] = &[
    Accion {
        clave: "git",
        titulo: "Actualizar código desde Git",
        descripcion: "Descarga la revisión autorizada para que el actualizador de Rust compile, compruebe el esquema y publique el nuevo binario.",
        icono: "bi-git",
        confirmar: true,
    },
    Accion {
        clave: "estadisticas",
        titulo: "Actualizar estadísticas de PostgreSQL",
        descripcion: "Actualiza las estadísticas de las tablas de Aitrol para optimizar las consultas.",
        icono: "bi-lightning-charge",
        confirmar: false,
    },
    Accion {
        clave: "migrar",
        titulo: "Aplicar migraciones",
        descripcion: "Aplica las migraciones pendientes en PostgreSQL y conserva los nombres físicos del esquema.",
        icono: "bi-database-up",
        confirmar: true,
    },
];

pub(super) fn accion(clave: &str) -> Option<&'static Accion> {
    ACCIONES.iter().find(|accion| accion.clave == clave)
}

struct Registro {
    estado: String,
    detalle: String,
    inicio: Option<String>,
    fin: Option<String>,
}

#[derive(Default)]
pub(super) struct Cola {
    pub(super) tabla: bool,
    postgresql: bool,
    pub(super) ocupado: bool,
    estados: HashMap<String, Registro>,
}

pub(super) fn disponible(db: &mut Conexion) -> mysql::Result<bool> {
    existe(db, TABLA, None)
}

fn vencer(db: &mut Conexion) -> mysql::Result<()> {
    let ahora = marca(db);
    let pendiente = db.sql(
        "UTC_TIMESTAMP() - INTERVAL 2 MINUTE",
        "(CURRENT_TIMESTAMP AT TIME ZONE 'UTC') - INTERVAL '2 minutes'",
    );
    let ejecutando = db.sql(
        "UTC_TIMESTAMP() - INTERVAL 20 MINUTE",
        "(CURRENT_TIMESTAMP AT TIME ZONE 'UTC') - INTERVAL '20 minutes'",
    );
    db.exec_drop(&format!("UPDATE ejecuciones_mantenimiento
        SET detalle=CASE estado WHEN 'pendiente' THEN ? ELSE ? END,
            estado='fallido', bloqueo=NULL, finalizado_at={ahora}, updated_at={ahora}
        WHERE bloqueo=1 AND ((estado='pendiente' AND created_at < {pendiente})
            OR (estado='ejecutando' AND iniciado_at < {ejecutando}))"),
        ("El servicio no recogió la solicitud. Revisa aitrol-mantenimiento.timer.",
         "El servicio de mantenimiento superó el tiempo de espera. Revisa su registro antes de reintentar."))
}

pub(super) struct Solicitud {
    pub(super) id: u64,
    pub(super) accion: String,
    pub(super) usuario: Option<u64>,
}

pub(super) fn tomar(db: &mut Conexion) -> mysql::Result<Option<Solicitud>> {
    vencer(db)?;
    let ahora = marca(db);
    let fila: Option<(u64, String, Option<u64>)> = db.exec_first(format!(
        "UPDATE ejecuciones_mantenimiento SET estado='ejecutando', iniciado_at={ahora}, updated_at={ahora}
        WHERE bloqueo=1 AND estado='pendiente' RETURNING id,accion,id_usuario"), ())?;
    Ok(fila.map(|(id, accion, usuario)| Solicitud {
        id,
        accion,
        usuario,
    }))
}

pub(super) fn finalizar(
    db: &mut Conexion,
    id: u64,
    correcto: bool,
    detalle: &str,
) -> mysql::Result<bool> {
    let ahora = marca(db);
    let estado = if correcto { "correcto" } else { "fallido" };
    let detalle: String = detalle.chars().take(250).collect();
    Ok(db.exec_first::<u64, _>(format!("UPDATE ejecuciones_mantenimiento SET estado=?, bloqueo=NULL,
        detalle=?, finalizado_at={ahora}, updated_at={ahora} WHERE id=? AND estado='ejecutando' AND bloqueo=1 RETURNING id"),
        (estado, detalle, id))? == Some(id))
}

pub(super) fn leer(db: &mut Conexion) -> mysql::Result<Cola> {
    if !disponible(db)? {
        return Ok(Cola::default());
    }
    vencer(db)?;
    let inicio = db.sql("CAST(e.iniciado_at AS CHAR)", "CAST(e.iniciado_at AS TEXT)");
    let fin = db.sql(
        "CAST(e.finalizado_at AS CHAR)",
        "CAST(e.finalizado_at AS TEXT)",
    );
    let filas = db.exec::<(String, String, String, Option<String>, Option<String>, bool), _>(
        format!(
            "SELECT e.accion,e.estado,e.detalle,{inicio},{fin},COALESCE(e.bloqueo=1,FALSE)
        FROM ejecuciones_mantenimiento e JOIN (
            SELECT MAX(id) AS id FROM ejecuciones_mantenimiento GROUP BY accion
        ) ultimas ON ultimas.id=e.id"
        ),
        (),
    )?;
    let mut cola = Cola {
        tabla: true,
        postgresql: !matches!(db, Conexion::Maria(_)),
        ..Cola::default()
    };
    for (accion, estado, detalle, inicio, fin, bloqueada) in filas {
        cola.ocupado |= bloqueada;
        cola.estados.insert(
            accion,
            Registro {
                estado,
                detalle,
                inicio,
                fin,
            },
        );
    }
    Ok(cola)
}

pub(super) fn registrar(
    db: &mut Conexion,
    accion: &Accion,
    usuario: u64,
) -> mysql::Result<Option<u64>> {
    encolar(db, accion.clave, usuario)
}

pub(super) fn reiniciar(db: &mut Conexion, usuario: u64) -> mysql::Result<Option<u64>> {
    encolar(db, "reiniciar", usuario)
}

fn encolar(db: &mut Conexion, clave: &str, usuario: u64) -> mysql::Result<Option<u64>> {
    vencer(db)?;
    let ahora = marca(db);
    let sql = format!(
        "INSERT INTO ejecuciones_mantenimiento
        (accion,id_usuario,estado,bloqueo,detalle,created_at,updated_at)
        VALUES (?,?,'pendiente',1,?,{ahora},{ahora})"
    );
    let valores = (
        clave,
        usuario,
        "En espera del servicio de mantenimiento del servidor.",
    );
    if let Conexion::Maria(maria) = db {
        match maria.exec_drop(&sql, valores) {
            Ok(()) => Ok(Some(maria.last_insert_id())),
            Err(mysql::Error::MySqlError(error)) if error.code == 1062 => Ok(None),
            Err(error) => Err(error),
        }
    } else {
        db.exec_first(
            format!("{sql} ON CONFLICT (bloqueo) DO NOTHING RETURNING id"),
            valores,
        )
    }
}

impl Cola {
    pub(super) fn json(&self) -> Value {
        let estados: Map<String, Value> = self
            .estados
            .iter()
            .map(|(clave, fila)| {
                (
                    clave.clone(),
                    json!({
                        "accion": clave, "estado": fila.estado, "detalle": fila.detalle,
                        "iniciado_at": fila.inicio, "finalizado_at": fila.fin,
                    }),
                )
            })
            .collect();
        json!({"ocupado": self.ocupado, "estados": estados})
    }

    pub(super) fn vista(
        &self,
        configuracion: Configuracion,
        aviso: Option<&str>,
        ruta: &str,
        estado: &str,
    ) -> String {
        let mut html = format!(
            r#"<section class="mb-4" aria-labelledby="mantenimiento-nativo-titulo" data-mantenimiento data-estado-url="{estado}?cola=1">
            <h2 id="mantenimiento-nativo-titulo" class="h5 mb-3">Actualización y mantenimiento de Aitrol</h2>
            <p class="alert alert-warning" role="status" data-mantenimiento-conexion hidden></p>
            <div class="alert alert-danger" role="alert" data-mantenimiento-error hidden></div>"#
        );
        if let Some((tipo, mensaje)) = match aviso {
            Some("solicitada") => Some(("info", "Solicitud de mantenimiento enviada.")),
            Some("ocupado") => Some(("warning", "Ya hay una acción de mantenimiento en curso.")),
            Some("deshabilitada") => {
                Some(("warning", "Esta acción está deshabilitada en el servidor."))
            }
            Some("sin-tabla") => Some(("warning", SIN_TABLA)),
            Some("postgresql-requerido") => Some(("warning", POSTGRESQL_REQUERIDO)),
            _ => None,
        } {
            write!(
                html,
                r#"<p class="alert alert-{tipo}" role="status">{mensaje}</p>"#
            )
            .unwrap();
        }
        if !self.tabla {
            write!(html, r#"<p class="alert alert-secondary">{SIN_TABLA}</p>"#).unwrap();
        } else if !configuracion.web {
            html.push_str(r#"<p class="alert alert-secondary">Las acciones de mantenimiento se habilitan mediante <code>AITROL_MANTENIMIENTO_WEB=true</code>.</p>"#);
        } else if !configuracion.git {
            html.push_str(r#"<p class="alert alert-secondary">Git se habilita mediante <code>AITROL_MANTENIMIENTO_GIT=true</code>.</p>"#);
        }
        if self.tabla
            && configuracion.web
            && !self.postgresql
            && aviso != Some("postgresql-requerido")
        {
            write!(
                html,
                r#"<p class="alert alert-warning">{POSTGRESQL_REQUERIDO}</p>"#
            )
            .unwrap();
        }
        html.push_str(r#"<div class="row g-3">"#);
        for accion in ACCIONES {
            let registro = self.estados.get(accion.clave);
            let (etiqueta, color) = match registro.map(|fila| fila.estado.as_str()) {
                Some("pendiente") => ("Pendiente", "secondary"),
                Some("ejecutando") => ("En ejecución", "primary"),
                Some("correcto") => ("Completado", "success"),
                Some("fallido") => ("Fallido", "danger"),
                _ => ("Sin ejecutar", "secondary"),
            };
            let disponible = self.tabla && self.postgresql && configuracion.permite(accion);
            let deshabilitar = if disponible && !self.ocupado {
                ""
            } else {
                " disabled"
            };
            let confirmacion = if accion.confirmar {
                format!(
                    r#" data-accion-confirmar="{} Se aplicará al servidor que estás usando.""#,
                    e(accion.descripcion)
                )
            } else {
                String::new()
            };
            write!(html, r#"<div class="col-12 col-md-6 col-xl-4">
                <section class="card h-100" data-mantenimiento-accion="{}" data-disponible="{}">
                <div class="card-body"><div class="d-flex flex-wrap justify-content-between align-items-start gap-2 mb-2">
                <h3 class="h6 mb-0"><i class="bi {} me-2 text-primary" aria-hidden="true"></i>{}</h3>
                <span class="badge text-bg-{color}" data-mantenimiento-estado>{etiqueta}</span></div>
                <p class="text-body-secondary mb-2">{}</p>
                <div class="small" role="status"><div data-mantenimiento-detalle>{}</div>
                <time class="text-body-secondary" data-mantenimiento-fecha>{}</time></div></div>
                <div class="card-footer"><form action="{ruta}/{}" method="post" data-mantenimiento-form{confirmacion}>
                <button class="btn btn-sm btn-outline-primary" aria-label="{}" type="submit"{deshabilitar}>Ejecutar</button>
                </form></div></section></div>"#,
                accion.clave, u8::from(disponible), accion.icono, accion.titulo, accion.descripcion,
                e(registro.map_or("", |fila| fila.detalle.as_str())),
                e(registro.and_then(|fila| fila.fin.as_deref().or(fila.inicio.as_deref())).unwrap_or("")),
                accion.clave, accion.titulo,
            ).unwrap();
        }
        html.push_str("</div></section>");
        html
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn git_conserva_su_bandera_independiente() {
        let configuracion = Configuracion::desde(|clave| match clave {
            "APP_ENV" => Some("local".into()),
            _ => None,
        });
        assert!(configuracion.permite(accion("estadisticas").unwrap()));
        assert!(!configuracion.permite(accion("git").unwrap()));
        assert!(accion("reiniciar").is_none());
        assert!(accion("cache:clear").is_none());
        assert!(accion("vistas").is_none());
    }

    #[test]
    fn la_vista_conserva_el_estado_y_escapa_la_salida_del_trabajador() {
        let cola = Cola {
            tabla: true,
            postgresql: true,
            ocupado: true,
            estados: HashMap::from([(
                "estadisticas".into(),
                Registro {
                    estado: "ejecutando".into(),
                    detalle: "<detalle>".into(),
                    inicio: None,
                    fin: None,
                },
            )]),
        };
        let configuracion = Configuracion {
            web: true,
            git: true,
        };
        let html = cola.vista(
            configuracion,
            None,
            "/mantenimiento",
            "/mantenimiento/estado",
        );
        assert!(
            html.contains("/mantenimiento/git") && html.contains("/mantenimiento/estadisticas")
        );
        assert!(html.contains("En ejecución") && html.contains("&lt;detalle&gt;"));
        assert_eq!(html.matches(" disabled>").count(), ACCIONES.len());
        assert_eq!(
            cola.json()["estados"]["estadisticas"]["detalle"],
            "<detalle>"
        );
    }

    #[test]
    fn mantenimiento_nativo_requiere_postgresql() {
        let cola = Cola {
            tabla: true,
            ..Cola::default()
        };
        let html = cola.vista(
            Configuracion {
                web: true,
                git: true,
            },
            None,
            "/mantenimiento",
            "/estado",
        );
        assert!(html.contains(POSTGRESQL_REQUERIDO));
        assert!(html.contains(r#"data-mantenimiento-accion="migrar" data-disponible="0""#));
        assert!(html.contains(r#"data-mantenimiento-accion="git" data-disponible="0""#));
        assert!(html.contains(r#"data-mantenimiento-accion="estadisticas" data-disponible="0""#));
    }
}
