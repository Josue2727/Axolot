// SPDX-License-Identifier: AGPL-3.0-only
//! GPU-Video-Sink (Spike-Variante b): eigenes Top-Level-Fenster mit D3D11-
//! Swapchain (BGRA8, FLIP_DISCARD, Present SyncInterval 0), gefüttert aus dem
//! Media-Thread — der GPUI-Render-Thread wird pro Videoframe NICHT mehr
//! belastet (kein Atlas-Upload, kein drop_image, keine Szenen-Renderkosten).
//!
//! ## Architektur
//! * **Render-Thread** (besitzt Fenster+Device+Swapchain+Shaders): Message-Loop
//!   (GetMessageW); geweckt wird er per `WM_APP_FRAME` (neuer Frame) oder
//!   `WM_TIMER` (50 ms Follow-Tick: Position/Größe des Overlay-Fensters
//!   verfolgen, Z-Ordnung sicherstellen, Swapchain-Resize).
//! * **Mailbox** (`Mutex<Option<FrameInput>>` + PostMessage-Wakeup): der
//!   Media-Thread legt den neuesten Frame ab (ältere werden überschrieben —
//!   wie die 1-Frame-Queue des [`crate::presenter::VideoPresenter`]).
//! * **Drei Frame-Quellen**, alle enden in denselben zwei Shader-Input-
//!   Texturen:
//!   1. `Cpu(NV12Frame)` — `UpdateSubresource` (Fallback; VSR-FrameBuf-Pfad).
//!   2. `D3d11 { texture, array_index }` — FFmpeg-D3D11VA-Dekode auf DEMSELBEN
//!      Device → `CopySubresourceRegion` (GPU-GPU, Zero-Copy). Die Quelle
//!      bleibt bis zum nächsten Decode gültig (DecodedFrame-Vertrag); die
//!      Kopie läuft im Render-Thread BEVOR der Media-Thread realistisch den
//!      Surface-Pool recycled (11+ Surfaces), und Immediate-Context-Befehle
//!      laufen in Einreihenfolge — die Kopie geht jeder späteren Decode-Nutzung
//!      derselben Surface also strukturell voraus.
//!   3. `BgraReady` — VSR-Output wurde per CUDA-D3D11-Interop bereits in die
//!      BGRA-Textur geschrieben (chiaki-media); nur noch zeichnen. Der
//!      [`GpuSinkHandle::interop_lock`] hält den Render-Thread während des
//!      CUDA-Mappings vom Zeichnen fern.
//! * **Overlay-Zusammenspiel**: das gpui-Fenster (DirectComposition,
//!   PREMULTIPLIED-Alpha, Clear auf [0,0,0,0]) bleibt das Top-Fenster; dieses
//!   Video-Fenster sitzt unmittelbar darunter. Unbemalte gpui-Bereiche sind
//!   transparent → Video scheint durch; HUD/Dialoge bleiben opak. Fallback
//!   (dokumentiert, nicht aktiv): WS_EX_LAYERED+LWA_COLORKEY via
//!   [`sys::set_color_key`], falls DComp-Alpha auf einer Maschine nicht greift.
//! * **Device-Lost**: nach fehlgeschlagenem Present wird der Device-Zustand
//!   geprüft; `is_lost()` liefert dem Media-Thread das Signal, auf den CPU-
//!   Pfad ([`crate::presenter::VideoPresenter`]) zurückzufallen.

pub mod amd_sr;
// Extra: fluidez AMD (imágenes intermedias con AMF FRC).
pub mod fluidez;
// Extra: RTX Video (superresolución y HDR del driver NVIDIA).
pub mod rtx;
pub mod sys;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::Interface as _;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::MSG;

use crate::nv12::NV12Frame;
use sys::{D3d11, DrawSource, Nv12Texture, RgbaTexture, Shaders, SysError, SysResult};

/// Gewählter Skalierungsmodus (C window_type; default Fit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SinkZoom {
    #[default]
    Fit,
    Zoom,
    Stretch,
}

impl From<SinkZoom> for sys::ZoomMode {
    fn from(z: SinkZoom) -> Self {
        match z {
            SinkZoom::Fit => sys::ZoomMode::Fit,
            SinkZoom::Zoom => sys::ZoomMode::Zoom,
            SinkZoom::Stretch => sys::ZoomMode::Stretch,
        }
    }
}

/// Eine Frame-Einheit in der Mailbox (siehe Modul-Doku, Quellen 1–3).
enum FrameInput {
    /// CPU-NV12 (VSR-FrameBuf-Fallback oder Decoder-Transfer-Pfad).
    Cpu(NV12Frame),
    /// FFmpeg-D3D11VA-Frame: rohe NV12-Array-Textur + Array-Index.
    D3d11 {
        texture: *mut std::os::raw::c_void,
        array_index: u32,
        /// Extra: tamaño real del video. La superficie del decodificador está alineada (HEVC:
        /// 1080 → 1152 filas); sin esto se dibujaban las filas de relleno y en 4K el video
        /// quedaba en 3600×2160 con bandas.
        tam: Option<(u32, u32)>,
    },
    /// Interop-Schreibvorgang abgeschlossen — RGBA-Textur zeichnen.
    RgbaReady,
}

/// Thread-sichere Zähler des Sinks (für Spike/HUD).
#[derive(Default)]
pub struct SinkStats {
    pub frames_presented: AtomicU64,
    pub frames_dropped: AtomicU64,
    pub cpu_uploads: AtomicU64,
    pub d3d11_copies: AtomicU64,
    pub rgba_presents: AtomicU64,
    pub resizes: AtomicU64,
    pub last_draw_us: AtomicU64,
    /// Legacy-Zähler aus der Burst-Collapse-Ära (immer 0 — der Media-Thread
    /// meldet jeden Frame einzeln; bleibt für Log/Debug-Zeilen-Kompatibilität).
    pub burst_collapsed: AtomicU64,
    /// Presents, die < 4 ms nach dem vorherigen erfolgten (Burst-Paare).
    pub present_too_fast: AtomicU64,
    /// EMA des Present-Abstands in µs (Render-Thread schreibt).
    pub present_dt_ema_us: AtomicU32,
    /// Running-Minimum/-Maximum des Present-Abstands seit Session-Start —
    /// die Spreizung ist die harte Zahl für „unsaubere Frame-Delivery“.
    pub present_dt_min_us: AtomicU32,
    pub present_dt_max_us: AtomicU32,
    /// EMA von |dt − dt_ema| in µs (Jitter-Magnitude um den Mittelwert).
    pub present_jitter_ema_us: AtomicU32,
    /// Extra: del submit del hilo de media al Present hecho del primer dibujo que lo muestra
    /// (espera del hilo de render + copia + ritmo/fluidez + dibujo + Present), en µs: EMA y
    /// máximo desde el inicio de la sesión. Es el tramo decodificado → pantalla que depende de
    /// la app; lo que tarda el compositor de Windows después del Present no entra.
    pub submit_to_present_ema_us: AtomicU32,
    pub submit_to_present_max_us: AtomicU32,
}

/// Extra: suma una medida (µs) a la EMA (1/10) y al máximo de la latencia submit → Present.
fn acumular_latencia(ema: u64, max: u64, us: u64) -> (u64, u64) {
    let ema = if ema == 0 { us } else { ema * 9 / 10 + us / 10 };
    (ema, max.max(us))
}

/// Werte-Snapshot der Sink-Statistik.
#[derive(Debug, Clone, Copy, Default)]
pub struct SinkStatsValues {
    pub frames_presented: u64,
    pub frames_dropped: u64,
    pub cpu_uploads: u64,
    pub d3d11_copies: u64,
    pub rgba_presents: u64,
    pub resizes: u64,
    pub last_draw_us: u64,
    pub burst_collapsed: u64,
    pub present_too_fast: u64,
    pub present_dt_ema_us: u32,
    pub present_dt_min_us: u32,
    pub present_dt_max_us: u32,
    pub present_jitter_ema_us: u32,
    pub submit_to_present_ema_us: u32,
    pub submit_to_present_max_us: u32,
}

/// Anzeige-Konfiguration des Sinks (beim Session-Start eingefroren).
#[derive(Debug, Clone, Copy)]
pub struct GpuSinkConfig {
    /// settings/vsync: Present mit SyncInterval 1 (Display-Vblank-Raster).
    pub vsync: bool,
    /// settings/frame_pacing: Frames an einem gleichmäßigen Takt (1/FPS)
    /// präsentieren statt beim Ankommen — Burst-Paare werden auf Folge-Ticks
    /// verteilt (Frame-Mixer-Verhalten des C++-libplacebo-Pfads). Kostet im
    /// Mittel eine halbe, maximal eine volle Frame-Periode Zusatzlatenz.
    pub paced: bool,
    /// Periodendauer des Anzeige-Takts in µs (1_000_000 / Stream-FPS).
    pub frame_period_us: u32,
    /// Superresolución AMD (AMF VideoSR) al ampliar el video NV12; solo hace algo con una
    /// Radeon (`settings/amd_vsr`). Ver [`amd_sr`].
    pub amd_sr: bool,
    /// Extra: RTX Video Super Resolution (`settings/nv_rtx_vsr`); solo con NVIDIA. Ver [`rtx`].
    pub rtx_vsr: bool,
    /// Extra: RTX Video HDR (`settings/nv_rtx_hdr`), cuando el monitor de la ventana está en HDR.
    pub rtx_hdr: bool,
    /// Extra: fluidez AMD (`settings/amd_frc`): imágenes intermedias con AMF FRC; solo hace algo
    /// con una Radeon. Ver [`fluidez`].
    pub fluidez: bool,
}

impl Default for GpuSinkConfig {
    fn default() -> Self {
        GpuSinkConfig {
            vsync: false,
            paced: false,
            frame_period_us: 16_667,
            amd_sr: false,
            rtx_vsr: false,
            rtx_hdr: false,
            fluidez: false,
        }
    }
}

/// Geteilter Zustand zwischen Owner/Media-Thread und Render-Thread.
struct SinkShared {
    /// HWND des Sink-Fensters — wird vom Render-Thread gesetzt (das Fenster
    /// MUSS auf dem Render-Thread erzeugt werden: posted messages landen in
    /// der Queue des erzeugenden Threads).
    hwnd: std::sync::Mutex<isize>,
    overlay_title: String,
    zoom: Mutex<SinkZoom>,
    /// „Benutzerdefinierter Zoom“ (settings/zoom_factor; 0 = aus) — wirkt
    /// nur im Zoom-Modus (Fit-Skala × Faktor, siehe `sys::draw_and_present`).
    zoom_factor: Mutex<f32>,
    slot: Mutex<Option<FrameInput>>,
    /// Extra: hora (µs desde `submit_base`) del último submit; se escribe y se lee bajo el
    /// lock de `slot`, así corresponde al fotograma que hay en él.
    submit_base: Instant,
    submit_us: AtomicU64,
    /// Serialisiert CUDA-Interop-Mapping (Media-Thread) gegen das Zeichnen
    /// (Render-Thread) auf der BGRA-Textur.
    interop_lock: Mutex<()>,
    /// settings/vsync: Present mit SyncInterval 1 (Display-Takt) statt 0.
    vsync: AtomicBool,
    /// settings/frame_pacing: Frames am 1/FPS-Takt präsentieren (siehe
    /// [`GpuSinkConfig`]).
    paced: AtomicBool,
    /// Anzeige-Takt-Periode in µs (1_000_000 / Stream-FPS).
    frame_period_us: AtomicU32,
    /// Superresolución AMD pedida (ver [`GpuSinkConfig::amd_sr`]).
    amd_sr: AtomicBool,
    /// [`amd_sr::EstadoSr`] como u8, para el HUD.
    amd_sr_estado: AtomicU8,
    /// Extra: RTX Video pedido (ver [`GpuSinkConfig::rtx_vsr`] / [`GpuSinkConfig::rtx_hdr`]).
    rtx_vsr: AtomicBool,
    rtx_hdr: AtomicBool,
    /// Extra: [`rtx::EstadoRtx`] como u8, para el HUD.
    rtx_estado: AtomicU8,
    /// Extra: fluidez AMD pedida (ver [`GpuSinkConfig::fluidez`]), su
    /// [`fluidez::EstadoFluidez`] como u8 y las imágenes distintas por segundo, para el HUD.
    fluidez: AtomicBool,
    fluidez_estado: AtomicU8,
    fluidez_fps: AtomicU32,
    stats: SinkStats,
    lost: AtomicBool,
    stopping: AtomicBool,
    // Roh-Pointer: vom Render-Thread NACH dem Device-Setup gesetzt, danach
    // nur lesend (die COM-Objekte leben bis zum Thread-Ende).
    device_ptr: Mutex<usize>,
    context_ptr: Mutex<usize>,
    bgra_tex_ptr: Mutex<usize>,
    // COM-Referenzen (+1) auf dieselben Objekte — halten Device/Context/
    // RGBA-Textur am Leben, solange ein Handle sie roh referenziert, AUCH
    // wenn der Render-Thread schon beendet ist. Ohne diese Referenzen könnte
    // der Media-Thread (D3D11VA-Decode/CUDA-Interop) beim Teardown-Race auf
    // freigegebene Objekte zugreifen (stiller Absturz beim Trennen).
    device_ref: Mutex<Option<windows::Win32::Graphics::Direct3D11::ID3D11Device>>,
    context_ref: Mutex<Option<windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext>>,
    bgra_ref: Mutex<Option<windows::Win32::Graphics::Direct3D11::ID3D11Texture2D>>,
}

// SAFETY: HWND/Pointer sind Werte; die Objekte dahinter leben, solange der
// Render-Thread läuft (Join via GpuSink::drop).
unsafe impl Send for SinkShared {}
unsafe impl Sync for SinkShared {}

/// Klonbares Handle für den Media-Thread (Frames einspeisen, Status lesen).
#[derive(Clone)]
pub struct GpuSinkHandle {
    shared: Arc<SinkShared>,
}

impl SinkShared {
    /// Extra: µs desde `submit_base` (ver [`SinkStats::submit_to_present_ema_us`]).
    fn ahora_us(&self) -> u64 {
        self.submit_base.elapsed().as_micros() as u64
    }

    /// Extra: anota la hora del submit; llamar con el lock de `slot` tomado.
    fn marcar_envio(&self) {
        self.submit_us.store(self.ahora_us(), Ordering::Relaxed);
    }
}

impl GpuSinkHandle {
    /// Neuesten CPU-NV12-Frame ablegen (überschreibt einen älteren).
    pub fn submit_cpu(&self, frame: NV12Frame) {
        if self.shared.stopping.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut slot = self.shared.slot.lock().unwrap();
            self.shared.marcar_envio();
            if slot.replace(FrameInput::Cpu(frame)).is_some() {
                self.shared.stats.frames_dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.wake();
    }

    /// FFmpeg-D3D11VA-Frame ankündigen (Kopie passiert im Render-Thread).
    ///
    /// # Safety
    /// `texture` muss eine NV12-ARRAY-Textur des Sink-Devices sein (Decoder
    /// teilt den Device — Modul-Doku) und bis zur nächsten Decoder-Nutzung
    /// gültig bleiben (DecodedFrame-Vertrag).
    pub unsafe fn submit_d3d11(&self, texture: *mut std::os::raw::c_void, array_index: u32) {
        if self.shared.stopping.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut slot = self.shared.slot.lock().unwrap();
            self.shared.marcar_envio();
            if slot.replace(FrameInput::D3d11 { texture, array_index, tam: None }).is_some() {
                self.shared.stats.frames_dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.wake();
    }

    /// Extra: como [`GpuSinkHandle::submit_d3d11`], con el tamaño real del video (`ancho`×`alto`
    /// del fotograma decodificado): se copia y se dibuja solo eso, sin las filas de relleno de la
    /// superficie del decodificador.
    ///
    /// # Safety
    /// La misma que [`GpuSinkHandle::submit_d3d11`].
    pub unsafe fn submit_d3d11_tam(&self, texture: *mut std::os::raw::c_void, array_index: u32, ancho: u32, alto: u32) {
        if self.shared.stopping.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut slot = self.shared.slot.lock().unwrap();
            self.shared.marcar_envio();
            let tam = Some((ancho, alto));
            if slot.replace(FrameInput::D3d11 { texture, array_index, tam }).is_some() {
                self.shared.stats.frames_dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.wake();
    }

    /// Nach einem Interop-Schreibvorgang in die RGBA-Textur aufrufen.
    pub fn submit_rgba_ready(&self) {
        if self.shared.stopping.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut slot = self.shared.slot.lock().unwrap();
            self.shared.marcar_envio();
            *slot = Some(FrameInput::RgbaReady);
        }
        self.wake();
    }

    /// Lock für den CUDA-Interop-Zugriff auf die BGRA-Textur.
    pub fn interop_lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.shared.interop_lock.lock().unwrap()
    }

    /// ID3D11Texture2D* der RGBA-Interop-Textur (für SDK-Registrierung).
    pub fn rgba_texture(&self) -> *mut std::os::raw::c_void {
        *self.shared.bgra_tex_ptr.lock().unwrap() as *mut std::os::raw::c_void
    }

    /// ID3D11Device* des Sinks (Decoder teilt es für D3D11VA).
    pub fn d3d11_device(&self) -> *mut std::os::raw::c_void {
        *self.shared.device_ptr.lock().unwrap() as *mut std::os::raw::c_void
    }

    /// ID3D11DeviceContext* des Sinks (FFmpeg-D3D11VA braucht ihn).
    pub fn d3d11_context(&self) -> *mut std::os::raw::c_void {
        *self.shared.context_ptr.lock().unwrap() as *mut std::os::raw::c_void
    }

    /// ID3D11Device* mit **+1 Referenz** — für Konsumenten, die den Pointer
    /// selbst Releasen (FFmpeg `d3d11va_device_uninit` ruft Release auf Device
    /// UND Context, ohne sich vorher AddRef'ing — ohne die eigene Referenz
    /// stirbt das Device unter dem Render-Thread, beobachtet als Segfault im
    /// Sink-Teardown).
    pub fn d3d11_device_addref(&self) -> *mut std::os::raw::c_void {
        let raw = *self.shared.device_ptr.lock().unwrap();
        if raw == 0 {
            return std::ptr::null_mut();
        }
        unsafe {
            let adopted = windows::Win32::Graphics::Direct3D11::ID3D11Device::from_raw(
                raw as *mut std::os::raw::c_void,
            );
            let extra = adopted.clone(); // AddRef
            std::mem::forget(adopted); // Sink-Basisreferenz nicht releasen
            extra.into_raw() // detach (kein Release; Konsument releaset)
        }
    }

    /// ID3D11DeviceContext* mit **+1 Referenz** (siehe `d3d11_device_addref`).
    pub fn d3d11_context_addref(&self) -> *mut std::os::raw::c_void {
        let raw = *self.shared.context_ptr.lock().unwrap();
        if raw == 0 {
            return std::ptr::null_mut();
        }
        unsafe {
            let adopted = windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext::from_raw(
                raw as *mut std::os::raw::c_void,
            );
            let extra = adopted.clone();
            std::mem::forget(adopted);
            extra.into_raw()
        }
    }

    pub fn is_lost(&self) -> bool {
        self.shared.lost.load(Ordering::Relaxed)
    }

    /// settings/vsync zur Laufzeit umschalten (wirkt ab dem nächsten Present).
    pub fn set_vsync(&self, vsync: bool) {
        self.shared.vsync.store(vsync, Ordering::Relaxed);
    }

    /// Superresolución AMD encendida o apagada (vale desde el siguiente fotograma).
    pub fn set_amd_sr(&self, activa: bool) {
        self.shared.amd_sr.store(activa, Ordering::Relaxed);
    }

    /// Qué está haciendo la superresolución AMD.
    pub fn amd_sr_estado(&self) -> amd_sr::EstadoSr {
        amd_sr::EstadoSr::desde_u8(self.shared.amd_sr_estado.load(Ordering::Relaxed))
    }

    /// Extra: RTX Video (superresolución, HDR) encendido o apagado; vale desde el siguiente
    /// fotograma.
    pub fn set_rtx(&self, vsr: bool, hdr: bool) {
        self.shared.rtx_vsr.store(vsr, Ordering::Relaxed);
        self.shared.rtx_hdr.store(hdr, Ordering::Relaxed);
    }

    /// Extra: qué está haciendo RTX Video.
    pub fn rtx_estado(&self) -> rtx::EstadoRtx {
        rtx::EstadoRtx::desde_u8(self.shared.rtx_estado.load(Ordering::Relaxed))
    }

    /// Extra: fluidez AMD encendida o apagada (vale desde el siguiente fotograma).
    pub fn set_fluidez(&self, activa: bool) {
        self.shared.fluidez.store(activa, Ordering::Relaxed);
    }

    /// Extra: qué está haciendo la fluidez AMD y cuántas imágenes distintas por segundo llegan
    /// (0 si aún no se sabe).
    pub fn fluidez(&self) -> (fluidez::EstadoFluidez, u32) {
        (
            fluidez::EstadoFluidez::desde_u8(self.shared.fluidez_estado.load(Ordering::Relaxed)),
            self.shared.fluidez_fps.load(Ordering::Relaxed),
        )
    }

    /// Statistik-Snapshot über das Handle (der Owner-Sink darf schon gedroppt
    /// sein — die Zähler leben im Arc weiter).
    pub fn stats_values(&self) -> SinkStatsValues {
        let s = &self.shared.stats;
        SinkStatsValues {
            frames_presented: s.frames_presented.load(Ordering::Relaxed),
            frames_dropped: s.frames_dropped.load(Ordering::Relaxed),
            cpu_uploads: s.cpu_uploads.load(Ordering::Relaxed),
            d3d11_copies: s.d3d11_copies.load(Ordering::Relaxed),
            rgba_presents: s.rgba_presents.load(Ordering::Relaxed),
            resizes: s.resizes.load(Ordering::Relaxed),
            last_draw_us: s.last_draw_us.load(Ordering::Relaxed),
            burst_collapsed: s.burst_collapsed.load(Ordering::Relaxed),
            present_too_fast: s.present_too_fast.load(Ordering::Relaxed),
            present_dt_ema_us: s.present_dt_ema_us.load(Ordering::Relaxed),
            present_dt_min_us: s.present_dt_min_us.load(Ordering::Relaxed),
            present_dt_max_us: s.present_dt_max_us.load(Ordering::Relaxed),
            present_jitter_ema_us: s.present_jitter_ema_us.load(Ordering::Relaxed),
            submit_to_present_ema_us: s.submit_to_present_ema_us.load(Ordering::Relaxed),
            submit_to_present_max_us: s.submit_to_present_max_us.load(Ordering::Relaxed),
        }
    }

    pub fn set_zoom(&self, zoom: SinkZoom) {
        *self.shared.zoom.lock().unwrap() = zoom;
    }

    /// „Benutzerdefinierter Zoom“ (settings/zoom_factor; 0 = aus). Wirkt nur
    /// im Zoom-Modus: Fit-Skala × Faktor statt füllender Skala.
    pub fn set_zoom_factor(&self, factor: f32) {
        *self.shared.zoom_factor.lock().unwrap() = factor.max(0.0);
    }

    fn wake(&self) {
        let hwnd = *self.shared.hwnd.lock().unwrap();
        if hwnd == 0 {
            return; // Fenster noch nicht erzeugt.
        }
        unsafe {
            let ok = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                HWND(hwnd as isize as *mut _),
                sys::WM_APP_FRAME,
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(0),
            );
            if let Err(err) = ok {
                tracing::warn!("GPU-Sink: PostMessageW failed: {err}");
            }
        }
    }
}

/// Besitzender GPU-Video-Sink (Fenster + Render-Thread). `Drop` stoppt und
/// joint den Thread.
pub struct GpuSink {
    shared: Arc<SinkShared>,
    thread: Option<JoinHandle<()>>,
}

impl GpuSink {
    /// Startet Fenster + Render-Thread.
    ///
    /// `overlay_title` = exakter Titel des gpui-Fensters, dem gefolgt wird
    /// (Position/Größe/Z-Ordnung). `video_size` = Auflösung der Video-Quelle
    /// (NV12/BGRA-Input-Texturen; wird beim Auflösungswechsel neu gebaut).
    pub fn new(overlay_title: &str, video_size: (u32, u32), config: GpuSinkConfig) -> SysResult<GpuSink> {
        let (width, height) = (video_size.0.max(2), video_size.1.max(2));
        let shared = Arc::new(SinkShared {
            hwnd: Mutex::new(0),
            overlay_title: overlay_title.to_string(),
            zoom: Mutex::new(SinkZoom::Fit),
            zoom_factor: Mutex::new(0.0),
            slot: Mutex::new(None),
            submit_base: Instant::now(),
            submit_us: AtomicU64::new(0),
            interop_lock: Mutex::new(()),
            vsync: AtomicBool::new(config.vsync),
            paced: AtomicBool::new(config.paced),
            frame_period_us: AtomicU32::new(config.frame_period_us.max(1_000)),
            amd_sr: AtomicBool::new(config.amd_sr),
            amd_sr_estado: AtomicU8::new(0),
            rtx_vsr: AtomicBool::new(config.rtx_vsr), // Extra
            rtx_hdr: AtomicBool::new(config.rtx_hdr), // Extra
            rtx_estado: AtomicU8::new(0),             // Extra
            fluidez: AtomicBool::new(config.fluidez), // Extra
            fluidez_estado: AtomicU8::new(0),         // Extra
            fluidez_fps: AtomicU32::new(0),           // Extra
            stats: SinkStats::default(),
            lost: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            device_ptr: Mutex::new(0),
            context_ptr: Mutex::new(0),
            bgra_tex_ptr: Mutex::new(0),
            device_ref: Mutex::new(None),
            context_ref: Mutex::new(None),
            bgra_ref: Mutex::new(None),
        });

        let shared_for_thread = Arc::clone(&shared);
        let title_for_thread = overlay_title.to_string();
        let thread = std::thread::Builder::new()
            .name("gpu-sink-render".into())
            .spawn(move || render_thread_entry(&title_for_thread, width, height, shared_for_thread))
            .map_err(|e| SysError::Message(format!("render thread spawn: {e}")))?;

        // Auf das Device-Setup warten (Render-Thread setzt die Pointer).
        for _ in 0..500 {
            if *shared.device_ptr.lock().unwrap() != 0 {
                tracing::info!(
                    "GPU-Sink: ready (video {}x{}, overlay {:?})",
                    width,
                    height,
                    overlay_title
                );
                return Ok(GpuSink { shared, thread: Some(thread) });
            }
            if shared.lost.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Err(SysError::Message("GPU-Sink: device setup timed out or failed".into()))
    }

    /// Klonbares Handle für den Media-Thread.
    pub fn handle(&self) -> GpuSinkHandle {
        GpuSinkHandle { shared: Arc::clone(&self.shared) }
    }

    /// Statistik-Snapshot (Werte für Log/Spike).
    pub fn stats_values(&self) -> SinkStatsValues {
        let s = &self.shared.stats;
        SinkStatsValues {
            frames_presented: s.frames_presented.load(Ordering::Relaxed),
            frames_dropped: s.frames_dropped.load(Ordering::Relaxed),
            cpu_uploads: s.cpu_uploads.load(Ordering::Relaxed),
            d3d11_copies: s.d3d11_copies.load(Ordering::Relaxed),
            rgba_presents: s.rgba_presents.load(Ordering::Relaxed),
            resizes: s.resizes.load(Ordering::Relaxed),
            last_draw_us: s.last_draw_us.load(Ordering::Relaxed),
            burst_collapsed: s.burst_collapsed.load(Ordering::Relaxed),
            present_too_fast: s.present_too_fast.load(Ordering::Relaxed),
            present_dt_ema_us: s.present_dt_ema_us.load(Ordering::Relaxed),
            present_dt_min_us: s.present_dt_min_us.load(Ordering::Relaxed),
            present_dt_max_us: s.present_dt_max_us.load(Ordering::Relaxed),
            present_jitter_ema_us: s.present_jitter_ema_us.load(Ordering::Relaxed),
            submit_to_present_ema_us: s.submit_to_present_ema_us.load(Ordering::Relaxed),
            submit_to_present_max_us: s.submit_to_present_max_us.load(Ordering::Relaxed),
        }
    }

    pub fn is_lost(&self) -> bool {
        self.shared.lost.load(Ordering::Relaxed)
    }
}

impl Drop for GpuSink {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::Relaxed);
        let hwnd = *self.shared.hwnd.lock().unwrap();
        // Stop-Nachricht nur an ein lebendes Fenster posten (IsWindow-Guard,
        // siehe sys::valid) — nach Device-Lost kann der Render-Thread schon
        // weg sein und das HWND mit ihm.
        if hwnd != 0 && sys::valid(HWND(hwnd as isize as *mut _)) {
            unsafe { sys::post_stop(HWND(hwnd as isize as *mut _)) };
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

// ---------------------------------------------------------------------------
// Render-Thread
// ---------------------------------------------------------------------------

/// Besitzende Objekte des Render-Threads.
struct RenderState {
    /// Extra: fluidez AMD (antes que el dispositivo, como `sr`).
    fluidez: fluidez::Fluidez,
    /// Extra: RTX Video (antes que el dispositivo, como `sr`).
    rtx: rtx::RtxSink,
    /// Extra: si el monitor de la ventana está en HDR.
    vigia: chiaki_nvidia::hdr::Vigia,
    /// Extra: lo último que dijo `vigia` (se consulta con cada fotograma nuevo).
    monitor_hdr: bool,
    /// Extra: la swapchain no pudo pasar a HDR10 con un video HDR10: tone mapping a SDR.
    hdr10_fallo: bool,
    /// Superresolución AMD (primero: se suelta antes que el dispositivo).
    sr: amd_sr::SuperResolucion,
    d3d: D3d11,
    shaders: Shaders,
    nv12: Nv12Texture,
    rgba: RgbaTexture,
    /// Welche Shader-Input-Textur zuletzt aktualisiert wurde.
    active_source: ActiveSource,
}

#[derive(PartialEq, Clone, Copy)]
enum ActiveSource {
    Nv12,
    Rgba,
}

/// Render-Thread-Einstieg: erzeugt das FENSTER AUF DIESEM THREAD (posted
/// messages landen in der Queue des erzeugenden Threads!), dann Device etc.
fn render_thread_entry(overlay_title: &str, width: u32, height: u32, shared: Arc<SinkShared>) {
    match sys::create_window(width, height) {
        Ok(hwnd) => {
            *shared.hwnd.lock().unwrap() = hwnd.0 as isize;
            render_thread(hwnd, overlay_title, width, height, shared);
        }
        Err(err) => {
            tracing::error!("GPU-Sink: window creation failed: {err}");
            shared.lost.store(true, Ordering::Relaxed);
        }
    }
}

fn render_thread(
    hwnd: HWND,
    _overlay_title: &str, // via shared.overlay_title (Follow-Tick)
    video_w: u32,
    video_h: u32,
    shared: Arc<SinkShared>,
) {
    // D3D11-Setup; die Input-Texturen bekommen die angeforderte Video-Größe
    // (VSR: Output-Dims, sonst Stream-Dims). Vor dem Fix stand hier ein
    // 1280x720-Hardcode — die BGRA-Interop-Textur war dann kleiner als der
    // VSR-Output, der SDK-Transfer beschnitt ihn oben-links (2x/3x-Zoom-Bug).
    let mut state = match build_state(hwnd, video_w, video_h) {
        Ok(state) => {
            *shared.device_ptr.lock().unwrap() = sys::device_raw(&state.d3d) as usize;
            *shared.context_ptr.lock().unwrap() = sys::context_raw(&state.d3d) as usize;
            *shared.bgra_tex_ptr.lock().unwrap() = state.rgba.texture.as_raw() as usize;
            // COM-Referenzen (+1) im Shared-State: Handles (Media-Thread)
            // halten Device/Context/RGBA-Textur so über das Render-Thread-
            // Ende hinaus am Leben (Teardown-Race, siehe SinkShared).
            *shared.device_ref.lock().unwrap() = Some(state.d3d.device.clone());
            *shared.context_ref.lock().unwrap() = Some(state.d3d.context.clone());
            *shared.bgra_ref.lock().unwrap() = Some(state.rgba.texture.clone());
            Some(state)
        }
        Err(err) => {
            tracing::error!("GPU-Sink: setup failed: {err} — falling back to the CPU path");
            shared.lost.store(true, Ordering::Relaxed);
            return;
        }
    };
    let state = state.as_mut().expect("state just built");

    unsafe { sys::set_timer(hwnd, 1, 50) };

    // Erst-Present: definiertes schwarzes Bild (NV12-Textur ist nullgesetzt →
    // Shader-clampet auf Schwarz), bevor der erste echte Frame eintrifft —
    // sonst könnte ein uninitialisierter Backbuffer sichtbar werden.
    {
        let zoom = *shared.zoom.lock().unwrap();
        let zoom_factor = *shared.zoom_factor.lock().unwrap();
        let _ = sys::draw_and_present(
            &state.d3d,
            &state.shaders,
            DrawSource::Nv12(&state.nv12.srv_y, &state.nv12.srv_uv),
            texture_size_of(&state.nv12.texture).unwrap_or((1280, 720)),
            zoom.into(),
            zoom_factor,
            0,
        );
    }

    let mut msg = MSG::default();
    let mut follow_visible = false;
    // Present-Kadenz-Buchhaltung (Render-Thread-lokal).
    let mut last_present: Option<Instant> = None;
    // Extra: hora del submit del fotograma tomado que todavía no llegó a un Present.
    let mut envio_pendiente: Option<u64> = None;
    let (mut latencia_ema_us, mut latencia_max_us) = (0u64, 0u64);
    let mut present_dt_ema_us: u64 = 0;
    let mut present_jitter_ema_us: u64 = 0;
    let mut present_dt_min_us: u64 = 0;
    let mut present_dt_max_us: u64 = 0;
    // Extra: reloj de alta resolución para el fotograma real que va tras la intermedia.
    let reloj = fluidez::Reloj::nuevo();
    'loop_: loop {
        // Blockierend auf Nachrichten; WM_APP_FRAME/WM_TIMER/WM_APP_STOP. Extra: con la fluidez
        // AMD, también hasta la hora del fotograma real pendiente (`toca_real`).
        let toca_real = match fluidez::esperar(&mut msg, state.fluidez.proximo(), reloj.as_ref()) {
            fluidez::Espera::Salir => break, // WM_QUIT
            fluidez::Espera::Plazo => true,
            fluidez::Espera::Mensaje => {
                sys::translate_and_dispatch(&msg);
                false
            }
        };
        // Stop-Flag VOR dem Follow-Tick prüfen: der Tick (Overlay-Geometrie/
        // Z-Ordnung, sys::set_pos_below/hide_window/…) endet damit BEVOR der
        // Teardown das Overlay-Fenster (gpui) oder das Sink-Fenster anrührt;
        // die sys-Helfer prüfen zusätzlich selbst per IsWindow (sys::valid).
        if shared.stopping.load(Ordering::Relaxed) {
            break 'loop_;
        }
        let is_frame = !toca_real && msg.message == sys::WM_APP_FRAME;
        let is_timer = !toca_real && msg.message == windows::Win32::UI::WindowsAndMessaging::WM_TIMER;
        if !is_frame && !is_timer && !toca_real {
            continue;
        }

        // Kein Burst-Drain: Der Media-Thread meldet JEDEN angezeigten Frame
        // (VSR-Interop schreibt pro Frame in die RGBA-Textur, siehe
        // sessions.rs) — jede Nachricht ist ein eigenes Bild. Kollidiert das
        // Zeichnen mit dem Schreibvorgang des nächsten Frames, serialisiert
        // der interop_lock (unterhalb, RGBA-Quelle).

        // --- Follow-Tick: Overlay-Fenster verfolgen (Geometrie + Z-Ordnung).
        let mut follow_resized = false;
        {
            let d3d = &mut state.d3d;
            // Extra: a la hora del fotograma real, sin seguir al overlay (va justo).
            let seguir = if toca_real { Ok(false) } else { follow_tick(hwnd, &shared, d3d, &mut follow_visible) };
            match seguir {
                Ok(resized) => {
                    follow_resized = resized;
                    if resized {
                        shared.stats.resizes.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Err(err) => {
                    tracing::error!("GPU-Sink: resize/geometry error: {err}");
                    if let Some(reason) = sys::device_removed_reason(&state.d3d.device) {
                        tracing::error!(
                            "GPU-Sink: device removed ({reason}) — falling back to the CPU path"
                        );
                        shared.lost.store(true, Ordering::Relaxed);
                        break 'loop_;
                    }
                }
            }
        }

        // --- Frame verarbeiten (falls einer da ist).
        let mut dirty = false;
        let mut nv12_nuevo = false;
        let input = if toca_real {
            None
        } else {
            let mut slot = shared.slot.lock().unwrap();
            let input = slot.take();
            if input.is_some() {
                envio_pendiente = Some(shared.submit_us.load(Ordering::Relaxed));
            }
            input
        };
        match input {
            Some(FrameInput::Cpu(frame)) => {
                let result = handle_cpu_frame(&shared, state, frame);
                dirty |= result;
                nv12_nuevo = result;
            }
            Some(FrameInput::D3d11 { texture, array_index, tam }) => {
                let result = handle_d3d11_frame(&shared, state, texture, array_index, tam);
                dirty |= result;
                nv12_nuevo = result;
            }
            Some(FrameInput::RgbaReady) => {
                state.sr.invalidar();
                state.rtx.invalidar(); // Extra
                state.fluidez.apagar(); // Extra
                state.active_source = ActiveSource::Rgba;
                shared.stats.rgba_presents.fetch_add(1, Ordering::Relaxed);
                dirty = true;
            }
            None => {}
        }

        // Extra: fluidez AMD. Decide qué se muestra con el fotograma nuevo: él mismo, la
        // intermedia (y él a la hora de `proximo`) o nada (repetido, con el real pendiente).
        let mut mostrar = fluidez::Mostrar::Real;
        if nv12_nuevo {
            let pq = chiaki_media::colorimetria::actual().pq;
            if shared.fluidez.load(Ordering::Relaxed) && !pq && !rtx::es_p010(&state.nv12.texture) {
                let video = texture_size_of(&state.nv12.texture).unwrap_or((0, 0));
                let hz = state.fluidez.hz_monitor(hwnd);
                mostrar = state.fluidez.llega(
                    &state.d3d.device,
                    &state.d3d.context,
                    &state.shaders.vs,
                    &state.nv12,
                    video,
                    hz,
                );
            } else {
                state.fluidez.apagar();
            }
            shared.fluidez_estado.store(state.fluidez.estado() as u8, Ordering::Relaxed);
            shared.fluidez_fps.store(state.fluidez.fps(), Ordering::Relaxed);
            if mostrar == fluidez::Mostrar::Nada {
                dirty = false;
            }
        }
        if toca_real {
            state.fluidez.toca();
            dirty = true;
        }

        // Superresolución AMD del fotograma NV12 nuevo (si está pedida y amplía). Extra: o de lo
        // que va a mostrar la fluidez AMD (la intermedia, o el fotograma real a su hora).
        if (nv12_nuevo && mostrar != fluidez::Mostrar::Nada) || toca_real {
            // Extra: no con HDR10 (PQ): AMD VideoSR es para SDR.
            if shared.amd_sr.load(Ordering::Relaxed) && !chiaki_media::colorimetria::actual().pq {
                let zoom: sys::ZoomMode = (*shared.zoom.lock().unwrap()).into();
                let video = texture_size_of(&state.nv12.texture).unwrap_or((0, 0));
                let ventana = (state.d3d.width, state.d3d.height);
                let fuente = state.fluidez.medio().unwrap_or(&state.nv12);
                state.sr.procesar(&state.d3d.device, &state.d3d.context, fuente, video, ventana, zoom);
            } else {
                state.sr.apagar();
            }
            shared.amd_sr_estado.store(state.sr.estado() as u8, Ordering::Relaxed);
        }

        if nv12_nuevo {            // Extra: RTX Video (NVIDIA) del fotograma NV12 nuevo: superresolución si amplía y
            // HDR10 si el monitor de la ventana está en HDR.
            let monitor_hdr = state.vigia.consultar(hwnd.0 as isize).is_some_and(|m| m.hdr);
            state.monitor_hdr = monitor_hdr;
            let pedido = rtx::Pedido {
                vsr: shared.rtx_vsr.load(Ordering::Relaxed),
                hdr: shared.rtx_hdr.load(Ordering::Relaxed) && monitor_hdr,
            };
            let zoom: sys::ZoomMode = (*shared.zoom.lock().unwrap()).into();
            let video = texture_size_of(&state.nv12.texture).unwrap_or((0, 0));
            let ventana = (state.d3d.width, state.d3d.height);
            state.rtx.procesar(&state.d3d.device, &state.d3d.context, &state.nv12, video, ventana, zoom, pedido);
            shared.rtx_estado.store(state.rtx.estado() as u8, Ordering::Relaxed);
        }

        // Extra: la swapchain en HDR10 mientras se dibuje HDR10: la salida HDR de RTX Video, o el
        // HDR de la PS5 (PQ) en un monitor con HDR. En un monitor SDR, el HDR de la PS5 va con
        // tone mapping.
        let pq = state.active_source == ActiveSource::Nv12 && chiaki_media::colorimetria::actual().pq;
        let quiere_hdr = if pq {
            state.monitor_hdr && !state.hdr10_fallo
        } else {
            state.rtx.salida_hdr()
        };
        if quiere_hdr != state.d3d.hdr10 {
            if let Err(err) = sys::set_hdr10(&mut state.d3d, quiere_hdr) {
                tracing::warn!("GPU-Sink: could not switch the swapchain to HDR10={quiere_hdr}: {err}");
                if quiere_hdr && pq {
                    state.hdr10_fallo = true;
                } else if quiere_hdr {
                    state.rtx.sin_hdr();
                }
            } else if pq {
                tracing::info!(
                    "GPU-Sink: video HDR10 de la consola {}",
                    if quiere_hdr { "en HDR10" } else { "con tone mapping a SDR" }
                );
            }
        }

        if follow_resized {
            // Nach Resize: Backbuffer ist leer → einmal sofort zeichnen, damit
            // kein schwarzes Flackern zwischen Resize und nächstem Frame bleibt.
            let zoom = *shared.zoom.lock().unwrap();
            let zoom_factor = *shared.zoom_factor.lock().unwrap();
            let (source, desc) = current_source(state);
            let _ = sys::draw_and_present(
                &state.d3d,
                &state.shaders,
                source,
                desc,
                zoom.into(),
                zoom_factor,
                shared.vsync.load(Ordering::Relaxed) as u32,
            );
        }

        if dirty {
            // Frame-Pacing (settings/frame_pacing): Liegt der letzte Present
            // KÜRZER als eine Frame-Periode zurück (Burst-Paar), warten wir
            // bis zum nächsten Takt, bevor gezeichnet wird — die Anzeige-
            // Kadenz folgt dem 1/FPS-Raster statt der Burst-Ankunft
            // (Frame-Mixer-Verhalten des C++-libplacebo-Pfads). Bei Hunger
            // (Abstand ≥ Periode) wird sofort präsentiert. Bewusst VOR dem
            // interop_lock: während des Wartens darf der Media-Thread den
            // nächsten Frame schreiben.
            // Extra: con la fluidez AMD activa, el ritmo lo pone ella (intermedia y real).
            if shared.paced.load(Ordering::Relaxed) && state.fluidez.estado() != fluidez::EstadoFluidez::Activa {
                let period_us = shared.frame_period_us.load(Ordering::Relaxed).max(1_000) as u64;
                let now = Instant::now();
                let since_present = last_present
                    .map(|t| now.duration_since(t).as_micros() as u64)
                    .unwrap_or(period_us);
                if since_present < period_us {
                    let wait_us = period_us - since_present;
                    // Grob schlafen, den letzten Millimeter activ spin
                    // (Windows-Timer-Auflösung ist nicht immer fein genug).
                    if wait_us > 1_500 {
                        std::thread::sleep(Duration::from_micros(wait_us - 1_000));
                    }
                    let target = Instant::now() + Duration::from_micros(wait_us.min(1_000));
                    while Instant::now() < target {
                        std::hint::spin_loop();
                    }
                }
            }
            let started = Instant::now();
            let zoom = *shared.zoom.lock().unwrap();
            let zoom_factor = *shared.zoom_factor.lock().unwrap();
            // Video-Auflösung für den Letterbox-Viewport aus der Input-Textur
            // der AKTUELLEN Quelle (RGBA-Pfad: die BGRA-Interop-Textur — nicht
            // die NV12-Textur, die im Interop-Modus nie Frames sieht; mit
            // superresolución AMD: su salida).
            let (source, desc) = current_source(state);
            let sync_interval = shared.vsync.load(Ordering::Relaxed) as u32;
            // RGBA-Quelle: Zeichnen+Present unter interop_lock — der Media-
            // Thread schreibt JEDEN Frame per CUDA-Interop in DIESE Textur;
            // ohne Lock würde der nächste Schreibvorgang mitten im Draw
            // laufen (Texture-Tear).
            let _interop_guard = match state.active_source {
                ActiveSource::Rgba => Some(shared.interop_lock.lock().unwrap()),
                ActiveSource::Nv12 => None,
            };
            match sys::draw_and_present(&state.d3d, &state.shaders, source, desc, zoom.into(), zoom_factor, sync_interval)
            {
                Ok(()) => {
                    shared.stats.frames_presented.fetch_add(1, Ordering::Relaxed);
                    let us = started.elapsed().as_micros() as u64;
                    shared.stats.last_draw_us.store(us, Ordering::Relaxed);
                    if let Some(envio) = envio_pendiente.take() {
                        let espera = shared.ahora_us().saturating_sub(envio);
                        // Extra: informe de rendimiento (solo cuenta si se está midiendo).
                        chiaki_media::medicion::cuadro(Some(Duration::from_micros(espera)));
                        (latencia_ema_us, latencia_max_us) = acumular_latencia(latencia_ema_us, latencia_max_us, espera);
                        let s = &shared.stats;
                        s.submit_to_present_ema_us.store(latencia_ema_us.min(u32::MAX as u64) as u32, Ordering::Relaxed);
                        s.submit_to_present_max_us.store(latencia_max_us.min(u32::MAX as u64) as u32, Ordering::Relaxed);
                    }
                    // Kadenz: Present-Abstand messen (Pace-Jitter ist die
                    // sichtbare Größe bei Mikro-Ruckeln — Logs im Debug-Overlay).
                    let now = Instant::now();
                    if let Some(prev) = last_present {
                        let dt_us = now.duration_since(prev).as_micros() as u64;
                        present_dt_ema_us = if present_dt_ema_us == 0 {
                            dt_us
                        } else {
                            present_dt_ema_us * 9 / 10 + dt_us / 10
                        };
                        let jitter = dt_us.abs_diff(present_dt_ema_us);
                        present_jitter_ema_us =
                            if present_jitter_ema_us == 0 { jitter } else { present_jitter_ema_us * 9 / 10 + jitter / 10 };
                        present_dt_min_us = if present_dt_min_us == 0 {
                            dt_us.min(u32::MAX as u64)
                        } else {
                            present_dt_min_us.min(dt_us)
                        };
                        present_dt_max_us = present_dt_max_us.max(dt_us);
                        shared
                            .stats
                            .present_dt_ema_us
                            .store(present_dt_ema_us.min(u32::MAX as u64) as u32, Ordering::Relaxed);
                        shared
                            .stats
                            .present_jitter_ema_us
                            .store(present_jitter_ema_us.min(u32::MAX as u64) as u32, Ordering::Relaxed);
                        shared
                            .stats
                            .present_dt_min_us
                            .store(present_dt_min_us.min(u32::MAX as u64) as u32, Ordering::Relaxed);
                        shared
                            .stats
                            .present_dt_max_us
                            .store(present_dt_max_us.min(u32::MAX as u64) as u32, Ordering::Relaxed);
                        if dt_us < 4000 {
                            shared.stats.present_too_fast.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    last_present = Some(now);
                }
                Err(err) => {
                    tracing::error!("GPU-Sink: draw/present failed: {err}");
                    if let Some(reason) = sys::device_removed_reason(&state.d3d.device) {
                        tracing::error!(
                            "GPU-Sink: device removed ({reason}) — falling back to the CPU path"
                        );
                        shared.lost.store(true, Ordering::Relaxed);
                        break 'loop_;
                    }
                }
            }
        }
    }

    tracing::info!("GPU-Sink: render thread stopped");
}

/// CPU-NV12: Textur-Größe prüfen (Session-Auflösungswechsel → neu bauen),
/// dann UpdateSubresource beider Planes.
fn handle_cpu_frame(shared: &Arc<SinkShared>, state: &mut RenderState, frame: NV12Frame) -> bool {
    let (w, h) = (frame.width, frame.height);
    let (y, uv) = (frame.y_plane(), frame.uv_plane());
    let (ys, uvs) = (frame.y_stride, frame.uv_stride);
    let started = Instant::now();
    let rebuild = texture_size_of(&state.nv12.texture) != Some((w, h)) || rtx::es_p010(&state.nv12.texture);
    if rebuild {
        match recreate_nv12(state, w, h, false) {
            Ok(()) => {}
            Err(err) => {
                tracing::error!("GPU-Sink: NV12 texture rebuild failed: {err}");
                return false;
            }
        }
    }
    let result = unsafe {
        sys::update_nv12(&state.d3d.context, &state.nv12.texture, y, ys, uv, uvs, w, h)
    };
    match result {
        Ok(()) => {
            state.active_source = ActiveSource::Nv12;
            shared.stats.cpu_uploads.fetch_add(1, Ordering::Relaxed);
            let us = started.elapsed().as_micros() as u64;
            shared.stats.last_draw_us.store(us, Ordering::Relaxed);
            true
        }
        Err(err) => {
            tracing::error!("GPU-Sink: NV12 upload failed: {err}");
            false
        }
    }
}

/// D3D11VA-Frame: GPU-GPU-Kopie der beiden Planes in die eigene NV12-Textur.
/// Safety-Vertrag siehe `FrameInput::D3d11` / Modul-Doku (Quelle 2).
fn handle_d3d11_frame(
    shared: &Arc<SinkShared>,
    state: &mut RenderState,
    texture: *mut std::os::raw::c_void,
    array_index: u32,
    tam: Option<(u32, u32)>, // Extra: tamaño real del video (sin el relleno de la superficie)
) -> bool {
    use windows::core::Interface;
    // Textur-Größe an die Quelltextur angleichen (Fall: Session-Wechsel).
    let src: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D =
        unsafe { Interface::from_raw(texture.cast()) };
    let mut desc = windows::Win32::Graphics::Direct3D11::D3D11_TEXTURE2D_DESC::default();
    unsafe { src.GetDesc(&mut desc) };
    // Extra: la textura propia mide lo que el video, no la superficie alineada (copy_d3d11_nv12
    // copia lo que cabe: la parte de arriba a la izquierda).
    let (w, h) = match tam {
        Some((w, h)) if w >= 2 && h >= 2 => (w.min(desc.Width) & !1, h.min(desc.Height) & !1),
        _ => (desc.Width, desc.Height),
    };
    // Extra: HDR (HEVC Main10) llega en P010: la textura propia en el mismo formato.
    let p010 = desc.Format == windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_P010;
    if texture_size_of(&state.nv12.texture) != Some((w, h)) || rtx::es_p010(&state.nv12.texture) != p010 {
        if let Err(err) = recreate_nv12(state, w, h, p010) {
            tracing::error!("GPU-Sink: NV12 texture rebuild failed: {err}");
            std::mem::forget(src); // Leihe — kein Release.
            return false;
        }
    }
    unsafe { sys::copy_d3d11_nv12(&state.d3d.context, &src, array_index, &state.nv12.texture) };
    // Wir LEIHEN die Textur nur (Besitz bleibt beim Decoder) → Wrapper ohne
    // Release fallen lassen.
    std::mem::forget(src);
    state.active_source = ActiveSource::Nv12;
    shared.stats.d3d11_copies.fetch_add(1, Ordering::Relaxed);
    true
}

fn texture_size_of(tex: &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D) -> Option<(u32, u32)> {
    let mut desc = windows::Win32::Graphics::Direct3D11::D3D11_TEXTURE2D_DESC::default();
    unsafe { tex.GetDesc(&mut desc) };
    Some((desc.Width, desc.Height))
}

/// Größe der Shader-Input-Textur der AKTUELLEN Quelle — Grundlage für die
/// Letterbox-Mathe (`draw_and_present`). Im RGBA-Interop-Modus zählt die
/// BGRA-Textur, nicht die NV12-Textur.
fn active_texture_size(state: &RenderState) -> Option<(u32, u32)> {
    match state.active_source {
        ActiveSource::Nv12 => texture_size_of(&state.nv12.texture),
        ActiveSource::Rgba => texture_size_of(&state.rgba.texture),
    }
}

/// Qué dibujar y con qué tamaño: la salida de la superresolución AMD si el último fotograma
/// pasó por ella; si no, la textura de la fuente activa.
fn current_source(state: &RenderState) -> (DrawSource<'_>, (u32, u32)) {
    let pq = chiaki_media::colorimetria::actual().pq; // Extra: HDR10 de la consola
    if state.active_source == ActiveSource::Nv12 {
        // Extra: la salida de RTX Video, si el último fotograma pasó por ella; si es HDR10 y la
        // swapchain no, con tone mapping.
        if let Some((fuente, tam)) = state.rtx.fuente() {
            return match fuente {
                DrawSource::Rgba(srv) if state.rtx.salida_hdr() && !state.d3d.hdr10 => (DrawSource::RgbaPq(srv), tam),
                otra => (otra, tam),
            };
        }
        if let (Some(sr), false) = (state.sr.fuente(), pq) {
            return sr;
        }
        // Extra: la intermedia de la fluidez AMD, mientras se muestra.
        if let (Some(medio), false) = (state.fluidez.fuente(), pq) {
            return medio;
        }
    }
    let source = match state.active_source {
        // Extra: HDR10 (PQ) en P010 o, por CPU, en NV12.
        ActiveSource::Nv12 if pq => {
            DrawSource::YuvPq(&state.nv12.srv_y, &state.nv12.srv_uv, rtx::es_p010(&state.nv12.texture))
        }
        ActiveSource::Nv12 => DrawSource::Nv12(&state.nv12.srv_y, &state.nv12.srv_uv),
        ActiveSource::Rgba => DrawSource::Rgba(&state.rgba.srv),
    };
    (source, active_texture_size(state).unwrap_or((1280, 720)))
}

fn recreate_nv12(state: &mut RenderState, w: u32, h: u32, p010: bool) -> SysResult<()> {
    // Extra: P010 para el HDR de la consola (HEVC Main10).
    let nv12 = if p010 {
        sys::create_p010_texture(&state.d3d.device, w, h)?
    } else {
        sys::create_nv12_texture(&state.d3d.device, w, h)?
    };
    state.nv12 = nv12;
    Ok(())
}

/// Folgt dem Overlay-Fenster: Geometrie + Z-Ordnung. Liefert Ok(true), wenn
/// die Swapchain wegen Größenänderung neu dimensioniert wurde.
fn follow_tick(
    hwnd: HWND,
    shared: &SinkShared,
    d3d: &mut D3d11,
    follow_visible: &mut bool,
) -> SysResult<bool> {
    let Some(overlay) = sys::find_window_by_title(&shared.overlay_title) else {
        if *follow_visible {
            unsafe { sys::hide_window(hwnd) };
            *follow_visible = false;
        }
        return Ok(false);
    };
    let Some((x, y, w, h)) = sys::client_rect_screen(overlay) else {
        return Ok(false);
    };
    if w == 0 || h == 0 {
        return Ok(false);
    }
    unsafe { sys::show_window_no_activate(hwnd) };
    *follow_visible = true;
    unsafe { sys::set_pos_below(hwnd, overlay, x, y, w, h) };

    let mut resized = false;
    if (w, h) != (d3d.width, d3d.height) {
        sys::resize_swap_chain(d3d, w, h)?;
        resized = true;
    }
    Ok(resized)
}

fn build_state(hwnd: HWND, video_w: u32, video_h: u32) -> SysResult<RenderState> {
    let d3d = sys::create_device_and_swapchain(hwnd, video_w, video_h)
        .map_err(|e| SysError::Message(format!("create_device_and_swapchain: {e}")))?;
    let shaders = sys::create_shaders(&d3d.device)
        .map_err(|e| SysError::Message(format!("create_shaders: {e}")))?;
    let nv12 = sys::create_nv12_texture(&d3d.device, video_w, video_h)
        .map_err(|e| SysError::Message(format!("create_nv12_texture: {e}")))?;
    let rgba = sys::create_rgba_texture(&d3d.device, video_w, video_h)
        .map_err(|e| SysError::Message(format!("create_rgba_texture: {e}")))?;
    Ok(RenderState {
        fluidez: fluidez::Fluidez::new(),        // Extra
        rtx: rtx::RtxSink::new(),                 // Extra
        vigia: chiaki_nvidia::hdr::Vigia::new(), // Extra
        monitor_hdr: false,                      // Extra
        hdr10_fallo: false,                      // Extra
        sr: amd_sr::SuperResolucion::new(),
        d3d,
        shaders,
        nv12,
        rgba,
        active_source: ActiveSource::Nv12,
    })
}

#[cfg(test)]
mod tests {
    use super::acumular_latencia;

    #[test]
    fn latencia_submit_present_ema_y_maximo() {
        // La primera medida es la EMA; después pesa 1/10 y el máximo no baja.
        let (ema, max) = acumular_latencia(0, 0, 900);
        assert_eq!((ema, max), (900, 900));
        let (ema, max) = acumular_latencia(ema, max, 1900);
        assert_eq!((ema, max), (1000, 1900));
        let (ema, max) = acumular_latencia(ema, max, 0);
        assert_eq!((ema, max), (900, 1900));
    }
}
