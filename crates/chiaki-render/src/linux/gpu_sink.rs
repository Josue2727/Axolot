// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! Sink de video por GPU en Linux: **todavía no existe**. En Windows es una ventana propia con
//! una swapchain de D3D11 debajo de la de gpui; en Linux el video va por
//! [`crate::presenter::VideoPresenter`] (fotogramas NV12 → `RenderImage` de gpui, por CPU).
//!
//! Este módulo copia la API pública del de Windows para que la UI compile igual:
//! [`GpuSink::new`] siempre falla, así que la sesión cae al camino por CPU, y los ajustes de
//! imagen (viveza, nitidez, RTX, AMD) quedan sin efecto. Si cambia la API de Windows, hay que
//! cambiar también esta.

use std::fmt;
use std::os::raw::c_void;
use std::sync::Mutex;

use crate::nv12::NV12Frame;

/// Gewählter Skalierungsmodus (C window_type; default Fit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SinkZoom {
    #[default]
    Fit,
    Zoom,
    Stretch,
}

/// Werte-Snapshot der Sink-Statistik (en Linux, siempre en cero).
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

/// Anzeige-Konfiguration des Sinks (mismos campos que en Windows).
#[derive(Debug, Clone, Copy)]
pub struct GpuSinkConfig {
    pub vsync: bool,
    pub paced: bool,
    pub frame_period_us: u32,
    pub amd_sr: bool,
    pub rtx_vsr: bool,
    pub rtx_hdr: bool,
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

/// Handle del sink. En Linux no se puede obtener uno (no hay [`GpuSink`]); los métodos existen
/// para que el código de la sesión compile igual que en Windows.
#[derive(Clone)]
pub struct GpuSinkHandle {
    interop: std::sync::Arc<Mutex<()>>,
}

impl GpuSinkHandle {
    pub fn submit_cpu(&self, _frame: NV12Frame) {}

    /// # Safety
    /// Igual que en Windows (aquí no hace nada).
    pub unsafe fn submit_d3d11(&self, _texture: *mut c_void, _array_index: u32) {}

    /// # Safety
    /// Igual que en Windows (aquí no hace nada).
    pub unsafe fn submit_d3d11_tam(
        &self,
        _texture: *mut c_void,
        _array_index: u32,
        _ancho: u32,
        _alto: u32,
    ) {
    }

    pub fn submit_rgba_ready(&self) {}

    pub fn interop_lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.interop.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn rgba_texture(&self) -> *mut c_void {
        std::ptr::null_mut()
    }

    pub fn d3d11_device(&self) -> *mut c_void {
        std::ptr::null_mut()
    }

    pub fn d3d11_context(&self) -> *mut c_void {
        std::ptr::null_mut()
    }

    pub fn d3d11_device_addref(&self) -> *mut c_void {
        std::ptr::null_mut()
    }

    pub fn d3d11_context_addref(&self) -> *mut c_void {
        std::ptr::null_mut()
    }

    pub fn is_lost(&self) -> bool {
        true
    }

    pub fn set_vsync(&self, _vsync: bool) {}

    pub fn set_amd_sr(&self, _activa: bool) {}

    pub fn amd_sr_estado(&self) -> amd_sr::EstadoSr {
        amd_sr::EstadoSr::NoDisponible
    }

    pub fn set_rtx(&self, _vsr: bool, _hdr: bool) {}

    pub fn rtx_estado(&self) -> rtx::EstadoRtx {
        rtx::EstadoRtx::NoDisponible
    }

    pub fn set_fluidez(&self, _activa: bool) {}

    pub fn fluidez(&self) -> (fluidez::EstadoFluidez, u32) {
        (fluidez::EstadoFluidez::NoDisponible, 0)
    }

    pub fn stats_values(&self) -> SinkStatsValues {
        SinkStatsValues::default()
    }

    pub fn set_zoom(&self, _zoom: SinkZoom) {}

    pub fn set_zoom_factor(&self, _factor: f32) {}
}

/// Sink de video por GPU: en Linux nunca se crea (ver [`GpuSink::new`]).
pub struct GpuSink {
    handle: GpuSinkHandle,
}

impl GpuSink {
    /// Siempre `Err`: en Linux el video va por el presenter de gpui (CPU).
    pub fn new(
        _overlay_title: &str,
        _video_size: (u32, u32),
        _config: GpuSinkConfig,
    ) -> sys::SysResult<GpuSink> {
        Err(sys::SysError::Message(
            "GPU-Sink: not available on this platform (CPU presenter is used)".into(),
        ))
    }

    pub fn handle(&self) -> GpuSinkHandle {
        self.handle.clone()
    }

    pub fn stats_values(&self) -> SinkStatsValues {
        SinkStatsValues::default()
    }

    pub fn is_lost(&self) -> bool {
        true
    }
}

/// Superresolución AMD (AMF VideoSR): no hay AMF con los drivers libres de Linux (Mesa).
pub mod amd_sr {
    use std::time::Duration;

    /// Igual que en Windows.
    pub const QUIETO: Duration = Duration::from_millis(300);

    /// Estado para el HUD y las estadísticas.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    #[repr(u8)]
    pub enum EstadoSr {
        #[default]
        Apagada = 0,
        Preparando = 1,
        Activa = 2,
        SinAmpliar = 3,
        NoDisponible = 4,
    }

    impl EstadoSr {
        pub fn desde_u8(v: u8) -> EstadoSr {
            match v {
                1 => EstadoSr::Preparando,
                2 => EstadoSr::Activa,
                3 => EstadoSr::SinAmpliar,
                4 => EstadoSr::NoDisponible,
                _ => EstadoSr::Apagada,
            }
        }
    }
}

/// Fluidez AMD (AMF FRC): tampoco existe en Linux.
pub mod fluidez {
    /// Estado para el HUD.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    #[repr(u8)]
    pub enum EstadoFluidez {
        #[default]
        Apagada = 0,
        Preparando = 1,
        Activa = 2,
        SinMargen = 3,
        NoDisponible = 4,
    }

    impl EstadoFluidez {
        pub fn desde_u8(v: u8) -> EstadoFluidez {
            match v {
                1 => EstadoFluidez::Preparando,
                2 => EstadoFluidez::Activa,
                3 => EstadoFluidez::SinMargen,
                4 => EstadoFluidez::NoDisponible,
                _ => EstadoFluidez::Apagada,
            }
        }
    }
}

/// RTX Video: solo existe en el driver NVIDIA de Windows.
pub mod rtx {
    use std::time::Duration;

    /// Igual que en Windows.
    pub const QUIETO: Duration = Duration::from_millis(300);

    /// Estado para el HUD y las estadísticas.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    #[repr(u8)]
    pub enum EstadoRtx {
        #[default]
        Apagada = 0,
        Vsr = 1,
        Hdr = 2,
        VsrHdr = 3,
        SinCambios = 4,
        NoDisponible = 5,
        VsrIntel = 6,
        VideoGrande = 7,
    }

    impl EstadoRtx {
        /// Del valor guardado en un `AtomicU8`.
        pub fn desde_u8(v: u8) -> EstadoRtx {
            match v {
                1 => EstadoRtx::Vsr,
                2 => EstadoRtx::Hdr,
                3 => EstadoRtx::VsrHdr,
                4 => EstadoRtx::SinCambios,
                5 => EstadoRtx::NoDisponible,
                6 => EstadoRtx::VsrIntel,
                7 => EstadoRtx::VideoGrande,
                _ => EstadoRtx::Apagada,
            }
        }

        /// ¿El último fotograma salió por RTX Video?
        pub fn activa(self) -> bool {
            matches!(
                self,
                EstadoRtx::Vsr | EstadoRtx::Hdr | EstadoRtx::VsrHdr | EstadoRtx::VsrIntel
            )
        }

        /// ¿El último fotograma salió ampliado con la superresolución?
        pub fn superresolucion(self) -> bool {
            matches!(
                self,
                EstadoRtx::Vsr | EstadoRtx::VsrHdr | EstadoRtx::VsrIntel
            )
        }

        /// Texto corto para el HUD.
        pub fn etiqueta(self) -> Option<&'static str> {
            match self {
                EstadoRtx::Vsr => Some("RTX VSR"),
                EstadoRtx::Hdr => Some("RTX HDR"),
                EstadoRtx::VsrHdr => Some("RTX VSR · HDR"),
                EstadoRtx::VsrIntel => Some("Intel VSR"),
                _ => None,
            }
        }
    }

    /// `(superresolución, HDR)`: en Linux nunca.
    pub fn disponible() -> (bool, bool) {
        (false, false)
    }

    /// Superresolución de Intel: en Linux nunca.
    pub fn intel_disponible() -> bool {
        false
    }

    /// Lo que hay que pedirle al sink: en Linux nunca.
    pub fn pedir_vsr(_rtx: bool, _intel: bool) -> bool {
        false
    }
}

/// Lo que la UI ajusta del sink en caliente. En Linux se guarda y no se usa (el presenter de
/// gpui todavía no aplica viveza, brillo, nitidez ni tearing).
pub mod sys {
    use super::fmt;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    /// Fehler-Typ der sys-Schicht.
    #[derive(Debug)]
    pub enum SysError {
        Message(String),
    }

    impl fmt::Display for SysError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                SysError::Message(m) => f.write_str(m),
            }
        }
    }

    impl std::error::Error for SysError {}

    pub type SysResult<T> = Result<T, SysError>;

    static TEARING: AtomicBool = AtomicBool::new(false);
    static VIVEZA: AtomicU32 = AtomicU32::new(0);
    static BRILLO: AtomicU32 = AtomicU32::new(0);
    static CONTRASTE: AtomicU32 = AtomicU32::new(0x3f80_0000);
    static GAMMA: AtomicU32 = AtomicU32::new(0x3f80_0000);
    static NITIDEZ: AtomicU32 = AtomicU32::new(0);
    static SATURACION: AtomicU32 = AtomicU32::new(0x3f80_0000);
    static TEMPERATURA: AtomicU32 = AtomicU32::new(0);
    static FXAA: AtomicBool = AtomicBool::new(false);

    /// Extra: saturación (1 = igual), temperatura (0 = igual) y FXAA (como en Windows).
    pub fn set_grado(saturacion: f32, temperatura: f32, fxaa: bool) {
        let acotar = |v: f32, min: f32, max: f32, si_no: f32| {
            if v.is_finite() {
                v.clamp(min, max)
            } else {
                si_no
            }
        };
        SATURACION.store(acotar(saturacion, 0.0, 2.0, 1.0).to_bits(), Ordering::Relaxed);
        TEMPERATURA.store(acotar(temperatura, -1.0, 1.0, 0.0).to_bits(), Ordering::Relaxed);
        FXAA.store(fxaa, Ordering::Relaxed);
    }

    /// (saturación, temperatura, FXAA) en uso.
    pub fn grado() -> (f32, f32, bool) {
        (
            f32::from_bits(SATURACION.load(Ordering::Relaxed)),
            f32::from_bits(TEMPERATURA.load(Ordering::Relaxed)),
            FXAA.load(Ordering::Relaxed),
        )
    }

    /// Extra: la LUT 3D. En Linux el sombreador de gpui todavía no la aplica (le falta una
    /// textura 3D): se avisa una vez en el log.
    pub fn set_lut(cubo: Option<std::sync::Arc<chiaki_media::lut::Cubo>>, _fuerza: f32) {
        static AVISADO: AtomicBool = AtomicBool::new(false);
        if cubo.is_some() && !AVISADO.swap(true, Ordering::Relaxed) {
            tracing::info!("plus: color LUTs are not applied on Linux yet");
        }
    }

    pub fn set_tearing(si: bool) {
        TEARING.store(si, Ordering::Relaxed);
    }

    pub fn set_viveza(v: f32) {
        let v = if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        };
        VIVEZA.store(v.to_bits(), Ordering::Relaxed);
    }

    pub fn viveza() -> f32 {
        f32::from_bits(VIVEZA.load(Ordering::Relaxed))
    }

    pub fn set_ajuste(brillo: f32, contraste: f32, gamma: f32) {
        let acotar = |v: f32, min: f32, max: f32, si_no: f32| {
            if v.is_finite() {
                v.clamp(min, max)
            } else {
                si_no
            }
        };
        BRILLO.store(acotar(brillo, -0.5, 0.5, 0.0).to_bits(), Ordering::Relaxed);
        CONTRASTE.store(
            acotar(contraste, 0.5, 1.5, 1.0).to_bits(),
            Ordering::Relaxed,
        );
        GAMMA.store(acotar(gamma, 0.5, 2.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    /// (brillo, contraste, gamma) en uso.
    pub fn ajuste() -> (f32, f32, f32) {
        (
            f32::from_bits(BRILLO.load(Ordering::Relaxed)),
            f32::from_bits(CONTRASTE.load(Ordering::Relaxed)),
            f32::from_bits(GAMMA.load(Ordering::Relaxed)),
        )
    }

    pub fn set_nitidez(fuerza: f32) {
        let f = if fuerza.is_finite() {
            fuerza.clamp(0.0, 1.0)
        } else {
            0.0
        };
        NITIDEZ.store(f.to_bits(), Ordering::Relaxed);
    }

    pub fn nitidez() -> f32 {
        f32::from_bits(NITIDEZ.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nunca_hay_sink_y_se_usa_la_cpu() {
        assert!(GpuSink::new("Axolot", (1920, 1080), GpuSinkConfig::default()).is_err());
        assert_eq!(rtx::disponible(), (false, false));
        assert_eq!(rtx::EstadoRtx::desde_u8(1).etiqueta(), Some("RTX VSR"));
        assert_eq!(amd_sr::EstadoSr::desde_u8(2), amd_sr::EstadoSr::Activa);
    }
}
