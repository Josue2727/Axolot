// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: Axolot abierto desde Steam (Ajustes → Sistema → Steam → «Agregar a Steam»).
//!
//! Con Steam Input encendido, Steam se queda con el mando real y le da al programa un mando
//! virtual tipo Xbox (USB `28de:11ff`). Con un DualSense eso significa perder la vibración HD,
//! los gatillos adaptativos, el giroscopio y el panel táctil: `crate::sdl` lo usa entonces como
//! un mando genérico (con los atajos de [`crate::atajos`]) y Ajustes avisa cómo apagarlo.
//! Los mandos Xbox y 8BitDo funcionan igual con Steam Input encendido o apagado.

use std::sync::atomic::{AtomicBool, Ordering};

/// Variables que pone Steam al abrir un juego, también un acceso directo que no es de Steam.
const VARIABLES: [&str; 4] = [
    "SteamGameId",
    "SteamOverlayGameId",
    "SteamClientLaunch",
    "SteamEnv",
];

/// ¿Lo abrió Steam?
pub fn bajo_steam() -> bool {
    VARIABLES
        .iter()
        .any(|v| std::env::var_os(v).is_some_and(|x| !x.is_empty()))
}

static DUALSENSE_POR_STEAM_INPUT: AtomicBool = AtomicBool::new(false);

/// ¿Llegó algún mando de PlayStation a través de Steam Input en esta sesión?
pub fn dualsense_por_steam_input() -> bool {
    DUALSENSE_POR_STEAM_INPUT.load(Ordering::Relaxed)
}

pub(crate) fn marcar_dualsense_por_steam_input() {
    DUALSENSE_POR_STEAM_INPUT.store(true, Ordering::Relaxed);
}

/// El mando virtual de Steam Input.
pub(crate) fn es_virtual(vid: u16, pid: u16) -> bool {
    vid == 0x28de && pid == 0x11ff
}

/// Deja en el registro si lo abrió Steam y lo que Steam le dice a SDL, para entender
/// problemas de mandos.
pub(crate) fn registrar_entorno() {
    if !bajo_steam() {
        return;
    }
    let ver = |v: &str| std::env::var(v).unwrap_or_else(|_| "-".into());
    tracing::info!(
        "steam: launched from Steam (SteamGameId={}, SteamAppId={}, controllers hidden from SDL={}, \
         virtual controller allowed={})",
        ver("SteamGameId"),
        ver("SteamAppId"),
        ver("SDL_GAMECONTROLLER_IGNORE_DEVICES"),
        ver("SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD"),
    );
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn reconoce_el_mando_virtual() {
        assert!(es_virtual(0x28de, 0x11ff));
        // El Steam Controller y el Deck no son el mando virtual.
        assert!(!es_virtual(0x28de, 0x1142));
        assert!(!es_virtual(0x054c, 0x0ce6));
    }
}
