// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Partida completa más ligera. OBS graba la partida y el búfer de clips con el mismo
//! codificador, así que no admite dos calidades: la partida se graba igual y, al terminar,
//! un proceso aparte (`axolot.exe --comprimir <video> <calidad> [pid]`) la recodifica por
//! hardware con la GPU en uso (ver [`crate::codificador`]: AV1 o, si la GPU no puede, HEVC;
//! calidad constante con tope de bitrate) y reemplaza el original, en su mismo contenedor
//! (MP4, MOV o MKV). Los clips de 30 s, los resúmenes y las versiones TikTok/YouTube no se
//! tocan: quedan en la calidad original.
//!
//! El original solo se reemplaza si la copia dura lo mismo y ocupa menos; si ningún
//! codificador funciona, se queda como estaba.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use crate::vertical::ffmpeg;

/// Nivel QVBR por defecto (más alto = mejor). Con una partida de acción (AV1 CQP 23 de OBS,
/// 15 Mbps) deja ≈36 % del tamaño con SSIM 0,965; mejor que VBR a 6 Mbps y sin inflar las
/// escenas quietas.
pub const POR_DEFECTO: u32 = 20;
/// Opciones de Ajustes: (nivel QVBR, texto en el idioma actual). 0 = calidad original (no se
/// comprime).
pub fn opciones() -> [(u32, &'static str); 4] {
    use chiaki_i18n::t;
    [
        (0, t!("plus.compress.original")),
        (28, t!("plus.compress.high")),
        (24, t!("plus.compress.medium")),
        (20, t!("plus.compress.light")),
    ]
}
/// Tope de bitrate del vídeo comprimido (kbit/s).
const TOPE_KBPS: u32 = 9000;
/// Por debajo de esto (vídeo + audio) la grabación ya ocupa poco (menú, reposo): se deja.
const YA_LIGERA_KBPS: u32 = 2500;
/// Etiqueta en los metadatos de la copia comprimida (evita comprimir dos veces).
const MARCA: &str = "chiaki: partida comprimida";
/// Cuánto esperar a que OBS suelte el archivo.
const ESPERA_ARCHIVO: Duration = Duration::from_secs(600);
/// Cuánto esperar al resumen (que lee la grabación original).
pub(crate) const ESPERA_RESUMEN: Duration = Duration::from_secs(3 * 3600);
/// Diferencia máxima de duración entre el original y la copia.
const TOLERANCIA_S: f64 = 2.0;
/// Temporales de una compresión cortada (apagado, cierre forzado) más viejos que esto se borran.
const TEMPORAL_ABANDONADO: Duration = Duration::from_secs(3600);
/// Lo que lleva el nombre de la copia en curso: `partida.comprimiendo.mkv`.
const MARCA_TEMPORAL: &str = ".comprimiendo.";
/// Contenedores que se comprimen (FLV y MPEG-TS no admiten bien AV1/HEVC: se dejan).
const CONTENEDORES: [&str; 4] = ["mp4", "mov", "m4v", "mkv"];
/// CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS.
const SIN_VENTANA_BAJA: u32 = 0x0800_0000 | 0x0000_4000;

/// Ajuste `plus/partida_calidad` → nivel QVBR (0 = original).
pub fn calidad_de(v: i64) -> u32 {
    if v <= 0 {
        0
    } else {
        v.clamp(10, 40) as u32
    }
}

/// ¿Es el temporal de una compresión en curso?
pub fn es_temporal(p: &Path) -> bool {
    let Some(stem) = p.file_stem().map(|n| n.to_string_lossy().to_lowercase()) else {
        return false;
    };
    crate::clips::es_video(p) && format!("{stem}.").ends_with(MARCA_TEMPORAL)
}

/// ¿Está en un contenedor que se puede comprimir?
pub fn se_puede_comprimir(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| CONTENEDORES.iter().any(|c| e.eq_ignore_ascii_case(c)))
}

/// `partida.mkv` → `partida.comprimiendo.mkv` (misma carpeta y mismo contenedor: luego se
/// renombra encima).
pub fn ruta_temporal(video: &Path) -> PathBuf {
    let base = video
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = video
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_else(|| "mp4".into());
    video.with_file_name(format!("{base}{MARCA_TEMPORAL}{ext}"))
}

/// ¿MP4/MOV? (HEVC ahí va con la etiqueta `hvc1`, la que piden los reproductores de Apple).
fn es_mp4(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["mp4", "mov", "m4v"]
            .iter()
            .any(|c| e.eq_ignore_ascii_case(c))
    })
}

/// Argumentos de ffmpeg: vídeo en AV1 por hardware con calidad constante y todas las pistas de
/// audio copiadas tal cual (juego, micrófono, Discord…).
pub fn argumentos_ffmpeg(entrada: &Path, salida: &Path, calidad: u32) -> Vec<OsString> {
    argumentos_ffmpeg_con(
        entrada,
        salida,
        calidad,
        crate::codificador::gpu(),
        crate::codificador::Codec::Av1,
    )
}

/// Extra: como [`argumentos_ffmpeg`] con la GPU indicada: AV1 NVENC con NVIDIA, AV1 AMF (QVBR)
/// con AMD. Antes era siempre AMF: con una NVIDIA y gráficos AMD integrados sin AV1 (Ryzen),
/// la partida no se comprimía.
pub fn argumentos_ffmpeg_con(
    entrada: &Path,
    salida: &Path,
    calidad: u32,
    gpu: crate::codificador::Gpu,
    codec: crate::codificador::Codec,
) -> Vec<OsString> {
    let mut v: Vec<OsString> = ["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-i"]
        .map(OsString::from)
        .into();
    v.push(entrada.into());
    let tope = format!("{TOPE_KBPS}k");
    let buf = format!("{}k", TOPE_KBPS * 2);
    for a in ["-map", "0:v:0", "-map", "0:a?", "-map_metadata", "0"] {
        v.push(a.into());
    }
    for a in crate::codificador::con_calidad(codec, gpu, calidad, &tope, &buf) {
        v.push(a.into());
    }
    if codec == crate::codificador::Codec::Hevc && es_mp4(salida) {
        v.extend(["-tag:v".into(), "hvc1".into()]);
    }
    for a in ["-g", "120", "-c:a", "copy", "-metadata"] {
        v.push(a.into());
    }
    v.push(format!("comment={MARCA}").into());
    v.push(salida.into());
    v
}

/// Duración en segundos según la cabecera de ffmpeg (`Duration: 00:12:03.45`).
pub fn duracion_de(info: &str) -> Option<f64> {
    let i = info.find("Duration: ")? + "Duration: ".len();
    let t = info[i..].split(',').next()?.trim();
    let mut partes = t.split(':');
    let h: f64 = partes.next()?.parse().ok()?;
    let m: f64 = partes.next()?.parse().ok()?;
    let s: f64 = partes.next()?.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

/// Bitrate total (kbit/s) de la línea `Duration: …, bitrate: 15824 kb/s`.
pub fn bitrate_de(info: &str) -> Option<u32> {
    let linea = info.lines().find(|l| l.contains("Duration: "))?;
    let i = linea.find("bitrate: ")? + "bitrate: ".len();
    linea[i..].split_whitespace().next()?.parse().ok()
}

/// Cabecera de ffmpeg de un archivo (sale por stderr).
fn info(ff: &Path, p: &Path) -> String {
    #[cfg(not(windows))]
    use crate::linux::CommandExt;
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;
    Command::new(ff)
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(p)
        .stdin(Stdio::null())
        .creation_flags(SIN_VENTANA_BAJA)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stderr).into_owned())
        .unwrap_or_default()
}

/// Linux: sin abrir en exclusiva, se mira en `/proc` si otro proceso lo tiene abierto.
#[cfg(not(windows))]
fn esperar_libre(p: &Path, limite: Duration) -> bool {
    let inicio = Instant::now();
    while crate::linux::abierto_por_otro(p) {
        if inicio.elapsed() >= limite {
            return false;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
    p.is_file()
}

/// Espera a que nadie (OBS) tenga el archivo abierto.
#[cfg(windows)]
fn esperar_libre(p: &Path, limite: Duration) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    let inicio = Instant::now();
    loop {
        if std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(p)
            .is_ok()
        {
            return true;
        }
        if inicio.elapsed() >= limite {
            return false;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Linux: hasta que desaparece `/proc/<pid>`.
#[cfg(not(windows))]
pub(crate) fn esperar_proceso(pid: u32, limite: Duration) {
    let inicio = Instant::now();
    let ruta = std::path::PathBuf::from(format!("/proc/{pid}"));
    while ruta.exists() && inicio.elapsed() < limite {
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Espera a que termine el proceso `pid` (el resumen, que lee el original).
#[cfg(windows)]
pub(crate) fn esperar_proceso(pid: u32, limite: Duration) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    // SAFETY: handle propio, se cierra siempre; la espera no toca memoria.
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return;
        };
        WaitForSingleObject(h, limite.as_millis().min(u128::from(u32::MAX - 1)) as u32);
        let _ = CloseHandle(h);
    }
}

/// Borra temporales de compresiones cortadas (más de una hora sin escribirse).
fn limpiar_abandonados(carpeta: &Path) {
    let Ok(dir) = std::fs::read_dir(carpeta) else {
        return;
    };
    let ahora = SystemTime::now();
    for e in dir.flatten() {
        let p = e.path();
        let viejo = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| ahora.duration_since(t).ok())
            .is_some_and(|d| d >= TEMPORAL_ABANDONADO);
        if es_temporal(&p) && viejo && std::fs::remove_file(&p).is_ok() {
            tracing::info!("plus: deleting abandoned temp file {}", p.display());
        }
    }
}

/// Pasa las fechas del original a la copia (la retención y las marcas las usan).
fn copiar_fechas(de: &Path, a: &Path) -> std::io::Result<()> {
    #[cfg(not(windows))]
    use crate::linux::FileTimesExt;
    #[cfg(windows)]
    use std::os::windows::fs::FileTimesExt;
    let m = std::fs::metadata(de)?;
    let mut t = std::fs::FileTimes::new().set_modified(m.modified()?);
    if let Ok(c) = m.created() {
        t = t.set_created(c);
    }
    std::fs::OpenOptions::new()
        .write(true)
        .open(a)?
        .set_times(t)
}

/// Comprime la partida y reemplaza el original. Devuelve (bytes antes, bytes después).
pub fn comprimir(video: &Path, calidad: u32) -> Result<(u64, u64), String> {
    if !se_puede_comprimir(video) {
        return Err(format!(
            "{}: only MP4, MOV and MKV recordings are compressed: leaving it as is",
            video.display()
        ));
    }
    let ff = ffmpeg().ok_or("ffmpeg not found")?;
    if let Some(c) = video.parent() {
        limpiar_abandonados(c);
    }
    if !esperar_libre(video, ESPERA_ARCHIVO) {
        return Err(format!(
            "{} is still open (is OBS still recording?): leaving it as is",
            video.display()
        ));
    }
    let original = info(&ff, video);
    if original.contains(MARCA) {
        return Err("already compressed".into());
    }
    let dur = duracion_de(&original).ok_or("unknown recording duration")?;
    if let Some(kbps) = bitrate_de(&original).filter(|k| *k < YA_LIGERA_KBPS) {
        return Err(format!(
            "already small ({kbps} kb/s, almost no motion): leaving it as is"
        ));
    }
    let antes = std::fs::metadata(video).map_err(|e| e.to_string())?.len();
    let tmp = ruta_temporal(video);
    let fallo = |e: String| {
        let _ = std::fs::remove_file(&tmp);
        Err(e)
    };

    #[cfg(not(windows))]
    use crate::linux::CommandExt;
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;
    // AV1 y, si la GPU no lo codifica (o no hay codificador por hardware), HEVC.
    let gpu = crate::codificador::gpu();
    let mut error = String::new();
    let mut hecho = false;
    for codec in crate::codificador::COMPRESIONES {
        let salida = Command::new(&ff)
            .args(argumentos_ffmpeg_con(video, &tmp, calidad, gpu, codec))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(SIN_VENTANA_BAJA)
            .output();
        let nombre = codec.codificador(gpu);
        match salida {
            Ok(o) if o.status.success() => {
                tracing::info!("plus: recording compressed with {nombre}");
                hecho = true;
                break;
            }
            Ok(o) => {
                let e = String::from_utf8_lossy(&o.stderr);
                // El runtime de AMF escribe ruido de onnxruntime: el error es la última línea útil.
                let e = e
                    .lines()
                    .rev()
                    .find(|l| !l.contains("onnxruntime") && !l.starts_with("core "))
                    .unwrap_or("no details");
                tracing::info!("plus: {nombre} failed: {e}");
                error = format!("ffmpeg failed with {nombre}: {e}");
                let _ = std::fs::remove_file(&tmp);
            }
            Err(e) => return fallo(format!("could not run ffmpeg: {e}")),
        }
    }
    if !hecho {
        return fallo(format!("{error} (no hardware encoder worked)"));
    }

    let despues = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    let dur_copia = duracion_de(&info(&ff, &tmp)).unwrap_or(0.0);
    if (dur_copia - dur).abs() > TOLERANCIA_S {
        return fallo(format!(
            "the copy lasts {dur_copia:.1} s and the original {dur:.1} s: keeping the original"
        ));
    }
    if despues == 0 || despues >= antes {
        return fallo("the copy is not smaller: keeping the original".into());
    }
    if let Err(e) = copiar_fechas(video, &tmp) {
        tracing::warn!("plus: could not copy the recording's timestamps: {e}");
    }
    // Renombrar encima reemplaza el original de una vez.
    if let Err(e) = std::fs::rename(&tmp, video) {
        return fallo(format!("could not replace the original: {e}"));
    }
    Ok((antes, despues))
}

/// Lo que hace `axolot.exe --comprimir`: espera al resumen (si lo hay) y comprime.
pub fn ejecutar(video: &Path, calidad: u32, tras: Option<u32>) -> Result<(u64, u64), String> {
    if let Some(pid) = tras {
        esperar_proceso(pid, ESPERA_RESUMEN);
    }
    comprimir(video, calidad)
}

/// Argumentos de `axolot.exe --comprimir <video> <calidad> [pid del resumen]`.
pub fn argumentos_proceso(video: &Path, calidad: u32, tras: Option<u32>) -> Vec<OsString> {
    let mut v: Vec<OsString> = vec![
        "--comprimir".into(),
        video.into(),
        calidad.to_string().into(),
    ];
    if let Some(p) = tras {
        v.push(p.to_string().into());
    }
    v
}

/// Lee lo que [`argumentos_proceso`] escribió (lo que va tras `--comprimir`).
pub fn leer_argumentos(args: &[String]) -> Option<(PathBuf, u32, Option<u32>)> {
    let [video, calidad, resto @ ..] = args else {
        return None;
    };
    let calidad = calidad_de(calidad.parse().ok()?);
    (calidad > 0).then(|| {
        (
            PathBuf::from(video),
            calidad,
            resto.first().and_then(|p| p.parse().ok()),
        )
    })
}

/// Lanza la compresión en un proceso aparte que sigue aunque cierres chiaki.
pub fn lanzar_aparte(
    video: &Path,
    calidad: u32,
    tras: Option<u32>,
) -> Result<std::process::Child, String> {
    crate::proceso::aparte(&argumentos_proceso(video, calidad, tras))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_la_cabecera() {
        let t = "Input #0, mov,mp4\n  Duration: 01:02:03.50, start: 0.000000, bitrate: 15824 kb/s\n  Stream #0:1: Audio: aac, 283 kb/s\n";
        assert_eq!(duracion_de(t), Some(3723.5));
        assert_eq!(bitrate_de(t), Some(15824));
        assert_eq!(duracion_de("  Duration: N/A, bitrate: N/A"), None);
        assert_eq!(bitrate_de("  Duration: N/A, bitrate: N/A"), None);
        assert_eq!(duracion_de("nada"), None);
    }

    #[test]
    fn argumentos_y_rutas() {
        let dir = std::env::temp_dir().join("Vídeos de prueba");
        let v = dir.join("2026-11-23 20-28-33.mp4");
        let t = ruta_temporal(&v);
        assert_eq!(t, dir.join("2026-11-23 20-28-33.comprimiendo.mp4"));
        assert!(es_temporal(&t) && !es_temporal(&v));
        let a: Vec<String> = argumentos_ffmpeg(&v, &t, 20)
            .iter()
            .map(|x| x.to_string_lossy().into_owned())
            .collect();
        let tras = |k: &str| a[a.iter().position(|x| x == k).unwrap() + 1].clone();
        assert_eq!(tras("-c:v"), "av1_amf");
        assert_eq!(tras("-rc"), "qvbr");
        assert_eq!(tras("-qvbr_quality_level"), "20");
        assert_eq!(tras("-maxrate"), "9000k");
        assert_eq!(tras("-c:a"), "copy", "todas las pistas de audio intactas");
        assert_eq!(tras("-metadata"), format!("comment={MARCA}"));
        assert_eq!(a.last().unwrap(), &t.to_string_lossy());
    }

    #[test]
    fn conserva_el_contenedor() {
        use crate::codificador::{Codec, Gpu};
        let dir = std::env::temp_dir();
        let mkv = dir.join("partida 1.mkv");
        let t = ruta_temporal(&mkv);
        assert_eq!(t, dir.join("partida 1.comprimiendo.mkv"));
        assert!(es_temporal(&t), "también en MKV");
        // Las de antes (siempre .comprimiendo.mp4) se siguen reconociendo.
        assert!(es_temporal(&dir.join("x.comprimiendo.mp4")));
        assert!(!es_temporal(&dir.join("x.comprimiendo marcas.txt")));
        assert!(!es_temporal(&dir.join("comprimiendo.mp4")));
        assert!(se_puede_comprimir(&mkv) && se_puede_comprimir(&dir.join("a.MOV")));
        assert!(!se_puede_comprimir(&dir.join("a.flv")) && !se_puede_comprimir(&dir.join("a.ts")));
        let texto = |a: Vec<OsString>| {
            a.iter()
                .map(|x| x.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        // HEVC: en MP4 con la etiqueta hvc1; en MKV sin ella.
        let mp4 = dir.join("a.mp4");
        let hevc_mp4 = texto(argumentos_ffmpeg_con(
            &mp4,
            &ruta_temporal(&mp4),
            20,
            Gpu::Nvidia,
            Codec::Hevc,
        ));
        assert!(hevc_mp4.contains("-c:v hevc_nvenc") && hevc_mp4.contains("-tag:v hvc1"));
        let hevc_mkv = texto(argumentos_ffmpeg_con(&mkv, &t, 20, Gpu::Amd, Codec::Hevc));
        assert!(hevc_mkv.contains("-c:v hevc_amf") && !hevc_mkv.contains("hvc1"));
        let av1 = texto(argumentos_ffmpeg_con(&mkv, &t, 20, Gpu::Intel, Codec::Av1));
        assert!(av1.contains("-c:v av1_qsv") && av1.ends_with(&*t.to_string_lossy()));
    }

    #[test]
    fn no_toca_contenedores_que_no_sabe_comprimir() {
        let e = comprimir(&std::env::temp_dir().join("no-existe.flv"), 20).unwrap_err();
        assert!(e.contains("leaving it as is"), "{e}");
    }

    #[test]
    fn ida_y_vuelta_de_argumentos() {
        let v = &std::env::temp_dir().join("Mi partida ñ.mp4");
        let s = |a: Vec<OsString>| -> Vec<String> {
            a.iter()
                .skip(1)
                .map(|x| x.to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(
            leer_argumentos(&s(argumentos_proceso(v, 20, Some(42)))),
            Some((v.to_path_buf(), 20, Some(42)))
        );
        assert_eq!(
            leer_argumentos(&s(argumentos_proceso(v, 28, None))),
            Some((v.to_path_buf(), 28, None))
        );
        assert_eq!(leer_argumentos(&["a.mp4".into(), "0".into()]), None);
        assert_eq!(calidad_de(0), 0);
        assert_eq!(calidad_de(3), 10);
        assert_eq!(calidad_de(24), 24);
        assert!(opciones().iter().any(|(c, _)| *c == POR_DEFECTO));
    }

    /// Comprime una copia de una grabación real (`CHIAKI_PARTIDA`) y la reemplaza.
    /// `cargo test -p chiaki-plus partida_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn partida_real() {
        let p = PathBuf::from(std::env::var_os("CHIAKI_PARTIDA").expect("CHIAKI_PARTIDA"));
        let t = Instant::now();
        let (a, d) = comprimir(&p, POR_DEFECTO).unwrap();
        println!(
            "{:.1} MB → {:.1} MB ({:.0} %) en {:.1} s",
            a as f64 / 1e6,
            d as f64 / 1e6,
            d as f64 * 100.0 / a as f64,
            t.elapsed().as_secs_f64()
        );
        let otra = comprimir(&p, POR_DEFECTO).unwrap_err();
        assert!(otra.contains("already compressed"), "{otra}");
    }
}
