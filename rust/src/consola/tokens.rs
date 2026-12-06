use std::{collections::HashSet, io};

use super::{entrada, falla_base, transaccion};
use crate::{
    credenciales::{TIPO_USUARIO, emitir_token},
    persistencia::{Conexion, Consulta},
};

const MODULOS: &[&str] = &[
    "personas",
    "clientes",
    "proveedores",
    "usuarios",
    "inventarios",
    "comercial",
    "activos-fijos",
    "caja-bancos",
    "contabilidad",
    "tributario",
];

pub(super) fn reconoce(comando: &str) -> bool {
    comando.split_once(':').is_some_and(|(modulo, accion)| {
        MODULOS.contains(&modulo) && matches!(accion, "token" | "revocar-token")
    })
}

pub(super) enum Operacion {
    Emitir {
        email: String,
        nombre: String,
        modulo: String,
        dias: u16,
        alcances: Vec<String>,
    },
    Revocar {
        email: String,
        modulo: String,
        id: u64,
    },
}

impl Operacion {
    pub(super) fn interpretar(comando: &str, argumentos: Vec<String>) -> io::Result<Self> {
        let (familia, accion) = comando
            .split_once(':')
            .filter(|_| reconoce(comando))
            .ok_or_else(|| entrada("Comando de credenciales desconocido."))?;
        let creacion = accion == "token";
        let (dias_base, dias_maximo) = match familia {
            "usuarios" => (30, 90),
            "personas" => (90, 90),
            _ => (90, 365),
        };
        let mut dias = None;
        let mut opciones = HashSet::new();
        let mut posicion = Vec::new();
        let mut argumentos = argumentos.into_iter();
        while let Some(valor) = argumentos.next() {
            if !valor.starts_with("--") {
                posicion.push(valor);
            } else if creacion && (valor == "--dias" || valor.starts_with("--dias=")) {
                let cantidad = valor
                    .strip_prefix("--dias=")
                    .map(str::to_owned)
                    .or_else(|| argumentos.next());
                let vigente = cantidad
                    .and_then(|valor| valor.parse::<u16>().ok())
                    .filter(|valor| (1..=dias_maximo).contains(valor))
                    .ok_or_else(|| {
                        entrada(&format!("La vigencia debe ser de 1 a {dias_maximo} días."))
                    })?;
                if dias.replace(vigente).is_some() {
                    return Err(entrada("Indica la vigencia una sola vez."));
                }
            } else if !creacion || !opciones.insert(valor) {
                return Err(entrada("Hay opciones inválidas o repetidas."));
            }
        }
        let mut posicion = posicion.into_iter();
        let modulo = if familia == "comercial" {
            posicion
                .next()
                .filter(|valor| matches!(valor.as_str(), "ventas" | "compras"))
                .ok_or_else(|| entrada("Indica ventas o compras."))?
        } else {
            familia.into()
        };
        let email = posicion
            .next()
            .filter(|valor| !valor.trim().is_empty() && !valor.chars().any(char::is_control))
            .ok_or_else(|| entrada("Indica el correo del usuario."))?;
        let valor = posicion
            .next()
            .filter(|valor| !valor.trim().is_empty() && !valor.chars().any(char::is_control))
            .ok_or_else(|| {
                entrada(if creacion {
                    "Indica el nombre de la credencial."
                } else {
                    "Indica el ID de la credencial."
                })
            })?;
        if posicion.next().is_some() {
            return Err(entrada("Hay argumentos adicionales."));
        }
        if !creacion {
            let id = valor
                .parse::<u64>()
                .ok()
                .filter(|&id| (1..=i64::MAX as u64).contains(&id))
                .ok_or_else(|| entrada("El ID de la credencial debe ser un entero positivo."))?;
            return Ok(Self::Revocar { email, modulo, id });
        }

        let mut alcances = vec![format!("{modulo}:leer")];
        for (opcion, permiso, permitido) in [
            ("--escritura", "escribir", modulo != "personas"),
            ("--eliminacion", "eliminar", modulo == "proveedores"),
            ("--pagos", "pagar", modulo == "proveedores"),
            ("--cobros", "cobrar", modulo == "ventas"),
            ("--aprobaciones", "aprobar", modulo == "compras"),
            (
                "--configurar-aprobaciones",
                "configurar-aprobaciones",
                modulo == "compras",
            ),
            ("--presupuestos", "presupuestar", modulo == "compras"),
        ] {
            if permitido && opciones.remove(opcion) {
                alcances.push(format!("{modulo}:{permiso}"));
            }
        }
        if !opciones.is_empty() {
            return Err(entrada("Las opciones indicadas no corresponden al módulo."));
        }
        Ok(Self::Emitir {
            email,
            nombre: valor,
            modulo,
            dias: dias.unwrap_or(dias_base),
            alcances,
        })
    }

    pub(super) fn ejecutar(self, db: &mut Conexion) -> io::Result<String> {
        match self {
            Self::Emitir {
                email,
                nombre,
                modulo,
                dias,
                alcances,
            } => transaccion(db, |db| {
                let usuario: Option<(u64, Option<u64>, bool, bool, bool)> = db.exec_first(
                        "SELECT id,id_empresa,activo,is_admin,is_admin_global FROM users WHERE email=? FOR UPDATE",
                        (email,),
                    ).map_err(|_| falla_base())?;
                let (usuario, empresa, activo, admin, global) =
                    usuario.ok_or_else(|| entrada("No se encontró una cuenta con ese correo."))?;
                let autorizado = match modulo.as_str() {
                    "clientes" | "proveedores" => true,
                    "personas" => empresa.is_some() && activo && admin && global,
                    "usuarios" => admin,
                    _ => empresa.is_some(),
                };
                if !autorizado {
                    return Err(entrada(
                        "El usuario no reúne los requisitos de credenciales para ese módulo.",
                    ));
                }
                emitir_token(db, usuario, empresa, &nombre, &alcances, dias)
                    .map_err(|_| falla_base())
            }),
            Self::Revocar { email, modulo, id } => transaccion(db, |db| {
                let token: Option<Option<String>> = db
                    .exec_first::<(Option<String>, u64), _>(
                        "SELECT t.abilities,t.tokenable_id FROM personal_access_tokens t
                         JOIN users u ON u.id=t.tokenable_id
                         WHERE t.id=? AND t.tokenable_type=? AND u.email=? FOR UPDATE",
                        (id, TIPO_USUARIO, email),
                    )
                    .map_err(|_| falla_base())?
                    .map(|(alcances, _)| alcances);
                let permiso = format!("{modulo}:leer");
                let valida = token
                    .flatten()
                    .as_deref()
                    .and_then(|datos| serde_json::from_str::<Vec<String>>(datos).ok())
                    .is_some_and(|alcances| {
                        alcances.contains(&permiso) && (modulo != "personas" || alcances.len() == 1)
                    });
                if !valida {
                    return Err(entrada(
                        "No se encontró la credencial de ese módulo para ese usuario.",
                    ));
                }
                db.exec_drop("DELETE FROM personal_access_tokens WHERE id=?", (id,))
                    .map_err(|_| falla_base())?;
                Ok("Credencial revocada.".into())
            }),
        }
    }
}
