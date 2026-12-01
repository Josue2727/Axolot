//! Seiten-Gerüste (ui-v2-spec §2 Informationsarchitektur).
//!
//! **Verbindliche Seiten-Signatur** (CONTRACT-UI.md):
//! ```ignore
//! pub fn page(shell: &mut AppShell, window: &mut Window, cx: &mut Context<AppShell>) -> impl IntoElement
//! // Stream:
//! pub fn page(shell: &mut AppShell, host: HostId, window: &mut Window, cx: &mut Context<AppShell>) -> impl IntoElement
//! ```
//! Seiten erhalten das AppShell-Model direkt und bauen Elemente über die
//! Komponenten (`crate::components`) mit `cx.listener(...)`-Callbacks.

// Extra (rediseño): «Agregar consola», el asistente que pregunta primero qué conectas.
pub(crate) mod agregar;
// Extra (rediseño): «¿Quién juega?»: elegir perfil, PIN, crear, editar y borrar.
pub(crate) mod quien_juega;
// Extra: editor de paletas (Ajustes → Apariencia → Tema de color).
pub(crate) mod editor_tema;
// Extra (rediseño): Big Picture (pantalla completa para la tele, con el mando).
pub(crate) mod big_picture;
// Extra: bienvenida del primer arranque (idioma, estilo y cómo juegas).
pub(crate) mod bienvenida;
// Extra: la sección Clips de la barra lateral.
pub(crate) mod clips;
pub mod consoles;
pub mod home;
// Extra: última sesión, «Al abrir Axolot», despertar al abrir y acceso a Clips.
pub(crate) mod inicio;
pub(crate) mod inicio_xbox;
pub mod info;
// Extra: Inicio rediseñado (portada, fila de dispositivos y clips).
pub(crate) mod portada;
pub mod regist_wizard;
pub mod settings;
pub mod stream;

use gpui::{
    div, px, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled,
    StatefulInteractiveElement as _,
};

use crate::app::AppShell;
use crate::theme;

/// Gemeinsamer Seiten-Kopf: Title + optionale Beschreibung.
pub(crate) fn page_header(
    shell: &mut AppShell,
    title: &str,
    subtitle: Option<&str>,
    _window: &mut gpui::Window,
    _cx: &mut Context<AppShell>,
) -> gpui::AnyElement {
    let _ = shell;
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                // Extra: 28 px, como el título de cada página en la maqueta.
                .text_size(px(28.0))
                .font_family(theme::FONT_DISPLAY)
                .font_weight(gpui::FontWeight(theme::WEIGHT_DISPLAY))
                .text_color(theme::text_primary())
                .child(title.to_string()),
        )
        .children(subtitle.map(|s| {
            div().text_size(px(theme::SIZE_BODY)).text_color(theme::text_secondary()).child(s.to_string())
        }))
        .into_any_element()
}

/// Extra: el margen a los lados de cada página (el de la maqueta: 28 arriba, 36 a los lados y
/// 44 abajo).
pub(crate) const MARGEN_X: f32 = 36.0;

/// Extra: el ancho de la ventana del último cuadro (ver [`anotar_ventana`]); 1280 hasta el
/// primero.
static ANCHO_VENTANA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x44A0_0000);

/// Extra: anota el ancho de la ventana (lo llama la ventana principal en cada cuadro).
pub(crate) fn anotar_ventana(window: &gpui::Window) {
    let ancho = f32::from(window.viewport_size().width);
    ANCHO_VENTANA.store(ancho.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// Extra: el ancho que le queda al contenido de una página (la ventana menos la barra y los
/// márgenes), para armar cuadrículas como las de la maqueta.
pub(crate) fn ancho_contenido(window: &gpui::Window) -> f32 {
    f32::from(window.viewport_size().width) - crate::barra::ANCHO - 2.0 * MARGEN_X
}

/// Extra: lo mismo, con el ancho anotado en el último cuadro (para las secciones de Ajustes,
/// que no reciben la ventana).
pub(crate) fn ancho_contenido_anotado() -> f32 {
    let ancho = f32::from_bits(ANCHO_VENTANA.load(std::sync::atomic::Ordering::Relaxed));
    ancho - crate::barra::ANCHO - 2.0 * MARGEN_X
}

/// Extra: cuántas columnas de al menos `minimo` caben en `disponible` con `hueco` entre ellas
/// (lo que hace `repeat(auto-fill, minmax(minimo, 1fr))` en la maqueta). Siempre al menos una.
pub(crate) fn columnas(disponible: f32, minimo: f32, hueco: f32) -> u16 {
    let n = ((disponible + hueco) / (minimo + hueco)).floor();
    if n.is_finite() && n >= 1.0 {
        n.min(u16::MAX as f32) as u16
    } else {
        1
    }
}

/// Extra: fija la proporción ancho/alto de `el` (16:9 en las miniaturas); el alto sale del
/// ancho que le toque.
pub(crate) fn proporcion(mut el: gpui::Div, ancho_sobre_alto: f32) -> gpui::Div {
    use gpui::Styled as _;
    el.style().aspect_ratio = Some(ancho_sobre_alto);
    el
}

/// Standard-Seitenrahmen: Padding + vertikale Anordnung; bei Überlauf
/// scrollbar (ui-v3 — Inhalte dürfen nie abgeschnitten enden). Der
/// Scroll-Container ist bewusst NICHT selbst Flex: `flex_1`-Kinder (Cards)
/// würden sonst auf Viewport-Höhe aufgestreckt statt sich am Inhalt zu
/// orientieren.
pub(crate) fn page_scaffold(children: Vec<gpui::AnyElement>) -> gpui::AnyElement {
    div()
        .id("page-scaffold")
        .size_full()
        .overflow_y_scroll()
        // items_start: gpui-Divs sind per Default Flex — ohne diese
        // Ausrichtung würde das einziger Kind (und damit Cards mit
        // flex_1) auf Viewport-Höhe aufgestreckt.
        .items_start()
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(theme::SP_5))
                .pt(px(28.0))
                .px(px(MARGEN_X))
                .pb(px(44.0))
                .children(children),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::columnas;

    /// Como `repeat(auto-fill, minmax(220px, 1fr))` con 14 px entre columnas.
    #[test]
    fn caben_las_columnas_de_la_maqueta() {
        assert_eq!(columnas(220.0, 220.0, 14.0), 1);
        assert_eq!(columnas(453.0, 220.0, 14.0), 1);
        assert_eq!(columnas(454.0, 220.0, 14.0), 2);
        // La maqueta a 1440 de ancho: 1440 − 232 de barra − 72 de márgenes.
        assert_eq!(columnas(1136.0, 220.0, 14.0), 4);
        // Nunca menos de una, aunque la ventana sea muy angosta o el ancho no sirva.
        assert_eq!(columnas(10.0, 220.0, 14.0), 1);
        assert_eq!(columnas(-50.0, 220.0, 14.0), 1);
        assert_eq!(columnas(f32::NAN, 220.0, 14.0), 1);
    }
}
