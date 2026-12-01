// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! ¿El monitor del visor tiene AMD FreeSync encendido?
//!
//! Medido en una pantalla de 165 Hz con FreeSync encendido en Adrenalin: el visor salía igual
//! a 165 Hz fijos (cada imagen 2 o 3 refrescos, 12 o 18 ms). Es lo que dice Microsoft: con
//! ventana (también sin bordes a pantalla completa), la frecuencia variable necesita presentar
//! sin esperar el refresco (`Present(0, DXGI_PRESENT_ALLOW_TEARING)`); con `Present(1, 0)` el
//! monitor se queda en sus Hz fijos.
//! <https://learn.microsoft.com/windows/win32/direct3ddxgi/variable-refresh-rate-displays>
//!
//! Así que, si el driver de AMD dice que FreeSync está encendido en ese monitor (ADLX, ver
//! [`crate::afmf::freesync`], solo se lee), `Pantalla` presenta así: cada imagen a su hora y sin
//! pasar de los Hz máximos del monitor (si no, cortaría la imagen). Con otras tarjetas no se
//! sabe y todo queda como estaba (con `plus/visor_vsync`).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};

use crate::afmf::{self, FreeSync};
use crate::interpolar::{Modo, modo_de};

/// Cada cuánto se mira el monitor de la ventana.
const REPASO: Duration = Duration::from_secs(2);
/// Cada cuánto se vuelve a preguntar al driver (por si se cambió en Adrenalin).
const RELEER: Duration = Duration::from_secs(60);

/// Lo que dijo el driver (`None`: todavía no, o no hay ADLX).
type Lectura = Arc<Mutex<Option<Vec<FreeSync>>>>;

pub struct Vrr {
    lectura: Lectura,
    leido: Option<Instant>,
    visto: Option<(isize, Instant)>,
    modo: Option<Modo>,
    /// FreeSync encendido en el monitor de la ventana.
    pub activo: bool,
    /// Hz del modo actual de ese monitor (el máximo al que se presenta).
    pub hz: Option<u32>,
}

impl Default for Vrr {
    fn default() -> Vrr {
        Vrr::nuevo()
    }
}

impl Vrr {
    /// Empieza a leer FreeSync en otro hilo (iniciar ADLX tarda).
    pub fn nuevo() -> Vrr {
        let v = Vrr {
            lectura: Arc::new(Mutex::new(None)),
            leido: None,
            visto: None,
            modo: None,
            activo: false,
            hz: None,
        };
        v.leer();
        v
    }

    fn leer(&self) {
        if !afmf::hay_driver() {
            return;
        }
        let lectura = self.lectura.clone();
        let _ = std::thread::Builder::new()
            .name("freesync".into())
            .spawn(move || match afmf::freesync() {
                Ok(v) => {
                    *lectura.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
                }
                Err(e) => tracing::debug!("capture: could not read FreeSync: {e}"),
            });
    }

    /// Mira (cada [`REPASO`]) en qué monitor está la ventana y si tiene FreeSync. Devuelve si
    /// cambió algo.
    pub fn revisar(&mut self, hwnd: HWND) -> bool {
        let ahora = Instant::now();
        // SAFETY: MonitorFromWindow acepta cualquier HWND (con uno inválido da el más cercano).
        let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let m = mon.0 as isize;
        if self
            .visto
            .is_some_and(|(v, t)| v == m && ahora.duration_since(t) < REPASO)
        {
            return false;
        }
        let otro_monitor = self.visto.is_some_and(|(v, _)| v != m);
        self.visto = Some((m, ahora));
        if otro_monitor || self.leido.is_none_or(|t| ahora.duration_since(t) >= RELEER) {
            if self.leido.is_some() {
                self.leer();
            }
            self.leido = Some(ahora);
        }
        self.modo = modo_de(mon);
        let lista = self
            .lectura
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let activo = lista.as_deref().is_some_and(|l| encendido(l, self.modo));
        let hz = self.modo.map(|m| m.hz);
        let cambio = activo != self.activo || hz != self.hz;
        if activo != self.activo {
            tracing::info!(
                "capture: AMD FreeSync {} on the viewer's monitor ({hz:?} Hz){}",
                if activo { "on" } else { "off" },
                if activo {
                    ": presenting each frame at its time"
                } else {
                    ""
                }
            );
        }
        self.activo = activo;
        self.hz = hz;
        cambio
    }
}

/// ¿Tiene FreeSync encendido el monitor de `modo`? Con una sola pantalla AMD, la suya; con
/// varias, la que tenga esos Hz y esa resolución nativa (si hay una sola así), o todas si
/// todas lo tienen encendido.
fn encendido(lista: &[FreeSync], modo: Option<Modo>) -> bool {
    let si = |p: &FreeSync| p.soportado && p.encendido;
    match lista {
        [] => false,
        [p] => si(p),
        _ if lista.iter().all(si) => true,
        _ => {
            let Some(m) = modo else { return false };
            let mut iguales = lista.iter().filter(|p| {
                (p.hz - f64::from(m.hz)).abs() < 1.5
                    && p.nativa == (m.ancho as i32, m.alto as i32)
            });
            match (iguales.next(), iguales.next()) {
                (Some(p), None) => si(p),
                _ => false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pantalla(hz: f64, nativa: (i32, i32), encendido: bool) -> FreeSync {
        FreeSync {
            nombre: String::new(),
            nativa,
            hz,
            soportado: true,
            encendido,
        }
    }

    #[test]
    fn cual_es_su_monitor() {
        let modo = Some(Modo {
            hz: 165,
            ancho: 1920,
            alto: 1080,
        });
        assert!(!encendido(&[], modo));
        assert!(encendido(&[pantalla(164.99, (1920, 1080), true)], modo));
        assert!(!encendido(&[pantalla(165.0, (1920, 1080), false)], modo));
        // Dos pantallas: la de esos Hz y esa resolución.
        let dos = [
            pantalla(60.0, (2560, 1440), false),
            pantalla(165.0, (1920, 1080), true),
        ];
        assert!(encendido(&dos, modo));
        let modo60 = Some(Modo {
            hz: 60,
            ancho: 2560,
            alto: 1440,
        });
        assert!(!encendido(&dos, modo60));
        // Dos iguales con distinto FreeSync: no se sabe cuál, mejor no.
        let gemelas = [
            pantalla(165.0, (1920, 1080), true),
            pantalla(165.0, (1920, 1080), false),
        ];
        assert!(!encendido(&gemelas, modo));
        // Todas encendidas: sí.
        let todas = [
            pantalla(60.0, (2560, 1440), true),
            pantalla(165.0, (1920, 1080), true),
        ];
        assert!(encendido(&todas, None));
    }

    /// Solo lee: sin AMD no se cae.
    #[test]
    fn revisar_no_cambia_nada() {
        let mut v = Vrr::nuevo();
        let _ = v.revisar(HWND::default());
        eprintln!("FreeSync activo: {} ({:?} Hz)", v.activo, v.hz);
    }
}
