// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: colores escritos de muchas formas, para el editor de paletas (Ajustes → Apariencia) y
//! los `.toml` de los temas:
//!
//! - hex: `#F80`, `#FF8800`, `FF8800`, `0xFF8800` (y con alfa: `#F80C`, `#FF8800CC`);
//! - `rgb(255 136 0)`, `rgb(255, 136, 0)`, `rgb(100% 53% 0%)`, `rgba(…)`;
//! - `hsl(32 100% 50%)`, `hsl(32deg, 100%, 50%)`, `hsla(…)`; el tono también en `turn` o `rad`;
//! - `hsv(32 100% 100%)` o `hsb(…)` (como en los programas de dibujo);
//! - tres números sueltos: `255, 136, 0`;
//! - los nombres de CSS: `orange`, `rebeccapurple`…
//!
//! El alfa se acepta y no se usa: los temas son opacos.

/// El color `0xRRGGBB` escrito en `texto`, o `None` si no se entiende.
pub fn leer(texto: &str) -> Option<u32> {
    let t = texto.trim().to_ascii_lowercase();
    if t.is_empty() {
        return None;
    }
    if let Some(c) = hex(&t) {
        return Some(c);
    }
    if let Some((nombre, dentro)) = funcion(&t) {
        let n = numeros(dentro)?;
        return match nombre {
            "rgb" | "rgba" => rgb(&n),
            "hsl" | "hsla" => hsl(&n),
            "hsv" | "hsva" | "hsb" | "hsba" => hsv(&n),
            _ => None,
        };
    }
    if let Some(n) = numeros(&t).filter(|n| n.len() == 3) {
        return rgb(&n);
    }
    NOMBRES
        .binary_search_by_key(&t.as_str(), |&(n, _)| n)
        .ok()
        .map(|i| NOMBRES[i].1)
}

/// `#RRGGBB` (para mostrarlo y guardarlo).
pub fn texto(c: u32) -> String {
    format!("#{:06X}", c & 0xFF_FFFF)
}

/// Tono (0–360), saturación y brillo (0–1) del color.
pub fn a_hsv(c: u32) -> (f32, f32, f32) {
    let [r, g, b] = super::rgb(c);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= f32::EPSILON {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max <= f32::EPSILON { 0.0 } else { d / max };
    (h, s, max)
}

/// El color de un tono (grados), saturación y brillo (0–1).
pub fn de_hsv(h: f32, s: f32, v: f32) -> u32 {
    let (s, v) = (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    junto(r + m, g + m, b + m)
}

fn de_hsl(h: f32, s: f32, l: f32) -> u32 {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let v = l + s * l.min(1.0 - l);
    let sv = if v <= f32::EPSILON { 0.0 } else { 2.0 * (1.0 - l / v) };
    de_hsv(h, sv, v)
}

/// De `[r, g, b]` en 0–1 a `0xRRGGBB`.
fn junto(r: f32, g: f32, b: f32) -> u32 {
    let canal = |x: f32| (x * 255.0).round().clamp(0.0, 255.0) as u32;
    (canal(r) << 16) | (canal(g) << 8) | canal(b)
}

fn hex(t: &str) -> Option<u32> {
    let (cifras, corto) = if let Some(s) = t.strip_prefix('#') {
        (s, true)
    } else if let Some(s) = t.strip_prefix("0x") {
        (s, false)
    } else {
        (t, false)
    };
    if !cifras.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let largo = match cifras.len() {
        // `#F80` y `#F80C` solo con `#` (sin él, `123` se lee como tres números).
        3 | 4 if corto => {
            let v: String = cifras[..3].chars().flat_map(|c| [c, c]).collect();
            return u32::from_str_radix(&v, 16).ok();
        }
        6 | 8 => 6,
        _ => return None,
    };
    u32::from_str_radix(&cifras[..largo], 16).ok()
}

/// `nombre(…)`: el nombre y lo de adentro.
fn funcion(t: &str) -> Option<(&str, &str)> {
    let (nombre, resto) = t.split_once('(')?;
    let dentro = resto.trim_end().strip_suffix(')')?;
    Some((nombre.trim(), dentro))
}

/// Un número de adentro de `rgb(…)` y compañía.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Numero {
    valor: f32,
    /// Con `%`.
    por_ciento: bool,
    /// En grados, si traía `deg`, `turn` o `rad`.
    grados: Option<f32>,
}

/// Los números separados por comas, espacios o `/` (el alfa de la forma nueva de CSS).
fn numeros(t: &str) -> Option<Vec<Numero>> {
    let partes: Vec<&str> = t
        .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .collect();
    if partes.is_empty() || partes.len() > 4 {
        return None;
    }
    partes
        .into_iter()
        .map(|p| {
            let (cifra, por_ciento, factor) = if let Some(n) = p.strip_suffix('%') {
                (n, true, None)
            } else if let Some(n) = p.strip_suffix("deg") {
                (n, false, Some(1.0))
            } else if let Some(n) = p.strip_suffix("turn") {
                (n, false, Some(360.0))
            } else if let Some(n) = p.strip_suffix("rad") {
                (n, false, Some(180.0 / std::f32::consts::PI))
            } else {
                (p, false, None)
            };
            let valor: f32 = cifra.parse().ok().filter(|v: &f32| v.is_finite())?;
            Some(Numero {
                valor,
                por_ciento,
                grados: factor.map(|f| valor * f),
            })
        })
        .collect()
}

/// Un canal de 0 a 1 (`%` o 0–255).
fn canal(n: Numero) -> Option<f32> {
    let v = if n.por_ciento { n.valor / 100.0 } else { n.valor / 255.0 };
    (n.grados.is_none() && (-0.001..=1.001).contains(&v)).then_some(v)
}

/// Saturación o luz de 0 a 1 (`50%` o `50`).
fn fraccion(n: Numero) -> Option<f32> {
    let v = n.valor / 100.0;
    (n.grados.is_none() && (-0.001..=1.001).contains(&v)).then_some(v)
}

fn tono(n: Numero) -> Option<f32> {
    (!n.por_ciento).then_some(n.grados.unwrap_or(n.valor))
}

/// Tres valores (y quizá el alfa, que no se usa).
fn tres(n: &[Numero]) -> Option<[Numero; 3]> {
    matches!(n.len(), 3 | 4).then(|| [n[0], n[1], n[2]])
}

fn rgb(n: &[Numero]) -> Option<u32> {
    let [r, g, b] = tres(n)?;
    Some(junto(canal(r)?, canal(g)?, canal(b)?))
}

fn hsl(n: &[Numero]) -> Option<u32> {
    let [h, s, l] = tres(n)?;
    Some(de_hsl(tono(h)?, fraccion(s)?, fraccion(l)?))
}

fn hsv(n: &[Numero]) -> Option<u32> {
    let [h, s, v] = tres(n)?;
    Some(de_hsv(tono(h)?, fraccion(s)?, fraccion(v)?))
}

/// Los nombres de color de CSS, en orden alfabético (se buscan por partición).
#[rustfmt::skip]
const NOMBRES: &[(&str, u32)] = &[
    ("aliceblue", 0xF0F8FF), ("antiquewhite", 0xFAEBD7), ("aqua", 0x00FFFF),
    ("aquamarine", 0x7FFFD4), ("azure", 0xF0FFFF), ("beige", 0xF5F5DC), ("bisque", 0xFFE4C4),
    ("black", 0x000000), ("blanchedalmond", 0xFFEBCD), ("blue", 0x0000FF), ("blueviolet", 0x8A2BE2),
    ("brown", 0xA52A2A), ("burlywood", 0xDEB887), ("cadetblue", 0x5F9EA0), ("chartreuse", 0x7FFF00),
    ("chocolate", 0xD2691E), ("coral", 0xFF7F50), ("cornflowerblue", 0x6495ED),
    ("cornsilk", 0xFFF8DC), ("crimson", 0xDC143C), ("cyan", 0x00FFFF), ("darkblue", 0x00008B),
    ("darkcyan", 0x008B8B), ("darkgoldenrod", 0xB8860B), ("darkgray", 0xA9A9A9),
    ("darkgreen", 0x006400), ("darkgrey", 0xA9A9A9), ("darkkhaki", 0xBDB76B),
    ("darkmagenta", 0x8B008B), ("darkolivegreen", 0x556B2F), ("darkorange", 0xFF8C00),
    ("darkorchid", 0x9932CC), ("darkred", 0x8B0000), ("darksalmon", 0xE9967A),
    ("darkseagreen", 0x8FBC8F), ("darkslateblue", 0x483D8B), ("darkslategray", 0x2F4F4F),
    ("darkslategrey", 0x2F4F4F), ("darkturquoise", 0x00CED1), ("darkviolet", 0x9400D3),
    ("deeppink", 0xFF1493), ("deepskyblue", 0x00BFFF), ("dimgray", 0x696969), ("dimgrey", 0x696969),
    ("dodgerblue", 0x1E90FF), ("firebrick", 0xB22222), ("floralwhite", 0xFFFAF0),
    ("forestgreen", 0x228B22), ("fuchsia", 0xFF00FF), ("gainsboro", 0xDCDCDC),
    ("ghostwhite", 0xF8F8FF), ("gold", 0xFFD700), ("goldenrod", 0xDAA520), ("gray", 0x808080),
    ("green", 0x008000), ("greenyellow", 0xADFF2F), ("grey", 0x808080), ("honeydew", 0xF0FFF0),
    ("hotpink", 0xFF69B4), ("indianred", 0xCD5C5C), ("indigo", 0x4B0082), ("ivory", 0xFFFFF0),
    ("khaki", 0xF0E68C), ("lavender", 0xE6E6FA), ("lavenderblush", 0xFFF0F5),
    ("lawngreen", 0x7CFC00), ("lemonchiffon", 0xFFFACD), ("lightblue", 0xADD8E6),
    ("lightcoral", 0xF08080), ("lightcyan", 0xE0FFFF), ("lightgoldenrodyellow", 0xFAFAD2),
    ("lightgray", 0xD3D3D3), ("lightgreen", 0x90EE90), ("lightgrey", 0xD3D3D3),
    ("lightpink", 0xFFB6C1), ("lightsalmon", 0xFFA07A), ("lightseagreen", 0x20B2AA),
    ("lightskyblue", 0x87CEFA), ("lightslategray", 0x778899), ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xB0C4DE), ("lightyellow", 0xFFFFE0), ("lime", 0x00FF00),
    ("limegreen", 0x32CD32), ("linen", 0xFAF0E6), ("magenta", 0xFF00FF), ("maroon", 0x800000),
    ("mediumaquamarine", 0x66CDAA), ("mediumblue", 0x0000CD), ("mediumorchid", 0xBA55D3),
    ("mediumpurple", 0x9370DB), ("mediumseagreen", 0x3CB371), ("mediumslateblue", 0x7B68EE),
    ("mediumspringgreen", 0x00FA9A), ("mediumturquoise", 0x48D1CC), ("mediumvioletred", 0xC71585),
    ("midnightblue", 0x191970), ("mintcream", 0xF5FFFA), ("mistyrose", 0xFFE4E1),
    ("moccasin", 0xFFE4B5), ("navajowhite", 0xFFDEAD), ("navy", 0x000080), ("oldlace", 0xFDF5E6),
    ("olive", 0x808000), ("olivedrab", 0x6B8E23), ("orange", 0xFFA500), ("orangered", 0xFF4500),
    ("orchid", 0xDA70D6), ("palegoldenrod", 0xEEE8AA), ("palegreen", 0x98FB98),
    ("paleturquoise", 0xAFEEEE), ("palevioletred", 0xDB7093), ("papayawhip", 0xFFEFD5),
    ("peachpuff", 0xFFDAB9), ("peru", 0xCD853F), ("pink", 0xFFC0CB), ("plum", 0xDDA0DD),
    ("powderblue", 0xB0E0E6), ("purple", 0x800080), ("rebeccapurple", 0x663399), ("red", 0xFF0000),
    ("rosybrown", 0xBC8F8F), ("royalblue", 0x4169E1), ("saddlebrown", 0x8B4513),
    ("salmon", 0xFA8072), ("sandybrown", 0xF4A460), ("seagreen", 0x2E8B57), ("seashell", 0xFFF5EE),
    ("sienna", 0xA0522D), ("silver", 0xC0C0C0), ("skyblue", 0x87CEEB), ("slateblue", 0x6A5ACD),
    ("slategray", 0x708090), ("slategrey", 0x708090), ("snow", 0xFFFAFA), ("springgreen", 0x00FF7F),
    ("steelblue", 0x4682B4), ("tan", 0xD2B48C), ("teal", 0x008080), ("thistle", 0xD8BFD8),
    ("tomato", 0xFF6347), ("turquoise", 0x40E0D0), ("violet", 0xEE82EE), ("wheat", 0xF5DEB3),
    ("white", 0xFFFFFF), ("whitesmoke", 0xF5F5F5), ("yellow", 0xFFFF00), ("yellowgreen", 0x9ACD32),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todas_las_formas() {
        for t in [
            "#FF8800", "#ff8800", "FF8800", "0xFF8800", "#F80", "#F80C", "#FF8800CC",
            "rgb(255 136 0)", "rgb(255, 136, 0)", "RGBA(255,136,0,0.5)", "rgb(255 136 0 / 50%)",
            "rgb(100% 53.33% 0%)", "255, 136, 0", "255 136 0", "hsl(32 100% 50%)",
            "hsl(32deg, 100%, 50%)", "hsla(0.0889turn 100% 50% / 1)", "hsl(32, 100, 50)",
            "hsv(32 100% 100%)", "hsb(32, 100%, 100%)", "  #FF8800  ",
        ] {
            let c = leer(t).unwrap_or_else(|| panic!("{t}"));
            // hsl/hsv de 32° dan 0x FF 88 00 con redondeo (±1 por canal).
            let cerca = |a: u32, b: u32| (a as i32 - b as i32).abs() <= 1;
            assert!(
                cerca(c >> 16, 0xFF) && cerca((c >> 8) & 0xFF, 0x88) && cerca(c & 0xFF, 0),
                "{t}: {c:06X}"
            );
        }
        assert_eq!(leer("orange"), Some(0xFFA500));
        assert_eq!(leer("RebeccaPurple"), Some(0x663399));
        assert_eq!(leer("white"), Some(0xFFFFFF));
    }

    #[test]
    fn lo_que_no_es_un_color() {
        for t in [
            "", "#", "#12345", "12345", "123", "#GGGGGG", "rgb(300 0 0)", "rgb(1 2)", "rgb(1 2 3",
            "hsl(10% 50% 50%)", "rgb(10deg 0 0)", "verde", "naranja", "rgb(nan 0 0)",
            "rgb(1 2 3 4 5)", "url(x)",
        ] {
            assert_eq!(leer(t), None, "{t}");
        }
    }

    #[test]
    fn hsv_de_ida_y_vuelta() {
        for c in [0x000000, 0xFFFFFF, 0xFF4F9A, 0x2C5BD3, 0x3DD68C, 0x808080, 0x123456] {
            let (h, s, v) = a_hsv(c);
            assert_eq!(de_hsv(h, s, v), c, "{c:06X}");
        }
        assert_eq!(de_hsv(0.0, 1.0, 1.0), 0xFF0000);
        assert_eq!(de_hsv(120.0, 1.0, 1.0), 0x00FF00);
        assert_eq!(de_hsv(600.0, 1.0, 1.0), 0x0000FF, "el tono da la vuelta");
        assert_eq!(texto(0xff8800), "#FF8800");
    }

    #[test]
    fn los_nombres_estan_en_orden() {
        assert!(NOMBRES.windows(2).all(|w| w[0].0 < w[1].0));
    }
}
