use crate::{
    modulos::panel::{Opcion, infraestructura, ruta_nativa},
    persistencia::Consulta,
};

use super::planes::Condiciones;

pub(crate) const CUPO_USUARIOS: &str = "Alcanzaste el cupo de usuarios activos del plan. Desactiva un usuario o consulta un plan con más cupos en Mis empresas y planes.";
const CUPO_DOCUMENTOS: &str = "Alcanzaste el cupo mensual de documentos electrónicos del plan. Puedes consultar los documentos existentes. El cupo se renueva el primer día del próximo mes, a la hora de Ecuador.";

pub(crate) struct Prueba {
    pago: u64,
    pub(crate) hasta: String,
    condiciones: Condiciones,
}

pub(crate) fn activa(db: &mut impl Consulta, empresa: u64) -> mysql::Result<Option<Prueba>> {
    if !crate::modulos::panel::infraestructura::existe(db, "saas_pagos", Some("prueba_hasta"))? {
        return Ok(None);
    }
    Ok(db.exec_first::<(u64, String, Option<String>, Option<String>), _>(
        "SELECT p.id,TO_CHAR(TO_TIMESTAMP(p.prueba_hasta) AT TIME ZONE 'America/Guayaquil','DD/MM/YYYY HH24:MI'),p.condiciones_plan,plan.condiciones_plan
         FROM saas_empresas s JOIN saas_pagos p ON p.id_saas_empresa=s.id LEFT JOIN saas_planes plan ON plan.codigo=p.plan
         WHERE s.id_empresa=? AND (s.vence_el IS NULL OR s.vence_el<=CAST(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil' AS DATE))
         AND p.modo='transfer' AND p.estado='transferencia' AND p.prueba_hasta>EXTRACT(EPOCH FROM CURRENT_TIMESTAMP)
         ORDER BY p.id DESC LIMIT 1",
        (empresa,),
    )?.map(|(pago, hasta, condiciones, plan)| Prueba {
        pago, hasta, condiciones: Condiciones::leer(condiciones.as_deref()).con_modulos_del_catalogo(plan.as_deref()),
    }))
}

pub(crate) fn puede_habilitar_usuario(db: &mut impl Consulta, empresa: u64) -> mysql::Result<bool> {
    let limite = match activa(db, empresa)? {
        Some(prueba) => prueba.condiciones.usuarios,
        None => super::datos::condiciones_pagadas(db, empresa)?.and_then(|plan| plan.usuarios),
    };
    let Some(limite) = limite else {
        return Ok(true);
    };
    let activos = db
        .exec_first::<u64, _>(
            "SELECT COUNT(*) FROM users WHERE id_empresa=? AND activo",
            (empresa,),
        )?
        .unwrap_or(0);
    Ok(activos < u64::from(limite))
}

pub(crate) fn reservar_documento(
    db: &mut impl Consulta,
    empresa: u64,
    clave: &str,
) -> mysql::Result<Result<(), &'static str>> {
    if !infraestructura::existe(db, "saas_empresas", None)? || db.exec_first::<u64, _>(
        "SELECT id FROM saas_empresas WHERE id_empresa=? FOR UPDATE",
        (empresa,),
    )?.is_none() {
        return Ok(Ok(()));
    }
    let Some(prueba) = activa(db, empresa)? else {
        return reservar_documento_pagado(db, empresa, clave);
    };
    if clave.as_bytes().get(23) != Some(&b'1') {
        return Ok(Err(
            "Durante el acceso temporal solo puedes enviar comprobantes al SRI en ambiente de pruebas.",
        ));
    }
    let Some(limite) = prueba.condiciones.documentos else {
        return Ok(Ok(()));
    };
    db.exec_first::<u64, _>(
        "SELECT id FROM saas_pagos WHERE id=? FOR UPDATE",
        (prueba.pago,),
    )?;
    if db.exec_first::<bool, _>(
        "SELECT EXISTS(SELECT 1 FROM saas_prueba_documentos WHERE id_pago=? AND clave_acceso=?)",
        (prueba.pago, clave),
    )?.unwrap_or(false) {
        return Ok(Ok(()));
    }
    let usados = db
        .exec_first::<u64, _>(
            "SELECT COUNT(*) FROM saas_prueba_documentos WHERE id_pago=?",
            (prueba.pago,),
        )?
        .unwrap_or(0);
    if usados >= u64::from(limite) {
        return Ok(Err(
            "Alcanzaste el cupo de documentos electrónicos del plan durante la prueba.",
        ));
    }
    db.exec_drop(
        "INSERT INTO saas_prueba_documentos (id_pago,clave_acceso) VALUES (?,?)",
        (prueba.pago, clave),
    )?;
    Ok(Ok(()))
}

fn reservar_documento_pagado(
    db: &mut impl Consulta,
    empresa: u64,
    clave: &str,
) -> mysql::Result<Result<(), &'static str>> {
    let Some(plan) = super::datos::condiciones_pagadas(db, empresa)? else {
        return Ok(Err("El acceso de la empresa está pausado. Consulta el estado de tu suscripción en Mis empresas y planes."));
    };
    if clave.as_bytes().get(23) != Some(&b'2') {
        return Ok(Ok(()));
    }
    if db.exec_first::<bool, _>(
        "SELECT EXISTS(SELECT 1 FROM saas_emisiones WHERE id_empresa=? AND clave_acceso=?)",
        (empresa, clave),
    )?.unwrap_or(false) {
        return Ok(Ok(()));
    }
    let mes_actual = "CAST(DATE_TRUNC('month', CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil') AS DATE)";
    if let Some(limite) = plan.documentos {
        let emitidos = db.exec_first::<u64, _>(
            format!("SELECT COUNT(*) FROM saas_emisiones WHERE id_empresa=? AND mes={mes_actual}"),
            (empresa,),
        )?.unwrap_or(0);
        if emitidos >= u64::from(limite) {
            return Ok(Err(CUPO_DOCUMENTOS));
        }
    }
    db.exec_drop(
        &format!("INSERT INTO saas_emisiones (id_empresa,clave_acceso,mes) VALUES (?,?,{mes_actual})"),
        (empresa, clave),
    )?;
    Ok(Ok(()))
}

pub(crate) struct Alcance {
    pub(crate) seleccion: Vec<(u64, String)>,
    pub(crate) catalogo: Vec<Opcion>,
    permitidas: Vec<(&'static str, bool)>,
}

impl Prueba {
    pub(super) fn modulos(self) -> Option<Vec<(u64, String)>> {
        self.condiciones.opciones
    }

}

impl Alcance {
    pub(crate) fn vigente(db: &mut impl Consulta, empresa: u64) -> mysql::Result<Option<Self>> {
        let Some(seleccion) = super::datos::modulos_vigentes(db, empresa)? else {
            return Ok(None);
        };
        let catalogo = infraestructura::catalogo_menu(db)?;
        Ok(Some(Self::desde_catalogo(catalogo, seleccion)))
    }

    fn desde_catalogo(catalogo: Vec<Opcion>, seleccion: Vec<(u64, String)>) -> Self {
        let padres = infraestructura::padres_menu(&catalogo);
        let elegidas = seleccion.iter().map(|(id, _)| *id).collect();
        let permitidas = catalogo.iter().filter_map(|opcion| {
            let ruta = ruta_nativa(opcion.ruta.as_deref()?)?;
            (ruta != "/").then(|| (
                ruta,
                infraestructura::incluida_en_plan(Some(opcion.id), &padres, &elegidas),
            ))
        }).collect();
        Self { seleccion, catalogo, permitidas }
    }

    pub(crate) fn permite(&self, ruta: &str) -> bool {
        let ruta = ruta.split('?').next().unwrap_or(ruta);
        // El selector compartido pertenece al documento que lo solicita (GET y POST).
        let ruta = if let Some(clave) = ruta.strip_prefix("/comercial/terceros/") {
            let Some(destino) = crate::modulos::comercial::ruta_selector_tercero(clave) else {
                return false;
            };
            destino
        } else {
            match ruta {
                "/personas/formularios/clientes" => "/clientes",
                "/personas/formularios/proveedores" => "/proveedores",
                _ => ruta,
            }
        };
        if matches!(
            ruta,
            "/" | "/contexto"
                | "/configuraciones/contexto-operativo"
                | "/cuenta/foto"
                | "/auditoria/navegacion"
                | "/asistente/vicky"
                | "/asistente/vicky/valoracion"
                | "/asistente/vicky/correo"
                | "/panel/preferencias"
                | "/dashboard/preferencias"
                | "/menu/preferencias"
                | "/configuracion/importaciones"
                | "/configuraciones/importaciones"
                | "/configuracion/importaciones/preparar"
                | "/configuracion/importaciones/finalizar"
                | "/configuraciones/importaciones/finalizar"
        ) || ruta
            .strip_prefix("/configuracion/importaciones/")
            .and_then(crate::modulos::configuracion::Paso::desde)
            .is_some()
        {
            return true;
        }
        self.permitidas
            .iter()
            .filter(|(destino, _)| {
                ruta == *destino
                    || ruta
                        .strip_prefix(*destino)
                        .is_some_and(|resto| resto.starts_with('/'))
            })
            .max_by_key(|(destino, incluida)| (destino.len(), *incluida))
            .is_some_and(|(_, incluida)| *incluida)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_ruta_hija_expresa_prevalece_sobre_el_modulo() {
        let alcance = Alcance {
            seleccion: Vec::new(),
            catalogo: Vec::new(),
            permitidas: vec![("/clientes", true), ("/clientes/crm", false)],
        };
        assert!(alcance.permite("/clientes/7/editar"));
        assert!(alcance.permite("/configuracion/importaciones/finalizar"));
        assert!(!alcance.permite("/clientes/crm/agenda"));
        assert!(!alcance.permite("/clientess"));
    }

    #[test]
    fn el_selector_de_terceros_se_autoriza_por_documento_y_no_por_directorio() {
        let plan = Alcance {
            seleccion: Vec::new(),
            catalogo: Vec::new(),
            permitidas: vec![
                ("/clientes", false), ("/proveedores", true), ("/clientes/crm", true),
                ("/ventas/documentos", true), ("/ventas/cotizaciones", false),
                ("/compras/ordenes-compra", true), ("/inventarios/productos", true),
                ("/inventarios/wms", true), ("/proveedores/documentos/liquidaciones-de-compra", false),
            ],
        };
        for clave in ["orden-compra", "importacion", "crm", "reposicion", "pos", "ventas"] {
            assert!(plan.permite(&format!("/comercial/terceros/{clave}?q=ana")), "{clave}");
        }
        for clave in ["liquidacion", "cotizacion", "desconocido", "pos/otro"] {
            assert!(!plan.permite(&format!("/comercial/terceros/{clave}")), "{clave}");
        }
        assert!(plan.permite("/personas/formularios/proveedores"));
        assert!(!plan.permite("/personas/formularios/clientes"));
        assert!(!plan.permite("/personas/formularios/usuarios"));
    }

    #[test]
    fn cada_area_clinica_requiere_su_propia_opcion_en_el_plan() {
        let opcion = |id, ruta: &str| Opcion {
            id, ruta: Some(ruta.into()), padre: None, nombre: String::new(),
            icono: None, solo_administrador: false,
        };
        let catalogo = vec![opcion(1, "ambulatorio.index"), opcion(2, "hospitalizacion.index")];
        for (id, visible, excluida) in [(1, "/ambulatorio", "/hospital"), (2, "/hospital", "/ambulatorio")] {
            let plan = Alcance::desde_catalogo(catalogo.clone(), vec![(id, String::new())]);
            assert!(plan.permite(visible));
            assert!(plan.permite(&format!("{visible}/detalle?dato=1")));
            assert!(!plan.permite(excluida));
            assert!(!plan.permite(&format!("{excluida}/detalle")));
        }
    }
}
