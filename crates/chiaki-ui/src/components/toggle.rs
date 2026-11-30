//! Toggle-Schalter (SettingsRow-Control, ui-v2-spec §4).

use gpui::{
    div, prelude::FluentBuilder as _, px, App, ElementId, FocusHandle, IntoElement,
    InteractiveElement as _, ParentElement, RenderOnce, Styled, StatefulInteractiveElement as _,
    Window,
};

use crate::{motion, theme};

/// Kontrollierter Toggle. `checked` ist State des Parents (Settings/Seite);
/// `on_change` liefert den neuen Wert.
#[derive(gpui::IntoElement)]
pub struct Toggle {
    id: ElementId,
    checked: bool,
    disabled: bool,
    on_change: Option<Box<dyn Fn(bool, &mut Window, &mut App) + 'static>>,
    focus: Option<FocusHandle>,
}

impl Toggle {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self { id: id.into(), checked, disabled: false, on_change: None, focus: None }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(
        mut self,
        f: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }

    pub fn focus_handle(mut self, handle: FocusHandle) -> Self {
        self.focus = Some(handle);
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let track = if self.disabled {
            theme::surface2()
        } else if self.checked {
            theme::accent()
        } else {
            // Extra: apagado, un riel más claro que las tarjetas (en la maqueta, `#3A3070`).
            let s = theme::surface2();
            gpui::Hsla { l: (s.l + 0.12).min(1.0), ..s }
        };
        // Extra: encendido, el botón va del color del texto sobre el acento (los acentos claros
        // llevan texto oscuro).
        let knob = match (self.checked, self.disabled) {
            (true, false) => theme::accent_text(),
            (true, true) => gpui::white(),
            (false, _) => theme::text_primary(),
        };
        let checked = self.checked;
        let disabled = self.disabled;

        // Extra: en modo táctil (`crate::tactil`), 60×36 con el botón de 28.
        let tactil = crate::tactil::activo();
        let (ancho, alto, boton) = if tactil { (60.0, 36.0, 28.0) } else { (48.0, 28.0, 20.0) };
        div()
            .id(self.id)
            // Extra: 48×28 con el botón de 20, como en la maqueta. El borde (transparente) solo
            // se ve con el foco.
            .w(px(ancho))
            .h(px(alto))
            .rounded(px(alto / 2.0))
            .bg(track)
            .border_2()
            .border_color(gpui::transparent_black())
            .p(px(2.0))
            .flex()
            .items_center()
            .when(checked, |el| el.justify_end())
            .when(!checked, |el| el.justify_start())
            .cursor_pointer()
            .when(!disabled, |el| {
                el.hover(move |s| s.border_color(theme::accent()))
                    .active(move |s| s.opacity(motion::PRESS_OPACITY))
                    .when_some(self.on_change, |el, handler| {
                        el.on_click(move |_, window, cx| handler(!checked, window, cx))
                    })
            })
            // Extra: también con Tab, las flechas o el mando (Enter o Espacio lo cambian).
            .when(self.focus.is_none() && !disabled, |el| {
                el.tab_index(0).focus(move |s| theme::con_foco(s, theme::accent()))
            })
            .when_some(self.focus, |el, fh| {
                el.track_focus(&fh).focus(move |s| theme::con_foco(s, theme::accent()))
            })
            .child(div().size(px(boton)).rounded_full().bg(knob))
    }
}
