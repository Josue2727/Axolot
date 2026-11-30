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

/// Extra: la opción vecina de `actual` (`paso` = −1 o +1), sin dar la vuelta. `None` si no hay
/// otra en esa dirección.
pub(crate) fn vecina(valores: &[SharedString], actual: Option<&str>, paso: i32) -> Option<SharedString> {
    let i = actual.and_then(|a| valores.iter().position(|v| AsRef::<str>::as_ref(v) == a));
    let j = match (i, paso) {
        (None, _) => 0,
        (Some(i), p) if p < 0 => i.checked_sub(1)?,
        (Some(i), _) => i + 1,
    };
    valores.get(j).filter(|v| Some(AsRef::<str>::as_ref(*v)) != actual).cloned()
}

/// Extra: dónde quedó el selector en el último cuadro. Sirve para no cerrar la lista con el clic
/// que cae en el selector (lo cierra el selector; si no, al soltar la volvía a abrir) y para
/// abrirla hacia arriba cuando abajo no cabe (antes se corría hasta caber y lo tapaba).
#[derive(Default)]
struct Lugar {
    selector: Option<gpui::Bounds<gpui::Pixels>>,
}

/// Alto aproximado de cada opción, para saber si la lista cabe abajo.
const ALTO_OPCION: f32 = 37.0;
/// Lo más alta que se hace la lista (después, con barra).
const ALTO_MAXIMO: f32 = 320.0;
/// Entre el selector y la lista, y entre la lista y el borde de la ventana.
const SEPARACION: f32 = 4.0;
const MARGEN: f32 = 8.0;

/// Hacia dónde abre la lista y su alto máximo: abajo, salvo que no quepa y arriba haya más
/// lugar; nunca más alta que el espacio de ese lado (así no tapa el selector).
fn hacia_donde(selector: Option<gpui::Bounds<gpui::Pixels>>, alto_ventana: f32, opciones: usize) -> (bool, f32) {
    let Some(b) = selector else {
        return (false, ALTO_MAXIMO);
    };
    let alto_lista = (opciones as f32 * ALTO_OPCION + 2.0 * SEPARACION + 2.0).min(ALTO_MAXIMO);
    let abajo = alto_ventana - f32::from(b.bottom()) - SEPARACION - MARGEN;
    let encima = f32::from(b.top()) - SEPARACION - MARGEN;
    let arriba = alto_lista > abajo && encima > abajo;
    let espacio = if arriba { encima } else { abajo };
    (arriba, espacio.clamp(ALTO_OPCION * 2.0, ALTO_MAXIMO))
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lugar = window.use_keyed_state(
            ElementId::Name(format!("{}-lugar", self.id).into()),
            cx,
            |_, _| Lugar::default(),
        );
        let (arriba, alto_lista) = hacia_donde(
            lugar.read(cx).selector,
            f32::from(window.viewport_size().height),
            self.options.len(),
        );
        let label = self.label_of();
        let width = self.width_px;
        let open = self.open && !self.disabled;
        let on_open_change = self.on_open_change;
        let on_open_change_trigger = on_open_change.clone();
        let on_open_change_teclas = on_open_change.clone();
        let on_select = self.on_select;
        let on_select_teclas = on_select.clone();
        let valores: Vec<SharedString> = self.options.iter().map(|o| o.value.clone()).collect();
        let elegido_teclas = self.selected.clone();
        let con_foco_propio = self.focus.is_some();
        let options = self.options;
        let selector_trigger = format!("select-trigger-{}", self.id);

        let lugar_anotar = lugar.clone();
        div()
            .on_children_prepainted(move |hijos, _window, cx| {
                if let Some(b) = hijos.first().copied() {
                    lugar_anotar.update(cx, |l, _| l.selector = Some(b));
                }
            })
            .id(self.id)
            .relative()
            .when_some(self.focus, |el, fh| {
                el.track_focus(&fh).focus(move |s| theme::con_foco(s, theme::accent()))
            })
            .child(
                // Trigger
                div()
                    .id("trigger")
                    .debug_selector(move || selector_trigger)
                    .flex()
                    .items_center()
                    .justify_between()
                    .w(px(width))
                    .gap_2()
                    // Extra: como en la maqueta: 38 px de alto, esquinas de 10, el borde de los
                    // botones y la letra en seminegrita.
                    .px(px(14.0))
                    // Extra: 48 en modo táctil (`crate::tactil`).
                    .h(px(crate::tactil::alto(38.0)))
                    .rounded(px(theme::RADIUS_MD))
                    .bg(theme::surface2())
                    .border_1()
                    .border_color(if open { theme::accent() } else { theme::outline() })
                    .font_weight(gpui::FontWeight(theme::WEIGHT_TITLE))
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
                    // Extra: con el teclado o el mando. Enter abre y cierra la lista; ← y →
                    // cambian de opción sin abrirla (↑ y ↓ también, con la lista abierta);
                    // Esc la cierra.
                    .when(!self.disabled && !con_foco_propio, |el| {
                        el.tab_index(0)
                            .focus(move |s| theme::con_foco(s, theme::accent()))
                            .on_key_down(move |ev: &gpui::KeyDownEvent, window, cx| {
                                let paso = match ev.keystroke.key.as_str() {
                                    "left" => -1,
                                    "right" => 1,
                                    "up" if open => -1,
                                    "down" if open => 1,
                                    "escape" if open => {
                                        if let Some(cb) = on_open_change_teclas.as_ref() {
                                            cb(false, window, cx);
                                        }
                                        cx.stop_propagation();
                                        return;
                                    }
                                    _ => return,
                                };
                                cx.stop_propagation();
                                let actual = elegido_teclas.as_ref().map(AsRef::<str>::as_ref);
                                if let (Some(v), Some(cb)) =
                                    (vecina(&valores, actual, paso), on_select_teclas.as_ref())
                                {
                                    cb(&v, window, cx);
                                    window.refresh();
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
            // después) y anclada a la ventana (la página con scroll ya no la corta). Abre hacia
            // abajo o, si no cabe, hacia arriba (ver `hacia_donde`). Un clic fuera la cierra; el
            // del selector, no (lo maneja el selector).
            .when(open, |el| {
                let on_close = on_open_change.clone();
                let lugar_fuera = lugar.clone();
                let (envoltura, ancla) = if arriba {
                    (
                        div().absolute().top_0().left_0(),
                        anchored()
                            .anchor(gpui::Corner::BottomLeft)
                            .offset(gpui::point(px(0.0), px(-SEPARACION))),
                    )
                } else {
                    (div().absolute().top_full().left_0().mt(px(SEPARACION)), anchored())
                };
                el.child(envoltura.child(deferred(
                    ancla.snap_to_window_with_margin(px(MARGEN)).child(
                    div()
                        .id("select-popup")
                        .debug_selector(|| "select-popup".into())
                        .occlude()
                        .on_mouse_down_out(move |_, window, cx| {
                            let en_el_selector = lugar_fuera
                                .read(cx)
                                .selector
                                .is_some_and(|b| b.contains(&window.mouse_position()));
                            if en_el_selector {
                                return;
                            }
                            if let Some(cb) = on_close.as_ref() {
                                cb(false, window, cx);
                            }
                        })
                        .w(px(width))
                        .max_h(px(alto_lista))
                        .overflow_y_scroll()
                        .rounded(px(theme::RADIUS_MD))
                        .bg(theme::surface())
                        .border_1()
                        .border_color(theme::outline())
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
                                // Extra: opciones de 48 en modo táctil (`crate::tactil`).
                                .when(crate::tactil::activo(), |el| {
                                    el.min_h(px(crate::tactil::MINIMO))
                                })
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
                                // (Para las pruebas: la opción por su lugar en la lista.)
                                .child(
                                    div()
                                        .debug_selector(move || format!("select-opt-n{i}"))
                                        .child(opt.label.clone()),
                                )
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

    #[test]
    fn opcion_vecina_sin_dar_la_vuelta() {
        let v: Vec<SharedString> = ["a", "b", "c"].into_iter().map(SharedString::from).collect();
        assert_eq!(vecina(&v, Some("b"), 1).map(|s| s.to_string()).as_deref(), Some("c"));
        assert_eq!(vecina(&v, Some("b"), -1).map(|s| s.to_string()).as_deref(), Some("a"));
        assert_eq!(vecina(&v, Some("c"), 1), None);
        assert_eq!(vecina(&v, Some("a"), -1), None);
        // Sin valor elegido (o uno que ya no está), la primera.
        assert_eq!(vecina(&v, None, 1).map(|s| s.to_string()).as_deref(), Some("a"));
        assert_eq!(vecina(&v, Some("x"), -1).map(|s| s.to_string()).as_deref(), Some("a"));
        assert_eq!(vecina(&[], Some("a"), 1), None);
    }

    #[gpui::test]
    fn elegir_una_opcion_cierra_la_lista(cx: &mut TestAppContext) {
        let (host, vcx) = cx.add_window_view(|_, _| Host {
            open: false,
            valor: "a".into(),
            elegidos: Vec::new(),
        });
        vcx.run_until_parked();

        clic(vcx, "select-trigger-prueba");
        assert!(abierto(vcx, &host), "el clic en el selector abre la lista");
        clic(vcx, "select-opt-b");
        assert!(!abierto(vcx, &host), "elegir otra opción cierra la lista");
        assert_eq!(vcx.update(|_, cx| host.read(cx).valor.clone()), "b");

        // La que ya estaba elegida también la cierra.
        clic(vcx, "select-trigger-prueba");
        assert!(abierto(vcx, &host));
        clic(vcx, "select-opt-b");
        assert!(!abierto(vcx, &host), "elegir la opción que ya estaba cierra la lista");
        assert_eq!(vcx.update(|_, cx| host.read(cx).elegidos.clone()), ["b", "b"]);
    }

    #[gpui::test]
    fn otro_clic_en_el_selector_cierra_la_lista(cx: &mut TestAppContext) {
        let (host, vcx) = cx.add_window_view(|_, _| Host {
            open: false,
            valor: "a".into(),
            elegidos: Vec::new(),
        });
        vcx.run_until_parked();
        clic(vcx, "select-trigger-prueba");
        assert!(abierto(vcx, &host));
        // Antes, al presionar la cerraba el «clic fuera» y al soltar el selector la abría otra vez.
        clic(vcx, "select-trigger-prueba");
        assert!(!abierto(vcx, &host), "otro clic en el selector la cierra");
        assert!(vcx.update(|_, cx| host.read(cx).elegidos.is_empty()));
    }

    #[test]
    fn la_lista_abre_hacia_donde_cabe_sin_tapar_el_selector() {
        let selector = |y: f32| {
            Some(gpui::Bounds::new(
                gpui::point(px(100.0), px(y)),
                gpui::size(px(220.0), px(38.0)),
            ))
        };
        // Arriba de la ventana: abajo, con el alto de siempre.
        assert_eq!(hacia_donde(selector(100.0), 800.0, 4), (false, ALTO_MAXIMO));
        // Abajo de todo: arriba, y nunca más alta que el lugar que hay.
        let (arriba, alto) = hacia_donde(selector(740.0), 800.0, 20);
        assert!(arriba);
        assert!(alto <= 740.0 - SEPARACION - MARGEN);
        // Pocas opciones que caben abajo: abajo, aunque arriba haya más lugar.
        assert!(!hacia_donde(selector(600.0), 800.0, 3).0);
        // Una ventana muy baja: del lado con más lugar, con al menos dos opciones.
        let (_, alto) = hacia_donde(selector(40.0), 120.0, 10);
        assert!(alto >= ALTO_OPCION * 2.0);
        // Sin saber dónde está (el primer cuadro): abajo.
        assert_eq!(hacia_donde(None, 800.0, 10), (false, ALTO_MAXIMO));
    }
}
