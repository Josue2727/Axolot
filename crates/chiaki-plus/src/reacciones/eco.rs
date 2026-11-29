// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! ¿Lo que oye el micrófono es el juego saliendo por los parlantes? Se guarda el volumen del
//! juego (lo que la app manda a la salida de audio) y el del micrófono en tramos de 40 ms, y
//! si en el último par de segundos el micrófono sigue al juego (correlación alta con algún
//! retraso de hasta medio segundo: la cola de audio más lo que tarda en llegar), no es tuyo.
//! Con audífonos el micrófono no oye el juego y esto nunca descarta nada.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Largo de cada tramo.
const TRAMO: Duration = Duration::from_millis(40);
/// Cuánto se mira hacia atrás.
const MIRAR: Duration = Duration::from_millis(2_400);
/// Retraso máximo entre el juego y el micrófono, en tramos (480 ms).
const RETRASO_MAX: usize = 12;
/// Por encima de esto el micrófono «sigue» al juego.
const CORRELACION: f32 = 0.7;
/// Con el juego más bajo que esto (dBFS) no hay eco que valga.
const JUEGO_MIN_DB: f32 = -45.0;
const PISO_DB: f32 = -70.0;

/// Energía (suma de muestras² y cuántas) por instante.
#[derive(Default)]
pub struct Envolvente {
    bloques: VecDeque<(Instant, f64, usize)>,
}

impl Envolvente {
    pub fn agregar(&mut self, t: Instant, suma: f64, n: usize) {
        if n == 0 {
            return;
        }
        self.bloques.push_back((t, suma, n));
        while self
            .bloques
            .front()
            .is_some_and(|(b, _, _)| t.saturating_duration_since(*b) > MIRAR + TRAMO * 2)
        {
            self.bloques.pop_front();
        }
    }

    /// Nivel (dBFS) por tramo, del más viejo al más nuevo, de los `n` tramos antes de `hasta`.
    /// Un tramo sin nada queda en el piso.
    fn tramos(&self, hasta: Instant, n: usize) -> Vec<f32> {
        let mut e = vec![(0f64, 0usize); n];
        let desde = hasta.checked_sub(TRAMO * n as u32);
        for &(t, s, c) in &self.bloques {
            let Some(desde) = desde else { break };
            if t < desde || t >= hasta {
                continue;
            }
            let i = (t.duration_since(desde).as_micros() / TRAMO.as_micros()) as usize;
            if let Some(x) = e.get_mut(i) {
                x.0 += s;
                x.1 += c;
            }
        }
        e.into_iter()
            .map(|(s, c)| {
                if c == 0 || s <= 0.0 {
                    PISO_DB
                } else {
                    ((10.0 * (s / c as f64).log10()) as f32).max(PISO_DB)
                }
            })
            .collect()
    }
}

fn correlacion(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    if n < 8 {
        return 0.0;
    }
    let (a, b) = (&a[..n], &b[..n]);
    let ma = a.iter().sum::<f32>() / n as f32;
    let mb = b.iter().sum::<f32>() / n as f32;
    let (mut ab, mut aa, mut bb) = (0f32, 0f32, 0f32);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (x - ma, y - mb);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa < 1e-6 || bb < 1e-6 {
        return 0.0;
    }
    ab / (aa * bb).sqrt()
}

/// ¿El micrófono sigue al juego en lo último antes de `ahora`?
pub fn es_eco(juego: &Envolvente, micro: &Envolvente, ahora: Instant) -> bool {
    let n = (MIRAR.as_micros() / TRAMO.as_micros()) as usize;
    let j = juego.tramos(ahora, n + RETRASO_MAX);
    // Juego callado (o con audífonos y sin juego): nada que descartar.
    let mut ordenado = j.clone();
    ordenado.sort_by(f32::total_cmp);
    if ordenado[ordenado.len() * 3 / 4] < JUEGO_MIN_DB {
        return false;
    }
    // `j` empieza RETRASO_MAX tramos antes que `m`: con retraso r, el micrófono en i oye el
    // juego en i − r.
    let m = micro.tramos(ahora, n);
    (0..=RETRASO_MAX)
        .map(|r| correlacion(&m, &j[RETRASO_MAX - r..RETRASO_MAX - r + n]))
        .fold(f32::MIN, f32::max)
        >= CORRELACION
}

/// Lo que suena del juego, para [`es_eco`]. Se llena solo mientras hay reacciones activas.
pub(super) static JUEGO: Mutex<Envolvente> = Mutex::new(Envolvente {
    bloques: VecDeque::new(),
});
pub(super) static ACTIVO: AtomicBool = AtomicBool::new(false);

/// Audio del juego que va a la salida (Remote Play: PCM de 16 bits intercalado).
pub fn oir_juego_i16(pcm: &[i16]) {
    if !ACTIVO.load(Ordering::Relaxed) || pcm.is_empty() {
        return;
    }
    let s: f64 = pcm
        .iter()
        .map(|&m| {
            let x = f64::from(m) / 32768.0;
            x * x
        })
        .sum();
    agregar_juego(s, pcm.len());
}

/// Audio del juego que va a la salida, en `f32` intercalado (capturadora).
pub fn oir_juego_f32(muestras: impl Iterator<Item = f32>) {
    if !ACTIVO.load(Ordering::Relaxed) {
        return;
    }
    let (mut s, mut n) = (0f64, 0usize);
    for m in muestras {
        s += f64::from(m) * f64::from(m);
        n += 1;
    }
    agregar_juego(s, n);
}

fn agregar_juego(suma: f64, n: usize) {
    if let Ok(mut j) = JUEGO.lock() {
        j.agregar(Instant::now(), suma, n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un juego con golpes de volumen irregulares (en dB por tramo de 40 ms).
    fn juego(n: usize) -> Vec<f32> {
        let mut x = 7u32;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                -40.0 + ((x >> 24) % 30) as f32
            })
            .collect()
    }

    fn llenar(e: &mut Envolvente, inicio: Instant, db: &[f32]) {
        for (i, &d) in db.iter().enumerate() {
            let t = inicio + TRAMO * i as u32 + Duration::from_millis(5);
            let p = 10f64.powf(f64::from(d) / 10.0);
            e.agregar(t, p * 480.0, 480);
        }
    }

    #[test]
    fn el_micro_que_repite_el_juego_es_eco() {
        let t0 = Instant::now();
        let g = juego(100);
        let (mut j, mut m) = (Envolvente::default(), Envolvente::default());
        llenar(&mut j, t0, &g);
        // El micrófono oye el juego 160 ms después y 25 dB más bajo, con algo de ruido.
        let oido: Vec<f32> = (0..100)
            .map(|i| if i < 4 { PISO_DB } else { g[i - 4] - 25.0 + ((i * 7) % 3) as f32 })
            .collect();
        llenar(&mut m, t0, &oido);
        assert!(es_eco(&j, &m, t0 + TRAMO * 100));
    }

    #[test]
    fn tu_voz_encima_del_juego_no_es_eco() {
        let t0 = Instant::now();
        let g = juego(100);
        let (mut j, mut m) = (Envolvente::default(), Envolvente::default());
        llenar(&mut j, t0, &g);
        // Tu voz (otro ritmo) mucho más fuerte que lo poco que se cuela del juego.
        let voz: Vec<f32> = (0..100)
            .map(|i| if (i / 6) % 2 == 0 { -18.0 } else { -45.0 + (i % 5) as f32 })
            .collect();
        llenar(&mut m, t0, &voz);
        assert!(!es_eco(&j, &m, t0 + TRAMO * 100));
    }

    #[test]
    fn sin_juego_nunca_es_eco() {
        let t0 = Instant::now();
        let (j, mut m) = (Envolvente::default(), Envolvente::default());
        llenar(&mut m, t0, &juego(100));
        assert!(!es_eco(&j, &m, t0 + TRAMO * 100));
        assert_eq!(correlacion(&[1.0; 20], &[2.0; 20]), 0.0, "plano");
    }

    #[test]
    fn se_queda_solo_con_lo_reciente() {
        let t0 = Instant::now();
        let mut e = Envolvente::default();
        llenar(&mut e, t0, &juego(500));
        let mas_viejo = e.bloques.front().unwrap().0;
        assert!(t0 + TRAMO * 500 - mas_viejo <= MIRAR + TRAMO * 3);
    }
}
