use std::path::Path;

#[derive(Clone, Default)]
pub(crate) struct Piloto {
    activo: bool,
    usuarios: Vec<u64>,
    empresas: Vec<u64>,
}

impl Piloto {
    pub(crate) fn leer(proyecto: &Path, valor: &impl Fn(&str) -> String) -> Self {
        if valor("INERTIA_ENABLED") != "true"
            || valor("INERTIA_FORMULARIOS") != "true"
            || !proyecto.join("public/inertia-formularios.js").is_file()
        {
            return Self::default();
        }
        let ids = |clave| {
            let lista = valor(clave);
            if lista.trim().is_empty() {
                return Some(Vec::new());
            }
            lista
                .split(',')
                .map(|id| id.trim().parse::<u64>().ok().filter(|id| *id > 0))
                .collect::<Option<Vec<_>>>()
        };
        match (ids("INERTIA_USUARIOS_IDS"), ids("INERTIA_EMPRESAS_IDS")) {
            (Some(usuarios), Some(empresas)) => Self {
                activo: true,
                usuarios,
                empresas,
            },
            _ => Self::default(),
        }
    }

    pub(super) fn permite(&self, usuario: u64, empresa: u64) -> bool {
        self.activo
            && (self.usuarios.is_empty() || self.usuarios.contains(&usuario))
            && (self.empresas.is_empty() || self.empresas.contains(&empresa))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piloto_exige_compilacion_interruptores_y_ambos_ambitos() {
        let raiz = std::env::temp_dir().join(format!("aitrol-piloto-{}", std::process::id()));
        std::fs::create_dir_all(raiz.join("public")).unwrap();
        let leer = |global: &str, modulo: &str, usuarios: &str| {
            Piloto::leer(&raiz, &|clave| {
                match clave {
                    "INERTIA_ENABLED" => global,
                    "INERTIA_FORMULARIOS" => modulo,
                    "INERTIA_USUARIOS_IDS" => usuarios,
                    "INERTIA_EMPRESAS_IDS" => "4",
                    _ => "",
                }
                .to_owned()
            })
        };
        assert!(!leer("true", "true", "").permite(2, 4));
        let archivo = raiz.join("public/inertia-formularios.js");
        std::fs::write(&archivo, "export {};").unwrap();
        assert!(!leer("false", "true", "").permite(2, 4));
        assert!(!leer("true", "false", "").permite(2, 4));
        assert!(!leer("true", "true", "error").permite(2, 4));
        assert!(leer("true", "true", "").permite(2, 4));
        let piloto = leer("true", "true", "1, 2");
        assert!(piloto.permite(2, 4));
        assert!(!piloto.permite(3, 4));
        assert!(!piloto.permite(2, 5));
        std::fs::remove_file(archivo).unwrap();
        std::fs::remove_dir(raiz.join("public")).unwrap();
        std::fs::remove_dir(raiz).unwrap();
    }
}
