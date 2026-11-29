// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! RTX Video en Linux: **no existe**. Es una extensión del procesador de video de D3D11 que el
//! driver NVIDIA solo tiene en Windows. Queda el tipo que usa [`crate::resumen`], siempre vacío.

/// Lo que dice el driver de RTX Video (en Linux nunca hay).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Soporte {
    /// RTX Video Super Resolution.
    pub superresolucion: bool,
    /// RTX Video HDR.
    pub hdr: bool,
    /// De quién es el driver (en Windows decide la extensión; aquí no se usa).
    pub fabricante: Fabricante,
}

/// De quién es el driver (como en Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fabricante {
    /// RTX Video.
    #[default]
    Nvidia,
    /// Superresolución de Intel.
    Intel,
}
