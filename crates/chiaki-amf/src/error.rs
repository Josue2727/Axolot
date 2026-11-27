// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Errores del crate, con el código `AMF_RESULT` cuando el fallo viene del runtime.

use std::fmt;

use crate::sys;

/// Error de `chiaki-amf`. Ninguna función del crate entra en pánico por falta de GPU AMD o de
/// runtime: todo sale por aquí.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// No se pudo cargar `amfrt64.dll` (no hay driver AMD instalado, o no es Windows).
    RuntimeNoDisponible(String),
    /// El runtime cargó pero le falta una función exportada.
    SimboloFaltante(&'static str),
    /// El dispositivo D3D11 no es de AMD (id de fabricante PCI distinto de 0x1002).
    NoEsAmd {
        /// Id de fabricante del adaptador (0x10DE NVIDIA, 0x8086 Intel...).
        fabricante: u32,
    },
    /// El puntero recibido no es del tipo COM esperado (o es nulo).
    PunteroInvalido(&'static str),
    /// La textura de entrada no cumple lo pedido (tamaño, formato o dispositivo).
    TexturaIncompatible(String),
    /// Parámetro fuera de rango.
    Parametro(&'static str),
    /// Una llamada a AMF devolvió un `AMF_RESULT` distinto de `AMF_OK`.
    Amf {
        /// Método de AMF que falló.
        llamada: &'static str,
        /// Código `AMF_RESULT` devuelto.
        codigo: i32,
    },
    /// AMF rechazó una propiedad (`SetProperty`/`GetProperty`).
    Propiedad {
        /// Nombre de la propiedad en AMF (p. ej. `"HQSOutputSize"`).
        nombre: &'static str,
        /// Código `AMF_RESULT` devuelto.
        codigo: i32,
    },
}

impl Error {
    /// El código `AMF_RESULT`, si el error viene del runtime.
    pub fn codigo(&self) -> Option<i32> {
        match self {
            Error::Amf { codigo, .. } | Error::Propiedad { codigo, .. } => Some(*codigo),
            _ => None,
        }
    }

    pub(crate) fn amf(llamada: &'static str, codigo: i32) -> Self {
        Error::Amf { llamada, codigo }
    }
}

/// Nombre simbólico de un `AMF_RESULT` (p. ej. `"AMF_INPUT_FULL"`).
pub fn nombre_resultado(codigo: i32) -> &'static str {
    usize::try_from(codigo)
        .ok()
        .and_then(|i| sys::NOMBRES_RESULTADO.get(i).copied())
        .unwrap_or("unknown AMF_RESULT")
}

/// Explicación en español de un `AMF_RESULT`.
pub fn descripcion_resultado(codigo: i32) -> &'static str {
    match nombre_resultado(codigo) {
        "AMF_OK" => "success",
        "AMF_FAIL" => "generic failure",
        "AMF_UNEXPECTED" => "unexpected error",
        "AMF_ACCESS_DENIED" => "access denied",
        "AMF_INVALID_ARG" => "invalid argument",
        "AMF_OUT_OF_RANGE" => "value out of range",
        "AMF_OUT_OF_MEMORY" => "out of memory",
        "AMF_INVALID_POINTER" => "invalid pointer",
        "AMF_NO_INTERFACE" => "requested interface does not exist",
        "AMF_NOT_IMPLEMENTED" => "not implemented",
        "AMF_NOT_SUPPORTED" => "not supported by this GPU or driver",
        "AMF_NOT_FOUND" => "not found (no such component or property)",
        "AMF_ALREADY_INITIALIZED" => "already initialized",
        "AMF_NOT_INITIALIZED" => "not initialized",
        "AMF_INVALID_FORMAT" => "invalid data format",
        "AMF_WRONG_STATE" => "wrong state for this operation",
        "AMF_FILE_NOT_OPEN" => "could not open the file",
        "AMF_NO_DEVICE" => "no device",
        "AMF_DIRECTX_FAILED" => "DirectX failed",
        "AMF_OPENCL_FAILED" => "OpenCL failed",
        "AMF_EOF" => "end of data",
        "AMF_REPEAT" => "repeat: no output yet, or the input must be resubmitted",
        "AMF_INPUT_FULL" => "input queue is full; drain output first",
        "AMF_RESOLUTION_CHANGED" => "resolution changed; reinitialize",
        "AMF_RESOLUTION_UPDATED" => "resolution updated",
        "AMF_INVALID_DATA_TYPE" => "invalid data type",
        "AMF_INVALID_RESOLUTION" => "invalid resolution",
        "AMF_CODEC_NOT_SUPPORTED" => "codec not supported",
        "AMF_SURFACE_FORMAT_NOT_SUPPORTED" => "surface format not supported",
        "AMF_SURFACE_MUST_BE_SHARED" => "surface must be shared",
        "AMF_NEED_MORE_INPUT" => "more input needed to produce output",
        "AMF_VULKAN_FAILED" => "Vulkan failed",
        "unknown AMF_RESULT" => "unknown code",
        _ => "AMF runtime error",
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::RuntimeNoDisponible(detalle) => {
                write!(
                    f,
                    "could not load the AMD AMF runtime (amfrt64.dll): {detalle}"
                )
            }
            Error::SimboloFaltante(nombre) => {
                write!(f, "the AMF runtime does not export {nombre}")
            }
            Error::NoEsAmd { fabricante } => write!(
                f,
                "the D3D11 device is not AMD (vendor 0x{fabricante:04X}); AMF only \
                 works on Radeon GPUs"
            ),
            Error::PunteroInvalido(que) => write!(f, "invalid pointer: expected {que}"),
            Error::TexturaIncompatible(detalle) => write!(f, "incompatible texture: {detalle}"),
            Error::Parametro(detalle) => write!(f, "invalid parameter: {detalle}"),
            Error::Amf { llamada, codigo } => write!(
                f,
                "AMF {llamada} failed with {} ({codigo}): {}",
                nombre_resultado(*codigo),
                descripcion_resultado(*codigo)
            ),
            Error::Propiedad { nombre, codigo } => write!(
                f,
                "AMF rejected property {nombre} with {} ({codigo}): {}",
                nombre_resultado(*codigo),
                descripcion_resultado(*codigo)
            ),
        }
    }
}

impl std::error::Error for Error {}

/// Convierte un `AMF_RESULT` en `Result`.
pub(crate) fn comprobar(llamada: &'static str, codigo: i32) -> Result<(), Error> {
    if codigo == sys::AMF_OK {
        Ok(())
    } else {
        Err(Error::amf(llamada, codigo))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nombres_y_descripciones() {
        assert_eq!(nombre_resultado(0), "AMF_OK");
        assert_eq!(nombre_resultado(25), "AMF_INPUT_FULL");
        assert_eq!(nombre_resultado(44), "AMF_NEED_MORE_INPUT");
        assert_eq!(nombre_resultado(-1), "unknown AMF_RESULT");
        assert_eq!(nombre_resultado(1000), "unknown AMF_RESULT");
        assert_eq!(
            descripcion_resultado(10),
            "not supported by this GPU or driver"
        );
        // Los códigos que maneja este crate tienen texto propio, no el genérico.
        for codigo in [
            sys::AMF_OK,
            sys::AMF_FAIL,
            sys::AMF_INVALID_ARG,
            sys::AMF_NOT_SUPPORTED,
            sys::AMF_NOT_FOUND,
            sys::AMF_NO_DEVICE,
            sys::AMF_DIRECTX_FAILED,
            sys::AMF_EOF,
            sys::AMF_REPEAT,
            sys::AMF_INPUT_FULL,
            sys::AMF_NEED_MORE_INPUT,
        ] {
            assert_ne!(
                descripcion_resultado(codigo),
                "AMF runtime error",
                "{codigo}"
            );
        }
    }

    #[test]
    fn mensaje_incluye_codigo_y_texto() {
        let e = Error::amf("Init", sys::AMF_NOT_SUPPORTED);
        assert_eq!(e.codigo(), Some(10));
        let texto = e.to_string();
        assert!(texto.contains("Init"), "{texto}");
        assert!(texto.contains("AMF_NOT_SUPPORTED (10)"), "{texto}");
        assert!(texto.contains("not supported"), "{texto}");
        assert_eq!(Error::NoEsAmd { fabricante: 0x10DE }.codigo(), None);
        assert!(Error::NoEsAmd { fabricante: 0x10DE }
            .to_string()
            .contains("0x10DE"));
    }

    #[test]
    fn comprobar_ok_y_error() {
        assert_eq!(comprobar("X", 0), Ok(()));
        assert_eq!(comprobar("X", 24), Err(Error::amf("X", 24)));
    }
}
