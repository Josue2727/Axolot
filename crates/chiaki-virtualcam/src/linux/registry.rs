// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! Estado e inicio automático de la cámara virtual, en Linux. Misma API que en Windows:
//!
//! * Disponible: el módulo del kernel **v4l2loopback** está cargado (`/sys/module/v4l2loopback`).
//!   Lo instala el paquete de la distro (DKMS) y se carga con
//!   `modprobe v4l2loopback exclusive_caps=1 card_label="Axolot"`, como hace OBS.
//! * Inicio automático: `~/.config/autostart/axolot-virtualcam.desktop` (especificación XDG
//!   Autostart). Dentro de Flatpak hará falta el portal Background (pendiente).

use std::path::PathBuf;

/// ¿Está cargado v4l2loopback? (Sin él no hay cámara virtual en Linux.)
pub fn obs_virtualcam_available() -> bool {
    std::path::Path::new("/sys/module/v4l2loopback").is_dir()
}

const NOMBRE_DESKTOP: &str = "axolot-virtualcam.desktop";

/// `$XDG_CONFIG_HOME/autostart/axolot-virtualcam.desktop` (o `~/.config/...`).
fn ruta_autostart() -> Result<PathBuf, String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or_else(|| "cannot find the config folder (no HOME)".to_string())?;
    Ok(config.join("autostart").join(NOMBRE_DESKTOP))
}

/// Contenido del `.desktop` de inicio automático (exe propio + modo sin ventana).
fn contenido_desktop(exe: &std::path::Path) -> String {
    // La especificación pide comillas dobles si la ruta tiene espacios u otros caracteres
    // reservados; dentro de ellas se escapan `"`, `` ` ``, `$` y `\`.
    let mut ruta = String::new();
    for c in exe.display().to_string().chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            ruta.push('\\');
        }
        ruta.push(c);
    }
    format!(
        "[Desktop Entry]\nType=Application\nName=Axolot Virtual Camera\n\
         Exec=\"{ruta}\" --virtualcam\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"
    )
}

/// Pone o quita el inicio automático. Solo toca el `.desktop`; el INI lo guarda quien llama.
pub fn set_autostart(enable: bool) -> Result<(), String> {
    let ruta = ruta_autostart()?;
    if enable {
        let exe = own_exe()?;
        if let Some(dir) = ruta.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
        }
        std::fs::write(&ruta, contenido_desktop(&exe))
            .map_err(|err| format!("autostart entry failed: {err}"))?;
        tracing::info!("Autostart set: {}", ruta.display());
    } else {
        // Si no estaba, no es un error (idempotente, como en Windows).
        let _ = std::fs::remove_file(&ruta);
        tracing::info!("Autostart removed: {}", ruta.display());
    }
    Ok(())
}

/// ¿Está el `.desktop` de inicio automático (sin mirar el INI)?
pub fn autostart_active() -> bool {
    ruta_autostart().is_ok_and(|r| r.is_file())
}

/// Eigenes exe-Verzeichnis (für Doku-/Anzeigezwecke im Headless-Runner).
pub fn own_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|err| format!("cannot determine our own exe path: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_con_comillas_y_modo_sin_ventana() {
        let d = contenido_desktop(std::path::Path::new("/opt/Mis Juegos/axolot"));
        assert!(
            d.contains("Exec=\"/opt/Mis Juegos/axolot\" --virtualcam\n"),
            "{d}"
        );
        let d = contenido_desktop(std::path::Path::new("/tmp/a$b"));
        assert!(d.contains("Exec=\"/tmp/a\\$b\" --virtualcam"), "{d}");
    }
}
