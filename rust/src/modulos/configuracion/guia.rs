use std::fmt::Write;

use crate::{
    modulos::{
        comercial::venta,
        panel::{Cabecera, infraestructura::Cuenta},
    },
    persistencia::{Conexion, Consulta},
    vista_acceso::escapar,
};

use super::{empresas::RUTA_FISCAL, sucursales::RUTA_SUCURSALES};

pub(super) fn edita_iva(cuenta: &Cuenta) -> bool {
    cuenta.permiso("empresas", "leer")
        && cuenta.permiso("empresas", "actualizar")
        && (!cuenta.plan_restringido()
            || cuenta.permiso("configuracion.empresas.parametros", "leer"))
}

struct Aviso {
    tema: &'static str,
    titulo: &'static str,
    ayuda: &'static str,
    enlace: Option<(&'static str, &'static str, &'static str)>,
}

// La guía es informativa. No modifica los requisitos de activación ni los datos de la empresa.
pub(crate) fn pendientes(
    db: &mut Conexion,
    cuenta: &Cuenta,
    cabecera: &Cabecera,
    hoy: &str,
    retorno: &str,
) -> String {
    let Some(empresa) = cuenta.empresa else {
        return String::new();
    };
    let admin = cuenta.usuario.administrador;
    let mut avisos = Vec::new();
    if cabecera.sucursales.is_empty() {
        let crear = admin && cuenta.permiso("configuracion.sucursales.index", "escribir");
        avisos.push(Aviso {
            tema: "sucursales",
            titulo: "Falta tu primera sucursal",
            ayuda: if crear {
                "Pulsa «Nueva sucursal». Escribe un código interno y el nombre de tu matriz, guarda y selecciona esa sucursal para trabajar."
            } else {
                "Pide al administrador que registre la matriz con su código y nombre. Después podrás elegirla para trabajar."
            },
            enlace: crear.then_some((RUTA_SUCURSALES, "configuracion.sucursales.index", "Abrir sucursales")),
        });
    } else if cabecera.sucursal.is_none() {
        avisos.push(Aviso {
            tema: "sucursales",
            titulo: "Elige una sucursal",
            ayuda: "Ya hay sucursales registradas. Elige la que vas a usar en el selector de la barra superior.",
            enlace: None,
        });
    }

    // Un período cerrado requiere una revisión de contabilidad. No se debe crear otro encima.
    let periodo = db.exec_first::<bool, _>(
        "SELECT cerrado_at IS NULL FROM co_periodos WHERE id_empresa = ? AND desde <= ? AND hasta >= ?
         ORDER BY CASE WHEN cerrado_at IS NULL THEN 0 ELSE 1 END LIMIT 1",
        (empresa.id, hoy, hoy),
    );
    match periodo {
        Ok(None) => {
            let crear = admin && cuenta.permiso("contabilidad.periodos.index", "escribir");
            avisos.push(Aviso {
                tema: "periodos",
                titulo: "Falta un período contable para hoy",
                ayuda: if crear {
                    "Escribe el nombre del período. En «Desde» y «Hasta» indica las fechas que cubren hoy, sin cruzarlas con otro período. Revisa y guarda."
                } else {
                    "Pide al administrador que registre un período contable con fecha de inicio y fin que incluya hoy."
                },
                enlace: crear.then_some(("/configuracion/importaciones/periodos", "configuracion.importaciones.periodos", "Configurar período")),
            });
        }
        Ok(Some(false)) => avisos.push(Aviso {
            tema: "periodos",
            titulo: "El período de hoy está cerrado",
            ayuda: "Pide a contabilidad que revise el cierre antes de registrar operaciones. Evita crear un período con las mismas fechas.",
            enlace: None,
        }),
        Ok(Some(true)) => {}
        Err(_) => avisos.push(aviso_consulta("periodos", "No pude comprobar el período contable")),
    }

    match venta::tarifas(db, empresa.id, hoy) {
        Ok(tarifas) => {
            let generales = tarifas
                .keys()
                .filter(|&&codigo| venta::iva_general(codigo))
                .count();
            if generales == 0 {
                let editar = edita_iva(cuenta);
                avisos.push(Aviso {
                    tema: "iva",
                    titulo: "No encuentro una tarifa general de IVA vigente",
                    ayuda: if editar {
                        "Si vendes productos con IVA general, revisa las tarifas activas. Si falta, pulsa «Nueva tarifa», elige IVA y Porcentaje, completa el código, la descripción, la tarifa y «Vigente desde» con los datos que confirme tu contador. Guarda y vuelve a revisar."
                    } else {
                        "Si trabajas con IVA general, pide al administrador que compruebe en Parámetros fiscales el código, el porcentaje y la vigencia para esta empresa."
                    },
                    enlace: editar.then_some((RUTA_FISCAL, "configuracion.empresas.parametros", "Revisar tarifas de IVA")),
                });
            } else if generales > 1 {
                avisos.push(Aviso {
                    tema: "iva",
                    titulo: "Hay varias tarifas generales de IVA",
                    ayuda: "Al importar productos, indica el porcentaje o el código del SRI de cada producto. Con solo «Sí» no se puede elegir una tarifa.",
                    enlace: None,
                });
            }
        }
        Err(_) => avisos.push(aviso_consulta(
            "iva",
            "No pude comprobar las tarifas de IVA",
        )),
    }
    resumen(&avisos, retorno)
}

fn aviso_consulta(tema: &'static str, titulo: &'static str) -> Aviso {
    Aviso {
        tema,
        titulo,
        ayuda: "Actualiza la revisión. Si el aviso continúa, comunícalo a soporte antes de crear registros.",
        enlace: None,
    }
}

fn resumen(avisos: &[Aviso], retorno: &str) -> String {
    if avisos.is_empty() {
        return String::new();
    }
    let mut html = format!(
        r#"<details class="card mx-3 mt-3 p-3" data-faustito-pendientes>
        <summary class="fw-semibold"><i class="bi bi-list-check me-2" aria-hidden="true"></i>Revisar configuración de la empresa ({})</summary>
        <ul class="list-unstyled mb-2">"#,
        avisos.len()
    );
    for Aviso {
        tema,
        titulo,
        ayuda,
        enlace,
    } in avisos
    {
        write!(html, r#"<li class="mt-3" data-faustito-tema="{tema}"><strong>{titulo}</strong><p class="mb-1">{ayuda}</p>"#).unwrap();
        if let Some((url, clave, nombre)) = enlace {
            write!(html, r#"<a class="btn btn-sm btn-outline-primary" href="{url}" data-workspace-link="{clave}" data-workspace-label="{nombre}" data-workspace-forward>{nombre}</a>"#).unwrap();
        }
        html.push_str("</li>");
    }
    write!(html, r#"</ul><a href="{}" class="small" data-faustito-actualizar>Actualizar revisión</a></details>"#, escapar(retorno)).unwrap();
    html
}
