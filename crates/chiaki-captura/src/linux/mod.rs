// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! El visor de la capturadora en Linux (ver `docs/CAPTURADORA-LINUX.md`).
//!
//! - [`v4l2`]: buscar la capturadora, sus modos y leer fotogramas.
//! - [`convertir`]: YUYV, NV12 o MJPEG → NV12 para la GPU.
//! - [`audio`]: el sonido de la capturadora hacia la salida predeterminada.
//! - [`app`]: la ventana (gpui).

pub mod app;
pub mod audio;
pub mod convertir;
pub mod v4l2;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::formato::{self, Modo};
use crate::{EstadoVideo, bloquear};

/// Estado compartido entre el hilo de video, el de audio y la ventana.
pub struct Compartido {
    /// El fotograma más nuevo, listo para la GPU.
    pub superficie: Mutex<Option<Arc<gpui::SurfaceFrame>>>,
    pub estado: Mutex<EstadoVideo>,
    /// El último fotograma era casi negro (PS5 apagada o HDCP).
    pub negro: AtomicBool,
    /// Cuándo llegó el último fotograma.
    pub llegada: Mutex<Option<Instant>>,
    /// `/dev/videoN` de la capturadora abierta (el hilo de audio busca su tarjeta de sonido).
    pub video: Mutex<Option<std::path::PathBuf>>,
    pub silencio: Arc<AtomicBool>,
    /// Volumen del audio de la consola, 0–100 %.
    pub volumen: Arc<AtomicU32>,
    /// Por qué no hay audio (vacío = todo bien o todavía no se sabe).
    pub audio_estado: Mutex<String>,
    pub audio_activo: AtomicBool,
    pub parar: AtomicBool,
    pub capturados: AtomicU64,
}

impl Compartido {
    pub fn nuevo() -> Self {
        Compartido {
            superficie: Mutex::new(None),
            estado: Mutex::new(EstadoVideo::Buscando),
            negro: AtomicBool::new(false),
            llegada: Mutex::new(None),
            video: Mutex::new(None),
            silencio: Arc::new(AtomicBool::new(false)),
            volumen: Arc::new(AtomicU32::new(100)),
            audio_estado: Mutex::new(String::new()),
            audio_activo: AtomicBool::new(false),
            parar: AtomicBool::new(false),
            capturados: AtomicU64::new(0),
        }
    }

    pub fn parado(&self) -> bool {
        self.parar.load(Ordering::Relaxed)
    }

    pub fn poner_estado(&self, e: EstadoVideo) {
        *bloquear(&self.estado) = e;
    }
}

impl Default for Compartido {
    fn default() -> Self {
        Self::nuevo()
    }
}

/// Cuánto se espera un fotograma antes de mirar si hay que parar.
const ESPERA_FOTOGRAMA: Duration = Duration::from_millis(250);
/// Sin fotogramas durante este tiempo, se da la capturadora por desconectada y se reabre.
const SIN_FOTOGRAMAS: Duration = Duration::from_secs(3);
/// Pausa entre intentos de encontrar o reabrir la capturadora.
const REINTENTO: Duration = Duration::from_secs(1);

/// El hilo de video: busca la capturadora, elige el mejor modo y publica cada fotograma. Si se
/// desconecta o falla, vuelve a buscarla. Termina cuando `comp.parar` se pone.
pub fn hilo_video(comp: &Compartido, preferida: Option<&str>) {
    let mut secuencia: u64 = 0;
    while !comp.parado() {
        let Some(camara) = v4l2::capturadora(preferida) else {
            comp.poner_estado(EstadoVideo::SinCapturadora);
            dormir(comp, REINTENTO);
            continue;
        };
        comp.poner_estado(EstadoVideo::Abriendo(camara.nombre.clone()));
        match capturar(comp, &camara, &mut secuencia) {
            Ok(()) => {}
            Err(e) => {
                tracing::warn!(
                    "capture: {} ({}): {e}",
                    camara.nombre,
                    camara.ruta.display()
                );
                comp.poner_estado(EstadoVideo::Error(e));
            }
        }
        *bloquear(&comp.superficie) = None;
        *bloquear(&comp.video) = None;
        dormir(comp, REINTENTO);
    }
}

fn dormir(comp: &Compartido, cuanto: Duration) {
    let fin = Instant::now() + cuanto;
    while !comp.parado() && Instant::now() < fin {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Elige el modo: el mejor según [`formato::elegir`] (sin comprimir antes que MJPEG).
pub fn elegir_modo(modos: &[Modo]) -> Option<Modo> {
    let legibles: Vec<Modo> = modos
        .iter()
        .copied()
        .filter(|m| m.sub != formato::Sub::Otro)
        .collect();
    formato::elegir(&legibles)
}

fn capturar(comp: &Compartido, camara: &v4l2::Camara, secuencia: &mut u64) -> Result<(), String> {
    let modos = v4l2::modos(camara).map_err(|e| e.to_string())?;
    let modo = elegir_modo(&modos).ok_or("no usable video mode")?;
    let mut captura = v4l2::Captura::abrir(camara, &modo).map_err(|e| e.to_string())?;
    let (ancho, alto) = captura.tamano();
    let modo = Modo {
        ancho,
        alto,
        ..modo
    };
    tracing::info!(
        "capture: {} ({}) opened at {}x{} {:.0} fps {}",
        camara.nombre,
        camara.ruta.display(),
        ancho,
        alto,
        modo.fps(),
        modo.sub.nombre()
    );
    comp.poner_estado(EstadoVideo::Capturando {
        nombre: camara.nombre.clone(),
        modo,
    });
    *bloquear(&comp.video) = Some(camara.ruta.clone());

    let mut ultimo = Instant::now();
    let mut fallos_seguidos = 0u32;
    let mut conversor = convertir::Conversor::nuevo();
    while !comp.parado() {
        let mut convertido = None;
        let llego = captura
            .leer(ESPERA_FOTOGRAMA, |crudo| {
                convertido = Some(conversor.a_fotograma(&crudo, *secuencia));
            })
            .map_err(|e| e.to_string())?;
        if !llego {
            if ultimo.elapsed() > SIN_FOTOGRAMAS {
                return Err("no frames from the capture card".into());
            }
            continue;
        }
        ultimo = Instant::now();
        match convertido {
            Some(Ok(fotograma)) => {
                fallos_seguidos = 0;
                *secuencia += 1;
                comp.negro.store(fotograma.negro, Ordering::Relaxed);
                *bloquear(&comp.llegada) = Some(fotograma.llegada);
                *bloquear(&comp.superficie) = Some(Arc::new(convertir::a_superficie(fotograma)));
                comp.capturados.fetch_add(1, Ordering::Relaxed);
            }
            // MJPEG: el decodificador puede tardar un fotograma en dar imagen.
            Some(Err(convertir::Fallo::SinImagen)) => {}
            Some(Err(e)) => {
                // Un fotograma suelto roto (pasa con MJPEG al conectar) se salta.
                fallos_seguidos += 1;
                if fallos_seguidos == 1 || fallos_seguidos.is_multiple_of(120) {
                    tracing::warn!("capture: frame skipped: {e}");
                }
                if fallos_seguidos > 600 {
                    return Err(e.to_string());
                }
            }
            None => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::formato::Sub;

    fn modo(sub: Sub, ancho: u32, alto: u32, fps: u32) -> Modo {
        Modo {
            indice: 0,
            sub,
            ancho,
            alto,
            fps_num: fps,
            fps_den: 1,
        }
    }

    #[test]
    fn prefiere_sin_comprimir_y_salta_lo_que_no_lee() {
        let modos = [
            modo(Sub::Otro, 3840, 2160, 60),
            modo(Sub::Mjpg, 1920, 1080, 60),
            modo(Sub::Yuy2, 1920, 1080, 60),
            modo(Sub::Yuy2, 1280, 720, 60),
        ];
        let elegido = elegir_modo(&modos).unwrap();
        assert_eq!(
            (elegido.sub, elegido.ancho, elegido.alto),
            (Sub::Yuy2, 1920, 1080)
        );
        assert_eq!(elegir_modo(&[modo(Sub::Otro, 1920, 1080, 60)]), None);
    }
}
