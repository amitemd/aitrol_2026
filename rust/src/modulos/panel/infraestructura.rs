use std::collections::{HashMap, HashSet};

use crate::persistencia::Consulta;
use crate::modulos::saas::prueba::Alcance;
use aitrol::accesos::{
    ContextoAutorizado, Credencial, Empresa, OrigenPermiso, ReglaPermiso, UsuarioAutenticado,
};
use serde_json::{Value, json};

use super::{
    aplicacion,
    dominio::{Acceso, Cabecera, Datos, Indicador, Opcion, Producto, Sucursal},
};

pub struct Cuenta {
    pub usuario: UsuarioAutenticado,
    pub empresa: Option<Empresa>,
    pub nombre: String,
    pub correo: String,
    pub foto: Option<String>,
    nombre_empresa: Option<String>,
    global: bool,
    titular: u64,
    plan: Option<Alcance>,
    sistemas: bool,
    reglas: Vec<(String, String, bool, bool)>,
}

pub(crate) fn catalogo_menu(db: &mut impl Consulta) -> mysql::Result<Vec<Opcion>> {
    Ok(db.exec::<(u64, Option<u64>, String, Option<String>, Option<String>, bool), _>(
        "SELECT id, padre_id, nombre, ruta, icono, solo_administrador FROM menu WHERE activo ORDER BY orden, id",
        (),
    )?.into_iter().map(|(id, padre, nombre, ruta, icono, solo_administrador)| {
        Opcion { id, padre, nombre, ruta, icono, solo_administrador }
    }).collect())
}

pub(crate) fn padres_menu(opciones: &[Opcion]) -> HashMap<u64, Option<u64>> {
    opciones.iter().map(|opcion| (opcion.id, opcion.padre)).collect()
}

pub(crate) fn incluida_en_plan(
    inicio: Option<u64>,
    padres: &HashMap<u64, Option<u64>>,
    elegidas: &HashSet<u64>,
) -> bool {
    std::iter::successors(inicio, |id| padres.get(id).copied().flatten())
        .take(padres.len())
        .any(|id| elegidas.contains(&id))
}

pub(crate) fn filtrar_menu_por_plan(
    opciones: &mut Vec<Opcion>,
    padres_catalogo: &HashMap<u64, Option<u64>>,
    seleccion: &[(u64, String)],
) {
    let elegidas: HashSet<u64> = seleccion.iter().map(|(id, _)| *id).collect();
    conservar_ramas(opciones, |opcion| {
        if opcion.ruta.as_deref() == Some("dashboard") {
            return true;
        }
        let inicio = if padres_catalogo.contains_key(&opcion.id) {
            Some(opcion.id)
        } else {
            opcion.padre
        };
        incluida_en_plan(inicio, padres_catalogo, &elegidas)
    });
}

fn conservar_ramas(opciones: &mut Vec<Opcion>, incluir: impl Fn(&Opcion) -> bool) {
    let padres_visibles = padres_menu(opciones);
    let mut visibles = HashSet::new();
    for opcion in opciones.iter().filter(|o| o.ruta.is_some() && incluir(o)) {
        let mut actual = Some(opcion.id);
        while let Some(id) = actual.filter(|&id| visibles.insert(id)) {
            actual = padres_visibles.get(&id).copied().flatten();
        }
    }
    opciones.retain(|opcion| visibles.contains(&opcion.id));
}

impl Cuenta {
    pub(crate) fn es_global(&self) -> bool {
        self.global && self.usuario.administrador
    }

    pub(crate) fn plan_restringido(&self) -> bool {
        self.plan.is_some()
    }

    pub fn nombre_empresa(&self) -> Option<&str> {
        self.nombre_empresa.as_deref()
    }

    pub fn sucursales(&self, db: &mut impl Consulta) -> mysql::Result<Vec<Sucursal>> {
        let Some(empresa) = self.empresa else { return Ok(Vec::new()); };
        Ok(db.exec::<(u64, String, String, Option<String>), _>(
            "SELECT id, nombre, codigo, direccion FROM erp_sucursales WHERE id_empresa = ? ORDER BY nombre, id",
            (empresa.id,),
        )?.into_iter().map(|(id, nombre, codigo, direccion)| Sucursal { id, nombre, codigo, direccion }).collect())
    }

    pub fn cargar(db: &mut impl Consulta, id: u64) -> mysql::Result<Option<Self>> {
        Self::cargar_con_estado(db, id, false)
    }

    pub(in crate::modulos) fn para_agenda(db: &mut impl Consulta, id: u64) -> mysql::Result<Option<Self>> {
        Self::cargar_con_estado(db, id, true)
    }

    fn cargar_con_estado(db: &mut impl Consulta, id: u64, asignable: bool) -> mysql::Result<Option<Self>> {
        type Fila = (
            String,
            String,
            bool,
            bool,
            Option<u64>,
            Option<u64>,
            Option<String>,
            Option<bool>,
            Option<String>,
            bool,
        );
        let fila: Option<Fila> = db.exec_first(
            "SELECT u.name, u.email, u.is_admin, u.is_admin_global, u.id_empresa, e.id, COALESCE(NULLIF(e.nombre_comercial, ''), e.razon_social),
                    e.configuracion_inicial_pendiente, u.foto,
                    EXISTS (SELECT 1 FROM rol_usuario ru JOIN roles r ON r.id = ru.id_rol AND r.id_empresa = ru.id_empresa
                            WHERE ru.id_usuario = u.id AND ru.id_empresa = e.id AND LOWER(TRIM(r.nombre)) = 'sistemas')
             FROM users u LEFT JOIN erp_empresas e ON e.id = u.id_empresa AND e.deleted_at IS NULL
             WHERE u.id = ? AND u.activo AND (NOT u.debe_cambiar_clave OR ?)",
            (id, asignable),
        )?;
        let Some((
            nombre,
            correo,
            administrador,
            global,
            id_empresa,
            id_empresa_activa,
            nombre_empresa,
            pendiente,
            foto,
            sistemas,
        )) = fila
        else {
            return Ok(None);
        };
        if let Some(id_empresa)=id_empresa_activa {
            if !(global && administrador) && !crate::modulos::saas::datos::empresa_vigente(db,id_empresa)? {return Ok(None);}
        }
        let titular=crate::modulos::saas::datos::titular_secundario(db,id)?;
        if titular.is_none() && crate::modulos::saas::datos::es_secundaria(db,id)? {return Ok(None);}
        let (titular, nombre, correo) = titular.unwrap_or((id, nombre, correo));
        let plan = match id_empresa_activa {
            Some(empresa) if !(global && administrador) => Alcance::vigente(db, empresa)?,
            _ => None,
        };
        let usuario = UsuarioAutenticado {
            id,
            id_empresa,
            administrador,
            debe_cambiar_clave: false,
        };
        let empresa = id_empresa_activa.map(|id| Empresa {
            id,
            configuracion_inicial_pendiente: pendiente.unwrap_or(true),
        });
        let mut reglas = Vec::new();
        if let Some(empresa) = empresa.filter(|_| !administrador) {
            reglas = db.exec(
                "SELECT p.opcion, p.accion, pu.permitido, TRUE FROM permiso_usuario pu
                 JOIN permisos p ON p.id = pu.id_permiso AND p.id_empresa = pu.id_empresa
                 WHERE pu.id_usuario = ? AND pu.id_empresa = ?
                 UNION ALL
                 SELECT DISTINCT p.opcion, p.accion, TRUE, FALSE FROM rol_usuario ru
                 JOIN permiso_rol pr ON pr.id_rol = ru.id_rol AND pr.id_empresa = ru.id_empresa
                 JOIN permisos p ON p.id = pr.id_permiso AND p.id_empresa = pr.id_empresa
                 WHERE ru.id_usuario = ? AND ru.id_empresa = ?",
                (id, empresa.id, id, empresa.id),
            )?;
        }
        Ok(Some(Self {
            usuario,
            empresa,
            nombre,
            correo,
            foto,
            nombre_empresa,
            global,
            titular,
            plan,
            sistemas,
            reglas,
        }))
    }

    pub(crate) fn permiso(&self, opcion: &str, accion: &str) -> bool {
        if let Some(plan) = &self.plan {
            // El rol de empresa no amplía los módulos contratados.
            let area = match opcion {
                "clientes.lista" => Some("/clientes"),
                "proveedores.lista" => Some("/proveedores"),
                "hospitalizacion.cuentas" => aplicacion::ruta_nativa(opcion),
                _ if opcion.starts_with("ambulatorio.") => Some("/ambulatorio"),
                _ if opcion.starts_with("hospitalizacion.") => Some("/hospital"),
                _ => aplicacion::ruta_nativa(opcion),
            };
            if area.is_some_and(|ruta| !plan.permite(ruta)) {
                return false;
            }
        }
        self.permiso_por_rol(opcion, accion)
    }

    // Solo para asociar una persona existente dentro de una operación ya autorizada.
    // El acceso al directorio, la creación manual y la edición siguen sujetos al plan.
    pub(in crate::modulos) fn puede_vincular_persona(&self, proveedor: bool) -> bool {
        self.permiso_por_rol(if proveedor { "proveedores.lista" } else { "clientes.lista" }, "escribir")
    }

    fn permiso_por_rol(&self, opcion: &str, accion: &str) -> bool {
        if opcion == "configuracion.personas.importaciones" || opcion.starts_with("configuracion.personas.importaciones.") {
            return self.empresa.is_some() && self.es_global();
        }
        if matches!(opcion, "disenador-formularios.index" | "formularios-dinamicos.index") {
            return matches!(accion, "leer" | "escribir" | "actualizar")
                && self.empresa.is_some() && (self.es_global() || self.sistemas);
        }
        let Ok(contexto) = ContextoAutorizado::validar(
            self.usuario,
            self.empresa,
            Credencial::SesionWeb,
            None,
            "dashboard",
        ) else {
            return false;
        };
        if self.usuario.administrador {
            return true;
        }
        let reglas: Vec<_> = self
            .reglas
            .iter()
            .map(|(clave, accion, permitido, directo)| ReglaPermiso {
                id_usuario: self.usuario.id,
                id_empresa: contexto.id_empresa(),
                opcion: clave,
                accion,
                origen: if *directo {
                    OrigenPermiso::Directo
                } else {
                    OrigenPermiso::Rol
                },
                permitido: *permitido,
            })
            .collect();
        contexto.permite(opcion, accion, &reglas)
    }

    fn muestra(&self, ruta: &str) -> bool {
        if matches!(ruta, "ambulatorio.index" | "hospitalizacion.index") {
            return false;
        }
        if self
            .empresa
            .is_some_and(|e| e.configuracion_inicial_pendiente)
            && !aitrol::accesos::permite_configuracion_inicial(ruta)
        {
            return false;
        }
        match ruta {
            "dashboard" => true,
            "configuracion.mantenimiento.index" | "configuracion.personas.importaciones.index" | "contabilidad.consolidaciones.index" => {
                self.global && self.usuario.administrador
            }
            "configuracion.menu.index" | "configuracion.ubicaciones.index" => self.global,
            "configuracion.suscripciones.planes.index" | "configuracion.suscripciones.bancos.index" => self.es_global(),
            "clientes.index" => self.permiso("clientes.lista", "leer"),
            "clientes.create" => self.permiso("clientes.lista", "escribir"),
            "clientes.crm.agenda" => self.permiso("clientes.crm", "leer"),
            "clientes.crm.crear" => self.permiso("clientes.crm", "escribir"),
            "compras.acuerdos.index" => self.permiso("compras.ordenes-compra.index", "leer"),
            "compras.acuerdos.create" => self.permiso("compras.ordenes-compra.index", "leer") && self.permiso("compras.ordenes-compra.index", "escribir"),
            "compras.importaciones.index" => self.permiso("compras.ordenes-compra.index", "leer") && self.permiso("compras.documentos.index", "leer"),
            "inventarios.reposicion.index" => self.permiso("inventarios.reportes.index", "leer") && self.permiso("compras.reportes.index", "leer"),
            "proveedores.index" => self.permiso("proveedores.lista", "leer"),
            "proveedores.create" => self.permiso("proveedores.lista", "escribir"),
            "inventarios.transferencias.index" => {
                self.permiso("inventarios.movimientos.index", "leer")
            }
            "configuracion.empresas.index" => self.permiso("empresas", "leer"),
            _ => self.permiso(ruta, "leer"),
        }
    }

    pub fn cabecera(
        &self,
        db: &mut impl Consulta,
        seleccion: Option<(u64, u16)>,
        anio: u16,
    ) -> mysql::Result<Cabecera> {
        let mut menu = self.menu(db)?;
        let sucursales = self.sucursales(db)?;
        let mut ordenar_menu = false;
        if let Some(empresa) = self.empresa {
            ordenar_menu = menu.iter().filter(|opcion| opcion.padre.is_none()).count() > 1
                && !empresa.configuracion_inicial_pendiente
                && existe(db, "menu_preferencias", None)?;
            if ordenar_menu {
                let orden: Option<String> = db.exec_first(
                    "SELECT orden FROM menu_preferencias WHERE id_empresa = ? AND id_usuario = ?",
                    (empresa.id, self.usuario.id),
                )?;
                if let Some(orden) =
                    orden.and_then(|texto| serde_json::from_str::<Vec<u64>>(&texto).ok())
                {
                    aplicacion::ordenar_menu(&mut menu, &orden);
                }
            }
        }
        let (sucursal, periodo) = seleccion
            .filter(|(id, periodo)| {
                sucursales.iter().any(|s| s.id == *id) && (1900..=anio + 1).contains(periodo)
            })
            .map_or_else(
                || ((sucursales.len() == 1).then(|| sucursales[0].id), anio),
                |(id, periodo)| (Some(id), periodo),
            );
        let catalogo_formularios = crate::modulos::configuracion::formularios::CATALOGO;
        let plan_incluye_formularios = self.plan.is_none()
            || menu.iter().any(|opcion| opcion.ruta.as_deref() == Some(catalogo_formularios));
        let formularios = match self.empresa {
            Some(empresa) if !empresa.configuracion_inicial_pendiente
                && plan_incluye_formularios && self.permiso(catalogo_formularios, "leer") =>
            {
                crate::modulos::configuracion::formularios::accesos_publicados(db, empresa.id)?
            }
            _ => Vec::new(),
        };
        Ok(Cabecera {
            clave_espacio: format!("{}:{}", self.usuario.id, self.empresa.map_or(0, |e| e.id)),
            ambulatorio: self.permiso("ambulatorio.index", "leer"),
            hospitalizacion: self.permiso("hospitalizacion.index", "leer"),
            configuracion_inicial_pendiente: self.empresa.is_some_and(|e| e.configuracion_inicial_pendiente),
            nombre: self.nombre.clone(),
            correo: self.correo.clone(),
            tiene_foto: self.foto.is_some(),
            administrador: self.usuario.administrador,
            superadministrador: self.es_global(),
            cambiar_empresa: !self.es_global() && self.usuario.administrador
                && self.empresa.is_some()
                && crate::modulos::saas::datos::tiene_otra_empresa(db, self.titular, self.usuario.id)?,
            empresa: self.nombre_empresa.clone(),
            sucursales,
            sucursal,
            periodo,
            anio,
            menu,
            formularios,
            ordenar_menu,
        })
    }

    pub fn menu(&self, db: &mut impl Consulta) -> mysql::Result<Vec<Opcion>> {
        let seleccion = self.plan.as_ref().map(|plan| plan.seleccion.as_slice());
        let administrador = self.usuario.administrador && self.empresa.is_some();
        let mut opciones = match &self.plan {
            Some(plan) => plan.catalogo.clone(),
            None => catalogo_menu(db)?,
        };
        let configuracion = self.es_global().then(|| {
            let padre = opciones.iter().find(|o| o.ruta.as_deref() == Some("configuracion.menu.index"))
                .and_then(|o| o.padre);
            opciones.iter().find(|o| o.padre.is_none() && o.ruta.is_none() && Some(o.id) == padre)
                .or_else(|| opciones.iter().find(|o| o.padre.is_none() && o.ruta.is_none() && o.nombre == "Configuración"))
                .cloned()
                .unwrap_or_else(|| Opcion {
                    id: 4_294_967_009, padre: None, nombre: "Configuración".into(),
                    ruta: None, icono: Some("bi-gear".into()), solo_administrador: true,
                })
        });
        let padres_catalogo = seleccion.map(|_| padres_menu(&opciones));
        let padre_compras=opciones.iter().find(|o|o.ruta.as_deref()==Some("compras.documentos.index")).and_then(|o|o.padre);
        opciones.retain(|opcion| {
            (administrador || !opcion.solo_administrador)
                && opcion.ruta.as_deref().is_none_or(|ruta| self.muestra(ruta))
        });
        if self.empresa.is_some_and(|e|!e.configuracion_inicial_pendiente)
            && self.permiso("proveedores.documentos.liquidaciones-de-compra","leer")
            && let Some(padre)=padre_compras
        {
            if let Some(opcion)=opciones.iter_mut().find(|o|o.ruta.as_deref()==Some("proveedores.documentos.liquidaciones-de-compra")) {
                opcion.padre=Some(padre);
            } else {
                opciones.push(Opcion{id:4_294_967_005,padre:Some(padre),nombre:"Liquidaciones de compra".into(),ruta:Some("proveedores.documentos.liquidaciones-de-compra".into()),icono:Some("bi-receipt-cutoff".into()),solo_administrador:false});
            }
        }
        if self.empresa.is_some_and(|e|!e.configuracion_inicial_pendiente)
            && self.permiso("ventas.documentos.index","escribir")
            && self.permiso("caja-bancos.movimientos.index","escribir")
            && !opciones.iter().any(|opcion|opcion.ruta.as_deref()==Some("ventas.pos.index"))
        {
            if let Some(padre)=opciones.iter().find(|opcion|opcion.ruta.as_deref()==Some("ventas.documentos.index")).and_then(|opcion|opcion.padre) {
                opciones.push(Opcion{id:4_294_967_000,padre:Some(padre),nombre:"Punto de venta".into(),ruta:Some("ventas.pos.index".into()),icono:Some("bi-shop".into()),solo_administrador:false});
            }
        }
        if self.empresa.is_some_and(|e|!e.configuracion_inicial_pendiente)
            && self.permiso("inventarios.fabricacion.index","leer")
            && !opciones.iter().any(|opcion|opcion.ruta.as_deref()==Some("inventarios.fabricacion.index"))
            && existe(db,"inv_fabricacion_ordenes",None)?
        {
            if let Some(padre)=opciones.iter().find(|opcion|opcion.ruta.as_deref()==Some("inventarios.productos.index")).or_else(||opciones.iter().find(|opcion|opcion.ruta.as_deref()==Some("inventarios.movimientos.index"))).and_then(|opcion|opcion.padre) {
                opciones.push(Opcion{id:4_294_967_001,padre:Some(padre),nombre:"Fabricación y MRP".into(),ruta:Some("inventarios.fabricacion.index".into()),icono:Some("bi-gear-wide-connected".into()),solo_administrador:false});
            } else {
                opciones.push(Opcion{id:4_294_967_001,padre:None,nombre:"Fabricación y MRP".into(),ruta:Some("inventarios.fabricacion.index".into()),icono:Some("bi-gear-wide-connected".into()),solo_administrador:false});
            }
        }
        if self.empresa.is_some_and(|e| !e.configuracion_inicial_pendiente)
            && self.permiso("inventarios.wms.index","leer")
            && !opciones.iter().any(|o|o.ruta.as_deref()==Some("inventarios.wms.index"))
            && existe(db,"inv_wms_productos",None)?
        {
            let padre=opciones.iter().find(|o|o.ruta.as_deref()==Some("inventarios.productos.index")).or_else(||opciones.iter().find(|o|o.ruta.as_deref()==Some("inventarios.movimientos.index"))).and_then(|o|o.padre);
            opciones.push(Opcion{id:4_294_967_003,padre,nombre:"Gestión de almacenes".into(),ruta:Some("inventarios.wms.index".into()),icono:Some("bi-boxes".into()),solo_administrador:false});
        }
        if self.empresa.is_some_and(|e| !e.configuracion_inicial_pendiente)
            && self.permiso("proyectos.index", "leer")
            && !opciones.iter().any(|o| o.ruta.as_deref() == Some("proyectos.index"))
            && existe(db, "pr_proyectos", None)?
        {
            opciones.push(Opcion {
                id: 4_294_967_002,
                padre: None,
                nombre: "Proyectos y rentabilidad".into(),
                ruta: Some("proyectos.index".into()),
                icono: Some("bi-kanban".into()),
                solo_administrador: false,
            });
        }
        if self.es_global()
            && self.empresa.is_some_and(|e| !e.configuracion_inicial_pendiente)
            && !opciones.iter().any(|o| o.ruta.as_deref() == Some("contabilidad.consolidaciones.index"))
            && existe(db, "co_consolidaciones", None)?
        {
            let padre = opciones.iter().find(|o| o.ruta.as_deref() == Some("contabilidad.asientos.index")).and_then(|o| o.padre);
            opciones.push(Opcion{id:4_294_967_004,padre,nombre:"Consolidación financiera".into(),ruta:Some("contabilidad.consolidaciones.index".into()),icono:Some("bi-diagram-3".into()),solo_administrador:true});
        }
        if self.empresa.is_some_and(|e| !e.configuracion_inicial_pendiente)
            && self.permiso("contabilidad.reportes.planificacion-financiera", "leer")
            && !opciones.iter().any(|o| o.ruta.as_deref() == Some("contabilidad.reportes.planificacion-financiera"))
            && existe(db, "co_presupuestos_financieros", None)?
        {
            let padre = opciones.iter().find(|o| o.ruta.as_deref() == Some("contabilidad.reportes.estado-resultados"))
                .or_else(|| opciones.iter().find(|o| o.ruta.as_deref() == Some("contabilidad.asientos.index")))
                .and_then(|o| o.padre);
            opciones.push(Opcion { id:4_294_967_006, padre, nombre:"Planificación financiera".into(), ruta:Some("contabilidad.reportes.planificacion-financiera".into()), icono:Some("bi-graph-up-arrow".into()), solo_administrador:false });
        }
        if let (Some(seleccion), Some(padres_catalogo)) = (seleccion, padres_catalogo) {
            filtrar_menu_por_plan(&mut opciones, &padres_catalogo, seleccion);
        } else if !administrador
            || self
                .empresa
                .is_some_and(|e| e.configuracion_inicial_pendiente)
        {
            conservar_ramas(&mut opciones, |_| true);
        }
        if let Some(configuracion) = configuracion {
            let padre = Some(configuracion.id);
            if !opciones.iter().any(|o| o.id == configuracion.id) {
                opciones.push(configuracion);
            }
            for (id, nombre, ruta, icono) in [
                (4_294_967_007, "Planes de suscripción", "configuracion.suscripciones.planes.index", "bi-card-list"),
                (4_294_967_008, "Cuentas receptoras", "configuracion.suscripciones.bancos.index", "bi-bank"),
            ] {
                if let Some(opcion) = opciones.iter_mut().find(|o| o.ruta.as_deref() == Some(ruta)) {
                    opcion.padre = padre;
                } else {
                    opciones.push(Opcion { id, padre, nombre: nombre.into(), ruta: Some(ruta.into()), icono: Some(icono.into()), solo_administrador: true });
                }
            }
        }
        Ok(opciones)
    }

    pub fn datos(
        &self,
        db: &mut crate::persistencia::Conexion,
        cabecera: &Cabecera,
        hoy: &str,
        cartera: [bool; 2],
    ) -> mysql::Result<Datos> {
        let mut datos = Datos {
            preferencias: aplicacion::preferencias(&Value::Null, false).unwrap(),
            personalizable: false,
            indicadores: Vec::new(),
            series: Vec::new(),
            alertas: Vec::new(),
            accesos: Vec::new(),
            productos: None,
        };
        let Some(empresa) = self.empresa.filter(|e| !e.configuracion_inicial_pendiente) else {
            return Ok(datos);
        };
        let e = empresa.id;
        let u = self.usuario.id;
        datos.personalizable = existe(db, "dashboard_preferencias", None)?;
        if datos.personalizable {
            let fila: Option<(String, String)> = db.exec_first(
                "SELECT distribucion, grafico FROM dashboard_preferencias WHERE id_empresa = ? AND id_usuario = ?", (e, u),
            )?;
            if let Some((distribucion, grafico)) = fila {
                datos.preferencias = aplicacion::preferencias(&json!({
                    "distribucion": serde_json::from_str::<Value>(&distribucion).unwrap_or(Value::Null),
                    "grafico": grafico,
                }), false).unwrap();
            }
        }
        let Some(s) = cabecera.sucursal else {
            return Ok(datos);
        };
        let periodo = cabecera.periodo;
        let desde = format!("{periodo}-01-01");
        let hasta = format!("{}-01-01", periodo + 1);
        for (id, permiso, titulo, icono) in [
            (
                "ventas",
                "ventas.reportes.index",
                "Ventas netas",
                "bi-cart-check",
            ),
            (
                "compras",
                "compras.reportes.index",
                "Compras netas",
                "bi-bag-check",
            ),
        ] {
            if !self.permiso(permiso, "leer") {
                continue;
            }
            let mut valores = Vec::new();
            if existe(db, "com_documentos", Some("id_sucursal"))? {
                let entero = db.sql("SIGNED", "BIGINT");
                let aplicada=crate::modulos::comercial::nota_debito::aplicada_sql(db,"com_documentos");
                let tipos = crate::modulos::comercial::tipos_neto_sql(id);
                let cifras = format!(
                    "SELECT EXTRACT(MONTH FROM fecha), SUM(CASE WHEN tipo = 'notas-credito' THEN -CAST(total AS {entero}) ELSE total END)
                     FROM com_documentos WHERE id_empresa = ? AND id_sucursal = ? AND modulo = ?
                     AND anulado_at IS NULL AND fecha >= ? AND fecha < ?
                     AND tipo IN ({tipos}) AND (tipo<>'notas-debito' OR {aplicada}) GROUP BY EXTRACT(MONTH FROM fecha)");
                let filas: Vec<(u8, i64)> = db.exec(cifras, (e, s, id, &desde, &hasta))?;
                let hay_movimientos = !filas.is_empty();
                let mut mensual = [0_i64; 12];
                for (mes, importe) in filas {
                    if (1..=12).contains(&mes) {
                        mensual[usize::from(mes - 1)] = importe;
                    }
                }
                if hay_movimientos {
                    valores.push(("USD".into(), mensual.iter().sum()));
                }
                datos.series.push(json!({ "id": id, "titulo": titulo, "valores": mensual.map(|v| v as f64 / 100.0) }));
            }
            datos.indicadores.push(Indicador {
                id,
                titulo,
                icono,
                valores,
                nota: periodo.to_string(),
                destino: Some(format!("/{id}/reportes?desde={desde}&hasta={periodo}-12-31")),
            });
        }
        let usa_cuentas = (self.permiso("caja-bancos.cuentas.index", "leer")
            || self.permiso("caja-bancos.cierres.index", "leer"))
            && existe(db, "cb_cuentas", Some("id_sucursal"))?;
        let conciliacion = self.permiso("caja-bancos.conciliacion.index", "leer")
            && existe(db, "cb_cuentas", Some("id_sucursal"))?;
        if self.permiso("caja-bancos.cuentas.index", "leer") {
            let valores = if usa_cuentas {
                db.exec("SELECT moneda, SUM(saldo) FROM cb_cuentas WHERE id_empresa = ? AND id_sucursal = ? AND activo AND tipo IN ('caja','banco') GROUP BY moneda ORDER BY moneda", (e, s))?
            } else {
                Vec::new()
            };
            datos.indicadores.push(Indicador {
                id: "bancos",
                titulo: "Caja y bancos",
                icono: "bi-bank",
                valores,
                nota: hoy.into(),
                destino: Some("/caja-bancos/cuentas?activo=1".into()),
            });
        }
        for (habilitada, id, permiso, mut titulo, icono, tabla, consulta) in [
            (
                cartera[0],
                "cobrar",
                "clientes.reportes.cuentas-por-cobrar",
                "Cartera vencida",
                "bi-receipt",
                "vicky_cartera_cobrar",
                "SELECT moneda, SUM(saldo_centavos) FROM vicky_cartera_cobrar WHERE id_empresa = ? AND saldo_centavos > 0 AND fecha_vencimiento < ? GROUP BY moneda ORDER BY moneda",
            ),
            (
                cartera[1],
                "pagar",
                "proveedores.reportes.cuentas-por-pagar",
                "Cuentas por pagar",
                "bi-wallet2",
                "vicky_cartera_pagar",
                "SELECT moneda, SUM(saldo_centavos) FROM vicky_cartera_pagar WHERE id_empresa = ? AND saldo_centavos > 0 AND CAST(? AS CHAR(10)) IS NOT NULL GROUP BY moneda ORDER BY moneda",
            ),
        ] {
            let cobrar = id == "cobrar";
            let (permiso_mora, ruta_mora, alerta) = if cobrar {
                ("clientes.reportes.cartera-vencida", "/clientes/reportes/cartera-vencida", "Facturas de clientes vencidas")
            } else {
                ("proveedores.reportes.pagos-vencidos", "/proveedores/reportes/pagos-vencidos", "Facturas de proveedores vencidas")
            };
            let ver_saldo = self.permiso(permiso, "leer");
            let ver_mora = self.permiso(permiso_mora, "leer");
            if !ver_saldo && !ver_mora {
                continue;
            }
            let mut valores = Vec::new();
            let mut destino = None;
            let nota = if ver_saldo && habilitada && existe(db, tabla, None)? {
                valores = db.exec(consulta, (e, hoy))?;
                if valores.is_empty() {
                    valores.push(("USD".into(), 0));
                }
                format!("Consolidado de empresa · {hoy}")
            } else if existe(db, "cb_operaciones", Some("id_sucursal"))?
                && existe(db, "com_documentos", Some("datos_factura"))?
                && (cobrar || existe(db, "co_asientos", Some("id_origen"))?)
            {
                let (total, vencido, cantidad) = resumen_cartera(db, e, s, hoy, cobrar)?;
                if ver_mora {
                    datos.alertas.push((alerta, cantidad, ruta_mora));
                }
                if !ver_saldo { continue; }
                let (importe, ruta) = if cobrar && ver_mora {
                    (vencido, ruta_mora)
                } else if cobrar {
                    titulo = "Cuentas por cobrar";
                    (total, "/clientes/reportes/cuentas-por-cobrar")
                } else {
                    (total, "/proveedores/reportes/cuentas-por-pagar")
                };
                destino = Some(ruta.into());
                valores.push(("USD".into(), importe));
                format!("Sucursal · {hoy}")
            } else {
                if !ver_saldo { continue; }
                "Cartera no disponible".into()
            };
            datos.indicadores.push(Indicador {
                id,
                titulo,
                icono,
                valores,
                nota,
                destino,
            });
        }
        if self.permiso("inventarios.existencias.index", "leer")
            && existe(db, "inv_bodegas", Some("id_sucursal"))?
            && existe(db, "inv_existencias", None)?
        {
            let total = db
                .exec_first(
                    "SELECT COUNT(*) FROM inv_existencias x
                 JOIN inv_productos p ON p.id = x.id_producto AND p.id_empresa = x.id_empresa
                 JOIN inv_bodegas b ON b.id = x.id_bodega AND b.id_empresa = x.id_empresa
                 WHERE x.id_empresa = ? AND b.id_sucursal = ? AND x.cantidad <= p.stock_minimo",
                    (e, s),
                )?
                .unwrap_or(0);
            datos
                .alertas
                .push(("Existencias en mínimo o por debajo", total, "/inventarios/existencias?bajo_minimo=1"));
        }
        if self.permiso("caja-bancos.cierres.index", "leer")
            && usa_cuentas
            && existe(db, "cb_cierres", None)?
        {
            let total = db.exec_first(
                "SELECT COUNT(*) FROM cb_cierres c JOIN cb_cuentas a ON a.id = c.id_cuenta AND a.id_empresa = c.id_empresa
                 WHERE a.id_empresa = ? AND a.id_sucursal = ? AND c.cerrado_at IS NULL
                 AND c.created_at >= ? AND c.created_at < ?", (e, s, &desde, &hasta),
            )?.unwrap_or(0);
            datos.alertas.push(("Cajas con cierre pendiente", total, "/caja-bancos/cierres?abierta=1"));
        }
        if conciliacion && existe(db, "cb_lineas_extracto", Some("id_asiento"))? {
            let total = db.exec_first("SELECT COUNT(*) FROM cb_lineas_extracto r
                JOIN cb_cuentas c ON c.id_empresa=r.id_empresa AND c.id=r.id_cuenta
                WHERE r.id_empresa=? AND c.id_sucursal=? AND r.fecha>=? AND r.fecha<? AND r.id_asiento IS NULL",
                (e,s,&desde,&hasta))?.unwrap_or(0);
            datos.alertas.push(("Movimientos por conciliar", total, "/caja-bancos/conciliacion?conciliado=0"));
        }
        if self.permiso("compras.ordenes-compra.index", "leer")
            && (self.permiso("compras.aprobaciones.index", "leer")
                || self.permiso("compras.aprobaciones.index", "actualizar"))
            && existe(db,"com_documentos",Some("estado_aprobacion"))? {
            let total = db.exec_first("SELECT COUNT(*) FROM com_documentos WHERE id_empresa=? AND id_sucursal=?
                AND modulo='compras' AND tipo='ordenes-compra' AND anulado_at IS NULL AND estado_aprobacion='pendiente'",
                (e,s))?.unwrap_or(0);
            datos.alertas.push(("Órdenes por aprobar",total,"/compras/ordenes-compra/aprobaciones?estado=pendiente"));
        }
        if self.permiso("compras.reportes.index","leer")
            && existe(db,"com_aplicaciones_recepcion", Some("id_linea_recepcion"))?
            && existe(db,"inv_productos",Some("tipo_producto"))? {
            let (recibir,facturar) = crate::modulos::comercial::ordenes_pendientes(db,e,s)?;
            datos.alertas.push(("Órdenes por recibir", recibir,"/compras/reportes/pendientes?estado=por-recibir"));
            datos.alertas.push(("Órdenes recibidas por facturar", facturar,"/compras/reportes/pendientes?estado=por-facturar"));
        }
        for (ruta, nombre, icono, accion) in [
            (
                "ventas.documentos.index",
                "Nueva factura",
                "bi-cart-plus",
                true,
            ),
            (
                "compras.ordenes-compra.index",
                "Nueva orden de compra",
                "bi-clipboard-plus",
                true,
            ),
            (
                "caja-bancos.movimientos.index",
                "Nuevo movimiento",
                "bi-cash-stack",
                true,
            ),
            ("ventas.documentos.index", "Ventas", "bi-cart-check", false),
            ("compras.documentos.index", "Nueva compra", "bi-bag-plus", true),
            ("proveedores.index", "Proveedores", "bi-truck", false),
            ("contabilidad.asientos.index", "Asientos contables", "bi-journal-text", false),
            ("tributario.declaraciones.index", "Declaraciones", "bi-file-earmark-text", false),
            ("rrhh.empleados.index", "Empleados", "bi-person-badge", false),
            ("activos-fijos.activos.index", "Activos fijos", "bi-building", false),
            (
                "compras.ordenes-compra.index",
                "Órdenes de compra",
                "bi-clipboard-check",
                false,
            ),
            (
                "caja-bancos.cuentas.index",
                "Caja y bancos",
                "bi-bank",
                false,
            ),
            (
                "inventarios.productos.index",
                "Productos",
                "bi-box-seam",
                false,
            ),
            ("clientes.index", "Clientes", "bi-people", false),
        ] {
            let permiso = if ruta == "clientes.index" {
                "clientes.lista"
            } else if ruta == "proveedores.index" {
                "proveedores.lista"
            } else {
                ruta
            };
            let acceso = Acceso { ruta, nombre, icono, accion };
            if self.permiso(permiso, if accion { "escribir" } else { "leer" })
                && self.plan.as_ref().is_none_or(|plan| acceso.destino().is_some_and(|url| plan.permite(url)))
            {
                datos.accesos.push(acceso);
            }
        }
        if self.permiso("inventarios.productos.index", "leer")
            && existe(db, "inv_productos", Some("precio_venta"))?
        {
            let con_imagenes = existe(db, "inv_producto_imagenes", None)?;
            datos.productos = Some(productos_recientes(db, e, con_imagenes)?);
        }
        Ok(datos)
    }
}

fn productos_recientes(
    db: &mut impl Consulta,
    empresa: u64,
    con_imagenes: bool,
) -> mysql::Result<Vec<Producto>> {
    let imagen = if con_imagenes {
        "(SELECT i.id FROM inv_producto_imagenes i WHERE i.id_empresa = p.id_empresa AND i.id_producto = p.id ORDER BY i.orden, i.id LIMIT 1)"
    } else {
        "NULL"
    };
    let entero = db.sql("SIGNED", "BIGINT");
    let consulta = format!(
        "SELECT p.id, p.nombre, p.codigo, CAST(p.precio_venta * 100 AS {entero}) AS precio_centavos, {imagen}
         FROM inv_productos p WHERE p.id_empresa = ? ORDER BY p.created_at DESC, p.id DESC LIMIT 4"
    );
    Ok(db
        .exec::<(u64, String, String, Option<i64>, Option<u64>), _>(consulta, (empresa,))?
        .into_iter()
        .map(|(id, nombre, codigo, precio, imagen)| Producto {
            id,
            nombre,
            codigo,
            precio,
            imagen,
        })
        .collect())
}

// Las mismas facturas y ajustes de los reportes, al mismo corte de la sucursal.
fn resumen_cartera(db: &mut crate::persistencia::Conexion, empresa:u64, sucursal:u64, corte:&str, cobrar:bool)
    -> mysql::Result<(i64,i64,u64)> {
    let (sql, params): (_, mysql::Params) = if cobrar {
        (crate::modulos::clientes::cartera::facturas(db,false),(empresa,sucursal,0u64,corte).into())
    } else {
        (crate::modulos::comercial::cartera_proveedores::facturas(db),(empresa,sucursal,corte,None::<String>).into())
    };
    let entero=db.sql("SIGNED","BIGINT");
    Ok(db.exec_first(format!("{sql} SELECT CAST(COALESCE(SUM(saldo),0) AS {entero}),
        CAST(COALESCE(SUM(CASE WHEN vence < cfg.corte THEN saldo ELSE 0 END),0) AS {entero}),
        COUNT(CASE WHEN vence < cfg.corte THEN 1 END)
        FROM saldos CROSS JOIN cfg WHERE saldo > 0"),params)?.unwrap_or_default())
}

pub fn existe(db: &mut impl Consulta, tabla: &str, columna: Option<&str>) -> mysql::Result<bool> {
    let esquema = db.sql("DATABASE()", "'public'");
    match columna {
        Some(columna) => db.exec_first(
            format!("SELECT EXISTS(SELECT 1 FROM information_schema.columns WHERE table_schema = {esquema} AND table_name = ? AND column_name = ?)"), (tabla, columna),
        ),
        None => db.exec_first(
            format!("SELECT EXISTS(SELECT 1 FROM information_schema.tables WHERE table_schema = {esquema} AND table_name = ?)"), (tabla,),
        ),
    }.map(|resultado| resultado.unwrap_or(false))
}

pub fn fecha(db: &mut impl Consulta) -> mysql::Result<(String, u16)> {
    let sql = db.sql(
        "SELECT DATE_FORMAT(UTC_TIMESTAMP() - INTERVAL 5 HOUR, '%Y-%m-%d')",
        "SELECT to_char(CURRENT_TIMESTAMP AT TIME ZONE 'America/Guayaquil', 'YYYY-MM-DD')",
    );
    let hoy: String = db.exec_first(sql, ())?.unwrap();
    let anio = hoy[..4].parse().expect("La base devuelve una fecha ISO");
    Ok((hoy, anio))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use mysql::{Conn, prelude::Queryable};

    #[test]
    fn seleccion_del_plan_conserva_ancestros_y_solo_expande_los_modulos_elegidos() {
        let menu = || {
            [
                (1, None, Some("dashboard")),
                (2, None, None),
                (3, Some(2), None),
                (4, Some(3), Some("ventas.documentos.index")),
                (5, Some(3), Some("ventas.documentos.notas-credito")),
                (6, Some(2), Some("ventas.reportes.index")),
                (7, None, Some("clientes.index")),
            ]
            .into_iter()
            .map(|(id, padre, ruta)| Opcion {
                id,
                padre,
                nombre: String::new(),
                ruta: ruta.map(str::to_owned),
                icono: None,
                solo_administrador: false,
            })
            .collect::<Vec<_>>()
        };
        let padres = padres_menu(&menu());
        for (seleccion, ids) in [
            (vec![], vec![1]),
            (vec![(4, "Facturas".into())], vec![1, 2, 3, 4]),
            (vec![(2, "Ventas".into())], vec![1, 2, 3, 4, 5, 6]),
        ] {
            let mut opciones = menu();
            filtrar_menu_por_plan(&mut opciones, &padres, &seleccion);
            assert_eq!(opciones.iter().map(|opcion| opcion.id).collect::<Vec<_>>(), ids);
        }
    }

    #[test]
    #[ignore = "requiere MariaDB aislada y AITROL_PRUEBA_MYSQL"]
    fn productos_recientes_convierte_decimales_y_conserva_precios_nulos() {
        let configuracion =
            serde_json::from_str(&std::env::var("AITROL_PRUEBA_MYSQL").unwrap()).unwrap();
        let mut db =
            Conn::new(crate::preferencias_mysql::opciones(&configuracion).unwrap()).unwrap();
        db.query_drop(
            "CREATE TEMPORARY TABLE inv_productos (
                id BIGINT UNSIGNED, id_empresa BIGINT UNSIGNED, nombre VARCHAR(80), codigo VARCHAR(60),
                precio_venta DECIMAL(12,2) NULL, created_at DATETIME
             )",
        ).unwrap();
        db.query_drop(
            "CREATE TEMPORARY TABLE inv_producto_imagenes (
                id BIGINT UNSIGNED, id_empresa BIGINT UNSIGNED, id_producto BIGINT UNSIGNED, orden INT
             )",
        ).unwrap();
        db.query_drop(
            "INSERT INTO inv_productos VALUES
                (1, 1, 'Sin precio', 'A', NULL, NOW()),
                (2, 1, 'Precio cero', 'B', 0.00, NOW()),
                (3, 1, 'Precio decimal', 'C', 19.95, NOW()),
                (4, 2, 'Otra empresa', 'D', 27.70, NOW())",
        )
        .unwrap();
        db.query_drop("INSERT INTO inv_producto_imagenes VALUES (1, 1, 3, 0)")
            .unwrap();
        let productos = productos_recientes(&mut db, 1, true).unwrap();
        let precios: Vec<_> = productos.iter().map(|p| (p.precio, p.imagen)).collect();
        assert_eq!(
            precios,
            [(Some(1995), Some(1)), (Some(0), None), (None, None)]
        );
    }
}
