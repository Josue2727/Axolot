//! Dünne gpui-Komponenten der chiaki-ui (ui-v2-spec §4, neu gebaut).
//!
//! **Entscheidung gpui-component:** gpui-component 0.5.1 wäre semver-
//! kompatibel (deps: `gpui ^0.2.2`), wird aber NICHT verwendet:
//! 1. Die ui-v2-spec §4 schreibt „Komponenten (neu bauen, keine
//!    Wiederverwendung)" vor.
//! 2. gpui-component bringt ein eigenes Theme-Singleton mit, das mit den
//!    bindenden Tokens aus ui-v2-spec §3 kollidieren würde.
//! 3. Kleiner Dependency-Baum + stabile, eigene Contract-API.
//!
//! Alle Komponenten sind `RenderOnce`-Structs mit Builder-API, nutzen
//! ausschließlich [`crate::theme`]-Tokens und feuern gpui-nativ
//! `Fn(&ClickEvent, &mut Window, &mut App)`-Callbacks (in Seiten via
//! `cx.listener(...)` erzeugt).

mod button;
mod misc;
mod modal;
mod select;
mod slider;
mod text_field;
mod toast;
mod toggle;

pub use button::{Button, ButtonVariant, ClickHandler, IconButton};
pub use misc::{titulo_seccion, Card, EmptyState, GlassPanel, SectionLabel, StatusBadge, StatusKind};
pub use modal::{Dialog, DialogButton, DialogView, ModalLayer};
pub use select::{Select, SelectOption};
pub use slider::Slider;
pub use text_field::TextField;
pub use toast::{ToastData, ToastId, ToastKind, ToastView};
pub use toggle::Toggle;

/// Extra: un foco que es parada de tabulación (Tab, las flechas y el mando llegan a él). Los de
/// `cx.focus_handle()` solos no lo son en gpui 0.2.2, así que nunca se alcanzaban con el teclado.
pub fn foco(cx: &mut gpui::App) -> gpui::FocusHandle {
    cx.focus_handle().tab_stop(true)
}

/// Extra: focos estables para una lista que cambia de largo (tarjetas, filas): crecen según
/// hagan falta y nunca se crean de nuevo en cada cuadro.
#[derive(Default)]
pub struct Focos(Vec<gpui::FocusHandle>);

impl Focos {
    /// El foco número `i` (lo crea si todavía no existe).
    pub fn de(&mut self, i: usize, cx: &mut gpui::App) -> gpui::FocusHandle {
        while self.0.len() <= i {
            self.0.push(foco(cx));
        }
        self.0[i].clone()
    }

    /// El índice del foco que tiene el foco ahora, si es uno de estos.
    pub fn enfocado(&self, window: &gpui::Window) -> Option<usize> {
        self.0.iter().position(|f| f.is_focused(window))
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    /// Farb-Logik der Button-Varianten (aus button.rs, für Tokentests).
    pub fn variant_colors(
        variant: ButtonVariant,
        disabled: bool,
    ) -> (gpui::Hsla, gpui::Hsla, gpui::Hsla) {
        super::button::variant_colors(variant, disabled)
    }

    use super::ButtonVariant;
}
