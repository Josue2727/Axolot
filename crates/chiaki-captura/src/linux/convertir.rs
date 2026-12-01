// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! Lo que entrega la capturadora (YUYV, NV12 o MJPEG) → NV12 sin relleno, que es lo que dibuja
//! la GPU (ver `docs/VIDEO-GPU-LINUX.md`).
//!
//! - **YUYV** (4:2:2 empaquetado, lo mejor de un MS2130 por USB 3): la luma se copia y el croma
//!   de cada par de filas se promedia. Es un pase por memoria, sin multiplicaciones.
//! - **NV12**: solo se quita el relleno de las filas.
//! - **MJPEG** (lo que queda por USB 2): cada fotograma se decodifica con el FFmpeg que ya
//!   carga Axolot ([`chiaki_media::mjpeg`]).

use std::time::Instant;

use chiaki_media::mjpeg::DecodificadorMjpeg;

use super::v4l2::Crudo;
use crate::Fotograma;
use crate::formato::{self, Sub};

/// Por qué no se pudo convertir un fotograma.
#[derive(Debug, PartialEq, Eq)]
pub enum Fallo {
    /// El búfer es más corto de lo que pide su tamaño (fotograma cortado).
    Corto,
    /// Formato que no sabemos leer.
    Formato,
    /// El JPEG no se pudo decodificar.
    Jpeg(String),
    /// El decodificador todavía no entregó imagen (pasa con el primer fotograma).
    SinImagen,
}

impl std::fmt::Display for Fallo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fallo::Corto => f.write_str("truncated frame"),
            Fallo::Formato => f.write_str("unsupported pixel format"),
            Fallo::Jpeg(e) => write!(f, "JPEG decode failed: {e}"),
            Fallo::SinImagen => f.write_str("no picture yet"),
        }
    }
}

/// YUYV → NV12. `paso` = bytes por fila del origen (0 = sin relleno). El tamaño se recorta a
/// par, que es lo que admite NV12.
pub fn yuyv_a_nv12(datos: &[u8], ancho: u32, alto: u32, paso: u32) -> Result<Vec<u8>, Fallo> {
    let (w, h) = ((ancho & !1) as usize, (alto & !1) as usize);
    let paso = if paso == 0 {
        ancho as usize * 2
    } else {
        paso as usize
    };
    if w == 0 || h == 0 || paso < w * 2 || datos.len() < paso * (h - 1) + w * 2 {
        return Err(Fallo::Corto);
    }
    let mut nv12 = vec![0u8; w * h * 3 / 2];
    let (luma, croma) = nv12.split_at_mut(w * h);
    for (fila, salida) in luma.chunks_exact_mut(w).enumerate() {
        let origen = &datos[fila * paso..fila * paso + w * 2];
        for (y, par) in salida.iter_mut().zip(origen.as_chunks::<2>().0) {
            *y = par[0];
        }
    }
    for (fila, salida) in croma.chunks_exact_mut(w).enumerate() {
        let arriba = &datos[fila * 2 * paso..fila * 2 * paso + w * 2];
        let abajo = &datos[(fila * 2 + 1) * paso..(fila * 2 + 1) * paso + w * 2];
        // Cada 4 bytes: Y0 U Y1 V. El croma está en los impares.
        for ((uv, a), b) in salida
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(arriba.as_chunks::<4>().0)
            .zip(abajo.as_chunks::<4>().0)
        {
            uv[0] = (u16::from(a[1]) + u16::from(b[1])).div_ceil(2) as u8;
            uv[1] = (u16::from(a[3]) + u16::from(b[3])).div_ceil(2) as u8;
        }
    }
    Ok(nv12)
}

/// NV12 con relleno en las filas → NV12 compacto.
pub fn nv12_compacto(datos: &[u8], ancho: u32, alto: u32, paso: u32) -> Result<Vec<u8>, Fallo> {
    let (w, h) = ((ancho & !1) as usize, (alto & !1) as usize);
    let paso = if paso == 0 {
        ancho as usize
    } else {
        paso as usize
    };
    // El plano de croma empieza después de TODAS las filas de luma del origen.
    let croma_en = paso * alto as usize;
    if w == 0 || h == 0 || paso < w || datos.len() < croma_en + paso * (h / 2 - 1) + w {
        return Err(Fallo::Corto);
    }
    let mut nv12 = Vec::with_capacity(w * h * 3 / 2);
    for fila in 0..h {
        nv12.extend_from_slice(&datos[fila * paso..fila * paso + w]);
    }
    for fila in 0..h / 2 {
        nv12.extend_from_slice(&datos[croma_en + fila * paso..croma_en + fila * paso + w]);
    }
    Ok(nv12)
}

/// Convierte los fotogramas de una captura. Guarda el decodificador de MJPEG, que se crea la
/// primera vez que hace falta.
#[derive(Default)]
pub struct Conversor {
    mjpeg: Option<DecodificadorMjpeg>,
}

impl Conversor {
    pub fn nuevo() -> Self {
        Self::default()
    }

    fn mjpeg(&mut self, datos: &[u8]) -> Result<(Vec<u8>, u32, u32), Fallo> {
        if self.mjpeg.is_none() {
            self.mjpeg = Some(DecodificadorMjpeg::nuevo().map_err(|e| Fallo::Jpeg(e.to_string()))?);
        }
        let dec = self.mjpeg.as_mut().ok_or(Fallo::Formato)?;
        match dec.decodificar(datos) {
            Ok(Some(f)) => Ok((f.datos, f.ancho, f.alto)),
            Ok(None) => Err(Fallo::SinImagen),
            Err(e) => Err(Fallo::Jpeg(e.to_string())),
        }
    }

    /// Lo que salió del dispositivo → [`Fotograma`] en NV12 compacto (`sub` queda en `Nv12`: es
    /// lo que hay en `datos`; el formato de origen lo sabe quien eligió el modo).
    pub fn a_fotograma(&mut self, crudo: &Crudo<'_>, secuencia: u64) -> Result<Fotograma, Fallo> {
        let (datos, ancho, alto) = match crudo.sub {
            Sub::Yuy2 => (
                yuyv_a_nv12(crudo.datos, crudo.ancho, crudo.alto, crudo.paso)?,
                crudo.ancho & !1,
                crudo.alto & !1,
            ),
            Sub::Nv12 => (
                nv12_compacto(crudo.datos, crudo.ancho, crudo.alto, crudo.paso)?,
                crudo.ancho & !1,
                crudo.alto & !1,
            ),
            Sub::Mjpg => self.mjpeg(crudo.datos)?,
            // Extra: los de 10 bits (HDR), por ahora solo en el visor de Windows.
            Sub::P010 | Sub::Y210 | Sub::Otro => return Err(Fallo::Formato),
        };
        let negro = formato::casi_negro(
            &datos,
            Sub::Nv12,
            ancho as usize,
            alto as usize,
            ancho as usize,
        );
        Ok(Fotograma {
            datos,
            sub: Sub::Nv12,
            ancho,
            alto,
            llegada: Instant::now(),
            secuencia,
            negro,
            senal: None,
        })
    }
}

/// [`Fotograma`] en NV12 compacto → superficie para el renderer de gpui, sin copiar los datos.
pub fn a_superficie(f: Fotograma) -> gpui::SurfaceFrame {
    debug_assert_eq!(f.sub, Sub::Nv12);
    gpui::SurfaceFrame {
        // +1: el renderer usa el id para saber si ya subió el fotograma, y parte de «ninguno».
        id: f.secuencia.wrapping_add(1),
        width: f.ancho,
        height: f.alto,
        y_stride: f.ancho,
        cb_cr_offset: f.ancho as usize * f.alto as usize,
        cb_cr_stride: f.ancho,
        data: f.datos,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn yuyv_conserva_la_luma_y_promedia_el_croma() {
        // 4×2: fila de arriba con U=100, V=200; la de abajo con U=110, V=210.
        let arriba = [10, 100, 20, 200, 30, 100, 40, 200];
        let abajo = [50, 110, 60, 210, 70, 110, 80, 210];
        let datos: Vec<u8> = arriba.iter().chain(abajo.iter()).copied().collect();
        let nv12 = yuyv_a_nv12(&datos, 4, 2, 0).unwrap();
        assert_eq!(&nv12[..8], &[10, 20, 30, 40, 50, 60, 70, 80]);
        assert_eq!(&nv12[8..], &[105, 205, 105, 205]);
        // Con relleno en las filas (paso 12 en vez de 8) sale lo mismo.
        let mut con_relleno = Vec::new();
        for fila in [arriba, abajo] {
            con_relleno.extend_from_slice(&fila);
            con_relleno.extend_from_slice(&[0xEE; 4]);
        }
        assert_eq!(yuyv_a_nv12(&con_relleno, 4, 2, 12).unwrap(), nv12);
        assert_eq!(yuyv_a_nv12(&datos[..10], 4, 2, 0), Err(Fallo::Corto));
        // Tamaños impares se recortan a par.
        let impar = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        assert_eq!(yuyv_a_nv12(&impar, 3, 2, 0).unwrap().len(), 6);
    }

    #[test]
    fn nv12_sin_relleno() {
        // 2×2 con paso 4: Y, Y, relleno, relleno.
        let datos = [1, 2, 9, 9, 3, 4, 9, 9, 50, 60, 9, 9];
        assert_eq!(
            nv12_compacto(&datos, 2, 2, 4).unwrap(),
            [1, 2, 3, 4, 50, 60]
        );
        assert_eq!(
            nv12_compacto(&datos[..6], 2, 2, 0).unwrap(),
            [1, 2, 9, 9, 3, 4]
        );
        assert_eq!(nv12_compacto(&datos[..5], 2, 2, 4), Err(Fallo::Corto));
    }

    #[test]
    fn fotograma_a_superficie_valida() {
        let datos = vec![128u8; 4 * 2 * 2];
        let crudo = Crudo {
            datos: &datos,
            sub: Sub::Yuy2,
            ancho: 4,
            alto: 2,
            paso: 0,
        };
        let f = Conversor::nuevo().a_fotograma(&crudo, 7).unwrap();
        assert_eq!(
            (f.ancho, f.alto, f.sub, f.datos.len()),
            (4, 2, Sub::Nv12, 12)
        );
        let s = a_superficie(f);
        assert!(s.is_valid());
        assert_eq!(s.id, 8);
        let raro = Crudo {
            datos: &datos,
            sub: Sub::Otro,
            ancho: 4,
            alto: 2,
            paso: 0,
        };
        assert!(matches!(
            Conversor::nuevo().a_fotograma(&raro, 0),
            Err(Fallo::Formato)
        ));
    }
}
