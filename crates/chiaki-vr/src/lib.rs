// SPDX-License-Identifier: AGPL-3.0-only
//! Extra: «Pantalla grande en VR» (ver docs/VR.md). El video del juego se ve en un panel dentro
//! de un visor OpenXR (SteamVR con PS VR2 y su adaptador, Steam Frame, Quest con Link o Virtual
//! Desktop, WMR…), y se juega con el control de la consola. Viene apagado.
//!
//! - [`runtime`]: ¿hay un runtime de OpenXR elegido? (sin cargarlo).
//! - [`panel`]: tamaño y lugar de la pantalla virtual.
//! - [`iniciar`] / [`parar`]: el hilo del visor (Windows, feature `openxr`). Carga el runtime
//!   desde su manifiesto, abre una sesión D3D11 en la GPU que pide el visor y muestra el video
//!   como una capa «quad» (el compositor del visor la pone en el espacio, sin que Axolot dibuje
//!   nada en 3D).
//! - `entregar` (Windows): el hilo del video copia cada cuadro (la parte de la ventana con el
//!   video) a una textura compartida con el hilo del visor, sin pasar por la CPU.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub mod panel;
pub mod runtime;
#[cfg(all(windows, feature = "openxr"))]
mod sesion;

pub use panel::Panel;
pub use runtime::{Deteccion, Runtime};

/// ¿Esta compilación trae la sesión de OpenXR?
pub const DISPONIBLE: bool = cfg!(all(windows, feature = "openxr"));

/// Cómo va el visor (para la interfaz y el log).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Estado {
    #[default]
    Apagado,
    /// Cargando el runtime o esperando que el visor esté encendido y puesto.
    Esperando,
    /// El video se ve en el visor.
    Mostrando,
    /// No se pudo (motivo en inglés, para el log).
    Error(String),
}

static ACTIVO: AtomicBool = AtomicBool::new(false);
static ESTADO: Mutex<Estado> = Mutex::new(Estado::Apagado);

/// ¿Está pedido el visor? (el hilo del video solo copia cuadros entonces).
pub fn activo() -> bool {
    ACTIVO.load(Ordering::Acquire)
}

pub fn estado() -> Estado {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg_attr(not(all(windows, feature = "openxr")), allow(dead_code))]
fn poner_estado(e: Estado) {
    *ESTADO.lock().unwrap_or_else(|e| e.into_inner()) = e;
}

/// Empieza a mostrar el video en el visor con `panel`. No hace nada si ya está activo.
pub fn iniciar(panel: Panel) -> Result<(), String> {
    #[cfg(all(windows, feature = "openxr"))]
    {
        if ACTIVO.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        poner_estado(Estado::Esperando);
        if let Err(e) = sesion::lanzar(panel) {
            ACTIVO.store(false, Ordering::Release);
            poner_estado(Estado::Error(e.clone()));
            return Err(e);
        }
        Ok(())
    }
    #[cfg(not(all(windows, feature = "openxr")))]
    {
        let _ = panel;
        Err("this build has no OpenXR support".to_owned())
    }
}

/// Deja de mostrar el video en el visor (el hilo termina solo y cierra la sesión).
pub fn parar() {
    if ACTIVO.swap(false, Ordering::AcqRel) {
        tracing::info!("vr: stopping");
    }
}

/// Lo llama el hilo del video después de dibujar cada cuadro y antes de presentarlo: copia la
/// parte `rect` (x, y, ancho, alto) de `fuente` (BGRA8, el búfer de la ventana) para el visor.
/// No hace nada si el visor no está pedido.
#[cfg(windows)]
pub fn entregar(
    device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
    context: &windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext,
    fuente: &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    rect: (u32, u32, u32, u32),
) {
    if !activo() {
        return;
    }
    #[cfg(feature = "openxr")]
    sesion::entregar(device, context, fuente, rect);
    #[cfg(not(feature = "openxr"))]
    let _ = (device, context, fuente, rect);
}

/// La parte de una ventana de `ventana` (ancho, alto) que ocupa un video dibujado en el
/// rectángulo `(x, y, ancho, alto)` (puede salirse, como en Zoom), en píxeles enteros.
pub fn recorte(ventana: (u32, u32), video: (f32, f32, f32, f32)) -> Option<(u32, u32, u32, u32)> {
    let (vx, vy, vw, vh) = video;
    let x0 = vx.max(0.0).round() as u32;
    let y0 = vy.max(0.0).round() as u32;
    let x1 = ((vx + vw).round().max(0.0) as u32).min(ventana.0);
    let y1 = ((vy + vh).round().max(0.0) as u32).min(ventana.1);
    (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_recorte_queda_dentro_de_la_ventana() {
        // Ajustar: barras a los lados.
        assert_eq!(recorte((1920, 1200), (0.0, 60.0, 1920.0, 1080.0)), Some((0, 60, 1920, 1080)));
        // Zoom: el video se sale; queda la ventana entera.
        assert_eq!(recorte((1280, 800), (-100.0, -50.0, 1480.0, 900.0)), Some((0, 0, 1280, 800)));
        assert_eq!(recorte((1280, 800), (0.0, 0.0, 0.0, 0.0)), None);
    }

    #[test]
    fn sin_visor_no_hay_nada_activo() {
        assert!(!activo());
        parar();
        assert!(!activo());
        if !DISPONIBLE {
            assert!(iniciar(Panel::default()).is_err());
            assert!(!activo());
        }
    }
}
