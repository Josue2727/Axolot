// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: cerrar Steam un momento y volver a abrirlo, para cambiar archivos que Steam lee al
//! abrirse y reescribe al cerrarse (`shortcuts.vdf`, `localconfig.vdf`).
//!
//! Como Steam ROM Manager (`src/lib/helpers/steam/stop-start-steam.ts`): `steam.exe -shutdown`,
//! esperar a que no quede el proceso, 2 s más para que termine de escribir, y abrirlo con
//! `-silent` (a la bandeja, sin la ventana de la biblioteca). Solo en Windows: en Linux Steam
//! puede ser la sesión entera (Steam Deck en modo juego) y no se cierra desde aquí.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::SteamError;

/// Cuánto se espera a que Steam se cierre (Steam ROM Manager espera lo mismo).
pub const ESPERA_AL_CERRAR: Duration = Duration::from_secs(60);
/// Lo que se espera después de que el proceso ya no está.
const MARGEN: Duration = Duration::from_secs(2);

/// ¿Se puede cerrar y abrir Steam desde Axolot en este sistema?
pub const fn se_puede() -> bool {
    cfg!(windows)
}

/// Cierra Steam si está abierto y espera a que termine. `corriendo` dice si el proceso de
/// Steam sigue ahí. `Ok(true)` si lo cerró, `Ok(false)` si no estaba abierto.
pub fn cerrar(steam_dir: &Path, corriendo: &dyn Fn() -> bool, espera: Duration) -> Result<bool, SteamError> {
    if !corriendo() {
        return Ok(false);
    }
    if !se_puede() {
        return Err(SteamError::Unsupported("closing Steam".into()));
    }
    let exe = steam_dir.join("steam.exe");
    tracing::info!("steam: asking Steam to shut down");
    std::process::Command::new(&exe)
        .arg("-shutdown")
        // Steam escribe su registro en la consola de quien lo abre: aquí no hace falta.
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| SteamError::Io { path: exe.clone(), source: e })?;
    let inicio = Instant::now();
    while corriendo() {
        if inicio.elapsed() > espera {
            tracing::warn!("steam: still running after {} s", espera.as_secs());
            return Err(SteamError::StillRunning { secs: espera.as_secs() });
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    std::thread::sleep(MARGEN);
    tracing::info!("steam: closed after {:.1} s", inicio.elapsed().as_secs_f32());
    Ok(true)
}

/// Abre Steam en la bandeja (`-silent`), sin la ventana de la biblioteca.
pub fn abrir(steam_dir: &Path) -> Result<(), SteamError> {
    if !se_puede() {
        return Err(SteamError::Unsupported("starting Steam".into()));
    }
    let exe = steam_dir.join("steam.exe");
    std::process::Command::new(&exe)
        .arg("-silent")
        // Steam escribe su registro en la consola de quien lo abre: aquí no hace falta.
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| SteamError::Io { path: exe.clone(), source: e })?;
    tracing::info!("steam: started again");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn sin_steam_abierto_no_hace_nada() {
        let r = cerrar(Path::new("no-existe"), &|| false, Duration::from_millis(10));
        assert!(matches!(r, Ok(false)));
    }

    #[cfg(windows)]
    #[test]
    fn sin_steam_exe_falla_sin_esperar() {
        let vueltas = Cell::new(0);
        let r = cerrar(
            Path::new("C:\\no-existe-steam"),
            &|| {
                vueltas.set(vueltas.get() + 1);
                true
            },
            Duration::from_millis(10),
        );
        assert!(matches!(r, Err(SteamError::Io { .. })));
        assert_eq!(vueltas.get(), 1);
    }
}
