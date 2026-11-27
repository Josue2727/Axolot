//! Select (Dropdown) — kontrolliertes Popup (ui-v2-spec §4 SettingsRow).
//!
//! Das Popup ist **kontrolliert**: `open` + `on_open_change` gehören dem
//! Parent (Seite/SettingsSection). Die Option-Liste wird als absolutes
//! Overlay unter dem Feld gerendert (kein zweites gpui-Fenster). Für das
//! Fundament ausreichend; ein `anchored`-Popup kann später gegengetauscht
//! werden, ohne die API zu ändern.

use gpui::{
    anchored, deferred, div, prelude::FluentBuilder as _, px, App, ClickEvent, ElementId,
    FocusHandle, IntoElement,
    InteractiveElement as _, ParentElement, RenderOnce, SharedString, Styled,
    StatefulInteractiveElement as _, Window,
};

use crate::{icons, motion, theme};

/// Eine Auswahloption (Value + Label).
#[derive(Debug, Clone)]
pub struct SelectOption {
    pub value: SharedString,
    pub label: SharedString,
}

impl SelectOption {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { value: value.into(), label: label.into() }
    }
}

/// Dropdown-Auswahl.
#[derive(gpui::IntoElement)]
pub struct Select {
    id: ElementId,
    options: Vec<SelectOption>,
    selected: Option<SharedString>,
    placeholder: SharedString,
    open: bool,
    width_px: f32,
    disabled: bool,
    focus: Option<FocusHandle>,
    on_select: Option<std::rc::Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>>,
    on_open_change: Option<std::rc::Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>>,
}

impl Select {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            options: Vec::new(),
            selected: None,
            placeholder: chiaki_i18n::t!("common.select").into(),
            open: false,
            width_px: 220.0,
            disabled: false,
            focus: None,
            on_select: None,
            on_open_change: None,
        }
    }

    pub fn options(mut self, options: Vec<SelectOption>) -> Self {
        self.options = options;
        self
    }

    pub fn selected(mut self, value: impl Into<SharedString>) -> Self {
        self.selected = Some(value.into());
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn width(mut self, px_width: f32) -> Self {
        self.width_px = px_width;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn focus_handle(mut self, handle: FocusHandle) -> Self {
        self.focus = Some(handle);
        self
    }

    pub fn on_select(
        mut self,
        f: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select = Some(std::rc::Rc::new(f));
        self
    }

    pub fn on_open_change(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(std::rc::Rc::new(f));
        self
    }

    fn label_of(&self) -> SharedString {
        let selected: Option<&str> = self.selected.as_ref().map(|s| &***s);
        self.options
            .iter()
            .find(|o| Some(&**o.value) == selected)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| self.placeholder.clone())
    }
}

impl RenderOnce for Select {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let label = self.label_of();
        let width = self.width_px;
        let open = self.open && !self.disabled;
        let on_open_change = self.on_open_change;
        let on_open_change_trigger = on_open_change.clone();
        let on_select = self.on_select;
        let options = self.options;

        div()
            .id(self.id)
            .relative()
            .when_some(self.focus, |el, fh| {
                el.track_focus(&fh).focus(move |s| s.border_2().border_color(theme::accent()))
            })
            .child(
                // Trigger
                div()
                    .id("trigger")
                    .debug_selector(|| "select-trigger".into())
                    .flex()
                    .items_center()
                    .justify_between()
                    .w(px(width))
                    .gap_2()
                    .px(px(theme::SP_3))
                    .py(px(theme::SP_2))
                    .rounded(px(theme::RADIUS_SM))
                    .bg(theme::surface2())
                    .border_1()
                    .border_color(if open { theme::accent() } else { theme::HAIRLINE })
                    .text_color(if self.disabled {
                        theme::text_disabled()
                    } else {
                        theme::text_primary()
                    })
                    .text_size(px(theme::SIZE_BODY))
                    .cursor_pointer()
                    .when(!self.disabled, |el| {
                        el.hover(move |s| s.border_color(theme::accent()))
                            .active(move |s| s.opacity(motion::PRESS_OPACITY))
                            .on_click(move |_, window, cx| {
                                if let Some(cb) = on_open_change_trigger.as_ref() {
                                    cb(!open, window, cx);
                                }
                            })
                    })
                    // Extra: un texto largo se corta con «…» en vez de salirse del recuadro.
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(div().flex_shrink_0().child(icons::icon(
                        icons::paths::CHEVRON_DOWN,
                        14.0,
                        theme::text_secondary(),
                    ))),
            )
            // Extra: la lista se dibuja diferida (encima de las filas y tarjetas que vienen
            // después) y anclada a la ventana (la página con scroll ya no la corta). Un clic
            // fuera la cierra.
            .when(open, |el| {
                let on_close = on_open_change.clone();
                el.child(div().absolute().top_full().left_0().mt_1().child(deferred(
                    anchored().snap_to_window_with_margin(px(8.0)).child(
                    div()
                        .id("select-popup")
                        .occlude()
                        .on_mouse_down_out(move |_, window, cx| {
                            if let Some(cb) = on_close.as_ref() {
                                cb(false, window, cx);
                            }
                        })
                        .w(px(width))
                        .max_h(px(320.0))
                        .overflow_y_scroll()
                        .rounded(px(theme::RADIUS_MD))
                        .bg(theme::surface())
                        .border_1()
                        .border_color(theme::OUTLINE)
                        .shadow(vec![gpui::BoxShadow {
                            color: gpui::black().opacity(0.24),
                            offset: gpui::point(px(0.0), px(2.0)),
                            blur_radius: px(16.0),
                            spread_radius: px(0.0),
                        }])
                        .py_1()
                        .children(options.into_iter().enumerate().map(|(i, opt)| {
                            let selected_str: Option<&str> =
                                self.selected.as_ref().map(|s| &***s);
                            let is_selected = selected_str == Some(&*opt.value);
                            let on_select = on_select.clone();
                            let on_open_change = on_open_change.clone();
                            let option_id = ElementId::Name(
                                format!("opt-{i}-{}", opt.value).into(),
                            );
                            let selector = format!("select-opt-{}", opt.value);
                            div()
                                .id(option_id)
                                .debug_selector(move || selector)
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(theme::SP_3))
                                .py(px(theme::SP_2))
                                .text_size(px(theme::SIZE_BODY))
                                .text_color(if is_selected {
                                    theme::text_primary()
                                } else {
                                    theme::text_secondary()
                                })
                                .bg(if is_selected {
                                    gpui::black().opacity(0.25)
                                } else {
                                    gpui::transparent_black()
                                })
                                .cursor_pointer()
                                .hover(move |s| s.bg(theme::surface2()))
                                .on_click(move |_: &ClickEvent, window, cx| {
                                    if let Some(cb) = on_select.as_ref() {
                                        cb(&opt.value, window, cx);
                                    }
                                    if let Some(cb) = on_open_change.as_ref() {
                                        cb(false, window, cx);
                                    }
                                })
                                .gap_2()
                                .child(opt.label.clone())
                                .when(is_selected, |row| {
                                    row.child(div().flex_shrink_0().child(icons::icon(
                                        icons::paths::CHECK,
                                        14.0,
                                        theme::accent(),
                                    )))
                                })
                        })),
                    ),
                ).with_priority(1)))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, Entity, Modifiers, Render, TestAppContext, VisualTestContext};

    struct Host {
        open: bool,
        valor: String,
        elegidos: Vec<String>,
    }

    impl Render for Host {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let al_elegir = cx.entity();
            let al_abrir = cx.entity();
            div().size_full().p_4().child(
                Select::new("prueba")
                    .options(vec![SelectOption::new("a", "Uno"), SelectOption::new("b", "Dos")])
                    .selected(self.valor.clone())
                    .open(self.open)
                    .on_select(move |v, _w, cx| {
                        al_elegir.update(cx, |h, cx| {
                            h.valor = v.to_string();
                            h.elegidos.push(v.to_string());
                            cx.notify();
                        });
                    })
                    .on_open_change(move |abierto, _w, cx| {
                        al_abrir.update(cx, |h, cx| {
                            h.open = abierto;
                            cx.notify();
                        });
                    }),
            )
        }
    }

    fn clic(vcx: &mut VisualTestContext, selector: &'static str) {
        let b = vcx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("no se dibujó «{selector}»"));
        vcx.simulate_click(b.center(), Modifiers::default());
        vcx.run_until_parked();
    }

    fn abierto(vcx: &mut VisualTestContext, host: &Entity<Host>) -> bool {
        vcx.update(|_, cx| host.read(cx).open)
    }

    #[gpui::test]
    fn elegir_una_opcion_cierra_la_lista(cx: &mut TestAppContext) {
        let (host, vcx) = cx.add_window_view(|_, _| Host {
            open: false,
            valor: "a".into(),
            elegidos: Vec::new(),
        });
        vcx.run_until_parked();

        clic(vcx, "select-trigger");
        assert!(abierto(vcx, &host), "el clic en el selector abre la lista");
        clic(vcx, "select-opt-b");
        assert!(!abierto(vcx, &host), "elegir otra opción cierra la lista");
        assert_eq!(vcx.update(|_, cx| host.read(cx).valor.clone()), "b");

        // La que ya estaba elegida también la cierra.
        clic(vcx, "select-trigger");
        assert!(abierto(vcx, &host));
        clic(vcx, "select-opt-b");
        assert!(!abierto(vcx, &host), "elegir la opción que ya estaba cierra la lista");
        assert_eq!(vcx.update(|_, cx| host.read(cx).elegidos.clone()), ["b", "b"]);
    }
}
