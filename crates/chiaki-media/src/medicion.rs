// SPDX-License-Identifier: AGPL-3.0-only
// Extra: módulo de Axolot.
//! Medición para el informe de rendimiento (menú rápido → «Informe de rendimiento»): mientras
//! dura, los visores anotan cada imagen nueva que muestran (cuándo y cuánto esperó desde que
//! llegó a la PC) y las marcas (F10). El informe (HTML) lo arma `chiaki_plus::informe`.
//!
//! Es global del proceso: el visor de capturadora y el stream de Remote Play viven en procesos
//! distintos, y en cada uno hay una sola ventana con video. Sin medición en marcha, anotar una
//! imagen es leer un atómico.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// Duraciones que se ofrecen en el menú, en minutos.
pub const DURACIONES_MIN: [u32; 3] = [3, 5, 10];
/// Lo más largo que se mide (también por el control local).
pub const MAXIMA: Duration = Duration::from_secs(30 * 60);
/// Tope de imágenes guardadas (30 min a 500 fps): ~7 MB.
const MAX_CUADROS: usize = 30 * 60 * 500;
/// Tope de marcas.
const MAX_MARCAS: usize = 500;

static ACTIVA: AtomicBool = AtomicBool::new(false);
static SESION: Mutex<Option<Sesion>> = Mutex::new(None);

/// Una imagen mostrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cuadro {
    /// Microsegundos desde el comienzo de la medición.
    pub t_us: u32,
    /// Microsegundos desde que llegó hasta que se mostró (`None` si el visor no lo sabe).
    pub espera_us: Option<u32>,
}

/// Una medición terminada.
#[derive(Debug, Clone, PartialEq)]
pub struct Medicion {
    pub comienzo: SystemTime,
    /// Lo que duró de verdad (puede ser menos que lo pedido si se paró antes).
    pub duracion: Duration,
    pub pedida: Duration,
    /// Qué se midió («Capturadora · PS5 · 1080p60», «Remote Play · PS5 · 1080p60 · 15 Mbps»).
    pub origen: String,
    pub cuadros: Vec<Cuadro>,
    /// Momentos de las marcas desde el comienzo.
    pub marcas: Vec<Duration>,
}

#[derive(Debug)]
struct Sesion {
    inicio: Instant,
    comienzo: SystemTime,
    pedida: Duration,
    origen: String,
    cuadros: Vec<Cuadro>,
    marcas: Vec<Duration>,
}

impl Sesion {
    fn cerrar(self, ahora: Instant) -> Medicion {
        Medicion {
            comienzo: self.comienzo,
            duracion: ahora.duration_since(self.inicio).min(self.pedida),
            pedida: self.pedida,
            origen: self.origen,
            cuadros: self.cuadros,
            marcas: self.marcas,
        }
    }
}

fn sesion() -> std::sync::MutexGuard<'static, Option<Sesion>> {
    SESION.lock().unwrap_or_else(|e| e.into_inner())
}

/// Empieza a medir durante `duracion` (hasta [`MAXIMA`]). `false` si ya había una medición.
pub fn empezar(duracion: Duration, origen: impl Into<String>) -> bool {
    empezar_en(Instant::now(), duracion, origen.into())
}

fn empezar_en(ahora: Instant, duracion: Duration, origen: String) -> bool {
    let mut s = sesion();
    if s.is_some() {
        return false;
    }
    *s = Some(Sesion {
        inicio: ahora,
        comienzo: SystemTime::now(),
        pedida: duracion.clamp(Duration::from_secs(1), MAXIMA),
        origen,
        cuadros: Vec::with_capacity(4096),
        marcas: Vec::new(),
    });
    ACTIVA.store(true, Ordering::Release);
    tracing::info!("medicion: started ({} s)", duracion.as_secs());
    true
}

/// ¿Se está midiendo?
pub fn activa() -> bool {
    ACTIVA.load(Ordering::Acquire)
}

/// Se mostró una imagen nueva ahora; `espera` = desde que llegó a la PC.
pub fn cuadro(espera: Option<Duration>) {
    if activa() {
        cuadro_en(Instant::now(), espera);
    }
}

/// Como [`cuadro`], con el momento en que se mostró.
pub fn cuadro_en(t: Instant, espera: Option<Duration>) {
    if !activa() {
        return;
    }
    let mut s = sesion();
    let Some(x) = s.as_mut() else {
        return;
    };
    let desde = t.saturating_duration_since(x.inicio);
    if desde > x.pedida || x.cuadros.len() >= MAX_CUADROS {
        return;
    }
    x.cuadros.push(Cuadro {
        t_us: desde.as_micros().min(u128::from(u32::MAX)) as u32,
        espera_us: espera.map(|e| e.as_micros().min(u128::from(u32::MAX)) as u32),
    });
}

/// Pone una marca ahora. Devuelve su número (1, 2…) y el momento, o `None` sin medición.
pub fn marca() -> Option<(usize, Duration)> {
    let mut s = sesion();
    let x = s.as_mut()?;
    let t = x.inicio.elapsed().min(x.pedida);
    if x.marcas.len() < MAX_MARCAS {
        x.marcas.push(t);
    }
    Some((x.marcas.len(), t))
}

/// (lo que va, lo pedido) mientras se mide.
pub fn progreso() -> Option<(Duration, Duration)> {
    if !activa() {
        return None;
    }
    sesion()
        .as_ref()
        .map(|x| (x.inicio.elapsed().min(x.pedida), x.pedida))
}

/// Si ya pasó el tiempo pedido, la medición terminada (una sola vez).
pub fn terminada() -> Option<Medicion> {
    terminada_en(Instant::now())
}

fn terminada_en(ahora: Instant) -> Option<Medicion> {
    if !activa() {
        return None;
    }
    let mut s = sesion();
    if s.as_ref()?.inicio + s.as_ref()?.pedida > ahora {
        return None;
    }
    ACTIVA.store(false, Ordering::Release);
    s.take().map(|x| x.cerrar(ahora))
}

/// Para antes de tiempo y devuelve lo medido (`None` si no había medición).
pub fn parar() -> Option<Medicion> {
    let mut s = sesion();
    ACTIVA.store(false, Ordering::Release);
    s.take().map(|x| x.cerrar(Instant::now()))
}

/// `M:SS` (como los capítulos de YouTube y el menú).
pub fn reloj(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Todo en una prueba: la medición es global del proceso.
    #[test]
    fn medir() {
        assert!(!activa());
        assert_eq!(marca(), None);
        cuadro(Some(Duration::from_millis(5)));
        let t0 = Instant::now();
        assert!(empezar_en(t0, Duration::from_secs(2), "Prueba".into()));
        assert!(!empezar_en(t0, Duration::from_secs(9), "Otra".into()));
        assert!(activa());
        cuadro_en(t0 + Duration::from_millis(16), Some(Duration::from_millis(4)));
        cuadro_en(t0 + Duration::from_millis(33), None);
        // Fuera del tiempo pedido no cuenta.
        cuadro_en(t0 + Duration::from_secs(3), None);
        let (n, _) = marca().unwrap();
        assert_eq!(n, 1);
        assert_eq!(marca().unwrap().0, 2);
        let (va, total) = progreso().unwrap();
        assert!(va <= total && total == Duration::from_secs(2));
        assert_eq!(terminada_en(t0 + Duration::from_secs(1)), None);
        let m = terminada_en(t0 + Duration::from_secs(2)).unwrap();
        assert!(!activa());
        assert_eq!(terminada_en(t0 + Duration::from_secs(5)), None);
        assert_eq!(m.origen, "Prueba");
        assert_eq!(m.duracion, Duration::from_secs(2));
        assert_eq!(
            m.cuadros,
            vec![
                Cuadro {
                    t_us: 16_000,
                    espera_us: Some(4_000)
                },
                Cuadro {
                    t_us: 33_000,
                    espera_us: None
                },
            ]
        );
        assert_eq!(m.marcas.len(), 2);
        // Parar antes de tiempo.
        assert!(empezar(Duration::from_secs(600), "B"));
        cuadro(None);
        let m = parar().unwrap();
        assert_eq!(m.cuadros.len(), 1);
        assert!(m.duracion < Duration::from_secs(5));
        assert_eq!(parar(), None);
        assert_eq!(reloj(Duration::from_secs(125)), "2:05");
    }
}
