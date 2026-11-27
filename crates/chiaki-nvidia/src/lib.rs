// SPDX-License-Identifier: AGPL-3.0-only
// Extra: crate nuevo de Axolot.
//! Lo que Axolot necesita de la GPU para sacarle partido a una NVIDIA, sin SDK ni DLL propias:
//!
//! - [`adaptador`]: qué GPU usar. En un PC con gráficos integrados y una tarjeta dedicada se
//!   elige la de alto rendimiento a propósito (antes se usaba la primera de la lista, que
//!   Windows puede cambiar con la preferencia de gráficos de cada app).
//! - [`rtx`]: **RTX Video** del driver NVIDIA: superresolución (VSR) y SDR → HDR («TrueHDR»)
//!   con la extensión de NVIDIA del procesador de video de D3D11, la misma que usan VLC, mpv
//!   y Chrome. Solo hace falta el driver (530+ para VSR, 545+ para HDR) y una GeForce RTX.
//! - [`hdr`]: si el monitor donde está una ventana está en HDR, su brillo máximo y el nivel de
//!   blanco SDR que eligió el usuario en Windows.
//! - [`resumen`]: qué GPU usa Axolot y qué tiene, para Ajustes.
//!
//! DLSS no está aquí a propósito: necesita vectores de movimiento y profundidad del juego, y
//! Axolot solo recibe video (ver `docs/NVIDIA.md`).
//!
//! La API pública no expone tipos del crate `windows`: recibe y devuelve punteros COM crudos
//! (`*mut c_void`) a `ID3D11Device` / `ID3D11Texture2D` / `IDXGIAdapter1`, como `chiaki-amf`,
//! para que la usen crates con versiones distintas de `windows`.

#![warn(missing_docs)]

pub mod adaptador;
mod error;
// HDR de cada monitor y RTX Video son de DXGI/D3D11: solo Windows. En Linux, `rtx` solo trae
// el tipo que usa el resumen, y el resumen sale de `/sys/class/drm` (ver `linux/`).
#[cfg(windows)]
pub mod hdr;
#[cfg_attr(not(windows), path = "linux/resumen.rs")]
pub mod resumen;
#[cfg_attr(not(windows), path = "linux/rtx.rs")]
pub mod rtx;

pub use error::Error;
