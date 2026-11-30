//! Slider (SettingsRow-Control, ui-v2-spec §4).
//!
//! Kontrolliert: `value` gehört dem Parent, `on_change` liefert den neuen
//! Wert. Bedienung per Klick/Ziehen auf der Spur: die Track-Bounds werden
//! über ein `canvas()`-Element ermittelt (prepaint liefert Bounds), der
//! Wert aus der Maus-X-Position relativ dazu berechnet.
//!
//! Extra: arrastrar de verdad (antes solo valía el clic: `on_mouse_down` sin seguir al ratón),
//! y con [`Slider::campo`] un recuadro donde se escribe el número (Enter, Tab o salir aplica;
//! Esc cancela; ↑ ↓ suben o bajan un paso).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, prelude::FluentBuilder as _, px, App, AppContext as _, Bounds, Context, DragMoveEvent, ElementId,
    FocusHandle, IntoElement, InteractiveElement as _, ParentElement, Pixels, Render, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled, Window,
};

use crate::theme;

/// Extra: el aviso de cambio, compartido entre el ratón, el arrastre, las flechas y el campo.
type AlCambiar = Rc<dyn Fn(f64, &mut Window, &mut App) + 'static>;

/// Auf Steps runden + clampen (auch von Tests geprüft).
fn snap_value(value: f64, min: f64, max: f64, step: f64) -> f64 {
    let steps = ((value - min) / step).round();
    (min + steps * step).clamp(min, max)
}

/// Extra: el valor en la posición `x` de la pista (`origen` y `ancho` de la pista).
fn valor_en(x: f32, origen: f32, ancho: f32, min: f64, max: f64, step: f64) -> f64 {
    let rel = if ancho > 0.0 { ((x - origen) / ancho).clamp(0.0, 1.0) } else { 0.0 };
    snap_value(min + f64::from(rel) * (max - min), min, max, step)
}

/// Extra: lo escrito en el campo → el valor (acotado y redondeado al paso). `None` si no es un
/// número.
fn valor_escrito(texto: &str, min: f64, max: f64, step: f64) -> Option<f64> {
    let limpio: String = texto.chars().filter(|c| !c.is_whitespace() && *c != '%').collect();
    let n: f64 = limpio.replace(',', ".").parse().ok()?;
    n.is_finite().then(|| snap_value(n, min, max, step))
}

/// Extra: lo que se arrastra (el id del slider, para que solo se mueva ese).
struct Arrastre(ElementId);

/// Extra: el arrastre no dibuja nada bajo el ratón.
struct SinVista;

impl Render for SinVista {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Extra: el estado del campo (entre cuadros): lo que se está escribiendo y su foco.
struct Campo {
    borrador: Option<String>,
    foco: FocusHandle,
}

#[derive(gpui::IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    disabled: bool,
    focus: Option<FocusHandle>,
    on_change: Option<Box<dyn Fn(f64, &mut Window, &mut App) + 'static>>,
    /// Extra: el recuadro para escribir el número, con su unidad («%»…).
    campo: Option<SharedString>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, value: f64, min: f64, max: f64) -> Self {
        Self {
            id: id.into(),
            value,
            min,
            max,
            step: 1.0,
            disabled: false,
            focus: None,
            on_change: None,
            campo: None,
        }
    }

    pub fn step(mut self, step: f64) -> Self {
        self.step = step.max(0.0001);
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

    pub fn on_change(mut self, f: impl Fn(f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }

    /// Extra: muestra al lado un recuadro donde se escribe el valor, con `unidad` detrás.
    pub fn campo(mut self, unidad: impl Into<SharedString>) -> Self {
        self.campo = Some(unidad.into());
        self
    }

    fn fraction(&self) -> f32 {
        if self.max <= self.min {
            return 0.0;
        }
        let v = self.value.clamp(self.min, self.max);
        ((v - self.min) / (self.max - self.min)) as f32
    }
}

/// Extra: el número como se muestra (sin decimales si el paso es entero).
fn texto_valor(v: f64, step: f64) -> String {
    if step.fract() == 0.0 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let fraction = self.fraction();
        let track_w = 220.0_f32;
        let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
        let bounds_for_handler = Rc::clone(&bounds);
        let bounds_arrastre = Rc::clone(&bounds);
        let min = self.min;
        let max = self.max;
        let step = self.step;
        // Rc: lo comparten el ratón, el arrastre, las flechas y el campo.
        let on_change: Option<AlCambiar> = self.on_change.map(Rc::from);
        let on_change_teclas = on_change.clone();
        let on_change_arrastre = on_change.clone();
        let on_change_campo = on_change.clone();
        let valor = self.value;
        let con_foco_propio = self.focus.is_some();
        let disabled = self.disabled;
        let knob_px = (fraction * track_w).min(track_w - 12.0);
        // Extra: en modo táctil (`crate::tactil`), la pista de 48 de alto y el botón de 24.
        let knob = if crate::tactil::activo() { 24.0 } else { 16.0 };
        let on_change_toque = on_change.clone();
        let bounds_toque = Rc::clone(&bounds);
        let zona_toque = (!disabled).then(|| {
            crate::tactil::zona((self.id.clone(), "toque"), window, cx, move |ev, _, window, cx| {
                // Con el dedo se arrastra directo (sin esperar ni desplazar la página).
                if ev.phase == gpui::TouchPhase::Cancelled {
                    return;
                }
                let Some(b) = bounds_toque.get() else { return };
                let nuevo = valor_en(
                    f32::from(ev.position.x),
                    f32::from(b.origin.x),
                    f32::from(b.size.width),
                    min,
                    max,
                    step,
                );
                if nuevo != valor {
                    if let Some(cb) = on_change_toque.as_ref() {
                        cb(nuevo, window, cx);
                        window.refresh();
                    }
                }
            })
            .absolute()
            .inset_0()
        });
        let id_arrastre = self.id.clone();
        let selector_pista = format!("slider-pista-{}", self.id);
        let selector_campo = format!("slider-campo-{}", self.id);
        let campo = self.campo.clone().map(|unidad| {
            let estado = window.use_keyed_state((self.id.clone(), "campo"), cx, |_, cx| Campo {
                borrador: None,
                foco: cx.focus_handle(),
            });
            (unidad, estado)
        });

        let pista = div()
            .id(self.id)
            .relative()
            .flex()
            .items_center()
            .w(px(track_w + 16.0))
            .h(px(crate::tactil::alto(24.0)))
            .when_some(self.focus, |el, fh| {
                el.track_focus(&fh).focus(move |s| theme::con_foco(s, theme::accent()))
            })
            // Extra: con el teclado o el mando, ← y → mueven un paso.
            .when(!disabled && !con_foco_propio, |el| {
                el.tab_index(0)
                    .rounded(px(theme::RADIUS_SM))
                    .focus(move |s| theme::con_foco(s, theme::accent()))
                    .on_key_down(move |ev: &gpui::KeyDownEvent, window, cx| {
                        let paso = match ev.keystroke.key.as_str() {
                            "left" => -step,
                            "right" => step,
                            _ => return,
                        };
                        cx.stop_propagation();
                        let nuevo = snap_value(valor + paso, min, max, step);
                        if nuevo != valor {
                            if let Some(cb) = on_change_teclas.as_ref() {
                                cb(nuevo, window, cx);
                                window.refresh();
                            }
                        }
                    })
            })
            // Extra: arrastrar. gpui empieza el arrastre al mover con el botón apretado y manda
            // cada movimiento (aunque el ratón salga de la pista) hasta soltarlo.
            .when(!disabled, |el| {
                let id = id_arrastre.clone();
                el.on_drag(Arrastre(id_arrastre), |_, _, _, cx| cx.new(|_| SinVista))
                    .on_drag_move(move |ev: &DragMoveEvent<Arrastre>, window, cx| {
                        if ev.drag(cx).0 != id {
                            return;
                        }
                        let Some(b) = bounds_arrastre.get() else { return };
                        let nuevo = valor_en(
                            f32::from(ev.event.position.x),
                            f32::from(b.origin.x),
                            f32::from(b.size.width),
                            min,
                            max,
                            step,
                        );
                        if nuevo != valor {
                            if let Some(cb) = on_change_arrastre.as_ref() {
                                cb(nuevo, window, cx);
                                window.refresh();
                            }
                        }
                    })
            })
            .child(
                div()
                    .debug_selector(move || selector_pista)
                    .relative()
                    .w(px(track_w))
                    .h(px(6.0))
                    .rounded_full()
                    .bg(theme::surface2())
                    .border_1()
                    .border_color(theme::hairline())
                    .when(!disabled, |el| {
                        el.cursor_pointer()
                            .on_mouse_down(gpui::MouseButton::Left, move |event, window, cx| {
                                if let Some(bounds) = bounds_for_handler.get() {
                                    let value = valor_en(
                                        f32::from(event.position.x),
                                        f32::from(bounds.origin.x),
                                        f32::from(bounds.size.width),
                                        min,
                                        max,
                                        step,
                                    );
                                    if let Some(cb) = on_change.as_ref() {
                                        cb(value, window, cx);
                                    }
                                }
                            })
                    })
                    // Track-Bounds über canvas bestimmen (prepaint).
                    .child(canvas(
                        {
                            let bounds = Rc::clone(&bounds);
                            move |b: Bounds<Pixels>, _window, _cx| {
                                bounds.set(Some(b));
                            }
                        },
                        |_bounds, _state: (), _window, _cx| {},
                    ))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .h_full()
                            .w(px(fraction * track_w))
                            .rounded_full()
                            .bg(if disabled { theme::text_disabled() } else { theme::accent() }),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(knob_px - (knob - 16.0) / 2.0))
                            .top(px(-(knob - 6.0) / 2.0))
                            .size(px(knob))
                            .rounded_full()
                            .bg(if disabled { theme::text_disabled() } else { gpui::white() })
                            .border_2()
                            .border_color(if disabled { theme::surface() } else { theme::accent() }),
                    ),
            )
            // Extra: encima de todo, la zona que toma los toques (`crate::tactil::zona`).
            .children(zona_toque);

        let Some((unidad, estado)) = campo else {
            return pista.into_any_element();
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(pista)
            .child(
                campo_numero(estado, unidad, valor, min, max, step, disabled, on_change_campo, window, cx)
                    .debug_selector(move || selector_campo),
            )
            .into_any_element()
    }
}

/// Extra: el recuadro de [`Slider::campo`].
#[allow(clippy::too_many_arguments)]
fn campo_numero(
    estado: gpui::Entity<Campo>,
    unidad: SharedString,
    valor: f64,
    min: f64,
    max: f64,
    step: f64,
    disabled: bool,
    on_change: Option<AlCambiar>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Stateful<gpui::Div> {
    let (borrador, foco) = {
        let e = estado.read(cx);
        (e.borrador.clone(), e.foco.clone())
    };
    let enfocado = foco.is_focused(window);
    // Salió del campo con algo escrito: se aplica (como Enter), después de dibujar.
    if !enfocado && borrador.is_some() {
        let (estado, on_change) = (estado.clone(), on_change.clone());
        window.defer(cx, move |window, cx| {
            aplicar_borrador(&estado, min, max, step, on_change.as_ref(), window, cx);
        });
    }
    // Editando sin nada escrito todavía: el valor de antes, en gris.
    let escribiendo = matches!(&borrador, Some(b) if enfocado && !b.is_empty());
    let texto = match &borrador {
        Some(b) if escribiendo => b.clone(),
        _ => texto_valor(valor, step),
    };
    let en_gris = disabled || (enfocado && borrador.is_some() && !escribiendo);
    let id_caja = ElementId::from(("campo-slider", estado.entity_id()));
    let estado_teclas = estado.clone();
    let estado_clic = estado.clone();
    let foco_clic = foco.clone();
    div()
        .id(id_caja)
        .flex()
        .items_center()
        .justify_end()
        .gap_1()
        .w(px(72.0))
        .h(px(32.0))
        .px(px(theme::SP_2))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::surface())
        .border_1()
        .border_color(if enfocado { theme::accent() } else { theme::outline() })
        .text_size(px(theme::SIZE_BODY))
        .text_color(if en_gris { theme::text_disabled() } else { theme::text_primary() })
        .when(!disabled, |el| {
            el.track_focus(&foco)
                .tab_index(0)
                .cursor_text()
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    window.focus(&foco_clic);
                    // Al entrar se escribe desde cero (el valor de antes se ve hasta escribir).
                    estado_clic.update(cx, |e, cx| {
                        e.borrador = Some(String::new());
                        cx.notify();
                    });
                })
                .on_key_down(move |ev: &gpui::KeyDownEvent, window, cx| {
                    let tecla = ev.keystroke.key.as_str();
                    let caracter = ev.keystroke.key_char.as_deref().unwrap_or(tecla);
                    match tecla {
                        "enter" | "tab" => {
                            aplicar_borrador(&estado_teclas, min, max, step, on_change.as_ref(), window, cx);
                            // Tab sigue al próximo control; Enter se queda.
                            if tecla == "enter" {
                                cx.stop_propagation();
                            }
                            return;
                        }
                        "escape" => {
                            estado_teclas.update(cx, |e, cx| {
                                e.borrador = None;
                                cx.notify();
                            });
                        }
                        "up" | "down" => {
                            let paso = if tecla == "up" { step } else { -step };
                            let nuevo = snap_value(valor + paso, min, max, step);
                            estado_teclas.update(cx, |e, cx| {
                                e.borrador = None;
                                cx.notify();
                            });
                            if nuevo != valor {
                                if let Some(cb) = on_change.as_ref() {
                                    cb(nuevo, window, cx);
                                }
                            }
                        }
                        "backspace" => {
                            estado_teclas.update(cx, |e, cx| {
                                let b = e.borrador.get_or_insert_with(String::new);
                                b.pop();
                                cx.notify();
                            });
                        }
                        _ if caracter.chars().count() == 1
                            && caracter.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') =>
                        {
                            estado_teclas.update(cx, |e, cx| {
                                let b = e.borrador.get_or_insert_with(String::new);
                                if b.chars().count() < 6 {
                                    b.push_str(caracter);
                                }
                                cx.notify();
                            });
                        }
                        _ => return,
                    }
                    cx.stop_propagation();
                    window.refresh();
                })
        })
        .child(div().child(texto))
        .child(div().text_color(theme::text_secondary()).child(unidad))
}

/// Extra: aplica lo escrito en el campo (si es un número) y deja de editar.
fn aplicar_borrador(
    estado: &gpui::Entity<Campo>,
    min: f64,
    max: f64,
    step: f64,
    on_change: Option<&AlCambiar>,
    window: &mut Window,
    cx: &mut App,
) {
    let borrador = estado.update(cx, |e, cx| {
        cx.notify();
        e.borrador.take()
    });
    if let Some(v) = borrador.as_deref().and_then(|b| valor_escrito(b, min, max, step)) {
        if let Some(cb) = on_change {
            cb(v, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{snap_value, texto_valor, valor_en, valor_escrito, Slider};
    use gpui::{
        div, point, px, Context, Entity, IntoElement, Modifiers, MouseButton, ParentElement as _, Render,
        Styled as _, TestAppContext, VisualTestContext, Window,
    };

    struct Host {
        valor: f64,
        cambios: usize,
    }

    impl Render for Host {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let yo = cx.entity();
            div().size_full().p_4().child(Slider::new("prueba", self.valor, 0.0, 100.0).campo("%").on_change(
                move |v, _w, cx| {
                    yo.update(cx, |h, cx| {
                        h.valor = v;
                        h.cambios += 1;
                        cx.notify();
                    });
                },
            ))
        }
    }

    fn valor(vcx: &mut VisualTestContext, host: &Entity<Host>) -> f64 {
        vcx.update(|_, cx| host.read(cx).valor)
    }

    #[gpui::test]
    fn arrastrar_mueve_el_valor_y_sigue_fuera_de_la_pista(cx: &mut TestAppContext) {
        let (host, vcx) = cx.add_window_view(|_, _| Host { valor: 10.0, cambios: 0 });
        vcx.run_until_parked();
        let pista = vcx.debug_bounds("slider-pista-prueba").expect("no se dibujó la pista");
        let y = pista.center().y;
        let x = |f: f32| pista.origin.x + pista.size.width * f;
        let nada = Modifiers::default();

        vcx.simulate_mouse_down(point(x(0.25), y), MouseButton::Left, nada);
        vcx.run_until_parked();
        assert_eq!(valor(vcx, &host), 25.0, "el clic pone el valor");
        for f in [0.3, 0.5, 0.75] {
            vcx.simulate_mouse_move(point(x(f), y), MouseButton::Left, nada);
            vcx.run_until_parked();
        }
        assert_eq!(valor(vcx, &host), 75.0, "arrastrar sigue al ratón");
        // Fuera de la pista (más allá del final) se queda en el máximo.
        vcx.simulate_mouse_move(point(x(1.8), y + px(40.0)), MouseButton::Left, nada);
        vcx.run_until_parked();
        assert_eq!(valor(vcx, &host), 100.0);
        vcx.simulate_mouse_up(point(x(1.8), y + px(40.0)), MouseButton::Left, nada);
        vcx.run_until_parked();
        // Soltado, mover el ratón ya no cambia nada.
        let antes = vcx.update(|_, cx| host.read(cx).cambios);
        vcx.simulate_mouse_move(point(x(0.1), y), None, nada);
        vcx.run_until_parked();
        assert_eq!(valor(vcx, &host), 100.0);
        assert_eq!(vcx.update(|_, cx| host.read(cx).cambios), antes);
    }

    #[gpui::test]
    fn escribir_el_porcentaje(cx: &mut TestAppContext) {
        let (host, vcx) = cx.add_window_view(|_, _| Host { valor: 10.0, cambios: 0 });
        vcx.run_until_parked();
        let campo = vcx.debug_bounds("slider-campo-prueba").expect("no se dibujó el campo");
        vcx.simulate_click(campo.center(), Modifiers::default());
        vcx.run_until_parked();
        vcx.simulate_keystrokes("3 7 enter");
        assert_eq!(valor(vcx, &host), 37.0, "Enter aplica lo escrito");
        // Más de 100 se queda en 100; Esc cancela; ↑ sube uno.
        vcx.simulate_click(campo.center(), Modifiers::default());
        vcx.simulate_keystrokes("2 5 0 enter");
        assert_eq!(valor(vcx, &host), 100.0);
        vcx.simulate_click(campo.center(), Modifiers::default());
        vcx.simulate_keystrokes("5 escape");
        assert_eq!(valor(vcx, &host), 100.0, "Esc no cambia nada");
        vcx.simulate_keystrokes("down down");
        assert_eq!(valor(vcx, &host), 98.0);
    }

    #[test]
    fn snap_rundet_auf_steps_und_clamped() {
        assert_eq!(snap_value(12.4, 0.0, 50.0, 1.0), 12.0);
        assert_eq!(snap_value(12.6, 0.0, 50.0, 1.0), 13.0);
        assert_eq!(snap_value(200.0, 0.0, 50.0, 5.0), 50.0);
        assert_eq!(snap_value(-10.0, 5.0, 50.0, 5.0), 5.0);
        assert_eq!(snap_value(7.0, 5.0, 50.0, 2.5), 7.5);
    }

    #[test]
    fn arrastrar_fuera_de_la_pista_se_queda_en_los_bordes() {
        assert_eq!(valor_en(100.0, 100.0, 200.0, 0.0, 100.0, 1.0), 0.0);
        assert_eq!(valor_en(200.0, 100.0, 200.0, 0.0, 100.0, 1.0), 50.0);
        assert_eq!(valor_en(50.0, 100.0, 200.0, 0.0, 100.0, 1.0), 0.0);
        assert_eq!(valor_en(900.0, 100.0, 200.0, 0.0, 100.0, 1.0), 100.0);
        assert_eq!(valor_en(150.0, 100.0, 0.0, 0.0, 100.0, 1.0), 0.0);
    }

    #[test]
    fn lo_escrito_se_acota_y_redondea() {
        assert_eq!(valor_escrito("25", 0.0, 100.0, 1.0), Some(25.0));
        assert_eq!(valor_escrito(" 7 %", 0.0, 100.0, 1.0), Some(7.0));
        assert_eq!(valor_escrito("250", 0.0, 100.0, 1.0), Some(100.0));
        assert_eq!(valor_escrito("12,6", 0.0, 100.0, 1.0), Some(13.0));
        assert_eq!(valor_escrito("", 0.0, 100.0, 1.0), None);
        assert_eq!(valor_escrito("abc", 0.0, 100.0, 1.0), None);
        assert_eq!(texto_valor(25.0, 1.0), "25");
        assert_eq!(texto_valor(1.5, 0.5), "1.5");
    }
}
