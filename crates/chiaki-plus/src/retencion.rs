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

/// ¿Es una partida completa (no clip, resumen ni vertical)? Los clips se reconocen por la
/// lista de Axolot y el prefijo del perfil de OBS, no por un nombre fijo.
pub fn es_partida(p: &Path, clips: &crate::clips::Reconocer) -> bool {
    let nombre = p
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    crate::clips::es_video(p)
        && !clips.es_clip(p)
        && !nombre.contains("resumen")
        && !nombre.contains("vertical")
        && !crate::comprimir::es_temporal(p)
}

/// Grabaciones apuntadas que existen, son partidas completas y tienen más de `dias`.
pub fn caducadas(
    texto: &str,
    dias: u32,
    ahora: SystemTime,
    clips: &crate::clips::Reconocer,
) -> Vec<PathBuf> {
    if dias == 0 {
        return Vec::new();
    }
    let limite = Duration::from_secs(u64::from(dias) * 86_400);
    let mut v: Vec<PathBuf> = texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .filter(|p| es_partida(p, clips))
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

/// Linux: a la papelera del escritorio (especificación XDG Trash, `~/.local/share/Trash`), que
/// GNOME, KDE y los demás muestran y dejan restaurar. Solo en el disco de la carpeta personal:
/// en otro disco haría falta su `.Trash-<uid>` (pendiente) y la partida se queda donde está.
#[cfg(not(windows))]
pub(crate) fn a_la_papelera(rutas: &[PathBuf]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    let papelera = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .ok_or("no home folder for the trash")?
        .join("Trash");
    let (archivos, info) = (papelera.join("files"), papelera.join("info"));
    std::fs::create_dir_all(&archivos)
        .and_then(|()| std::fs::create_dir_all(&info))
        .map_err(|e| format!("cannot create the trash: {e}"))?;
    let (a, m, d, h, mi, s) = crate::linux::hora_local();
    let fecha = format!("{a:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}");
    for r in rutas {
        let r = std::path::absolute(r).map_err(|e| e.to_string())?;
        let nombre = r.file_name().ok_or("path without a file name")?;
        // Un nombre libre en la papelera, reservado creando su `.trashinfo` en exclusiva.
        let mut reservado = None;
        for n in 1..1000 {
            let candidato = nombre_en_papelera(Path::new(nombre), n);
            let ficha = info.join(format!("{}.trashinfo", candidato.display()));
            if archivos.join(&candidato).exists() {
                continue;
            }
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&ficha) {
                Ok(f) => {
                    reservado = Some((candidato, ficha, f));
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("cannot write to the trash: {e}")),
            }
        }
        let (candidato, ficha, mut f) = reservado.ok_or("the trash is full of that name")?;
        let ruta = escapar_url(r.as_os_str().as_bytes());
        let movida = f
            .write_all(format!("[Trash Info]\nPath={ruta}\nDeletionDate={fecha}\n").as_bytes())
            .and_then(|()| std::fs::rename(&r, archivos.join(&candidato)));
        if let Err(e) = movida {
            let _ = std::fs::remove_file(&ficha);
            return Err(format!("{}: {e}", r.display()));
        }
    }
    Ok(())
}

/// `partida.mp4`, `partida.2.mp4`, `partida.3.mp4`… (como el gestor de archivos de GNOME).
#[cfg(any(not(windows), test))]
fn nombre_en_papelera(nombre: &Path, n: u32) -> PathBuf {
    if n == 1 {
        return nombre.to_path_buf();
    }
    let base = nombre.file_stem().unwrap_or(nombre.as_os_str()).to_string_lossy();
    match nombre.extension() {
        Some(ext) => PathBuf::from(format!("{base}.{n}.{}", ext.to_string_lossy())),
        None => PathBuf::from(format!("{base}.{n}")),
    }
}

/// Ruta escapada como URL (lo que pide `Path=` en el `.trashinfo`).
#[cfg(any(not(windows), test))]
fn escapar_url(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len());
    for &b in bytes {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            s.push(char::from(b));
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// Manda a la Papelera (con aviso de Windows si algo no cabe y se fuera a borrar del todo).
#[cfg(windows)]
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

#[cfg(windows)]
trait AnchoCompat {
    fn encode_wide_compat(&self) -> Vec<u16>;
}

#[cfg(windows)]
impl AnchoCompat for std::ffi::OsStr {
    fn encode_wide_compat(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().collect()
    }
}

/// Aplica la retención. Devuelve (cuántas, bytes) enviadas a la Papelera.
pub fn aplicar(dias: u32) -> Result<(usize, u64), String> {
    let texto = std::fs::read_to_string(lista()).unwrap_or_default();
    let viejas = caducadas(
        &texto,
        dias,
        SystemTime::now(),
        &crate::clips::Reconocer::ahora(),
    );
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
    // La lista se queda con las que siguen existiendo (y las de discos desconectados ahora).
    let _ = std::fs::write(lista(), crate::clips::lista_sin_borrados(&texto));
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
    fn papelera_de_linux() {
        assert_eq!(
            escapar_url("/home/ana/Vídeos/partida 1.mkv".as_bytes()),
            "/home/ana/V%C3%ADdeos/partida%201.mkv"
        );
        assert_eq!(
            nombre_en_papelera(Path::new("partida_1.mkv"), 1),
            PathBuf::from("partida_1.mkv")
        );
        assert_eq!(
            nombre_en_papelera(Path::new("partida_1.mkv"), 2),
            PathBuf::from("partida_1.2.mkv")
        );
        assert_eq!(nombre_en_papelera(Path::new("sin"), 3), PathBuf::from("sin.3"));
    }

    #[test]
    fn solo_partidas_completas() {
        let v = std::env::temp_dir().join("Vídeos");
        let clips = crate::clips::Reconocer::con("Replay", "");
        // Formato de fábrica de OBS, en cualquier contenedor.
        assert!(es_partida(&v.join("2026-11-22 20-00-00.mkv"), &clips));
        assert!(es_partida(&v.join("2026-11-22 20-00-00.mp4"), &clips));
        assert!(!es_partida(
            &v.join("Replay 2026-11-22 20-00-00.mp4"),
            &clips
        ));
        assert!(!es_partida(
            &v.join("2026-11-22 20-00-00 resumen.mp4"),
            &clips
        ));
        assert!(!es_partida(&v.join("Replay x vertical.mp4"), &clips));
        assert!(!es_partida(
            &v.join("2026-11-22 20-00-00 marcas.txt"),
            &clips
        ));
    }

    #[test]
    fn caducan_solo_las_viejas_apuntadas() {
        let dir = std::env::temp_dir().join(format!("chiaki-retencion-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vieja = dir.join("2026-01-02 10-00-00.mkv");
        let clip = dir.join("Replay 2026-01-02 10-05-00.mkv");
        std::fs::write(&vieja, b"x").unwrap();
        std::fs::write(&clip, b"x").unwrap();
        let texto = format!(
            "{}\n{}\n{}\n",
            vieja.display(),
            clip.display(),
            dir.join("no-existe.mp4").display()
        );
        let en_40_dias = SystemTime::now() + Duration::from_secs(40 * 86_400);
        let c = crate::clips::Reconocer::con("Replay", "");
        assert_eq!(caducadas(&texto, 30, en_40_dias, &c), vec![vieja.clone()]);
        assert!(caducadas(&texto, 30, SystemTime::now(), &c).is_empty());
        assert!(caducadas(&texto, 0, en_40_dias, &c).is_empty());
        // Un clip que Axolot apuntó, aunque no lleve el prefijo, tampoco se borra.
        let renombrado = dir.join("Astro Bot 2026-01-02 10-06-00.mkv");
        std::fs::write(&renombrado, b"x").unwrap();
        let c = crate::clips::Reconocer::con("Replay", &format!("{}\n", renombrado.display()));
        let t = format!("{}\n", renombrado.display());
        assert!(caducadas(&t, 30, en_40_dias, &c).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
