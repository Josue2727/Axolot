// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Pasa el audio del micrófono (44,1/48 kHz o lo que dé) a los 16 kHz de YAMNet: interpolación
//! con un sinc enventanado (Blackman) que además filtra por debajo de 7,6 kHz para que no se
//! cuele nada por encima de la mitad de 16 kHz. Sirve por bloques: guarda la cola de cada uno.

use std::f64::consts::PI;

const SALIDA: f64 = 16_000.0;
/// Muestras de entrada a cada lado del punto.
const MITAD: usize = 16;
const CORTE_HZ: f64 = 7_600.0;

pub struct Remuestreo {
    /// Entrada por salida (p. ej. 3 a 48 kHz).
    razon: f64,
    /// Frecuencia de corte en ciclos por muestra de entrada.
    corte: f64,
    /// Entrada pendiente (incluye las [`MITAD`] de antes).
    cola: Vec<f32>,
    /// Posición de la próxima salida dentro de `cola`.
    t: f64,
}

impl Remuestreo {
    pub fn nuevo(hz: u32) -> Self {
        let hz = f64::from(hz.max(8_000));
        Remuestreo {
            razon: hz / SALIDA,
            corte: (CORTE_HZ / hz).min(0.5),
            cola: vec![0.0; MITAD],
            t: MITAD as f64,
        }
    }

    /// Agrega `entrada` y deja en `salida` las muestras a 16 kHz que ya se pueden calcular.
    pub fn empujar(&mut self, entrada: &[f32], salida: &mut Vec<f32>) {
        if (self.razon - 1.0).abs() < 1e-9 {
            salida.extend_from_slice(entrada);
            return;
        }
        self.cola.extend_from_slice(entrada);
        while self.t + MITAD as f64 + 1.0 <= self.cola.len() as f64 {
            let base = self.t.floor() as usize;
            let frac = self.t - base as f64;
            let mut s = 0.0f64;
            for k in 0..2 * MITAD {
                let i = base + k + 1 - MITAD;
                let d = (k as f64 + 1.0 - MITAD as f64) - frac;
                s += f64::from(self.cola[i]) * self.nucleo(d);
            }
            salida.push(s as f32);
            self.t += self.razon;
        }
        // Se quedan las muestras que hacen falta para las salidas siguientes.
        let quitar = (self.t.floor() as usize).saturating_sub(MITAD);
        if quitar > 0 {
            self.cola.drain(..quitar);
            self.t -= quitar as f64;
        }
    }

    fn nucleo(&self, d: f64) -> f64 {
        let x = 2.0 * self.corte * d;
        let sinc = if x.abs() < 1e-12 {
            1.0
        } else {
            (PI * x).sin() / (PI * x)
        };
        let n = d / MITAD as f64;
        if n.abs() >= 1.0 {
            return 0.0;
        }
        let ventana = 0.42 + 0.5 * (PI * n).cos() + 0.08 * (2.0 * PI * n).cos();
        2.0 * self.corte * sinc * ventana
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tono(hz: f64, tasa: u32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * PI * hz * i as f64 / f64::from(tasa)).sin() as f32 * 0.5)
            .collect()
    }

    fn amplitud(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt() * 2f32.sqrt()
    }

    #[test]
    fn de_48_khz_por_bloques_conserva_el_tono_y_el_largo() {
        let entrada = tono(1000.0, 48_000, 48_000);
        let mut r = Remuestreo::nuevo(48_000);
        let mut s = Vec::new();
        for b in entrada.chunks(480) {
            r.empujar(b, &mut s);
        }
        assert!((s.len() as i64 - 16_000).abs() <= 20, "{}", s.len());
        let medio = &s[1000..15_000];
        assert!((amplitud(medio) - 0.5).abs() < 0.02, "{}", amplitud(medio));
        // Igual que un 1 kHz generado directamente a 16 kHz (con el retraso del filtro).
        let directo = tono(1000.0, 16_000, 16_000);
        let mejor = (0..40)
            .map(|d| {
                medio
                    .iter()
                    .zip(&directo[1000 - d..])
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0f32, f32::max)
            })
            .fold(f32::MAX, f32::min);
        assert!(mejor < 0.02, "{mejor}");
    }

    #[test]
    fn lo_que_no_cabe_en_16_khz_se_filtra() {
        let mut r = Remuestreo::nuevo(48_000);
        let mut s = Vec::new();
        r.empujar(&tono(12_000.0, 48_000, 48_000), &mut s);
        assert!(amplitud(&s[1000..15_000]) < 0.01);
    }

    #[test]
    fn a_16_khz_pasa_igual_y_a_44_1_tambien_funciona() {
        let mut r = Remuestreo::nuevo(16_000);
        let mut s = Vec::new();
        r.empujar(&[0.1, 0.2, 0.3], &mut s);
        assert_eq!(s, vec![0.1, 0.2, 0.3]);
        let mut r = Remuestreo::nuevo(44_100);
        let mut s = Vec::new();
        for b in tono(440.0, 44_100, 44_100).chunks(441) {
            r.empujar(b, &mut s);
        }
        assert!((s.len() as i64 - 16_000).abs() <= 20, "{}", s.len());
        assert!((amplitud(&s[1000..15_000]) - 0.5).abs() < 0.02);
    }
}
