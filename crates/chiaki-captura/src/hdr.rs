// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: HDR de la capturadora (Ajustes › HDR de la capturadora y el menú rápido del visor).
//!
//! Qué curva tiene la señal (SDR, HDR10 con PQ o HLG) según lo pedido y lo que diga la
//! capturadora, y las cuentas para verla en un monitor SDR. Son las mismas que hace el shader
//! del visor (`pantalla.rs`); aquí sirven para las capturas F12, las portadas y las pruebas. Con
//! el monitor en HDR, el shader deja la señal PQ tal cual (la swapchain también es PQ/BT.2020) y
//! pasa HLG a PQ.
//!
//! Normas: SMPTE ST 2084 (PQ), ITU-R BT.2100 (HLG y su OOTF), BT.2390 (la EETF, la curva que
//! comprime los brillos que el monitor no da) y BT.2408 (blanco de referencia de 203 nits).

use chiaki_i18n::t;

use crate::formato::Sub;

/// Curva (función de transferencia) de la señal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Curva {
    /// La gamma de siempre (BT.709/BT.601).
    #[default]
    Sdr,
    /// HDR10: SMPTE ST 2084, con colores BT.2020.
    Pq,
    /// Hybrid Log-Gamma (BT.2100), con colores BT.2020.
    Hlg,
}

impl Curva {
    pub fn nombre(self) -> &'static str {
        match self {
            Curva::Sdr => "SDR",
            Curva::Pq => "HDR10 (PQ)",
            Curva::Hlg => "HLG",
        }
    }

    pub fn es_hdr(self) -> bool {
        self != Curva::Sdr
    }

    /// Para el shader: 0 = SDR, 1 = PQ, 2 = HLG.
    pub fn numero(self) -> f32 {
        match self {
            Curva::Sdr => 0.0,
            Curva::Pq => 1.0,
            Curva::Hlg => 2.0,
        }
    }
}

/// Lo elegido en «HDR de la capturadora».
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pedido {
    /// 8 bits primero (como siempre); HDR solo si la capturadora dice que la señal lo es.
    #[default]
    Auto,
    /// Pide 10 bits (P010/Y210) si la capturadora los da; si no dice la curva, HDR10.
    Diez,
    /// Siempre HDR10, también en 8 bits (capturadoras que dejan pasar HDR sin avisar).
    Pq,
    /// Siempre HLG.
    Hlg,
}

impl Pedido {
    pub const TODOS: [Pedido; 4] = [Pedido::Auto, Pedido::Diez, Pedido::Pq, Pedido::Hlg];

    /// Valor en los ajustes (`plus/captura_hdr`).
    pub fn clave(self) -> &'static str {
        match self {
            Pedido::Auto => "auto",
            Pedido::Diez => "10",
            Pedido::Pq => "pq",
            Pedido::Hlg => "hlg",
        }
    }

    pub fn de_clave(s: &str) -> Pedido {
        let s = s.trim();
        Pedido::TODOS
            .into_iter()
            .find(|p| p.clave().eq_ignore_ascii_case(s))
            .unwrap_or_default()
    }

    /// La siguiente opción (el menú rápido las recorre en orden).
    pub fn siguiente(self) -> Pedido {
        let i = Pedido::TODOS.iter().position(|p| *p == self).unwrap_or(0);
        Pedido::TODOS[(i + 1) % Pedido::TODOS.len()]
    }

    /// ¿Pedirle 10 bits (P010/Y210) a la capturadora antes que 8?
    pub fn diez_bits(self) -> bool {
        self == Pedido::Diez
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Pedido::Auto => t!("captura_hdr.auto"),
            Pedido::Diez => t!("captura_hdr.diez"),
            Pedido::Pq => t!("captura_hdr.pq"),
            Pedido::Hlg => t!("captura_hdr.hlg"),
        }
    }
}

/// Con qué curva se lee la señal: la forzada; si no, la que diga la capturadora; si no dice
/// nada, HDR10 con los 10 bits pedidos y llegando en 10 bits, y SDR en el resto.
pub fn curva(pedido: Pedido, informada: Option<Curva>, sub: Sub) -> Curva {
    match pedido {
        Pedido::Pq => Curva::Pq,
        Pedido::Hlg => Curva::Hlg,
        Pedido::Diez => informada.unwrap_or(if sub.diez_bits() {
            Curva::Pq
        } else {
            Curva::Sdr
        }),
        Pedido::Auto => informada.unwrap_or(Curva::Sdr),
    }
}

/// Blanco de referencia (BT.2408): lo que en SDR es el blanco del todo.
pub const BLANCO_NITS: f32 = 203.0;
/// Pico que se supone en la señal (lo típico en las consolas; HLG está pensado para 1000).
pub const PICO_NITS: f32 = 1000.0;

const M1: f32 = 2610.0 / 16384.0;
const M2: f32 = 2523.0 / 4096.0 * 128.0;
const C1: f32 = 3424.0 / 4096.0;
const C2: f32 = 2413.0 / 4096.0 * 32.0;
const C3: f32 = 2392.0 / 4096.0 * 32.0;

/// PQ (0..1) → nits (0..10 000).
pub fn pq_a_nits(e: f32) -> f32 {
    let p = e.clamp(0.0, 1.0).powf(1.0 / M2);
    10000.0 * ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1)
}

/// Nits → PQ (0..1).
pub fn nits_a_pq(l: f32) -> f32 {
    let y = (l / 10000.0).clamp(0.0, 1.0).powf(M1);
    ((C1 + C2 * y) / (1.0 + C3 * y)).powf(M2)
}

const HLG_A: f32 = 0.178_832_77;
const HLG_B: f32 = 0.284_668_92;
const HLG_C: f32 = 0.559_910_73;
/// Coeficientes de luma de BT.2020.
const K2020: [f32; 3] = [0.2627, 0.6780, 0.0593];

/// HLG → luz del monitor en nits: la OETF inversa y la OOTF de BT.2100 con un monitor de
/// 1000 nits (gamma del sistema 1,2).
pub fn hlg_a_nits(e: [f32; 3]) -> [f32; 3] {
    let escena = e.map(|v| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.5 {
            v * v / 3.0
        } else {
            (((v - HLG_C) / HLG_A).exp() + HLG_B) / 12.0
        }
    });
    let ys = escena[0] * K2020[0] + escena[1] * K2020[1] + escena[2] * K2020[2];
    let f = PICO_NITS * ys.max(1e-6).powf(0.2);
    escena.map(|v| f * v)
}

/// BT.2020 → BT.709 (luz lineal).
const DE_2020_A_709: [[f32; 3]; 3] = [
    [1.6605, -0.5876, -0.0728],
    [-0.1246, 1.1329, -0.0083],
    [-0.0182, -0.1006, 1.1187],
];

/// EETF de BT.2390: hasta la rodilla queda igual; de ahí al pico de la señal se comprime en lo
/// que queda hasta `tope` (todo en PQ relativo al pico de la señal).
fn eetf(e: f32, tope: f32) -> f32 {
    let ks = 1.5 * tope - 0.5;
    if e < ks {
        return e;
    }
    let t = (e - ks) / (1.0 - ks);
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * ks + (t3 - 2.0 * t2 + t) * (1.0 - ks) + (-2.0 * t3 + 3.0 * t2) * tope
}

/// Luz HDR (nits, BT.2020) → SDR lineal (0..1, BT.709). Los brillos se comprimen con la EETF
/// sobre el canal más alto (el tono no cambia): el pico de la señal llega justo al blanco SDR y
/// el blanco de referencia queda un poco por debajo.
pub fn tonos_a_sdr(nits: [f32; 3]) -> [f32; 3] {
    let m = &DE_2020_A_709;
    let mut c = [0, 1, 2].map(|i| (m[i][0] * nits[0] + m[i][1] * nits[1] + m[i][2] * nits[2]).max(0.0));
    let alto = c[0].max(c[1]).max(c[2]);
    if alto > 1e-4 {
        let pico = nits_a_pq(PICO_NITS);
        let e = (nits_a_pq(alto) / pico).min(1.0);
        let nuevo = pq_a_nits(eetf(e, nits_a_pq(BLANCO_NITS) / pico) * pico);
        c = c.map(|v| v * nuevo / alto);
    }
    c.map(|v| (v / BLANCO_NITS).clamp(0.0, 1.0))
}

/// Un píxel de la señal (R'G'B' en 0..1, ya pasado por la matriz YUV) → R'G'B' para un monitor
/// SDR (gamma 2,2). En SDR queda igual.
pub fn a_sdr(rgb: [f32; 3], curva: Curva) -> [f32; 3] {
    let nits = match curva {
        Curva::Sdr => return rgb,
        Curva::Pq => rgb.map(pq_a_nits),
        Curva::Hlg => hlg_a_nits(rgb),
    };
    tonos_a_sdr(nits).map(|v| v.powf(1.0 / 2.2))
}

/// Un píxel de la señal → PQ para la swapchain HDR10 (PQ queda igual; HLG pasa a PQ).
pub fn a_hdr10(rgb: [f32; 3], curva: Curva) -> [f32; 3] {
    match curva {
        Curva::Hlg => hlg_a_nits(rgb).map(nits_a_pq),
        _ => rgb.map(|v| v.clamp(0.0, 1.0)),
    }
}

/// Un R'G'B' de BT.2020 (0..1) → (Y, Cb, Cr) de 10 bits en rango limitado, en palabras de 16
/// bits con el valor arriba (como P010/Y210).
pub fn a_p010(rgb: [f32; 3]) -> (u16, u16, u16) {
    let (kr, kb) = (K2020[0], K2020[2]);
    let y = kr * rgb[0] + K2020[1] * rgb[1] + kb * rgb[2];
    let cb = (rgb[2] - y) / (2.0 * (1.0 - kb));
    let cr = (rgb[0] - y) / (2.0 * (1.0 - kr));
    let q = |v: f32| (v.round().clamp(0.0, 1023.0) as u16) << 6;
    (q(64.0 + 876.0 * y), q(512.0 + 896.0 * cb), q(512.0 + 896.0 * cr))
}

/// Extra: imagen de prueba HDR10 en P010 (la fuente de prueba con `CHIAKI_PRUEBA_HDR`): arriba,
/// una rampa de grises de 0 a 1000 nits; abajo, rojo, verde y azul de BT.2020 a 203 nits y
/// blanco a 1000.
pub fn prueba_p010(w: usize, h: usize) -> Vec<u8> {
    let color = |x: usize, y: usize| -> [f32; 3] {
        if y < h * 2 / 3 {
            [nits_a_pq(PICO_NITS * x as f32 / (w.max(2) - 1) as f32); 3]
        } else {
            let b = nits_a_pq(BLANCO_NITS);
            match x * 4 / w.max(1) {
                0 => [b, 0.0, 0.0],
                1 => [0.0, b, 0.0],
                2 => [0.0, 0.0, b],
                _ => [nits_a_pq(PICO_NITS); 3],
            }
        }
    };
    let mut d = vec![0u8; w * 2 * h + w * 2 * (h / 2)];
    let (luma, croma) = d.split_at_mut(w * 2 * h);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 2;
            luma[i..i + 2].copy_from_slice(&a_p010(color(x, y)).0.to_le_bytes());
        }
    }
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let (_, cb, cr) = a_p010(color(x * 2, y * 2));
            let i = y * w * 2 + x * 4;
            croma[i..i + 2].copy_from_slice(&cb.to_le_bytes());
            croma[i + 2..i + 4].copy_from_slice(&cr.to_le_bytes());
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cerca(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn pq_de_ida_y_vuelta() {
        assert!(cerca(nits_a_pq(100.0), 0.5081, 0.001));
        assert!(cerca(nits_a_pq(1000.0), 0.7518, 0.001));
        assert!(cerca(nits_a_pq(10000.0), 1.0, 1e-5));
        assert_eq!(pq_a_nits(0.0), 0.0);
        for e in [0.05f32, 0.3, 0.5, 0.58, 0.75, 0.9, 1.0] {
            assert!(cerca(nits_a_pq(pq_a_nits(e)), e, 1e-4), "{e}");
        }
    }

    #[test]
    fn hlg_al_75_por_ciento_es_el_blanco_de_referencia() {
        // BT.2408: el blanco de referencia en HLG es el 75 % de la señal (≈ 203 nits).
        let n = hlg_a_nits([0.75; 3]);
        assert!(cerca(n[0], 203.0, 1.5), "{n:?}");
        assert!(cerca(hlg_a_nits([1.0; 3])[0], 1000.0, 1.0));
        assert_eq!(hlg_a_nits([0.0; 3]), [0.0; 3]);
    }

    #[test]
    fn adaptar_a_sdr() {
        assert_eq!(a_sdr([0.0; 3], Curva::Pq), [0.0; 3]);
        assert_eq!(a_sdr([0.3, 0.6, 0.9], Curva::Sdr), [0.3, 0.6, 0.9]);
        // El pico de la señal (1000 nits) es el blanco SDR; el de referencia, algo menos.
        let pico = a_sdr([nits_a_pq(1000.0); 3], Curva::Pq);
        assert!(pico.iter().all(|&v| cerca(v, 1.0, 0.005)), "{pico:?}");
        let blanco = a_sdr([nits_a_pq(203.0); 3], Curva::Pq)[0];
        assert!((0.8..0.95).contains(&blanco), "{blanco}");
        // Más brillo nunca da menos.
        let mut antes = -1.0;
        for i in 0..=100 {
            let v = a_sdr([i as f32 / 100.0; 3], Curva::Pq)[0];
            assert!(v >= antes - 1e-5, "{i}: {v} < {antes}");
            antes = v;
        }
        // Un rojo de BT.2020 fuera de BT.709: sin negativos ni NaN, y sigue siendo rojo.
        let rojo = a_sdr([nits_a_pq(500.0), 0.0, 0.0], Curva::Pq);
        assert!(rojo.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
        assert!(rojo[0] > 0.8 && rojo[1] < 0.05 && rojo[2] < 0.05, "{rojo:?}");
        // HLG: el blanco de referencia queda donde el de PQ.
        let hlg = a_sdr([0.75; 3], Curva::Hlg)[0];
        assert!(cerca(hlg, blanco, 0.01), "{hlg} vs {blanco}");
    }

    #[test]
    fn a_hdr10() {
        assert_eq!(super::a_hdr10([0.2, 0.5, 1.2], Curva::Pq), [0.2, 0.5, 1.0]);
        let h = super::a_hdr10([0.75; 3], Curva::Hlg)[0];
        assert!(cerca(h, nits_a_pq(203.0), 0.002), "{h}");
    }

    #[test]
    fn imagen_de_prueba_p010() {
        use crate::formato::{self, Matriz, Rango};
        let (w, h) = (64usize, 24usize);
        let d = prueba_p010(w, h);
        assert_eq!(d.len(), Sub::P010.bytes_fila(w) * Sub::P010.filas(h));
        let mat = formato::yuv_a_rgb_para(Matriz::Bt709, Rango::Limitado, Sub::P010, Curva::Pq);
        let palabra = |i: usize| u16::from_le_bytes([d[i], d[i + 1]]);
        let croma = w * 2 * h;
        // El último gris de la rampa (1000 nits) y el rojo de abajo vuelven con la matriz.
        let gris = formato::convertir16(&mat, palabra((w - 1) * 2), palabra(croma + (w / 2 - 1) * 4), palabra(croma + (w / 2 - 1) * 4 + 2));
        assert!(gris.iter().all(|v| cerca(*v, nits_a_pq(1000.0), 0.003)), "{gris:?}");
        let (y, cb, cr) = (h - 2, h / 2 - 1, 0usize);
        let rojo = formato::convertir16(&mat, palabra(y * w * 2), palabra(croma + cb * w * 2 + cr), palabra(croma + cb * w * 2 + 2));
        assert!(cerca(rojo[0], nits_a_pq(203.0), 0.003) && rojo[1] < 0.003 && rojo[2] < 0.003, "{rojo:?}");
    }

    #[test]
    fn que_curva_se_usa() {
        use Sub::{P010, Yuy2};
        assert_eq!(curva(Pedido::Auto, None, P010), Curva::Sdr);
        assert_eq!(curva(Pedido::Auto, Some(Curva::Hlg), Yuy2), Curva::Hlg);
        assert_eq!(curva(Pedido::Diez, None, P010), Curva::Pq);
        assert_eq!(curva(Pedido::Diez, None, Yuy2), Curva::Sdr);
        assert_eq!(curva(Pedido::Diez, Some(Curva::Sdr), P010), Curva::Sdr);
        assert_eq!(curva(Pedido::Pq, Some(Curva::Sdr), Yuy2), Curva::Pq);
        assert_eq!(curva(Pedido::Hlg, None, Yuy2), Curva::Hlg);
    }

    #[test]
    fn pedidos() {
        for p in Pedido::TODOS {
            assert_eq!(Pedido::de_clave(p.clave()), p);
            assert!(!p.nombre().starts_with("captura_hdr."), "{p:?}");
        }
        assert_eq!(Pedido::de_clave(" PQ "), Pedido::Pq);
        assert_eq!(Pedido::de_clave("otra"), Pedido::Auto);
        assert_eq!(Pedido::de_clave(""), Pedido::Auto);
        assert_eq!(Pedido::Hlg.siguiente(), Pedido::Auto);
        assert_eq!(Pedido::Auto.siguiente(), Pedido::Diez);
        assert!(Pedido::Diez.diez_bits() && !Pedido::Pq.diez_bits());
    }
}
