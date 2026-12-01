// SPDX-License-Identifier: AGPL-3.0-only
// chiaki-input: Gamepad/Tastatur-Eingabe für den chiaki-ng-Rust-Port (Windows-only).
//
// Port der Input-Teile von chiaki-ng:
//   - gui/src/controllermanager.cpp (SDL-Controller-Handling) -> gamepad.rs (gilrs) +
//     dualsense.rs (native hidapi für DualSense/DualShock4 — gilrs benutzt unter
//     Windows nur XInput und sieht Sony-Pads deshalb gar nicht)
//   - gui/src/settings.cpp (Tastatur-Mapping "keymap/...") + streamsession.cpp
//     (HandleKeyboardEvent) -> keyboard.rs
//   - ViGEm-DS4-Emulation -> vigem.rs (XInput/DS4-Virtual-Controller für
//     Steam/XInput-Spiele)
//
// Kein unsafe im gesamten Crate: gilrs/hidapi/vigem-client sind safe-Wrappers, die
// Haptics-Ausgabe benutzt die sicheren windows-crate-Bindings (FFI-Details in
// dualsense::haptics::ffi, dort mit Modul-Attribut freigegeben).

#![deny(unsafe_code)]

pub mod atajos;
// Extra: asignación de controles (pantalla «Configurar controles…»).
pub mod asignacion;
// Extra: batería de los mandos (DualSense y SDL3).
pub mod bateria;
pub mod dualsense;
// Extra: el hilo que manda el mando a la consola cada 4 ms.
pub mod envio;
pub mod gamepad;
pub mod keyboard;
/// Extra: el mouse como stick (mouse y teclado).
pub mod raton;
// Extra: Raw Input y ClipCursor (Win32), otra excepción a deny(unsafe_code).
#[cfg(windows)]
#[allow(unsafe_code)]
pub mod raton_win;
// Extra: háptica → vibración, compartida por el stream y el modo mando de la capturadora.
pub mod rumble;
// Extra: FFI con SDL3.dll (cargada en tiempo de ejecución), única excepción a deny(unsafe_code).
#[allow(unsafe_code)]
pub mod sdl;
// Extra: Axolot abierto desde Steam (Steam Input).
pub mod steam;
// ViGEm (mando virtual) es un driver de Windows; en Linux el equivalente sería uinput.
#[cfg(windows)]
pub mod vigem;

pub use dualsense::haptics::HapticsPlayer;
pub use dualsense::{DualSenseDevice, DualSenseManager, NativeError};
pub use gamepad::{DeviceId, GamepadDeviceInfo, GamepadEvent, GamepadManager};
pub use keyboard::{ButtonOrAxis, Key, KeyboardMapper};
#[cfg(windows)]
pub use vigem::{VirtualDs4, VirtualXbox360};

use chiaki_core::controller::ControllerState;

/// Fehler-Typ der Crate (Konvention: ein Error-Enum pro Crate, thiserror).
#[derive(Debug, thiserror::Error)]
pub enum InputError {
    #[error("gilrs error: {0}")]
    Gilrs(String),
    #[error("hidapi error: {0}")]
    Hid(#[from] hidapi::HidError),
    #[error("ViGEm error: {0}")]
    Vigem(String),
    #[error("Haptics audio error: {0}")]
    Audio(String),
    #[error("{0}")]
    Other(String),
}

/// Kombiniert mehrere Controller-States wie `chiaki_controller_state_or()`
/// (Comfort-Funktion für die Session, die Gamepad + DualSense + Tastatur
/// zusammenführt — wie StreamSession::SendFeedbackState im C++).
pub fn combine_states(states: &[ControllerState]) -> ControllerState {
    let mut out = ControllerState::default();
    for s in states {
        out = ControllerState::or(&out, s);
    }
    out
}

/// Extra (chiaki-ng #894): quita los dedos del touchpad y deja el clic. Hay juegos
/// que reaccionan con solo apoyar el dedo (en GTA 6 se abre el mapa).
pub fn sin_toques(state: &mut ControllerState) {
    for t in &mut state.touches {
        t.id = -1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chiaki_core::controller::{BUTTON_CROSS, BUTTON_PS, BUTTON_TOUCHPAD};

    #[test]
    fn sin_toques_deja_el_clic() {
        let mut s = ControllerState::default();
        s.buttons = BUTTON_TOUCHPAD;
        assert!(s.start_touch(100, 200) >= 0);
        sin_toques(&mut s);
        assert!(s.touches.iter().all(|t| t.id == -1));
        assert_eq!(s.buttons, BUTTON_TOUCHPAD);
    }

    #[test]
    fn combine_states_or_semantics() {
        let mut a = ControllerState::default();
        let mut b = ControllerState::default();
        a.buttons = BUTTON_CROSS;
        b.buttons = BUTTON_PS;
        b.r2_state = 0xff;

        let out = combine_states(&[a, b]);
        assert_eq!(out.buttons, BUTTON_CROSS | BUTTON_PS);
        assert_eq!(out.r2_state, 0xff);
    }
}
