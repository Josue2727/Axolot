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

fn videos_del_usuario() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Videos")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junto_a_grabaciones_o_dentro() {
        assert_eq!(
            base_de(Path::new(r"D:\Videos\OBS\Grabaciones")),
            Path::new(r"D:\Videos\OBS")
        );
        assert_eq!(
            base_de(Path::new(r"C:\Users\ana\Videos\Recordings")),
            Path::new(r"C:\Users\ana\Videos")
        );
        assert_eq!(
            base_de(Path::new(r"C:\Users\ana\Videos")),
            Path::new(r"C:\Users\ana\Videos")
        );
        // En la raíz de un disco no se sube más.
        assert_eq!(
            base_de(Path::new(r"E:\Grabaciones")),
            Path::new(r"E:\Grabaciones")
        );
    }
}
