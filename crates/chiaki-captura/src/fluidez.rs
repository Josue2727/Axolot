// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Fluidez: imágenes intermedias entre fotogramas (interpolación) para que la capturadora se
//! vea más suave, como hace Veyra. Aquí va lo que no depende de la GPU:
//!
//! - [`repetido`]: los juegos a 30 fps llegan por la capturadora a 60 con cada imagen dos
//!   veces. Las repetidas se quitan antes de interpolar (si no, la intermedia sería igual).
//!   Se compara una muestra de la luma y se toleran unos pocos cambios de ±3 niveles (el ruido
//!   de la capturadora), como en Veyra (`docs/DEDUP_PRECISE`).
//! - [`Ritmo`]: el intervalo entre fotogramas distintos. La intermedia se muestra al llegar el
//!   nuevo y el nuevo medio intervalo después: el retraso extra es medio fotograma (8 ms a
//!   60 fps, 17 ms a 30 fps) más lo que tarde la GPU.

use std::time::{Duration, Instant};

use crate::formato::Sub;

/// Paso de la muestra: 1 de cada 4 píxeles en horizontal y en vertical.
const PASO: usize = 4;
/// Diferencia (en niveles de luma) que se considera ruido de la capturadora.
const RUIDO: u8 = 3;
/// Muestras distintas que todavía cuentan como «la misma imagen».
const TOLERANCIA: usize = 8;

/// Luma muestreada del fotograma (rellena `salida`, que se reutiliza entre llamadas).
pub fn muestra(datos: &[u8], sub: Sub, ancho: usize, alto: usize, salida: &mut Vec<u8>) {
    salida.clear();
    let (fila, paso_x) = match sub {
        // YUY2: Y U Y V; la luma está en los bytes pares.
        Sub::Yuy2 => (ancho * 2, PASO * 2),
        _ => (ancho, PASO),
    };
    for y in (0..alto).step_by(PASO) {
        if let Some(f) = datos.get(y * fila..(y + 1) * fila) {
            salida.extend(f.iter().step_by(paso_x));
        }
    }
}

/// ¿Las dos muestras son la misma imagen (salvo ruido)?
pub fn repetido(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && !a.is_empty()
        && a.iter()
            .zip(b)
            .filter(|(x, y)| x.abs_diff(**y) > RUIDO)
            .take(TOLERANCIA + 1)
            .count()
            <= TOLERANCIA
}

/// Intervalos válidos entre fotogramas distintos (de 120 a 20 fps).
const MINIMO: Duration = Duration::from_millis(8);
const MAXIMO: Duration = Duration::from_millis(50);

/// Qué hacer con un fotograma distinto que acaba de llegar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paso {
    /// Corte (el primero, una pausa, una carga): mostrarlo ya y empezar de nuevo.
    Reinicio,
    /// Mostrar la intermedia ya y el fotograma real tras `mitad`.
    Interpolar { mitad: Duration },
}

/// Ritmo de los fotogramas distintos (media móvil del intervalo).
#[derive(Debug, Default)]
pub struct Ritmo {
    intervalo: Option<Duration>,
    ultimo: Option<Instant>,
}

impl Ritmo {
    pub fn llega(&mut self, t: Instant) -> Paso {
        let previo = self.ultimo.replace(t);
        let Some(d) = previo.map(|p| t.saturating_duration_since(p)) else {
            return Paso::Reinicio;
        };
        let corte = d > MAXIMO * 2 || self.intervalo.is_some_and(|i| d > i * 3);
        if corte {
            self.intervalo = None;
            return Paso::Reinicio;
        }
        let d = d.clamp(MINIMO, MAXIMO);
        let i = match self.intervalo {
            // Media móvil: 80 % lo de antes, 20 % lo nuevo.
            Some(i) => (i * 4 + d) / 5,
            None => d,
        };
        self.intervalo = Some(i);
        Paso::Interpolar { mitad: i / 2 }
    }

    /// Fotogramas distintos por segundo (para el aviso), si ya se sabe.
    pub fn fps(&self) -> Option<f64> {
        self.intervalo.map(|i| 1.0 / i.as_secs_f64())
    }

    pub fn reiniciar(&mut self) {
        *self = Ritmo::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yuy2(ancho: usize, alto: usize, luma: impl Fn(usize, usize) -> u8) -> Vec<u8> {
        let mut v = Vec::with_capacity(ancho * alto * 2);
        for y in 0..alto {
            for x in 0..ancho {
                v.extend_from_slice(&[luma(x, y), 128]);
            }
        }
        v
    }

    #[test]
    fn quita_las_repetidas_con_ruido_y_no_las_que_cambian() {
        let (w, h) = (64, 32);
        let base = yuy2(w, h, |x, y| ((x * 3 + y) % 200) as u8);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        muestra(&base, Sub::Yuy2, w, h, &mut a);
        assert_eq!(a.len(), (w / PASO) * (h / PASO));
        // Ruido de ±2 en todos lados: la misma imagen.
        let ruido = yuy2(w, h, |x, y| ((x * 3 + y) % 200) as u8 + ((x + y) % 3) as u8);
        muestra(&ruido, Sub::Yuy2, w, h, &mut b);
        assert!(repetido(&a, &b));
        // Un objeto que se mueve: distinta.
        let movido = yuy2(w, h, |x, y| {
            if (8..40).contains(&x) && (4..20).contains(&y) {
                255
            } else {
                ((x * 3 + y) % 200) as u8
            }
        });
        muestra(&movido, Sub::Yuy2, w, h, &mut b);
        assert!(!repetido(&a, &b));
        // Otro tamaño o nada: nunca «repetido».
        assert!(!repetido(&a, &a[1..]));
        assert!(!repetido(&[], &[]));
    }

    #[test]
    fn muestra_nv12_lee_solo_la_luma() {
        let (w, h) = (8, 8);
        let mut d: Vec<u8> = (0..(w * h) as u8).collect();
        d.extend(std::iter::repeat_n(200, w * h / 2));
        let mut m = Vec::new();
        muestra(&d, Sub::Nv12, w, h, &mut m);
        assert_eq!(m, vec![0, 4, 32, 36]);
    }

    #[test]
    fn ritmo_a_30_y_60_y_cortes() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut r = Ritmo::default();
        assert_eq!(r.llega(ms(0)), Paso::Reinicio);
        // 30 fps: la intermedia va a mitad, ~16-17 ms.
        let mut ultimo = Paso::Reinicio;
        for i in 1..20 {
            ultimo = r.llega(ms(i * 33));
        }
        let Paso::Interpolar { mitad } = ultimo else {
            panic!("debía interpolar")
        };
        assert!((15..=18).contains(&mitad.as_millis()), "{mitad:?}");
        assert!((29.0..31.5).contains(&r.fps().unwrap()));
        // Una pausa larga (menú, carga): se reinicia.
        assert_eq!(r.llega(ms(20 * 33 + 400)), Paso::Reinicio);
        assert_eq!(r.fps(), None);
        // A 60 fps, ~8 ms.
        let base = 20 * 33 + 400;
        for i in 1..30 {
            ultimo = r.llega(ms(base + i * 16));
        }
        assert!(
            matches!(ultimo, Paso::Interpolar { mitad } if (7..=9).contains(&mitad.as_millis()))
        );
        r.reiniciar();
        assert_eq!(r.llega(ms(base + 1000)), Paso::Reinicio);
    }
}
