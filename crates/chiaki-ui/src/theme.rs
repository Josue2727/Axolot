//! Design-System der chiaki-ui — 1:1 aus `docs/ui-v2-spec.md` §3 (bindend).
//!
//! Alle Farben als [`gpui::Hsla`]-Konstanten (H/S/L/A je 0..1). Die
//! Hex-Werte der Spec stehen jeweils im Kommentar; die Tests rechnen die
//! Tokens zurück nach RGB-Bytes und prüfen sie gegen die Spec-Hex-Werte
//! (Toleranz ±1/255 durch die f32-Rundung).
//!
//! Namen: SCREAMING_CASE-Konstanten + gleichnamige lowercase-Helper
//! (`ACCENT` / `accent()`), damit Seiten und Komponenten beides nutzen
//! können. KEINE harten Farben in Komponenten/Seiten — immer Tokens!

use gpui::Hsla;

// ---------------------------------------------------------------------------
// Colores: temas que se eligen en Ajustes → Extras → Apariencia (Axolot)
// ---------------------------------------------------------------------------

/// Colores de un tema en hex `0xRRGGBB` (como en el diseño).
struct Hex {
    id: &'static str,
    nombre: &'static str,
    bg: u32,
    sidebar: u32,
    surface: u32,
    surface2: u32,
    accent: u32,
    accent_soft: u32,
    text_primary: u32,
    text_secondary: u32,
    text_disabled: u32,
    success: u32,
    warn: u32,
    danger: u32,
    info: u32,
}

/// Los temas. El primero es el de por defecto. Los acentos están elegidos para que el texto
/// claro de los botones se lea (contraste ≥ 4,5:1, salvo Azulejo, que es el diseño original).
const TEMAS: &[Hex] = &[
    // Atardecer de Florida: noche índigo, rosa ajolote y naranja (la marca de Axolot).
    Hex {
        id: "vice", nombre: "theme.vice",
        bg: 0x0D0A1F, sidebar: 0x08061A, surface: 0x161130, surface2: 0x211947,
        accent: 0xCD1F6B, accent_soft: 0xFF8CC0,
        text_primary: 0xF3EEFF, text_secondary: 0xB6A9D6, text_disabled: 0x6E6390,
        success: 0x3DD68C, warn: 0xFF9F45, danger: 0xFF5C6C, info: 0x22D3EE,
    },
    // El diseño original de chiaki-rust (navy y azul).
    Hex {
        id: "azulejo", nombre: "theme.azulejo",
        bg: 0x070A12, sidebar: 0x05070D, surface: 0x0D1120, surface2: 0x151B2E,
        accent: 0x3D6BFF, accent_soft: 0x6E9BFF,
        text_primary: 0xEAECF2, text_secondary: 0x98A1B3, text_disabled: 0x5A6272,
        success: 0x3DD68C, warn: 0xF0B35A, danger: 0xFF6161, info: 0x7DA7FF,
    },
    Hex {
        id: "xochimilco", nombre: "theme.xochimilco",
        bg: 0x06110F, sidebar: 0x040C0A, surface: 0x0C1C19, surface2: 0x132925,
        accent: 0x0C7C62, accent_soft: 0x5FE0BD,
        text_primary: 0xE8F5F1, text_secondary: 0x9DB8B0, text_disabled: 0x577069,
        success: 0x4ADE80, warn: 0xF0B35A, danger: 0xFF6B6B, info: 0x5EC8F2,
    },
    Hex {
        id: "neon", nombre: "theme.neon",
        bg: 0x0A0716, sidebar: 0x06040F, surface: 0x130E26, surface2: 0x1C1538,
        accent: 0x723FFF, accent_soft: 0xB79BFF,
        text_primary: 0xEEEAFE, text_secondary: 0xA9A1C8, text_disabled: 0x615A80,
        success: 0x3DD68C, warn: 0xF0B35A, danger: 0xFF6161, info: 0x22D3EE,
    },
    Hex {
        id: "grafito", nombre: "theme.grafito",
        bg: 0x0B0B0D, sidebar: 0x070708, surface: 0x141417, surface2: 0x1D1D21,
        accent: 0xBE3F0C, accent_soft: 0xFFB27A,
        text_primary: 0xEDEDF0, text_secondary: 0xA1A1AA, text_disabled: 0x5F5F66,
        success: 0x3DD68C, warn: 0xF5B544, danger: 0xFF6161, info: 0x7DA7FF,
    },
];

/// Un tema ya convertido a [`Hsla`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paleta {
    pub id: &'static str,
    /// Clave de traducción del nombre (`theme.vice`…): se muestra con `chiaki_i18n::t(nombre)`.
    pub nombre: &'static str,
    pub bg: Hsla,
    pub sidebar: Hsla,
    pub surface: Hsla,
    pub surface2: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_disabled: Hsla,
    pub success: Hsla,
    pub warn: Hsla,
    pub danger: Hsla,
    pub info: Hsla,
}

fn hex(v: u32) -> Hsla {
    gpui::rgb(v).into()
}

static PALETAS: std::sync::LazyLock<Vec<Paleta>> = std::sync::LazyLock::new(|| {
    TEMAS
        .iter()
        .map(|t| Paleta {
            id: t.id,
            nombre: t.nombre,
            bg: hex(t.bg),
            sidebar: hex(t.sidebar),
            surface: hex(t.surface),
            surface2: hex(t.surface2),
            accent: hex(t.accent),
            accent_soft: hex(t.accent_soft),
            text_primary: hex(t.text_primary),
            text_secondary: hex(t.text_secondary),
            text_disabled: hex(t.text_disabled),
            success: hex(t.success),
            warn: hex(t.warn),
            danger: hex(t.danger),
            info: hex(t.info),
        })
        .collect()
});

static ACTUAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Todos los temas, en el orden del selector.
pub fn paletas() -> &'static [Paleta] {
    &PALETAS
}

/// El tema en uso.
pub fn actual() -> &'static Paleta {
    let p = paletas();
    &p[ACTUAL.load(std::sync::atomic::Ordering::Relaxed).min(p.len() - 1)]
}

/// Cambia de tema por su id (`vice`, `azulejo`…). Uno desconocido o vacío pone el de por
/// defecto. La ventana toma los colores nuevos en el siguiente repintado.
pub fn usar(id: &str) {
    let i = paletas()
        .iter()
        .position(|p| p.id.eq_ignore_ascii_case(id.trim()))
        .unwrap_or(0);
    ACTUAL.store(i, std::sync::atomic::Ordering::Relaxed);
}

/// Kontur (6 % Weiß) — flache Karten-Trennungen.
pub const HAIRLINE: Hsla = Hsla { h: 0.0, s: 0.0, l: 1.0, a: 0.06 };
/// Kontur (8 % Weiß) — Glas-Layer, Hover-Konturen.
pub const OUTLINE: Hsla = Hsla { h: 0.0, s: 0.0, l: 1.0, a: 0.08 };

// --- abgeleitete Interaktions-Farben (aus den Basis-Tokens) ----------------

/// Akzent beim Hover (+8 % Lightness).
pub fn accent_hover() -> Hsla {
    let a = accent();
    Hsla { l: (a.l + 0.08).min(1.0), ..a }
}
/// Akzent gedrückt (−8 % Lightness).
pub fn accent_pressed() -> Hsla {
    let a = accent();
    Hsla { l: (a.l - 0.08).max(0.0), ..a }
}

// --- Farben des aktuellen Themas -------------------------------------------

/// App-Hintergrund.
pub fn bg() -> Hsla { actual().bg }
/// Sidebar — noch dunkler als BG.
pub fn sidebar() -> Hsla { actual().sidebar }
/// Fläche — Karten.
pub fn surface() -> Hsla { actual().surface }
/// Fläche 2 — Hover/Elevated/Input-Felder.
pub fn surface2() -> Hsla { actual().surface2 }
/// Akzent — primäre Aktionen, Fokusring, aktive Nav-Pills.
pub fn accent() -> Hsla { actual().accent }
/// Akzent hell — Gradient-Ende, weiche Fills, Icon-Tiles.
pub fn accent_soft() -> Hsla { actual().accent_soft }
/// Text.
pub fn text_primary() -> Hsla { actual().text_primary }
/// Text sekundär.
pub fn text_secondary() -> Hsla { actual().text_secondary }
/// Text dezent/deaktiviert.
pub fn text_disabled() -> Hsla { actual().text_disabled }
/// Erfolg.
pub fn success() -> Hsla { actual().success }
/// Warnung.
pub fn warn() -> Hsla { actual().warn }
/// Fehler/Gefahr.
pub fn danger() -> Hsla { actual().danger }
/// Info.
pub fn info() -> Hsla { actual().info }
/// [`HAIRLINE`]
pub fn hairline() -> Hsla { HAIRLINE }
/// [`OUTLINE`]
pub fn outline() -> Hsla { OUTLINE }
/// Glas — BG @ 78 % — HUD-/Overlay-Layer.
pub fn glass() -> Hsla { Hsla { a: 0.78, ..bg() } }
/// Dim-Backdrop für Modals (BG @ 60 %).
pub fn backdrop() -> Hsla { Hsla { a: 0.6, ..bg() } }

// ---------------------------------------------------------------------------
// Radius / Spacing / Typo / Motion (ui-v2-spec §3)
// ---------------------------------------------------------------------------

/// Radius klein (Chips, Badges, Inputs).
pub const RADIUS_SM: f32 = 6.0;
/// Radius Standard (Buttons, Karten).
pub const RADIUS_MD: f32 = 10.0;
/// Radius groß (Hero-/Karten-Flächen).
pub const RADIUS_LG: f32 = 16.0;

/// Spacing-Skala (px): 4 / 8 / 12 / 16 / 24 / 32.
pub const SP_1: f32 = 4.0;
pub const SP_2: f32 = 8.0;
pub const SP_3: f32 = 12.0;
pub const SP_4: f32 = 16.0;
pub const SP_5: f32 = 24.0;
pub const SP_6: f32 = 32.0;

/// Typo-Skala: Größen in px.
pub const SIZE_HERO: f32 = 38.0; // 700 — Seiten-Hero ("Home")
pub const SIZE_DISPLAY: f32 = 30.0; // 700
pub const SIZE_TITLE: f32 = 20.0; // 600
pub const SIZE_HEADLINE: f32 = 16.0; // 600
pub const SIZE_BODY: f32 = 14.0; // 400
pub const SIZE_CAPTION: f32 = 12.0; // 500, uppercase

/// Font-Gewichte passend zur Typo-Skala (gpui `FontWeight`-Werte).
pub const WEIGHT_DISPLAY: f32 = 700.0;
pub const WEIGHT_TITLE: f32 = 600.0;
pub const WEIGHT_HEADLINE: f32 = 600.0;
pub const WEIGHT_BODY: f32 = 400.0;
pub const WEIGHT_CAPTION: f32 = 500.0;

/// Fokusring: 2 px Akzent + 4 px Offset (ui-v2-spec §1.3).
pub const FOCUS_RING_WIDTH: f32 = 2.0;
pub const FOCUS_RING_OFFSET: f32 = 4.0;

/// Schriftfamilie: Segoe UI Variable → Inter → System (Windows-Default).
pub const FONT_FAMILY: &str = "Segoe UI Variable";

// ---------------------------------------------------------------------------
// Status-Badge-Farben (Konsolen-Status; von StatusBadge/Home genutzt)
// ---------------------------------------------------------------------------

use gpui::Hsla as H;

/// Farbe eines Konsolen-Statuswerts (ready→success, standby→warn, sonst faint).
pub fn status_color(status: &str) -> H {
    match status {
        "ready" => success(),
        "standby" => warn(),
        "offline" => text_disabled(),
        "unregistered" => danger(),
        _ => text_secondary(),
    }
}

// ---------------------------------------------------------------------------
// Tests: Tokentests gegen die Spec-Hex-Werte
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// HSL (0..1) → 8-Bit-RGB (wie in den CSS-Referenzrechnungen).
    fn hsla_to_rgb8(c: Hsla) -> (u8, u8, u8) {
        let h = c.h;
        let s = c.s;
        let l = c.l;
        let hue_to_rgb = |p: f32, q: f32, mut t: f32| -> f32 {
            if t < 0.0 { t += 1.0 }
            if t > 1.0 { t -= 1.0 }
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        let (r, g, b) = if s == 0.0 {
            (l, l, l)
        } else {
            let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
            let p = 2.0 * l - q;
            (hue_to_rgb(p, q, h + 1.0 / 3.0), hue_to_rgb(p, q, h), hue_to_rgb(p, q, h - 1.0 / 3.0))
        };
        (
            (r * 255.0).round() as u8,
            (g * 255.0).round() as u8,
            (b * 255.0).round() as u8,
        )
    }

    fn assert_hex(name: &str, c: Hsla, hex: u32) {
        let expect = (
            (hex >> 16 & 0xFF) as u8,
            (hex >> 8 & 0xFF) as u8,
            (hex & 0xFF) as u8,
        );
        let got = hsla_to_rgb8(c);
        let close = |a: u8, b: u8| (a as i32 - b as i32).abs() <= 1;
        assert!(
            close(got.0, expect.0) && close(got.1, expect.1) && close(got.2, expect.2),
            "{name}: erwartet #{hex:06X} {expect:?}, bekommen {got:?}"
        );
        assert!((c.a - 1.0).abs() < f32::EPSILON, "{name}: Alpha muss 1.0 sein");
    }

    /// Cada tema convertido a Hsla vuelve a dar sus hex (±1 por el redondeo).
    #[test]
    fn temas_coinciden_con_su_hex() {
        assert_eq!(paletas().len(), TEMAS.len());
        for (p, t) in paletas().iter().zip(TEMAS) {
            for (n, c, h) in [
                ("bg", p.bg, t.bg),
                ("sidebar", p.sidebar, t.sidebar),
                ("surface", p.surface, t.surface),
                ("surface2", p.surface2, t.surface2),
                ("accent", p.accent, t.accent),
                ("accent_soft", p.accent_soft, t.accent_soft),
                ("text_primary", p.text_primary, t.text_primary),
                ("text_secondary", p.text_secondary, t.text_secondary),
                ("text_disabled", p.text_disabled, t.text_disabled),
                ("success", p.success, t.success),
                ("warn", p.warn, t.warn),
                ("danger", p.danger, t.danger),
                ("info", p.info, t.info),
            ] {
                assert_hex(&format!("{}.{n}", t.id), c, h);
            }
        }
        // El diseño original sigue igual en Azulejo.
        let azul = paletas().iter().find(|p| p.id == "azulejo").unwrap();
        assert_hex("azulejo.accent", azul.accent, 0x3D6BFF);
        assert_hex("azulejo.bg", azul.bg, 0x070A12);
    }

    /// Luminancia relativa (WCAG 2.x) de un color `0xRRGGBB`.
    fn luminancia(v: u32) -> f64 {
        let c = |x: u32| {
            let x = f64::from(x & 0xFF) / 255.0;
            if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * c(v >> 16) + 0.7152 * c(v >> 8) + 0.0722 * c(v)
    }

    fn contraste(a: u32, b: u32) -> f64 {
        let (x, y) = (luminancia(a), luminancia(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Los temas nuevos se leen bien: texto sobre botones, texto secundario sobre tarjetas
    /// y el acento (anillo de foco) sobre el fondo.
    #[test]
    fn temas_legibles() {
        for t in TEMAS {
            assert!(contraste(t.text_primary, t.surface2) >= 7.0, "{}: texto", t.id);
            assert!(contraste(t.text_secondary, t.surface) >= 4.5, "{}: secundario", t.id);
            assert!(contraste(t.accent, t.bg) >= 3.0, "{}: foco", t.id);
            if t.id != "azulejo" {
                assert!(contraste(t.text_primary, t.accent) >= 4.5, "{}: botón", t.id);
            }
        }
    }

    #[test]
    fn cambiar_de_tema() {
        // Un solo test toca el tema global (los tests corren en paralelo).
        assert_eq!(actual().id, "vice", "por defecto");
        usar("Neon");
        assert_eq!(actual().id, "neon");
        assert_eq!(accent(), actual().accent);
        assert!((glass().a - 0.78).abs() < 1e-6 && glass().l == bg().l);
        assert!((backdrop().a - 0.6).abs() < 1e-6);
        assert!(accent_hover().l > accent().l && accent_pressed().l < accent().l);
        usar("no-existe");
        assert_eq!(actual().id, "vice");
        assert!((HAIRLINE.a - 0.06).abs() < 1e-6 && (OUTLINE.a - 0.08).abs() < 1e-6);
        assert_eq!(status_color("ready"), success());
        assert_eq!(status_color("standby"), warn());
        assert_eq!(status_color("offline"), text_disabled());
        assert_eq!(status_color("unregistered"), danger());
    }

    #[test]
    fn los_nombres_de_los_temas_tienen_traduccion() {
        for p in paletas() {
            assert_ne!(chiaki_i18n::t(p.nombre), p.nombre, "falta {} en locales/en", p.nombre);
        }
    }

    #[test]
    fn typo_und_spacing_skala() {
        assert_eq!(SIZE_DISPLAY, 30.0);
        assert_eq!(SIZE_TITLE, 20.0);
        assert_eq!(SIZE_HEADLINE, 16.0);
        assert_eq!(SIZE_BODY, 14.0);
        assert_eq!(SIZE_CAPTION, 12.0);
        assert_eq!((RADIUS_SM, RADIUS_MD, RADIUS_LG), (6.0, 10.0, 16.0));
        assert_eq!((SP_1, SP_2, SP_3, SP_4, SP_5, SP_6), (4.0, 8.0, 12.0, 16.0, 24.0, 32.0));
    }
}
