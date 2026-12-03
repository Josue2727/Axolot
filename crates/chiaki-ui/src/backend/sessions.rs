//! SessionManager: Start/Stop einer Stream-Session (chiaki_core::session) mit
//! der **kompletten Media-Pipeline** (StreamView-Agent) und dem
//! Registrierungs-Flow des Wizards.
//!
//! Auflösung der Verbindungsparameter aus den Settings (je ps4/ps5 ×
//! local/remote: `video_profile_local_ps4()` etc.), Keyboard-Mapping aus
//! `keymap/*` (chiaki_input::KeyboardMapper), Session-Events → UiEvents.
//!
//! ## Video-Pfad (implementiert)
//! **CPU-Pfad (Fallback):** `SessionCallbacks::video_frame` (rohe H264/H265-
//! Annexb-Samples, 1-Slot-Queue: immer nur der letzte Frame) → Media-Thread:
//! chiaki_media::Decoder (NVDEC/FFmpeg) → NV12 → optional
//! `chiaki_media::VsrUpscaler` (settings/nv_vsr, erzwingt CUDA-Decoder) →
//! NV12Frame → `chiaki_render::presenter::VideoPresenter::set_frame` →
//! StreamView nimmt `take_image()` + `VideoFrameElement`.
//!
//! **GPU-Pfad (settings/video_output = auto|gpu, Spike-Variante b):** der
//! Media-Thread lässt die Frames auf der GPU und füttert das D3D11-Video-Sink-
//! Fenster (`chiaki_render::gpu_sink::GpuSink`, eigenes Top-Level-Fenster
//! unter dem transparenten GPUI-Overlay):
//! * `D3d11Copy` — D3D11VA-Dekode auf DEMSELBEN Device (externe Device-
//!   Übergabe, raw HW-Output) → `submit_d3d11` → GPU-GPU-CopySubresourceRegion.
//! * `CudaVsrInterop` — CUDA-Raw-Dekode → `VsrUpscaler::process_frame_gpu`
//!   → `cuda_d3d11::CudaD3d11Interop::write_from` (SDK-Interop in die RGBA-
//!   Textur) → `submit_rgba_ready`.
//! * CPU-Frames (Software-Fallback) laufen über `submit_cpu` (UpdateSubresource)
//!   — sinkt der Sink weg (Device-Lost), fällt der Pfad auf den Presenter
//!   zurück.
//!
//! ## Audio-Pfad (implementiert)
//! `audio_pcm` liefert — wie der C-`ChiakiAudioSink.frame_cb` — **rohe
//! Opus-Frames** (leerer Slice = Concealment); der Header kommt als
//! `SessionEvent::AudioStreamInfo`. Dekodierung über
//! `chiaki_media::opus::OpusAudioDecoder`, Ausgabe über
//! `chiaki_media::AudioOutput` (Volume/Buffer/Device aus den Settings).
//!
//! ## Thread-Architektur (der kritische Teil)
//! chiaki-core feuert die Callbacks auf **drei** Thread-Gruppen (session.rs):
//! * `video_sample`/`audio frame_cb`/`haptics frame_cb` — **Takion-Recv-
//!   Thread** ("Chiaki Takion", plus dessen Entschlüsselungs-Threads),
//! * `event_cb` — **session_thread** ("Chiaki Session") und **Ctrl-Thread**
//!   ("Chiaki Ctrl").
//!
//! `chiaki_media::Decoder` ist `Send`, aber nicht `Sync`; `AudioOutput`/
//! `AudioInput` (cpal) sind nicht einmal `Send` (Erzeugen UND Droppen auf
//! demselben Thread); `VsrUpscaler` ist pro Effekt nicht threadsicher. Die
//! Callbacks dürfen deshalb nichts dekodieren — sie kopieren die Daten nur in
//! Channels (Video: 1-Slot-Queue mit Drop-Oldest) und feuern UiEvents. Ein
//! dedizierter **Media-Thread** ("chiaki-ui-media-N") besitzt Decoder, VSR,
//! AudioOutput, HapticsPlayer und AudioInput exklusiv und räumt sie beim
//! Kanal-Ende (Session-Stop) auf demselben Thread wieder ab.
//!
//! Haptics: `haptics`-Frames → `chiaki_input::HapticsPlayer`
//! (DualSense-Audiodevice, Amplituden via settings/haptic_override skaliert)
//! oder — wenn kein Haptics-Device — Rumble-Fallback gemäß
//! settings/rumble_haptics_intensity (1:1-Port des C++-Zweigs in
//! `PushHapticsFrame`). Rumble/Trigger-Effekte aus Session-Events gehen an
//! den [`SessionManager::set_feedback_sink`].
//!
//! ## Wake vor Session-Start (implementiert)
//! Meldet Discovery den Zielhost im Standby, sendet [`SessionManager::
//! wake_before_session`] vor dem eigentlichen `Session::new` ein Discovery-
//! Wakeup und wartet bis zu 25 s (C++ `WAKEUP_WAIT_SECONDS`) auf Ready —
//! Port des `connectToHost`-Standby-Zweigs + `wakeup_start_timer`
//! (qmlbackend.cpp). Ohne Discovery-Daten wird (wie im C++) direkt gestartet.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::collections::VecDeque;

use chiaki_core::audio::AudioHeader;
use chiaki_core::controller::ControllerState;
use chiaki_core::discovery::{DiscoveryHost, DiscoveryHostState};
use chiaki_core::error::ChiakiResult;
use chiaki_core::regist::{Regist, RegistEvent, RegistInfo};
use chiaki_core::session::{ConnectInfo, Session, SessionCallbacks, SessionEvent, VideoFrame};
use chiaki_core::takion::DisableAudioVideo as CoreDisableAudioVideo;
use chiaki_input::KeyboardMapper;
use chiaki_media::decoder::HwBackend;
#[cfg_attr(not(windows), allow(unused_imports))]
use chiaki_media::cuda_d3d11::CudaD3d11Interop;
use chiaki_render::gpu_sink::GpuSinkHandle;
use chiaki_render::presenter::VideoPresenter;
use chiaki_settings::hosts::{self, HostMac, ManualHost, RegisteredHost};
use chiaki_settings::settings::{RumbleHapticsIntensity, Settings};
use chiaki_virtualcam::{CamFeed, CamFeedConfig, CamResolution};

use super::DiscoveryHandle;
use super::events::{HostId, RegistUiEvent, UiEvent, UiEventSender};

use crate::components::{ToastData, ToastKind};

/// Mutex-Lock mit Poison-Recovery (Library-Pfad ohne Panic).
fn lock<'a, T>(
    guard: Result<MutexGuard<'a, T>, PoisonError<MutexGuard<'a, T>>>,
) -> MutexGuard<'a, T> {
    guard.unwrap_or_else(PoisonError::into_inner)
}

// ---------------------------------------------------------------------------
// Feedback-Sink (Rumble/Trigger-Effekte/LED → Controller-Manager)
// ---------------------------------------------------------------------------

/// Controller-Feedback, das aus Session-Events abgeleitet wird
/// (Port der CHIAKI_EVENT_RUMBLE/TRIGGER_EFFECTS/LED_COLOR/PLAYER_INDEX-
/// Handler aus streamsession.cpp — dort: controller->SetRumble(...) etc.).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FeedbackCmd {
    Rumble { left: u8, right: u8 },
    TriggerEffects { type_left: u8, data_left: [u8; 10], type_right: u8, data_right: [u8; 10] },
    HapticIntensity(u8),
    LedColor([u8; 3]),
    PlayerIndex(i32),
}

/// Senke für [`FeedbackCmd`]s (thread-safe — läuft in den Session-Callbacks).
pub type FeedbackSink = Arc<dyn Fn(FeedbackCmd) + Send + Sync>;

// ---------------------------------------------------------------------------
// Telemetrie (HUD-Quellen, Arc-geteilt zwischen Media-Thread und StreamView)
// ---------------------------------------------------------------------------

/// Zähler/Werte für das Stats-HUD. Felder sind Atomics/Mutexe — aus dem
/// UI-Thread lock-frei (bzw. mit kurzem Mutex für Strings) lesbar.
#[derive(Default)]
pub struct StreamTelemetry {
    /// Annexb-Bytes, die die Session geliefert hat (gemessene Bitrate).
    pub video_bytes: AtomicU64,
    /// Gelieferte Video-Frames (Access Units).
    pub video_frames: AtomicU64,
    /// Kumulierte `frames_lost` aus den Video-Samples (Packet-Loss).
    pub video_frames_lost: AtomicU64,
    /// VSR aktiv (nach erfolgreichem `VsrUpscaler::init`).
    pub vsr_active: AtomicBool,
    /// VSR-Skalierung in Prozent (200 = 2x).
    pub vsr_scale: AtomicU32,
    /// Letzter VSR-Fehler (Badge/Log).
    pub vsr_error: Mutex<Option<String>>,
    /// Tatsächlich genutzter Decoder-Backend-Name ("Cuda", "Software", …).
    pub decoder_backend: Mutex<Option<String>>,
    /// AudioOutput-Ring-Füllstand ×10 (ms) — Media-Thread schreibt.
    pub audio_fill_ms_x10: AtomicU32,
    /// Audio-Underflows (Stille wegen leerem Ring).
    pub audio_underflows: AtomicU64,
    /// Ring-Zähler des AudioOutput (Audio-Thread schreibt, Media-Log liest):
    /// gepushte/gezogene Samples, Latenz-Guard-Clears, verworfene Samples.
    pub audio_pushed: AtomicU64,
    pub audio_pulled: AtomicU64,
    pub audio_clears: AtomicU64,
    pub audio_dropped: AtomicU64,
    /// RTT in ms ×10 — Quelle: FAKE-Telemetrie (fake.rs); der echte Wert
    /// kommt als direkter Poll aus `Session::rtt_us()` (Senkusha-RTT,
    /// StreamUiState::update_stats) und umgeht dieses Feld.
    pub rtt_ms_x10: AtomicU32,
    /// Haptics-Modus ("DualSense haptics" | "Rumble fallback" | "off") —
    /// Werte sind UI-sichtbar (HUD-Badge), daher Englisch.
    pub haptics_mode: Mutex<String>,
    /// Media-Thread: EMA der Wall-Clock-Zeit je ANGEZEIGTEM Frame (decode
    /// aller queued Samples + VSR + Interop/Copy/Upload, µs) — Quelle der
    /// FRAME-TIME-Badge im GPU-Pfad (dort bleibt der Presenter ungenutzt).
    /// 0 = noch keine Messung.
    pub media_frame_us: AtomicU32,
    /// Virtual-Cam-Feed: in die virtuelle Kamera gesendete Frames
    /// (Media-Thread; HANDOFF §8). 0 = Feed aus oder noch kein Frame.
    pub cam_frames: AtomicU64,
    /// Virtual-Cam-Feed: verworfene Frames (Kamera-Send/Pack-Fehler).
    pub cam_errors: AtomicU64,
}

impl StreamTelemetry {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn decoder_backend_name(&self) -> String {
        self.decoder_backend
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| "—".into())
    }

    pub fn haptics_mode_name(&self) -> String {
        self.haptics_mode.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

// ---------------------------------------------------------------------------
// Media-Pipeline (intern)
// ---------------------------------------------------------------------------

/// Befehle an den Media-Thread (von den Session-Callbacks geschrieben).
pub(crate) enum MediaCmd {
    /// Rohes Haptics-Frame (10 ms @ 3 kHz Stereo S16).
    Haptics(Vec<u8>),
    /// `SessionEvent::Connected` — Haptics/Mic-Start.
    Connected,
    /// Mic-Mute-Umschaltung (Einblend-Panel).
    MicUnmuted(bool),
    /// Wake-only: Ein Video-Frame landete im VideoSlot. Ohne dieses Signal
    /// läuft der Media-Loop bis zum nächsten Audio-Paket/recv-Timeout,
    /// bevor der Frame dekodiert wird — das überlagert der Anzeige Eigen-
    /// Jitter, der nicht vom Netzwerk stammt.
    Video,
}

/// Befehle für den dedizierten Audio-Thread (C++-Vorbild: Audio läuft
/// unabhängig vom Video-Thread — Dekodieren+Pushen darf durch Kamera-/
/// VSR-Last nicht zu Bündeln gestaucht werden, sonst zündet der 3×-Latenz-
/// Guard des Rings und der Ton hackt; Regression 12.09.: ~55 Guard-Schnitte
/// pro Minute mit aktiver 4K-Kamera statt 1–9/min).
pub(crate) enum AudioStreamCmd {
    /// `SessionEvent::AudioStreamInfo` — OpusDecoder + AudioOutput aufbauen.
    Header(AudioHeader),
    /// Rohes Opus-Audioframe (leer = Concealment).
    Packet(Vec<u8>),
}

/// Bounded FIFO für empfangene (kodierte) Frames. H.265/H.264 referenziert
/// zeitlich voraus — jeder Frame MUSS dekodiert werden, sonst reißt das Bild
/// (P-Frames ohne Referenz). Der C++-Client dekodiert in `video_sample_cb`
/// ebenfalls jeden Frame; nur die ANZEIGE behält den neuesten.
/// Kapazität 16 ≈ 266 ms @60fps — der Media-Thread (NVDEC ~2 ms/Frame)
/// dräniert schneller als gefüllt wird.
pub(crate) struct VideoSlot {
    queue: Mutex<VecDeque<VideoSample>>,
    dropped: AtomicU64,
}

const VIDEO_SLOT_CAP: usize = 16;

struct VideoSample {
    data: Vec<u8>,
    frames_lost: i32,
    frame_recovered: bool,
}

impl VideoSlot {
    fn new() -> Self {
        Self {
            queue: Mutex::new(VecDeque::with_capacity(VIDEO_SLOT_CAP + 1)),
            dropped: AtomicU64::new(0),
        }
    }

    /// Push (Takion-Thread): bei Überlauf ältesten Frame verwerfen (zählt).
    fn push(&self, sample: VideoSample) -> bool {
        let mut queue = lock(self.queue.lock());
        let mut replaced = true;
        while queue.len() >= VIDEO_SLOT_CAP {
            queue.pop_front();
            self.dropped.fetch_add(1, Ordering::Relaxed);
            replaced = false;
        }
        queue.push_back(sample);
        replaced
    }

    /// Pop in FIFO-Reihenfolge (Media-Thread) — dekodiert ALLE Frames.
    fn pop(&self) -> Option<VideoSample> {
        lock(self.queue.lock()).pop_front()
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

/// Exakter Titel des gpui-Hauptfensters — der GPU-Sink folgt dessen Client-
/// Bereich (Position/Größe/Z-Ordnung) und liegt unmittelbar darunter.
pub(crate) const GPUI_WINDOW_TITLE: &str = "Axolot";

/// Snapshot der Settings für den Media-Thread (beim Session-Start eingefroren).
pub(crate) struct MediaSettings {
    pub codec: chiaki_core::Codec,
    pub max_fps: u32,
    pub hw_backend: HwBackend,
    pub nv_vsr: bool,
    /// Extra: `settings/amd_vsr` — superresolución AMD en el sink de GPU (solo Radeon).
    pub amd_vsr: bool,
    /// Extra: `settings/amd_frc` — fluidez AMD en el sink de GPU (solo Radeon).
    pub amd_frc: bool,
    /// Extra: `settings/nv_rtx_vsr` / `settings/nv_rtx_hdr` — RTX Video del driver NVIDIA en el
    /// sink de GPU, ya cruzado con lo que tiene esta PC (sin NVIDIA quedan en `false`). Con una
    /// Intel, `rtx_vsr` es `settings/intel_vsr` (la superresolución de Intel, mismo camino).
    pub rtx_vsr: bool,
    pub rtx_hdr: bool,
    pub nv_vsr_scale: u32,
    /// `settings/nv_vsr_quality` — `None` = Auto (C++: Qualität aus dem
    /// Scale-Faktor ableiten), `Some(1..=3)` = fixes SDK-QualityLevel.
    pub nv_vsr_quality: Option<u32>,
    pub nv_vsr_sdk_path: Option<PathBuf>,
    pub audio_out_device: Option<String>,
    /// `settings/audio_volume` 0..=128 (SDL-Skala).
    pub audio_volume: u32,
    /// `settings/audio_buffer_size` (Bytes S16-PCM; 0 = Default).
    pub audio_buffer_size: u32,
    pub audio_in_device: Option<String>,
    pub start_mic_unmuted: bool,
    pub rumble_haptics_intensity: RumbleHapticsIntensity,
    pub haptic_override: f32,
    /// settings/vsync — GPU-Sink presentet mit SyncInterval 1 (Display-Takt)
    /// statt 0. Wirksam beim Session-Start (Sink-Erzeugung).
    pub vsync: bool,
    /// settings/frame_pacing — Sink präsentiert am 1/FPS-Takt statt bei
    /// Frame-Ankunft (Burst-Paare werden verteilt; +bis 1 Periode Latenz).
    pub frame_pacing: bool,
    /// GPU-Pfad (settings/video_output) — `None` = klassischer Presenter-Pfad.
    pub gpu: Option<GpuPath>,
    /// Virtuelle Kamera (settings/virtualcam_enabled) — im `connect` geöffnet
    /// und vom Media-Thread besessen (HANDOFF §8); `Drop` im Media-Thread
    /// schließt die Kamera (Queue-STOPPING + Mapping frei).
    pub virtualcam: Option<CamFeed>,
}

/// Art des GPU-Pfads (Spike-Variante b).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GpuPathKind {
    /// D3D11VA-Raw-Dekode auf dem Sink-Device → GPU-GPU-CopySubresourceRegion.
    D3d11Copy,
    /// CUDA-Raw-Dekode → VSR auf der GPU → SDK-Interop in die RGBA-Textur.
    CudaVsrInterop,
}

/// Sink-Handle + Art des GPU-Pfads (Owner-Sink lebt im Session-Stop-Thread).
#[derive(Clone)]
pub(crate) struct GpuPath {
    pub sink: GpuSinkHandle,
    pub kind: GpuPathKind,
}

impl MediaSettings {
    fn from_settings(req: &ConnectRequest, settings: &Settings) -> Self {
        let profile = video_profile_for(req, settings);
        let codec = match profile.codec {
            chiaki_settings::Codec::H264 => chiaki_core::Codec::H264,
            chiaki_settings::Codec::H265 => chiaki_core::Codec::H265,
            chiaki_settings::Codec::H265Hdr => chiaki_core::Codec::H265Hdr,
        };
        // C++ (streamsession/vsrupscaler): "If VSR is active, the client
        // forces the CUDA decoder" — sonst die hw_decoder-Settings-Auswahl.
        // Extra: RTX Video (driver NVIDIA) antes que Maxine: no necesita el SDK ni el
        // decodificador CUDA (el video sigue por D3D11VA). Maxine queda de respaldo para cuando
        // RTX Video no está o está apagado.
        let (rtx_hay_vsr, rtx_hay_hdr) = if settings.nv_rtx_vsr_enabled() || settings.nv_rtx_hdr_enabled() {
            chiaki_render::gpu_sink::rtx::disponible()
        } else {
            (false, false)
        };
        let rtx_vsr = settings.nv_rtx_vsr_enabled() && rtx_hay_vsr;
        // Extra: la de Intel va por el mismo camino del sink (con una Intel no hay RTX Video).
        let intel_vsr =
            settings.intel_vsr_enabled() && chiaki_render::gpu_sink::rtx::intel_disponible();
        // Extra: Maxine es solo SDR (8 bits): con el HDR de la consola, RTX Video o nada.
        let nv_vsr = settings.nv_vsr_enabled() && !rtx_vsr && !codec.is_hdr();
        // Con Maxine la imagen llega en RGBA por CUDA: RTX Video HDR no tiene qué convertir.
        let rtx_hdr = settings.nv_rtx_hdr_enabled() && rtx_hay_hdr && !nv_vsr;
        let hw = if nv_vsr {
            HwBackend::Cuda
        } else {
            hw_backend_from_setting(&settings.hw_decoder())
        };
        // Scale-Validation wie VsrUpscaler::init (100..=400): außerhalb →
        // Default 200, statt VSR still zu deaktivieren.
        let scale_raw = settings.nv_vsr_scale().clamp(0, i64::from(u32::MAX)) as u32;
        let nv_vsr_scale = if (100..=400).contains(&scale_raw) { scale_raw } else { 200 };
        // QualityLevel (0 = Auto → wie im C++ aus dem Scale abgeleitet).
        let nv_vsr_quality = match settings.nv_vsr_quality() {
            1..=3 => Some(settings.nv_vsr_quality() as u32),
            _ => None,
        };
        let out_dev = settings.audio_out_device();
        let in_dev = settings.audio_in_device();
        MediaSettings {
            codec,
            max_fps: profile.max_fps,
            hw_backend: hw,
            nv_vsr,
            amd_vsr: settings.amd_vsr_enabled(),
            amd_frc: settings.amd_frc_enabled(), // Extra
            rtx_vsr: rtx_vsr || intel_vsr, // Extra: RTX Video o la de Intel
            rtx_hdr, // Extra
            nv_vsr_scale,
            nv_vsr_quality,
            nv_vsr_sdk_path: {
                let p = settings.nv_vsr_sdk_path();
                if p.trim().is_empty() { None } else { Some(PathBuf::from(p)) }
            },
            audio_out_device: if out_dev.trim().is_empty() { None } else { Some(out_dev) },
            audio_volume: settings.audio_volume().clamp(0, 128) as u32,
            audio_buffer_size: settings.audio_buffer_size().min(u32::MAX as u64) as u32,
            audio_in_device: if in_dev.trim().is_empty() { None } else { Some(in_dev) },
            start_mic_unmuted: settings.start_mic_unmuted(),
            rumble_haptics_intensity: settings.rumble_haptics_intensity(),
            haptic_override: settings.haptic_override() as f32,
            vsync: settings.vsync_enabled(),
            frame_pacing: settings.frame_pacing(),
            gpu: None, // wird in connect() entschieden (needs Profil-Auflösung)
            virtualcam: None, // wird in connect() geöffnet (Settings + Profil)
        }
    }
}

/// Extra (Linux): ¿el video se dibuja en la GPU? Sí, salvo `settings/video_output = cpu` o la
/// variable `AXOLOT_VIDEO=cpu`. Fuera de Linux siempre `false` (allí decide el sink de D3D11).
pub fn video_por_gpu(video_output: &str) -> bool {
    cfg!(target_os = "linux")
        && !video_output.trim().eq_ignore_ascii_case("cpu")
        && !std::env::var("AXOLOT_VIDEO").is_ok_and(|v| v.eq_ignore_ascii_case("cpu"))
}

/// `settings/hw_decoder`-String → [`HwBackend`] (Werte wie der C-Client:
/// "auto"|"none"|"cuda"|"d3d11va"|"vulkan"; alles andere → Auto).
pub fn hw_backend_from_setting(value: &str) -> HwBackend {
    HwBackend::from_setting(value)
}

// ---------------------------------------------------------------------------
// ConnectRequest / Profil-Auflösung
// ---------------------------------------------------------------------------

/// Verbindungsqualität — wählt die local/remote-Settings-Gruppe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkQuality {
    /// Konsole im lokalen Netz (Discovery-Host).
    Local,
    /// Konsole hinter Internet/Remote-Play.
    Remote,
}

/// Anfrage für `SessionManager::connect`.
#[derive(Clone)]
pub struct ConnectRequest {
    pub host_id: HostId,
    /// IP/Hostname der Konsole (PSN-Pfad: der DUID als Platzhalter).
    pub host: String,
    pub ps5: bool,
    /// `rp_regist_key` (16 Bytes, \0-gefüllt).
    pub regist_key: [u8; 16],
    /// `rp_key` (morning, 16 Bytes).
    pub morning: [u8; 16],
    pub link: LinkQuality,
    /// PSN-Account-ID (8 Bytes) — für PSN-Verbindungen; sonst 0en.
    pub psn_account_id: [u8; 8],
    /// PSN-Remote-Pfad (Holepunch) — `Some` bei PSN-Hosts (C++:
    /// `connect_info.duid` nicht leer → `InitiatePsnConnection`).
    pub psn: Option<PsnRemoteParams>,
}

/// PSN-Remote-Parameter des Verbindungsaufbaus: DUID + die bereits mit dem
/// Settings-Token initialisierte Holepunch-Session (Port von
/// `StreamSessionConnectInfo.duid` + `psn_token`).
#[derive(Clone)]
pub struct PsnRemoteParams {
    /// DUID (Hex der 32 Geräte-Bytes).
    pub duid: String,
    /// Vorbereitete Holepunch-Session (Port-Guessing-Settings sind gesetzt).
    pub holepunch: Arc<chiaki_remote::holepunch::HolepunchSession>,
}

impl std::fmt::Debug for PsnRemoteParams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PsnRemoteParams").field("duid", &self.duid).finish()
    }
}

impl std::fmt::Debug for ConnectRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectRequest")
            .field("host_id", &self.host_id)
            .field("host", &self.host)
            .field("ps5", &self.ps5)
            .field("regist_key", &"<16 bytes>")
            .field("morning", &"<16 bytes>")
            .field("link", &self.link)
            .field("psn_account_id", &self.psn_account_id)
            .field("psn", &self.psn)
            .finish()
    }
}

impl ConnectRequest {
    /// Aus einem registrierten Host + Adresse (Discovery/Manuell).
    pub fn from_registered(
        registered: &RegisteredHost,
        host: String,
        link: LinkQuality,
    ) -> Self {
        Self {
            host_id: HostId::Registered { mac: *registered.server_mac.mac() },
            host,
            ps5: registered.target.is_ps5(),
            regist_key: registered.rp_regist_key,
            morning: registered.rp_key,
            link,
            psn_account_id: [0; 8],
            psn: None,
        }
    }

    /// Aus einem manuellen Host + dem zugehörigen registrierten Host.
    pub fn from_manual(
        manual: &ManualHost,
        registered: &RegisteredHost,
        link: LinkQuality,
    ) -> Self {
        let mut req = Self::from_registered(registered, manual.host.clone(), link);
        req.host_id = HostId::Manual { id: manual.id };
        req
    }

    /// Unregistrierte Direktverbindung (Auto-Regist-Pfad, später).
    pub fn from_address(host: String, ps5: bool, link: LinkQuality) -> Self {
        Self {
            host_id: HostId::Address { host: host.clone() },
            host,
            ps5,
            regist_key: [0; 16],
            morning: [0; 16],
            link,
            psn_account_id: [0; 8],
            psn: None,
        }
    }

    /// PSN-Remote-Verbindung (C++ connectToHost mit nicht-leerem DUID:
    /// leerer Host, keine Regist-Key/Morning-Daten — die liefert das
    /// PSN-Regist im session_thread —, Remote-Profil, Account-ID aus den
    /// Settings).
    pub fn from_psn(
        duid: String,
        ps5: bool,
        psn_account_id: [u8; 8],
        holepunch: Arc<chiaki_remote::holepunch::HolepunchSession>,
    ) -> Self {
        Self {
            host_id: HostId::Psn { duid: duid.clone() },
            host: duid.clone(),
            ps5,
            regist_key: [0; 16],
            morning: [0; 16],
            link: LinkQuality::Remote,
            psn_account_id,
            psn: Some(PsnRemoteParams { duid, holepunch }),
        }
    }
}

/// Settings-DisableAudioVideo → chiaki_core-Enum.
pub fn map_disable_audio_video(
    value: chiaki_settings::settings::DisableAudioVideo,
) -> CoreDisableAudioVideo {
    match value {
        chiaki_settings::settings::DisableAudioVideo::None => CoreDisableAudioVideo::NoneDisabled,
        chiaki_settings::settings::DisableAudioVideo::Audio => CoreDisableAudioVideo::AudioDisabled,
        chiaki_settings::settings::DisableAudioVideo::Video => CoreDisableAudioVideo::VideoDisabled,
        chiaki_settings::settings::DisableAudioVideo::AudioVideo => {
            CoreDisableAudioVideo::AudioVideoDisabled
        }
    }
}

/// Video-Profil aus den Settings je ps4/ps5 × local/remote
/// (settings.video_profile_*_ps* kapseln resolution/fps/bitrate/codec).
/// Bei `settings/window_type == Custom Resolution` überschreiben
/// `custom_resolution_width/length` die Preset-Auflösung (geklemt 360p–1080p, Extra: PS5-Maximum;
/// gerade Maße — [`apply_custom_resolution`]).
pub fn video_profile_for(req: &ConnectRequest, settings: &Settings) -> chiaki_settings::settings::ConnectVideoProfile {
    let mut profile = match (req.ps5, req.link) {
        (false, LinkQuality::Local) => settings.video_profile_local_ps4(),
        (false, LinkQuality::Remote) => settings.video_profile_remote_ps4(),
        (true, LinkQuality::Local) => settings.video_profile_local_ps5(),
        (true, LinkQuality::Remote) => settings.video_profile_remote_ps5(),
    };
    apply_custom_resolution(settings, &mut profile);
    profile
}

/// `settings/window_type == Custom Resolution` → width/height aus den
/// Custom-Keys (geklemt 640×360..1920×1080 — Extra: mehr streamt die PS5 nicht —, auf gerade Maße gerundet —
/// H.264/H.265 brauchen nichts Ungewöhnliches, die Konsole gerundet ebenfalls).
/// fps/bitrate/codec bleiben aus der Preset-Gruppe (Bitrate-Override greift
/// wie bisher über die video_profile_*-Getter).
fn apply_custom_resolution(settings: &Settings, profile: &mut chiaki_settings::settings::ConnectVideoProfile) {
    if settings.window_type() != chiaki_settings::settings::WindowType::CustomResolution {
        return;
    }
    // Extra: la PS5 transmite como mucho 1920×1080 (chiaki-ng tampoco ofrece más y nada
    // documenta otra cosa). Pedir 1440p o 4K no da más imagen; en pantallas grandes el sink amplía
    // con RTX Video (NVIDIA) o VideoSR (AMD).
    let pedido = (settings.custom_resolution_width(), settings.custom_resolution_height());
    let width = pedido.0.clamp(640, 1920) as u32 & !1;
    let height = pedido.1.clamp(360, 1080) as u32 & !1;
    if pedido.0 > 1920 || pedido.1 > 1080 {
        tracing::warn!(
            "Custom resolution {}x{}: the PS5 streams at most 1920x1080, requesting {width}x{height}",
            pedido.0,
            pedido.1
        );
    }
    profile.width = width;
    profile.height = height;
}

/// Port der C++-StreamSession-Keyboard-Vorbereitung: `GetControllerMapping()`
/// (keymap/*-Overlay über den Defaults) → `KeyboardMapper`.
pub fn keyboard_mapper_from_settings(settings: &Settings) -> KeyboardMapper {
    let mut mapper = KeyboardMapper::default();
    for (button, key_name) in settings.controller_mapping() {
        // Extra: sin tecla (se borró en «Configurar controles…»): ese botón no lleva ninguna,
        // tampoco la de fábrica.
        if key_name.is_empty() {
            if let Some(target) = chiaki_input::ButtonOrAxis::from_ext(button) {
                mapper.key_map.retain(|_, t| *t != target);
            }
            continue;
        }
        let (Some(key), Some(target)) = (
            chiaki_input::Key::from_qt_name(&key_name),
            chiaki_input::ButtonOrAxis::from_ext(button),
        ) else {
            tracing::warn!("Keymap entry ignored: button={button} key='{key_name}'");
            continue;
        };
        mapper.set_mapping(key, target);
    }
    mapper
}

/// Testbarer Kern von `connect`: baut die `ConnectInfo` aus Request + Settings.
pub fn build_connect_info(req: &ConnectRequest, settings: &Settings) -> ChiakiResult<ConnectInfo> {
    let profile = video_profile_for(req, settings);
    let codec = match profile.codec {
        chiaki_settings::Codec::H264 => chiaki_core::Codec::H264,
        chiaki_settings::Codec::H265 => chiaki_core::Codec::H265,
        chiaki_settings::Codec::H265Hdr => chiaki_core::Codec::H265Hdr,
    };
    let video_profile = chiaki_core::video::ConnectVideoProfile {
        width: profile.width,
        height: profile.height,
        max_fps: profile.max_fps,
        bitrate: profile.bitrate,
        codec,
    };

    // PSN-Pfad (C++ StreamSession-Konstruktor, duid nicht leer): die
    // Holepunch-Session wird als Trait-Objekt in die ConnectInfo gehängt;
    // rudp_sock bleibt — wie im C++ — ungesetzt (session.c holt den
    // Ctrl-Sock selbst über chiaki_get_holepunch_sock(..., CTRL)).
    let (holepunch_session, rudp_sock, host) = match &req.psn {
        Some(psn) => (
            Some(
                Arc::clone(&psn.holepunch)
                    as Arc<dyn chiaki_core::session::HolepunchSession>,
            ),
            None,
            psn.duid.clone(),
        ),
        None => (None, None, req.host.clone()),
    };

    Ok(ConnectInfo {
        ps5: req.ps5,
        host,
        regist_key: req.regist_key,
        morning: req.morning,
        video_profile,
        video_profile_auto_downgrade: true,
        enable_keyboard: settings.keyboard_enabled(),
        // DualSense-Features (Trigger-Effekte/Haptics-Events) an: die Effekte
        // selbst landen im Feedback-Sink bzw. HapticsPlayer.
        enable_dualsense: true,
        audio_video_disabled: map_disable_audio_video(settings.audio_video_disabled()),
        auto_regist: false,
        holepunch_session,
        rudp_sock,
        psn_account_id: req.psn_account_id,
        packet_loss_max: settings.packet_loss_reported_max(),
        enable_idr_on_fec_failure: settings.idr_on_fec_failure_enabled(),
        av_reorder_timeout_us: (settings.reorder_timeout_ms().max(0) as u32).saturating_mul(1000),
    })
}

// ---------------------------------------------------------------------------
// Aktive Session
// ---------------------------------------------------------------------------

/// Steuerhandle der laufenden Session (von StreamView genutzt).
#[derive(Clone)]
pub struct ActiveSession {
    pub id: u64,
    /// Video-Presenter (StreamView: take_image + VideoFrameElement).
    pub presenter: VideoPresenter,
    /// HUD-Telemetrie (Media-Thread schreibt, UI liest).
    pub telemetry: Arc<StreamTelemetry>,
    /// GPU-Videopfad-Handle (`None` = CPU-Pfad; StreamView: is_lost-Polling
    /// für den transparenten Video-Bereich).
    pub gpu: Option<GpuSinkHandle>,
    shared: Arc<SessionShared>,
}

/// Extra: la sesión vista desde el hilo que manda el mando (ver [`ActiveSession::consola_mando`]).
pub struct ConsolaMando {
    shared: Arc<SessionShared>,
}

impl chiaki_input::envio::Consola for ConsolaMando {
    fn activa(&self) -> bool {
        !self.shared.stop.load(Ordering::Relaxed)
    }

    fn enviar(&self, estado: &ControllerState) {
        enviar_mando(&self.shared, estado);
    }
}

fn enviar_mando(shared: &SessionShared, state: &ControllerState) {
    let enviado = lock(shared.session.lock())
        .as_ref()
        .map(|session| session.send_controller_state(state));
    if let Some(Err(err)) = enviado {
        tracing::warn!("send_controller_state failed: {err}");
    }
    // Extra: Xbox — el hilo del stream lo manda por el canal `input`.
    if let Some(mando) = lock(shared.xbox_mando.lock()).as_ref() {
        *lock(mando.lock()) = super::xbox::mando_de(state);
    }
}

pub(crate) struct SessionShared {
    /// `Some` solange die Session läuft (gestoppt = None).
    pub session: Mutex<Option<Session>>,
    pub stop: AtomicBool,
    /// Setzt der Join/Stop-Thread NACH Session-Stop/Media-Kanal-Schluss/
    /// GPU-Sink-Drop. [`SessionManager::wait_stopped`] wartet darauf, damit
    /// der Prozess nicht mitten im D3D11/CUDA-Teardown endet (stiller
    /// Absturz beim App-Ende im Stream).
    pub stop_done: AtomicBool,
    /// 1-Slot-Queue: neuester Annexb-Frame für den Media-Thread.
    pub video_slot: VideoSlot,
    /// Media-Thread-Kommandos (Audio/Haptics/Header/Connected/Mic).
    pub media_tx: Mutex<Option<Sender<MediaCmd>>>,
    /// Keyboard-Mapping (für den Input-Bridge des StreamViews).
    pub keyboard: Mutex<KeyboardMapper>,
    /// Extra: Xbox Remote Play — corta el hilo del stream y cierra la sesión con la consola
    /// (lo llama el hilo de cierre).
    pub detener: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Extra: etapa del stream de Xbox para las estaciones de la página (0 = no es Xbox; ver
    /// `backend::xbox::etapa`).
    pub xbox_etapa: std::sync::atomic::AtomicU8,
    /// Extra: bandera del stream de Xbox para pedir un cuadro clave (ver `request_idr`).
    pub xbox_clave: Mutex<Option<Arc<std::sync::atomic::AtomicBool>>>,
    /// Extra: estado del mando que el stream de Xbox manda a la consola (ver
    /// `send_controller_state`).
    pub xbox_mando: Mutex<Option<Arc<Mutex<chiaki_xbox::Mando>>>>,
    /// Extra: «Reposo» con una Xbox — corta el stream y apaga la consola (ver `goto_bed`).
    pub xbox_reposo: Mutex<Option<Arc<super::xbox::Reposo>>>,
    /// Extra: micrófono para la Xbox — `send_mic_data` deja acá los paquetes Opus y el hilo
    /// del stream los manda por WebRTC.
    pub xbox_mic: Mutex<Option<Arc<chiaki_xbox::stream::Microfono>>>,
}

impl ActiveSession {
    fn with_session<T>(&self, f: impl FnOnce(&Session) -> T) -> Option<T> {
        let guard = lock(self.shared.session.lock());
        guard.as_ref().map(f)
    }

    /// PIN setzen (LoginPinRequest-Event).
    pub fn set_login_pin(&self, pin: &str) {
        if let Some(Some(err)) =
            self.with_session(|session| session.set_login_pin(pin.as_bytes()).err())
        {
            tracing::error!("set_login_pin failed: {err}");
        }
    }

    /// Controller-State senden (Session-Feedback-Pfad).
    pub fn send_controller_state(&self, state: &ControllerState) {
        enviar_mando(&self.shared, state);
    }

    /// Extra: la sesión para el hilo que manda el mando cada 4 ms (`chiaki_input::envio`).
    pub fn consola_mando(&self) -> ConsolaMando {
        ConsolaMando { shared: Arc::clone(&self.shared) }
    }

    /// Keyboard-Mapping der Session (aus den Settings aufgelöst).
    pub fn keyboard_mapper(&self) -> KeyboardMapper {
        self.shared.keyboard.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// C: `chiaki_session_goto_bed()` (Ruhemodus).
    pub fn goto_bed(&self) {
        if let Some(Some(err)) = self.with_session(|session| session.goto_bed().err()) {
            tracing::warn!("goto_bed failed: {err}");
        }
        // Extra: Xbox — el hilo del stream la apaga por internet al cerrar la sesión.
        if let Some(reposo) = lock(self.shared.xbox_reposo.lock()).as_ref() {
            reposo.pedir();
        }
    }

    /// RTT der Senkusha-Phase in Mikrosekunden (`Session::rtt_us`) — HUD-
    /// Quelle; `None`, solange die Kalibrierung noch keinen Wert geliefert hat.
    pub fn rtt_us(&self) -> Option<u64> {
        self.with_session(|session| session.rtt_us()).flatten()
    }

    /// C: `chiaki_session_go_home()`.
    pub fn go_home(&self) {
        if let Some(Some(err)) = self.with_session(|session| session.go_home().err()) {
            tracing::warn!("go_home failed: {err}");
        }
    }

    /// C: `chiaki_session_request_idr()`.
    pub fn request_idr(&self) {
        if let Some(Some(err)) = self.with_session(|session| session.request_idr().err()) {
            tracing::warn!("request_idr failed: {err}");
        }
        // Extra: Xbox — el hilo del stream manda el PLI y `videoKeyframeRequested`.
        if let Some(clave) = lock(self.shared.xbox_clave.lock()).as_ref() {
            clave.store(true, Ordering::Relaxed);
        }
    }

    /// Mikrofon-Stummschaltung umschalten: Media-Thread baut/verstimmt das
    /// [`AudioInput`], der Ctrl-Kanal verbindet/toggelt (C: `mic_connected`-
    /// Pflege in `ToggleMute`).
    pub fn set_mic_unmuted(&self, unmuted: bool) {
        if let Some(tx) = lock(self.shared.media_tx.lock()).as_ref() {
            let _ = tx.send(MediaCmd::MicUnmuted(unmuted));
        }
        if unmuted {
            if let Some(Some(err)) =
                self.with_session(|session| session.connect_microphone().err())
            {
                tracing::warn!("connect_microphone failed: {err}");
            }
        }
        if let Some(Some(err)) =
            self.with_session(|session| session.toggle_microphone(!unmuted).err())
        {
            tracing::warn!("toggle_microphone failed: {err}");
        }
    }

    /// Keyboard-Text senden (Overlay: Senden → set_text + accept).
    pub fn keyboard_submit(&self, text: &str) -> bool {
        let r = self.with_session(|session| {
            session.keyboard_set_text(text).and_then(|_| session.keyboard_accept())
        });
        match r {
            Some(Ok(())) => true,
            Some(Err(err)) => {
                tracing::error!("keyboard_submit failed: {err}");
                false
            }
            None => false,
        }
    }

    /// Keyboard-Overlay abbrechen (C: `chiaki_session_keyboard_reject`).
    pub fn keyboard_reject(&self) {
        if let Some(Some(err)) = self.with_session(|session| session.keyboard_reject().err()) {
            tracing::warn!("keyboard_reject failed: {err}");
        }
    }

    /// Mic-Verbindung aus dem Media-Thread (C++-ToggleMute-Pfad).
    pub(crate) fn connect_microphone_internal(&self) -> ChiakiResult<()> {
        // Extra: Xbox — no hay nada que conectar: el stream renegocia con el primer paquete.
        if lock(self.shared.xbox_mic.lock()).is_some() {
            return Ok(());
        }
        match self.with_session(|session| session.connect_microphone()) {
            Some(r) => r,
            None => Err(chiaki_core::ChiakiError::Uninitialized),
        }
    }

    /// Opus-Mic-Frames an die Session (Media-Thread-Callback).
    pub(crate) fn send_mic_data(&self, packet: &[u8]) -> ChiakiResult<()> {
        // Extra: Xbox — el hilo del stream lo manda por WebRTC.
        if let Some(mic) = lock(self.shared.xbox_mic.lock()).as_ref() {
            mic.enviar(packet);
            return Ok(());
        }
        match self.with_session(|session| session.send_mic_data(packet)) {
            Some(r) => r,
            None => Err(chiaki_core::ChiakiError::Uninitialized),
        }
    }

    /// Extra: etapa del stream de Xbox (0 si no es Xbox; ver `backend::xbox::etapa`).
    pub fn xbox_etapa(&self) -> u8 {
        self.shared.xbox_etapa.load(Ordering::Relaxed)
    }

    /// Video-Slot (nur für den Media-Thread; pub(crate) für mod media).
    pub(crate) fn shared_video_slot(&self) -> &VideoSlot {
        &self.shared.video_slot
    }

    /// Sauber stoppen: setzt das Stop-Flag; der Aufräum-Thread ruft
    /// `Session::stop/join/fini` und meldet das Quit-Event.
    pub fn request_stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }

    /// Läuft die Session noch?
    pub fn is_running(&self) -> bool {
        !self.shared.stop.load(Ordering::Relaxed)
    }
}

// ---------------------------------------------------------------------------
// SessionManager
// ---------------------------------------------------------------------------

/// Verwaltet maximal eine aktive Session (StreamView kümmert sich ums UI).
#[derive(Clone)]
pub struct SessionManager {
    settings: Arc<Mutex<Settings>>,
    events: UiEventSender,
    current: Arc<Mutex<Option<ActiveSession>>>,
    next_id: Arc<AtomicU64>,
    /// Controller-Feedback-Sink (Rumble/Effekte) — die StreamView setzt ihn
    /// mit Closures über den ControllerHandle.
    feedback: Arc<Mutex<Option<FeedbackSink>>>,
    /// Discovery-Handle für den Wake vor Session-Start
    /// ([`SessionManager::wake_before_session`]).
    discovery: DiscoveryHandle,
    /// Holepunch-Session der laufenden PSN-Connect-Phase (vor `ActiveSession`
    /// existiert) — für den Abbruch (C++ `psnCancel` →
    /// `chiaki_holepunch_main_thread_cancel`).
    pending_holepunch: Arc<Mutex<Option<Arc<chiaki_remote::holepunch::HolepunchSession>>>>,
    /// Shared-State der zuletzt gestoppten Session — [`Self::wait_stopped`]
    /// wartet hierauf (App-Ende: Teardown abwarten, siehe Modul-Doku).
    stopping: Arc<Mutex<Option<Arc<SessionShared>>>>,
}

impl SessionManager {
    pub fn new(
        settings: Arc<Mutex<Settings>>,
        events: UiEventSender,
        discovery: DiscoveryHandle,
    ) -> Self {
        Self {
            settings,
            events,
            current: Arc::new(Mutex::new(None)),
            next_id: Arc::new(AtomicU64::new(1)),
            feedback: Arc::new(Mutex::new(None)),
            discovery,
            pending_holepunch: Arc::new(Mutex::new(None)),
            stopping: Arc::new(Mutex::new(None)),
        }
    }

    /// Feedback-Sink setzen (StreamView nach Backend-Start; `None` = nur Log).
    pub fn set_feedback_sink(&self, sink: Option<FeedbackSink>) {
        *lock(self.feedback.lock()) = sink;
    }

    fn feedback_sink(&self) -> Option<FeedbackSink> {
        lock(self.feedback.lock()).clone()
    }

    /// Handle der aktiven Session (falls vorhanden).
    pub fn active(&self) -> Option<ActiveSession> {
        lock(self.current.lock()).clone()
    }

    /// Startet eine Session **auf einem eigenen Thread** (non-blocking für die
    /// UI — `Session::new` löst den Hostnamen blockierend auf). Das Handle
    /// erscheint bei Erfolg in `active()`, Fehler kommen als Quit-Event.
    pub fn start_session(&self, request: ConnectRequest) {
        let this = self.clone();
        let spawn = std::thread::Builder::new()
            .name("chiaki-ui-connect".into())
            .spawn(move || {
                if let Err(err) = this.connect(request.clone()) {
                    tracing::error!("Session start failed: {err}");
                    this.events.send(UiEvent::Session {
                        session_id: 0,
                        event: SessionEvent::Quit {
                            reason: chiaki_core::session::QuitReason::SessionRequestConnectionRefused,
                            reason_str: format!("Connection failed: {err}"),
                        },
                    });
                }
            });
        if let Err(err) = spawn {
            tracing::error!("Could not start connect thread: {err}");
        }
    }

    /// Startet eine Session (blocking — von `start_session` in einem Thread
    /// gerufen): Session-Threads + Media-Thread laufen im Hintergrund; Events
    /// kommen über den UiEvent-Stream.
    pub fn connect(&self, mut request: ConnectRequest) -> ChiakiResult<ActiveSession> {
        self.stop_current();
        // Extra: desde aquí la sesión del historial es la de esta consola.
        chiaki_plus::sesiones::stream_conectando();

        // Wake vor Session-Start (C++ connectToHost-Standby-Zweig): meldet
        // Discovery den Host im Standby, wird er aufgeweckt und auf Ready
        // gewartet, bevor die Session-Anfrage losläuft.
        // Extra (chiaki-ng #913): si la consola despertó con otra IP, se conecta a la nueva.
        if let Some(nueva) = self.wake_before_session(&request) {
            tracing::info!(
                "Console address changed: {} -> {} (same console, new address after waking)",
                request.host,
                nueva,
            );
            request.host = nueva;
        }

        let session_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let settings = lock(self.settings.lock());
        // Extra (Linux): el video se dibuja en la GPU salvo que Ajustes → Video → Salida de video
        // diga «CPU» (o AXOLOT_VIDEO=cpu, para diagnosticar). En Windows es siempre `false`.
        let video_por_gpu = video_por_gpu(&settings.video_output());

        // PSN-Pfad (C++ PsnConnectionWorker::ConnectPsnConnection im
        // psn_connection_thread): Holepunch-Sequenz VOR dem Session-Start —
        // der session_thread braucht den gepunchten Control-Hole für das
        // RUDP-Regist. Fortschritt als UiEvent::Psn an die UI.
        if let Some(psn) = &request.psn {
            self.psn_connect_phase(&psn.holepunch, &psn.duid, request.ps5)?;
        }

        let mut connect_info = build_connect_info(&request, &settings)?; // Extra: mut (HDR → SDR)
        let keyboard = keyboard_mapper_from_settings(&settings);
        let mut media = MediaSettings::from_settings(&request, &settings);
        // Extra: la Xbox manda H.264 1080p60 sin HDR, pida lo que pida el perfil de PS5.
        if matches!(request.host_id, HostId::Xbox { .. }) {
            super::xbox::ajustar(&mut connect_info, &mut media);
        }

        // VSR-Verfügbarkeits-Gate (Rust-Erweiterung, kennt der C++-Client
        // nicht): Mit aktiviertem nv_vsr würde der GPU-Pfad unten zwingend
        // den CUDA-Decoder wählen — auf einer Maschine ohne NVIDIA-Treiber
        // schlägt der zweimal fehl und die Session hätte gar kein Video
        // statt nur kein Upscaling (VSR-Init scheitert erst beim ersten
        // Frame, zu spät für die Decoder-Wahl). Also vor der Entscheidung
        // CUDA-Treiber + VFX-SDK prüfen und sonst ohne VSR weitermachen.
        if media.nv_vsr {
            let cuda = chiaki_media::vsr::cuda_available();
            let sdk = chiaki_media::vsr::sdk_dir_resolvable(media.nv_vsr_sdk_path.as_deref());
            if !cuda || !sdk {
                tracing::warn!(
                    "VSR enabled but unavailable (CUDA driver: {cuda}, VFX SDK: {sdk}) — session runs without VSR"
                );
                media.nv_vsr = false;
                self.events.send(UiEvent::Toast(
                ToastData::new(ToastKind::Warn, chiaki_i18n::t!("session.vsr_unavailable")).message(if cuda {
                    chiaki_i18n::t!("session.vsr_no_sdk")
                } else {
                    chiaki_i18n::t!("session.vsr_no_driver")
                }),
                ));
            }
        }

        // GPU-Pfad-Entscheidung (settings/video_output): "gpu" erzwingt,
        // "cpu" verbietet, "auto" = nur bei Zero-Copy-Kombination (VSR→CUDA-
        // Interop oder D3D11VA→Device-interner Copy). Der Sink-Follow-Titel
        // ist der exakte Titel des gpui-Hauptfensters.
        let gpu_sink_owner = {
            let want = settings.video_output();
            let use_gpu = match want.as_str() {
                "cpu" => false,
                "gpu" => true,
                // Extra (plus): con el decodificador en "auto" también va por D3D11VA
                // directo a la gráfica; antes "auto" bajaba cada frame a la RAM y lo
                // pintaba por CPU (más latencia, sin nitidez ni tearing).
                _ => {
                    media.nv_vsr
                        || media.rtx_vsr // Extra: RTX Video necesita el sink de GPU
                        || media.rtx_hdr
                        || matches!(media.hw_backend, HwBackend::D3D11Va | HwBackend::Auto)
                }
            };
            if use_gpu {
                let (w, h) = (
                    connect_info.video_profile.width,
                    connect_info.video_profile.height,
                );
                let video_size = if media.nv_vsr {
                    chiaki_media::vsr::output_dims(w, h, media.nv_vsr_scale)
                } else {
                    (w, h)
                };
                let sink_config = chiaki_render::gpu_sink::GpuSinkConfig {
                    vsync: media.vsync,
                    paced: media.frame_pacing,
                    frame_period_us: 1_000_000 / media.max_fps.max(1),
                    // Con NVIDIA VSR el sink dibuja su salida RGBA; la de AMD es para NV12.
                    amd_sr: media.amd_vsr && !media.nv_vsr,
                    rtx_vsr: media.rtx_vsr, // Extra
                    rtx_hdr: media.rtx_hdr, // Extra
                    // Extra: la fluidez AMD también va sobre NV12.
                    fluidez: media.amd_frc && !media.nv_vsr,
                };
                match chiaki_render::gpu_sink::GpuSink::new(GPUI_WINDOW_TITLE, video_size, sink_config) {
                    Ok(sink) => {
                        let kind = if media.nv_vsr {
                            GpuPathKind::CudaVsrInterop
                        } else {
                            GpuPathKind::D3d11Copy
                        };
                        tracing::info!(
                            "GPU video path active ({kind:?}, sink {video_size:?}, overlay {:?})",
                            GPUI_WINDOW_TITLE
                        );
                        media.gpu = Some(GpuPath { sink: sink.handle(), kind });
                        Some(sink)
                    }
                    // Only Windows has a separate GPU sink. On Linux the video is drawn inside
                    // the gpui renderer, so there is nothing that failed.
                    Err(err) if cfg!(windows) => {
                        tracing::error!("GPU sink start failed ({err}) — using CPU path");
                        None
                    }
                    Err(_) => {
                        tracing::debug!(
                            "no separate GPU sink on this platform: the video is drawn inside the gpui renderer"
                        );
                        None
                    }
                }
            } else {
                None
            }
        };

        // Extra: el HDR de la consola (PQ) solo lo dibuja el sink de GPU (HDR10 o tone mapping);
        // sin él se vería lavado: se le pide SDR a la consola.
        if connect_info.video_profile.codec.is_hdr() && media.gpu.is_none() {
            tracing::warn!("HDR pedido sin el video por la GPU: la sesión va en SDR (H265)");
            connect_info.video_profile.codec = chiaki_core::Codec::H265;
            media.codec = chiaki_core::Codec::H265;
            self.events.send(UiEvent::Toast(
                ToastData::new(ToastKind::Warn, chiaki_i18n::t!("session.hdr_unavailable"))
                    .message(chiaki_i18n::t!("session.hdr_needs_gpu")),
            ));
        }

        // Virtuelle Kamera (settings/virtualcam_enabled, HANDOFF §8):
        // Bei VSR läuft die Kamera im VSR-OUTPUT-Format — die Upscale-
        // Schärfe geht an Discord/OBS (User-Vorgabe; virtualcam_resolution
        // ist dann ohne Wirkung). Ohne VSR: Stream-Auflösung, optional
        // per Einstellung auf 720p/1080p heruntergerechnet. Fehler = Toast
        // + Stream läuft ohne Kamera weiter.
        let (cam_w, cam_h, cam_resolution) = if media.nv_vsr {
            let (w, h) = chiaki_media::vsr::output_dims(
                connect_info.video_profile.width,
                connect_info.video_profile.height,
                media.nv_vsr_scale,
            );
            tracing::info!(
                "Virtual camera uses VSR output format {w}x{h} (virtualcam_resolution has no effect)"
            );
            (w, h, CamResolution::Stream)
        } else {
            (
                connect_info.video_profile.width,
                connect_info.video_profile.height,
                CamResolution::from_ini_value(&settings.virtualcam_resolution()),
            )
        };
        media.virtualcam = if settings.virtualcam_enabled() {
            match CamFeed::open(CamFeedConfig {
                width: cam_w,
                height: cam_h,
                fps: media.max_fps,
                resolution: cam_resolution,
            }) {
                Ok(feed) => Some(feed),
                Err(err) => {
                    tracing::error!("Virtual camera unavailable: {err}");
                    self.events.send(UiEvent::Toast(
                        ToastData::new(ToastKind::Warn, chiaki_i18n::t!("session.vcam_unavailable")).message(err),
                    ));
                    None
                }
            }
        } else {
            None
        };
        drop(settings);

        tracing::info!(
            "Starting session #{session_id} to {} (ps5={}, link={:?}, {}x{}@{} {}, hw={:?}, vsr={} {}%)",
            request.host,
            request.ps5,
            request.link,
            connect_info.video_profile.width,
            connect_info.video_profile.height,
            connect_info.video_profile.max_fps,
            if connect_info.video_profile.codec.is_h265() { "H265" } else { "H264" },
            media.hw_backend,
            media.nv_vsr,
            media.nv_vsr_scale,
        );

        // Presenter mit Stream-Auflösung (VSR-Skalierung macht der Decode-Pfad).
        let presenter = VideoPresenter::new_con(
            connect_info.video_profile.width,
            connect_info.video_profile.height,
            video_por_gpu,
        );
        let telemetry = StreamTelemetry::new();
        telemetry.vsr_scale.store(media.nv_vsr_scale, Ordering::Relaxed);
        let (media_tx, media_rx) = std::sync::mpsc::channel::<MediaCmd>();
        // Dedizierter Audio-Pfad (C++-Vorbild): Dekodieren+Pushen läuft
        // unabhängig vom Media-Loop, damit Kamera-/VSR-Last die Zuleitung
        // nicht staucht (Regression 12.09., siehe AudioStreamCmd).
        let (audio_tx, audio_rx) = std::sync::mpsc::channel::<AudioStreamCmd>();

        let shared = Arc::new(SessionShared {
            session: Mutex::new(None),
            stop: AtomicBool::new(false),
            stop_done: AtomicBool::new(false),
            video_slot: VideoSlot::new(),
            media_tx: Mutex::new(Some(media_tx)),
            keyboard: Mutex::new(keyboard),
            detener: Mutex::new(None),
            xbox_etapa: std::sync::atomic::AtomicU8::new(0),
            xbox_clave: Mutex::new(None),
            xbox_mando: Mutex::new(None),
            xbox_reposo: Mutex::new(None),
            xbox_mic: Mutex::new(None),
        });

        let callbacks = Arc::new(BridgeCallbacks {
            session_id,
            events: self.events.clone(),
            shared: Arc::clone(&shared),
            telemetry: Arc::clone(&telemetry),
            feedback: self.feedback_sink(),
            audio_tx,
        });

        // Extra: con una Xbox no hay sesión de PlayStation: el hilo de chiaki-xbox entrega el
        // video y el audio a los mismos callbacks.
        if let HostId::Xbox { id, .. } = &request.host_id {
            let detener = super::xbox::arrancar(id.clone(), callbacks, Arc::clone(&shared))
                .map_err(|err| {
                    tracing::error!("Could not start the Xbox stream thread: {err}");
                    chiaki_core::error::ChiakiError::Thread
                })?;
            *lock(shared.detener.lock()) = Some(detener);
        } else {
        let mut session = Session::new(connect_info, callbacks)?;
        session.start()?;

        *lock(shared.session.lock()) = Some(session);
        }

        // Dedizierter Audio-Thread (Opus → Ring; Endet, wenn der Kanal
        // mit dem Session-Teardown geschlossen wird).
        media::spawn_audio_thread(
            audio_rx,
            Arc::clone(&telemetry),
            media.audio_out_device.clone(),
            media.audio_buffer_size,
            media.audio_volume,
        );

        // Media-Thread (besitzt Decoder/VSR/Audio/Haptics/Mic — siehe
        // Modul-Doku). Er endet, wenn der Cmd-Kanal geschlossen wird.
        let media_session = ActiveSession {
            id: session_id,
            presenter: presenter.clone(),
            telemetry: Arc::clone(&telemetry),
            gpu: media.gpu.as_ref().map(|g| g.sink.clone()),
            shared: Arc::clone(&shared),
        };
        let feedback = self.feedback_sink();
        let join_media = std::thread::Builder::new()
            .name(format!("chiaki-ui-media-{session_id}"))
            .spawn({
                let session = media_session.clone();
                move || media::run(media, media_rx, session, feedback)
            })
            .ok(); // Bei Spawn-Fehler bleibt der Kanal offen — Session läuft weiter.
        std::mem::forget(join_media);

        // Join/Stop-Thread: wartet aufs Stop-Flag, stoppt dann die Session
        // und räumt auf (stop/join/fini brauchen &mut — daher take()).
        let shared_for_thread = Arc::clone(&shared);
        let events = self.events.clone();
        let telemetry_for_thread = Arc::clone(&telemetry);
        // Owner-Sink in den Stop-Thread geben: er wird NACH dem Media-Thread
        // (Kanal-Schluss) gedroppt — Render-Thread + Fenster sauber beenden.
        let gpu_sink_for_stop = gpu_sink_owner;
        let join = std::thread::Builder::new()
            .name(format!("chiaki-ui-session-{session_id}"))
            .spawn(move || {
                while !shared_for_thread.stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(50));
                }
                let mut session = lock(shared_for_thread.session.lock()).take();
                if let Some(session) = session.as_mut() {
                    session.stop();
                    let _ = session.join();
                    session.fini();
                }
                // Extra: Xbox — corta el stream y cierra la sesión con la consola.
                let detener = lock(shared_for_thread.detener.lock()).take();
                if let Some(detener) = detener {
                    detener();
                }
                // Media-Kanal schließen → Media-Thread räumt Audio/Haptics ab.
                *lock(shared_for_thread.media_tx.lock()) = None;
                *lock(telemetry_for_thread.haptics_mode.lock()) = "off".into();
                // GPU-Sink zuletzt (Stop-Nachricht + Join des Render-Threads).
                drop(gpu_sink_for_stop);
                tracing::info!("Session #{session_id} ended");
                events.send(UiEvent::Session {
                    session_id,
                    event: SessionEvent::Quit {
                        reason: chiaki_core::session::QuitReason::Stopped,
                        reason_str: "Session ended".to_string(),
                    },
                });
                // Teardown abgeschlossen — wait_stopped (App-Ende) läuft weiter.
                shared_for_thread.stop_done.store(true, Ordering::SeqCst);
            })
            .ok(); // JoinHandle wird detachiert; Stopp läuft über das Stop-Flag.
        std::mem::forget(join);

        *lock(self.current.lock()) = Some(media_session.clone());
        Ok(media_session)
    }

    /// Stoppt die aktuelle Session (falls vorhanden). Läuft gerade eine
    /// PSN-Holepunch-Connect-Phase (noch keine ActiveSession), wird diese —
    /// wie im C++ `psnCancel` — per `main_thread_cancel` abgebrochen.
    pub fn stop_current(&self) {
        if let Some(holepunch) = lock(self.pending_holepunch.lock()).take() {
            // C++ psnCancel(true): Cancel-Flags + WebSocket-Thread stoppen.
            holepunch.main_thread_cancel(true);
        }
        if let Some(active) = lock(self.current.lock()).take() {
            // Shared-State für wait_stopped merken (App-Ende wartet darauf).
            *lock(self.stopping.lock()) = Some(Arc::clone(&active.shared));
            active.request_stop();
            // Extra: fin del stream en el historial de sesiones (de qué consola es cada clip).
            chiaki_plus::sesiones::terminar_stream();
        }
    }

    /// Wartet bounded darauf, dass der Teardown der zuletzt gestoppten
    /// Session komplett ist (Join/Stop-Thread setzt `stop_done` NACH
    /// Session-Join, Media-Kanal-Schluss und GPU-Sink-Drop). Beim App-Ende
    /// nötig, damit der Prozess nicht mitten in laufenden D3D11/CUDA-Aufrufen
    /// endet — die DLLs sterben im Prozess-Teardown und crashen still
    /// (beobachtet als hängenderloser Absturz beim Schließen im Stream).
    /// Ohne gestoppte Session oder nach Timeout: sofort bzw. mit Warnung
    /// zurück.
    pub fn wait_stopped(&self, timeout: Duration) {
        let Some(shared) = lock(self.stopping.lock()).clone() else {
            return; // Nie eine Session gestoppt — nichts zu warten.
        };
        let started = std::time::Instant::now();
        while !shared.stop_done.load(Ordering::SeqCst) {
            if started.elapsed() >= timeout {
                tracing::warn!(
                    "Session teardown timed out after {timeout:?} — shutdown continues"
                );
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Wake vor Session-Start — Port des C++-Flows (`connectToHost`-
    /// Standby-Zweig + `wakeup_start_timer`, qmlbackend.cpp): Meldet der
    /// Discovery-Service den Zielhost im **Standby**, wird ein Discovery-
    /// Wakeup gesendet und — wie im C++, das die Session erst startet, wenn
    /// `updateDiscoveryHosts` READY meldet — bis [`WAKEUP_WAIT_SECONDS`]
    /// auf Ready gewartet. Läuft die Konsole nicht mehr auf (Timeout),
    /// wird trotzdem verbunden (C++ bricht den Flow über `wakeupStartFailed`
    /// ab; unsere Connecting-Sequenz fährt — wie in stream/state.rs
    /// dokumentiert — „we'll try anyway" fort).
    ///
    /// Kein Discovery-Daten Host/Unknown-State → kein Wake, sofort starten
    /// (genau wie im C++, das nur `discovered && state == STANDBY` weckt).
    /// Läuft auf dem Connect-Thread (non-blocking für die UI); Abbruch während
    /// der Wartephase ist wie der blockierende DNS-Teil von `Session::new`
    /// nicht vorgesehen — das Stop-Flag existiert erst nach dem `Session::new`.
    ///
    /// Extra (chiaki-ng #913): la consola se reconoce por su MAC y su tipo
    /// ([`consola_en_discovery`]), no por su dirección: al despertar del reposo
    /// puede recibir otra IP por DHCP. Devuelve la dirección nueva si cambió.
    fn wake_before_session(&self, request: &ConnectRequest) -> Option<String> {
        const WAKEUP_WAIT: Duration = Duration::from_secs(WAKEUP_WAIT_SECONDS);
        // chiaki-ng e5f4491d/cc40aea1: el wakeup es un solo paquete UDP; se reenvía
        // a la consola que se espera cada segundo hasta que despierte.
        const WAKEUP_RESEND: Duration = Duration::from_secs(1);
        // Nur registrierte Hosts tragen einen gültigen Regist-Key — ohne ihn
        // gibt es kein Wakeup-Credential (wake() würde InvalidData liefern).
        if request.regist_key == [0; 16] {
            return None;
        }
        // Die neue Adresse, falls sie sich geändert hat.
        let nueva = |h: DiscoveryHost| (h.host_addr != request.host).then_some(h.host_addr);
        let consola = consola_en_discovery(self.discovery.hosts(), request)?;
        match consola.state {
            // Ya despierta (quizá con otra IP desde que se eligió).
            DiscoveryHostState::Ready => return nueva(consola),
            DiscoveryHostState::Standby => {}
            _ => return None,
        }
        // El wakeup va a la dirección donde la consola está ahora.
        let mut destino = consola.host_addr;
        tracing::info!(
            "Console {} is in standby — waking it before session start (waiting up to {} s)",
            destino,
            WAKEUP_WAIT.as_secs(),
        );
        if let Err(err) = self.discovery.wake(&destino, &request.regist_key, request.ps5) {
            tracing::warn!("Wakeup before session start failed: {err} — trying anyway");
            return None;
        }
        let started = std::time::Instant::now();
        let mut last_wakeup = started;
        loop {
            match consola_en_discovery(self.discovery.hosts(), request) {
                Some(h) if h.state == DiscoveryHostState::Ready => {
                    tracing::info!(
                        "Console {} is ready (after {} ms) — starting session",
                        h.host_addr,
                        started.elapsed().as_millis(),
                    );
                    return nueva(h);
                }
                // Sigue en reposo: los reenvíos van a su dirección de ahora.
                Some(h) => destino = h.host_addr,
                // Host aus der Discovery-Liste gefallen (weckt gerade auf) →
                // weiter warten, das Ready-Paket kommt nach dem Wakeup.
                None => {}
            }
            if started.elapsed() >= WAKEUP_WAIT {
                tracing::info!(
                    "Wakeup not confirmed — trying to connect to {} anyway",
                    request.host,
                );
                return None;
            }
            if last_wakeup.elapsed() >= WAKEUP_RESEND {
                last_wakeup = std::time::Instant::now();
                if let Err(err) = self.discovery.wake(&destino, &request.regist_key, request.ps5) {
                    tracing::warn!("Resending wakeup failed: {err}");
                }
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Port von `StreamSession::ConnectPsnConnection` (streamsession.cpp,
    /// läuft dort im PsnConnectionWorker-Thread; hier im Connect-Thread):
    ///
    /// 1. DUID-Hex → 32 Bytes (C++ `parse_hex`, Größenfehler → InvalidData)
    /// 2. `chiaki_holepunch_upnp_discover`
    /// 3. `chiaki_holepunch_session_create`        — "Created session"
    /// 4. `chiaki_holepunch_session_create_offer`  — "Created offer msg for
    ///    ctrl connection"
    /// 5. `chiaki_holepunch_session_start(duid, console_type)` — "Started
    ///    session"
    /// 6. `chiaki_holepunch_session_punch_hole(CTRL)` — "Punched hole for
    ///    control connection!"
    ///
    /// Danach startet der Aufrufer — wie das C++ `checkPsnConnection(SUCCESS)
    /// → psnSessionStart` — die eigentliche Chiaki-Session, deren
    /// session_thread das PSN-Regist über den gepunchten Control-Hole
    /// ausführt. Fortschrittsstufen fließen als `UiEvent::Psn` an die UI.
    fn psn_connect_phase(
        &self,
        holepunch: &Arc<chiaki_remote::holepunch::HolepunchSession>,
        duid: &str,
        ps5: bool,
    ) -> ChiakiResult<()> {
        use chiaki_remote::holepunch::{ConsoleType, PortType};

        self.events.send(UiEvent::Psn(super::psn::PsnUiEvent::Connecting(
            super::psn::PsnConnectState::InitiatingConnection,
        )));

        // C++: parse_hex(duid) — "Couldn't convert duid string to bytes got
        // size mismatch" → CHIAKI_ERR_INVALID_DATA.
        let duid_bytes = chiaki_remote::regist_psn::parse_duid(duid)?;
        let console_type = if ps5 { ConsoleType::Ps5 } else { ConsoleType::Ps4 };
        tracing::info!("PSN: DUID: {duid}");

        // Für den Abbruch (Stream-Abbrechen → stop_current) registrieren.
        *lock(self.pending_holepunch.lock()) = Some(Arc::clone(holepunch));

        let result = (|| -> ChiakiResult<()> {
            holepunch.upnp_discover().inspect_err(|_| {
                tracing::error!("!! Failed to run upnp discover");
            })?;
            holepunch.create().inspect_err(|_| {
                tracing::error!("!! Failed to create session");
            })?;
            tracing::info!(">> Created session");
            // C: chiaki_holepunch_session_create_offer() — ohne Port-Typ (das
            // Angebot gilt für den nächsten Hole, gesteuert über den Session-State).
            holepunch.create_offer().inspect_err(|_| {
                tracing::error!("!! Failed to create offer msg for ctrl connection");
            })?;
            tracing::info!(">> Created offer msg for ctrl connection");
            holepunch.start(&duid_bytes, console_type).inspect_err(|_| {
                tracing::error!("!! Failed to start session");
            })?;
            tracing::info!(">> Started session");
            holepunch.punch_hole(PortType::Ctrl).inspect_err(|_| {
                tracing::error!("!! Failed to punch hole for control connection.");
            })?;
            Ok(())
        })();

        // Nach der Phase (erfolgreich oder abgebrochen) kein Cancel-Pfad mehr.
        *lock(self.pending_holepunch.lock()) = None;
        result?;
        tracing::info!(">> Punched hole for control connection!");

        // C++ checkPsnConnection(SUCCESS) → PsnConnectState::LinkingConsole.
        self.events.send(UiEvent::Psn(super::psn::PsnUiEvent::Connecting(
            super::psn::PsnConnectState::LinkingConsole,
        )));
        Ok(())
    }
}

/// C++ `WAKEUP_WAIT_SECONDS` (qmlbackend.cpp): so lange wartet der Client
/// nach dem Wakeup auf den Ready-Zustand, bevor die Session startet.
const WAKEUP_WAIT_SECONDS: u64 = 25;

// ---------------------------------------------------------------------------
// Registrierungs-Flow (Registrierungs-Wizard) — Port von QmlBackend::registerHost
// ---------------------------------------------------------------------------

/// Request für [`SessionManager::regist_host`] — die Parameter des
/// Registrierungs-Wizards (qml2/RegistWizard.qml → Chiaki.registerHost).
#[derive(Debug, Clone)]
pub struct RegistRequest {
    /// Konsole-IP oder `255.255.255.255` für Broadcast im LAN.
    pub host: String,
    /// PS4 < 7.0 → `Ps4Eight` (800), 7.0–8.0 → `Ps4Nine` (900),
    /// ≥ 8.0 → `Ps4Ten` (1000), PS5 → `Ps5One` (1000100) — Werte wie im C++.
    pub target: hosts::Target,
    /// `true` → UDP-Broadcast statt Unicast (bei 255.255.255.255).
    pub broadcast: bool,
    /// PSN Online-ID — nur für PS4 < 7.0 (Target 800).
    pub psn_online_id: Option<String>,
    /// PSN Account-ID (8 Bytes, Base64-dekodiert) — PS4 ≥ 7.0 / PS5.
    pub psn_account_id: Option<[u8; 8]>,
    /// 8-stelliger Remote-Play-PIN der Konsole.
    pub pin: u32,
    /// Optionaler 4-stelliger Konsolen-Login-PIN (für künftige Streams).
    pub console_pin: u32,
}

/// Live-Zustand des Registrierungs-Flows (Wizard liest ihn 1×/Frame).
#[derive(Debug, Clone, Default)]
pub struct RegistState {
    /// Bisherige Log-Zeilen (in Zustellungsreihenfolge).
    pub lines: Vec<String>,
    /// Läuft der Regist-Thread noch?
    pub running: bool,
    /// Ergebnis: `Ok(Konsolen-Nickname)` oder `Err(Grund)`.
    pub result: Option<Result<String, String>>,
}

/// Handle auf den Flow-Zustand (vom Wizard gespeichert).
#[derive(Clone)]
pub struct RegistHandle {
    pub state: Arc<Mutex<RegistState>>,
}

impl RegistHandle {
    fn push_line(&self, events: &UiEventSender, line: String) {
        lock(self.state.lock()).lines.push(line.clone());
        events.send(UiEvent::Regist(RegistUiEvent::Log(line)));
    }

    fn finish(&self, events: &UiEventSender, result: Result<String, String>) {
        let mut st = lock(self.state.lock());
        st.running = false;
        st.result = Some(result.clone());
        drop(st);
        events.send(UiEvent::Regist(RegistUiEvent::Finished(result)));
    }

    /// Snapshot für den Render-Pfad.
    pub fn snapshot(&self) -> RegistState {
        lock(self.state.lock()).clone()
    }
}

/// chiaki_settings-Target → chiaki_core-Target (gleiche Diskriminanten).
fn core_target(target: hosts::Target) -> chiaki_core::error::Target {
    match target {
        hosts::Target::Ps4Unknown => chiaki_core::error::Target::Ps4Unknown,
        hosts::Target::Ps4Eight => chiaki_core::error::Target::Ps4_8,
        hosts::Target::Ps4Nine => chiaki_core::error::Target::Ps4_9,
        hosts::Target::Ps4Ten => chiaki_core::error::Target::Ps4_10,
        hosts::Target::Ps5Unknown => chiaki_core::error::Target::Ps5Unknown,
        hosts::Target::Ps5One => chiaki_core::error::Target::Ps5_1,
    }
}

impl SessionManager {
    /// Port von `QmlBackend::registerHost` (qmlbackend.cpp): baut die
    /// `ChiakiRegistInfo` (Target-Presets, Online-ID vs. Account-ID, PIN,
    /// Konsolen-PIN) und startet `chiaki_core::regist::Regist` in einem
    /// eigenen Thread. Log-Zeilen und Ergebnis fließen ins zurückgegebene
    /// [`RegistHandle`] (Live-Log des Wizards) und als `UiEvent::Regist`
    /// in die UI (Notify). Bei Erfolg wird der Host — wie im C++
    /// (`QmlRegist::success`) — in die Settings-Registry übernommen;
    /// bei Unicast-Zielen zusätzlich ein zugeordneter manueller Host
    /// angelegt (`regist_dialog_server.discovered == false`-Pfad).
    pub fn regist_host(&self, req: RegistRequest) -> RegistHandle {
        let handle = RegistHandle {
            state: Arc::new(Mutex::new(RegistState { running: true, ..Default::default() })),
        };
        let ret = handle.clone();
        let settings = Arc::clone(&self.settings);
        let events = self.events.clone();

        let spawn = std::thread::Builder::new()
            .name("chiaki-ui-regist".into())
            .spawn(move || {
                handle.push_line(
                    &events,
                    chiaki_i18n::t!(
                        "session.regist_started",
                        host = req.host,
                        target = req.target.as_i32(),
                        broadcast = req.broadcast
                    ),
                );

                let info = RegistInfo {
                    target: core_target(req.target),
                    host: req.host.clone(),
                    broadcast: req.broadcast,
                    // PS4 < 7.0: Online-ID; sonst Account-ID (regist.rs
                    // fällt auf `psn_account_id` zurück, wenn `None`).
                    psn_online_id: req.psn_online_id.clone(),
                    psn_account_id: req.psn_account_id.unwrap_or([0; 8]),
                    pin: req.pin,
                    console_pin: req.console_pin,
                };

                let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
                let cb_handle = handle.clone();
                let cb_events = events.clone();
                let cb: chiaki_core::regist::RegistCb = Arc::new(move |ev: RegistEvent| {
                    match ev {
                        RegistEvent::FinishedCanceled => {
                            cb_handle.finish(&cb_events, Err(chiaki_i18n::t!("session.regist_canceled").into()));
                        }
                        RegistEvent::FinishedFailed => {
                            cb_handle.finish(
                                &cb_events,
                                Err(
                                    chiaki_i18n::t!("session.regist_failed")
                                        .into(),
                                ),
                            );
                        }
                        RegistEvent::FinishedSuccess(host) => {
                            let nickname = if host.server_nickname.is_empty() {
                                req.host.clone()
                            } else {
                                host.server_nickname.clone()
                            };
                            // core-RegisteredHost → settings-RegisteredHost
                            // (Feld-für-Feld, wie SaveToSettings es erwartet).
                            let mut registered = RegisteredHost::default();
                            registered.target = req.target;
                            registered.ap_ssid = host.ap_ssid.clone();
                            registered.ap_bssid = host.ap_bssid.clone();
                            registered.ap_key = host.ap_key.clone();
                            registered.ap_name = host.ap_name.clone();
                            registered.server_mac = HostMac::new(host.server_mac);
                            registered.server_nickname = host.server_nickname.clone();
                            registered.rp_regist_key = host.rp_regist_key;
                            registered.rp_key_type = host.rp_key_type;
                            registered.rp_key = host.rp_key;
                            registered.console_pin = if host.console_pin > 0 {
                                host.console_pin.to_string()
                            } else {
                                String::new()
                            };

                            let save = settings
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .update(|s| {
                                    s.add_registered_host(registered.clone());
                                    // C++: nicht entdeckte (Unicast-)Ziele
                                    // bekommen einen verknüpften ManualHost.
                                    if !req.broadcast {
                                        let mac = registered.server_mac;
                                        s.set_manual_host(ManualHost::new(
                                            -1,
                                            req.host.clone(),
                                            true,
                                            mac,
                                        ));
                                    }
                                });
                            match save {
                                Ok(()) => {
                                    cb_handle.push_line(
                                        &cb_events,
                                        chiaki_i18n::t!("session.regist_done_line", name = nickname),
                                    );
                                    // Backend-getriebener Toast (sichtbar, auch
                                    // wenn der User den Wizard verlassen hat).
                                    cb_events.send(UiEvent::Toast(
                                        ToastData::new(ToastKind::Success, chiaki_i18n::t!("stream.console_registered"))
                                            .message(nickname.clone()),
                                    ));
                                    cb_handle.finish(&cb_events, Ok(nickname));
                                }
                                Err(err) => {
                                    cb_handle.finish(
                                        &cb_events,
                                        Err(chiaki_i18n::t!("session.save_failed", error = err)),
                                    );
                                }
                            }
                        }
                    }
                    // Regist-Thread ist nach genau einem Finished*-Event fertig.
                    let _ = done_tx.send(());
                });

                match Regist::start(info, cb) {
                    Ok(regist) => {
                        // Auf das Finished*-Event warten, dann joinen
                        // (Regist::fini braucht den Besitz).
                        let _ = done_rx.recv();
                        regist.fini();
                    }
                    Err(err) => {
                        handle.finish(
                            &events,
                            Err(chiaki_i18n::t!("session.regist_start_failed", error = err)),
                        );
                    }
                }
            });
        // Thread detached; Fehler (nur bei OS-Ressourcenknappheit) loggen.
        if let Err(err) = spawn {
            tracing::error!("Could not start regist thread: {err}");
        }
        ret
    }
}

// ---------------------------------------------------------------------------
// Callbacks-Bridge (Session-Threads → Channels / UiEvents / Feedback-Sink)
// ---------------------------------------------------------------------------

/// Die Session-Callbacks laufen auf den chiaki-core-Threads (Takion-Recv für
/// AV/Haptics, Session-/Ctrl-Thread für Events) — sie kopieren nur.
struct BridgeCallbacks {
    session_id: u64,
    events: UiEventSender,
    shared: Arc<SessionShared>,
    telemetry: Arc<StreamTelemetry>,
    feedback: Option<FeedbackSink>,
    /// Dedizierter Audio-Kanal (Audio-Thread, nicht der Media-Loop).
    audio_tx: std::sync::mpsc::Sender<AudioStreamCmd>,
}

impl BridgeCallbacks {
    fn send_media(&self, cmd: MediaCmd) -> Result<(), ()> {
        let guard = lock(self.shared.media_tx.lock());
        match guard.as_ref() {
            Some(tx) => tx.send(cmd).map_err(|_| ()),
            None => Err(()),
        }
    }

    fn send_feedback(&self, cmd: FeedbackCmd) {
        if let Some(feedback) = &self.feedback {
            feedback(cmd);
        }
    }
}

impl SessionCallbacks for BridgeCallbacks {
    fn video_frame(&self, frame: VideoFrame<'_>) -> bool {
        self.telemetry.video_bytes.fetch_add(frame.data.len() as u64, Ordering::Relaxed);
        self.telemetry.video_frames.fetch_add(1, Ordering::Relaxed);
        if frame.frames_lost > 0 {
            self.telemetry
                .video_frames_lost
                .fetch_add(frame.frames_lost as u64, Ordering::Relaxed);
        }
        // 1-Slot-Queue: immer nur der letzte Frame (Drop-Oldest).
        self.shared.video_slot.push(VideoSample {
            data: frame.data.to_vec(),
            frames_lost: frame.frames_lost,
            frame_recovered: frame.frame_recovered,
        });
        // Media-Thread sofort wecken (sonst wartet er bis zum nächsten
        // Audio-Paket/Timeout — 0–10 ms Eigen-Jitter im Anzeige-Raster).
        let _ = self.send_media(MediaCmd::Video);
        true
    }

    fn audio_pcm(&self, pcm: &[u8]) {
        // Rohe Opus-Frames (leer = Concealment) — Dekodierung+Push im
        // dedizierten Audio-Thread (unabhängig von Video-/Kamera-Last).
        let _ = self.audio_tx.send(AudioStreamCmd::Packet(pcm.to_vec()));
    }

    fn event(&self, ev: SessionEvent) {
        // Media-/Feedback-relevante Events zusätzlich weiterleiten.
        match &ev {
            SessionEvent::AudioStreamInfo(header) => {
                let _ = self.audio_tx.send(AudioStreamCmd::Header(*header));
            }
            SessionEvent::Connected => {
                let _ = self.send_media(MediaCmd::Connected);
            }
            SessionEvent::Rumble { left, right, .. } => {
                self.send_feedback(FeedbackCmd::Rumble { left: *left, right: *right });
            }
            SessionEvent::TriggerEffects { type_left, left, type_right, right } => {
                self.send_feedback(FeedbackCmd::TriggerEffects {
                    type_left: *type_left,
                    data_left: *left,
                    type_right: *type_right,
                    data_right: *right,
                });
            }
            SessionEvent::HapticIntensity(intensity) => {
                // Nibble-Werte aus dem Pad-Info-Paket (Off=0, Strong=1,
                // Medium=2, Weak=3) direkt ans DualSense; Off deaktiviert
                // (C++: ps5_rumble_intensity = -1 → keine Rumble mehr).
                if *intensity != chiaki_core::streamconnection::DualSenseEffectIntensity::Off {
                    self.send_feedback(FeedbackCmd::HapticIntensity(*intensity as u8));
                }
            }
            SessionEvent::LedColor(color) => self.send_feedback(FeedbackCmd::LedColor(*color)),
            SessionEvent::PlayerIndex(index) => {
                self.send_feedback(FeedbackCmd::PlayerIndex(i32::from(*index)))
            }
            _ => {}
        }
        self.events.send(UiEvent::Session { session_id: self.session_id, event: ev });
    }

    fn haptics(&self, data: &[u8]) {
        let _ = self.send_media(MediaCmd::Haptics(data.to_vec()));
    }
}

// ---------------------------------------------------------------------------
// Media-Thread (Video-Decode/VSR/Audio/Haptics/Mic)
// ---------------------------------------------------------------------------

pub(crate) mod media {

    //! Besitzt alle nicht-threadsicheren Media-Ressourcen (siehe Modul-Doku
    //! des übergeordneten Moduls). Endet, wenn der `MediaCmd`-Sender
    //! gedroppt wird (Session-Stop) und räumt AudioOutput/AudioInput/
    //! HapticsPlayer **auf diesem Thread** ab (!Send-Verträge von cpal).

/// Laufende Timing-Sammlung des Media-Threads (Ø über 300-Frame-Fenster).
#[derive(Default)]
struct MediaTimings {
    samples: u64,
    frames: u64,
    decode_us: u64,
    nv12_copy_us: u64,
    vsr_us: u64,
    out_copy_us: u64,
}


    use super::{haptics_rumble_fallback, ActiveSession, FeedbackCmd, FeedbackSink, GpuPathKind, MediaCmd, MediaSettings, AudioStreamCmd};
    use chiaki_core::ChiakiResult;
    use chiaki_input::HapticsPlayer;
    #[cfg(windows)]
    use windows::core::Interface as _;

    /// Dedizierter Audio-Thread (C++-Vorbild: `audio_sample_cb` dekodiert
    /// und pusht unabhängig vom Video-Thread). Endet, wenn der Kanal mit
    /// dem Session-Teardown geschlossen wird; der AudioOutput räumt dann
    /// **auf diesem Thread** ab (!Send-Vertrag von cpal).
    pub(crate) fn spawn_audio_thread(
        rx: std::sync::mpsc::Receiver<super::AudioStreamCmd>,
        telemetry: std::sync::Arc<super::StreamTelemetry>,
        device: Option<String>,
        buffer_size: u32,
        volume: u32,
    ) {
        std::thread::Builder::new()
            .name("chiaki-ui-media-audio".into())
            .spawn(move || {
                let mut opus = OpusAudioDecoder::new();
                let mut audio_out: Option<AudioOutput> = None;
                loop {
                    let cmd = match rx.recv() {
                        Ok(cmd) => cmd,
                        Err(_) => break, // Session-Teardown (Sender weg).
                    };
                    match cmd {
                        AudioStreamCmd::Header(header) => {
                            if let Err(err) = opus.set_header(header) {
                                tracing::error!("OpusDecoder init failed: {err:?}");
                                continue;
                            }
                            match AudioOutput::new(
                                device.as_deref(),
                                u32::from(header.rate),
                                u16::from(header.channels),
                                buffer_size,
                            ) {
                                Ok(out) => {
                                    out.set_volume(volume as f32 / 128.0);
                                    tracing::info!(
                                        "Audio output '{}' (buffer target {} bytes, volume {}/128)",
                                        out.device_name(),
                                        buffer_size,
                                        volume
                                    );
                                    audio_out = Some(out);
                                }
                                Err(err) => {
                                    tracing::error!("AudioOutput init failed: {err:?}")
                                }
                            }
                        }
                        AudioStreamCmd::Packet(packet) => {
                            // Dekodieren (leeres Paket = Concealment), dann pushen.
                            if let Ok(pcm) = opus.decode_frame(&packet) {
                                if let Some(out) = &audio_out {
                                    out.push(pcm);
                                    // Extra: el volumen del juego, para que los momentos
                                    // automáticos descarten lo que el micro oye de los parlantes.
                                    chiaki_plus::reacciones::oir_juego_i16(pcm);
                                    telemetry
                                        .audio_fill_ms_x10
                                        .store((out.current_buffer_fill_ms() * 10.0) as u32, Ordering::Relaxed);
                                    telemetry
                                        .audio_underflows
                                        .store(out.underflows(), Ordering::Relaxed);
                                    telemetry
                                        .audio_pushed
                                        .store(out.pushed_samples(), Ordering::Relaxed);
                                    telemetry
                                        .audio_pulled
                                        .store(out.pulled_samples(), Ordering::Relaxed);
                                    telemetry
                                        .audio_clears
                                        .store(out.clears(), Ordering::Relaxed);
                                    telemetry
                                        .audio_dropped
                                        .store(out.dropped_samples(), Ordering::Relaxed);
                                }
                            }
                        }
                    }
                }
            })
            .expect("failed to spawn audio thread");
    }
    use chiaki_media::cuda_d3d11::CudaD3d11Interop;
    use chiaki_media::d3d11_copy::D3d11Nv12Downloader;
    use chiaki_media::decoder::{DecodedFrame, DecoderOpts, FrameMemory, HwBackend};
    use chiaki_media::opus::OpusAudioDecoder;
    use chiaki_media::vsr::FrameBuf;
    use chiaki_media::{AudioInput, AudioOutput, Decoder, VsrUpscaler};
    use chiaki_render::nv12::NV12Frame;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::Receiver;
    use std::time::Duration;

    pub(super) fn run(
        mut settings: MediaSettings,
        rx: Receiver<MediaCmd>,
        session: ActiveSession,
        feedback: Option<FeedbackSink>,
    ) {
        // --- Decoder (Video) ---
        // GPU-Pfad: raw HW-Output (kein Transfer in Systemspeicher) mit der
        // passenden Backend-Wahl; D3D11VA dekodiert auf DEMSELBEN Device wie
        // der Sink (+1-Referenzen — FFmpeg releast Device/Context im Decoder-
        // Drop). Schlägt VSR im CudaVsrInterop-Modus fehl, wird der Decoder
        // einmalig ohne raw-Output neu gebaut (CPU-Fallback, siehe unten).
        let gpu = settings.gpu.clone();
        let make_decoder = |raw: bool| {
            let (backend, opts) = match &gpu {
                Some(gpu) => match gpu.kind {
                    GpuPathKind::CudaVsrInterop => (
                        HwBackend::Cuda,
                        DecoderOpts {
                            raw_hw_output: raw,
                            ..Default::default()
                        },
                    ),
                    GpuPathKind::D3d11Copy => (
                        HwBackend::D3D11Va,
                        DecoderOpts {
                            raw_hw_output: raw,
                            d3d11_device: gpu.sink.d3d11_device_addref(),
                            d3d11_device_context: gpu.sink.d3d11_context_addref(),
                        },
                    ),
                },
                None => (settings.hw_backend, DecoderOpts::default()),
            };
            Decoder::new_opts(settings.codec, backend, settings.max_fps, opts)
        };
        let mut decoder_raw = gpu.is_some();
        let mut decoder = match make_decoder(decoder_raw) {
            Ok(d) => {
                let name = match d.used_hw_backend() {
                    Some(b) => format!("{b:?}"),
                    None => "Software".into(),
                };
                tracing::info!("Media thread: decoder ready ({name}, raw={decoder_raw})");
                *session
                    .telemetry
                    .decoder_backend
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(name);
                Some(d)
            }
            Err(err) => {
                // Raw-Pfad nicht möglich (z. B. D3D11VA fehlt) → CPU-Fallback.
                if gpu.is_some() {
                    tracing::warn!(
                        "Decoder init failed ({err:?}) — retrying without raw output"
                    );
                    decoder_raw = false;
                    match make_decoder(false) {
                        Ok(d) => {
                            let name = match d.used_hw_backend() {
                                Some(b) => format!("{b:?}"),
                                None => "Software".into(),
                            };
                            tracing::info!("Media thread: decoder ready ({name}, raw=false)");
                            *session
                                .telemetry
                                .decoder_backend
                                .lock()
                                .unwrap_or_else(|e| e.into_inner()) = Some(name);
                            Some(d)
                        }
                        Err(err) => {
                            tracing::error!(
                                "Decoder init failed ({err:?}) — video disabled"
                            );
                            *session
                                .telemetry
                                .decoder_backend
                                .lock()
                                .unwrap_or_else(|e| e.into_inner()) =
                                Some("no decoder".into());
                            None
                        }
                    }
                } else {
                    tracing::error!("Decoder init failed ({err:?}) — video disabled");
                    *session
                        .telemetry
                        .decoder_backend
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = Some("no decoder".into());
                    None
                }
            }
        };

        // --- VSR (init passiert beim ersten Frame, C++: init(firstFrame)) ---
        let mut vsr = if settings.nv_vsr {
            Some(VsrUpscaler::new(settings.nv_vsr_sdk_path.clone()))
        } else {
            None
        };
        let mut vsr_inited = false;
        let mut vsr_buf = FrameBuf::new();
        // SDK-D3D11-Interop-Brücke (nur GpuPathKind::CudaVsrInterop), wird
        // zusammen mit VSR beim ersten Frame aufgebaut.
        let mut interop: Option<CudaD3d11Interop> = None;
        let mut t = MediaTimings::default();
        let mut prev_presented: u64 = 0;
        let mut prev_generated: u64 = 0;
        let mut prev_dropped: u64 = 0;
        let mut prev_slot_dropped: u64 = 0;
        // FRAME-TIME im GPU-Pfad: EMA der Wall-Clock-Zeit je angezeigtem
        // Frame (gesamter Media-Durchlauf, siehe unten) → Telemetrie → HUD.
        let mut media_frame_ema_us: u64 = 0;
        // Audio-Bilanz im Perioden-Log (HANDOFF P1): pushed vs. pulled.
        let mut prev_audio_pushed: u64 = 0;
        let mut prev_audio_pulled: u64 = 0;
        let mut prev_audio_clears: u64 = 0;

        // --- Haptics/Mic ---
        // (Audio läuft seit dem 12.09.-Fix im dedizierten Audio-Thread —
        // siehe spawn_audio_thread; Grund: Kamera-/VSR-Last stauchte die
        // Audio-Zuleitung im Media-Loop zu Bündeln → Latenz-Guard-Schnitte.)
        let mut haptics: Option<HapticsPlayer> = None;
        let mut mic: Option<AudioInput> = None;

        // --- Virtual-Cam-Feed (HANDOFF §8, User-Vorgabe: Kamera MIT VSR) ---
        // Media-Thread besitzt die Kamera (Drop = Mapping frei). Die Kamera
        // bekommt das jeweils schärfste Bild: CudaVsrInterop → VSR-Output
        // (RGBA→NV12 auf der GPU + Download), D3D11VA → Staging-Textur,
        // CPU → der (ggf. per CPU-VSR) skalierte Frame. Fehler werden
        // einmalig geloggt, der Feed läuft mit dem nächsten Frame weiter.
        let mut cam = settings.virtualcam.take();
        let mut cam_d3d11: Option<D3d11Nv12Downloader> = None;
        let mut cam_gpu_buf: Vec<u8> = Vec::new();
        let mut cam_gpu_buf_uv: Vec<u8> = Vec::new();
        let mut cam_vsr_buf: Vec<u8> = Vec::new();
        let mut cam_gpu_error_logged = false;
        // Extra: Xbox — tras un cuadro que el decodificador marcó como dañado, los que siguen
        // arrastran el daño hasta el próximo cuadro clave (ver `chiaki_xbox::recuperar`).
        let mut espera_clave = chiaki_xbox::recuperar::EsperaClave::default();

        loop {
            match rx.recv_timeout(Duration::from_millis(5)) {
                Ok(MediaCmd::Connected) => {
                    // Haptics-Ausgabe (C++: InitHaptics/ConnectHaptics).
                    if haptics.is_none() {
                        match HapticsPlayer::open() {
                            Ok(player) => {
                                tracing::info!("Haptics output: {}", player.device_name());
                                *session
                                    .telemetry
                                    .haptics_mode
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner()) =
                                    "DualSense haptics".into();
                                haptics = Some(player);
                            }
                            Err(_) => {
                                // Rumble-Fallback (settings rumble_haptics_intensity).
                                let fallback = settings.rumble_haptics_intensity
                                    != chiaki_settings::settings::RumbleHapticsIntensity::Off;
                                *session
                                    .telemetry
                                    .haptics_mode
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner()) =
                                    if fallback { "Rumble fallback" } else { "off" }.into();
                            }
                        }
                    }
                    // Mic-Start wie im C++: start_mic_unmuted → verbinden.
                    if settings.start_mic_unmuted {
                        start_mic(&settings, &session, &mut mic, false);
                    }
                }
                Ok(MediaCmd::MicUnmuted(unmuted)) => {
                    if unmuted {
                        start_mic(&settings, &session, &mut mic, true);
                    } else if let Some(input) = &mic {
                        input.set_muted(true);
                    }
                }
                // Wake-only (VideoSlot hat Zuwachs) — die Video-Verarbeitung
                // läuft unten bei jedem Durchlauf.
                Ok(MediaCmd::Video) => {}
                Ok(MediaCmd::Haptics(data)) => {
                    if let Some(player) = &haptics {
                        // C++: haptic_override skaliert die Amplituden des
                        // Audio-Haptics-Pfads (außerhalb 0.99..1.01).
                        let scaled = if settings.haptic_override > 0.99
                            && settings.haptic_override < 1.01
                        {
                            data
                        } else {
                            scale_haptics(&data, settings.haptic_override)
                        };
                        if let Err(err) = player.push_haptics_frame(&scaled) {
                            tracing::warn!("Haptics frame dropped: {err}");
                        }
                    } else if settings.rumble_haptics_intensity
                        != chiaki_settings::settings::RumbleHapticsIntensity::Off
                    {
                        // C++ PushHapticsFrame-Rumble-Fallback.
                        if let Some((left, right)) =
                            haptics_rumble_fallback(&data, settings.rumble_haptics_intensity)
                        {
                            if let Some(feedback) = &feedback {
                                // 16-bit → 8-bit (chiaki_input-Rumble-Skala).
                                feedback(FeedbackCmd::Rumble {
                                    left: (left >> 8) as u8,
                                    right: (right >> 8) as u8,
                                });
                            }
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }

            // --- Video: ALLE queued Frames in FIFO-Reihenfolge dekodieren ---
            // (C: video_sample_cb dekodiert jeden Frame; H.265-Referenzkette
            // bricht sonst → Bildzerreißen bei Bewegung). Angezeigt wird nur
            // der NEUESTE Frame. GPU-Pfad: RAW-Frames bleiben auf der GPU
            // (Device-Pointer/Textur gelten bis zum nächsten Decode — VSR/
            // Interop/Copy laufen EINMAL auf dem neuesten), CPU-Frames werden
            // wie bisher nach NV12 kopiert (VSR dann per process_frame_nv12).
            {
                enum Latest {
                    Cpu(NV12Frame, f64, f64, i32, bool),
                    Raw(DecodedFrame),
                }
                let mut latest: Option<Latest> = None;
                let mut rebuild_decoder_cpu = false;
                // Wall-Clock je angezeigtem Frame (alle queued Samples +
                // VSR + Übergabe) — die FRAME-TIME im GPU-Pfad.
                let pass_t0 = std::time::Instant::now();
                let frames_before = t.frames;
                while let Some(sample) = session.shared_video_slot().pop() {
                    let Some(decoder) = decoder.as_mut() else { break };
                    let t0 = std::time::Instant::now();
                    let decoded = decoder.decode_sample(
                        &sample.data,
                        sample.frames_lost,
                        sample.frame_recovered,
                    );
                    t.decode_us += t0.elapsed().as_micros() as u64;
                    t.samples += 1;
                    match decoded {
                        Ok(Some(frame)) => {
                            // Extra: Xbox — cuadro dañado: queda la última imagen buena y se pide
                            // un cuadro clave (la PS5 tiene su propio camino: FEC y aviso de
                            // cuadros corruptos a la consola).
                            if (frame.damaged || espera_clave.esperando())
                                && session.shared.xbox_clave.lock().is_ok_and(|c| c.is_some())
                            {
                                use chiaki_xbox::recuperar::{Paso, ESPERA_MAXIMA};
                                match espera_clave.cuadro(
                                    frame.damaged,
                                    frame.key,
                                    std::time::Instant::now(),
                                ) {
                                    Paso::Mostrar => {}
                                    Paso::Descartar => {
                                        session.request_idr();
                                        continue;
                                    }
                                    Paso::Recuperado { espera, descartados } => tracing::info!(
                                        "Xbox: clean key frame {} ms after a damaged frame \
                                         ({descartados} frames hidden)",
                                        espera.as_millis()
                                    ),
                                    Paso::SinClave { descartados } => tracing::warn!(
                                        "Xbox: no key frame within {} ms of a damaged frame \
                                         ({descartados} frames hidden); showing frames again",
                                        ESPERA_MAXIMA.as_millis()
                                    ),
                                }
                            }
                            // --- Virtual-Cam-Feed (HANDOFF §8): D3D11VA-
                            // Frames (auf diesem Pfad läuft kein VSR) direkt
                            // aus der Staging-Textur holen. CPU-Frames werden
                            // NACH dem VSR-Schritt gefeedt (siehe unten),
                            // CUDA-Frames bekommen den VSR-Output (siehe
                            // Interop-Block) — die Kamera zeigt immer das
                            // schärfste verfügbare Bild (User-Vorgabe: VSR
                            // gehört an den Kamera-Output).
                            if let Some(feed) = cam.as_mut() {
                                if let FrameMemory::D3d11Texture {
                                    texture,
                                    subresource,
                                } = frame.memory
                                {
                                    if cam_d3d11.is_none() {
                                        cam_d3d11 = session.gpu.as_ref().and_then(|g| {
                                            let dev = g.d3d11_device_addref();
                                            let ctx = g.d3d11_context_addref();
                                            match D3d11Nv12Downloader::new(
                                                dev,
                                                ctx,
                                                frame.width,
                                                frame.height,
                                            ) {
                                                Ok(downloader) => Some(downloader),
                                                Err(err) => {
                                                    // +1-Referenzen (Sink-
                                                    // AddRef) wieder freigeben.
                                                    #[cfg(windows)]
                                                    unsafe {
                                                        drop(
                                                            windows::Win32::Graphics::Direct3D11::ID3D11Device::from_raw(
                                                                dev as *mut _,
                                                            ),
                                                        );
                                                        drop(
                                                            windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext::from_raw(
                                                                ctx as *mut _,
                                                            ),
                                                        );
                                                    }
                                                    cam_gpu_error_logged = true;
                                                    tracing::warn!(
                                                        "Camera feed: D3D11 download not possible ({err})"
                                                    );
                                                    None
                                                }
                                            }
                                        });
                                    }
                                    if let Some(downloader) = cam_d3d11.as_mut() {
                                        // SAFETY: Textur stammt aus dem
                                        // Decoder (Sink-Device, Surface bis
                                        // zum nächsten Decode gültig); das
                                        // Device läuft mit MT-Protect (Sink).
                                        let r = unsafe {
                                            downloader.download(
                                                texture,
                                                subresource,
                                                &mut cam_gpu_buf,
                                                &mut cam_gpu_buf_uv,
                                            )
                                        };
                                        match r {
                                            Ok(()) => {
                                                let w = frame.width as usize;
                                                feed.push_nv12(
                                                    frame.width,
                                                    frame.height,
                                                    &cam_gpu_buf,
                                                    w,
                                                    &cam_gpu_buf_uv,
                                                    w,
                                                );
                                            }
                                            Err(err) if !cam_gpu_error_logged => {
                                                cam_gpu_error_logged = true;
                                                tracing::warn!(
                                                    "Camera feed: D3D11 download failed ({err})"
                                                );
                                            }
                                            Err(_) => {}
                                        }
                                    }
                                    session
                                        .telemetry
                                        .cam_frames
                                        .store(feed.frames_sent(), Ordering::Relaxed);
                                    session
                                        .telemetry
                                        .cam_errors
                                        .store(feed.errors(), Ordering::Relaxed);
                                }
                            }
                            // VSR einmalig mit dem ersten Frame initialisieren
                            // (C++: init(firstFrame, scalePct), CUDA-Kontext
                            // aus dem Decoder) + im Interop-Modus die SDK-
                            // Brücke zur Sink-RGBA-Textur.
                            if let (Some(up), false) = (&mut vsr, vsr_inited) {
                                let ctx =
                                    decoder.cuda_context().unwrap_or(std::ptr::null_mut());
                                let stream =
                                    decoder.cuda_stream().unwrap_or(std::ptr::null_mut());
                                vsr_inited = up.init(
                                    &frame,
                                    ctx,
                                    stream,
                                    settings.nv_vsr_scale,
                                    settings.nv_vsr_quality,
                                );
                                session
                                    .telemetry
                                    .vsr_active
                                    .store(up.is_active(), Ordering::Relaxed);
                                *session
                                    .telemetry
                                    .vsr_error
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner()) =
                                    up.last_error().map(str::to_string);
                                if let Some(ms) = up.engine_load_ms() {
                                    tracing::info!("VSR: engine loaded in {ms} ms");
                                }
                                if let Some(gpu) = &gpu {
                                    if gpu.kind == GpuPathKind::CudaVsrInterop {
                                        if vsr_inited {
                                            if let Some((w, h, pitch)) = up.gpu_rgba_dims() {
                                                tracing::info!(
                                                    "VSR GPU RGBA output dims: {}x{} (pitch {})",
                                                    w, h, pitch
                                                );
                                            }
                                            match CudaD3d11Interop::new(
                                                ctx,
                                                stream,
                                                gpu.sink.rgba_texture(),
                                            ) {
                                                Ok(i) => interop = Some(i),
                                                Err(err) => tracing::error!(
                                                    "CUDA-D3D11 interop failed: {err}"
                                                ),
                                            }
                                        } else if decoder_raw {
                                            // VSR nicht aktiv (kein SDK?) — im
                                            // Raw-Modus gäbe es keine darstell-
                                            // baren Frames: Decoder einmalig auf
                                            // CPU-Transfer-Pfad umgebaut (Frames
                                            // laufen dann als submit_cpu weiter).
                                            tracing::warn!(
                                                "VSR not active ({:?}) — switching decoder to CPU transfer path",
                                                up.last_error().unwrap_or("?")
                                            );
                                            rebuild_decoder_cpu = true;
                                        }
                                    }
                                }
                            }
                            if rebuild_decoder_cpu {
                                break; // Decoder-Wechsel außerhalb der Schleife.
                            }
                            if frame.memory == FrameMemory::Cpu {
                                let t1 = std::time::Instant::now();
                                let nv12_res = nv12_from_planes(&frame);
                                t.nv12_copy_us += t1.elapsed().as_micros() as u64;
                                match nv12_res {
                                    Ok(nv12) => {
                                        latest = Some(Latest::Cpu(
                                            nv12,
                                            frame.pts,
                                            frame.duration,
                                            frame.frames_lost,
                                            frame.recovered,
                                        ));
                                    }
                                    Err(err) => {
                                        tracing::error!("NV12 copy failed: {err:?}")
                                    }
                                }
                            } else if frame.memory == FrameMemory::CudaDevice
                                && vsr_inited
                                && interop.is_some()
                            {
                                // VSR-Interop: **JEDEN** decodierten Frame sofort
                                // auf die Sink-Textur schreiben. Die Raw-Pointer
                                // gelten nur bis zum nächsten Decode — ein
                                // Latest-Merge würde bei Burst-Ankunft (2–3
                                // Frames in einem Durchlauf) Zwischenframes
                                // verwerfen und die Anzeige-FPS unter die
                                // Quellrate (~60) drücken. VSR+Interop sind pro
                                // Frame ~2,3 ms und laufen hier in-Reihe.
                                if let (Some(up), Some(inter), Some(gpu)) = (
                                    vsr.as_mut(),
                                    interop.as_mut(),
                                    session.gpu.as_ref(),
                                ) {
                                    let t2 = std::time::Instant::now();
                                    let ok = up.process_frame_gpu(
                                        frame.planes[0].as_ptr() as *const std::os::raw::c_void,
                                        frame.planes[0].stride,
                                        frame.planes[1].as_ptr() as *const std::os::raw::c_void,
                                        frame.planes[1].stride,
                                        frame.width,
                                        frame.height,
                                        frame.pts,
                                        frame.duration,
                                        frame.frames_lost,
                                        frame.recovered,
                                    );
                                    t.vsr_us += t2.elapsed().as_micros() as u64;
                                    if ok {
                                        if let Some(src_img) = up.gpu_rgba_image() {
                                            let guard = gpu.interop_lock();
                                            // SAFETY: src_img ist das SDK-GPU-Image
                                            // (Decoder-Kontext, synchronisiert);
                                            // D3D11 nutzt die Textur nicht
                                            // (interop_lock gehalten).
                                            let r = unsafe { inter.write_from(src_img) };
                                            drop(guard);
                                            if r.is_ok() {
                                                gpu.submit_rgba_ready();
                                                t.frames += 1;
                                            } else {
                                                tracing::warn!(
                                                    "Interop write failed: {:?}",
                                                    r.err()
                                                );
                                            }
                                        }
                                    }
                                    // Virtual-Cam-Feed: die Kamera bekommt
                                    // den VSR-OUTPUT (RGBA→NV12 auf der GPU
                                    // + Download) — die VSR-Schärfe geht an
                                    // Discord/OBS (User-Vorgabe, HANDOFF §8).
                                    if let Some(feed) = cam.as_mut() {
                                        match up.download_output_nv12_cpu(&mut cam_vsr_buf) {
                                            Ok((w, h, pitch)) => {
                                                if pitch == w as usize {
                                                    feed.push_nv12_packed(
                                                        w,
                                                        h,
                                                        &cam_vsr_buf
                                                            [..w as usize * h as usize * 3 / 2],
                                                    );
                                                } else {
                                                    feed.push_nv12(
                                                        w,
                                                        h,
                                                        &cam_vsr_buf[..pitch * h as usize],
                                                        pitch,
                                                        &cam_vsr_buf[pitch * h as usize..],
                                                        pitch,
                                                    );
                                                }
                                                session.telemetry.cam_frames.store(
                                                    feed.frames_sent(),
                                                    Ordering::Relaxed,
                                                );
                                                session.telemetry.cam_errors.store(
                                                    feed.errors(),
                                                    Ordering::Relaxed,
                                                );
                                            }
                                            Err(err) if !cam_gpu_error_logged => {
                                                cam_gpu_error_logged = true;
                                                tracing::warn!(
                                                    "Camera feed: VSR output download failed ({err})"
                                                );
                                            }
                                            Err(_) => {}
                                        }
                                    }
                                }
                            } else {
                                // D3D11Texture (Surface gilt bis zum nächsten
                                // Decode, Kopie im Render-Thread) und
                                // CudaDevice OHNE Interop: Latest-Merge.
                                latest = Some(Latest::Raw(frame));
                            }
                        }
                        Ok(None) => {} // vor dem ersten IDR noch kein Frame
                        Err(err) => tracing::warn!("Decode error: {err:?}"),
                    }
                }
                if rebuild_decoder_cpu {
                    decoder_raw = false;
                    vsr_inited = false;
                    decoder = make_decoder(false).ok();
                    if decoder.is_none() {
                        tracing::error!("Switching decoder to CPU path failed");
                    }
                    continue;
                }
                let gpu_handle = session.gpu.clone();
                let gpu_active = gpu_handle.as_ref().is_some_and(|g| !g.is_lost());
                // CudaDevice+VSR-Frames wurden schon IN der Decode-Schleife
                // angezeigt (per Frame) — `latest` enthält nur noch
                // D3D11Texture/CPU-Frames und darf None sein.
                if let Some(latest) = latest {
                    match latest {
                    Latest::Raw(frame) => {
                        // GPU-Pfad: VSR→Interop (CUDA) oder Device-interne
                        // Kopie (D3D11VA). Ein RAW-Frame OHNE GPU-Pfad (nur
                        // nach Sink-Verlust möglich) ist CPU-seitig nicht
                        // darstellbar und wird übersprungen.
                        let mut presented_gpu = false;
                        if vsr_inited && interop.is_some() {
                            let t2 = std::time::Instant::now();
                            let ok = vsr.as_mut().is_some_and(|up| {
                                up.process_frame_gpu(
                                    frame.planes[0].as_ptr() as *const std::os::raw::c_void,
                                    frame.planes[0].stride,
                                    frame.planes[1].as_ptr() as *const std::os::raw::c_void,
                                    frame.planes[1].stride,
                                    frame.width,
                                    frame.height,
                                    frame.pts,
                                    frame.duration,
                                    frame.frames_lost,
                                    frame.recovered,
                                )
                            });
                            t.vsr_us += t2.elapsed().as_micros() as u64;
                            if ok {
                                if let (Some(up), Some(inter), Some(gpu)) = (
                                    vsr.as_ref(),
                                    interop.as_mut(),
                                    gpu_handle.as_ref(),
                                ) {
                                    if let Some(src_img) = up.gpu_rgba_image() {
                                        let guard = gpu.interop_lock();
                                        // SAFETY: src_img ist das SDK-GPU-Image
                                        // (Decoder-Kontext, synchronisiert);
                                        // D3D11 nutzt die Textur nicht
                                        // (interop_lock gehalten).
                                        let r = unsafe { inter.write_from(src_img) };
                                        drop(guard);
                                        if r.is_ok() {
                                            gpu.submit_rgba_ready();
                                            presented_gpu = true;
                                        } else {
                                            tracing::warn!(
                                                "Interop write failed: {:?}",
                                                r.err()
                                            );
                                        }
                                    }
                                }
                            }
                        } else if let FrameMemory::D3d11Texture {
                            texture,
                            subresource,
                        } = frame.memory
                        {
                            if let Some(gpu) = gpu_handle.as_ref() {
                                // SAFETY: Textur stammt aus dem Decoder
                                // (gleiches Device wie der Sink); die Kopie im
                                // Render-Thread läuft in Einreihenfolge vor
                                // jeder späteren Decode-Nutzung derselben
                                // Surface (DecodedFrame-Vertrag).
                                // Extra: con el tamaño real (sin las filas de relleno de la
                                // superficie: HEVC 1080p llega en 1920×1152).
                                unsafe {
                                    gpu.submit_d3d11_tam(texture, subresource, frame.width, frame.height)
                                };
                                presented_gpu = true;
                            }
                        }
                        _ = presented_gpu;
                        t.frames += 1;
                    }
                    Latest::Cpu(nv12, pts, duration, frames_lost, recovered) => {
                        // VSR-CPU-Pfad nur OHNE GPU-Sink (mit Sink läuft VSR
                        // als Interop; Cpu-Frames im Sink-Modus sind Software-
                        // Fallback und werden direkt hochgeladen).
                        let vsr_used = if vsr_inited && gpu_handle.is_none() {
                            let t2 = std::time::Instant::now();
                            let used = vsr.as_mut().is_some_and(|up| {
                                up.process_frame_nv12(
                                    &nv12.y_plane(),
                                    &nv12.uv_plane(),
                                    nv12.y_stride,
                                    nv12.uv_stride,
                                    nv12.width,
                                    nv12.height,
                                    pts,
                                    duration,
                                    frames_lost,
                                    recovered,
                                    &mut vsr_buf,
                                )
                            });
                            t.vsr_us += t2.elapsed().as_micros() as u64;
                            used
                        } else {
                            false
                        };
                        let out = if vsr_used {
                            // Zero-Copy: der VSR-Output ist bereits NV12-
                            // layoutet (Y@0 + UV@pitch*h, contiguous) — Buffer
                            // ÜBERNEHMEN statt 12 MB zu kopieren.
                            let t3 = std::time::Instant::now();
                            let moved = NV12Frame::from_parts(
                                vsr_buf.width(),
                                vsr_buf.height(),
                                vsr_buf.pitch(),
                                vsr_buf.pitch(),
                                vsr_buf.clone().into_data(),
                            );
                            t.out_copy_us += t3.elapsed().as_micros() as u64;
                            match moved {
                                Ok(out) => out,
                                Err(err) => {
                                    tracing::error!(
                                        "Taking over VSR output failed: {err:?}"
                                    );
                                    nv12
                                }
                            }
                        } else {
                            nv12
                        };
                        t.frames += 1;
                        // Virtual-Cam-Feed: der POST-VSR-Frame (bzw. der
                        // dekodierte Frame selbst, wenn VSR aus ist) — der
                        // neueste je Durchlauf (Merge nimmt bei Burst den
                        // neuesten; Steady-State 60 fps bleibt 1:1).
                        if let Some(feed) = cam.as_mut() {
                            feed.push_nv12(
                                out.width,
                                out.height,
                                out.y_plane(),
                                out.y_stride,
                                out.uv_plane(),
                                out.uv_stride,
                            );
                            session
                                .telemetry
                                .cam_frames
                                .store(feed.frames_sent(), Ordering::Relaxed);
                            session
                                .telemetry
                                .cam_errors
                                .store(feed.errors(), Ordering::Relaxed);
                        }
                        // GPU-Sink aktiv → Upload-Pfad; sonst klassischer
                        // Presenter (GPUI-Atlas; Fallback nach Device-Lost).
                        match gpu_handle.as_ref() {
                            Some(gpu) if gpu_active => gpu.submit_cpu(out),
                            _ => session.presenter.set_frame(out),
                        }
                    }
                    }
                }
                if t.frames > frames_before {
                    let pass_us = pass_t0.elapsed().as_micros() as u64;
                    media_frame_ema_us = if media_frame_ema_us == 0 {
                        pass_us
                    } else {
                        media_frame_ema_us * 9 / 10 + pass_us / 10
                    };
                    session
                        .telemetry
                        .media_frame_us
                        .store(media_frame_ema_us.min(u32::MAX as u64) as u32, Ordering::Relaxed);
                }
                // Extra: solo cuando este pase sumó el fotograma 300, 600…; con 0 fotogramas
                // (antes del primer cuadro clave) se cumplía en cada pase y llenaba el log.
                if t.frames > frames_before && t.frames % 300 == 0 {
                    let n = t.frames.max(1) as f64;
                    let snap = session.presenter.stats();
                    let slot_dropped = session.shared_video_slot().dropped();
                    let sink_line = gpu_handle.as_ref().map(|g| {
                        let s = g.stats_values();
                        format!(
                            " | Sink: presented {}, uploads {}, d3d11-copies {}, rgba {}, drops {}, too-fast {}, dt-ema {} µs, dt {}..{} µs, jitter-ema {} µs, submit-to-present ema {} µs max {} µs",
                            s.frames_presented,
                            s.cpu_uploads,
                            s.d3d11_copies,
                            s.rgba_presents,
                            s.frames_dropped,
                            s.present_too_fast,
                            s.present_dt_ema_us,
                            s.present_dt_min_us,
                            s.present_dt_max_us,
                            s.present_jitter_ema_us,
                            s.submit_to_present_ema_us,
                            s.submit_to_present_max_us,
                        )
                    });
                    // Audio-Bilanz (HANDOFF P1): pushed vs. pulled je Fenster.
                    // pushed > pulled dauerhaft = Überproduktion; pulled im
                    // Rückstand mit Clears = Konsum-Stalls (Gerät/Treiber).
                    // Zähler kommen aus der Telemetrie (Audio-Thread spiegelt
                    // sie nach jedem Push — der Ring lebt nicht mehr auf
                    // diesem Thread).
                    let audio_line = {
                        let pushed = session.telemetry.audio_pushed.load(Ordering::Relaxed);
                        let pulled = session.telemetry.audio_pulled.load(Ordering::Relaxed);
                        let clears = session.telemetry.audio_clears.load(Ordering::Relaxed);
                        let fill = session.telemetry.audio_fill_ms_x10.load(Ordering::Relaxed);
                        format!(
                            " | Audio: fill {:.1} ms, push Δ+{}, pull Δ+{} ({} Samples), clears Δ{}, underflows {}, dropped {}",
                            fill as f32 / 10.0,
                            pushed.saturating_sub(prev_audio_pushed),
                            pulled.saturating_sub(prev_audio_pulled),
                            pulled.saturating_sub(prev_audio_pulled) / 2,
                            clears.saturating_sub(prev_audio_clears),
                            session.telemetry.audio_underflows.load(Ordering::Relaxed),
                            session.telemetry.audio_dropped.load(Ordering::Relaxed),
                        )
                    };
                    // Virtual-Cam-Feed: kumulative Zähler + Format.
                    let cam_line = cam.as_ref().map(|f| {
                        format!(
                            " | Camera: sent {}, errors {}, {}x{}",
                            f.frames_sent(),
                            f.errors(),
                            f.dims().0,
                            f.dims().1,
                        )
                    });
                    tracing::info!(
                        "Media pipeline (avg over {} frames, {} samples): decode {:.2} ms, nv12-copy {:.2} ms, vsr {:.2} ms, out-take {:.2} ms — total {:.2} ms/frame (budget 16.7), pass-ema {:.2} ms | Presenter Δ: gen {}, presented {}, UI drops {}, slot drops {}{}{}{}",
                        t.frames, t.samples,
                        t.decode_us as f64 / n / 1000.0,
                        t.nv12_copy_us as f64 / n / 1000.0,
                        t.vsr_us as f64 / n / 1000.0,
                        t.out_copy_us as f64 / n / 1000.0,
                        (t.decode_us + t.nv12_copy_us + t.vsr_us + t.out_copy_us) as f64 / n / 1000.0,
                        media_frame_ema_us as f64 / 1000.0,
                        snap.frames_generated.saturating_sub(prev_generated),
                        snap.frames_presented.saturating_sub(prev_presented),
                        snap.frames_dropped.saturating_sub(prev_dropped),
                        slot_dropped.saturating_sub(prev_slot_dropped),
                        sink_line.unwrap_or_default(),
                        audio_line,
                        cam_line.unwrap_or_default(),
                    );
                    prev_presented = snap.frames_presented;
                    prev_generated = snap.frames_generated;
                    prev_dropped = snap.frames_dropped;
                    prev_slot_dropped = slot_dropped;
                    prev_audio_pushed = session.telemetry.audio_pushed.load(Ordering::Relaxed);
                    prev_audio_pulled = session.telemetry.audio_pulled.load(Ordering::Relaxed);
                    prev_audio_clears = session.telemetry.audio_clears.load(Ordering::Relaxed);
                }
            }
        }

        // --- Aufräumen auf DEMSELBEN Thread (!Send-Verträge) ---
        // Kamera zuerst schließen (Queue STOPPING + Mapping frei — Konsumenten
        // sehen danach kein Bild mehr), dann Audio/Haptics/Decoder.
        if let Some(feed) = cam.take() {
            tracing::info!(
                "Virtual camera closing: {} frames sent, {} errors",
                feed.frames_sent(),
                feed.errors()
            );
            drop(feed);
        }
        drop(mic); // AudioInput: Drain-Join + Capture-Stop
        // AudioOutput: lebt auf dem dedizierten Audio-Thread und wird dort
        // mit dem Kanal-Ende gestoppt (cpal-Cleanup auf demselben Thread).
        if let Some(player) = haptics {
            player.close(); // waveOut sauber schließen
        }
        drop(decoder);
        tracing::info!("Media thread ended");
    }

    /// Mic aufbauen (C++ ToggleMute-Pfad: connect + AudioInput un/stumm).
    fn start_mic(
        settings: &MediaSettings,
        session: &ActiveSession,
        mic: &mut Option<AudioInput>,
        ensure_connected: bool,
    ) {
        if ensure_connected {
            if let Err(err) = session.connect_microphone_internal() {
                tracing::warn!("connect_microphone failed: {err:?}");
                return;
            }
        }
        if mic.is_none() {
            let session_for_frames = session.clone();
            match AudioInput::new(
                settings.audio_in_device.as_deref(),
                settings.audio_buffer_size,
                false, // start_muted=false — das Verstummen macht der Ctrl-Toggle
                move |packet: &[u8]| {
                    // 40-Byte-Opus-Frames → Session (AudioSender/Takion).
                    let _ = session_for_frames.send_mic_data(packet);
                },
            ) {
                Ok(input) => {
                    tracing::info!("Microphone '{}' opened", input.device_name());
                    *mic = Some(input);
                }
                Err(err) => tracing::error!(
                    "Microphone initialization failed, leaving microphone muted ({err:?})"
                ),
            }
        }
        if let Some(input) = mic {
            input.set_muted(false);
        }
    }

    /// Skaliert Haptics-S16-Samples mit `haptic_override`
    /// (C++ streamsession.cpp: adjusted = amplitude * haptic_override).
    fn scale_haptics(data: &[u8], override_factor: f32) -> Vec<u8> {
        let mut out = data.to_vec();
        for chunk in out.chunks_exact_mut(2) {
            let s = i16::from_le_bytes([chunk[0], chunk[1]]);
            let scaled = (f32::from(s) * override_factor).clamp(-32768.0, 32767.0) as i16;
            chunk.copy_from_slice(&scaled.to_le_bytes());
        }
        out
    }

    /// Kopiert die echten `DecodedFrame`-Planes in einen besitzenden
    /// [`NV12Frame`] (zeilenweise — die Quell-Planes haben NVDEC-Strides und
    /// liegen im FFmpeg-Frame-Pool, der nur bis zum nächsten decode gültig
    /// ist; siehe chiaki-media/decoder.rs Lifetime-Vertrag).
    fn nv12_from_planes(frame: &DecodedFrame) -> ChiakiResult<NV12Frame> {
        let (w, h) = (frame.width, frame.height);
        let y_stride = frame.planes[0].stride;
        let uv_stride = frame.planes[1].stride;
        let mut out = NV12Frame::with_strides(w, h, y_stride, uv_stride)
            .map_err(|_| chiaki_core::ChiakiError::InvalidData)?;
        let y_len = y_stride * h as usize;
        let uv_len = uv_stride * h as usize / 2;
        // SAFETY: Die Plane-Pointer zeigen in den FFmpeg-Frame-Pool bzw. den
        // sws-Zielbuffer des Decoders und sind für `stride * Zeilen` Bytes
        // lesbar (Lifetime-Vertrag: gültig bis zum nächsten decode — wir
        // kopieren synchron im selben Aufruf).
        unsafe {
            let y_src = std::slice::from_raw_parts(frame.planes[0].as_ptr(), y_len);
            let uv_src = std::slice::from_raw_parts(frame.planes[1].as_ptr(), uv_len);
            out.data[..y_len].copy_from_slice(y_src);
            out.data[y_len..].copy_from_slice(uv_src);
        }
        Ok(out)
    }

    /// [`chiaki_media::vsr::FrameBuf`] (kontiguierliches NV12,
    /// `aligned_height == height`) → besitzender [`NV12Frame`].
    #[cfg_attr(not(windows), allow(dead_code))]
    fn nv12_from_contiguous(w: u32, h: u32, pitch: usize, buf: &FrameBuf) -> ChiakiResult<NV12Frame> {
        let mut out = NV12Frame::with_strides(w, h, pitch, pitch)
            .map_err(|_| chiaki_core::ChiakiError::InvalidData)?;
        let (y_len, uv_len) = (pitch * h as usize, pitch * h as usize / 2);
        out.data[..y_len].copy_from_slice(buf.y());
        out.data[y_len..y_len + uv_len].copy_from_slice(buf.uv());
        Ok(out)
    }
}

// ---------------------------------------------------------------------------
// Haptics-Rumble-Fallback (Port des C++ PushHapticsFrame-Zweigs, pure fn)
// ---------------------------------------------------------------------------

/// Port des Rumble-Fallbacks aus `StreamSession::PushHapticsFrame` (C++):
/// Mittelwert der |Amplituden|×2 je Kanal, Mindeststärke 100, Intensitäts-
/// Teiler (VeryWeak/5, Weak/2, Normal/1, Strong/×2, VeryStrong/×5), Minimum
/// 512 für Controller, die beim Rumble auf 9 Bits shiften.
/// Liefert `(left, right)` als 16-bit-Stärken oder `None` (unter Schwelle).
pub fn haptics_rumble_fallback(
    buf: &[u8],
    intensity: RumbleHapticsIntensity,
) -> Option<(u16, u16)> {
    // Extra: die Rechnung lebt in chiaki_input::rumble (auch vom Mando-Modus der
    // Capture-Ansicht genutzt).
    let (mul, div) = match intensity {
        RumbleHapticsIntensity::VeryWeak => (1, 5),
        RumbleHapticsIntensity::Weak => (1, 2),
        RumbleHapticsIntensity::Strong => (2, 1),
        RumbleHapticsIntensity::VeryStrong => (5, 1),
        _ => (1, 1),
    };
    chiaki_input::rumble::haptics_rumble(buf, mul, div)
}

/// Extra (chiaki-ng #913): la consola de `request` en la lista de discovery. Una registrada
/// se reconoce por su MAC (el `host-id` de discovery) y su tipo (PS4/PS5), no por su
/// dirección: al despertar del reposo puede recibir otra IP por DHCP. Las demás, por su
/// dirección. Si sale dos veces (la dirección vieja aún en la lista y la nueva), gana la que
/// está lista.
pub(crate) fn consola_en_discovery(
    hosts: Vec<DiscoveryHost>,
    request: &ConnectRequest,
) -> Option<DiscoveryHost> {
    let es_ella = |h: &DiscoveryHost| match &request.host_id {
        HostId::Registered { mac } => {
            h.is_ps5() == request.ps5
                && crate::pages::home::mac_from_host_id(h.host_id.as_deref().unwrap_or(""))
                    .as_ref()
                    == Some(mac)
        }
        _ => h.host_addr == request.host,
    };
    hosts
        .into_iter()
        .filter(es_ella)
        .max_by_key(|h| h.state == DiscoveryHostState::Ready)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::tests::test_settings;

    /// Extra (chiaki-ng #913): una consola en la lista de discovery.
    fn visto(addr: &str, mac: &str, ps5: bool, state: DiscoveryHostState) -> DiscoveryHost {
        DiscoveryHost {
            state,
            host_addr: addr.to_owned(),
            host_id: Some(mac.to_owned()),
            device_discovery_protocol_version: Some(
                if ps5 {
                    chiaki_core::discovery::DISCOVERY_PROTOCOL_VERSION_PS5
                } else {
                    chiaki_core::discovery::DISCOVERY_PROTOCOL_VERSION_PS4
                }
                .to_owned(),
            ),
            ..Default::default()
        }
    }

    fn registrada(addr: &str) -> ConnectRequest {
        let host = RegisteredHost {
            target: chiaki_settings::hosts::Target::Ps5One,
            server_mac: chiaki_settings::hosts::HostMac::new([0xAA, 0xBB, 0xCC, 0x11, 0x22, 0x33]),
            rp_regist_key: [7u8; 16],
            ..Default::default()
        };
        ConnectRequest::from_registered(&host, addr.to_owned(), LinkQuality::Local)
    }

    #[test]
    fn la_consola_se_reconoce_por_su_mac_aunque_cambie_de_ip() {
        use DiscoveryHostState::{Ready, Standby};
        let req = registrada("192.168.1.20");
        // Despertó con otra IP: se encuentra igual, en su dirección nueva.
        let hosts = vec![
            visto("192.168.1.99", "001122334455", true, Ready),
            visto("192.168.1.31", "AABBCC112233", true, Ready),
        ];
        assert_eq!(consola_en_discovery(hosts, &req).unwrap().host_addr, "192.168.1.31");
        // La dirección vieja sigue en la lista (en reposo) y la nueva ya está lista: la lista.
        let hosts = vec![
            visto("192.168.1.31", "AABBCC112233", true, Ready),
            visto("192.168.1.20", "AABBCC112233", true, Standby),
        ];
        let h = consola_en_discovery(hosts, &req).unwrap();
        assert_eq!((h.host_addr.as_str(), h.state), ("192.168.1.31", Ready));
        // Misma MAC pero otro tipo de consola (PS4): no es ella.
        let hosts = vec![visto("192.168.1.31", "AABBCC112233", false, Ready)];
        assert!(consola_en_discovery(hosts, &req).is_none());
        // Otra consola en la dirección vieja: no es ella.
        let hosts = vec![visto("192.168.1.20", "001122334455", true, Ready)];
        assert!(consola_en_discovery(hosts, &req).is_none());
    }

    #[test]
    fn sin_registro_se_reconoce_por_la_direccion() {
        let req = ConnectRequest::from_address("192.168.1.20".into(), true, LinkQuality::Local);
        let hosts = vec![
            visto("192.168.1.31", "AABBCC112233", true, DiscoveryHostState::Ready),
            visto("192.168.1.20", "001122334455", true, DiscoveryHostState::Standby),
        ];
        assert_eq!(consola_en_discovery(hosts, &req).unwrap().host_addr, "192.168.1.20");
    }

    #[test]
    fn connect_request_from_registered_uebernimmt_keys() {
        let mut host = RegisteredHost::default();
        host.target = chiaki_settings::hosts::Target::Ps5One;
        host.rp_regist_key = [7u8; 16];
        host.rp_key = [9u8; 16];
        host.server_nickname = "Wohnzimmer".into();

        let req = ConnectRequest::from_registered(&host, "192.168.1.50".into(), LinkQuality::Local);
        assert_eq!(req.host, "192.168.1.50");
        assert!(req.ps5, "Target::Ps5_1 → ps5");
        assert_eq!(req.regist_key, [7; 16]);
        assert_eq!(req.morning, [9; 16]);
        assert!(matches!(req.host_id, HostId::Registered { .. }));
    }

    #[test]
    fn video_profile_je_ps5_und_link() {
        let mut settings = test_settings();
        settings.set_resolution_local_ps4(chiaki_settings::settings::ResolutionPreset::P540);
        settings.set_resolution_local_ps5(chiaki_settings::settings::ResolutionPreset::P1080);
        settings.set_resolution_remote_ps5(chiaki_settings::settings::ResolutionPreset::P720);
        settings.set_fps_local_ps5(chiaki_settings::settings::FpsPreset::Fps60);
        settings.set_codec_local_ps5(chiaki_settings::settings::Codec::H265Hdr);
        settings.set_bitrate_local_ps5(20_000);

        let ps4_local = ConnectRequest::from_address("10.0.0.1".into(), false, LinkQuality::Local);
        let ps5_local = ConnectRequest::from_address("10.0.0.2".into(), true, LinkQuality::Local);
        let ps5_remote =
            ConnectRequest::from_address("88.1.2.3".into(), true, LinkQuality::Remote);

        let p = video_profile_for(&ps4_local, &settings);
        assert_eq!((p.width, p.height), (960, 540), "PS4 local → 540p-Preset");

        let p = video_profile_for(&ps5_local, &settings);
        assert_eq!((p.width, p.height, p.max_fps), (1920, 1080, 60), "PS5 local");
        assert_eq!(p.codec, chiaki_settings::settings::Codec::H265Hdr);
        assert_eq!(p.bitrate, 20_000, "Bitrate-Override greift");

        let p = video_profile_for(&ps5_remote, &settings);
        assert_eq!((p.width, p.height), (1280, 720), "PS5 remote → remote-Gruppe");
    }

    #[test]
    fn build_connect_info_mappt_settings_felder() {
        let mut settings = test_settings();
        settings.set_resolution_local_ps5(chiaki_settings::settings::ResolutionPreset::P1080);
        settings.set_fps_local_ps5(chiaki_settings::settings::FpsPreset::Fps60);
        settings.set_codec_local_ps5(chiaki_settings::settings::Codec::H265);
        settings.set_audio_video_disabled(
            chiaki_settings::settings::DisableAudioVideo::Audio,
        );
        settings.set_packet_loss_reported_max(0.25);
        settings.set_reorder_timeout_ms(32);
        settings.set_keyboard_enabled(false);
        settings.set_idr_on_fec_failure_enabled(true);

        let mut req = ConnectRequest::from_address("10.0.0.9".into(), true, LinkQuality::Local);
        req.regist_key = [1; 16];
        req.morning = [2; 16];

        let info = build_connect_info(&req, &settings).expect("ConnectInfo baubar");
        assert_eq!(info.host, "10.0.0.9");
        assert!(info.ps5);
        assert_eq!(info.regist_key, [1; 16]);
        assert_eq!(info.morning, [2; 16]);
        assert_eq!(
            (info.video_profile.width, info.video_profile.height, info.video_profile.max_fps),
            (1920, 1080, 60)
        );
        assert!(info.video_profile.codec.is_h265());
        assert_eq!(
            info.audio_video_disabled,
            CoreDisableAudioVideo::AudioDisabled,
            "settings-Enum → core-Enum"
        );
        assert!((info.packet_loss_max - 0.25).abs() < 1e-9);
        assert_eq!(info.av_reorder_timeout_us, 32_000);
        assert!(!info.enable_keyboard);
        assert!(info.enable_idr_on_fec_failure);
        assert!(!info.auto_regist);
        assert!(info.holepunch_session.is_none());
    }

    #[test]
    fn build_connect_info_psn_haengt_holepunch_an() {
        // PSN-Pfad (C++ StreamSession-Konstruktor mit duid): Holepunch-Session
        // als Trait-Objekt in der ConnectInfo, rudp_sock wie im C++ ungesetzt,
        // Regist-Daten leer (das PSN-Regist im session_thread liefert sie),
        // Account-ID gesetzt, Remote-Profil.
        let mut settings = test_settings();
        settings.set_resolution_remote_ps5(chiaki_settings::settings::ResolutionPreset::P720);

        let duid = "41".repeat(32);
        let req = ConnectRequest::from_psn(
            duid.clone(),
            true,
            [9; 8],
            Arc::new(
                chiaki_remote::holepunch::HolepunchSession::new("dummy-token")
                    .expect("HolepunchSession baubar"),
            ),
        );
        assert!(matches!(req.host_id, HostId::Psn { .. }));

        let info = build_connect_info(&req, &settings).expect("ConnectInfo baubar");
        assert!(info.holepunch_session.is_some(), "Trait-Objekt gesetzt");
        assert!(info.rudp_sock.is_none(), "C++ lässt rudp_sock ungesetzt");
        assert_eq!(info.psn_account_id, [9; 8]);
        assert_eq!(info.host, duid);
        assert!(info.ps5);
        assert_eq!(info.regist_key, [0; 16], "PSN-Regist füllt regist_key/morning");
        assert_eq!(info.morning, [0; 16]);
        assert!(!info.auto_regist);
        // Remote-Profil (duid → remote-Gruppe, wie der C++-Zweig um
        // isLocalAddress(host) im StreamSessionConnectInfo-Ctor).
        assert_eq!(
            (info.video_profile.width, info.video_profile.height),
            (1280, 720)
        );
    }

    #[test]
    fn keyboard_mapper_sin_tecla() {
        // Extra: «Configurar controles…» guarda la tecla vacía al borrar una asignación.
        let mut settings = test_settings();
        settings.set_controller_button_mapping(chiaki_core::controller::BUTTON_CROSS, "");
        let mapper = keyboard_mapper_from_settings(&settings);
        let pressed: std::collections::HashSet<chiaki_input::Key> =
            [chiaki_input::Key::Return].into_iter().collect();
        assert_eq!(mapper.apply_keyboard_state(&pressed).buttons, 0);
        let pressed: std::collections::HashSet<chiaki_input::Key> =
            [chiaki_input::Key::Backspace].into_iter().collect();
        assert_eq!(
            mapper.apply_keyboard_state(&pressed).buttons,
            chiaki_core::controller::BUTTON_MOON
        );
    }

    #[test]
    fn keyboard_mapper_aus_settings() {
        use chiaki_input::{ButtonOrAxis, Key};
        use chiaki_core::controller::BUTTON_CROSS;

        let mut settings = test_settings();
        // CROSS auf "Space" umlegen (Default wäre Return).
        settings.set_controller_button_mapping(BUTTON_CROSS, "Space");

        let mapper = keyboard_mapper_from_settings(&settings);
        let mut pressed = std::collections::HashSet::new();
        pressed.insert(Key::Space);
        let state = mapper.apply_keyboard_state(&pressed);
        assert_eq!(state.buttons & BUTTON_CROSS, BUTTON_CROSS, "Space → CROSS");
        // Alter Default (Return) darf CROSS nicht mehr feuern:
        let mut pressed = std::collections::HashSet::new();
        pressed.insert(Key::Return);
        let state = mapper.apply_keyboard_state(&pressed);
        assert_eq!(state.buttons & BUTTON_CROSS, 0);
        let _ = ButtonOrAxis::Button(BUTTON_CROSS);
    }

    #[test]
    fn core_target_mappt_diskriminanten() {
        assert_eq!(core_target(hosts::Target::Ps4Eight).value(), 800);
        assert_eq!(core_target(hosts::Target::Ps4Nine).value(), 900);
        assert_eq!(core_target(hosts::Target::Ps4Ten).value(), 1000);
        assert_eq!(core_target(hosts::Target::Ps5One).value(), 1_000_100);
        assert!(core_target(hosts::Target::Ps5Unknown).is_ps5());
        assert!(!core_target(hosts::Target::Ps4Ten).is_ps5());
    }

    #[test]
    fn regist_host_liefert_live_state_und_fehlschlag() {
        // Loopback: Port 9295 ist dort zu (Verbindungsaufbau schlägt schnell
        // fehl) → Regist-Flow endet mit FinishedFailed → Result::Err.
        let manager = SessionManager::new(
            Arc::new(Mutex::new(test_settings())),
            event_sender_for_tests(),
            super::DiscoveryHandle::disabled(),
        );
        let handle = manager.regist_host(RegistRequest {
            host: "127.0.0.1".into(),
            target: hosts::Target::Ps5One,
            broadcast: false,
            psn_online_id: None,
            psn_account_id: Some([1; 8]),
            pin: 12345678,
            console_pin: 0,
        });
        // Auf Abschluss warten (max. 15 s — Loopback-Refusal ist schnell).
        let mut result = None;
        for _ in 0..150 {
            let snap = handle.snapshot();
            if let Some(r) = snap.result {
                result = Some(r);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(!handle.snapshot().running, "Flow muss beendet sein");
        assert!(result.is_some(), "Regist gegen Loopback muss ein Ergebnis liefern");
    }

    /// Eigener UiEventSender für den Test (wie Backend::start ihn baut).
    fn event_sender_for_tests() -> super::super::events::UiEventSender {
        let queue = super::super::events::UiEventQueue::new();
        queue.sender()
    }

    #[test]
    fn hw_backend_setting_wird_gemappt() {
        assert_eq!(hw_backend_from_setting("auto"), HwBackend::Auto);
        assert_eq!(hw_backend_from_setting(""), HwBackend::Auto);
        assert_eq!(hw_backend_from_setting("none"), HwBackend::None);
        assert_eq!(hw_backend_from_setting("CUDA"), HwBackend::Cuda);
        assert_eq!(hw_backend_from_setting("d3d11va"), HwBackend::D3D11Va);
        assert_eq!(hw_backend_from_setting("vulkan"), HwBackend::Vulkan);
        assert_eq!(hw_backend_from_setting("vaapi"), HwBackend::Vaapi);
        assert_eq!(hw_backend_from_setting("quatsch"), HwBackend::Auto);
    }

    #[test]
    fn media_settings_erzwingt_cuda_bei_vsr_und_clampt_scale() {
        let mut settings = test_settings();
        settings.set_nv_vsr_enabled(true);
        settings.set_nv_vsr_scale(999);
        settings.set_hardware_decoder("none".into());
        let req = ConnectRequest::from_address("10.0.0.1".into(), true, LinkQuality::Local);
        let media = MediaSettings::from_settings(&req, &settings);
        assert_eq!(media.hw_backend, HwBackend::Cuda, "VSR erzwingt CUDA-Decoder");
        assert_eq!(media.nv_vsr_scale, 200, "Scale außerhalb 100..=400 → Default 200");

        settings.set_nv_vsr_enabled(false);
        let media = MediaSettings::from_settings(&req, &settings);
        assert_eq!(media.hw_backend, HwBackend::None, "hw_decoder-Setting greift ohne VSR");
    }

    #[test]
    fn media_settings_mappt_vsr_quality() {
        let req = ConnectRequest::from_address("10.0.0.1".into(), true, LinkQuality::Local);
        let mut settings = test_settings();
        assert_eq!(
            MediaSettings::from_settings(&req, &settings).nv_vsr_quality,
            None,
            "Default 0 = Auto (C++-Verhalten)"
        );
        settings.set_nv_vsr_quality(3);
        assert_eq!(
            MediaSettings::from_settings(&req, &settings).nv_vsr_quality,
            Some(3)
        );
        settings.set_nv_vsr_quality(0);
        assert_eq!(MediaSettings::from_settings(&req, &settings).nv_vsr_quality, None);
    }

    #[test]
    fn custom_resolution_nur_bei_window_type_custom() {
        let mut settings = test_settings();
        let req = ConnectRequest::from_address("10.0.0.1".into(), true, LinkQuality::Local);

        settings.set_window_type(chiaki_settings::settings::WindowType::CustomResolution);
        settings.set_custom_resolution_width(1921);
        settings.set_custom_resolution_height(1079);
        let p = video_profile_for(&req, &settings);
        assert_eq!(
            (p.width, p.height),
            (1920, 1078),
            "ungerade Maße werden gerade gemacht"
        );

        // Klemmung 360p..1080p (Extra: la PS5 transmite como mucho 1920×1080).
        settings.set_custom_resolution_width(8000);
        settings.set_custom_resolution_height(200);
        let p = video_profile_for(&req, &settings);
        assert_eq!((p.width, p.height), (1920, 360));
        settings.set_custom_resolution_width(3840);
        settings.set_custom_resolution_height(2160);
        let p = video_profile_for(&req, &settings);
        assert_eq!((p.width, p.height), (1920, 1080), "4K se pide como 1080p");

        // Ohne Custom-Resolution bleibt das Preset (PS5 local = 1080p).
        settings.set_window_type(chiaki_settings::settings::WindowType::AdjustableResolution);
        settings.set_custom_resolution_width(1000);
        settings.set_custom_resolution_height(600);
        let p = video_profile_for(&req, &settings);
        assert_eq!((p.width, p.height), (1920, 1080));
    }

    #[test]
    fn video_slot_fifo_decodiert_alle() {
        // H.265-Referenzkette: ALLE Frames müssen in FIFO-Reihenfolge beim
        // Decoder ankommen (C: video_sample_cb dekodiert jeden). Erst bei
        // Kapazitätsüberlauf wird Drop-Oldest gezählt.
        let slot = VideoSlot::new();
        for i in 0..8u8 {
            assert!(slot.push(VideoSample { data: vec![i], frames_lost: 0, frame_recovered: false }));
        }
        for i in 0..8u8 {
            assert_eq!(slot.pop().expect("FIFO-Ordnung").data, vec![i]);
        }
        assert!(slot.pop().is_none());
        assert_eq!(slot.dropped(), 0);

        // Überlauf: älteste verworfen, Reihenfolge bleibt, Zähler stimmt.
        for i in 0..(VIDEO_SLOT_CAP + 4) as u8 {
            slot.push(VideoSample { data: vec![i], frames_lost: 0, frame_recovered: false });
        }
        assert_eq!(slot.dropped(), 4);
        assert_eq!(slot.pop().unwrap().data, vec![4]);
    }

    #[test]
    fn haptics_rumble_fallback_port() {
        use chiaki_settings::settings::RumbleHapticsIntensity as I;
        // 4 Stereo-Samples mit |Amplitude| 5000 → sum 40000, Mittel 10000;
        // Normal → 10000/10000 (über 512-Minimum).
        let mut buf = Vec::new();
        for _ in 0..4 {
            buf.extend_from_slice(&5000i16.to_le_bytes());
            buf.extend_from_slice(&5000i16.to_le_bytes());
        }
        let (l, r) = haptics_rumble_fallback(&buf, I::Normal).expect("über Schwelle");
        assert_eq!((l, r), (10000, 10000));

        // Sehr schwach → /5 → 2000 (beide über dem 512-Minimum).
        let (l, r) = haptics_rumble_fallback(&buf, I::VeryWeak).expect("über Schwelle");
        assert_eq!((l, r), (2000, 2000));

        // Stumm → unter Schwelle (100) → None.
        let quiet: Vec<u8> = [0i16; 8].iter().flat_map(|s| s.to_le_bytes()).collect();
        assert!(haptics_rumble_fallback(&quiet, I::Normal).is_none());

        // Kleiner Wert knapp über Schwelle → Minimum 1<<9.
        let mut small = Vec::new();
        for _ in 0..4 {
            small.extend_from_slice(&60i16.to_le_bytes()); // |60|*2 = 120 > 100
            small.extend_from_slice(&0i16.to_le_bytes()); // 0 → 0
        }
        let (l, r) = haptics_rumble_fallback(&small, I::Normal).expect("über Schwelle");
        assert_eq!((l, r), (512, 0), "Minimum 512 links, rechts unter Schwelle → 0");
    }

    #[test]
    fn telemetry_defaults() {
        let t = StreamTelemetry::new();
        assert_eq!(t.decoder_backend_name(), "—");
        assert_eq!(t.video_bytes.load(Ordering::Relaxed), 0);
        assert!(!t.vsr_active.load(Ordering::Relaxed));
    }
}
