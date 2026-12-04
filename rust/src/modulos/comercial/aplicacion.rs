use aitrol::accesos::ContextoAutorizado;

use super::dominio::{Ambito, Detalle, Filtros, Pagina, Registro, Repositorio};

pub enum Error {
    SinSucursal,
    Almacenamiento,
}

pub fn listar(
    repo: &mut impl Repositorio,
    contexto: &ContextoAutorizado,
    periodo: u16,
    registro: Registro,
    filtros: &Filtros<'_>,
) -> Result<Pagina, Error> {
    repo.listar(registro, &ambito(contexto, periodo)?, filtros)
        .map_err(|_| Error::Almacenamiento)
}

pub fn detalle(
    repo: &mut impl Repositorio,
    contexto: &ContextoAutorizado,
    periodo: u16,
    registro: Registro,
    id: u64,
) -> Result<Option<Detalle>, Error> {
    repo.detalle(registro, &ambito(contexto, periodo)?, id)
        .map_err(|_| Error::Almacenamiento)
}

fn ambito(contexto: &ContextoAutorizado, periodo: u16) -> Result<Ambito, Error> {
    Ok(Ambito {
        empresa: contexto.id_empresa(),
        sucursal: contexto.id_sucursal().ok_or(Error::SinSucursal)?,
        periodo,
    })
}
