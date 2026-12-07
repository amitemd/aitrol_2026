#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UsuarioAutenticado {
    pub id: u64,
    pub id_empresa: Option<u64>,
    pub administrador: bool,
    pub debe_cambiar_clave: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Empresa {
    pub id: u64,
    pub configuracion_inicial_pendiente: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SucursalActiva {
    pub id: u64,
    pub id_empresa: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccesoDenegado {
    CambioDeClavePendiente,
    EmpresaNoAsignada,
    TokenDeOtraEmpresa,
    ConfiguracionInicialPendiente,
    SucursalNoSeleccionada,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Credencial {
    SesionWeb,
    Token { id_empresa: Option<u64> },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContextoAutorizado {
    usuario: UsuarioAutenticado,
    id_empresa: u64,
    id_sucursal: Option<u64>,
}

impl ContextoAutorizado {
    pub fn validar(
        usuario: UsuarioAutenticado,
        empresa: Option<Empresa>,
        credencial: Credencial,
        sucursal: Option<SucursalActiva>,
        ruta: &str,
    ) -> Result<Self, AccesoDenegado> {
        if usuario.debe_cambiar_clave {
            return Err(AccesoDenegado::CambioDeClavePendiente);
        }

        let empresa = empresa
            .filter(|empresa| Some(empresa.id) == usuario.id_empresa)
            .ok_or(AccesoDenegado::EmpresaNoAsignada)?;

        if let Credencial::Token { id_empresa } = credencial
            && id_empresa != Some(empresa.id)
        {
            return Err(AccesoDenegado::TokenDeOtraEmpresa);
        }

        if empresa.configuracion_inicial_pendiente && !permite_configuracion_inicial(ruta) {
            return Err(AccesoDenegado::ConfiguracionInicialPendiente);
        }

        let id_sucursal = sucursal
            .filter(|sucursal| sucursal.id_empresa == empresa.id)
            .map(|sucursal| sucursal.id);

        if requiere_sucursal(ruta) && id_sucursal.is_none() {
            return Err(AccesoDenegado::SucursalNoSeleccionada);
        }

        Ok(Self { usuario, id_empresa: empresa.id, id_sucursal })
    }

    pub fn id_empresa(&self) -> u64 {
        self.id_empresa
    }

    pub fn id_sucursal(&self) -> Option<u64> {
        self.id_sucursal
    }

    pub fn permite(&self, opcion: &str, accion: &str, reglas: &[ReglaPermiso<'_>]) -> bool {
        if self.usuario.administrador {
            return true;
        }

        for origen in [OrigenPermiso::Directo, OrigenPermiso::Rol] {
            let mut nivel = opcion;
            loop {
                if let Some(regla) = reglas.iter().find(|regla| {
                    regla.id_usuario == self.usuario.id
                        && regla.id_empresa == self.id_empresa
                        && regla.origen == origen
                        && regla.opcion == nivel
                        && regla.accion == accion
                }) {
                    return regla.permitido;
                }

                match nivel.rsplit_once('.') {
                    Some((padre, _)) if !padre.is_empty() => nivel = padre,
                    _ => break,
                }
            }
        }

        false
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrigenPermiso {
    Directo,
    Rol,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReglaPermiso<'a> {
    pub id_usuario: u64,
    pub id_empresa: u64,
    pub opcion: &'a str,
    pub accion: &'a str,
    pub origen: OrigenPermiso,
    pub permitido: bool,
}

pub fn permite_configuracion_inicial(ruta: &str) -> bool {
    let (_, ruta) = ruta.split_once("api.v1.").unwrap_or(("", ruta));
    const PREFIJOS: &[&str] = &[
        "configuracion.", "usuarios.", "inventarios.productos.", "inventarios.bodegas.",
        "inventarios.unidades.", "inventarios.marcas.", "inventarios.categorias.",
        "inventarios.plantillas-contables.", "caja-bancos.cuentas.", "contabilidad.cuentas.",
        "contabilidad.integraciones.", "contabilidad.periodos.",
    ];
    const OPERACIONES_CATALOGO: &[&str] = &[
        "index", "create", "store", "show", "edit", "update", "destroy", "foto", "documento",
    ];

    matches!(ruta, "dashboard" | "empresas" | "personas.formularios.buscar" | "auditoria.navegacion" | "personas.consultar")
        || PREFIJOS.iter().any(|prefijo| ruta.starts_with(prefijo))
        || ruta.split_once('.').is_some_and(|(catalogo, operacion)| {
            matches!(catalogo, "clientes" | "proveedores") && OPERACIONES_CATALOGO.contains(&operacion)
        })
}

fn requiere_sucursal(ruta: &str) -> bool {
    const PREFIJOS: &[&str] = &[
        "ventas.", "compras.", "inventarios.", "activos-fijos.", "caja-bancos.", "contabilidad.",
        "tributario.", "rrhh.", "proveedores.reportes.", "proveedores.pagos.",
    ];

    ruta == "proveedores.documentos.comprobantes-de-pago"
        || PREFIJOS.iter().any(|prefijo| ruta.starts_with(prefijo))
}

#[cfg(test)]
mod tests {
    use super::*;

    const USUARIO: UsuarioAutenticado = UsuarioAutenticado {
        id: 4,
        id_empresa: Some(7),
        administrador: false,
        debe_cambiar_clave: false,
    };
    const EMPRESA: Empresa = Empresa { id: 7, configuracion_inicial_pendiente: false };
    const ROL: ReglaPermiso<'static> = ReglaPermiso {
        id_usuario: 4,
        id_empresa: 7,
        opcion: "inventarios.productos.index",
        accion: "leer",
        origen: OrigenPermiso::Rol,
        permitido: true,
    };

    #[test]
    fn verifica_empresa_token_y_sucursal() {
        let ruta = "inventarios.productos.index";
        let sucursal_ajena = SucursalActiva { id: 8, id_empresa: 9 };
        let sucursal = SucursalActiva { id: 8, id_empresa: 7 };
        assert_eq!(
            ContextoAutorizado::validar(USUARIO, Some(EMPRESA), Credencial::Token { id_empresa: Some(9) }, Some(sucursal), ruta),
            Err(AccesoDenegado::TokenDeOtraEmpresa)
        );
        assert_eq!(
            ContextoAutorizado::validar(USUARIO, Some(Empresa { id: 9, ..EMPRESA }), Credencial::SesionWeb, Some(sucursal_ajena), ruta),
            Err(AccesoDenegado::EmpresaNoAsignada)
        );
        assert_eq!(
            ContextoAutorizado::validar(USUARIO, Some(EMPRESA), Credencial::SesionWeb, Some(sucursal_ajena), ruta),
            Err(AccesoDenegado::SucursalNoSeleccionada)
        );

        let contexto = ContextoAutorizado::validar(USUARIO, Some(EMPRESA), Credencial::SesionWeb, Some(sucursal), ruta).unwrap();
        assert_eq!(contexto.id_empresa(), 7);
        assert_eq!(contexto.id_sucursal(), Some(8));
    }

    #[test]
    fn exige_cambio_de_clave_y_limita_operaciones_durante_configuracion() {
        let usuario = UsuarioAutenticado { debe_cambiar_clave: true, ..USUARIO };
        let empresa = Empresa { configuracion_inicial_pendiente: true, ..EMPRESA };
        assert_eq!(
            ContextoAutorizado::validar(usuario, Some(empresa), Credencial::SesionWeb, None, "dashboard"),
            Err(AccesoDenegado::CambioDeClavePendiente)
        );
        assert_eq!(
            ContextoAutorizado::validar(USUARIO, Some(empresa), Credencial::SesionWeb, None, "api.v1.proveedores.pagos.store"),
            Err(AccesoDenegado::ConfiguracionInicialPendiente)
        );
        assert!(ContextoAutorizado::validar(USUARIO, Some(empresa), Credencial::SesionWeb, None, "api.v1.inventarios.productos.index").is_ok());
    }

    #[test]
    fn respeta_herencia_y_prioridad_de_permisos_directos() {
        let contexto = ContextoAutorizado::validar(USUARIO, Some(EMPRESA), Credencial::SesionWeb, None, "dashboard").unwrap();
        let opcion = "inventarios.productos.index";
        let directo = ReglaPermiso {
            opcion: "inventarios.productos",
            origen: OrigenPermiso::Directo,
            permitido: false,
            ..ROL
        };
        let directo_especifico = ReglaPermiso { opcion, permitido: true, ..directo };
        let empresa_ajena = ReglaPermiso { id_empresa: 9, ..directo };
        let usuario_ajeno = ReglaPermiso { id_usuario: 9, ..directo };

        assert!(!contexto.permite(opcion, "leer", &[ROL, directo]));
        assert!(contexto.permite(opcion, "leer", &[ROL, directo, directo_especifico]));
        assert!(contexto.permite(opcion, "leer", &[ROL, empresa_ajena, usuario_ajeno]));
        assert!(!contexto.permite(opcion, "actualizar", &[ROL]));
    }
}
