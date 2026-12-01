// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Ritmo de los fotogramas para [`crate::Frc`]: cuándo mostrar cada imagen.
//!
//! La intermedia entre el fotograma anterior y el nuevo se muestra al llegar el nuevo, y el nuevo
//! medio intervalo después: el retraso extra es medio fotograma (8 ms a 60 fps, 17 ms a 30 fps)
//! más lo que tarde la GPU. El intervalo es una media móvil de lo que tardan en llegar los
//! fotogramas **distintos** (los repetidos se quitan antes). Lo usan el visor de la capturadora
//! y el sink de Remote Play.

use std::time::{Duration, Instant};

/// Intervalos válidos entre fotogramas distintos (de 120 a 20 fps).
const MINIMO: Duration = Duration::from_millis(8);
const MAXIMO: Duration = Duration::from_millis(50);

/// Hz del monitor que hacen falta por cada imagen por segundo que se va a mostrar.
const MARGEN_HZ: f64 = 0.9;

/// ¿Caben las intermedias en el monitor? Con ellas se muestran el doble de imágenes: a 60 fps
/// hacen falta ~108 Hz (120 Hz o más). Si no caben, el monitor las tiraría o cortaría la imagen
/// y se vería peor que sin ellas. Sin dato (Hz o fps desconocidos) se intenta.
pub fn cabe(hz: Option<u32>, fps: Option<f64>) -> bool {
    match (hz, fps) {
        (Some(hz), Some(fps)) => f64::from(hz) >= fps * 2.0 * MARGEN_HZ,
        _ => true,
    }
}

/// Cuánto tiene que durar un cambio de «caben / no caben las intermedias» para que valga.
pub const HISTERESIS: Duration = Duration::from_secs(1);

/// Extra: «¿caben las intermedias?» con histéresis. Una ráfaga de cuadros de la capturadora (USB)
/// bajaba la media un instante a 125 fps y la fluidez se apagaba y prendía decenas de veces en
/// una partida (cada cambio, un tirón). Ahora un cambio vale solo si dura [`HISTERESIS`]; el
/// primer valor vale al instante.
#[derive(Debug, Default)]
pub struct Histeresis {
    estado: Option<bool>,
    distinto_desde: Option<Instant>,
}

impl Histeresis {
    /// El valor firme, dado lo que se ve ahora (`quiere`) en `ahora`.
    pub fn decidir(&mut self, quiere: bool, ahora: Instant) -> bool {
        match self.estado {
            None => {
                self.estado = Some(quiere);
                quiere
            }
            Some(e) if e == quiere => {
                self.distinto_desde = None;
                e
            }
            Some(e) => {
                let desde = *self.distinto_desde.get_or_insert(ahora);
                if ahora.saturating_duration_since(desde) >= HISTERESIS {
                    self.estado = Some(quiere);
                    self.distinto_desde = None;
                    quiere
                } else {
                    e
                }
            }
        }
    }
}

/// Qué hacer con un fotograma distinto que acaba de llegar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paso {
    /// Corte (el primero, una pausa, una carga): mostrarlo ya y empezar de nuevo.
    Reinicio,
    /// Mostrar la intermedia ya y el fotograma real tras `mitad`.
    Interpolar {
        /// Medio intervalo entre fotogramas distintos.
        mitad: Duration,
    },
}

/// Ritmo de los fotogramas distintos (media móvil del intervalo).
#[derive(Debug, Default)]
pub struct Ritmo {
    intervalo: Option<Duration>,
    ultimo: Option<Instant>,
}

impl Ritmo {
    /// Llegó un fotograma distinto en `t`.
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

    /// Corte: el siguiente fotograma empieza de nuevo.
    pub fn reiniciar(&mut self) {
        *self = Ritmo::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_instante_distinto_no_cambia_nada() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut h = Histeresis::default();
        assert!(h.decidir(true, ms(0)), "el primero vale al instante");
        // Una ráfaga de 300 ms que dice «no caben»: sigue mostrándolas.
        assert!(h.decidir(false, ms(100)));
        assert!(h.decidir(false, ms(400)));
        assert!(h.decidir(true, ms(450)));
        // Otra que empieza de cero (la de antes no cuenta).
        assert!(h.decidir(false, ms(500)));
        assert!(h.decidir(false, ms(1400)));
        // Un segundo entero sin lugar: se pausan.
        assert!(!h.decidir(false, ms(1500)));
        // Y vuelven igual: un segundo con lugar.
        assert!(!h.decidir(true, ms(1600)));
        assert!(h.decidir(true, ms(2600)));
    }

    #[test]
    fn caben_las_intermedias() {
        assert!(cabe(Some(60), Some(30.0)));
        assert!(!cabe(Some(60), Some(60.0)));
        assert!(!cabe(Some(100), Some(60.0)));
        assert!(cabe(Some(120), Some(60.0)));
        assert!(cabe(Some(144), Some(60.0)));
        assert!(cabe(Some(165), Some(60.0)));
        assert!(cabe(None, Some(60.0)));
        assert!(cabe(Some(60), None));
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
