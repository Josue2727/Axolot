// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Jugar la PS5 por una capturadora HDMI USB (MS2130 y similares) en vez de Remote Play:
//! video con Media Foundation → D3D11 (flip model, pantalla completa sin bordes, VRR) y audio
//! con WASAPI hacia la salida predeterminada de Windows.
//!
//! Por ahora solo Windows: en Linux el crate queda vacío (la versión con V4L2 y PipeWire está
//! pendiente) y `chiaki-app` avisa que la capturadora no está disponible.
#![cfg(windows)]

pub mod app;
pub mod audio;
pub mod capa;
pub mod diagnostico;
pub mod dispositivo;
pub mod fluidez;
pub mod formato;
pub mod foto;
pub mod interpolar;
pub mod mando;
pub mod menu;
pub mod opciones;
pub mod pantalla;
// Extra: RTX Video (NVIDIA) en el visor.
pub mod rtx;
// Extra: teclado → PS5 en el visor.
pub mod teclado;
pub mod video;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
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
        }
    }

    /// Bytes de una fila del plano de luma (YUY2: 2 por píxel; NV12: 1).
    pub fn fila(&self) -> usize {
        match self.sub {
            Sub::Yuy2 => self.ancho as usize * 2,
            _ => self.ancho as usize,
        }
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
pub struct Evento(pub HANDLE);

// SAFETY: un HANDLE de evento es válido desde cualquier hilo del proceso.
unsafe impl Send for Evento {}
// SAFETY: SetEvent/WaitFor* son seguras de llamar en paralelo.
unsafe impl Sync for Evento {}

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

impl Drop for Evento {
    fn drop(&mut self) {
        // SAFETY: handle propio, se cierra una sola vez.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Estado compartido entre el hilo de video, el de audio y la ventana.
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
}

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
pub fn hay_capturadora() -> bool {
    video::con_media_foundation(|| Ok(dispositivo::capturadora(None)?.is_some())).unwrap_or(false)
}
