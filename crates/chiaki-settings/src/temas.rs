//! Colores de los temas de Axolot (Ajustes → Extras → Apariencia → Tema de color), en hex
//! `0xRRGGBB`. Los usan la ventana principal (`chiaki-ui`, `theme.rs`) y el menú del visor de
//! capturadora (`chiaki-captura`), que así siguen el mismo tema. El tema elegido se guarda en
//! `plus/tema`.

/// Colores de un tema.
#[derive(Debug, PartialEq, Eq)]
pub struct Tema {
    pub id: &'static str,
    /// Clave de traducción del nombre (`theme.vice`…).
    pub nombre: &'static str,
    pub bg: u32,
    pub sidebar: u32,
    pub surface: u32,
    pub surface2: u32,
    pub accent: u32,
    /// Texto e íconos sobre el acento (botones principales, la sección activa, la fila elegida).
    pub accent_text: u32,
    pub accent_soft: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_disabled: u32,
    pub success: u32,
    pub warn: u32,
    pub danger: u32,
    pub info: u32,
    /// Color del ajolote de este tema (id de `chiaki_ui::mascota::PELAJES`), salvo que se elija
    /// otro en `plus/ajolote`.
    pub ajolote: &'static str,
}

/// Los temas. El primero es el de por defecto. `accent_text` se lee sobre el acento con contraste
/// ≥ 4,5:1; en Azulejo, el diseño original, es negro, como sus botones de siempre.
#[rustfmt::skip]
pub const TEMAS: &[Tema] = &[
    // Atardecer de Florida: noche índigo, rosa ajolote y naranja (la marca de Axolot).
    Tema {
        id: "vice", nombre: "theme.vice",
        bg: 0x0D0A1F, sidebar: 0x08061A, surface: 0x161130, surface2: 0x211947,
        accent: 0xCD1F6B, accent_text: 0xF3EEFF, accent_soft: 0xFF8CC0,
        text_primary: 0xF3EEFF, text_secondary: 0xB6A9D6, text_disabled: 0x6E6390,
        success: 0x3DD68C, warn: 0xFF9F45, danger: 0xFF5C6C, info: 0x22D3EE,
        ajolote: "rosa",
    },
    // El diseño original de chiaki-rust (navy y azul).
    Tema {
        id: "azulejo", nombre: "theme.azulejo",
        bg: 0x070A12, sidebar: 0x05070D, surface: 0x0D1120, surface2: 0x151B2E,
        accent: 0x3D6BFF, accent_text: 0x000000, accent_soft: 0x6E9BFF,
        text_primary: 0xEAECF2, text_secondary: 0x98A1B3, text_disabled: 0x5A6272,
        success: 0x3DD68C, warn: 0xF0B35A, danger: 0xFF6161, info: 0x7DA7FF,
        ajolote: "azul",
    },
    Tema {
        id: "xochimilco", nombre: "theme.xochimilco",
        bg: 0x06110F, sidebar: 0x040C0A, surface: 0x0C1C19, surface2: 0x132925,
        accent: 0x0C7C62, accent_text: 0xE8F5F1, accent_soft: 0x5FE0BD,
        text_primary: 0xE8F5F1, text_secondary: 0x9DB8B0, text_disabled: 0x577069,
        success: 0x4ADE80, warn: 0xF0B35A, danger: 0xFF6B6B, info: 0x5EC8F2,
        ajolote: "jade",
    },
    Tema {
        id: "neon", nombre: "theme.neon",
        bg: 0x0A0716, sidebar: 0x06040F, surface: 0x130E26, surface2: 0x1C1538,
        accent: 0x723FFF, accent_text: 0xEEEAFE, accent_soft: 0xB79BFF,
        text_primary: 0xEEEAFE, text_secondary: 0xA9A1C8, text_disabled: 0x615A80,
        success: 0x3DD68C, warn: 0xF0B35A, danger: 0xFF6161, info: 0x22D3EE,
        ajolote: "lavanda",
    },
    Tema {
        id: "grafito", nombre: "theme.grafito",
        bg: 0x0B0B0D, sidebar: 0x070708, surface: 0x141417, surface2: 0x1D1D21,
        accent: 0xBE3F0C, accent_text: 0xEDEDF0, accent_soft: 0xFFB27A,
        text_primary: 0xEDEDF0, text_secondary: 0xA1A1AA, text_disabled: 0x5F5F66,
        success: 0x3DD68C, warn: 0xF5B544, danger: 0xFF6161, info: 0x7DA7FF,
        ajolote: "dorado",
    },
];

/// El tema `id` (sin distinguir mayúsculas); uno desconocido o vacío da el de entrada.
pub fn buscar(id: &str) -> &'static Tema {
    TEMAS
        .iter()
        .find(|t| t.id.eq_ignore_ascii_case(id.trim()))
        .unwrap_or(&TEMAS[0])
}

/// Un color `0xRRGGBB` como `[r, g, b]` de 0 a 1.
pub fn rgb(v: u32) -> [f32; 3] {
    let canal = |d: u32| ((v >> d) & 0xFF) as f32 / 255.0;
    [canal(16), canal(8), canal(0)]
}

/// Contraste WCAG 2.x entre dos colores `0xRRGGBB`, de 1 a 21.
pub fn contraste(a: u32, b: u32) -> f64 {
    let luminancia = |v: u32| {
        let c = |x: u32| {
            let x = f64::from(x & 0xFF) / 255.0;
            if x <= 0.03928 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * c(v >> 16) + 0.7152 * c(v >> 8) + 0.0722 * c(v)
    };
    let (x, y) = (luminancia(a), luminancia(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buscar_tema() {
        assert_eq!(buscar("vice").id, "vice");
        assert_eq!(buscar(" Azulejo ").id, "azulejo");
        assert_eq!(buscar("").id, TEMAS[0].id);
        assert_eq!(buscar("no-existe").id, TEMAS[0].id);
    }

    #[test]
    fn ids_unicos() {
        for (i, t) in TEMAS.iter().enumerate() {
            assert!(TEMAS[..i].iter().all(|u| u.id != t.id), "{}", t.id);
        }
    }

    #[test]
    fn rgb_de_hex() {
        assert_eq!(rgb(0xFF0080), [1.0, 0.0, 128.0 / 255.0]);
    }

    /// WCAG 2.x en todos los temas: el texto sobre el acento (AA), el texto sobre el fondo y las
    /// tarjetas (AAA) y el texto secundario sobre el fondo (AA).
    #[test]
    fn contraste_wcag() {
        assert!((contraste(0x000000, 0xFFFFFF) - 21.0).abs() < 1e-9);
        assert!((contraste(0x777777, 0x777777) - 1.0).abs() < 1e-9);
        for t in TEMAS {
            let c = contraste(t.accent_text, t.accent);
            assert!(c >= 4.5, "{}: texto sobre el acento {c:.2}", t.id);
            for (fondo, nombre) in [(t.bg, "bg"), (t.surface, "surface")] {
                let c = contraste(t.text_primary, fondo);
                assert!(c >= 7.0, "{}: text_primary sobre {nombre} {c:.2}", t.id);
            }
            let c = contraste(t.text_secondary, t.bg);
            assert!(c >= 4.5, "{}: text_secondary sobre bg {c:.2}", t.id);
        }
    }
}
