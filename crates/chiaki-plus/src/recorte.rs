// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Clips de la duración elegida. OBS siempre guarda el búfer de repetición entero (no admite
//! «guarda solo los últimos N s»), así que el búfer guarda [`crate::grabacion::BUFER_SEGUNDOS`]
//! y aquí el clip se queda con sus últimos segundos. Sin recodificar (`-c copy`): instantáneo y
//! con la calidad original; empieza en el fotograma clave anterior (OBS pone uno cada 2 s).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::vertical::SinVentana;

/// Argumentos de ffmpeg para quedarse con los últimos `segundos` de `entrada` (todas las
/// pistas: imagen y los audios que grabe OBS), en el mismo contenedor.
pub fn argumentos(entrada: &Path, salida: &Path, segundos: u32) -> Vec<OsString> {
    let mut a: Vec<OsString> = ["-hide_banner", "-loglevel", "error", "-y", "-sseof"]
        .into_iter()
        .map(OsString::from)
        .collect();
    a.push(format!("-{segundos}").into());
    a.push("-i".into());
    a.push(entrada.into());
    for x in ["-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero"] {
        a.push(x.into());
    }
    // Solo MP4/MOV tienen el índice que se adelanta para empezar a reproducir antes.
    let mp4 = salida
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            ["mp4", "mov", "m4v"]
                .iter()
                .any(|c| e.eq_ignore_ascii_case(c))
        });
    if mp4 {
        a.extend(["-movflags".into(), "+faststart".into()]);
    }
    a.push(salida.into());
    a
}

/// Archivo temporal junto al clip (mismo disco: el cambio final es un renombrado), con su
/// misma extensión para que ffmpeg escriba el mismo contenedor.
fn temporal(p: &Path) -> PathBuf {
    let base = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "clip".into());
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_else(|| "mp4".into());
    p.with_file_name(format!("{base}.recortando.{ext}"))
}

/// Deja en `video` solo sus últimos `segundos`.
pub fn ultimos(video: &Path, segundos: u32) -> Result<(), String> {
    let ff = crate::vertical::ffmpeg().ok_or("ffmpeg not found to trim the clip")?;
    let tmp = temporal(video);
    let salida = Command::new(&ff)
        .args(argumentos(video, &tmp, segundos))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags_sin_ventana()
        .output()
        .map_err(|e| format!("could not launch ffmpeg: {e}"))?;
    let hecho = tmp.metadata().is_ok_and(|m| m.len() > 0);
    if !salida.status.success() || !hecho {
        let _ = std::fs::remove_file(&tmp);
        let err = String::from_utf8_lossy(&salida.stderr);
        return Err(format!(
            "ffmpeg did not trim the clip: {}",
            err.lines().last().unwrap_or("no details")
        ));
    }
    // OBS acaba de soltar el archivo; por si algo lo tiene abierto un momento.
    let mut ultimo = None;
    for _ in 0..5 {
        match std::fs::rename(&tmp, video) {
            Ok(()) => return Ok(()),
            Err(e) => ultimo = Some(e),
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    let _ = std::fs::remove_file(&tmp);
    Err(format!(
        "could not replace {}: {}",
        video.display(),
        ultimo.map(|e| e.to_string()).unwrap_or_default()
    ))
}

/// «15 s», «1 min», «2 min 30 s».
pub fn duracion(segundos: u32) -> String {
    match (segundos / 60, segundos % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pide_los_ultimos_segundos_sin_recodificar() {
        let dir = std::env::temp_dir();
        let t = dir.join("t.mp4");
        let a = argumentos(&dir.join("Replay 1.mp4"), &t, 60);
        let a: Vec<String> = a.iter().map(|x| x.to_string_lossy().into_owned()).collect();
        let i = a.iter().position(|x| x == "-sseof").unwrap();
        assert_eq!(a[i + 1], "-60");
        assert!(
            i < a.iter().position(|x| x == "-i").unwrap(),
            "-sseof va antes de -i"
        );
        assert!(a.windows(2).any(|w| w == ["-c", "copy"]));
        assert!(a.windows(2).any(|w| w == ["-map", "0"]), "todas las pistas");
        assert!(a.windows(2).any(|w| w == ["-movflags", "+faststart"]));
        assert_eq!(a.last().unwrap(), &*t.to_string_lossy());
    }

    #[test]
    fn mkv_y_flv_siguen_en_su_contenedor() {
        let dir = std::env::temp_dir();
        for ext in ["mkv", "flv", "ts"] {
            let clip = dir.join(format!("Replay 1.{ext}"));
            let tmp = temporal(&clip);
            assert_eq!(tmp, dir.join(format!("Replay 1.recortando.{ext}")));
            let a = argumentos(&clip, &tmp, 30);
            assert!(
                !a.iter().any(|x| x == "-movflags"),
                "{ext}: -movflags es solo de MP4"
            );
        }
        assert_eq!(
            temporal(&dir.join("Replay 1.MP4")),
            dir.join("Replay 1.recortando.MP4")
        );
    }

    #[test]
    fn nombra_las_duraciones() {
        assert_eq!(duracion(15), "15 s");
        assert_eq!(duracion(60), "1 min");
        assert_eq!(duracion(150), "2 min 30 s");
        assert_eq!(duracion(300), "5 min");
    }

    /// Duración según `ffmpeg -i` («Duration: 00:00:04.00»).
    fn duracion_de(ff: &Path, v: &Path) -> f64 {
        let o = Command::new(ff)
            .args(["-hide_banner", "-i"])
            .arg(v)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        let t = String::from_utf8_lossy(&o.stderr).into_owned();
        let d = t
            .split("Duration: ")
            .nth(1)
            .unwrap()
            .split(',')
            .next()
            .unwrap();
        let p: Vec<f64> = d.split(':').map(|x| x.trim().parse().unwrap()).collect();
        p[0] * 3600.0 + p[1] * 60.0 + p[2]
    }

    /// Con el ffmpeg de verdad: un vídeo de 20 s con clave cada 2 s (como OBS) y dos audios
    /// se queda en sus últimos 6 s, con todas las pistas. Sin ffmpeg no se prueba.
    #[test]
    fn recorta_un_video_de_verdad() {
        let Some(ff) = crate::vertical::ffmpeg() else {
            eprintln!("sin ffmpeg: prueba omitida");
            return;
        };
        let dir = std::env::temp_dir().join(format!("chiaki-recorte-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let v = dir.join("Clip prueba.mp4");
        let ok = Command::new(&ff)
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args([
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=160x90:rate=30:duration=20",
            ])
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=20"])
            .args(["-f", "lavfi", "-i", "sine=frequency=880:duration=20"])
            .args(["-map", "0", "-map", "1", "-map", "2"])
            .args(["-c:v", "mpeg4", "-g", "60", "-c:a", "aac"])
            .arg(&v)
            .status()
            .unwrap()
            .success();
        assert!(ok, "ffmpeg no creó el vídeo de prueba");
        assert!((duracion_de(&ff, &v) - 20.0).abs() < 0.2);

        ultimos(&v, 6).unwrap();
        let d = duracion_de(&ff, &v);
        // Empieza en la clave anterior: entre 6 y 8 s.
        assert!((5.9..=8.2).contains(&d), "duración {d}");
        assert_eq!(crate::vertical::pistas_de_audio(&ff, &v), 2);
        assert!(!temporal(&v).exists(), "sin temporales");

        // Pedir más de lo que hay deja el clip entero.
        ultimos(&v, 300).unwrap();
        assert!((duracion_de(&ff, &v) - d).abs() < 0.3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
