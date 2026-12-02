// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Jugar la PS5 por una capturadora HDMI USB (MS2130 y similares) en vez de Remote Play:
//! video con Media Foundation → D3D11 (flip model, pantalla completa sin bordes, VRR) y audio
//! con WASAPI hacia la salida predeterminada de Windows.
//!
//! Linux: el mismo visor con otra base (ver `docs/CAPTURADORA-LINUX.md`): captura con V4L2,
//! ventana de gpui que dibuja el video en la GPU y audio con cpal. Lo de Linux está en
//! [`linux`]; [`formato`] y [`menu`] (la lógica pura) son comunes a los dos sistemas.

// Extra: AMD Fluid Motion Frames del driver (ADLX) mientras el visor está abierto.
#[cfg(windows)]
pub mod afmf;
#[cfg(windows)]
pub mod app;
#[cfg(windows)]
pub mod audio;
#[cfg(windows)]
pub mod capa;
// Extra: candado del HUD y texturas propias de las intermedias de la fluidez.
#[cfg(windows)]
pub mod cerrojo;
// Extra: lo que el visor dice según la consola que llega por la capturadora.
pub mod consola;
// Extra: a qué hora se muestra cada imagen de la fluidez (solo lógica, sin GPU).
pub mod compas;
#[cfg(windows)]
pub mod diagnostico;
#[cfg(windows)]
pub mod dispositivo;
#[cfg(windows)]
pub mod escalado;
#[cfg(windows)]
pub mod fluidez;
#[cfg(windows)]
pub mod fluidez_ia;
pub mod formato;
pub mod hdr;
#[cfg(windows)]
pub mod foto;
#[cfg(windows)]
pub mod interpolar;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(windows)]
pub mod mando;
pub mod menu;
// Extra: retro filters of the capture card viewer (the shaders are in pantalla.rs).
pub mod retro;
// Extra: the user's RetroArch shader presets (.slangp) through librashader.
#[cfg(windows)]
pub mod slang;
#[cfg(windows)]
pub mod opciones;
#[cfg(windows)]
pub mod pantalla;
// Extra: RTX Video (NVIDIA) en el visor.
#[cfg(windows)]
pub mod rtx;
// Extra: teclado → PS5 en el visor.
#[cfg(windows)]
pub mod teclado;
#[cfg(windows)]
pub mod video;
// Extra: ¿FreeSync en el monitor del visor? (para presentar cada imagen a su hora).
#[cfg(windows)]
pub mod vrr;

use std::path::PathBuf;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows::Win32::System::Threading::{CreateEventW, SetEvent};

use formato::{Modo, Sub};

/// Último fotograma capturado, con filas sin relleno (stride = bytes de una fila).
pub struct Fotograma {
    pub datos: Vec<u8>,
    pub sub: Sub,
    pub ancho: u32,
    pub alto: u32,
    pub llegada: Instant,
    pub secuencia: u64,
    pub negro: bool,
    /// Extra: la curva que dice la capturadora (HDR10, HLG o SDR); `None` = no dice nada.
    pub senal: Option<hdr::Curva>,
}

impl Fotograma {
    pub fn vacio() -> Self {
        Fotograma {
            datos: Vec::new(),
            sub: Sub::Yuy2,
            ancho: 0,
            alto: 0,
            llegada: Instant::now(),
            secuencia: 0,
            negro: false,
            senal: None,
        }
    }

    /// Bytes de una fila del plano de luma (YUY2 y P010: 2 por píxel; Y210: 4; NV12: 1).
    pub fn fila(&self) -> usize {
        self.sub.bytes_fila(self.ancho as usize)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum EstadoVideo {
    Buscando,
    SinCapturadora,
    Abriendo(String),
    Capturando { nombre: String, modo: Modo },
    Error(String),
}

/// Evento de Win32 que se puede compartir entre hilos.
#[cfg(windows)]
pub struct Evento(pub HANDLE);

// SAFETY: un HANDLE de evento es válido desde cualquier hilo del proceso.
#[cfg(windows)]
unsafe impl Send for Evento {}
// SAFETY: SetEvent/WaitFor* son seguras de llamar en paralelo.
#[cfg(windows)]
unsafe impl Sync for Evento {}

#[cfg(windows)]
impl Evento {
    pub fn nuevo() -> windows::core::Result<Self> {
        // SAFETY: evento anónimo de reinicio automático.
        unsafe { CreateEventW(None, false, false, None).map(Evento) }
    }

    pub fn senalar(&self) {
        // SAFETY: el handle vive mientras viva `self`.
        let _ = unsafe { SetEvent(self.0) };
    }
}

#[cfg(windows)]
impl Drop for Evento {
    fn drop(&mut self) {
        // SAFETY: handle propio, se cierra una sola vez.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Estado compartido entre el hilo de video, el de audio y la ventana.
#[cfg(windows)]
pub struct Compartido {
    pub fotograma: Mutex<Fotograma>,
    pub estado: Mutex<EstadoVideo>,
    /// Entrada de audio de la capturadora abierta (la busca el hilo de video).
    pub audio_id: Mutex<Option<String>>,
    pub audio_estado: Mutex<String>,
    pub silencio: AtomicBool,
    /// Volumen del audio de la consola, 0–100 %.
    pub volumen: AtomicU32,
    pub parar: AtomicBool,
    pub nuevo: Evento,
    pub capturados: AtomicU64,
    /// Extra: pedirle 10 bits (P010/Y210) a la capturadora (HDR de 10 bits). Si cambia, el hilo
    /// de video la vuelve a abrir.
    pub diez_bits: AtomicBool,
}

#[cfg(windows)]
impl Compartido {
    pub fn nuevo() -> windows::core::Result<Self> {
        Ok(Compartido {
            fotograma: Mutex::new(Fotograma::vacio()),
            estado: Mutex::new(EstadoVideo::Buscando),
            audio_id: Mutex::new(None),
            audio_estado: Mutex::new(String::new()),
            silencio: AtomicBool::new(false),
            volumen: AtomicU32::new(100),
            parar: AtomicBool::new(false),
            nuevo: Evento::nuevo()?,
            capturados: AtomicU64::new(0),
            diez_bits: AtomicBool::new(false),
        })
    }

    pub fn parado(&self) -> bool {
        self.parar.load(Ordering::Relaxed)
    }

    pub fn poner_estado(&self, e: EstadoVideo) {
        *bloquear(&self.estado) = e;
    }
}

/// `lock()` que sigue aunque otro hilo haya entrado en pánico con el mutex tomado.
pub fn bloquear<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Preferencias del visor (se recuerdan entre sesiones).
pub fn ruta_config() -> PathBuf {
    chiaki_plus::carpeta_datos().join("captura.json")
}

/// Registro (va al log de chiaki).
pub fn registrar(texto: &str) {
    tracing::info!("{texto}");
}

/// ¿Hay una capturadora conectada? (para que «Jugar PS5» elija este modo).
#[cfg(target_os = "linux")]
pub fn hay_capturadora() -> bool {
    linux::v4l2::capturadora(None).is_some()
}

/// ¿Hay una capturadora conectada? (para que «Jugar PS5» elija este modo).
#[cfg(windows)]
pub fn hay_capturadora() -> bool {
    video::con_media_foundation(|| Ok(dispositivo::capturadora(None)?.is_some())).unwrap_or(false)
}
