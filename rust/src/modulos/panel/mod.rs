mod aplicacion;
pub(crate) use aplicacion::ruta_nativa;
mod dominio;
pub(crate) use dominio::{Cabecera, GRAFICOS};
pub(crate) use dominio::Opcion;
pub(crate) mod http;
pub(crate) mod imagenes;
pub(crate) mod infraestructura;
pub(crate) mod presentacion;
