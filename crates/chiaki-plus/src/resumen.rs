// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Resumen automático de la partida: al terminar, si hubo varios momentos (F9 o
//! reacciones), se juntan esos tramos de la grabación completa en
//! `<grabación> resumen.mp4` (1080p60 H.264, con un fundido corto entre tramos). Listo para
//! YouTube o para revisar la sesión en un par de minutos.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::vertical::{self, Audio, SinVentana};

/// Antes y después de cada marca (la marca es cuando se pidió el clip: lo bueno va antes).
pub const ANTES: Duration = Duration::from_secs(20);
pub const DESPUES: Duration = Duration::from_secs(4);
/// Fundido de entrada y salida de cada tramo.
const FUNDIDO: f64 = 0.3;

/// Tramos `(inicio, duración)` a partir de las marcas, unidos si se tocan.
pub fn tramos(marcas: &[Duration], total: Option<Duration>) -> Vec<(Duration, Duration)> {
    let mut v: Vec<(Duration, Duration)> = marcas
        .iter()
        .map(|&t| {
            let a = t.saturating_sub(ANTES);
            let mut b = t + DESPUES;
            if let Some(tot) = total {
                b = b.min(tot);
            }
            (a, b)
        })
        .filter(|(a, b)| b > a)
        .collect();
    v.sort();
    let mut unidos: Vec<(Duration, Duration)> = Vec::new();
    for (a, b) in v {
        match unidos.last_mut() {
            Some((_, fin)) if a <= *fin + Duration::from_secs(2) => *fin = (*fin).max(b),
            _ => unidos.push((a, b)),
        }
    }
    unidos.into_iter().map(|(a, b)| (a, b - a)).collect()
}

/// Capítulos del resumen: inicio de cada tramo en el video final.
pub fn capitulos(tramos: &[(Duration, Duration)]) -> Vec<(Duration, Duration)> {
    let mut t = Duration::ZERO;
    tramos
        .iter()
        .map(|(_, d)| {
            let c = (t, t + *d);
            t += *d;
            c
        })
        .collect()
}

/// Archivo FFMETADATA con un capítulo «Momento N» por tramo.
pub fn ffmetadata(tramos: &[(Duration, Duration)]) -> String {
    let mut s = String::from(";FFMETADATA1\n");
    for (n, (a, b)) in capitulos(tramos).iter().enumerate() {
        s.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle=Momento {}\n",
            a.as_millis(),
            b.as_millis(),
            n + 1
        ));
    }
    s
}

/// Capítulos para pegar en la descripción de YouTube («00:00 Momento 1»…).
pub fn capitulos_youtube(tramos: &[(Duration, Duration)]) -> String {
    capitulos(tramos)
        .iter()
        .enumerate()
        .map(|(n, (a, _))| format!("{} Momento {}\n", crate::marcas::tiempo(*a), n + 1))
        .collect()
}

pub fn argumentos(
    entrada: &Path,
    salida: &Path,
    tramos: &[(Duration, Duration)],
    a: Audio,
    pistas: usize,
    hardware: bool,
    metadatos: Option<&Path>,
) -> Vec<OsString> {
    let mut v: Vec<OsString> = ["-hide_banner", "-loglevel", "error", "-y"]
        .iter()
        .map(OsString::from)
        .collect();
    for (ini, dur) in tramos {
        v.push("-ss".into());
        v.push(format!("{:.3}", ini.as_secs_f64()).into());
        v.push("-t".into());
        v.push(format!("{:.3}", dur.as_secs_f64()).into());
        v.push("-i".into());
        v.push(entrada.into());
    }
    if let Some(m) = metadatos {
        v.push("-i".into());
        v.push(m.into());
    }
    let mut grafo = String::new();
    let mut concat = String::new();
    let con_audio = pistas > 0;
    for (i, (_, dur)) in tramos.iter().enumerate() {
        let d = dur.as_secs_f64();
        let fin = (d - FUNDIDO).max(0.0);
        grafo.push_str(&format!(
            "[{i}:v]setpts=PTS-STARTPTS,fps=60,scale=1920:1080:flags=lanczos,setsar=1,\
             fade=t=in:st=0:d={FUNDIDO},fade=t=out:st={fin:.3}:d={FUNDIDO}[v{i}];"
        ));
        concat.push_str(&format!("[v{i}]"));
        if con_audio {
            if let Some(f) = vertical::grafo_audio(a, pistas, i, &format!("a{i}"), false) {
                grafo.push_str(&f);
                grafo.push(';');
            }
            grafo.push_str(&format!(
                "[a{i}]asetpts=PTS-STARTPTS,aresample=48000,\
                 afade=t=in:st=0:d={FUNDIDO},afade=t=out:st={fin:.3}:d={FUNDIDO}[s{i}];"
            ));
            concat.push_str(&format!("[s{i}]"));
        }
    }
    grafo.push_str(&format!(
        "{concat}concat=n={}:v=1:a={}[v]{}",
        tramos.len(),
        u8::from(con_audio),
        if con_audio { "[ac]" } else { "" }
    ));
    // Volumen estándar sobre el resumen entero (no tramo a tramo).
    if con_audio {
        grafo.push_str(&format!(";[ac]{},aresample=48000[a]", vertical::VOLUMEN));
    }
    for x in ["-filter_complex", &grafo, "-map", "[v]"] {
        v.push(x.into());
    }
    if con_audio {
        v.push("-map".into());
        v.push("[a]".into());
    }
    let video: &[&str] = if hardware {
        &[
            "-c:v", "h264_amf", "-quality", "quality", "-rc", "vbr_peak", "-b:v", "20M",
            "-maxrate", "30M",
        ]
    } else {
        &["-c:v", "libx264", "-preset", "medium", "-crf", "18"]
    };
    for x in video.iter().chain(&[
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "192k",
        // Sin metadatos de OBS; los capítulos (con su título) salen del FFMETADATA.
        "-map_metadata",
        if metadatos.is_some() { "TRAMOS" } else { "-1" },
        "-map_chapters",
        if metadatos.is_some() { "TRAMOS" } else { "-1" },
        "-movflags",
        "+faststart",
    ]) {
        v.push(x.into());
    }
    let n = tramos.len().to_string();
    for x in v.iter_mut() {
        if x == "TRAMOS" {
            *x = n.clone().into();
        }
    }
    v.push(salida.into());
    v
}

/// `AV1_x.mp4` → `AV1_x resumen.mp4`.
pub fn ruta_resumen(video: &Path) -> PathBuf {
    let base = video
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    video.with_file_name(format!("{base} resumen.mp4"))
}

/// `AV1_x resumen.mp4` → `AV1_x resumen capítulos.txt`.
pub fn ruta_capitulos(resumen: &Path) -> PathBuf {
    let base = resumen
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    resumen.with_file_name(format!("{base} capítulos.txt"))
}

/// Crea el resumen (a prioridad baja, sin ventana).
pub fn crear(video: &Path, marcas: &[Duration], a: Audio) -> Result<PathBuf, String> {
    let ff = vertical::ffmpeg().ok_or("no encontré ffmpeg")?;
    let t = tramos(marcas, None);
    if t.is_empty() {
        return Err("no hay momentos".into());
    }
    let salida = ruta_resumen(video);
    let pistas = vertical::pistas_de_audio(&ff, video);
    let meta = std::env::temp_dir().join(format!("chiaki-capitulos-{}.txt", std::process::id()));
    let meta = std::fs::write(&meta, ffmetadata(&t)).ok().map(|()| meta);
    let mut error = String::new();
    for hardware in [true, false] {
        let o = Command::new(&ff)
            .args(argumentos(
                video,
                &salida,
                &t,
                a,
                pistas,
                hardware,
                meta.as_deref(),
            ))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags_sin_ventana()
            .output()
            .map_err(|e| format!("ffmpeg: {e}"))?;
        if o.status.success() && salida.is_file() {
            if let Some(m) = &meta {
                let _ = std::fs::remove_file(m);
            }
            let _ = std::fs::write(ruta_capitulos(&salida), capitulos_youtube(&t));
            return Ok(salida);
        }
        error = String::from_utf8_lossy(&o.stderr)
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("ffmpeg falló")
            .to_owned();
    }
    let _ = std::fs::remove_file(&salida);
    Err(error)
}

/// Argumentos de `chiaki.exe --resumen <video> <audio> <s1,s2,...>` (marcas en ms).
pub fn argumentos_proceso(video: &Path, marcas: &[Duration], a: Audio) -> Vec<OsString> {
    let ms: Vec<String> = marcas.iter().map(|t| t.as_millis().to_string()).collect();
    vec![
        "--resumen".into(),
        video.into(),
        a.nombre().into(),
        ms.join(",").into(),
    ]
}

/// Lee lo que [`argumentos_proceso`] escribió (lo que va tras `--resumen`).
pub fn leer_argumentos(args: &[String]) -> Option<(PathBuf, Vec<Duration>, Audio)> {
    let [video, audio, marcas, ..] = args else {
        return None;
    };
    let marcas: Vec<Duration> = marcas
        .split(',')
        .filter_map(|x| x.trim().parse().ok())
        .map(Duration::from_millis)
        .collect();
    (!marcas.is_empty()).then(|| {
        (
            PathBuf::from(video),
            marcas,
            Audio::desde(audio).unwrap_or(Audio::JuegoMicro),
        )
    })
}

/// Crea el resumen en un proceso aparte (este mismo exe con `--resumen`), que sigue aunque
/// cierres chiaki. Devuelve el proceso para esperar el resultado si la app sigue abierta.
pub fn lanzar_aparte(
    video: &Path,
    marcas: &[Duration],
    a: Audio,
) -> Result<std::process::Child, String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS, y fuera del trabajo del padre si se puede.
    const BASE: u32 = 0x0800_0000 | 0x0000_4000;
    const FUERA_DEL_TRABAJO: u32 = 0x0100_0000;
    let mut ultimo = String::new();
    for flags in [BASE | FUERA_DEL_TRABAJO, BASE] {
        match Command::new(&exe)
            .args(argumentos_proceso(video, marcas, a))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
        {
            Ok(h) => return Ok(h),
            Err(e) => ultimo = e.to_string(),
        }
    }
    Err(ultimo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    /// Resumen real de `CHIAKI_PRUEBA_GRABACION` con marcas en `CHIAKI_PRUEBA_MARCAS`
    /// (segundos separados por comas). `--ignored`.
    #[test]
    #[ignore]
    fn resumen_real() {
        let (Some(v), Some(m)) = (
            std::env::var_os("CHIAKI_PRUEBA_GRABACION"),
            std::env::var("CHIAKI_PRUEBA_MARCAS").ok(),
        ) else {
            return;
        };
        let marcas: Vec<Duration> = m
            .split(',')
            .filter_map(|x| x.trim().parse().ok())
            .map(s)
            .collect();
        let t = std::time::Instant::now();
        let r = crear(Path::new(&v), &marcas, Audio::JuegoMicro).unwrap();
        println!(
            "resumen en {:.1} s: {}",
            t.elapsed().as_secs_f64(),
            r.display()
        );
    }

    #[test]
    fn capitulos_del_resumen() {
        let t = tramos(&[s(60), s(300), s(315)], None);
        assert_eq!(t, vec![(s(40), s(24)), (s(280), s(39))]);
        assert_eq!(capitulos_youtube(&t), "00:00 Momento 1\n00:24 Momento 2\n");
        let m = ffmetadata(&t);
        assert!(m.starts_with(";FFMETADATA1\n[CHAPTER]"));
        assert!(m.contains("START=24000\nEND=63000\ntitle=Momento 2"));
    }

    #[test]
    fn ida_y_vuelta_del_proceso() {
        let v = Path::new(r"D:\V\AV1_x.mp4");
        let m = [Duration::from_millis(61_500), s(300)];
        let a: Vec<String> = argumentos_proceso(v, &m, Audio::Juego)
            .iter()
            .map(|x| x.to_string_lossy().into_owned())
            .collect();
        assert_eq!(a[0], "--resumen");
        assert_eq!(
            leer_argumentos(&a[1..]),
            Some((v.to_path_buf(), m.to_vec(), Audio::Juego))
        );
        assert_eq!(leer_argumentos(&["x".into()]), None);
        assert_eq!(
            leer_argumentos(&["x".into(), "juego".into(), "".into()]),
            None
        );
    }

    #[test]
    fn une_tramos_que_se_tocan() {
        // 100 s y 115 s se solapan; 10 s empieza en 0; 400 s queda aparte.
        let t = tramos(&[s(115), s(100), s(10), s(400)], Some(s(402)));
        assert_eq!(t, vec![(s(0), s(14)), (s(80), s(39)), (s(380), s(22))]);
        assert!(tramos(&[], None).is_empty());
    }

    #[test]
    fn arma_el_ffmpeg() {
        let t = tramos(&[s(60), s(300)], None);
        let a: Vec<String> = argumentos(
            Path::new("g.mp4"),
            Path::new("r.mp4"),
            &t,
            Audio::JuegoMicro,
            4,
            true,
            Some(Path::new("cap.txt")),
        )
        .iter()
        .map(|x| x.to_string_lossy().into_owned())
        .collect();
        let j = a.join(" ");
        assert!(j.contains("-ss 40.000 -t 24.000 -i g.mp4 -ss 280.000 -t 24.000 -i g.mp4"));
        assert!(j.contains("[0:a:2]asplit") && j.contains("[1:a:1][mk1]sidechaincompress"));
        assert!(j.contains("-i g.mp4 -i cap.txt") && j.contains("-map_chapters 2"));
        assert!(
            j.contains("[v0][s0][v1][s1]concat=n=2:v=1:a=1[v][ac];[ac]loudnorm"),
            "{j}"
        );
        assert!(j.ends_with("r.mp4"));
        let solo = argumentos(
            Path::new("g"),
            Path::new("r"),
            &t,
            Audio::Todo,
            4,
            false,
            None,
        );
        let j = solo
            .iter()
            .map(|x| x.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(j.contains("[0:a:0]anull[a0];[a0]asetpts") && j.contains("libx264"));
        assert!(j.contains("-map_chapters -1"));
    }
}
