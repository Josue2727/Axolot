// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! Vibración HD del DualSense en Linux: **pendiente**. En Windows va por waveOut al dispositivo
//! de audio de 4 canales del mando; en Linux ese dispositivo es una tarjeta ALSA/PipeWire
//! («DualSense Wireless Controller») y chiaki-ng le escribe con SDL. Mientras tanto
//! [`HapticsPlayer::open`] falla y la sesión usa la vibración clásica (rumble).

use super::NativeError;

/// 10 ms @ 3000 Hz Stereo S16 = 120 Byte (igual que en Windows).
pub const HAPTICS_FRAME_BYTES: usize = 120;

/// Salida de vibración HD. En Linux todavía no se puede abrir.
pub struct HapticsPlayer {
    _no_construible: (),
}

impl HapticsPlayer {
    /// Siempre `Err` por ahora (ver la documentación del módulo).
    pub fn open() -> Result<Self, NativeError> {
        Err(NativeError::Audio(
            "DualSense haptics are not implemented on this platform yet".into(),
        ))
    }

    pub fn device_name(&self) -> &str {
        ""
    }

    pub fn push_haptics_frame(&self, _buf: &[u8]) -> Result<(), NativeError> {
        Err(NativeError::Unsupported("haptics"))
    }

    pub fn frames_pushed(&self) -> usize {
        0
    }

    pub fn close(self) {}
}

impl std::fmt::Debug for HapticsPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HapticsPlayer").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todavia_no_abre() {
        assert!(HapticsPlayer::open().is_err());
    }
}
