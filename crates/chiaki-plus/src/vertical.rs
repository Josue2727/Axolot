// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Versiones de cada clip para redes:
//!
//! - Vertical para TikTok / Reels / YouTube Shorts: 1080×1920, 60 fps, H.264 + AAC. Por
//!   defecto a pantalla completa (el centro de la imagen, sin bandas); también con el juego
//!   entero o ampliado sobre un fondo difuminado.
//! - YouTube (16:9): subido a 2560×1440, porque YouTube da más calidad a los videos 1440p que
//!   a los 1080p.
//!
//! Al ampliar se enfoca con CAS (la misma nitidez AMD del visor). Usa el ffmpeg que haya en
//! el equipo (ver [`ffmpeg`]) y el codificador H.264 de la GPU en uso (ver
//! [`crate::codificador`]); si falla, libx264.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ANCHO: u32 = 1080;
const ALTO: u32 = 1920;
/// Nitidez al ampliar (filtro `cas` de ffmpeg, 0–1).
const NITIDEZ: &str = "cas=strength=0.45";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encuadre {
    /// Imagen entera (1080×608) centrada sobre el fondo difuminado.
    Completo,
    /// Imagen al 150 % (recorta los lados) sobre el fondo difuminado.
    Ampliado,
    /// Pantalla completa: el centro de la imagen llena todo el vertical (sin bandas).
    Recorte,
}

impl Encuadre {
    /// En el orden del menú: primero el de por defecto.
    pub const TODOS: [Encuadre; 3] = [Encuadre::Recorte, Encuadre::Completo, Encuadre::Ampliado];
    pub const POR_DEFECTO: Encuadre = Encuadre::Recorte;

    pub fn nombre(self) -> &'static str {
        match self {
            Encuadre::Completo => "completo",
            Encuadre::Ampliado => "ampliado",
            Encuadre::Recorte => "recorte",
        }
    }

    pub fn desde(s: &str) -> Option<Encuadre> {
        Self::TODOS.into_iter().find(|e| e.nombre() == s)
    }
}

/// Qué audio lleva (los clips de OBS traen 4 pistas: mezcla, juego, micrófono, voces).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audio {
    /// Pista 1: juego + micrófono + voces de Discord.
    Todo,
    /// Juego + tu micrófono, sin las voces de Discord.
    JuegoMicro,
    /// Solo el juego.
    Juego,
}

impl Audio {
    pub const TODOS: [Audio; 3] = [Audio::Todo, Audio::JuegoMicro, Audio::Juego];

    pub fn nombre(self) -> &'static str {
        match self {
            Audio::Todo => "todo",
            Audio::JuegoMicro => "juego+micro",
            Audio::Juego => "juego",
        }
    }

    pub fn desde(s: &str) -> Option<Audio> {
        Self::TODOS.into_iter().find(|a| a.nombre() == s)
    }
}

#[cfg(windows)]
const FFMPEG: &str = "ffmpeg.exe";
/// Error (en inglés, para el registro) cuando no hay ffmpeg.
#[cfg(windows)]
pub const NO_HAY_FFMPEG: &str =
    "ffmpeg not found (put it next to axolot.exe or in the PATH; for example 'winget install Gyan.FFmpeg')";
#[cfg(not(windows))]
const FFMPEG: &str = "ffmpeg";
/// Error (en inglés, para el registro) cuando no hay ffmpeg.
#[cfg(not(windows))]
pub const NO_HAY_FFMPEG: &str = "ffmpeg not found (install it from your distribution)";

/// ffmpeg junto al exe, en el PATH o donde lo dejan instaladores conocidos.
pub fn ffmpeg() -> Option<PathBuf> {
    // Junto al exe primero (la versión portátil puede traerlo), luego el PATH y programas
    // conocidos que lo instalan.
    let junto = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(FFMPEG)))
        .filter(|f| f.is_file());
    if junto.is_some() {
        return junto;
    }
    let en_path = std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join(FFMPEG))
            .find(|f| f.is_file())
    });
    en_path.or_else(|| conocidos().into_iter().find(|p| p.is_file()))
}

/// Windows: sitios donde lo dejan programas e instaladores conocidos, armados con las
/// carpetas del sistema (no siempre están en `C:`): ShareX, File Converter, los enlaces de
/// winget (si Axolot se abrió antes de instalarlo, su PATH aún no los ve), Scoop y Chocolatey.
#[cfg(windows)]
fn conocidos() -> Vec<PathBuf> {
    let var = |n: &str| std::env::var_os(n).map(PathBuf::from);
    let mut v = Vec::new();
    for programas in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(p) = var(programas) {
            v.push(p.join("ShareX").join(FFMPEG));
            v.push(p.join("File Converter").join(FFMPEG));
        }
    }
    if let Some(l) = var("LOCALAPPDATA") {
        v.push(
            l.join("Microsoft")
                .join("WinGet")
                .join("Links")
                .join(FFMPEG),
        );
    }
    if let Some(u) = var("USERPROFILE") {
        v.push(u.join("scoop").join("shims").join(FFMPEG));
    }
    if let Some(d) = var("ProgramData") {
        v.push(d.join("chocolatey").join("bin").join(FFMPEG));
    }
    v
}

/// Linux: el del PATH basta (paquete de la distribución o del Flatpak).
#[cfg(not(windows))]
fn conocidos() -> Vec<PathBuf> {
    Vec::new()
}

/// Grafo de filtros de video; la salida se llama `[v]`.
pub fn filtro_video(e: Encuadre) -> String {
    // Fondo: la misma imagen llenando 9:16, difuminada a baja resolución (barato) y oscurecida.
    let fondo = format!(
        "[f]scale=270:480:force_original_aspect_ratio=increase,crop=270:480,gblur=sigma=12,\
         scale={ANCHO}:{ALTO},eq=brightness=-0.12:saturation=1.15[fondo]"
    );
    let sobre = |frente: &str| {
        format!(
            "[0:v]split=2[f][p];{fondo};[p]{frente}[frente];\
             [fondo][frente]overlay=(W-w)/2:(H-h)/2,setsar=1,format=yuv420p[v]"
        )
    };
    match e {
        Encuadre::Completo => sobre(&format!("scale={ANCHO}:-2:flags=lanczos")),
        Encuadre::Ampliado => sobre(&format!(
            "scale={}:-2:flags=lanczos,crop={ANCHO}:ih",
            ANCHO * 3 / 2
        )),
        Encuadre::Recorte => format!(
            "[0:v]crop=trunc(ih*9/16/2)*2:ih,scale={ANCHO}:{ALTO}:flags=lanczos,{NITIDEZ},\
             setsar=1,format=yuv420p[v]"
        ),
    }
}

/// Para qué red es la versión.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destino {
    /// 1080×1920 para TikTok, Reels y YouTube Shorts.
    Vertical(Encuadre),
    /// 16:9 a 2560×1440 para YouTube.
    Youtube,
}

impl Destino {
    fn filtro(self) -> String {
        match self {
            Destino::Vertical(e) => filtro_video(e),
            Destino::Youtube => {
                format!("[0:v]scale=2560:1440:flags=lanczos,{NITIDEZ},setsar=1,format=yuv420p[v]")
            }
        }
    }

    /// H.264 con la GPU en uso o con libx264. YouTube pide unos 24 Mb/s a 1440p60.
    pub(crate) fn video(self, hardware: bool) -> Vec<&'static str> {
        self.video_con(hardware, crate::codificador::gpu())
    }

    /// Extra: como [`Destino::video`] con la GPU indicada (NVENC con NVIDIA, AMF con AMD).
    pub(crate) fn video_con(
        self,
        hardware: bool,
        gpu: crate::codificador::Gpu,
    ) -> Vec<&'static str> {
        use crate::codificador::h264;
        match (self, hardware) {
            (Destino::Vertical(_), true) => h264(gpu, "16M", "24M", Some("32M")),
            (Destino::Vertical(_), false) => vec![
                "-c:v", "libx264", "-preset", "medium", "-crf", "18", "-maxrate", "24M",
                "-bufsize", "32M",
            ],
            (Destino::Youtube, true) => h264(gpu, "30M", "45M", Some("60M")),
            (Destino::Youtube, false) => vec![
                "-c:v", "libx264", "-preset", "medium", "-crf", "17", "-maxrate", "45M",
                "-bufsize", "60M",
            ],
        }
    }

    /// Carpeta de salida (ver [`crate::carpetas`]).
    pub fn carpeta(self) -> PathBuf {
        match self {
            Destino::Vertical(_) => crate::carpetas::tiktok(),
            Destino::Youtube => crate::carpetas::youtube(),
        }
    }

    fn sufijo(self) -> &'static str {
        match self {
            Destino::Vertical(_) => "vertical",
            Destino::Youtube => "youtube",
        }
    }
}

/// Volumen estándar de TikTok/YouTube (EBU R128 a −14 LUFS, picos ≤ −1,5 dBTP).
pub const VOLUMEN: &str = "loudnorm=I=-14:TP=-1.5:LRA=11";
/// El juego baja cuando hablas (la pista del micro manda), y vuelve en ~0,4 s.
pub const DUCKING: &str = "sidechaincompress=threshold=0.03:ratio=4:attack=20:release=400";

/// Grafo de audio de la entrada `i` con salida `[{salida}]`. `normalizar` añade el volumen
/// estándar. Con juego y micro separados, la voz se oye por encima del juego (ducking).
pub fn grafo_audio(
    a: Audio,
    pistas: usize,
    i: usize,
    salida: &str,
    normalizar: bool,
) -> Option<String> {
    let fin = if normalizar {
        format!(",{VOLUMEN}[{salida}]")
    } else {
        format!("[{salida}]")
    };
    match (a, pistas) {
        (_, 0) => None,
        (Audio::JuegoMicro, 3..) => Some(format!(
            "[{i}:a:2]asplit=2[mv{i}][mk{i}];[{i}:a:1][mk{i}]{DUCKING}[jd{i}];\
             [jd{i}][mv{i}]amix=inputs=2:normalize=0:duration=longest{fin}"
        )),
        (Audio::Juego, 2..) => Some(format!("[{i}:a:1]anull{fin}")),
        _ => Some(format!("[{i}:a:0]anull{fin}")),
    }
}

/// Filtro de audio (si hace falta) y la etiqueta a mapear.
pub fn audio(a: Audio, pistas: usize) -> (Option<String>, String) {
    match grafo_audio(a, pistas, 0, "a", true) {
        Some(f) => (Some(f), "[a]".into()),
        None => (None, String::new()),
    }
}

/// Argumentos de ffmpeg para convertir `entrada` → `salida` en vertical.
pub fn argumentos(
    entrada: &Path,
    salida: &Path,
    e: Encuadre,
    a: Audio,
    pistas: usize,
    hardware: bool,
    subtitulos: Option<&str>,
) -> Vec<OsString> {
    argumentos_para(
        entrada,
        salida,
        Destino::Vertical(e),
        a,
        pistas,
        hardware,
        subtitulos,
    )
}

/// Argumentos de ffmpeg para convertir `entrada` → `salida` según el destino.
pub fn argumentos_para(
    entrada: &Path,
    salida: &Path,
    d: Destino,
    a: Audio,
    pistas: usize,
    hardware: bool,
    subtitulos: Option<&str>,
) -> Vec<OsString> {
    let mut v: Vec<OsString> = Vec::new();
    let mut s = |x: &str| v.push(x.into());
    for x in ["-hide_banner", "-loglevel", "error", "-stats", "-y", "-i"] {
        s(x);
    }
    v.push(entrada.into());
    let (fa, etiqueta) = audio(a, pistas);
    let mut grafo = d.filtro();
    if let Some(srt) = subtitulos {
        // `srt` es un nombre simple: ffmpeg corre en su carpeta (sin escapar rutas de Windows).
        grafo = grafo.replacen("[v]", "[v0]", 1);
        grafo.push_str(&format!(
            ";[v0]subtitles=f={srt}:force_style='{}'[v]",
            crate::subtitulos::ESTILO
        ));
    }
    if let Some(f) = fa {
        grafo.push(';');
        grafo.push_str(&f);
    }
    let mut s = |x: &str| v.push(x.into());
    s("-filter_complex");
    s(&grafo);
    s("-map");
    s("[v]");
    if !etiqueta.is_empty() {
        s("-map");
        s(&etiqueta);
    }
    for x in d.video(hardware) {
        s(x);
    }
    for x in SALIDA_COMUN {
        s(x);
    }
    v.push(salida.into());
    v
}

/// Opciones de salida comunes a las versiones para redes (tras el codificador de video).
pub(crate) const SALIDA_COMUN: [&str; 22] = [
    "-profile:v",
    "high",
    "-g",
    "120",
    "-colorspace",
    "bt709",
    "-color_primaries",
    "bt709",
    "-color_trc",
    "bt709",
    "-color_range",
    "tv",
    "-c:a",
    "aac",
    "-b:a",
    "192k",
    "-ar",
    "48000",
    "-map_metadata",
    "-1",
    "-movflags",
    "+faststart",
];

/// `<carpeta>\<nombre> vertical.mp4`.
pub fn salida_para(entrada: &Path, carpeta: &Path) -> PathBuf {
    salida_de(entrada, carpeta, "vertical")
}

/// `<carpeta>\<nombre> <sufijo>.mp4`.
fn salida_de(entrada: &Path, carpeta: &Path, sufijo: &str) -> PathBuf {
    let base = entrada
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "clip".into());
    carpeta.join(format!("{base} {sufijo}.mp4"))
}

/// Cuántas pistas de audio tiene el archivo (según `ffmpeg -i`).
pub(crate) fn pistas_de_audio(ff: &Path, entrada: &Path) -> usize {
    Command::new(ff)
        .args(["-hide_banner", "-i"])
        .arg(entrada)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags_sin_ventana()
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stderr)
                .lines()
                .filter(|l| l.trim_start().starts_with("Stream #") && l.contains(": Audio:"))
                .count()
        })
        .unwrap_or(1)
}

pub(crate) trait SinVentana {
    fn creation_flags_sin_ventana(&mut self) -> &mut Self;
}

impl SinVentana for Command {
    fn creation_flags_sin_ventana(&mut self) -> &mut Self {
        #[cfg(not(windows))]
        use crate::linux::CommandExt;
        #[cfg(windows)]
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS: sin consola y sin quitarle CPU al juego.
        self.creation_flags(0x0800_0000 | 0x0000_4000)
    }
}

/// Convierte un clip. `en_silencio`: sin consola ni progreso (desde el visor, a prioridad baja).
pub fn convertir(
    entrada: &Path,
    e: Encuadre,
    a: Audio,
    en_silencio: bool,
) -> Result<PathBuf, String> {
    convertir_con(entrada, e, a, en_silencio, None)
}

/// Como [`convertir`], incrustando los subtítulos `.srt` si se dan.
pub fn convertir_con(
    entrada: &Path,
    e: Encuadre,
    a: Audio,
    en_silencio: bool,
    subtitulos: Option<&Path>,
) -> Result<PathBuf, String> {
    convertir_para(entrada, Destino::Vertical(e), a, en_silencio, subtitulos)
}

/// Convierte un clip para el destino dado (vertical o YouTube) en su carpeta.
pub fn convertir_para(
    entrada: &Path,
    d: Destino,
    a: Audio,
    en_silencio: bool,
    subtitulos: Option<&Path>,
) -> Result<PathBuf, String> {
    convertir_en(entrada, d, a, en_silencio, subtitulos, &d.carpeta())
}

fn convertir_en(
    entrada: &Path,
    d: Destino,
    a: Audio,
    en_silencio: bool,
    subtitulos: Option<&Path>,
    carpeta: &Path,
) -> Result<PathBuf, String> {
    let ff = ffmpeg().ok_or(NO_HAY_FFMPEG)?;
    if !entrada.is_file() {
        return Err(format!("{} does not exist", entrada.display()));
    }
    std::fs::create_dir_all(carpeta).map_err(|e| format!("{}: {e}", carpeta.display()))?;
    let salida = salida_de(entrada, carpeta, d.sufijo());
    let pistas = pistas_de_audio(&ff, entrada);
    let mut ultimo_error = String::new();
    for hardware in [true, false] {
        let mut c = Command::new(&ff);
        let srt = subtitulos
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy());
        c.args(argumentos_para(
            entrada,
            &salida,
            d,
            a,
            pistas,
            hardware,
            srt.as_deref(),
        ))
        .stdin(Stdio::null());
        if let Some(dir) = subtitulos.and_then(Path::parent) {
            c.current_dir(dir);
        }
        if en_silencio {
            c.stdout(Stdio::null())
                .stderr(Stdio::piped())
                .creation_flags_sin_ventana();
        }
        match c.output() {
            Ok(o) if o.status.success() && salida.is_file() => return Ok(salida),
            Ok(o) => {
                ultimo_error = String::from_utf8_lossy(&o.stderr)
                    .lines()
                    .rfind(|l| !l.trim().is_empty())
                    .unwrap_or("ffmpeg failed")
                    .to_owned();
                if !en_silencio && hardware {
                    eprintln!("(the hardware encoder failed; retrying with libx264)");
                }
            }
            Err(e) => return Err(format!("could not run ffmpeg: {e}")),
        }
    }
    let _ = std::fs::remove_file(&salida);
    Err(ultimo_error)
}

/// El video más reciente de la carpeta de grabaciones (clip o grabación).
pub fn ultimo_video(carpeta: &Path) -> Option<PathBuf> {
    crate::obs::video_nuevo(carpeta, std::time::SystemTime::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texto(v: &[OsString]) -> String {
        v.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn filtros_dan_1080x1920() {
        for e in Encuadre::TODOS {
            let f = filtro_video(e);
            assert!(f.starts_with("[0:v]") && f.ends_with("[v]"), "{f}");
            assert!(f.contains("format=yuv420p"));
        }
        assert!(filtro_video(Encuadre::Completo).contains("scale=1080:-2"));
        assert!(filtro_video(Encuadre::Ampliado).contains("scale=1620:-2"));
        let recorte = filtro_video(Encuadre::Recorte);
        assert!(!recorte.contains("gblur") && recorte.contains("scale=1080:1920"));
        assert!(recorte.contains("cas=strength"));
        // Pantalla completa por defecto, y primero en el menú.
        assert_eq!(Encuadre::POR_DEFECTO, Encuadre::Recorte);
        assert_eq!(Encuadre::TODOS[0], Encuadre::POR_DEFECTO);
        assert_eq!(Encuadre::desde("ampliado"), Some(Encuadre::Ampliado));
        assert_eq!(Encuadre::desde("x"), None);
    }

    #[test]
    fn audio_segun_pistas() {
        let f = |a, p| audio(a, p).0.unwrap_or_default();
        assert!(f(Audio::Todo, 4).starts_with("[0:a:0]anull,loudnorm"));
        assert!(f(Audio::Juego, 4).starts_with("[0:a:1]anull,loudnorm"));
        let (g, et) = audio(Audio::JuegoMicro, 4);
        let g = g.unwrap();
        assert!(g.contains("sidechaincompress") && g.contains("amix=inputs=2"));
        assert!(g.ends_with(",loudnorm=I=-14:TP=-1.5:LRA=11[a]"), "{g}");
        assert_eq!(et, "[a]");
        // Archivo con una sola pista (no es de OBS): se usa la que hay.
        assert!(f(Audio::JuegoMicro, 1).starts_with("[0:a:0]"));
        assert!(f(Audio::Juego, 1).starts_with("[0:a:0]"));
        assert_eq!(audio(Audio::Todo, 0), (None, String::new()));
        assert_eq!(Audio::desde("juego+micro"), Some(Audio::JuegoMicro));
    }

    #[test]
    fn argumentos_completos() {
        let dir = std::env::temp_dir();
        let ent = &dir.join("v").join("Replay 1.mkv");
        let tiktok = dir.join("t");
        let sal = salida_para(ent, &tiktok);
        // Las versiones para redes son siempre MP4, venga el clip en el contenedor que venga.
        assert_eq!(sal, tiktok.join("Replay 1 vertical.mp4"));
        let hw = texto(&argumentos(
            ent,
            &sal,
            Encuadre::Completo,
            Audio::JuegoMicro,
            4,
            true,
            None,
        ));
        assert!(hw.contains("-c:v h264_amf"));
        assert!(hw.contains("-map [v] -map [a]"));
        assert!(hw.contains("amix"));
        assert!(hw.ends_with("vertical.mp4"));
        let sw = texto(&argumentos(
            ent,
            &sal,
            Encuadre::Recorte,
            Audio::Todo,
            4,
            false,
            None,
        ));
        assert!(sw.contains("-c:v libx264") && sw.contains("[0:a:0]anull,loudnorm"));
        assert!(hw.contains("sidechaincompress") && hw.contains("loudnorm=I=-14"));
        let mudo = texto(&argumentos(
            ent,
            &sal,
            Encuadre::Recorte,
            Audio::Todo,
            0,
            false,
            None,
        ));
        assert!(!mudo.contains("-map 0:a"));
        let con_subs = texto(&argumentos(
            ent,
            &sal,
            Encuadre::Completo,
            Audio::JuegoMicro,
            4,
            true,
            Some("s.srt"),
        ));
        assert!(
            con_subs.contains("format=yuv420p[v0];[v0]subtitles"),
            "{con_subs}"
        );
        assert!(con_subs.contains("[v0]subtitles=f=s.srt:force_style='FontName=Arial Black"));
        assert!(con_subs.contains("-map [v]"));
    }

    #[test]
    fn version_para_youtube() {
        let dir = std::env::temp_dir();
        let ent = &dir.join("v").join("Replay 1 (reacción).mp4");
        let yt = dir.join("YouTube");
        let sal = salida_de(ent, &yt, Destino::Youtube.sufijo());
        assert_eq!(sal, yt.join("Replay 1 (reacción) youtube.mp4"));
        let hw = texto(&argumentos_para(
            ent,
            &sal,
            Destino::Youtube,
            Audio::JuegoMicro,
            4,
            true,
            None,
        ));
        assert!(
            hw.contains("[0:v]scale=2560:1440:flags=lanczos,cas=strength"),
            "{hw}"
        );
        assert!(hw.contains("-c:v h264_amf") && hw.contains("-b:v 30M"));
        assert!(hw.contains("sidechaincompress") && hw.contains("-map [v] -map [a]"));
        assert!(!hw.contains("gblur"));
        let sw = texto(&argumentos_para(
            ent,
            &sal,
            Destino::Youtube,
            Audio::Todo,
            4,
            false,
            None,
        ));
        assert!(sw.contains("-c:v libx264") && sw.contains("-crf 17"));
        assert!(Destino::Vertical(Encuadre::Recorte)
            .carpeta()
            .ends_with("TikTok"));
        assert!(Destino::Youtube.carpeta().ends_with("YouTube"));
    }

    /// Convierte un clip real (`CHIAKI_CLIP`) a vertical y YouTube en `CHIAKI_SALIDA`.
    /// `cargo test -p chiaki-plus clip_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn clip_real() {
        let clip = PathBuf::from(std::env::var_os("CHIAKI_CLIP").expect("CHIAKI_CLIP"));
        let dir = PathBuf::from(std::env::var_os("CHIAKI_SALIDA").expect("CHIAKI_SALIDA"));
        for d in [Destino::Vertical(Encuadre::POR_DEFECTO), Destino::Youtube] {
            let t = std::time::Instant::now();
            let s = convertir_en(&clip, d, Audio::JuegoMicro, true, None, &dir).unwrap();
            println!(
                "{d:?}: {} en {:.1} s",
                s.display(),
                t.elapsed().as_secs_f64()
            );
        }
    }
}
