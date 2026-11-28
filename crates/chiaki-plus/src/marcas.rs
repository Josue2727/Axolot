// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Marcas de los momentos (F9 y reacciones) dentro de la grabación completa: al terminar se
//! escribe `<grabación> marcas.txt` junto al video, en formato de capítulos de YouTube
//! (`00:00 Inicio`, `12:34 Reacción`…), para encontrar lo bueno al editar o pegarlo en la
//! descripción. También el aviso de poco espacio en disco.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Lo que se apunta en cada marca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origen {
    /// F9.
    Manual,
    /// Momento automático (reacción en el micrófono).
    Reaccion,
}

impl Origen {
    pub fn etiqueta(self) -> &'static str {
        match self {
            Origen::Manual => "Clip (F9)",
            Origen::Reaccion => "Reacción",
        }
    }
}

/// `MM:SS` o `H:MM:SS` (como los capítulos de YouTube).
pub fn tiempo(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Texto del archivo de marcas. Los clips guardan los segundos de *antes* de pulsar, así
/// que la marca se adelanta `antes` para caer al principio de la jugada.
pub fn texto(marcas: &[(Duration, Origen)], antes: Duration) -> String {
    let mut t = String::from("00:00 Inicio\n");
    for (d, o) in marcas {
        let d = d.saturating_sub(antes).max(Duration::from_secs(1));
        t.push_str(&format!("{} {}\n", tiempo(d), o.etiqueta()));
    }
    t
}

/// Lee un archivo de marcas (lo que escribe [`texto`]), sin la línea «Inicio».
pub fn leer(texto: &str) -> Vec<(Duration, Origen)> {
    texto
        .lines()
        .filter_map(|l| {
            let (t, etiqueta) = l.trim().split_once(' ')?;
            let o = [Origen::Manual, Origen::Reaccion]
                .into_iter()
                .find(|o| o.etiqueta() == etiqueta.trim())?;
            let mut s = 0u64;
            for p in t.split(':') {
                s = s * 60 + p.parse::<u64>().ok()?;
            }
            Some((Duration::from_secs(s), o))
        })
        .collect()
}

/// La grabación completa de esta sesión: el video más nuevo de la carpeta que no sea un
/// clip (ver [`crate::clips::Reconocer`]), escrito desde que empezó.
pub fn grabacion_de(carpeta: &Path, desde: SystemTime) -> Option<PathBuf> {
    grabacion_entre(carpeta, desde, &crate::clips::Reconocer::ahora())
}

/// [`grabacion_de`] con los clips reconocidos por `clips`.
pub fn grabacion_entre(
    carpeta: &Path,
    desde: SystemTime,
    clips: &crate::clips::Reconocer,
) -> Option<PathBuf> {
    std::fs::read_dir(carpeta)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let m = e.metadata().ok()?;
            let creado = m.created().or_else(|_| m.modified()).ok()?;
            let temporal = crate::comprimir::es_temporal(&p);
            (m.is_file()
                && crate::clips::es_video(&p)
                && !clips.es_clip(&p)
                && !temporal
                && creado >= desde)
                .then_some((creado, p))
        })
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

/// `video.mp4` → `video marcas.txt`.
pub fn ruta_marcas(video: &Path) -> PathBuf {
    let base = video
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    video.with_file_name(format!("{base} marcas.txt"))
}

/// Bytes libres para un usuario normal en el sistema de archivos de esa carpeta (`statvfs`).
#[cfg(not(windows))]
#[allow(clippy::unnecessary_cast)] // los tipos de `statvfs` cambian según la arquitectura
pub fn espacio_libre(carpeta: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let ruta = std::ffi::CString::new(carpeta.as_os_str().as_bytes()).ok()?;
    // SAFETY: ruta terminada en NUL y salida válida durante la llamada.
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(ruta.as_ptr(), &mut s) } != 0 {
        return None;
    }
    Some((s.f_bavail as u64).saturating_mul(s.f_frsize as u64))
}

/// Bytes libres en la unidad de esa carpeta.
#[cfg(windows)]
pub fn espacio_libre(carpeta: &Path) -> Option<u64> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut libre = 0u64;
    // SAFETY: ruta terminada en NUL (HSTRING) y salida válida durante la llamada.
    unsafe {
        GetDiskFreeSpaceExW(
            &HSTRING::from(carpeta.as_os_str()),
            Some(&mut libre),
            None,
            None,
        )
        .ok()?;
    }
    Some(libre)
}

/// Aviso si queda poco sitio para grabar (`mbps` = tasa aproximada de la grabación).
pub fn aviso_espacio(libre: u64, mbps: f64) -> Option<String> {
    const GB: f64 = 1_000_000_000.0;
    let gb = libre as f64 / GB;
    let minutos = (libre as f64 * 8.0 / (mbps * 1_000_000.0) / 60.0).floor();
    (gb < 40.0).then(|| {
        chiaki_i18n::t!(
            "plus.markers.low_disk",
            gb = format!("{gb:.0}"),
            min = format!("{minutos:.0}")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatea_como_youtube() {
        assert_eq!(tiempo(Duration::from_secs(5)), "00:05");
        assert_eq!(tiempo(Duration::from_secs(754)), "12:34");
        assert_eq!(tiempo(Duration::from_secs(3723)), "1:02:03");
        let t = texto(
            &[
                (Duration::from_secs(20), Origen::Manual),
                (Duration::from_secs(3723), Origen::Reaccion),
            ],
            Duration::from_secs(30),
        );
        assert_eq!(t, "00:00 Inicio\n00:01 Clip (F9)\n1:01:33 Reacción\n");
        assert_eq!(
            leer(&t),
            vec![
                (Duration::from_secs(1), Origen::Manual),
                (Duration::from_secs(3693), Origen::Reaccion)
            ]
        );
        assert!(leer("basura\n12:xx Reacción\n").is_empty());
    }

    #[test]
    fn encuentra_la_grabacion_y_no_los_clips() {
        let dir = std::env::temp_dir().join(format!("chiaki-marcas-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let desde = SystemTime::now() - Duration::from_secs(5);
        // Nombres de fábrica de OBS: la grabación con la fecha y los clips con «Replay».
        std::fs::write(dir.join("2026-11-22 20-00-00.mkv"), b"x").unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(dir.join("Replay 2026-11-22 20-05-00.mkv"), b"x").unwrap();
        // Un clip que Axolot renombró con el juego (no empieza con el prefijo).
        let renombrado = dir.join("Astro Bot 2026-11-22 20-06-00.mkv");
        std::fs::write(&renombrado, b"x").unwrap();
        std::fs::write(dir.join("notas.txt"), b"x").unwrap();
        let clips = crate::clips::Reconocer::con("Replay", &format!("{}\n", renombrado.display()));
        let g = grabacion_entre(&dir, desde, &clips).unwrap();
        assert_eq!(g.file_name().unwrap(), "2026-11-22 20-00-00.mkv");
        assert_eq!(
            ruta_marcas(&g).file_name().unwrap(),
            "2026-11-22 20-00-00 marcas.txt"
        );
        assert!(
            grabacion_entre(&dir, SystemTime::now() + Duration::from_secs(60), &clips).is_none()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn avisa_con_poco_espacio() {
        assert!(aviso_espacio(500_000_000_000, 28.0).is_none());
        let a = aviso_espacio(21_000_000_000, 28.0).unwrap();
        assert!(a.contains("21 GB") && a.contains("100 min"), "{a}");
        assert!(espacio_libre(&std::env::temp_dir()).is_some_and(|b| b > 0));
    }
}
