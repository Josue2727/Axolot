//! SDK para hacer extensiones con código en Rust (mundo WIT 0.1, `wit/extension.wit`).
//!
//! Licencia: MIT OR Apache-2.0.
//!
//! Una extensión es un tipo que implementa [`Extension`] (todas sus funciones son opcionales) y
//! se exporta con [`exportar!`]:
//!
//! ```ignore
//! use extension_sdk::{avisos, Evento, Extension};
//!
//! struct Hola;
//!
//! impl Extension for Hola {
//!     fn al_evento(e: Evento) {
//!         if let Evento::ClipGuardado(clip) = e {
//!             avisos::notificar("Clip guardado", &clip.archivo);
//!         }
//!     }
//! }
//!
//! extension_sdk::exportar!(Hola);
//! ```
//!
//! Se compila para `wasm32-unknown-unknown` (no para `wasm32-wasip2`: la app no da WASI) y se
//! convierte en componente con `wasm-tools component new`. La guía tiene los pasos.
//!
//! Lo que hay: los eventos de las capacidades aceptadas, [`avisos`], [`almacen`], [`ajustes`] y
//! [`registro`]. Usar una interfaz sin pedir su capacidad en `extension.toml` hace que la app
//! rechace el paquete.

extern crate self as extension_sdk;

#[doc(hidden)]
pub use wit_bindgen as __wit_bindgen;

#[doc(hidden)]
pub mod bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "extension",
        pub_export_macro: true,
        export_macro_name: "__exportar_mundo",
        default_bindings_module: "extension_sdk::bindings",
        runtime_path: "extension_sdk::__wit_bindgen::rt",
    });
}

/// Las interfaces del mundo (para no escribir el nombre del paquete en cada sitio).
use bindings::axolot::extension as mundo;

pub use mundo::tipos::{CambioDeConsola, Clip, Consola, Estado, Evento, Sesion, SesionTerminada};

/// Una extensión. Todas las funciones son opcionales.
pub trait Extension {
    /// Al cargarse: al abrir la app, al activarla o al instalarla. Tiene hasta 1 s.
    fn iniciar() {}

    /// Un evento de las capacidades aceptadas. Tiene hasta 100 ms: lo que tarde más se corta, y
    /// si pasa seguido la app la desactiva.
    fn al_evento(_evento: Evento) {}

    /// El usuario cambió uno de sus ajustes (declarados en `extension.toml`). Tiene hasta 1 s.
    fn al_cambiar_ajuste(_clave: String, _valor: String) {}
}

/// Exporta el tipo que implementa [`Extension`]. Va una sola vez, en la raíz del crate.
#[macro_export]
macro_rules! exportar {
    ($tipo:ty) => {
        const _: () = {
            struct __Exportada;

            impl $crate::bindings::Guest for __Exportada {
                fn iniciar() {
                    <$tipo as $crate::Extension>::iniciar()
                }

                fn al_evento(e: $crate::Evento) {
                    <$tipo as $crate::Extension>::al_evento(e)
                }

                fn al_cambiar_ajuste(clave: ::std::string::String, valor: ::std::string::String) {
                    <$tipo as $crate::Extension>::al_cambiar_ajuste(clave, valor)
                }
            }

            $crate::bindings::__exportar_mundo!(__Exportada with_types_in $crate::bindings);
        };
    };
}

/// Avisos de la app (capacidad `notificar`). El título se corta en 80 caracteres y el texto en
/// 300; como mucho 5 por minuto.
pub mod avisos {
    pub fn notificar(titulo: &str, texto: &str) {
        super::mundo::avisos::notificar(titulo, texto);
    }
}

/// Datos propios que quedan entre sesiones y al actualizar la extensión (capacidad `almacen`).
/// Hasta 1 MiB en total, 256 claves y 64 KiB por valor. Las claves: de 1 a 64 caracteres de
/// `a-z`, `0-9`, `.`, `_` y `-`.
pub mod almacen {
    pub use super::mundo::almacen::Fallo;

    pub fn guardar(clave: &str, valor: &[u8]) -> Result<(), Fallo> {
        super::mundo::almacen::guardar(clave, valor)
    }

    pub fn leer(clave: &str) -> Option<Vec<u8>> {
        super::mundo::almacen::leer(clave)
    }

    pub fn borrar(clave: &str) {
        super::mundo::almacen::borrar(clave);
    }

    pub fn claves() -> Vec<String> {
        super::mundo::almacen::claves()
    }

    /// Un número guardado con [`guardar_numero`] (0 si no hay).
    pub fn numero(clave: &str) -> u64 {
        leer(clave)
            .and_then(|b| <[u8; 8]>::try_from(b.as_slice()).ok())
            .map(u64::from_le_bytes)
            .unwrap_or(0)
    }

    pub fn guardar_numero(clave: &str, n: u64) -> Result<(), Fallo> {
        guardar(clave, &n.to_le_bytes())
    }
}

/// Los valores de sus ajustes (capacidad `ajustes`), declarados en `[[ajustes]]` de
/// `extension.toml`. Los cambia el usuario; la extensión solo los lee.
pub mod ajustes {
    /// El valor como texto: `true`/`false`, un número, el `id` de una opción o el texto.
    pub fn valor(clave: &str) -> Option<String> {
        super::mundo::ajustes::valor(clave)
    }

    /// Un ajuste `interruptor`.
    pub fn interruptor(clave: &str) -> Option<bool> {
        match valor(clave)?.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    /// Un ajuste `numero`.
    pub fn numero(clave: &str) -> Option<i64> {
        valor(clave)?.parse().ok()
    }
}

/// El registro de la app, con el id de la extensión delante. Siempre disponible; cada línea se
/// corta en 500 caracteres y van como mucho 30 por minuto.
pub mod registro {
    pub fn escribir(texto: &str) {
        super::mundo::registro::escribir(texto);
    }
}
