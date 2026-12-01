//! Xbox Remote Play para Axolot.
//!
//! Fase 1: iniciar sesión con la cuenta Microsoft ([`cuenta`]), ver las consolas ([`api`]) y
//! guardar la cuenta cifrada con DPAPI ([`guardado`]). Fase 2: abrir una sesión con la consola
//! ([`sesion`]) y recibir su video y audio por WebRTC ([`stream`], con str0m). Fase 3: el mando
//! por el canal `input`, con vibración ([`mando`]). Además: encender y apagar la consola por
//! internet ([`energia`]).
//!
//! Es la API no oficial que usa la web de Xbox. El flujo sale de Greenlight, xal-node y
//! xbox-xcloud-player (MIT, ver `LICENSE-greenlight`). Microsoft la puede cambiar sin aviso.
//!
//! Nada de este crate escribe tokens en el log: solo pasos y códigos HTTP.

pub mod api;
pub mod cuenta;
pub mod energia;
#[cfg(test)]
mod falso;
pub mod guardado;
mod http;
pub mod mando;
pub mod recuperar;
pub mod sesion;
pub mod stream;

pub use api::{Consola, Encendido, consolas};
pub use cuenta::{CodigoDispositivo, Sondeo, TokenStream, TokenUsuario};
pub use guardado::CuentaGuardada;
pub use mando::Mando;
pub use sesion::Sesion;
pub use stream::{Receptor, Resumen, transmitir};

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
    /// La sesión con la consola falló (`Failed`), con el motivo del servidor.
    #[error("the console session failed: {0}")]
    Sesion(String),
    /// La conexión WebRTC con la consola no se pudo armar o se cortó.
    #[error("WebRTC: {0}")]
    WebRtc(String),
    /// Se acabó el tiempo esperando algo de la consola o del servidor.
    #[error("timed out waiting for {0}")]
    Espera(Esperando),
    /// La persona cerró el stream antes de que terminara de conectar.
    #[error("cancelled")]
    Cancelado,
    /// La consola no aceptó la orden de encender o apagar, con el código de `xccs`
    /// (`RemoteManagementDisabled`, `OffConsoleError`…).
    #[error("the console refused the power command ({0})")]
    Energia(String),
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

    /// La consola tiene apagadas las «Funciones remotas»: no se puede encender ni apagar desde
    /// Axolot hasta activarlas en la consola.
    pub fn funciones_remotas_apagadas(&self) -> bool {
        matches!(self, Error::Energia(codigo) if codigo == "RemoteManagementDisabled")
    }
}

/// Qué se esperó sin respuesta ([`Error::Espera`]). Cada caso tiene su explicación en la app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Esperando {
    /// Que la consola quede lista para la sesión (`Provisioned`).
    Consola,
    /// La respuesta SDP de la consola.
    RespuestaSdp,
    /// Los candidatos ICE de la consola.
    CandidatosIce,
    /// Que conecte el WebRTC: no llegó nada de la consola por la red local.
    ConexionWebRtc,
    /// El primer cuadro de video con el WebRTC ya conectado.
    Video,
    /// Que la consola se encienda después de [`energia::encender`].
    Encendido,
}

impl std::fmt::Display for Esperando {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Esperando::Consola => "the console",
            Esperando::RespuestaSdp => "the SDP answer",
            Esperando::CandidatosIce => "the console ICE candidates",
            Esperando::ConexionWebRtc => "the WebRTC connection",
            Esperando::Video => "the first video frame",
            Esperando::Encendido => "the console to turn on",
        })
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

/// Id con forma de UUID v4 para mensajes y órdenes (no hace falta que sea criptográfico).
pub(crate) fn id_nuevo() -> String {
    use std::hash::{BuildHasher, Hasher};
    let azar = || {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
        );
        h.finish()
    };
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&azar().to_le_bytes());
    b[8..].copy_from_slice(&azar().to_le_bytes());
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

/// Directivas de `tracing` que la app agrega cuando el log va hasta `trace` (con `RUST_LOG`):
/// str0m y su ICE (crate `is`) escriben ahí cada paquete con las direcciones IP y las
/// credenciales ICE sin taparlas. Hasta `debug` las tapa la feature `pii` de str0m.
pub const LOG_TOPE: [&str; 5] = [
    "is=debug",
    "str0m=debug",
    "str0m_proto=debug",
    "sctp_proto=debug",
    "dimpl=debug",
];
