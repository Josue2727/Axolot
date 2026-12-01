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
//!   60 fps, 17 ms a 30 fps) más lo que tarde la GPU. Vive en `chiaki_amf::ritmo` porque lo
//!   comparte con la fluidez de Remote Play.

pub use chiaki_amf::ritmo::{Paso, Ritmo};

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
    // YUY2: Y U Y V, la luma en los bytes pares. Extra: en 10 bits, el byte alto de cada palabra.
    let fila = sub.bytes_fila(ancho);
    let (desde, bytes) = sub.luma8();
    for y in (0..alto).step_by(PASO) {
        if let Some(f) = datos.get(y * fila + desde..(y + 1) * fila) {
            salida.extend(f.iter().step_by(bytes * PASO));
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
}
