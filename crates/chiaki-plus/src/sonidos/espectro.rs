// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! El espectrograma log-mel que espera YAMNet, igual que su `features.py`: audio mono a 16 kHz,
//! cuadros de 400 muestras (25 ms) cada 160 (10 ms) con ventana de Hann periódica, |FFT de 512|,
//! 64 bandas mel (HTK, 125 a 7500 Hz, como `tf.signal.linear_to_mel_weight_matrix`, que deja
//! fuera la banda de continua) y `ln(mel + 0,001)`.

use std::f64::consts::PI;

pub const HZ: u32 = 16_000;
pub const VENTANA: usize = 400;
pub const SALTO: usize = 160;
pub const BANDAS: usize = 64;
const FFT: usize = 512;
const BINS: usize = FFT / 2 + 1;
const MEL_MIN: f64 = 125.0;
const MEL_MAX: f64 = 7500.0;
const DESPLAZAMIENTO: f32 = 0.001;

fn mel(hz: f64) -> f64 {
    1127.0 * (1.0 + hz / 700.0).ln()
}

/// Una banda mel: desde qué bin empieza y sus pesos.
struct Banda {
    desde: usize,
    pesos: Vec<f32>,
}

pub struct Espectro {
    hann: Vec<f32>,
    bandas: Vec<Banda>,
    /// Giros de la FFT (`e^{-2πik/N}`) y orden de bits invertidos.
    giros: Vec<(f32, f32)>,
    orden: Vec<usize>,
}

impl Default for Espectro {
    fn default() -> Self {
        Self::nuevo()
    }
}

impl Espectro {
    pub fn nuevo() -> Self {
        let hann = (0..VENTANA)
            .map(|n| (0.5 - 0.5 * (2.0 * PI * n as f64 / VENTANA as f64).cos()) as f32)
            .collect();
        // Pesos como TF: bins 1..=256 (la continua queda en cero), bordes equiespaciados en mel.
        let nyquist = f64::from(HZ) / 2.0;
        let bordes: Vec<f64> = (0..BANDAS + 2)
            .map(|i| mel(MEL_MIN) + (mel(MEL_MAX) - mel(MEL_MIN)) * i as f64 / (BANDAS + 1) as f64)
            .collect();
        let bin_mel: Vec<f64> = (0..BINS)
            .map(|k| mel(nyquist * k as f64 / (BINS - 1) as f64))
            .collect();
        let bandas = (0..BANDAS)
            .map(|m| {
                let (bajo, centro, alto) = (bordes[m], bordes[m + 1], bordes[m + 2]);
                let w: Vec<f32> = (0..BINS)
                    .map(|k| {
                        if k == 0 {
                            return 0.0;
                        }
                        let s = bin_mel[k];
                        let sube = (s - bajo) / (centro - bajo);
                        let baja = (alto - s) / (alto - centro);
                        sube.min(baja).max(0.0) as f32
                    })
                    .collect();
                let desde = w.iter().position(|&x| x > 0.0).unwrap_or(0);
                let hasta = w.iter().rposition(|&x| x > 0.0).map_or(desde, |i| i + 1);
                Banda {
                    desde,
                    pesos: w[desde..hasta].to_vec(),
                }
            })
            .collect();
        let giros = (0..FFT / 2)
            .map(|k| {
                let a = -2.0 * PI * k as f64 / FFT as f64;
                (a.cos() as f32, a.sin() as f32)
            })
            .collect();
        let bits = FFT.trailing_zeros();
        let orden = (0..FFT)
            .map(|i| i.reverse_bits() >> (usize::BITS - bits))
            .collect();
        Espectro {
            hann,
            bandas,
            giros,
            orden,
        }
    }

    /// Las 64 bandas log-mel de un cuadro de [`VENTANA`] muestras.
    pub fn cuadro(&self, muestras: &[f32], salida: &mut [f32; BANDAS]) {
        debug_assert_eq!(muestras.len(), VENTANA);
        let mut re = [0f32; FFT];
        let mut im = [0f32; FFT];
        for (i, (&x, &w)) in muestras.iter().zip(&self.hann).enumerate() {
            re[self.orden[i]] = x * w;
        }
        // FFT radix 2 en el lugar (la entrada ya va en orden de bits invertidos).
        let mut largo = 2;
        while largo <= FFT {
            let mitad = largo / 2;
            let paso = FFT / largo;
            for inicio in (0..FFT).step_by(largo) {
                for j in 0..mitad {
                    let (c, s) = self.giros[j * paso];
                    let (a, b) = (inicio + j, inicio + j + mitad);
                    let tr = re[b] * c - im[b] * s;
                    let ti = re[b] * s + im[b] * c;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            largo *= 2;
        }
        let mut modulo = [0f32; BINS];
        for (k, m) in modulo.iter_mut().enumerate() {
            *m = (re[k] * re[k] + im[k] * im[k]).sqrt();
        }
        for (s, b) in salida.iter_mut().zip(&self.bandas) {
            let e: f32 = modulo[b.desde..b.desde + b.pesos.len()]
                .iter()
                .zip(&b.pesos)
                .map(|(m, w)| m * w)
                .sum();
            *s = (e + DESPLAZAMIENTO).ln();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_tono_cae_en_su_banda() {
        let e = Espectro::nuevo();
        let mut s = [0f32; BANDAS];
        // 1 kHz: en mel ≈ 1000, la banda 15 (bordes cada ~32 mel desde ~180).
        let tono: Vec<f32> = (0..VENTANA)
            .map(|n| (2.0 * PI * 1000.0 * n as f64 / f64::from(HZ)).sin() as f32 * 0.5)
            .collect();
        e.cuadro(&tono, &mut s);
        let mayor = (0..BANDAS).max_by(|&a, &b| s[a].total_cmp(&s[b])).unwrap();
        let esperada = (0..BANDAS)
            .min_by(|&a, &b| {
                let c = |m: usize| {
                    let paso = (mel(MEL_MAX) - mel(MEL_MIN)) / (BANDAS + 1) as f64;
                    (mel(MEL_MIN) + paso * (m + 1) as f64 - mel(1000.0)).abs()
                };
                c(a).total_cmp(&c(b))
            })
            .unwrap();
        assert!(mayor.abs_diff(esperada) <= 1, "banda {mayor}, esperada {esperada}");
        // El silencio da ln(0,001) en todas.
        e.cuadro(&[0.0; VENTANA], &mut s);
        assert!(s.iter().all(|&x| (x - 0.001f32.ln()).abs() < 1e-5));
    }

    #[test]
    fn la_fft_coincide_con_la_transformada_directa() {
        let e = Espectro::nuevo();
        let x: Vec<f32> = (0..VENTANA).map(|n| ((n * 7919) % 97) as f32 / 97.0 - 0.5).collect();
        let mut s = [0f32; BANDAS];
        e.cuadro(&x, &mut s);
        // DFT directa en f64 para comparar.
        let mut modulo = vec![0f64; BINS];
        for (k, m) in modulo.iter_mut().enumerate() {
            let (mut r, mut i) = (0f64, 0f64);
            for (n, &v) in x.iter().enumerate() {
                let w = 0.5 - 0.5 * (2.0 * PI * n as f64 / VENTANA as f64).cos();
                let a = -2.0 * PI * (k * n) as f64 / FFT as f64;
                r += f64::from(v) * w * a.cos();
                i += f64::from(v) * w * a.sin();
            }
            *m = (r * r + i * i).sqrt();
        }
        for (b, &got) in e.bandas.iter().zip(&s) {
            let ener: f64 = b
                .pesos
                .iter()
                .enumerate()
                .map(|(j, &w)| modulo[b.desde + j] * f64::from(w))
                .sum();
            let want = (ener + f64::from(DESPLAZAMIENTO)).ln();
            assert!((f64::from(got) - want).abs() < 1e-3, "{got} vs {want}");
        }
    }
}
