use aitrol::accesos::{ContextoAutorizado, ReglaPermiso};

use super::dominio::{
    COMPONENTES, DatosCliente, ErrorEscritura, EscrituraClientes, PERFIL_PERSONA,
};
use super::dominio::{Cliente, ErrorRepositorio, Filtros, Pagina, RepositorioClientes};
use std::collections::HashMap;

pub(super) fn validar_identificacion(
    datos: &HashMap<String, String>,
) -> Result<(u64, String), (&'static str, &'static str)> {
    let campo = |clave| datos.get(clave).map_or("", |valor| valor.trim());
    let tipo = campo("tipo_identificacion");
    let numero = campo("identificacion");
    let id_tipo = match tipo {
        "cedula" => 1,
        "ruc" => 2,
        "pasaporte" => 3,
        _ => {
            return Err((
                "tipo_identificacion",
                "Selecciona el tipo de identificación.",
            ));
        }
    };
    if !crate::identificacion::formato_valido(tipo, numero).unwrap_or(false) {
        return Err((
            "identificacion",
            match id_tipo {
                1 => "La cédula debe tener 10 dígitos.",
                2 => "El RUC debe tener 13 dígitos.",
                _ => "Ingresa un pasaporte válido.",
            },
        ));
    }
    Ok((id_tipo, numero.to_ascii_uppercase()))
}

pub fn validar(
    datos: &HashMap<String, String>,
) -> Result<DatosCliente, (&'static str, &'static str)> {
    let (tipo, identificacion) = validar_identificacion(datos)?;
    let campo = |clave| datos.get(clave).map_or("", |valor| valor.trim());
    let primer_nombre = campo("primer_nombre");
    let nombres = if primer_nombre.is_empty() {
        campo("nombres").to_owned()
    } else {
        format!("{primer_nombre} {}", campo("segundo_nombre"))
            .trim()
            .to_owned()
    };
    let apellidos = if primer_nombre.is_empty() {
        campo("apellidos").to_owned()
    } else {
        format!("{} {}", campo("primer_apellido"), campo("segundo_apellido"))
            .trim()
            .to_owned()
    };
    if nombres.is_empty()
        || nombres.chars().count() + apellidos.chars().count() + usize::from(!apellidos.is_empty())
            > 160
    {
        return Err((
            "nombres",
            "El nombre completo es obligatorio y admite hasta 160 caracteres.",
        ));
    }
    if primer_nombre.is_empty()
        && COMPONENTES[1..]
            .iter()
            .any(|(clave, _, _)| !campo(clave).is_empty())
    {
        return Err(("primer_nombre", "Ingresa el primer nombre."));
    }
    let correo = campo("email");
    if !correo.is_empty()
        && !correo.split_once('@').is_some_and(|(local, dominio)| {
            !local.is_empty()
                && dominio.contains('.')
                && !dominio.contains('@')
                && !correo.chars().any(char::is_whitespace)
        })
    {
        return Err(("email", "Ingresa un correo electrónico válido."));
    }
    let fecha = campo("fecha_nacimiento");
    if !fecha.is_empty() && !crate::modulos::comercial::http::fecha_valida(fecha) {
        return Err((
            "fecha_nacimiento",
            "Ingresa una fecha de nacimiento válida.",
        ));
    }
    let opcional = |valor: &str| (!valor.is_empty()).then(|| valor.to_owned());
    let mut persona = vec![
        ("nombre", Some(nombres)),
        ("apellido", opcional(&apellidos)),
    ];
    for (clave, _, limite) in COMPONENTES
        .into_iter()
        .chain(PERFIL_PERSONA)
        .chain([("email", "", 254), ("telefono", "", 30)])
    {
        if campo(clave).chars().count() > limite {
            return Err((clave, "El valor excede la longitud permitida."));
        }
        persona.push((clave, opcional(campo(clave))));
    }
    if datos.contains_key("id_ciudad") {
        let ciudad = campo("id_ciudad");
        if !ciudad.is_empty() && !ciudad.parse::<i64>().is_ok_and(|id| id > 0) {
            return Err(("id_ciudad", "Selecciona una ciudad válida."));
        }
        persona.push(("id_ciudad", opcional(ciudad)));
    }
    Ok(DatosCliente {
        tipo,
        identificacion,
        activo: campo("activo") == "1",
        persona,
        perfil: validar_perfil(datos)?,
        nombre_simple: false,
    })
}

pub(super) fn validar_perfil(
    datos: &HashMap<String, String>,
) -> Result<serde_json::Value, (&'static str, &'static str)> {
    let campo = |clave| datos.get(clave).map_or("", |valor| valor.trim());
    let coordenada = |clave, maximo: f64| {
        campo(clave)
            .parse::<f64>()
            .ok()
            .filter(|valor| valor.abs() <= maximo)
    };
    let (lat, lng) = (coordenada("latitud", 90.0), coordenada("longitud", 180.0));
    if (lat.is_none() || lng.is_none())
        && (!campo("latitud").is_empty() || !campo("longitud").is_empty())
    {
        return Err(("latitud", "Ingresa una latitud y longitud válidas."));
    }
    if campo("zona").chars().count() > 100 {
        return Err(("zona", "La zona admite hasta 100 caracteres."));
    }
    let mut contactos = Vec::new();
    let indices: std::collections::BTreeSet<_> = datos
        .keys()
        .filter_map(|clave| {
            clave
                .strip_prefix("contactos[")?
                .split_once("][")?
                .0
                .parse::<u32>()
                .ok()
        })
        .collect();
    if indices.len() > 10 {
        return Err(("contactos", "Se admiten hasta 10 contactos adicionales."));
    }
    for indice in indices {
        let mut contacto = serde_json::Map::new();
        for (clave, limite) in [
            ("nombre", 120),
            ("cargo", 80),
            ("email", 254),
            ("telefono", 30),
        ] {
            if let Some(valor) = datos
                .get(&format!("contactos[{indice}][{clave}]"))
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                if valor.chars().count() > limite
                    || (clave == "email"
                        && !valor.split_once('@').is_some_and(|(local, host)| {
                            !local.is_empty()
                                && host.contains('.')
                                && !host.contains('@')
                                && !valor.chars().any(char::is_whitespace)
                        }))
                {
                    return Err((
                        "contactos",
                        "Revisa los datos de los contactos adicionales.",
                    ));
                }
                contacto.insert(clave.into(), valor.into());
            }
        }
        if !contacto.is_empty() {
            contactos.push(contacto);
        }
    }
    let zona = campo("zona");
    Ok(serde_json::json!({
        "zona": (!zona.is_empty()).then_some(zona), "latitud": lat, "longitud": lng, "contactos": contactos,
    }))
}

pub fn guardar(
    repositorio: &mut impl EscrituraClientes,
    empresa: u64,
    usuario: u64,
    id: Option<u64>,
    datos: DatosCliente,
) -> Result<(), ErrorEscritura> {
    repositorio.guardar(empresa, usuario, id, datos)
}

pub struct ConsultarClientes<'a, R> {
    repositorio: R,
    contexto: &'a ContextoAutorizado,
    reglas: &'a [ReglaPermiso<'a>],
}

#[derive(Debug)]
pub enum ErrorConsulta {
    SinPermiso,
    Almacenamiento,
}

impl From<ErrorRepositorio> for ErrorConsulta {
    fn from(_: ErrorRepositorio) -> Self {
        Self::Almacenamiento
    }
}

pub fn puede_leer(contexto: &ContextoAutorizado, reglas: &[ReglaPermiso<'_>]) -> bool {
    contexto.permite("clientes.lista", "leer", reglas)
}

impl<'a, R: RepositorioClientes> ConsultarClientes<'a, R> {
    pub fn nuevo(
        repositorio: R,
        contexto: &'a ContextoAutorizado,
        reglas: &'a [ReglaPermiso<'a>],
    ) -> Self {
        Self {
            repositorio,
            contexto,
            reglas,
        }
    }

    pub fn listar(&mut self, filtros: &Filtros) -> Result<Pagina, ErrorConsulta> {
        let empresa = self.empresa_para_leer()?;
        Ok(self.repositorio.listar(empresa, filtros)?)
    }

    pub fn ficha(&mut self, id: u64) -> Result<Option<Cliente>, ErrorConsulta> {
        let empresa = self.empresa_para_leer()?;
        Ok(self.repositorio.buscar(empresa, id)?)
    }

    fn empresa_para_leer(&self) -> Result<u64, ErrorConsulta> {
        if !puede_leer(self.contexto, self.reglas) {
            return Err(ErrorConsulta::SinPermiso);
        }
        Ok(self.contexto.id_empresa())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use aitrol::accesos::{Credencial, Empresa, OrigenPermiso, UsuarioAutenticado};

    struct RepositorioPrueba;

    impl RepositorioClientes for RepositorioPrueba {
        fn listar(&mut self, empresa: u64, _: &Filtros) -> Result<Pagina, ErrorRepositorio> {
            assert_eq!(empresa, 7);
            Ok(Pagina {
                clientes: Vec::new(),
                total: 0,
            })
        }
        fn buscar(&mut self, empresa: u64, _: u64) -> Result<Option<Cliente>, ErrorRepositorio> {
            assert_eq!(empresa, 7);
            Ok(None)
        }
    }

    #[test]
    fn ambas_consultas_exigen_permiso_y_usan_la_empresa_de_la_sesion() {
        let contexto = ContextoAutorizado::validar(
            UsuarioAutenticado {
                id: 11,
                id_empresa: Some(7),
                administrador: false,
                debe_cambiar_clave: false,
            },
            Some(Empresa {
                id: 7,
                configuracion_inicial_pendiente: false,
            }),
            Credencial::SesionWeb,
            None,
            "clientes.index",
        )
        .unwrap();
        let filtros = Filtros::nuevos("", 1, 20).unwrap();
        let regla = ReglaPermiso {
            id_usuario: 11,
            id_empresa: 7,
            opcion: "clientes",
            accion: "leer",
            origen: OrigenPermiso::Directo,
            permitido: true,
        };
        let ajenas = [ReglaPermiso {
            id_empresa: 8,
            ..regla
        }];
        let mut denegado = ConsultarClientes::nuevo(RepositorioPrueba, &contexto, &ajenas);
        assert!(matches!(
            denegado.listar(&filtros),
            Err(ErrorConsulta::SinPermiso)
        ));
        assert!(matches!(denegado.ficha(1), Err(ErrorConsulta::SinPermiso)));
        let permitidas = [regla];
        let mut permitido = ConsultarClientes::nuevo(RepositorioPrueba, &contexto, &permitidas);
        assert!(permitido.listar(&filtros).is_ok());
        assert!(permitido.ficha(1).unwrap().is_none());
    }
}
