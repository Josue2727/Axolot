// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Carpetas de vídeo de los extras, sacadas de la carpeta de grabación de OBS (`RecFilePath` del
//! perfil). Si esa carpeta se llama «Grabaciones» (o «Recordings»), las demás van a su lado:
//! `…\OBS\Grabaciones` → `…\OBS\TikTok`, `…\OBS\YouTube`, `…\OBS\Redes`. Si no, van dentro de
//! ella. Sin perfil de OBS se usa `Vídeos` del usuario, que es lo que OBS trae de fábrica.
//!
//! Ninguna ruta es fija: todas salen del perfil activo de OBS, de lo que el usuario eligió en
//! Ajustes o de la carpeta de videos del sistema.

use std::path::{Path, PathBuf};

/// Donde OBS deja las partidas y los clips.
pub fn grabaciones() -> PathBuf {
    crate::obs::perfil()
        .and_then(|p| p.carpeta)
        .unwrap_or_else(videos_del_usuario)
}

/// Carpeta de la que cuelgan TikTok, YouTube y Redes.
pub fn base() -> PathBuf {
    base_de(&grabaciones())
}

/// Versiones verticales (TikTok, Reels, Shorts).
pub fn tiktok() -> PathBuf {
    base().join("TikTok")
}

/// Versiones 16:9 a 1440p para YouTube.
pub fn youtube() -> PathBuf {
    base().join("YouTube")
}

/// Clips de los mejores momentos (`--momentos`).
pub fn redes() -> PathBuf {
    base().join("Redes")
}

/// La carpeta madre si la de grabación se llama «Grabaciones»/«Recordings» (y no es la raíz
/// de un disco); si no, la propia carpeta de grabación.
pub fn base_de(grabaciones: &Path) -> PathBuf {
    let por_nombre = grabaciones
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| {
            n.eq_ignore_ascii_case("Grabaciones") || n.eq_ignore_ascii_case("Recordings")
        });
    match grabaciones.parent() {
        Some(madre) if por_nombre && madre.parent().is_some() => madre.to_path_buf(),
        _ => grabaciones.to_path_buf(),
    }
}

/// Donde van los clips: la carpeta que eligió el usuario en Ajustes (si eligió una) o la de
/// grabación de OBS.
pub fn clips(elegida: Option<&Path>) -> PathBuf {
    elegida
        .filter(|c| !c.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(grabaciones)
}

/// ¿Se puede guardar en `carpeta`? La crea si falta y prueba a escribir un archivo vacío (que
/// borra). Falla con el disco desconectado o lleno, sin permiso, o si es un archivo.
pub fn escribible(carpeta: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(carpeta)?;
    let prueba = carpeta.join(format!(".axolot-prueba-{}", std::process::id()));
    std::fs::write(&prueba, b"")?;
    let _ = std::fs::remove_file(&prueba);
    Ok(())
}

/// Linux: la carpeta de videos de `user-dirs.dirs` (la que cada idioma llama distinto, como
/// «Vídeos»), si no `~/Videos`.
#[cfg(not(windows))]
pub fn videos_del_usuario() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    std::fs::read_to_string(config.join("user-dirs.dirs"))
        .ok()
        .and_then(|t| videos_de_user_dirs(&t, &home))
        .unwrap_or_else(|| home.join("Videos"))
}

/// `XDG_VIDEOS_DIR="$HOME/Vídeos"` → `/home/x/Vídeos`.
#[cfg(any(not(windows), test))]
fn videos_de_user_dirs(texto: &str, home: &std::path::Path) -> Option<PathBuf> {
    let valor = texto
        .lines()
        .find_map(|l| l.trim().strip_prefix("XDG_VIDEOS_DIR="))?
        .trim()
        .trim_matches('"');
    let ruta = match valor.strip_prefix("$HOME") {
        Some(resto) => home.join(resto.trim_start_matches('/')),
        None => PathBuf::from(valor),
    };
    (ruta.is_absolute() && ruta != home).then_some(ruta)
}

/// Windows: la carpeta Videos del usuario según el sistema (la misma que usa OBS de fábrica),
/// aunque se haya movido a otro disco o la redirija OneDrive. Si falla, `%USERPROFILE%\Videos`.
#[cfg(windows)]
pub fn videos_del_usuario() -> PathBuf {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Videos, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    // SAFETY: la cadena la reserva el shell y se libera con CoTaskMemFree tras copiarla.
    let sistema = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Videos, KNOWN_FOLDER_FLAG(0), None)
            .ok()
            .and_then(|p| {
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            })
    };
    sistema
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Videos")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn videos_de_linux() {
        let home = std::env::temp_dir();
        let t = "# comentario\nXDG_DESKTOP_DIR=\"$HOME/Escritorio\"\nXDG_VIDEOS_DIR=\"$HOME/Vídeos\"\n";
        assert_eq!(videos_de_user_dirs(t, &home), Some(home.join("Vídeos")));
        // Solo `$HOME` quiere decir que no hay carpeta de videos.
        assert_eq!(videos_de_user_dirs("XDG_VIDEOS_DIR=\"$HOME/\"\n", &home), None);
        assert_eq!(videos_de_user_dirs("", &home), None);
    }

    /// Raíz del disco de la carpeta temporal (`C:\` o `/`): las rutas de prueba se arman desde
    /// ahí para valer en cualquier sistema.
    fn raiz() -> PathBuf {
        let t = std::env::temp_dir();
        t.ancestors().last().unwrap_or(&t).to_path_buf()
    }

    #[test]
    fn junto_a_grabaciones_o_dentro() {
        let videos = raiz().join("Datos").join("Vídeos de prueba");
        assert_eq!(
            base_de(&videos.join("OBS").join("Grabaciones")),
            videos.join("OBS")
        );
        assert_eq!(base_de(&videos.join("Recordings")), videos);
        assert_eq!(base_de(&videos), videos);
        // En la raíz de un disco no se sube más.
        let en_raiz = raiz().join("Grabaciones");
        assert_eq!(base_de(&en_raiz), en_raiz);
    }

    #[test]
    fn carpeta_de_clips_elegida_o_de_obs() {
        let elegida = std::env::temp_dir().join("Clips elegidos 🎮");
        assert_eq!(clips(Some(&elegida)), elegida);
        assert_eq!(clips(Some(Path::new(""))), clips(None));
    }

    #[test]
    fn comprueba_si_se_puede_escribir() {
        let dir = std::env::temp_dir().join(format!("axolot-escribible-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // La crea si falta (también con espacios y tildes).
        let nueva = dir.join("sub carpeta ñ");
        assert!(escribible(&nueva).is_ok());
        assert_eq!(
            std::fs::read_dir(&nueva).unwrap().count(),
            0,
            "no deja basura"
        );
        // Un archivo no sirve de carpeta.
        let archivo = dir.join("archivo");
        std::fs::write(&archivo, b"x").unwrap();
        assert!(escribible(&archivo).is_err());
        assert!(escribible(&archivo.join("dentro")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
