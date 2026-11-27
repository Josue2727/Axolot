// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Retención de grabaciones: las partidas completas que grabó chiaki y tienen más de N días
//! van a la Papelera de reciclaje (se pueden recuperar). Solo las que chiaki apuntó en
//! `data\grabaciones-chiaki.txt`: nunca clips, resúmenes, versiones TikTok ni grabaciones de
//! tus juegos de PC. Apagado por defecto (`plus/retencion_dias` = 0).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

fn lista() -> PathBuf {
    crate::carpeta_datos().join("grabaciones-chiaki.txt")
}

/// Apunta una grabación hecha por chiaki.
pub fn apuntar(video: &Path) {
    use std::io::Write;
    let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(lista())
    else {
        return;
    };
    let _ = writeln!(f, "{}", video.display());
}

/// ¿Es una partida completa (no clip, resumen ni vertical)?
pub fn es_partida(p: &Path) -> bool {
    let nombre = p
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    matches!(ext.as_str(), "mp4" | "mkv" | "mov")
        && !nombre.starts_with("clip")
        && !nombre.contains("resumen")
        && !nombre.contains("vertical")
        && !crate::comprimir::es_temporal(p)
}

/// Grabaciones apuntadas que existen, son partidas completas y tienen más de `dias`.
pub fn caducadas(texto: &str, dias: u32, ahora: SystemTime) -> Vec<PathBuf> {
    if dias == 0 {
        return Vec::new();
    }
    let limite = Duration::from_secs(u64::from(dias) * 86_400);
    let mut v: Vec<PathBuf> = texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .filter(|p| es_partida(p))
        .filter(|p| {
            std::fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| ahora.duration_since(t).ok())
                .is_some_and(|edad| edad > limite)
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Manda a la Papelera (con aviso de Windows si algo no cabe y se fuera a borrar del todo).
pub(crate) fn a_la_papelera(rutas: &[PathBuf]) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
        FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW,
    };
    // Lista de rutas separadas por NUL y terminada en doble NUL.
    let mut desde: Vec<u16> = Vec::new();
    for r in rutas {
        desde.extend(r.as_os_str().encode_wide_compat());
        desde.push(0);
    }
    desde.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(desde.as_ptr()),
        fFlags: (FOF_ALLOWUNDO
            | FOF_NOCONFIRMATION
            | FOF_SILENT
            | FOF_NOERRORUI
            | FOF_WANTNUKEWARNING)
            .0 as u16,
        ..Default::default()
    };
    // SAFETY: estructura inicializada; `desde` vive durante la llamada.
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 {
        return Err(format!("the Recycle Bin returned code {r}"));
    }
    if op.fAnyOperationsAborted.as_bool() {
        return Err("canceled".into());
    }
    Ok(())
}

trait AnchoCompat {
    fn encode_wide_compat(&self) -> Vec<u16>;
}

impl AnchoCompat for std::ffi::OsStr {
    fn encode_wide_compat(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().collect()
    }
}

/// Aplica la retención. Devuelve (cuántas, bytes) enviadas a la Papelera.
pub fn aplicar(dias: u32) -> Result<(usize, u64), String> {
    let texto = std::fs::read_to_string(lista()).unwrap_or_default();
    let viejas = caducadas(&texto, dias, SystemTime::now());
    if viejas.is_empty() {
        return Ok((0, 0));
    }
    let bytes: u64 = viejas
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum();
    // Con cada partida, su archivo de marcas.
    let mut rutas = viejas.clone();
    rutas.extend(
        viejas
            .iter()
            .map(|v| crate::marcas::ruta_marcas(v))
            .filter(|m| m.is_file()),
    );
    a_la_papelera(&rutas)?;
    // La lista se queda con las que siguen existiendo.
    let quedan: String = texto
        .lines()
        .filter(|l| Path::new(l.trim()).is_file())
        .map(|l| format!("{}\n", l.trim()))
        .collect();
    let _ = std::fs::write(lista(), quedan);
    for v in &viejas {
        tracing::info!("plus: retention: moved to the Recycle Bin {}", v.display());
    }
    Ok((viejas.len(), bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Manda un archivo de prueba a la Papelera de verdad. `--ignored`.
    #[test]
    #[ignore]
    fn papelera_real() {
        let f = std::env::temp_dir().join(format!("chiaki-papelera-{}.txt", std::process::id()));
        std::fs::write(&f, b"prueba de chiaki").unwrap();
        a_la_papelera(std::slice::from_ref(&f)).unwrap();
        assert!(!f.exists());
    }

    #[test]
    fn solo_partidas_completas() {
        assert!(es_partida(Path::new(r"D:\V\AV1_2026-11-22_20-00-00.mp4")));
        assert!(!es_partida(Path::new(
            r"D:\V\Clip AV1_2026-11-22_20-00-00.mp4"
        )));
        assert!(!es_partida(Path::new(r"D:\V\AV1_x resumen.mp4")));
        assert!(!es_partida(Path::new(r"D:\T\Clip AV1_x vertical.mp4")));
        assert!(!es_partida(Path::new(r"D:\V\AV1_x marcas.txt")));
    }

    #[test]
    fn caducan_solo_las_viejas_apuntadas() {
        let dir = std::env::temp_dir().join(format!("chiaki-retencion-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vieja = dir.join("AV1_vieja.mp4");
        let clip = dir.join("Clip AV1_vieja.mp4");
        std::fs::write(&vieja, b"x").unwrap();
        std::fs::write(&clip, b"x").unwrap();
        let texto = format!(
            "{}\n{}\n{}\n",
            vieja.display(),
            clip.display(),
            dir.join("no-existe.mp4").display()
        );
        let en_40_dias = SystemTime::now() + Duration::from_secs(40 * 86_400);
        assert_eq!(caducadas(&texto, 30, en_40_dias), vec![vieja.clone()]);
        assert!(caducadas(&texto, 30, SystemTime::now()).is_empty());
        assert!(caducadas(&texto, 0, en_40_dias).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
