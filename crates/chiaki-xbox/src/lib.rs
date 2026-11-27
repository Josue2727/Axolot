//! Xbox Remote Play para Axolot.
//!
//! Fase 1: iniciar sesión con la cuenta Microsoft ([`cuenta`]), ver las consolas ([`api`]) y
//! guardar la cuenta cifrada con DPAPI ([`guardado`]). El video y el control llegan después.
//!
//! Es la API no oficial que usa la web de Xbox. El flujo sale de Greenlight, xal-node y
//! xbox-xcloud-player (MIT, ver `LICENSE-greenlight`). Microsoft la puede cambiar sin aviso.
//!
//! Nada de este crate escribe tokens en el log: solo pasos y códigos HTTP.

pub mod api;
pub mod cuenta;
pub mod guardado;
mod http;

pub use api::{Consola, Encendido, consolas};
pub use cuenta::{CodigoDispositivo, Sondeo, TokenStream, TokenUsuario};
pub use guardado::CuentaGuardada;

/// Lo que puede salir mal al hablar con Microsoft o al guardar la cuenta.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Sin red, DNS o tiempo agotado.
    #[error("no network: {0}")]
    Red(String),
    /// El servidor respondió con un error que no esperábamos.
    #[error("HTTP {codigo}: {detalle}")]
    Http { codigo: u16, detalle: String },
    /// La respuesta no tiene la forma esperada (quizás Microsoft cambió la API).
    #[error("unexpected response: {0}")]
    Formato(String),
    /// La persona canceló el inicio de sesión en el navegador.
    #[error("sign-in was declined")]
    Rechazado,
    /// El código venció o la sesión guardada ya no sirve: hay que iniciar sesión otra vez.
    #[error("the sign-in expired")]
    Vencido,
    /// Xbox Live rechazó la cuenta (por ejemplo, sin perfil de Xbox o cuenta infantil).
    #[error("Xbox Live refused the account (XErr {0})")]
    Xbox(u64),
    /// No hay cuenta guardada.
    #[error("not signed in")]
    SinCuenta,
    /// No se pudo leer, cifrar o escribir la cuenta guardada.
    #[error("saved account: {0}")]
    Guardado(String),
}

impl Error {
    /// Explicación de un [`Error::Xbox`] conocido, en inglés técnico (la UI la traduce).
    pub fn xerr(&self) -> Option<XErr> {
        match self {
            Error::Xbox(2_148_916_233) => Some(XErr::SinPerfil),
            Error::Xbox(2_148_916_235) => Some(XErr::PaisNoDisponible),
            Error::Xbox(2_148_916_236 | 2_148_916_237) => Some(XErr::VerificarEdad),
            Error::Xbox(2_148_916_238) => Some(XErr::Infantil),
            _ => None,
        }
    }
}

/// Motivos conocidos por los que Xbox Live rechaza una cuenta (XSTS `XErr`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XErr {
    /// La cuenta Microsoft no tiene perfil de Xbox: hay que crearlo en xbox.com.
    SinPerfil,
    /// Xbox Live no está disponible en el país de la cuenta.
    PaisNoDisponible,
    /// Hay que verificar la edad de la cuenta en xbox.com.
    VerificarEdad,
    /// Cuenta infantil: un adulto de la familia tiene que darle permiso.
    Infantil,
}

pub type Result<T> = std::result::Result<T, Error>;
