// SPDX-License-Identifier: AGPL-3.0-only
//! Haptics → Rumble: Port des Fallbacks aus `StreamSession::PushHapticsFrame` (C++).
//!
//! Mit DualSense-Features schickt die PS5 die Vibration der PS5-Spiele als Haptics-Audio
//! (S16-Stereo-Frames). Pads ohne Haptics (Xbox, 8BitDo…) bekommen daraus klassisches Rumble.
//! Gemeinsam genutzt vom Stream (chiaki-ui) und vom Mando-Modus der Capture-Ansicht.

/// C: `#define HAPTIC_RUMBLE_MIN_STRENGTH 100` (streamsession.cpp).
const HAPTIC_RUMBLE_MIN_STRENGTH: u32 = 100;

/// Mittelwert der |Amplituden|×2 je Kanal, Mindeststärke 100, dann `× mul / div`
/// (Intensität: VeryWeak 1/5, Weak 1/2, Normal 1/1, Strong 2/1, VeryStrong 5/1), Minimum 512
/// für Controller, die beim Rumble auf 9 Bits shiften.
/// Liefert `(left, right)` als 16-bit-Stärken oder `None` (unter Schwelle).
pub fn haptics_rumble(buf: &[u8], mul: u32, div: u32) -> Option<(u16, u16)> {
    if buf.is_empty() || !buf.len().is_multiple_of(4) || div == 0 {
        return None;
    }
    let mut sum_l: u32 = 0;
    let mut sum_r: u32 = 0;
    let count = (buf.len() / 4) as u32;
    for [l0, l1, r0, r1] in buf.as_chunks::<4>().0 {
        let l = i16::from_le_bytes([*l0, *l1]);
        let r = i16::from_le_bytes([*r0, *r1]);
        sum_l += u32::from(l.unsigned_abs()) * 2;
        sum_r += u32::from(r.unsigned_abs()) * 2;
    }
    let umbral = |v: u32| if v > HAPTIC_RUMBLE_MIN_STRENGTH { v } else { 0 };
    let tl = umbral(sum_l / count);
    let tr = umbral(sum_r / count);
    if tl == 0 && tr == 0 {
        return None;
    }
    let escala = |v: u32| {
        let v = (v.saturating_mul(mul) / div).min(u32::from(u16::MAX)) as u16;
        // Minimum, wenn über 0 (C: "controllers that shift up to 9 bits").
        if v > 0 && v < (1 << 9) {
            1 << 9
        } else {
            v
        }
    };
    Some((escala(tl), escala(tr)))
}

/// Extra: fuerza de la vibración de los mandos que no son DualSense (Xbox, 8BitDo…), en %
/// (0 = apagada, 100 = normal, hasta 200).
static FUERZA_OTROS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(100);

/// Extra: enciende/apaga la vibración de los mandos que no son DualSense y su fuerza en %.
pub fn set_vibracion_otros(activa: bool, fuerza: u8) {
    let f = if activa { fuerza.min(200) } else { 0 };
    FUERZA_OTROS.store(f, std::sync::atomic::Ordering::Relaxed);
}

/// Extra: aplica la fuerza elegida a un valor de vibración (0–255).
pub fn escalar_otros(v: u8) -> u8 {
    let f = u32::from(FUERZA_OTROS.load(std::sync::atomic::Ordering::Relaxed));
    (u32::from(v) * f / 100).min(255) as u8
}

/// 16-bit-Stärken → 8-bit-Rumble-Skala von chiaki-input (`set_rumble`).
pub fn rumble_u8((left, right): (u16, u16)) -> (u8, u8) {
    ((left >> 8) as u8, (right >> 8) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(l: i16, r: i16, n: usize) -> Vec<u8> {
        let mut buf = Vec::with_capacity(n * 4);
        for _ in 0..n {
            buf.extend_from_slice(&l.to_le_bytes());
            buf.extend_from_slice(&r.to_le_bytes());
        }
        buf
    }

    #[test]
    fn convierte_haptica_en_vibracion() {
        let buf = frames(10_000, -5_000, 8);
        assert_eq!(haptics_rumble(&buf, 1, 1), Some((20_000, 10_000)));
        assert_eq!(haptics_rumble(&buf, 1, 5), Some((4_000, 2_000)));
        assert_eq!(haptics_rumble(&buf, 5, 1), Some((u16::MAX, 50_000)));
        assert_eq!(rumble_u8((20_000, 10_000)), (78, 39));
    }

    #[test]
    fn fuerza_de_otros_mandos() {
        set_vibracion_otros(true, 50);
        assert_eq!(escalar_otros(200), 100);
        set_vibracion_otros(true, 200);
        assert_eq!(escalar_otros(200), 255);
        assert_eq!(escalar_otros(0), 0);
        set_vibracion_otros(false, 100);
        assert_eq!(escalar_otros(255), 0);
        set_vibracion_otros(true, 100);
        assert_eq!(escalar_otros(77), 77);
    }

    #[test]
    fn el_silencio_no_vibra() {
        assert_eq!(haptics_rumble(&frames(20, -20, 8), 1, 1), None);
        assert_eq!(haptics_rumble(&[], 1, 1), None);
        assert_eq!(haptics_rumble(&[1, 2, 3], 1, 1), None);
        // Flojo pero por encima del umbral: sube al mínimo de 9 bits.
        assert_eq!(haptics_rumble(&frames(60, 60, 8), 1, 5), Some((512, 512)));
    }
}
