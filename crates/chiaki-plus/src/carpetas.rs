// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Carpetas de vídeo de los extras, sacadas de la carpeta de grabación de OBS (`RecFilePath` del
//! perfil). Si esa carpeta se llama «Grabaciones» (o «Recordings»), las demás van a su lado:
//! `…\OBS\Grabaciones` → `…\OBS\TikTok`, `…\OBS\YouTube`, `…\OBS\Redes`. Si no, van dentro de
//! ella. Sin perfil de OBS se usa `Vídeos` del usuario, que es lo que OBS trae de fábrica.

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

/// Linux: la carpeta de videos de `user-dirs.dirs` (la que cada idioma llama distinto, como
/// «Vídeos»), si no `~/Videos`.
#[cfg(not(windows))]
fn videos_del_usuario() -> PathBuf {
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

#[cfg(windows)]
fn videos_del_usuario() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Videos")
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

    #[test]
    fn junto_a_grabaciones_o_dentro() {
        assert_eq!(
            base_de(crate::ruta(r"D:\Videos\OBS\Grabaciones").as_path()),
            crate::ruta(r"D:\Videos\OBS").as_path()
        );
        assert_eq!(
            base_de(crate::ruta(r"C:\Users\ana\Videos\Recordings").as_path()),
            crate::ruta(r"C:\Users\ana\Videos").as_path()
        );
        assert_eq!(
            base_de(crate::ruta(r"C:\Users\ana\Videos").as_path()),
            crate::ruta(r"C:\Users\ana\Videos").as_path()
        );
        // En la raíz de un disco no se sube más.
        let raiz = if cfg!(windows) { r"E:\Grabaciones" } else { "/Grabaciones" };
        assert_eq!(base_de(Path::new(raiz)), Path::new(raiz));
    }
}
