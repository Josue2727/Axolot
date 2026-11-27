// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: espacio de color del video que llega (matriz YUV y rango), tal como lo señala el
//! stream. El decodificador lo anota en cada fotograma y el renderizador GPU lo usa para
//! convertir a RGB con los coeficientes correctos (la PS5 manda HD en BT.709; convertirlo
//! como BT.601 desvía rojos, verdes y tonos de piel).
//!
//! Es un valor global porque solo hay un stream a la vez (como la nitidez del renderizador).

use std::sync::atomic::{AtomicU32, Ordering};

/// Matriz de conversión YUV → RGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matriz {
    Bt601,
    Bt709,
    Bt2020,
}

impl Matriz {
    /// Coeficientes (Kr, Kb) de la norma.
    pub fn kr_kb(self) -> (f32, f32) {
        match self {
            Matriz::Bt601 => (0.299, 0.114),
            Matriz::Bt709 => (0.2126, 0.0722),
            Matriz::Bt2020 => (0.2627, 0.0593),
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Matriz::Bt601 => "BT.601",
            Matriz::Bt709 => "BT.709",
            Matriz::Bt2020 => "BT.2020",
        }
    }
}

/// Colorimetría efectiva de un fotograma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colorimetria {
    pub matriz: Matriz,
    /// `true` = rango completo (0–255); `false` = rango de TV (16–235).
    pub completo: bool,
    /// `true` = HDR10: los valores van en PQ (SMPTE ST 2084), como el HDR de la PS5.
    pub pq: bool,
}

// AVColorSpace / AVColorRange de FFmpeg.
const AVCOL_SPC_BT709: i32 = 1;
const AVCOL_SPC_BT470BG: i32 = 5;
const AVCOL_SPC_SMPTE170M: i32 = 6;
const AVCOL_SPC_BT2020_NCL: i32 = 9;
const AVCOL_SPC_BT2020_CL: i32 = 10;
const AVCOL_RANGE_JPEG: i32 = 2;
/// AVColorTransferCharacteristic: SMPTE ST 2084 (PQ).
const AVCOL_TRC_SMPTE2084: i32 = 16;

/// ¿La transferencia que señala FFmpeg es PQ (HDR10)?
pub fn es_pq(color_trc: i32) -> bool {
    color_trc == AVCOL_TRC_SMPTE2084
}

/// Lo que señala FFmpeg → colorimetría. Sin señal: BT.709 en HD y BT.601 en SD (lo que
/// hacen mpv y libplacebo, el renderizador de chiaki-ng).
pub fn desde_ffmpeg(colorspace: i32, color_range: i32, alto: u32) -> Colorimetria {
    let matriz = match colorspace {
        AVCOL_SPC_BT709 => Matriz::Bt709,
        AVCOL_SPC_BT470BG | AVCOL_SPC_SMPTE170M => Matriz::Bt601,
        AVCOL_SPC_BT2020_NCL | AVCOL_SPC_BT2020_CL => Matriz::Bt2020,
        _ if alto >= 720 => Matriz::Bt709,
        _ => Matriz::Bt601,
    };
    Colorimetria {
        matriz,
        completo: color_range == AVCOL_RANGE_JPEG,
        pq: false,
    }
}

/// 0 = aún no hay video. Bits: 0–1 matriz (1..=3), bit 2 rango completo, bit 3 PQ.
static ACTUAL: AtomicU32 = AtomicU32::new(0);

fn empaquetar(c: Colorimetria) -> u32 {
    let m = match c.matriz {
        Matriz::Bt601 => 1,
        Matriz::Bt709 => 2,
        Matriz::Bt2020 => 3,
    };
    m | (u32::from(c.completo) << 2) | (u32::from(c.pq) << 3)
}

/// La anota el decodificador. Devuelve `true` si cambió (para registrarlo una vez).
pub fn anotar(c: Colorimetria) -> bool {
    ACTUAL.swap(empaquetar(c), Ordering::Relaxed) != empaquetar(c)
}

/// La del video actual; antes del primer fotograma, BT.709 de TV (lo normal en HD).
pub fn actual() -> Colorimetria {
    let v = ACTUAL.load(Ordering::Relaxed);
    Colorimetria {
        matriz: match v & 3 {
            1 => Matriz::Bt601,
            3 => Matriz::Bt2020,
            _ => Matriz::Bt709,
        },
        completo: v & 4 != 0,
        pq: v & 8 != 0,
    }
}

/// Constantes para el sombreador: `[yoff, yescala, cescala, coff]` y
/// `[cr_v, cg_u, cg_v, cb_u]`, con R = Y' + cr_v·V, G = Y' − cg_u·U − cg_v·V, B = Y' + cb_u·U
/// e Y' = (Y − yoff)·yescala, U/V = (C − coff)·cescala.
pub fn coeficientes(c: Colorimetria) -> ([f32; 4], [f32; 4]) {
    let (kr, kb) = c.matriz.kr_kb();
    let kg = 1.0 - kr - kb;
    let matriz = [
        2.0 * (1.0 - kr),
        2.0 * kb * (1.0 - kb) / kg,
        2.0 * kr * (1.0 - kr) / kg,
        2.0 * (1.0 - kb),
    ];
    let rango = if c.completo {
        [0.0, 1.0, 1.0, 128.0 / 255.0]
    } else {
        [16.0 / 255.0, 255.0 / 219.0, 255.0 / 224.0, 128.0 / 255.0]
    };
    (rango, matriz)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decide_la_matriz() {
        assert_eq!(desde_ffmpeg(1, 1, 1080).matriz, Matriz::Bt709);
        assert_eq!(desde_ffmpeg(6, 1, 1080).matriz, Matriz::Bt601);
        assert_eq!(desde_ffmpeg(9, 1, 2160).matriz, Matriz::Bt2020);
        // Sin señal: según la altura.
        assert_eq!(desde_ffmpeg(2, 0, 1080).matriz, Matriz::Bt709);
        assert_eq!(desde_ffmpeg(2, 0, 540).matriz, Matriz::Bt601);
        assert!(desde_ffmpeg(1, 2, 1080).completo);
        assert!(!desde_ffmpeg(1, 0, 1080).completo);
    }

    #[test]
    fn coeficientes_conocidos() {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
        // BT.601 de TV: los números clásicos (1.164, 1.596, 0.392, 0.813, 2.017).
        let (r, m) = coeficientes(Colorimetria {
            matriz: Matriz::Bt601,
            completo: false,
            pq: false,
        });
        assert!(close(r[1], 1.164) && close(m[0] * r[2], 1.596));
        assert!(close(m[1] * r[2], 0.392) && close(m[2] * r[2], 0.813));
        assert!(close(m[3] * r[2], 2.017));
        // BT.709 de TV: 1.793, 0.213, 0.533, 2.112.
        let (r, m) = coeficientes(Colorimetria {
            matriz: Matriz::Bt709,
            completo: false,
            pq: false,
        });
        assert!(close(m[0] * r[2], 1.793) && close(m[1] * r[2], 0.213));
        assert!(close(m[2] * r[2], 0.533) && close(m[3] * r[2], 2.112));
    }

    #[test]
    fn anota_y_lee() {
        let c = Colorimetria {
            matriz: Matriz::Bt2020,
            completo: true,
            pq: false,
        };
        anotar(c);
        assert_eq!(actual(), c);
        assert!(!anotar(c));
        // HDR10 (PQ) se distingue del mismo video en SDR.
        let hdr = Colorimetria { pq: true, ..c };
        assert!(anotar(hdr));
        assert_eq!(actual(), hdr);
        assert!(anotar(c));
    }

    #[test]
    fn pq_es_smpte_2084() {
        assert!(es_pq(16));
        assert!(!es_pq(1) && !es_pq(18) && !es_pq(2));
    }
}
