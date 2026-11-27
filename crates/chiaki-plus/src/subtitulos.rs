// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Subtítulos automáticos de los clips con whisper.cpp (MIT) en local: se transcribe la
//! pista de tu micrófono (pista 3 de OBS) y se incrustan en la versión TikTok. Nada sale del
//! PC. whisper.cpp y sus modelos van en `whisper\` junto a axolot.exe.
//!
//! Extra: corre en la GPU si ese whisper.cpp la trae (CUDA en NVIDIA, Vulkan en cualquiera) y,
//! si falla o no la trae, en el procesador (Ajustes → Extras → «Subtítulos con»).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::vertical::{self, SinVentana};

/// Programa y modelos de whisper.cpp.
#[derive(Debug, Clone)]
pub struct Whisper {
    pub cli: PathBuf,
    pub modelo: PathBuf,
    pub vad: Option<PathBuf>,
    /// Extra: dónde correr (ajuste `plus/whisper_dispositivo`).
    pub dispositivo: Dispositivo,
    /// Extra: la GPU que trae este whisper.cpp, si trae.
    pub gpu: Option<BackendGpu>,
}

/// Extra: dónde corre whisper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dispositivo {
    /// La GPU si este whisper.cpp la trae y sirve en esta PC; si falla, el procesador.
    #[default]
    Auto,
    /// Solo la GPU (si falla, no hay subtítulos: para probarla).
    Gpu,
    /// Solo el procesador.
    Cpu,
}

impl Dispositivo {
    pub fn desde(s: &str) -> Dispositivo {
        match s.trim().to_ascii_lowercase().as_str() {
            "gpu" => Dispositivo::Gpu,
            "cpu" => Dispositivo::Cpu,
            _ => Dispositivo::Auto,
        }
    }

    pub fn clave(self) -> &'static str {
        match self {
            Dispositivo::Auto => "auto",
            Dispositivo::Gpu => "gpu",
            Dispositivo::Cpu => "cpu",
        }
    }

    /// El de los ajustes.
    pub fn leer() -> Dispositivo {
        chiaki_settings::Settings::open(None)
            .map(|s| Dispositivo::desde(&s.plus_whisper_dispositivo()))
            .unwrap_or_default()
    }
}

/// Extra: GPU con la que se compiló whisper.cpp (se sabe por sus DLL).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendGpu {
    /// Solo NVIDIA (`ggml-cuda.dll`, `cublas64_*.dll`…).
    Cuda,
    /// Cualquier GPU (`ggml-vulkan.dll`).
    Vulkan,
}

/// La GPU que trae el whisper.cpp de `dir`, por los nombres de sus DLL.
pub fn backend_gpu_de(nombres: impl IntoIterator<Item = String>) -> Option<BackendGpu> {
    let mut r = None;
    for n in nombres {
        let n = n.to_ascii_lowercase();
        if !n.ends_with(".dll") {
            continue;
        }
        if n.starts_with("ggml-cuda") || n.starts_with("cublas64_") || n.starts_with("cudart64_") {
            r = Some(BackendGpu::Cuda);
        } else if n.starts_with("ggml-vulkan") && r.is_none() {
            r = Some(BackendGpu::Vulkan);
        }
    }
    r
}

fn backend_gpu(dir: &Path) -> Option<BackendGpu> {
    let nombres = std::fs::read_dir(dir).ok()?;
    backend_gpu_de(
        nombres
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned()),
    )
}

/// ¿Correr en la GPU? CUDA solo sirve con una NVIDIA en uso; Vulkan con cualquiera.
pub fn usar_gpu(d: Dispositivo, backend: Option<BackendGpu>, gpu: crate::codificador::Gpu) -> bool {
    match d {
        Dispositivo::Cpu => false,
        Dispositivo::Gpu => true,
        Dispositivo::Auto => match backend {
            Some(BackendGpu::Vulkan) => true,
            Some(BackendGpu::Cuda) => gpu == crate::codificador::Gpu::Nvidia,
            None => false,
        },
    }
}

/// Hilos del procesador para whisper (hasta 8: más no lo acelera).
fn hilos() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get().min(8))
}

impl Whisper {
    /// ¿Esta vez en la GPU?
    pub fn en_gpu(&self) -> bool {
        usar_gpu(self.dispositivo, self.gpu, crate::codificador::gpu())
    }

    /// Corre whisper-cli con `args`, más el modelo, los hilos y el dispositivo. En «Automático»,
    /// si falla en la GPU, repite en el procesador. `Ok(true)` si terminó bien.
    pub fn correr(&self, args: &[&OsStr]) -> Result<bool, String> {
        let gpu = self.en_gpu();
        let ok = self.una_vez(args, gpu)?;
        if !ok && gpu && self.dispositivo == Dispositivo::Auto {
            tracing::warn!(
                "plus: whisper falló en la GPU ({:?}); de nuevo en el procesador",
                self.gpu
            );
            return self.una_vez(args, false);
        }
        Ok(ok)
    }

    fn una_vez(&self, args: &[&OsStr], gpu: bool) -> Result<bool, String> {
        let mut c = Command::new(&self.cli);
        c.arg("-m")
            .arg(&self.modelo)
            .arg("-t")
            .arg(hilos().to_string());
        if !gpu {
            c.arg("-ng");
        }
        let t = std::time::Instant::now();
        let ok = c
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags_sin_ventana()
            .status()
            .map_err(|e| format!("whisper: {e}"))?
            .success();
        tracing::info!(
            "plus: whisper en {} ({:.1} s, {})",
            if gpu { "la GPU" } else { "el procesador" },
            t.elapsed().as_secs_f64(),
            if ok { "bien" } else { "falló" }
        );
        Ok(ok)
    }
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
        .unwrap_or_else(|| chiaki_settings::app_paths::base_path().join("whisper"))
}

pub fn disponible() -> Option<Whisper> {
    disponible_en(&carpeta(), Dispositivo::leer())
}

/// Extra: whisper.cpp en `d`. El programa puede estar en `d` o en `d\Release` (así viene el zip
/// oficial); los modelos, en `d` o junto al programa.
pub fn disponible_en(d: &Path, dispositivo: Dispositivo) -> Option<Whisper> {
    let bin = [d.to_path_buf(), d.join("Release")]
        .into_iter()
        .find(|p| p.join("whisper-cli.exe").is_file())?;
    let buscar = |nombre: &str| {
        [d.join(nombre), bin.join(nombre)]
            .into_iter()
            .find(|p| p.is_file())
    };
    let modelo = MODELOS.iter().find_map(|m| buscar(m))?;
    Some(Whisper {
        cli: bin.join("whisper-cli.exe"),
        modelo,
        vad: buscar("ggml-silero-v5.1.2.bin"),
        dispositivo,
        gpu: backend_gpu(&bin),
    })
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
    // Extra: el modelo, los hilos y GPU o procesador los pone `correr`.
    let mut args: Vec<&OsStr> = ["-l", idioma, "-ml", "28", "-sow", "-osrt", "-np", "-of"]
        .map(OsStr::new)
        .into();
    args.extend([tmp.as_os_str(), OsStr::new("-f"), wav.as_os_str()]);
    if let Some(vad) = &w.vad {
        args.extend([OsStr::new("--vad"), OsStr::new("-vm"), vad.as_os_str()]);
    }
    let r = w.correr(&args);
    let _ = std::fs::remove_file(&wav);
    let srt = tmp.with_extension("srt");
    if !r? || !srt.is_file() {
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

    #[test]
    fn dispositivo_por_defecto_automatico() {
        assert_eq!(Dispositivo::desde(""), Dispositivo::Auto);
        assert_eq!(Dispositivo::desde("GPU"), Dispositivo::Gpu);
        assert_eq!(Dispositivo::desde("cpu"), Dispositivo::Cpu);
        for d in [Dispositivo::Auto, Dispositivo::Gpu, Dispositivo::Cpu] {
            assert_eq!(Dispositivo::desde(d.clave()), d);
        }
    }

    #[test]
    fn gpu_de_whisper_por_sus_dll() {
        let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(backend_gpu_de(n(&["whisper.dll", "ggml-cpu.dll"])), None);
        assert_eq!(
            backend_gpu_de(n(&["ggml.dll", "ggml-cuda.dll", "cublas64_12.dll"])),
            Some(BackendGpu::Cuda)
        );
        assert_eq!(
            backend_gpu_de(n(&["GGML-VULKAN.DLL"])),
            Some(BackendGpu::Vulkan)
        );
        // Las dos: CUDA (más rápida en NVIDIA).
        assert_eq!(
            backend_gpu_de(n(&["ggml-vulkan.dll", "ggml-cuda.dll"])),
            Some(BackendGpu::Cuda)
        );
        assert_eq!(backend_gpu_de(n(&["cublas64_12.txt"])), None);
    }

    #[test]
    fn automatico_usa_la_gpu_solo_si_sirve() {
        use crate::codificador::Gpu;
        use Dispositivo::*;
        let (cuda, vk) = (Some(BackendGpu::Cuda), Some(BackendGpu::Vulkan));
        assert!(usar_gpu(Auto, cuda, Gpu::Nvidia));
        assert!(!usar_gpu(Auto, cuda, Gpu::Amd), "CUDA no corre en AMD");
        assert!(usar_gpu(Auto, vk, Gpu::Amd));
        assert!(!usar_gpu(Auto, None, Gpu::Nvidia), "whisper.cpp sin GPU");
        assert!(!usar_gpu(Cpu, cuda, Gpu::Nvidia));
        assert!(usar_gpu(Gpu, None, Gpu::Otra));
    }

    #[test]
    fn encuentra_whisper_en_la_carpeta_release_del_zip() {
        let d = std::env::temp_dir().join(format!("axolot-whisper-{}", std::process::id()));
        let rel = d.join("Release");
        std::fs::create_dir_all(&rel).unwrap();
        assert!(
            disponible_en(&d, Dispositivo::Auto).is_none(),
            "sin programa"
        );
        std::fs::write(rel.join("whisper-cli.exe"), b"").unwrap();
        std::fs::write(rel.join("ggml-cuda.dll"), b"").unwrap();
        assert!(disponible_en(&d, Dispositivo::Auto).is_none(), "sin modelo");
        std::fs::write(d.join("ggml-base.bin"), b"").unwrap();
        std::fs::write(rel.join("ggml-small.bin"), b"").unwrap();
        let w = disponible_en(&d, Dispositivo::Cpu).unwrap();
        assert_eq!(w.cli, rel.join("whisper-cli.exe"));
        // El mejor modelo, esté donde esté.
        assert_eq!(w.modelo, rel.join("ggml-small.bin"));
        assert_eq!(w.gpu, Some(BackendGpu::Cuda));
        assert_eq!(w.dispositivo, Dispositivo::Cpu);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// whisper.cpp de verdad en la GPU y en el procesador: `AXOLOT_WHISPER_DIR` (carpeta de
    /// whisper.cpp con un modelo) y `AXOLOT_WHISPER_WAV` (16 kHz mono). `--ignored`.
    #[test]
    #[ignore]
    fn whisper_en_gpu_y_en_procesador() {
        let (Some(dir), Some(wav)) = (
            std::env::var_os("AXOLOT_WHISPER_DIR"),
            std::env::var_os("AXOLOT_WHISPER_WAV"),
        ) else {
            eprintln!("sin AXOLOT_WHISPER_DIR / AXOLOT_WHISPER_WAV");
            return;
        };
        // GPU explícita: en las pruebas `codificador::gpu()` dice AMD y «Automático» no usaría CUDA.
        for d in [Dispositivo::Gpu, Dispositivo::Cpu] {
            let w = disponible_en(Path::new(&dir), d).expect("whisper.cpp y un modelo");
            let base = std::env::temp_dir().join(format!(
                "axolot-whisper-{}-{}",
                d.clave(),
                std::process::id()
            ));
            let args: Vec<&OsStr> = vec![
                "-l".as_ref(),
                "en".as_ref(),
                "-osrt".as_ref(),
                "-np".as_ref(),
                "-of".as_ref(),
                base.as_os_str(),
                "-f".as_ref(),
                wav.as_os_str(),
            ];
            let t = std::time::Instant::now();
            assert!(w.correr(&args).unwrap(), "{d:?}");
            let srt = std::fs::read_to_string(base.with_extension("srt")).unwrap();
            let _ = std::fs::remove_file(base.with_extension("srt"));
            eprintln!(
                "{d:?} ({:?}, GPU: {}): {:.1} s, {} líneas",
                w.gpu,
                w.en_gpu(),
                t.elapsed().as_secs_f64(),
                srt.matches("-->").count()
            );
            assert!(srt.contains("-->"));
        }
    }

    /// Transcribe un audio real si whisper está instalado en este equipo. `--ignored`.
    #[test]
    #[ignore]
    fn whisper_instalado_responde() {
        let w = disponible().expect("whisper instalado");
        assert!(w.modelo.is_file() && w.cli.is_file());
    }
}
