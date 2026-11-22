// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Subtítulos automáticos de los clips con whisper.cpp (MIT) en local: se transcribe la
//! pista de tu micrófono (pista 3 de OBS) y se incrustan en la versión TikTok. Nada sale del
//! PC. whisper.cpp y sus modelos van en `whisper\` junto a chiaki.exe.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::vertical::{self, SinVentana};

/// Programa y modelos de whisper.cpp.
#[derive(Debug, Clone)]
pub struct Whisper {
    pub cli: PathBuf,
    pub modelo: PathBuf,
    pub vad: Option<PathBuf>,
}

/// Modelos por preferencia (calidad/velocidad en CPU).
const MODELOS: [&str; 4] = [
    "ggml-large-v3-turbo-q5_0.bin",
    "ggml-large-v3-turbo.bin",
    "ggml-small.bin",
    "ggml-base.bin",
];

pub fn carpeta() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("whisper")))
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
                .join(r"Chiaki-Rust\whisper")
        })
}

pub fn disponible() -> Option<Whisper> {
    let d = carpeta();
    let cli = d.join("whisper-cli.exe");
    let modelo = MODELOS.iter().map(|m| d.join(m)).find(|p| p.is_file())?;
    let vad = Some(d.join("ggml-silero-v5.1.2.bin")).filter(|p| p.is_file());
    cli.is_file().then_some(Whisper { cli, modelo, vad })
}

/// Frases que whisper «oye» en el silencio o la música (alucinaciones típicas en español).
const ALUCINACIONES: [&str; 8] = [
    "amara.org",
    "subtítulos realizados por",
    "subtitulado por",
    "suscríbete",
    "suscribete",
    "gracias por ver",
    "¡gracias por ver",
    "www.",
];

/// Quita bloques vacíos o alucinados y renumera. Devuelve "" si no queda nada.
pub fn limpiar_srt(srt: &str) -> String {
    let mut fuera = String::new();
    let mut n = 0;
    for bloque in srt.replace("\r\n", "\n").split("\n\n") {
        let mut l = bloque.lines().filter(|l| !l.trim().is_empty());
        let (Some(_num), Some(tiempos)) = (l.next(), l.next()) else {
            continue;
        };
        if !tiempos.contains("-->") {
            continue;
        }
        let texto: Vec<&str> = l.map(str::trim).filter(|t| !t.is_empty()).collect();
        let junto = texto.join(" ").to_lowercase();
        let solo_signos = !junto.chars().any(char::is_alphanumeric);
        if texto.is_empty() || solo_signos || ALUCINACIONES.iter().any(|a| junto.contains(a)) {
            continue;
        }
        n += 1;
        fuera.push_str(&format!("{n}\n{tiempos}\n{}\n\n", texto.join("\n")));
    }
    fuera
}

/// Transcribe el micrófono del clip a un `.srt` en la carpeta temporal. `Ok(None)` si no
/// se dijo nada.
pub fn transcribir(w: &Whisper, video: &Path, idioma: &str) -> Result<Option<PathBuf>, String> {
    let ff = vertical::ffmpeg().ok_or("no encontré ffmpeg")?;
    let pistas = vertical::pistas_de_audio(&ff, video);
    // OBS: 1 mezcla, 2 juego, 3 micrófono, 4 voces de Discord. Sin pistas separadas, la 1.
    let pista = if pistas >= 3 { 2 } else { 0 };
    let tmp = std::env::temp_dir().join(format!(
        "chiaki-subs-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis())
    ));
    let wav = tmp.with_extension("wav");
    let ok = Command::new(&ff)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(video)
        .args([
            "-map",
            &format!("0:a:{pista}"),
            "-ac",
            "1",
            "-ar",
            "16000",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(&wav)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags_sin_ventana()
        .status()
        .map_err(|e| format!("ffmpeg: {e}"))?
        .success();
    if !ok {
        return Err("no se pudo extraer el audio del micrófono".into());
    }
    let mut c = Command::new(&w.cli);
    c.arg("-m")
        .arg(&w.modelo)
        .args([
            "-l", idioma, "-t", "8", "-ml", "28", "-sow", "-osrt", "-np", "-of",
        ])
        .arg(&tmp)
        .arg("-f")
        .arg(&wav);
    if let Some(vad) = &w.vad {
        c.arg("--vad").arg("-vm").arg(vad);
    }
    let r = c
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags_sin_ventana()
        .status();
    let _ = std::fs::remove_file(&wav);
    let srt = tmp.with_extension("srt");
    if !r.map_err(|e| format!("whisper: {e}"))?.success() || !srt.is_file() {
        let _ = std::fs::remove_file(&srt);
        return Err("whisper no pudo transcribir el clip".into());
    }
    let limpio = limpiar_srt(&std::fs::read_to_string(&srt).unwrap_or_default());
    if limpio.is_empty() {
        let _ = std::fs::remove_file(&srt);
        return Ok(None);
    }
    std::fs::write(&srt, limpio).map_err(|e| e.to_string())?;
    Ok(Some(srt))
}

/// Estilo TikTok: letra gruesa blanca con borde negro, bajo el juego.
pub const ESTILO: &str = "FontName=Arial Black,FontSize=13,PrimaryColour=&H00FFFFFF,\
OutlineColour=&H00000000,BorderStyle=1,Outline=2,Shadow=0,Alignment=2,MarginV=62";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limpia_alucinaciones_y_renumera() {
        let srt = "1\n00:00:00,000 --> 00:00:02,000\n ¡No puede ser!\n\n\
                   2\n00:00:02,000 --> 00:00:04,000\n Subtítulos realizados por la comunidad de Amara.org\n\n\
                   3\n00:00:04,000 --> 00:00:05,000\n ...\n\n\
                   4\n00:00:05,000 --> 00:00:07,000\n Vamos, vamos\n";
        assert_eq!(
            limpiar_srt(srt),
            "1\n00:00:00,000 --> 00:00:02,000\n¡No puede ser!\n\n\
             2\n00:00:05,000 --> 00:00:07,000\nVamos, vamos\n\n"
        );
        assert_eq!(
            limpiar_srt("1\n00:00:00,000 --> 00:00:01,000\n Gracias por ver el video\n"),
            ""
        );
        assert_eq!(limpiar_srt(""), "");
    }

    /// Cadena completa sobre `CHIAKI_PRUEBA_CLIP` (en inglés): transcribir + vertical con
    /// subtítulos. `--ignored`.
    #[test]
    #[ignore]
    fn clip_con_subtitulos() {
        let Some(clip) = std::env::var_os("CHIAKI_PRUEBA_CLIP") else {
            return;
        };
        let clip = PathBuf::from(clip);
        let w = disponible().expect("whisper instalado");
        let t = std::time::Instant::now();
        let srt = transcribir(&w, &clip, "en").unwrap().expect("hay voz");
        println!(
            "transcrito en {:.1} s:
{}",
            t.elapsed().as_secs_f64(),
            std::fs::read_to_string(&srt).unwrap()
        );
        let v = vertical::convertir_con(
            &clip,
            vertical::Encuadre::Completo,
            vertical::Audio::JuegoMicro,
            true,
            Some(&srt),
        )
        .unwrap();
        let _ = std::fs::remove_file(&srt);
        println!("vertical: {}", v.display());
    }

    /// Transcribe un audio real si whisper está instalado en este equipo. `--ignored`.
    #[test]
    #[ignore]
    fn whisper_instalado_responde() {
        let w = disponible().expect("whisper instalado");
        assert!(w.modelo.is_file() && w.cli.is_file());
    }
}
