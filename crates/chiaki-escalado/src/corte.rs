// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Cortes de escena: FSR acumula cuadros anteriores, y en un corte (cambio de plano, menú que
//! aparece de golpe, pantalla en negro) esa historia ya no sirve y hay que pedir `reset`.
//!
//! Se decide en la CPU con el cuadro que llega por la capturadora (todavía YUV), mirando una
//! muestra de la luma (1 de cada 8×8 píxeles: ~32 000 en 1080p, unos µs): su histograma y su
//! media. Un paneo rápido mueve la imagen pero deja casi igual el histograma; un corte lo
//! cambia. Así no hay que leer nada de la GPU (que obligaría a esperarla) y el `reset` llega en
//! el mismo cuadro del corte.

/// Cajones del histograma de luma.
const CAJONES: usize = 32;
/// Cada cuántos píxeles (en x y en y) se toma una muestra.
const PASO: usize = 8;

/// Resumen de la luma de un cuadro.
#[derive(Clone, Debug, PartialEq)]
pub struct Huella {
    histograma: [u32; CAJONES],
    muestras: u32,
    /// Luma media, 0–1.
    media: f32,
}

impl Huella {
    /// Huella de un plano de luma de 8 bits: `fila` bytes por fila y `bytes_por_pixel` entre un
    /// píxel y el siguiente (1 en NV12; 2 en YUY2, donde la luma va en los bytes pares).
    pub fn de_luma(
        datos: &[u8],
        ancho: usize,
        alto: usize,
        fila: usize,
        bytes_por_pixel: usize,
    ) -> Huella {
        let mut histograma = [0u32; CAJONES];
        let mut suma = 0u64;
        let mut muestras = 0u32;
        for y in (PASO / 2..alto).step_by(PASO) {
            let base = y * fila;
            for x in (PASO / 2..ancho).step_by(PASO) {
                let Some(&l) = datos.get(base + x * bytes_por_pixel) else {
                    break;
                };
                histograma[usize::from(l) * CAJONES / 256] += 1;
                suma += u64::from(l);
                muestras += 1;
            }
        }
        Huella {
            histograma,
            muestras,
            media: if muestras == 0 {
                0.0
            } else {
                suma as f32 / muestras as f32 / 255.0
            },
        }
    }

    /// Distancia entre histogramas normalizados (L1, de 0 = iguales a 2 = sin nada en común).
    pub fn distancia(&self, otra: &Huella) -> f32 {
        if self.muestras == 0 || otra.muestras == 0 {
            return 2.0;
        }
        let (a, b) = (self.muestras as f32, otra.muestras as f32);
        self.histograma
            .iter()
            .zip(&otra.histograma)
            .map(|(&x, &y)| (x as f32 / a - y as f32 / b).abs())
            .sum()
    }
}

/// Decide si cada cuadro nuevo es un corte respecto del anterior.
#[derive(Debug)]
pub struct Detector {
    anterior: Option<Huella>,
    /// Distancia de histogramas a partir de la cual es corte.
    pub umbral_histograma: f32,
    /// Salto de la luma media (0–1) a partir del cual es corte (destellos, fundidos de golpe).
    pub umbral_media: f32,
}

impl Default for Detector {
    fn default() -> Detector {
        Detector {
            anterior: None,
            umbral_histograma: 0.6,
            umbral_media: 0.18,
        }
    }
}

impl Detector {
    /// ¿`h` (el cuadro nuevo) es un corte? El primer cuadro siempre lo es (no hay historia).
    pub fn es_corte(&mut self, h: Huella) -> bool {
        let corte = match &self.anterior {
            None => true,
            Some(a) => {
                h.distancia(a) > self.umbral_histograma
                    || (h.media - a.media).abs() > self.umbral_media
            }
        };
        self.anterior = Some(h);
        corte
    }

    /// Olvida el cuadro anterior: el próximo cuenta como corte (cambio de tamaño, sin señal).
    pub fn olvidar(&mut self) {
        self.anterior = None;
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Plano de luma `w`×`h` con franjas verticales de `ancho_franja` píxeles desplazadas `dx`.
    fn franjas(w: usize, h: usize, ancho_franja: usize, dx: usize, a: u8, b: u8) -> Vec<u8> {
        let mut v = Vec::with_capacity(w * h);
        for _ in 0..h {
            for x in 0..w {
                v.push(if ((x + dx) / ancho_franja).is_multiple_of(2) { a } else { b });
            }
        }
        v
    }

    #[test]
    fn el_primer_cuadro_es_corte_y_el_mismo_no() {
        let mut d = Detector::default();
        let f = franjas(256, 144, 16, 0, 40, 200);
        assert!(d.es_corte(Huella::de_luma(&f, 256, 144, 256, 1)));
        assert!(!d.es_corte(Huella::de_luma(&f, 256, 144, 256, 1)));
    }

    #[test]
    fn un_paneo_no_es_corte() {
        let mut d = Detector::default();
        for dx in (0..64).step_by(7) {
            let f = franjas(256, 144, 16, dx, 40, 200);
            let corte = d.es_corte(Huella::de_luma(&f, 256, 144, 256, 1));
            assert_eq!(corte, dx == 0, "dx = {dx}");
        }
    }

    #[test]
    fn otra_escena_y_un_destello_si_son_corte() {
        let mut d = Detector::default();
        let oscura = franjas(256, 144, 16, 0, 20, 60);
        let clara = franjas(256, 144, 16, 0, 150, 240);
        assert!(d.es_corte(Huella::de_luma(&oscura, 256, 144, 256, 1)));
        assert!(d.es_corte(Huella::de_luma(&clara, 256, 144, 256, 1)));
        // Mismo histograma pero más brillo de golpe: también.
        let a = franjas(256, 144, 16, 0, 60, 120);
        let b = franjas(256, 144, 16, 0, 120, 180);
        d.olvidar();
        assert!(d.es_corte(Huella::de_luma(&a, 256, 144, 256, 1)));
        assert!(d.es_corte(Huella::de_luma(&b, 256, 144, 256, 1)));
    }

    #[test]
    fn yuy2_lee_la_luma_de_los_bytes_pares() {
        // YUY2: Y0 U Y1 V. Croma en 255 y luma en 10: la media tiene que salir de la luma.
        let (w, h) = (64usize, 32usize);
        let mut datos = Vec::new();
        for _ in 0..h {
            for _ in 0..w / 2 {
                datos.extend_from_slice(&[10, 255, 10, 255]);
            }
        }
        let hu = Huella::de_luma(&datos, w, h, w * 2, 2);
        assert!((hu.media - 10.0 / 255.0).abs() < 1e-6);
        assert_eq!(hu.muestras, 8 * 4);
    }

    #[test]
    fn vacio_no_rompe() {
        let a = Huella::de_luma(&[], 0, 0, 0, 1);
        assert_eq!(a.distancia(&a), 2.0);
        let mut d = Detector::default();
        assert!(d.es_corte(a.clone()));
        assert!(d.es_corte(a));
    }
}
