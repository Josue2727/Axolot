//! VideoPresenter: stellt NV12-Frames als GPUI-Texturen dar (Spike-S1-Pfad).
//!
//! Architektur (Pfad "(a) RenderImage-Upload"):
//! 1. Decoder-/Producer-Thread: [`VideoPresenter::set_frame`] legt den aktuellen
//!    [`NV12Frame`] in einer 1-Frame-Queue ab (überschreibt, zählt verworfene).
//! 2. GPUI-Render-Thread: [`VideoPresenter::take_image`] holt den neuesten Frame,
//!    konvertiert NV12→BGRA (CPU), verpackt ihn als `Arc<gpui::RenderImage>`
//!    (`image::Frame` → Polychrom-Atlas, `DXGI_FORMAT_B8G8R8A8_UNORM`) und gibt
//!    das alte Bild über `Window::drop_image` wieder frei (der GPUI-Sprite-Atlas
//!    räumt nichts selbst auf — ohne `drop_image` wächst die VRAM-Nutzung mit
//!    jedem Frame).
//! 3. [`VideoFrameElement`] zeichnet das Bild via `Window::paint_image` und misst
//!    die Zeit dafür (Atlas-Upload via UpdateSubresource + Szene-Insert).
//!
//! Bekannte API-Grenze (gpui 0.2.2): `RenderImage` erlaubt kein In-Place-Update
//! eines bestehenden Atlas-Tiles (Daten privat, Tile-Key = `ImageId`); jede
//! Frame-Aktualisierung ist daher ein neues Tile + Upload + Freigabe. Genau
//! dieser Overhead wird im Spike gemessen.

use crate::nv12::NV12Frame;
use gpui::{
    App, Bounds, Corners, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId,
    Pixels, RenderImage, Style, Window, prelude::*, relative,
};
use image::{Frame as ImageFrame, RgbaImage};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};
use tracing::warn;

// ---------------------------------------------------------------------------
// Statistik-Sammlung
// ---------------------------------------------------------------------------

/// Zeit-Messreihe (Mikrosekunden) mit Perzentil-Auswertung.
#[derive(Default)]
pub struct Samples {
    samples: Mutex<Vec<u32>>,
}

const MAX_SAMPLES: usize = 250_000;

impl Samples {
    fn record(&self, elapsed: Duration) {
        let us = u32::try_from(elapsed.as_nanos() / 1_000).unwrap_or(u32::MAX);
        let mut samples = self.samples.lock().unwrap();
        if samples.len() < MAX_SAMPLES {
            samples.push(us);
        }
    }

    fn clear(&self) {
        self.samples.lock().unwrap().clear();
    }

    /// Perzentil-Zusammenfassung (sortiert eine Kopie; für Statistik-Abfragen OK).
    pub fn summary(&self) -> SampleSummary {
        let samples = self.samples.lock().unwrap();
        SampleSummary::from_samples(&samples)
    }
}

/// Zusammenfassung einer Messreihe (Zeiten in Mikrosekunden).
#[derive(Debug, Clone, Copy, Default)]
pub struct SampleSummary {
    pub count: usize,
    pub mean_us: f64,
    pub p50_us: u32,
    pub p95_us: u32,
    pub p99_us: u32,
    pub max_us: u32,
}

impl SampleSummary {
    fn from_samples(samples: &[u32]) -> Self {
        if samples.is_empty() {
            return Self::default();
        }
        let mut sorted: Vec<u32> = samples.to_vec();
        sorted.sort_unstable();
        let count = sorted.len();
        let percentile = |p: f64| sorted[((count as f64 - 1.0) * p).round() as usize];
        Self {
            count,
            mean_us: sorted.iter().map(|&v| v as f64).sum::<f64>() / count as f64,
            p50_us: percentile(0.50),
            p95_us: percentile(0.95),
            p99_us: percentile(0.99),
            max_us: sorted[count - 1],
        }
    }
}

/// Interne Zähler + Messreihen des Presenters (von Element und Presenter geteilt).
#[derive(Default)]
pub(crate) struct PresenterStats {
    frames_generated: AtomicU64,
    frames_dropped: AtomicU64,
    frames_presented: AtomicU64,
    conversion_errors: AtomicU64,
    alloc_us: Samples,
    conversion_us: Samples,
    wrap_us: Samples,
    paint_us: Samples,
    drop_image_us: Samples,
}

/// Snapshot der Presenter-Statistik für eine Messphase.
#[derive(Debug, Clone, Copy, Default)]
pub struct PresenterStatsSnapshot {
    pub frames_generated: u64,
    pub frames_dropped: u64,
    pub frames_presented: u64,
    pub conversion_errors: u64,
    pub alloc_us: SampleSummary,
    pub conversion_us: SampleSummary,
    pub wrap_us: SampleSummary,
    pub paint_us: SampleSummary,
    pub drop_image_us: SampleSummary,
}

impl PresenterStats {
    pub(crate) fn record_paint(&self, elapsed: Duration) {
        self.paint_us.record(elapsed);
    }
}

// ---------------------------------------------------------------------------
// VideoPresenter
// ---------------------------------------------------------------------------

/// Präsentiert NV12-Frames in einem GPUI-Fenster als Texturen.
///
/// `Clone` teilt dieselbe innere Struktur — Producer-Thread und GPUI-View
/// halten je einen Klon.
#[derive(Clone)]
pub struct VideoPresenter {
    inner: Arc<PresenterInner>,
}

struct PresenterInner {
    width: u32,
    height: u32,
    /// Extra (Linux): el video se dibuja en la GPU dentro del renderer de gpui (ver
    /// `docs/VIDEO-GPU-LINUX.md`); los fotogramas NV12 no se convierten a BGRA en la CPU.
    gpu: bool,
    #[cfg(target_os = "linux")]
    cola_gpu: Mutex<Option<Arc<gpui::SurfaceFrame>>>,
    #[cfg(target_os = "linux")]
    anterior_gpu: Mutex<Option<Arc<gpui::SurfaceFrame>>>,
    queue: Mutex<Option<Arc<RenderImage>>>,
    previous: Mutex<Option<Arc<RenderImage>>>,
    /// Wiederverwendbare BGRA-Buffer (groß, Page-Commit-teuer — 16 MB @4K
    /// jedes Frame neu zu allokieren verursacht sichtbare Stalls).
    pool: Mutex<Vec<Vec<u8>>>,
    stats: Arc<PresenterStats>,
}

impl VideoPresenter {
    /// Neuer Presenter für eine feste Videoauflösung.
    pub fn new(width: u32, height: u32) -> Self {
        Self::new_con(width, height, false)
    }

    /// Extra (Linux): como [`VideoPresenter::new`], eligiendo si el video va por la GPU. Fuera
    /// de Linux `gpu` no tiene efecto: siempre es el camino por CPU de siempre.
    pub fn new_con(width: u32, height: u32, gpu: bool) -> Self {
        let gpu = gpu && cfg!(target_os = "linux");
        if gpu {
            tracing::info!("Video presenter: NV12 drawn by the GPU inside the gpui renderer");
        }
        Self {
            inner: Arc::new(PresenterInner {
                width,
                height,
                gpu,
                #[cfg(target_os = "linux")]
                cola_gpu: Mutex::new(None),
                #[cfg(target_os = "linux")]
                anterior_gpu: Mutex::new(None),
                queue: Mutex::new(None),
                previous: Mutex::new(None),
                pool: Mutex::new(Vec::new()),
                stats: Arc::new(PresenterStats::default()),
            }),
        }
    }

    /// Videoauflösung (Breite, Höhe).
    pub fn size(&self) -> (u32, u32) {
        (self.inner.width, self.inner.height)
    }

    /// Legt den neuesten Frame ab (Producer-/Media-Thread) und konvertiert
    /// ihn DORT nach BGRA + `RenderImage`. Grund: die UI soll pro Videoframe
    /// nur noch Paint + `drop_image` machen — Konvertierung (parallel) und
    /// 16-MB-Allokation laufen parallel zur VSR-/Decode-Wartezeit statt im
    /// Render-Thread zu stehlen (FPS-Drops bei Bewegung).
    pub fn set_frame(&self, frame: NV12Frame) {
        self.inner.stats.frames_generated.fetch_add(1, Ordering::Relaxed);

        // Extra (Linux): por GPU el fotograma NV12 se entrega tal cual, sin pasar a BGRA.
        #[cfg(target_os = "linux")]
        let frame = if self.inner.gpu {
            match superficie_de(frame) {
                Ok(superficie) => {
                    let mut cola = self.inner.cola_gpu.lock().unwrap();
                    if cola.replace(Arc::new(superficie)).is_some() {
                        self.inner.stats.frames_dropped.fetch_add(1, Ordering::Relaxed);
                    }
                    return;
                }
                // Un fotograma raro (planos cortos): ese va por la CPU.
                Err(frame) => frame,
            }
        } else {
            frame
        };

        let alloc_start = Instant::now();
        let mut bgra = self
            .inner
            .pool
            .lock()
            .unwrap()
            .pop()
            .unwrap_or_else(|| vec![0u8; frame.bgra_len()]);
        self.inner.stats.alloc_us.record(alloc_start.elapsed());

        let conversion_start = Instant::now();
        let workers = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 8))
            .unwrap_or(4);
        let result = if frame.width * frame.height >= 1280 * 720 {
            crate::nv12::nv12_to_bgra_parallel(
                frame.y_plane(),
                frame.y_stride,
                frame.uv_plane(),
                frame.uv_stride,
                frame.width,
                frame.height,
                &mut bgra,
                workers,
            )
        } else {
            frame.to_bgra(&mut bgra)
        };
        if let Err(err) = result {
            warn!("NV12→BGRA conversion failed: {err}");
            self.inner.stats.conversion_errors.fetch_add(1, Ordering::Relaxed);
            return;
        }
        self.inner.stats.conversion_us.record(conversion_start.elapsed());

        // Der Buffer geht in den RenderImage-Frame über; der Pool füllt sich
        // über drop_image-Rückflüsse nicht selbst — Refill unten bei einem
        // frischen Frame, ältere Blöcke werden vom GPUI-Atlas konsumiert.
        let wrap_start = Instant::now();
        let Some(rgba) = RgbaImage::from_raw(frame.width, frame.height, bgra) else {
            return;
        };
        let image = Arc::new(RenderImage::new([ImageFrame::new(rgba)]));
        self.inner.stats.wrap_us.record(wrap_start.elapsed());

        let mut queue = self.inner.queue.lock().unwrap();
        if queue.replace(image).is_some() {
            self.inner.stats.frames_dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Holt den neuesten Frame, konvertiert ihn nach BGRA und verpackt ihn als
    /// `RenderImage`. Gibt das vorherige Bild im GPUI-Atlas frei. Wenn gerade
    /// kein neuer Frame ansteht, wird das zuletzt präsentierte Bild zurückgegeben
    /// (Re-Paint ohne Upload).
    ///
    /// Muss auf dem GPUI-Render-Thread laufen (`Window`-Zugriff).
    /// Nimmt das neueste (bereits auf dem Media-Thread konvertierte) Bild
    /// aus der Queue, gibt das vorherige im GPUI-Atlas frei und liefert das
    /// Bild zum Malen. Wenn kein neuer Frame ansteht, wird das zuletzt
    /// präsentierte Bild zurückgegeben (Re-Paint ohne Upload).
    ///
    /// Muss auf dem GPUI-Render-Thread laufen (`Window`-Zugriff).
    pub fn take_image(&self, window: &mut Window) -> Option<Arc<RenderImage>> {
        let image = self.inner.queue.lock().unwrap().take();
        let Some(image) = image else {
            return self.inner.previous.lock().unwrap().clone();
        };

        // Vorheriges Atlas-Tile freigeben (sonst VRAM-Wachstum)
        let drop_start = Instant::now();
        let previous = self.inner.previous.lock().unwrap().replace(image.clone());
        if let Some(previous) = previous {
            if let Err(err) = window.drop_image(previous) {
                warn!("drop_image failed: {err}");
            }
            self.inner.stats.drop_image_us.record(drop_start.elapsed());
        }

        self.inner.stats.frames_presented.fetch_add(1, Ordering::Relaxed);
        // Extra: informe de rendimiento (solo cuenta si se está midiendo).
        chiaki_media::medicion::cuadro(None);
        Some(image)
    }

    /// Extra (Linux): ¿el video va por la GPU?
    pub fn usa_gpu(&self) -> bool {
        self.inner.gpu
    }

    /// Extra: el fotograma más reciente para pintar, venga por la GPU (Linux) o como imagen
    /// de gpui (el camino por CPU, también el de reserva en Linux). Hilo de gpui.
    pub fn take_cuadro(&self, window: &mut Window) -> Option<Cuadro> {
        #[cfg(target_os = "linux")]
        if self.inner.gpu {
            let nuevo = self.inner.cola_gpu.lock().unwrap().take();
            let mut anterior = self.inner.anterior_gpu.lock().unwrap();
            if let Some(nuevo) = nuevo {
                self.inner.stats.frames_presented.fetch_add(1, Ordering::Relaxed);
                chiaki_media::medicion::cuadro(None);
                *anterior = Some(nuevo);
            }
            if let Some(superficie) = anterior.clone() {
                return Some(Cuadro::Superficie(superficie));
            }
            // Todavía no llegó ninguno por GPU: puede haber uno de reserva por CPU.
        }
        self.take_image(window).map(Cuadro::Imagen)
    }

    /// Element, das `image` in den GPUI-Frame malt (inkl. Upload-Messung).
    pub fn video_element(&self, image: Arc<RenderImage>) -> VideoFrameElement {
        VideoFrameElement {
            image,
            stats: Arc::clone(&self.inner.stats),
        }
    }

    /// Statistik-Snapshot der aktuellen Phase.
    pub fn stats(&self) -> PresenterStatsSnapshot {
        let stats = &self.inner.stats;
        PresenterStatsSnapshot {
            frames_generated: stats.frames_generated.load(Ordering::Relaxed),
            frames_dropped: stats.frames_dropped.load(Ordering::Relaxed),
            frames_presented: stats.frames_presented.load(Ordering::Relaxed),
            conversion_errors: stats.conversion_errors.load(Ordering::Relaxed),
            alloc_us: stats.alloc_us.summary(),
            conversion_us: stats.conversion_us.summary(),
            wrap_us: stats.wrap_us.summary(),
            paint_us: stats.paint_us.summary(),
            drop_image_us: stats.drop_image_us.summary(),
        }
    }

    /// Setzt alle Zähler und Messreihen zurück (Phasenwechsel).
    pub fn reset_stats(&self) {
        let stats = &self.inner.stats;
        stats.frames_generated.store(0, Ordering::Relaxed);
        stats.frames_dropped.store(0, Ordering::Relaxed);
        stats.frames_presented.store(0, Ordering::Relaxed);
        stats.conversion_errors.store(0, Ordering::Relaxed);
        stats.alloc_us.clear();
        stats.conversion_us.clear();
        stats.wrap_us.clear();
        stats.paint_us.clear();
        stats.drop_image_us.clear();
    }
}

// ---------------------------------------------------------------------------
// Video-Element
// ---------------------------------------------------------------------------

/// Extra: un fotograma listo para pintar.
#[derive(Clone)]
pub enum Cuadro {
    /// Imagen BGRA de gpui (camino por CPU).
    Imagen(Arc<RenderImage>),
    /// Linux: NV12 que el renderer de gpui sube a la GPU y convierte en su sombreador.
    #[cfg(target_os = "linux")]
    Superficie(Arc<gpui::SurfaceFrame>),
}

impl Cuadro {
    /// Ancho y alto del video en píxeles.
    pub fn tamano(&self) -> (f32, f32) {
        match self {
            Cuadro::Imagen(imagen) => {
                let t = imagen.size(0);
                (t.width.0 as f32, t.height.0 as f32)
            }
            #[cfg(target_os = "linux")]
            Cuadro::Superficie(s) => (s.width as f32, s.height as f32),
        }
    }

    /// Lo pinta en `destino` (hilo de gpui, fase de pintado).
    pub fn pintar(&self, destino: Bounds<Pixels>, window: &mut Window) {
        match self {
            Cuadro::Imagen(imagen) => {
                let _ = window.paint_image(destino, Corners::default(), imagen.clone(), 0, false);
            }
            #[cfg(target_os = "linux")]
            Cuadro::Superficie(s) => window.paint_surface(destino, s.clone(), color_actual()),
        }
    }
}

/// Linux: un fotograma NV12 como superficie de gpui, sin copiar los planos. Devuelve el
/// fotograma si sus planos no cuadran con su tamaño.
#[cfg(target_os = "linux")]
fn superficie_de(frame: NV12Frame) -> std::result::Result<gpui::SurfaceFrame, NV12Frame> {
    static SIGUIENTE: AtomicU64 = AtomicU64::new(1);
    let (Ok(y_stride), Ok(cb_cr_stride)) =
        (u32::try_from(frame.y_stride), u32::try_from(frame.uv_stride))
    else {
        return Err(frame);
    };
    let cb_cr_offset = frame.y_stride * frame.height as usize;
    let superficie = gpui::SurfaceFrame {
        id: SIGUIENTE.fetch_add(1, Ordering::Relaxed),
        width: frame.width,
        height: frame.height,
        data: frame.data,
        y_stride,
        cb_cr_offset,
        cb_cr_stride,
    };
    if superficie.is_valid() {
        Ok(superficie)
    } else {
        let gpui::SurfaceFrame { width, height, data, .. } = superficie;
        Err(NV12Frame {
            width,
            height,
            y_stride: y_stride as usize,
            uv_stride: cb_cr_stride as usize,
            data,
        })
    }
}

/// Linux: la conversión de color del stream y los ajustes de imagen en uso (viveza, nitidez,
/// brillo, contraste, gamma), en el formato del sombreador de superficies de gpui. Son los
/// mismos valores que usa el sink de Direct3D 11 en Windows.
#[cfg(target_os = "linux")]
pub fn color_actual() -> gpui::SurfaceColor {
    use crate::gpu_sink::sys;
    let c = chiaki_media::colorimetria::actual();
    let (rango, matriz) = chiaki_media::colorimetria::coeficientes(c);
    let (kr, kb) = c.matriz.kr_kb();
    let (brillo, contraste, gamma) = sys::ajuste();
    let (saturacion, temperatura, fxaa) = sys::grado();
    gpui::SurfaceColor {
        range: rango,
        matrix: matriz,
        extra: [sys::viveza(), sys::nitidez(), kr, kb],
        // Tramado siempre: evita las bandas al cuantizar a 8 bits.
        adjust: [brillo, contraste, gamma, 1.0],
        grade: [saturacion, temperatura, if fxaa { 1.0 } else { 0.0 }, 0.0],
    }
}

/// GPUI-Element, das ein `RenderImage` flächendeckend malt und die
/// `paint_image`-Zeit (Atlas-Upload + Szene-Insert) misst.
pub struct VideoFrameElement {
    image: Arc<RenderImage>,
    stats: Arc<PresenterStats>,
}

impl IntoElement for VideoFrameElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for VideoFrameElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        // Füll das Eltern-Element (das StreamView-div) komplett aus.
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        let layout_id = window.request_layout(style, [], cx);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let start = Instant::now();
        let result = window.paint_image(bounds, Corners::default(), self.image.clone(), 0, false);
        self.stats.record_paint(start.elapsed());
        if let Err(err) = result {
            warn!("paint_image failed: {err}");
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Fuera de Linux pedir GPU no cambia nada: siempre el camino por CPU.
    #[test]
    fn la_gpu_solo_existe_en_linux() {
        assert!(!VideoPresenter::new(1280, 720).usa_gpu());
        assert_eq!(VideoPresenter::new_con(1280, 720, true).usa_gpu(), cfg!(target_os = "linux"));
        assert!(!VideoPresenter::new_con(1280, 720, false).usa_gpu());
    }

    /// Linux: el fotograma NV12 pasa a superficie sin copiar los planos, con el croma donde
    /// termina la luma.
    #[cfg(target_os = "linux")]
    #[test]
    fn nv12_a_superficie_sin_copiar() {
        let mut frame = NV12Frame::with_strides(64, 36, 80, 96).unwrap();
        frame.data[0] = 7;
        let puntero = frame.data.as_ptr();
        let s = superficie_de(frame).expect("valid frame");
        assert!(s.is_valid());
        assert_eq!((s.width, s.height, s.y_stride, s.cb_cr_stride), (64, 36, 80, 96));
        assert_eq!(s.cb_cr_offset, 80 * 36);
        assert_eq!(s.data.as_ptr(), puntero, "the planes are moved, not copied");
        assert_eq!(s.y().len(), 80 * 36);
        assert_eq!(s.cb_cr().len(), 96 * 18);
        // Cada fotograma lleva un id distinto: así el renderer sabe cuándo subirlo.
        let otro = superficie_de(NV12Frame::new(64, 36).unwrap()).unwrap();
        assert_ne!(otro.id, s.id);
    }

    /// Linux: un fotograma con los planos cortos no va a la GPU; se devuelve para la CPU.
    #[cfg(target_os = "linux")]
    #[test]
    fn un_fotograma_cortado_vuelve_para_la_cpu() {
        let mut frame = NV12Frame::new(64, 36).unwrap();
        frame.data.truncate(100);
        let devuelto = superficie_de(frame).expect_err("truncated planes");
        assert_eq!((devuelto.width, devuelto.height, devuelto.data.len()), (64, 36, 100));
    }

    /// Linux: los ajustes de imagen llegan al sombreador con los mismos valores que en Windows.
    #[cfg(target_os = "linux")]
    #[test]
    fn color_con_los_ajustes_en_uso() {
        use crate::gpu_sink::sys;
        sys::set_viveza(0.25);
        sys::set_nitidez(0.5);
        sys::set_ajuste(0.1, 1.2, 0.9);
        sys::set_grado(1.5, -0.25, true);
        let c = color_actual();
        assert_eq!(c.grade, [1.5, -0.25, 1.0, 0.0]);
        sys::set_grado(1.0, 0.0, false);
        assert_eq!(c.extra[0], 0.25);
        assert_eq!(c.extra[1], 0.5);
        assert_eq!(&c.adjust[..3], &[0.1, 1.2, 0.9]);
        // Kr + Kb < 1 y los coeficientes de la matriz son positivos (el signo va en el sombreador).
        assert!(c.extra[2] > 0.0 && c.extra[3] > 0.0 && c.extra[2] + c.extra[3] < 1.0);
        assert!(c.matrix.iter().all(|m| *m > 0.0));
        sys::set_viveza(0.0);
        sys::set_nitidez(0.0);
        sys::set_ajuste(0.0, 1.0, 1.0);
    }
}
