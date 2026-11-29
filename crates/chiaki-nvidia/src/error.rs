// SPDX-License-Identifier: AGPL-3.0-only
// Extra: crate nuevo de Axolot.
//! Errores de `chiaki-nvidia`.

use std::fmt;

/// Lo que puede salir mal. Ninguno es fatal: quien llama apaga la función y sigue sin ella.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// El dispositivo D3D11 no es de una GPU NVIDIA (ni Intel, para la superresolución).
    NoEsNvidia {
        /// Id PCI del fabricante (0x1002 AMD, 0x8086 Intel...).
        fabricante: u32,
    },
    /// El driver no tiene la extensión pedida (driver viejo, GPU sin RTX o no es NVIDIA).
    SinExtension(&'static str),
    /// El procesador de video no acepta este formato o tamaño.
    Formato(String),
    /// Falló una llamada de D3D11/DXGI.
    D3d {
        /// Qué se estaba haciendo.
        paso: &'static str,
        /// El HRESULT.
        hr: i32,
    },
}

#[cfg(windows)]
impl Error {
    pub(crate) fn d3d(paso: &'static str) -> impl FnOnce(windows::core::Error) -> Error {
        move |e| Error::D3d {
            paso,
            hr: e.code().0,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoEsNvidia { fabricante } => {
                write!(f, "the GPU is not NVIDIA or Intel (vendor 0x{fabricante:04X})")
            }
            Error::SinExtension(cual) => write!(f, "the driver does not support {cual}"),
            Error::Formato(s) => write!(f, "unsupported format: {s}"),
            Error::D3d { paso, hr } => write!(f, "{paso}: HRESULT 0x{:08X}", *hr as u32),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn mensajes() {
        assert_eq!(
            Error::NoEsNvidia { fabricante: 0x1002 }.to_string(),
            "the GPU is not NVIDIA or Intel (vendor 0x1002)"
        );
        assert_eq!(
            Error::D3d {
                paso: "VideoProcessorBlt",
                hr: 0x8007_0057_u32 as i32
            }
            .to_string(),
            "VideoProcessorBlt: HRESULT 0x80070057"
        );
    }
}
