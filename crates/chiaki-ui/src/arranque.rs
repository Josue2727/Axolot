// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: tiempos de arranque en `chiaki-ui.log` (en inglés), para comparar antes y después con
//! solo abrir y cerrar Axolot.
//!
//! Cada fase anota cuánto tardó desde la anterior. Las que pasan antes de que haya log (abrir los
//! ajustes, las traducciones) se guardan y se escriben juntas en cuanto el log existe. Al final
//! sale el total: desde que Windows creó el proceso hasta el primer cuadro de la ventana.
//!
//! ```text
//! startup: before main (exe and DLLs loaded): 31.2 ms
//! startup: settings (language): 0.9 ms
//! …
//! startup: first frame on screen 412.7 ms after the process started (381.5 ms after main)
//! ```

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;

struct Estado {
    /// Cuándo empezó `main` (o la primera fase, si nadie llamó a [`empezar`]).
    inicio: Option<Instant>,
    /// Fin de la fase anterior.
    ultima: Option<Instant>,
    /// Desde que se creó el proceso hasta `main` (cargar el exe y sus DLL), si se sabe.
    antes_de_main: Option<f64>,
    /// Fases medidas antes de que hubiera log.
    pendientes: Vec<(&'static str, f64)>,
    con_log: bool,
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado {
    inicio: None,
    ultima: None,
    antes_de_main: None,
    pendientes: Vec::new(),
    con_log: false,
});

static DIBUJADO: AtomicBool = AtomicBool::new(false);
static TERMINADO: AtomicBool = AtomicBool::new(false);

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lo primero de `main`: desde aquí se cuentan las fases.
pub fn empezar() {
    let mut e = estado();
    if e.inicio.is_some() {
        return;
    }
    let ahora = Instant::now();
    e.inicio = Some(ahora);
    e.ultima = Some(ahora);
    e.antes_de_main = desde_que_se_creo_el_proceso();
    if let Some(ms) = e.antes_de_main {
        e.pendientes.push(("before main (exe and DLLs loaded)", ms));
    }
}

/// Termina la fase `nombre` (lo que pasó desde la fase anterior).
pub fn fase(nombre: &'static str) {
    if TERMINADO.load(Ordering::Relaxed) {
        return;
    }
    let mut e = estado();
    let ahora = Instant::now();
    let desde = *e.ultima.get_or_insert(ahora);
    e.inicio.get_or_insert(desde);
    e.ultima = Some(ahora);
    let ms = ms(ahora - desde);
    if e.con_log {
        tracing::info!("startup: {nombre}: {ms:.1} ms");
    } else {
        e.pendientes.push((nombre, ms));
    }
}

/// Algo que termina aparte de las fases (en otro hilo, o después de la ventana): cuándo,
/// contado desde `main`.
pub fn marca(nombre: &'static str) {
    let e = estado();
    if let (true, Some(inicio)) = (e.con_log, e.inicio) {
        tracing::info!(
            "startup: {nombre} {:.1} ms after main",
            ms(inicio.elapsed())
        );
    }
}

/// Ya hay log: escribe las fases que esperaban.
pub fn log_listo() {
    let pendientes = {
        let mut e = estado();
        e.con_log = true;
        std::mem::take(&mut e.pendientes)
    };
    for (nombre, ms) in pendientes {
        tracing::info!("startup: {nombre}: {ms:.1} ms");
    }
}

/// Se llama al dibujar la ventana. La primera vez termina la fase de crearla y pide aviso dos
/// cuadros después: el primero que pide Windows llega antes de mostrar nada, el segundo ya con
/// la ventana en pantalla.
pub fn al_dibujar(window: &mut gpui::Window) {
    if DIBUJADO.swap(true, Ordering::Relaxed) {
        return;
    }
    fase("window created");
    window.on_next_frame(|window, _| {
        window.on_next_frame(|_, _| primer_cuadro());
    });
}

/// El primer cuadro ya está en pantalla: escribe el total (una sola vez).
fn primer_cuadro() {
    fase("until the first frame was on screen");
    if TERMINADO.swap(true, Ordering::Relaxed) {
        return;
    }
    let e = estado();
    let (Some(inicio), Some(fin)) = (e.inicio, e.ultima) else {
        return;
    };
    let desde_main = ms(fin - inicio);
    match e.antes_de_main {
        Some(antes) => tracing::info!(
            "startup: first frame on screen {:.1} ms after the process started ({desde_main:.1} ms after main)",
            antes + desde_main
        ),
        None => tracing::info!("startup: first frame on screen {desde_main:.1} ms after main"),
    }
}

fn ms(d: std::time::Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Milisegundos desde que Windows creó este proceso (lo que tardó en cargar el exe y sus DLL
/// antes de llegar a `main`).
#[cfg(windows)]
fn desde_que_se_creo_el_proceso() -> Option<f64> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    let mut creado = FILETIME::default();
    let mut salida = FILETIME::default();
    let mut nucleo = FILETIME::default();
    let mut usuario = FILETIME::default();
    // SAFETY: pseudo-handle del propio proceso y estructuras locales que viven durante la llamada.
    let ahora = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creado,
            &mut salida,
            &mut nucleo,
            &mut usuario,
        )
        .ok()?;
        GetSystemTimePreciseAsFileTime()
    };
    let cien_ns = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    let d = cien_ns(ahora).checked_sub(cien_ns(creado))?;
    // FILETIME cuenta de 100 en 100 ns.
    Some(d as f64 / 10_000.0)
}

/// Fuera de Windows todavía no se mira (se puede sacar de `/proc/self/stat`).
#[cfg(not(windows))]
fn desde_que_se_creo_el_proceso() -> Option<f64> {
    None
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_proceso_se_creo_hace_poco() {
        let ms = desde_que_se_creo_el_proceso();
        if cfg!(windows) {
            let ms = ms.expect("GetProcessTimes");
            // Las pruebas corren en un proceso recién creado: ni negativo ni días.
            assert!((0.0..86_400_000.0).contains(&ms), "{ms}");
        }
    }

    #[test]
    fn las_fases_esperan_al_log() {
        empezar();
        fase("prueba");
        let e = estado();
        assert!(e.inicio.is_some() && e.ultima.is_some());
        assert!(e.con_log || e.pendientes.iter().any(|(n, _)| *n == "prueba"));
    }
}
