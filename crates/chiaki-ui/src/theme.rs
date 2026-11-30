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

// La tabla vive en chiaki-settings: la comparte el menú del visor de capturadora.
use chiaki_settings::temas::{self, Tema};

/// Un tema ya convertido a [`Hsla`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paleta {
    pub id: &'static str,
    /// Clave de traducción del nombre (`theme.vice`…); en los de la comunidad, el nombre tal
    /// cual. Para mostrarlo, [`Paleta::nombre_visible`].
    pub nombre: &'static str,
    /// El tema del que sale (autor y fondo de los de la comunidad).
    pub tema: &'static Tema,
    pub bg: Hsla,
    pub sidebar: Hsla,
    pub surface: Hsla,
    pub surface2: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub accent_soft: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_disabled: Hsla,
    pub success: Hsla,
    pub warn: Hsla,
    pub danger: Hsla,
    pub info: Hsla,
}

impl Paleta {
    fn de(t: &'static Tema) -> Self {
        Paleta {
            id: t.id,
            nombre: t.nombre,
            tema: t,
            bg: hex(t.bg),
            sidebar: hex(t.sidebar),
            surface: hex(t.surface),
            surface2: hex(t.surface2),
            accent: hex(t.accent),
            accent_text: hex(t.accent_text),
            accent_soft: hex(t.accent_soft),
            text_primary: hex(t.text_primary),
            text_secondary: hex(t.text_secondary),
            text_disabled: hex(t.text_disabled),
            success: hex(t.success),
            warn: hex(t.warn),
            danger: hex(t.danger),
            info: hex(t.info),
        }
    }

    /// El nombre para mostrar: traducido en los integrados, tal cual en los de la comunidad y,
    /// en los de una extensión, en el idioma de la app si la extensión lo traduce.
    pub fn nombre_visible(&self) -> &'static str {
        match &self.tema.comunidad {
            None => chiaki_i18n::t(self.nombre),
            Some(c) if c.extension.is_some() => nombre_de_extension(self.id, self.nombre),
            Some(_) => self.nombre,
        }
    }

    /// El nombre con su autor si es de la comunidad y lo dice (para el selector).
    pub fn etiqueta(&self) -> String {
        match &self.tema.comunidad {
            Some(c) if !c.autor.is_empty() => {
                chiaki_i18n::t!(
                    "settings.extras.theme_by",
                    name = self.nombre_visible(),
                    author = c.autor
                )
            }
            _ => self.nombre_visible().to_owned(),
        }
    }
}

/// Extra (extensiones): el nombre del tema `id` (`<extensión>:<tema>`) en el idioma de la app,
/// si su extensión lo traduce; si no, `nombre`. Cada nombre traducido se fija una sola vez por
/// tema e idioma (son pocos), así que se puede prestar como `&'static str`.
fn nombre_de_extension(id: &'static str, nombre: &'static str) -> &'static str {
    use std::collections::HashMap;
    use std::sync::{Mutex, PoisonError};
    type Clave = (&'static str, &'static str, String);
    static NOMBRES: Mutex<Option<HashMap<Clave, &'static str>>> = Mutex::new(None);
    let idioma = chiaki_i18n::actual().id;
    let cargadas = chiaki_extensiones::cargadas();
    let Some(traducido) = cargadas
        .de_tema(id)
        .and_then(|(e, local)| e.nombre_tema(local, idioma))
    else {
        return nombre;
    };
    let mut nombres = NOMBRES.lock().unwrap_or_else(PoisonError::into_inner);
    let mapa = nombres.get_or_insert_with(HashMap::new);
    let clave = (id, idioma, traducido.to_owned());
    if let Some(fijo) = mapa.get(&clave).copied() {
        return fijo;
    }
    let fijo: &'static str = Box::leak(traducido.to_owned().into_boxed_str());
    mapa.insert(clave, fijo);
    fijo
}

fn hex(v: u32) -> Hsla {
    gpui::rgb(v).into()
}

/// Extra: los temas del selector (integrados y de la comunidad). Cada lista se fija una vez
/// (`Box::leak`) y solo se cambia por otra al volver a leer los de la comunidad, así que lo que
/// se haya prestado de una lista vieja sigue valiendo.
static PALETAS: std::sync::RwLock<&'static [Paleta]> = std::sync::RwLock::new(&[]);

/// El tema en uso (uno de una lista de [`PALETAS`]); `None` = el primero.
static ACTUAL: std::sync::RwLock<Option<&'static Paleta>> = std::sync::RwLock::new(None);

fn construir() -> &'static [Paleta] {
    let lista: Vec<Paleta> = temas::todos().into_iter().map(Paleta::de).collect();
    Box::leak(lista.into_boxed_slice())
}

/// Todos los temas, en el orden del selector: los integrados y luego los de la comunidad.
pub fn paletas() -> &'static [Paleta] {
    let lista = *PALETAS.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !lista.is_empty() {
        return lista;
    }
    let mut lista = PALETAS.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    if lista.is_empty() {
        *lista = construir();
    }
    *lista
}

/// El tema en uso.
pub fn actual() -> &'static Paleta {
    let p = *ACTUAL.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    p.unwrap_or_else(|| &paletas()[0])
}

/// Cambia de tema por su id (`vice`, `azulejo`…). Uno desconocido o vacío pone el de por
/// defecto. La ventana toma los colores nuevos en el siguiente repintado.
/// Solo en las pruebas (corren en paralelo): la prueba del tema lo toma entera y
/// `AppShell::new` mientras elige el tema, para que no se pisen el tema global.
#[cfg(test)]
pub(crate) static PRUEBAS: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn usar(id: &str) {
    let lista = paletas();
    let p = lista.iter().find(|p| p.id.eq_ignore_ascii_case(id.trim())).unwrap_or(&lista[0]);
    *ACTUAL.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(p);
}

/// Extra: vuelve a leer los temas de la comunidad (al arrancar y al exportar a su carpeta) y
/// rehace la lista; el tema en uso se mantiene si sigue existiendo.
pub fn cargar_comunidad() -> temas::comunidad::Informe {
    let informe = temas::comunidad::cargar();
    recargar();
    informe
}

/// Rehace la lista con los temas registrados ahora (también al cambiar las extensiones).
pub fn recargar() {
    let id = actual().id;
    *PALETAS.write().unwrap_or_else(std::sync::PoisonError::into_inner) = construir();
    usar(id);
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
/// Texto e íconos sobre el acento (botones principales, la sección activa).
pub fn accent_text() -> Hsla { actual().accent_text }

/// Extra: cómo se ve lo que tiene el foco (Tab, flechas, mando o el último clic): el borde del
/// color `color` y un anillo de 2 px afuera (una sombra sin desenfoque). El borde no cambia de
/// grosor, así nada se corre ni cambia de tamaño al hacer clic.
pub fn con_foco(s: gpui::StyleRefinement, color: Hsla) -> gpui::StyleRefinement {
    use gpui::Styled as _;
    s.border_color(color).shadow(vec![gpui::BoxShadow {
        color: color.opacity(0.55),
        offset: gpui::point(gpui::px(0.0), gpui::px(0.0)),
        blur_radius: gpui::px(0.0),
        spread_radius: gpui::px(2.0),
    }])
}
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
/// Extra: la línea fina de los bordes, del color del tema (en la maqueta es `surface2`). El
/// blanco translúcido de [`HAIRLINE`] se veía gris sobre los temas de color.
pub fn hairline() -> Hsla { surface2() }
/// Extra: el borde de los campos, botones secundarios y píldoras: un poco más claro que
/// [`hairline`] (en Vice da `#2D2261`; la maqueta usa `#2E2560`).
pub fn outline() -> Hsla {
    let s = surface2();
    Hsla { l: (s.l + 0.07).min(1.0), ..s }
}
/// Extra: las etiquetas chicas (el modelo de la consola, «Vertical»): amarillas con texto
/// oscuro en la maqueta, que es el color de aviso del tema.
pub fn etiqueta() -> Hsla { warn() }
/// Texto sobre [`etiqueta`].
pub fn etiqueta_texto() -> Hsla { bg() }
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

/// Extra: la letra del texto, Inter, como en la maqueta del rediseño. Va dentro del exe (ver
/// `crate::cargar_fuentes` y `assets/fonts`), así que no depende de lo que tenga el equipo; si
/// no se pudiera cargar, gpui usa la del sistema.
pub const FONT_FAMILY: &str = "Inter";

/// Extra: la letra de los títulos (la marca, el título de cada página, las secciones y los
/// nombres grandes), Rubik, como en la maqueta. También va dentro del exe.
pub const FONT_DISPLAY: &str = "Rubik";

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
    use chiaki_settings::temas::TEMAS;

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
        // Primero los integrados, en su orden (detrás pueden venir los de la comunidad).
        assert!(paletas().len() >= TEMAS.len());
        for (p, t) in paletas().iter().zip(TEMAS) {
            assert_eq!((p.id, p.tema.id), (t.id, t.id));
            for (n, c, h) in [
                ("bg", p.bg, t.bg),
                ("sidebar", p.sidebar, t.sidebar),
                ("surface", p.surface, t.surface),
                ("surface2", p.surface2, t.surface2),
                ("accent", p.accent, t.accent),
                ("accent_text", p.accent_text, t.accent_text),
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

    /// Los temas se leen bien: texto sobre botones, texto secundario sobre tarjetas y el
    /// acento (anillo de foco) sobre el fondo. El resto, en `chiaki_settings::temas`.
    #[test]
    fn temas_legibles() {
        for t in TEMAS {
            assert!(contraste(t.text_primary, t.surface2) >= 7.0, "{}: texto", t.id);
            assert!(contraste(t.text_secondary, t.surface) >= 4.5, "{}: secundario", t.id);
            assert!(contraste(t.accent, t.bg) >= 3.0, "{}: foco", t.id);
            assert!(contraste(t.accent_text, t.accent) >= 4.5, "{}: botón", t.id);
        }
    }

    #[test]
    fn cambiar_de_tema() {
        // Un solo test toca el tema global (los tests corren en paralelo); `AppShell::new`
        // también lo elige, así que se espera a que termine.
        let _bloqueo = PRUEBAS.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(actual().id, "vice", "por defecto");
        usar("Neon");
        assert_eq!(actual().id, "neon");
        assert_eq!(accent(), actual().accent);
        assert_eq!(accent_text(), actual().accent_text);
        assert!((glass().a - 0.78).abs() < 1e-6 && glass().l == bg().l);
        assert!((backdrop().a - 0.6).abs() < 1e-6);
        assert!(accent_hover().l > accent().l && accent_pressed().l < accent().l);
        usar("no-existe");
        assert_eq!(actual().id, "vice");

        // Temas de la comunidad: entran detrás de los integrados al volver a leerlos, con su
        // nombre tal cual, y el tema en uso se mantiene.
        let c = std::env::temp_dir().join(format!("axolot-paletas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        let azul = temas::buscar("azulejo");
        let toml = temas::comunidad::a_toml(azul, "prueba_paleta", "Prueba", "Alguien", None);
        std::fs::write(c.join("prueba.toml"), toml).unwrap();
        usar("azulejo");
        assert_eq!(temas::comunidad::cargar_de(&c).cargados, 1);
        recargar();
        assert_eq!(actual().id, "azulejo");
        assert_eq!(paletas().len(), TEMAS.len() + 1);
        let p = paletas().last().unwrap();
        assert_eq!((p.id, p.nombre_visible()), ("prueba_paleta", "Prueba"));
        assert_eq!(p.etiqueta(), "Prueba · Alguien");
        assert_eq!(p.accent, actual().accent);
        assert_eq!(paletas()[0].nombre_visible(), chiaki_i18n::t("theme.vice"));
        usar("PRUEBA_PALETA");
        assert_eq!(actual().id, "prueba_paleta");
        // Si el archivo desaparece, se vuelve al de por defecto.
        std::fs::remove_dir_all(&c).unwrap();
        assert_eq!(temas::comunidad::cargar_de(&c).cargados, 0);
        recargar();
        assert_eq!(paletas().len(), TEMAS.len());
        assert_eq!(actual().id, "vice");

        assert!((HAIRLINE.a - 0.06).abs() < 1e-6 && (OUTLINE.a - 0.08).abs() < 1e-6);
        assert_eq!(status_color("ready"), success());
        assert_eq!(status_color("standby"), warn());
        assert_eq!(status_color("offline"), text_disabled());
        assert_eq!(status_color("unregistered"), danger());
    }

    #[test]
    fn los_nombres_de_los_temas_tienen_traduccion() {
        for p in paletas().iter().filter(|p| p.tema.comunidad.is_none()) {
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
