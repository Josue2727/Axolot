// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot.
//! Decodificador de MJPEG (un JPEG por fotograma) con el FFmpeg que ya carga Axolot.
//!
//! Lo usa el visor de la capturadora en Linux: por USB 2 las capturadoras entregan MJPEG. Se
//! usa FFmpeg y no un decodificador de JPEG suelto porque el MJPEG de las cámaras USB tiene sus
//! rarezas (fotogramas sin tablas de Huffman, marcadores de reinicio) y el de FFmpeg las conoce.
//!
//! La salida es NV12 compacto, que es lo que dibuja la GPU.

use std::ffi::CStr;
use std::os::raw::c_int;
use std::ptr::{self, NonNull};

use chiaki_core::{ChiakiError, ChiakiResult};

use crate::ffmpeg::{self, sys};

// Formatos planares que entrega el decodificador de MJPEG (libavutil/pixfmt.h; estos números
// son de los primeros del enum y no han cambiado nunca).
const YUV420P: c_int = 0;
const YUV422P: c_int = 4;
const YUV444P: c_int = 5;
const YUVJ420P: c_int = 12;
const YUVJ422P: c_int = 13;
const YUVJ444P: c_int = 14;

/// Un fotograma decodificado, en NV12 sin relleno.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FotogramaNv12 {
    pub ancho: u32,
    pub alto: u32,
    /// `ancho * alto` bytes de luma y después `ancho * alto / 2` de croma intercalado.
    pub datos: Vec<u8>,
}

/// Decodificador de MJPEG por software.
pub struct DecodificadorMjpeg {
    lib: &'static ffmpeg::FfmpegLib,
    ctx: NonNull<sys::AVCodecContext>,
    paquete: NonNull<sys::AVPacket>,
    cuadro: NonNull<sys::AVFrame>,
}

// SAFETY: el contexto solo se usa desde el hilo que tiene el decodificador (`&mut self`).
unsafe impl Send for DecodificadorMjpeg {}

impl DecodificadorMjpeg {
    pub fn nuevo() -> ChiakiResult<Self> {
        let lib = ffmpeg::init()?;
        let api = lib.api();
        let nombre: &CStr = c"mjpeg";
        // SAFETY: llamadas de FFmpeg con punteros recién creados; cada fallo se comprueba y
        // libera lo anterior.
        unsafe {
            let codec = (api.avcodec_find_decoder_by_name)(nombre.as_ptr());
            if codec.is_null() {
                tracing::error!("MJPEG decoder not available in this FFmpeg");
                return Err(ChiakiError::Uninitialized);
            }
            let mut ctx = (api.avcodec_alloc_context3)(codec);
            let Some(ctx_nn) = NonNull::new(ctx) else {
                return Err(ChiakiError::Memory);
            };
            if (api.avcodec_open2)(ctx, codec, ptr::null_mut()) < 0 {
                (api.avcodec_free_context)(&mut ctx);
                return Err(ChiakiError::Unknown);
            }
            let mut paquete = (api.av_packet_alloc)();
            let mut cuadro = (api.av_frame_alloc)();
            match (NonNull::new(paquete), NonNull::new(cuadro)) {
                (Some(p), Some(c)) => Ok(DecodificadorMjpeg {
                    lib,
                    ctx: ctx_nn,
                    paquete: p,
                    cuadro: c,
                }),
                _ => {
                    if !paquete.is_null() {
                        (api.av_packet_free)(&mut paquete);
                    }
                    if !cuadro.is_null() {
                        (api.av_frame_free)(&mut cuadro);
                    }
                    (api.avcodec_free_context)(&mut ctx);
                    Err(ChiakiError::Memory)
                }
            }
        }
    }

    /// Decodifica un JPEG completo. `Ok(None)` si el decodificador todavía no entrega imagen.
    pub fn decodificar(&mut self, jpeg: &[u8]) -> ChiakiResult<Option<FotogramaNv12>> {
        let api = self.lib.api();
        let Ok(largo) = c_int::try_from(jpeg.len()) else {
            return Err(ChiakiError::InvalidData);
        };
        // SAFETY: el paquete apunta a `jpeg` solo durante `avcodec_send_packet` (FFmpeg copia lo
        // que necesita) y el cuadro se lee antes de soltarlo.
        unsafe {
            let p = &mut *self.paquete.as_ptr();
            p.data = jpeg.as_ptr().cast_mut();
            p.size = largo;
            let r = (api.avcodec_send_packet)(self.ctx.as_ptr(), self.paquete.as_ptr());
            p.data = ptr::null_mut();
            p.size = 0;
            if r < 0 && r != sys::AVERROR_EAGAIN {
                return Err(ChiakiError::InvalidData);
            }
            let r = (api.avcodec_receive_frame)(self.ctx.as_ptr(), self.cuadro.as_ptr());
            if r == sys::AVERROR_EAGAIN {
                return Ok(None);
            }
            if r < 0 {
                return Err(ChiakiError::InvalidData);
            }
            let salida = Self::a_nv12(&*self.cuadro.as_ptr());
            (api.av_frame_unref)(self.cuadro.as_ptr());
            salida.map(Some)
        }
    }

    /// Planos Y, Cb y Cr del cuadro → NV12 compacto.
    ///
    /// # Safety
    /// `f` es un cuadro recién decodificado: sus planos miden lo que dicen su formato y tamaño.
    unsafe fn a_nv12(f: &sys::AVFrame) -> ChiakiResult<FotogramaNv12> {
        // (divisor horizontal, divisor vertical) del croma.
        let (dx, dy) = match f.format {
            YUV420P | YUVJ420P => (2usize, 2usize),
            YUV422P | YUVJ422P => (2, 1),
            YUV444P | YUVJ444P => (1, 1),
            otro => {
                tracing::warn!("MJPEG: unsupported pixel format {otro}");
                return Err(ChiakiError::InvalidData);
            }
        };
        let (ancho, alto) = (
            (f.width.max(0) as usize) & !1,
            (f.height.max(0) as usize) & !1,
        );
        let pasos = [f.linesize[0], f.linesize[1], f.linesize[2]];
        if ancho == 0
            || alto == 0
            || pasos.iter().any(|p| *p <= 0)
            || f.data[..3].iter().any(|d| d.is_null())
        {
            return Err(ChiakiError::InvalidData);
        }
        let pasos = pasos.map(|p| p as usize);
        let (croma_ancho, croma_alto) = (f.width as usize / dx, f.height as usize / dy);
        // SAFETY: lo garantiza quien llama (planos de `paso * filas` bytes).
        let (y, cb, cr) = unsafe {
            (
                std::slice::from_raw_parts(f.data[0], pasos[0] * f.height as usize),
                std::slice::from_raw_parts(f.data[1], pasos[1] * croma_alto.max(1)),
                std::slice::from_raw_parts(f.data[2], pasos[2] * croma_alto.max(1)),
            )
        };
        let mut datos = vec![0u8; ancho * alto * 3 / 2];
        let (luma, croma) = datos.split_at_mut(ancho * alto);
        for (fila, salida) in luma.chunks_exact_mut(ancho).enumerate() {
            salida.copy_from_slice(&y[fila * pasos[0]..fila * pasos[0] + ancho]);
        }
        for (fila, salida) in croma.chunks_exact_mut(ancho).enumerate() {
            // Fila(s) de croma de origen que cubren las dos filas de luma de esta fila NV12.
            let a = (fila * 2 / dy).min(croma_alto - 1);
            let b = ((fila * 2 + 1) / dy).min(croma_alto - 1);
            for (x, uv) in salida.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let c0 = (x * 2 / dx).min(croma_ancho - 1);
                let c1 = ((x * 2 + 1) / dx).min(croma_ancho - 1);
                let media = |plano: &[u8], paso: usize| {
                    let s = u16::from(plano[a * paso + c0])
                        + u16::from(plano[a * paso + c1])
                        + u16::from(plano[b * paso + c0])
                        + u16::from(plano[b * paso + c1]);
                    ((s + 2) / 4) as u8
                };
                uv[0] = media(cb, pasos[1]);
                uv[1] = media(cr, pasos[2]);
            }
        }
        Ok(FotogramaNv12 {
            ancho: ancho as u32,
            alto: alto as u32,
            datos,
        })
    }
}

impl Drop for DecodificadorMjpeg {
    fn drop(&mut self) {
        let api = self.lib.api();
        // SAFETY: cada puntero se libera una sola vez con su función.
        unsafe {
            let mut p = self.paquete.as_ptr();
            (api.av_packet_free)(&mut p);
            let mut c = self.cuadro.as_ptr();
            (api.av_frame_free)(&mut c);
            let mut ctx = self.ctx.as_ptr();
            (api.avcodec_free_context)(&mut ctx);
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// `tests/datos/barras.jpg`: 64×48, barras de color (rojo, verde, azul y blanco), 4:2:2.
    const BARRAS: &[u8] = include_bytes!("../tests/datos/barras.jpg");

    /// Un FFmpeg sin decodificador de MJPEG (compilación a medida) no es un fallo de la prueba.
    fn decodificador() -> Option<DecodificadorMjpeg> {
        match DecodificadorMjpeg::nuevo() {
            Ok(dec) => Some(dec),
            Err(ChiakiError::Uninitialized) => {
                eprintln!("skipped: this FFmpeg has no MJPEG decoder");
                None
            }
            Err(e) => panic!("MJPEG decoder: {e}"),
        }
    }

    #[test]
    fn decodifica_un_jpeg_a_nv12() {
        crate::test_setup::reference_dlls();
        let Some(mut dec) = decodificador() else {
            return;
        };
        let f = dec.decodificar(BARRAS).expect("decode").expect("frame");
        assert_eq!((f.ancho, f.alto), (64, 48));
        assert_eq!(f.datos.len(), 64 * 48 * 3 / 2);
        // Centro de cada barra (16 px de ancho): luma y croma de rojo, verde, azul y blanco.
        let y = |x: usize| i32::from(f.datos[24 * 64 + x]);
        let uv = |x: usize| {
            let i = 64 * 48 + 12 * 64 + (x / 2) * 2;
            (i32::from(f.datos[i]), i32::from(f.datos[i + 1]))
        };
        let cerca = |a: i32, b: i32| (a - b).abs() <= 12;
        // JPEG usa BT.601 de rango completo: rojo (76, 85, 255), verde (150, 44, 21),
        // azul (29, 255, 107), blanco (255, 128, 128).
        for (x, (ey, eu, ev)) in [
            (8, (76, 85, 255)),
            (24, (150, 44, 21)),
            (40, (29, 255, 107)),
            (56, (255, 128, 128)),
        ] {
            let (u, v) = uv(x);
            assert!(
                cerca(y(x), ey) && cerca(u, eu) && cerca(v, ev),
                "x={x}: {} {u} {v}",
                y(x)
            );
        }
        // Un segundo fotograma por el mismo decodificador.
        assert!(dec.decodificar(BARRAS).expect("decode").is_some());
    }

    #[test]
    fn lo_que_no_es_jpeg_da_error() {
        crate::test_setup::reference_dlls();
        let Some(mut dec) = decodificador() else {
            return;
        };
        assert!(dec
            .decodificar(b"esto no es un JPEG, ni se le parece")
            .is_err());
        // Y el decodificador sigue sirviendo.
        assert!(dec.decodificar(BARRAS).expect("decode").is_some());
    }
}
