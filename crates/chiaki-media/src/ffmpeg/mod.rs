// SPDX-License-Identifier: AGPL-3.0-only
//! FFmpeg-Zugriff über **dynamisches Laden** (libloading) — bewusst KEINE
//! ffmpeg-sys/ffmpeg-next-Crate, denn die erwarten Linkzeit-Bindings (.lib) und
//! eine feste Version. Wir laden genau die Shared-Build-DLLs, die der chiaki-ng-
//! Remaster-Build mitbringt:
//!
//! - `avutil-59.dll`, `avcodec-61.dll`, `swscale-8.dll` (FFmpeg n7.1)
//!
//! Suche-Reihenfolge (erste Fundstelle gewinnt, pro Kandidaten-Ordner werden alle
//! drei DLLs gemeinsam geladen):
//! 1. exe-dir
//! 2. `<exe-dir>/ffmpeg/bin` ( portable chiaki-Layout)
//! 3. `CHIAKI_FFMPEG_DIR` (Umgebung)
//! 4. PATH (Standard-DLL-Suche mit nacktem Namen)
//!
//! Beim ersten `init()` wird zusätzlich der av_log-Callback auf eine tracing-Bridge
//! gesetzt (ChiakiLog-Mapping gemäß CONVENTIONS: DEBUG→debug, VERBOSE→trace).
//!
//! Diese Bindings pinnen die ABI-Majors 59/61/8 (Struct-Felder sind transkribiert,
//! siehe `sys`). Lädt man andere Majors, bricht `init` mit Fehler ab.

pub mod sys;

use std::ffi::{c_char, CStr};
use std::os::raw::{c_int, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use chiaki_core::{ChiakiError, ChiakiResult};
use libloading::Library;
use thiserror::Error;

use sys::Api;

/// Un juego de bibliotecas de FFmpeg con el que sabe trabajar este cargador (las tres mayores
/// tienen que coincidir). Los campos de estructuras que usamos están en el mismo sitio en las
/// tres versiones salvo los de `AVFrame` de [`sys::AVFrameOffsets`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Abi {
    /// Versión de FFmpeg para el log ("7.1").
    pub ffmpeg: &'static str,
    pub avutil: u32,
    pub avcodec: u32,
    pub swscale: u32,
}

/// FFmpeg 7.1: el de referencia, el que va con Axolot en Windows y en los paquetes de Linux.
const ABI_7_1: Abi = Abi { ffmpeg: "7.1", avutil: 59, avcodec: 61, swscale: 8 };

/// FFmpeg 8 and 9 (only AVFrame moved: see [`sys::AVFrameOffsets`]).
#[cfg(any(not(windows), target_arch = "aarch64"))]
const ABI_8: Abi = Abi { ffmpeg: "8", avutil: 60, avcodec: 62, swscale: 9 };
#[cfg(not(windows))]
const ABI_9: Abi = Abi { ffmpeg: "9", avutil: 61, avcodec: 63, swscale: 10 };

/// Windows: solo las DLL de FFmpeg 7.1 que van junto a axolot.exe.
#[cfg(all(windows, not(target_arch = "aarch64")))]
const ABIS: &[Abi] = &[ABI_7_1];
/// Windows on Arm: there is no FFmpeg 7.1 build for it, so Axolot ships FFmpeg 8.1 there.
#[cfg(all(windows, target_arch = "aarch64"))]
const ABIS: &[Abi] = &[ABI_7_1, ABI_8];
/// Linux: el FFmpeg de la distro si es 7.1, 8 o 9 (por orden de preferencia: el de referencia
/// primero).
#[cfg(not(windows))]
const ABIS: &[Abi] = &[ABI_7_1, ABI_8, ABI_9];

impl Abi {
    /// Nombres de archivo de avutil, avcodec y swscale (DLL en Windows, soname en Linux).
    fn archivos(&self) -> [String; 3] {
        if cfg!(windows) {
            [
                format!("avutil-{}.dll", self.avutil),
                format!("avcodec-{}.dll", self.avcodec),
                format!("swscale-{}.dll", self.swscale),
            ]
        } else {
            [
                format!("libavutil.so.{}", self.avutil),
                format!("libavcodec.so.{}", self.avcodec),
                format!("libswscale.so.{}", self.swscale),
            ]
        }
    }
}

#[derive(Debug, Error)]
pub(crate) enum LoadError {
    #[error("DLL `{dll}` not found (tried: {tried})")]
    NotFound { dll: String, tried: String },
    #[error("symbol lookup failed: {0}: {1}")]
    Symbol(String, #[source] libloading::Error),
    #[error("version mismatch: {dll} reports major {found}, expected {expected}")]
    Version {
        dll: String,
        found: u32,
        expected: u32,
    },
    /// Extra: el FFmpeg encontrado no trae el decodificador (algunas distros lo quitan).
    #[error("it has no {0} decoder")]
    SinDecodificador(&'static str),
}

impl From<LoadError> for ChiakiError {
    fn from(e: LoadError) -> Self {
        tracing::error!("FFmpeg load failed: {e}");
        match e {
            LoadError::NotFound { .. } => ChiakiError::Uninitialized,
            LoadError::Symbol(..) => ChiakiError::Unknown,
            LoadError::Version { .. } => ChiakiError::VersionMismatch,
            LoadError::SinDecodificador(_) => ChiakiError::Uninitialized,
        }
    }
}

/// Geladene FFmpeg-Bibliotheken (Handles + aufgelöste Funktionen).
pub struct FfmpegLib {
    /// Reihenfolge beachten: avutil zuerst (avcodec hängt davon ab), swscale zuletzt.
    _avutil: Library,
    _avcodec: Library,
    _swscale: Library,
    api: Api,
    /// Extra: qué versión se cargó y dónde están los campos de `AVFrame` en ella.
    abi: Abi,
    frame: sys::AVFrameOffsets,
}

impl FfmpegLib {
    /// Aufgelöste FFI-Funktionen. `init()` muss vorher gelaufen sein.
    pub fn api(&self) -> &Api {
        &self.api
    }

    /// Extra: la versión de FFmpeg cargada.
    pub fn abi(&self) -> Abi {
        self.abi
    }

    /// Extra: desplazamientos de los campos de `AVFrame` que dependen de la versión.
    pub fn frame(&self) -> &sys::AVFrameOffsets {
        &self.frame
    }

    /// Extra: versión completa de libavcodec ("61.19.101").
    pub fn version_avcodec(&self) -> String {
        // SAFETY: consulta sin efectos sobre un símbolo ya resuelto.
        let v = unsafe { (self.api.avcodec_version)() };
        format!("{}.{}.{}", v >> 16, (v >> 8) & 0xff, v & 0xff)
    }
}

static FFMPEG: OnceLock<FfmpegLib> = OnceLock::new();
static LOG_BRIDGE_INSTALLED: AtomicBool = AtomicBool::new(false);

/// Lädt die FFmpeg-DLLs (einmalig pro Prozess) und installiert die av_log→tracing-
/// Bridge. Bei jedem weiteren Aufruf wird die bestehende Instanz zurückgegeben.
pub fn init() -> ChiakiResult<&'static FfmpegLib> {
    if let Some(lib) = FFMPEG.get() {
        return Ok(lib);
    }
    let lib = load()?;
    match FFMPEG.set(lib) {
        Ok(()) => {}
        Err(existing) => {
            // Doppel-Init (Race) — die zuerst Eingesetzte gewinnt; Library-Drop ist ok.
            drop(existing);
        }
    }
    install_log_bridge();
    Ok(FFMPEG.get().expect("just set"))
}

/// De dónde puede salir FFmpeg, en orden.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Origen {
    /// Una carpeta concreta (se cargan las tres bibliotecas de ahí).
    Carpeta(PathBuf, &'static str),
    /// La búsqueda normal del sistema (PATH en Windows, el cargador dinámico en Linux).
    Sistema,
}

/// Orden de búsqueda.
///
/// Windows (como siempre): junto al exe, `<exe>/ffmpeg/bin`, `CHIAKI_FFMPEG_DIR` y el PATH.
///
/// Linux: `CHIAKI_FFMPEG_DIR` si está puesta (para pruebas y para forzar uno), después el FFmpeg
/// de la distro o del runtime de Flatpak, y si no hay uno que sirva, el que va con Axolot
/// (`../lib/axolot`: `/usr/lib/axolot`, `/app/lib/axolot`) o junto al ejecutable.
fn origenes() -> Vec<Origen> {
    let mut v = Vec::new();
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from));
    let de_entorno = std::env::var_os("CHIAKI_FFMPEG_DIR")
        .filter(|d| !d.is_empty())
        .map(|d| Origen::Carpeta(PathBuf::from(d), "CHIAKI_FFMPEG_DIR"));
    if cfg!(windows) {
        if let Some(dir) = &exe_dir {
            v.push(Origen::Carpeta(dir.clone(), "next to the executable"));
            v.push(Origen::Carpeta(dir.join("ffmpeg").join("bin"), "portable layout"));
        }
        v.extend(de_entorno);
        v.push(Origen::Sistema);
    } else {
        v.extend(de_entorno);
        v.push(Origen::Sistema);
        if let Some(dir) = &exe_dir {
            v.push(Origen::Carpeta(dir.join("..").join("lib").join("axolot"), "bundled with Axolot"));
            v.push(Origen::Carpeta(dir.clone(), "next to the executable"));
            v.push(Origen::Carpeta(dir.join("ffmpeg").join("bin"), "portable layout"));
        }
    }
    v
}

fn load() -> Result<FfmpegLib, LoadError> {
    let mut tried: Vec<String> = Vec::new();
    for origen in origenes() {
        for abi in ABIS {
            let donde = match &origen {
                Origen::Carpeta(dir, _) => dir.display().to_string(),
                Origen::Sistema => "<system>".to_string(),
            };
            match load_abi(&origen, *abi) {
                Ok(lib) => {
                    let de = match &origen {
                        Origen::Carpeta(dir, que) => format!("{} ({que})", dir.display()),
                        Origen::Sistema => "the system libraries".to_string(),
                    };
                    tracing::info!(
                        "FFmpeg {} loaded from {de}: libavcodec {}, libavutil {}, libswscale {}",
                        abi.ffmpeg,
                        lib.version_avcodec(),
                        abi.avutil,
                        abi.swscale
                    );
                    return Ok(lib);
                }
                Err(LoadError::NotFound { .. }) => {
                    tried.push(format!("{donde} (FFmpeg {})", abi.ffmpeg));
                }
                Err(e) => {
                    // Está, pero no sirve (otra versión, sin H.264 o HEVC…): se sigue buscando.
                    tracing::warn!("FFmpeg {} from {donde} is not usable: {e}", abi.ffmpeg);
                    tried.push(format!("{donde} (FFmpeg {}: {e})", abi.ffmpeg));
                }
            }
        }
    }
    let nombres: Vec<String> = ABIS.iter().map(|a| a.archivos().join("/")).collect();
    Err(LoadError::NotFound {
        dll: nombres.join(" or "),
        tried: tried.join(", "),
    })
}

/// Carga las tres bibliotecas de una versión desde un origen y comprueba que sirven.
fn load_abi(origen: &Origen, abi: Abi) -> Result<FfmpegLib, LoadError> {
    // LOAD_WITH_ALTERED_SEARCH_PATH: Dependent-DLLs (avcodec braucht avutil etc.)
    // werden relativ zum DLL-Ordner gesucht, nicht zum exe-Ordner — sonst lädt
    // avcodec-61.dll aus dem Referenz-Ordner nicht, wenn der exe-Ordner sie
    // nicht auch enthält.
    #[cfg(windows)]
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0000_0008;

    let abrir = |nombre: &str| -> Result<Library, LoadError> {
        let no_esta = |donde: String| LoadError::NotFound { dll: nombre.into(), tried: donde };
        match origen {
            Origen::Carpeta(dir, _) => {
                // SAFETY: Handle bleibt für die Prozess-Laufzeit offen (kein unload —
                // FFmpeg hält globale Zustände wie den Log-Callback).
                #[cfg(windows)]
                let lib = unsafe {
                    libloading::os::windows::Library::load_with_flags(
                        dir.join(nombre),
                        LOAD_WITH_ALTERED_SEARCH_PATH,
                    )
                    .map(libloading::Library::from)
                };
                // Linux: avutil (ya cargada) resuelve la dependencia de avcodec por su soname.
                #[cfg(not(windows))]
                let lib = unsafe { Library::new(dir.join(nombre)) };
                lib.map_err(|_| no_esta(dir.display().to_string()))
            }
            // SAFETY: igual que arriba; el nombre sin ruta usa la búsqueda del sistema.
            Origen::Sistema => unsafe { Library::new(nombre) }.map_err(|_| no_esta("<system>".into())),
        }
    };

    let [n_avutil, n_avcodec, n_swscale] = abi.archivos();
    // Reihenfolge beachten: avutil zuerst (avcodec hängt davon ab).
    let avutil = abrir(&n_avutil)?;
    let avcodec = abrir(&n_avcodec)?;
    let swscale = abrir(&n_swscale)?;
    let api = resolve(&avutil, &avcodec, &swscale)?;
    check_versions(&api, abi)?;
    let frame = sys::AVFrameOffsets::para_avutil(abi.avutil).ok_or(LoadError::Version {
        dll: n_avutil,
        found: abi.avutil,
        expected: ABI_7_1.avutil,
    })?;
    // El FFmpeg de algunas distros viene sin los decodificadores del stream (por patentes).
    for (nombre, hevc) in [("h264", false), ("hevc", true)] {
        if decodificador(&api, hevc).is_null() {
            return Err(LoadError::SinDecodificador(nombre));
        }
    }
    Ok(FfmpegLib {
        _avutil: avutil,
        _avcodec: avcodec,
        _swscale: swscale,
        api,
        abi,
        frame,
    })
}

macro_rules! sym {
    ($lib:expr, $name:literal as $ty:ty) => {
        *$lib
            .get::<$ty>(concat!($name, "\0").as_bytes())
            .map_err(|e| LoadError::Symbol($name.to_string(), e))?
    };
}

fn resolve(avutil: &Library, avcodec: &Library, swscale: &Library) -> Result<Api, LoadError> {
    unsafe {
        Ok(Api {
            // avcodec — inkl. Packet-API (seit FFmpeg 5.0 wieder in libavcodec!)
            avcodec_version: sym!(avcodec, "avcodec_version" as sys::FnAvcodecVersion),
            avcodec_find_decoder: sym!(
                avcodec,
                "avcodec_find_decoder" as sys::FnAvcodecFindDecoder
            ),
            avcodec_find_decoder_by_name: sym!(
                avcodec,
                "avcodec_find_decoder_by_name" as sys::FnAvcodecFindDecoderByName
            ),
            avcodec_alloc_context3: sym!(
                avcodec,
                "avcodec_alloc_context3" as sys::FnAvcodecAllocContext3
            ),
            avcodec_free_context: sym!(
                avcodec,
                "avcodec_free_context" as sys::FnAvcodecFreeContext
            ),
            avcodec_open2: sym!(avcodec, "avcodec_open2" as sys::FnAvcodecOpen2),
            avcodec_send_packet: sym!(avcodec, "avcodec_send_packet" as sys::FnAvcodecSendPacket),
            avcodec_receive_frame: sym!(
                avcodec,
                "avcodec_receive_frame" as sys::FnAvcodecReceiveFrame
            ),
            avcodec_get_hw_config: sym!(
                avcodec,
                "avcodec_get_hw_config" as sys::FnAvcodecGetHwConfig
            ),
            av_packet_alloc: sym!(avcodec, "av_packet_alloc" as sys::FnAvPacketAlloc),
            av_packet_free: sym!(avcodec, "av_packet_free" as sys::FnAvPacketFree),
            // avutil
            avutil_version: sym!(avutil, "avutil_version" as sys::FnAvutilVersion),
            av_log_set_callback: sym!(avutil, "av_log_set_callback" as sys::FnAvLogSetCallback),
            av_log_set_level: sym!(avutil, "av_log_set_level" as sys::FnAvLogSetLevel),
            av_log_format_line: sym!(avutil, "av_log_format_line" as sys::FnAvLogFormatLine),
            av_hwdevice_find_type_by_name: sym!(
                avutil,
                "av_hwdevice_find_type_by_name" as sys::FnAvHwdeviceFindTypeByName
            ),
            av_hwdevice_ctx_create: sym!(
                avutil,
                "av_hwdevice_ctx_create" as sys::FnAvHwdeviceCtxCreate
            ),
            av_hwdevice_ctx_alloc: sym!(
                avutil,
                "av_hwdevice_ctx_alloc" as sys::FnAvHwdeviceCtxAlloc
            ),
            av_hwdevice_ctx_init: sym!(
                avutil,
                "av_hwdevice_ctx_init" as sys::FnAvHwdeviceCtxInit
            ),
            av_get_pix_fmt: sym!(avutil, "av_get_pix_fmt" as sys::FnAvGetPixFmt),
            av_buffer_ref: sym!(avutil, "av_buffer_ref" as sys::FnAvBufferRefFn),
            av_buffer_unref: sym!(avutil, "av_buffer_unref" as sys::FnAvBufferUnref),
            av_buffer_create: sym!(avutil, "av_buffer_create" as sys::FnAvBufferCreate),
            av_malloc: sym!(avutil, "av_malloc" as sys::FnAvMalloc),
            av_free: sym!(avutil, "av_free" as sys::FnAvFree),
            av_frame_alloc: sym!(avutil, "av_frame_alloc" as sys::FnAvFrameAlloc),
            av_frame_free: sym!(avutil, "av_frame_free" as sys::FnAvFrameFree),
            av_frame_unref: sym!(avutil, "av_frame_unref" as sys::FnAvFrameUnref),
            av_frame_get_buffer: sym!(avutil, "av_frame_get_buffer" as sys::FnAvFrameGetBuffer),
            av_frame_copy_props: sym!(avutil, "av_frame_copy_props" as sys::FnAvFrameCopyProps),
            av_hwframe_transfer_data: sym!(
                avutil,
                "av_hwframe_transfer_data" as sys::FnAvHwframeTransferData
            ),
            av_get_pix_fmt_name: sym!(avutil, "av_get_pix_fmt_name" as sys::FnAvGetPixFmtName),
            av_strerror: sym!(avutil, "av_strerror" as sys::FnAvStrerror),
            // swscale
            swscale_version: sym!(swscale, "swscale_version" as sys::FnSwsVersion),
            sws_get_context: sym!(swscale, "sws_getContext" as sys::FnSwsGetContext),
            sws_scale: sym!(swscale, "sws_scale" as sys::FnSwsScale),
            sws_free_context: sym!(swscale, "sws_freeContext" as sys::FnSwsFreeContext),
        })
    }
}

/// El decodificador de H.264 o de HEVC, buscado por nombre: los números de `AVCodecID` cambian
/// entre versiones mayores de FFmpeg (en la 9, el 173 dejó de ser HEVC).
pub(crate) fn decodificador(api: &Api, hevc: bool) -> *const sys::AVCodec {
    let nombre: &CStr = if hevc { c"hevc" } else { c"h264" };
    // SAFETY: cadena terminada en 0 y símbolo ya resuelto; solo consulta.
    unsafe { (api.avcodec_find_decoder_by_name)(nombre.as_ptr()) }
}

fn check_versions(api: &Api, abi: Abi) -> Result<(), LoadError> {
    let major = |v: u32| v >> 16;
    let [n_avutil, n_avcodec, n_swscale] = abi.archivos();
    // SAFETY: consultas sin efectos sobre símbolos ya resueltos.
    let (avutil, avcodec, swscale) = unsafe {
        (
            major((api.avutil_version)()),
            major((api.avcodec_version)()),
            major((api.swscale_version)()),
        )
    };
    for (dll, found, expected) in [
        (n_avutil, avutil, abi.avutil),
        (n_avcodec, avcodec, abi.avcodec),
        (n_swscale, swscale, abi.swscale),
    ] {
        if found != expected {
            return Err(LoadError::Version { dll, found, expected });
        }
    }
    Ok(())
}

/// av_strerror auf der C-Seite rufen (Meldungstexte wie im C-Client).
pub(crate) fn err_str(api: &Api, code: c_int) -> String {
    let mut buf = [0u8; 128];
    unsafe {
        // SAFETY: buf lebt über den Aufruf, Größe wird mitgegeben.
        (api.av_strerror)(code, buf.as_mut_ptr() as *mut c_char, buf.len());
        CStr::from_ptr(buf.as_ptr() as *const c_char)
            .to_string_lossy()
            .into_owned()
    }
}

pub(crate) fn pix_fmt_name(api: &Api, pix_fmt: c_int) -> String {
    unsafe {
        let p = (api.av_get_pix_fmt_name)(pix_fmt);
        if p.is_null() {
            format!("<unknown pix_fmt {pix_fmt}>")
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

/// av_log → tracing. Einmal pro Prozess installiert, danach für die Laufzeit aktiv.
///
/// Die Varargs werden NICHT in Rust formatiert (geht nicht portabel), sondern auf
/// der C-Seite per `av_log_format_line` in einen Puffer gerendert — exakt der
/// Zweck dieser Funktion.
unsafe extern "system" fn av_log_bridge(
    avcl: *mut c_void,
    level: c_int,
    fmt: *const c_char,
    vl: sys::VaList,
) {
    let Some(lib) = FFMPEG.get() else { return };
    let mut line = [0u8; 1024];
    let mut print_prefix: c_int = 1;
    // SAFETY: line lebt über den Aufruf; vl stammt unverändert aus dem Callback.
    (lib.api().av_log_format_line)(
        avcl,
        level,
        fmt,
        vl,
        line.as_mut_ptr() as *mut c_char,
        line.len() as c_int,
        &mut print_prefix,
    );
    let msg = CStr::from_ptr(line.as_ptr() as *const c_char).to_string_lossy();
    let msg = msg.trim_end_matches(['\n', '\r']);
    // Mapping gemäß CONVENTIONS (ChiakiLog): ERROR→error, WARN→warn, INFO→info,
    // DEBUG→debug, VERBOSE→trace. FFmpeg PANIC/FATAL werden wie ERROR behandelt.
    match level {
        sys::AV_LOG_QUIET => {}
        l if l <= sys::AV_LOG_ERROR => tracing::error!("[ffmpeg] {msg}"),
        l if l <= sys::AV_LOG_WARNING => tracing::warn!("[ffmpeg] {msg}"),
        l if l <= sys::AV_LOG_INFO => tracing::info!("[ffmpeg] {msg}"),
        l if l <= sys::AV_LOG_VERBOSE => tracing::trace!("[ffmpeg] {msg}"),
        _ => tracing::debug!("[ffmpeg] {msg}"),
    }
}

fn install_log_bridge() {
    if LOG_BRIDGE_INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(lib) = FFMPEG.get() {
        unsafe {
            // SAFETY: Callback ist 'static (bare fn) und wird nie wieder abgemeldet.
            (lib.api().av_log_set_callback)(Some(av_log_bridge));
            // Alles an tracing durchlassen — Filtern übernimmt das tracing-Subsystem.
            (lib.api().av_log_set_level)(sys::AV_LOG_TRACE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() {
        crate::test_setup::reference_dlls();
    }

    #[test]
    fn loads_reference_dlls_and_versions_match() {
        setup();
        let lib = init().expect("FFmpeg DLLs müssen ladbar sein (Referenz-Binaries)");
        let api = lib.api();
        // La versión cargada es una de las que el cargador conoce, y las tres bibliotecas
        // son del mismo FFmpeg.
        let abi = lib.abi();
        assert!(ABIS.contains(&abi), "{abi:?}");
        let avcodec = unsafe { (api.avcodec_version)() };
        assert_eq!(avcodec >> 16, abi.avcodec);
        let avutil = unsafe { (api.avutil_version)() };
        assert_eq!(avutil >> 16, abi.avutil);
        let swscale = unsafe { (api.swscale_version)() };
        assert_eq!(swscale >> 16, abi.swscale);
        assert_eq!(sys::AVFrameOffsets::para_avutil(abi.avutil).as_ref(), Some(lib.frame()));
    }

    #[test]
    fn finds_h264_and_hevc_decoders() {
        setup();
        let lib = init().expect("FFmpeg init");
        let api = lib.api();
        unsafe {
            // SAFETY: reine Abfragen auf geladenen Symbolen.
            assert!(
                !decodificador(api, false).is_null(),
                "H264 decoder must be available"
            );
            assert!(
                !decodificador(api, true).is_null(),
                "HEVC decoder must be available"
            );
            assert!(
                (api.avcodec_find_decoder)(-9999).is_null(),
                "unknown codec id must yield NULL"
            );
        }
    }

    #[test]
    fn hw_configs_are_enumerable() {
        setup();
        let lib = init().expect("FFmpeg init");
        let api = lib.api();
        unsafe {
            let h264 = decodificador(api, false);
            assert!(!h264.is_null());
            // Mindestens ein HW-Config-Eintrag mit HW_DEVICE_CTX-Methode muss
            // existieren (die gpl-shared-Builds haben cuda/d3d11va/vulkan).
            let mut any_hw = false;
            let mut i = 0;
            loop {
                let cfg = (api.avcodec_get_hw_config)(h264, i);
                if cfg.is_null() {
                    break;
                }
                if (*cfg).methods & sys::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX != 0 {
                    any_hw = true;
                }
                i += 1;
                assert!(i < 100, "hw config list must terminate");
            }
            assert!(any_hw, "H264 must expose at least one hw device config");
        }
    }
}
