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
                .text_size(px(theme::SIZE_HERO))
                .font_weight(gpui::FontWeight(theme::WEIGHT_DISPLAY))
                .text_color(theme::text_primary())
                .child(title.to_string()),
        )
        .children(subtitle.map(|s| {
            div().text_size(px(theme::SIZE_BODY)).text_color(theme::text_secondary()).child(s.to_string())
        }))
        .into_any_element()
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
                .p(px(theme::SP_6))
                .children(children),
        )
        .into_any_element()
}
