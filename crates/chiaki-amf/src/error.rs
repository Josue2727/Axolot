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
        .unwrap_or("AMF_RESULT desconocido")
}

/// Explicación en español de un `AMF_RESULT`.
pub fn descripcion_resultado(codigo: i32) -> &'static str {
    match nombre_resultado(codigo) {
        "AMF_OK" => "correcto",
        "AMF_FAIL" => "fallo genérico",
        "AMF_UNEXPECTED" => "error inesperado",
        "AMF_ACCESS_DENIED" => "acceso denegado",
        "AMF_INVALID_ARG" => "argumento inválido",
        "AMF_OUT_OF_RANGE" => "valor fuera de rango",
        "AMF_OUT_OF_MEMORY" => "sin memoria",
        "AMF_INVALID_POINTER" => "puntero inválido",
        "AMF_NO_INTERFACE" => "la interfaz pedida no existe",
        "AMF_NOT_IMPLEMENTED" => "no implementado",
        "AMF_NOT_SUPPORTED" => "no soportado por esta GPU o este driver",
        "AMF_NOT_FOUND" => "no encontrado (componente o propiedad inexistente)",
        "AMF_ALREADY_INITIALIZED" => "ya estaba inicializado",
        "AMF_NOT_INITIALIZED" => "no inicializado",
        "AMF_INVALID_FORMAT" => "formato de datos inválido",
        "AMF_WRONG_STATE" => "estado incorrecto para esta operación",
        "AMF_FILE_NOT_OPEN" => "no se pudo abrir el archivo",
        "AMF_NO_DEVICE" => "no hay dispositivo",
        "AMF_DIRECTX_FAILED" => "falló DirectX",
        "AMF_OPENCL_FAILED" => "falló OpenCL",
        "AMF_EOF" => "fin de los datos",
        "AMF_REPEAT" => "repetir: aún no hay salida o hay que reenviar la entrada",
        "AMF_INPUT_FULL" => "la cola de entrada está llena; hay que sacar salida primero",
        "AMF_RESOLUTION_CHANGED" => "cambió la resolución; hay que reinicializar",
        "AMF_RESOLUTION_UPDATED" => "resolución actualizada",
        "AMF_INVALID_DATA_TYPE" => "tipo de dato inválido",
        "AMF_INVALID_RESOLUTION" => "resolución inválida",
        "AMF_CODEC_NOT_SUPPORTED" => "códec no soportado",
        "AMF_SURFACE_FORMAT_NOT_SUPPORTED" => "formato de superficie no soportado",
        "AMF_SURFACE_MUST_BE_SHARED" => "la superficie debe ser compartida",
        "AMF_NEED_MORE_INPUT" => "hace falta más entrada para producir salida",
        "AMF_VULKAN_FAILED" => "falló Vulkan",
        "AMF_RESULT desconocido" => "código desconocido",
        _ => "error del runtime AMF",
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::RuntimeNoDisponible(detalle) => {
                write!(
                    f,
                    "no se pudo cargar el runtime AMD AMF (amfrt64.dll): {detalle}"
                )
            }
            Error::SimboloFaltante(nombre) => {
                write!(f, "el runtime AMF no exporta la función {nombre}")
            }
            Error::NoEsAmd { fabricante } => write!(
                f,
                "el dispositivo D3D11 no es de AMD (fabricante 0x{fabricante:04X}); AMF solo \
                 funciona en GPU Radeon"
            ),
            Error::PunteroInvalido(que) => write!(f, "puntero inválido: se esperaba {que}"),
            Error::TexturaIncompatible(detalle) => write!(f, "textura incompatible: {detalle}"),
            Error::Parametro(detalle) => write!(f, "parámetro inválido: {detalle}"),
            Error::Amf { llamada, codigo } => write!(
                f,
                "AMF {llamada} falló con {} ({codigo}): {}",
                nombre_resultado(*codigo),
                descripcion_resultado(*codigo)
            ),
            Error::Propiedad { nombre, codigo } => write!(
                f,
                "AMF rechazó la propiedad {nombre} con {} ({codigo}): {}",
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
        assert_eq!(nombre_resultado(-1), "AMF_RESULT desconocido");
        assert_eq!(nombre_resultado(1000), "AMF_RESULT desconocido");
        assert_eq!(
            descripcion_resultado(10),
            "no soportado por esta GPU o este driver"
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
                "error del runtime AMF",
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
        assert!(texto.contains("no soportado"), "{texto}");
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
