//! Extra: pantallas táctiles (ver docs/TACTIL.md).
//!
//! gpui (parche en `vendor/gpui`, ver `gestures.rs`) ya convierte los toques en clics,
//! desplazamiento con inercia y clic derecho (mantener presionado). Acá está lo de la interfaz:
//!
//! - el **modo táctil** (Ajustes › Control › Pantalla táctil › «Interfaz táctil»: automático,
//!   siempre o nunca):
//!   con él, lo que se toca crece hasta [`MINIMO`] (ver [`alto`]) y los campos de texto piden
//!   el teclado en pantalla;
//! - [`zona`]: un área que se queda con los toques que empiezan sobre ella (todos los dedos,
//!   con sus movimientos), para los deslizadores, el panel táctil del mando y el mando en
//!   pantalla.
//!
//! El estado del modo vive en el hilo de la interfaz ([`anotar`] lo pone en cada cuadro): las
//! pruebas de gpui corren cada una en su hilo y no se pisan.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use chiaki_settings::settings::ModoTactil;
use gpui::{
    canvas, App, Bounds, Canvas, DispatchPhase, ElementId, FocusHandle, Hitbox, HitboxBehavior,
    Pixels, TouchEvent, TouchId, TouchPhase, Window,
};

/// Alto mínimo (px lógicos) de lo que se toca en modo táctil. 48 como Material Design (48 dp);
/// Apple pide 44 pt y Fluent 40 epx (los botones ya tienen 40).
pub const MINIMO: f32 = 48.0;

thread_local! {
    static ACTIVO: Cell<bool> = const { Cell::new(false) };
    /// El campo para el que se pidió el teclado en pantalla (se esconde cuando pierde el foco).
    static TECLADO_PARA: RefCell<Option<FocusHandle>> = const { RefCell::new(None) };
}

/// Una vez por cuadro (AppShell): si la interfaz va en modo táctil según el ajuste y lo último
/// que se usó (un dedo o el mouse).
pub fn anotar(window: &Window, modo: ModoTactil) {
    let activo = match modo {
        ModoTactil::Automatico => window.last_pointer_was_touch(),
        ModoTactil::Siempre => true,
        ModoTactil::Nunca => false,
    };
    ACTIVO.with(|a| a.set(activo));
    // El campo que pidió el teclado ya no tiene el foco: se esconde.
    let suelto = TECLADO_PARA.with(|t| {
        let mut t = t.borrow_mut();
        let suelto = t.as_ref().is_some_and(|fh| !fh.is_focused(window));
        if suelto {
            *t = None;
        }
        suelto
    });
    if suelto {
        window.dismiss_virtual_keyboard();
    }
}

/// ¿La interfaz va en modo táctil?
pub fn activo() -> bool {
    ACTIVO.with(Cell::get)
}

/// `base`, o [`MINIMO`] si es menos y la interfaz va en modo táctil.
pub fn alto(base: f32) -> f32 {
    if activo() {
        base.max(MINIMO)
    } else {
        base
    }
}

/// Pide el teclado en pantalla para el campo `campo` si la interfaz va en modo táctil (Windows
/// lo muestra solo si no hay un teclado conectado); se esconde cuando el campo pierde el foco.
/// Devuelve si lo pidió.
pub fn pedir_teclado(window: &Window, campo: &FocusHandle) -> bool {
    if !activo() {
        return false;
    }
    window.request_virtual_keyboard();
    TECLADO_PARA.with(|t| *t.borrow_mut() = Some(campo.clone()));
    true
}

/// Lo que recibe el que maneja una [`zona`]: el toque y los límites de la zona.
pub type AlTocar = dyn Fn(&TouchEvent, Bounds<Pixels>, &mut Window, &mut App) + 'static;

/// Los toques que tomó una zona (siguen siendo suyos aunque el dedo salga de ella).
#[derive(Default)]
struct Tomados(Vec<TouchId>);

/// Un área (darle tamaño y lugar, p. ej. `.absolute().inset_0()`) que se queda con los toques
/// que empiezan sobre ella, si no hay otra cosa tocable delante (los botones dibujados encima
/// conservan sus toques). Recibe el comienzo, los movimientos y el final de cada dedo tomado;
/// esos toques ya no se convierten en clics ni desplazan. El mouse no se entera.
pub fn zona(
    id: impl Into<ElementId>,
    window: &mut Window,
    cx: &mut App,
    al_tocar: impl Fn(&TouchEvent, Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> Canvas<Hitbox> {
    let tomados = window.use_keyed_state(id, cx, |_, _| Tomados::default());
    let al_tocar: Rc<AlTocar> = Rc::new(al_tocar);
    canvas(
        |bounds, window, _cx| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _cx| {
            window.on_mouse_event(move |ev: &TouchEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let mio = tomados.read(cx).0.contains(&ev.id);
                match ev.phase {
                    TouchPhase::Started => {
                        if mio || !hitbox.is_topmost(window) {
                            return;
                        }
                        tomados.update(cx, |t, _| t.0.push(ev.id));
                    }
                    TouchPhase::Moved => {
                        if !mio {
                            return;
                        }
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        if !mio {
                            return;
                        }
                        tomados.update(cx, |t, _| t.0.retain(|id| *id != ev.id));
                    }
                }
                window.prevent_default();
                cx.stop_propagation();
                al_tocar(ev, bounds, window, cx);
            });
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        div, point, px, Context, InteractiveElement as _, IntoElement, ParentElement as _,
        Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _, TestAppContext,
        VisualTestContext,
    };
    use std::cell::RefCell;
    use std::time::{Duration, Instant};

    /// Una vista de prueba: un botón, una lista larga que se desplaza, algo con clic derecho y
    /// una zona que toma los toques. Todo lo que pasa queda anotado.
    struct Banco {
        anotado: Rc<RefCell<Vec<String>>>,
        lista: ScrollHandle,
    }

    impl Render for Banco {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (a, b, c) = (self.anotado.clone(), self.anotado.clone(), self.anotado.clone());
            let zona_tocada = self.anotado.clone();
            div()
                .size_full()
                .relative()
                .child(
                    div()
                        .id("boton")
                        .absolute()
                        .left(px(10.0))
                        .top(px(10.0))
                        .w(px(100.0))
                        .h(px(48.0))
                        .on_click(move |ev, _, _| {
                            a.borrow_mut().push(format!("clic {}", ev.click_count()))
                        }),
                )
                .child(
                    div()
                        .id("menu")
                        .absolute()
                        .left(px(200.0))
                        .top(px(10.0))
                        .w(px(100.0))
                        .h(px(48.0))
                        .on_mouse_down(gpui::MouseButton::Right, move |_, _, _| {
                            b.borrow_mut().push("derecho".into())
                        }),
                )
                .child(
                    div()
                        .id("lista")
                        .absolute()
                        .left(px(10.0))
                        .top(px(100.0))
                        .w(px(300.0))
                        .h(px(200.0))
                        .overflow_y_scroll()
                        .track_scroll(&self.lista)
                        .children((0..100usize).map(|i| {
                            let c = c.clone();
                            div()
                                .id(("fila", i))
                                .h(px(40.0))
                                .on_click(move |_, _, _| c.borrow_mut().push(format!("fila {i}")))
                        })),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(400.0))
                        .top(px(100.0))
                        .w(px(200.0))
                        .h(px(200.0))
                        .child(
                            zona("zona", window, cx, move |ev, bounds, _, _| {
                                let x = f32::from(ev.position.x - bounds.origin.x);
                                zona_tocada
                                    .borrow_mut()
                                    .push(format!("zona {:?} {} {x}", ev.phase, ev.id.0));
                            })
                            .absolute()
                            .size_full(),
                        )
                        // Un botón encima de la zona conserva sus toques.
                        .child(div().id("encima").absolute().left_0().top_0().size(px(40.0)).on_click({
                            let a = self.anotado.clone();
                            move |_, _, _| a.borrow_mut().push("encima".into())
                        })),
                )
        }
    }

    fn banco(cx: &mut TestAppContext) -> (Rc<RefCell<Vec<String>>>, ScrollHandle, &mut VisualTestContext) {
        let anotado = Rc::new(RefCell::new(Vec::new()));
        let lista = ScrollHandle::new();
        let (a, l) = (anotado.clone(), lista.clone());
        let (_vista, vcx) = cx.add_window_view(move |_, _| Banco { anotado: a, lista: l });
        vcx.simulate_resize(gpui::size(px(800.0), px(600.0)));
        vcx.run_until_parked();
        (anotado, lista, vcx)
    }

    fn toque(vcx: &mut VisualTestContext, id: u64, fase: TouchPhase, x: f32, y: f32) {
        vcx.simulate_event(TouchEvent { id: TouchId(id), phase: fase, position: point(px(x), px(y)), time: None });
        vcx.run_until_parked();
    }

    /// Un toque con su hora (`ms` desde `t0`), para que la velocidad del deslizamiento no
    /// dependa de lo rápido que corra la prueba.
    fn toque_en(vcx: &mut VisualTestContext, t0: Instant, ms: u64, id: u64, fase: TouchPhase, x: f32, y: f32) {
        let time = Some(t0 + Duration::from_millis(ms));
        vcx.simulate_event(TouchEvent { id: TouchId(id), phase: fase, position: point(px(x), px(y)), time });
        vcx.run_until_parked();
    }

    fn tomar(anotado: &Rc<RefCell<Vec<String>>>) -> Vec<String> {
        std::mem::take(&mut *anotado.borrow_mut())
    }

    #[gpui::test]
    fn tocar_un_boton_es_un_clic_y_dos_toques_un_doble_clic(cx: &mut TestAppContext) {
        let (anotado, _, vcx) = banco(cx);
        toque(vcx, 1, TouchPhase::Started, 50.0, 30.0);
        toque(vcx, 1, TouchPhase::Ended, 52.0, 31.0);
        toque(vcx, 2, TouchPhase::Started, 55.0, 30.0);
        toque(vcx, 2, TouchPhase::Ended, 55.0, 30.0);
        assert_eq!(tomar(&anotado), ["clic 1", "clic 2"]);
        assert!(vcx.update(|window, _| window.last_pointer_was_touch()));
        // El mouse de verdad vuelve al modo mouse (moverlo sin moverse no cuenta).
        vcx.simulate_mouse_move(point(px(500.0), px(500.0)), None, gpui::Modifiers::default());
        vcx.simulate_mouse_move(point(px(520.0), px(500.0)), None, gpui::Modifiers::default());
        assert!(!vcx.update(|window, _| window.last_pointer_was_touch()));
    }

    #[gpui::test]
    fn deslizar_desplaza_la_lista_sin_tocar_las_filas(cx: &mut TestAppContext) {
        let (anotado, lista, vcx) = banco(cx);
        // El dedo se detiene antes de soltar: sin inercia, se desplaza lo que se movió.
        let t0 = Instant::now();
        toque_en(vcx, t0, 0, 1, TouchPhase::Started, 100.0, 280.0);
        for (i, y) in [270.0, 250.0, 220.0, 180.0].into_iter().enumerate() {
            toque_en(vcx, t0, 16 * (i as u64 + 1), 1, TouchPhase::Moved, 101.0, y);
        }
        toque_en(vcx, t0, 300, 1, TouchPhase::Ended, 101.0, 180.0);
        let desplazado = -f32::from(lista.offset().y);
        assert!((95.0..=105.0).contains(&desplazado), "se desplazó {desplazado}");
        assert!(tomar(&anotado).is_empty(), "deslizar no hace clic en las filas");
        // Deslizar de costado no desplaza una lista vertical.
        toque(vcx, 2, TouchPhase::Started, 100.0, 200.0);
        toque(vcx, 2, TouchPhase::Moved, 160.0, 202.0);
        toque(vcx, 2, TouchPhase::Ended, 160.0, 202.0);
        assert_eq!(-f32::from(lista.offset().y), desplazado);
    }

    #[gpui::test]
    fn mantener_presionado_es_clic_derecho(cx: &mut TestAppContext) {
        let (anotado, _, vcx) = banco(cx);
        toque(vcx, 1, TouchPhase::Started, 250.0, 30.0);
        vcx.executor().advance_clock(Duration::from_millis(700));
        vcx.run_until_parked();
        assert!(tomar(&anotado).is_empty(), "nada hasta soltar");
        toque(vcx, 1, TouchPhase::Ended, 250.0, 30.0);
        assert_eq!(tomar(&anotado), ["derecho"]);
        // Un toque corto sobre lo mismo no es clic derecho.
        toque(vcx, 2, TouchPhase::Started, 250.0, 30.0);
        vcx.executor().advance_clock(Duration::from_millis(100));
        toque(vcx, 2, TouchPhase::Ended, 250.0, 30.0);
        assert!(tomar(&anotado).is_empty());
    }

    #[gpui::test]
    fn una_zona_toma_todos_sus_dedos_pero_no_los_de_un_boton_encima(cx: &mut TestAppContext) {
        let (anotado, _, vcx) = banco(cx);
        // Dos dedos a la vez en la zona; el segundo sale de ella y sigue siendo suyo.
        toque(vcx, 1, TouchPhase::Started, 450.0, 250.0);
        toque(vcx, 2, TouchPhase::Started, 550.0, 250.0);
        toque(vcx, 2, TouchPhase::Moved, 700.0, 250.0);
        toque(vcx, 1, TouchPhase::Ended, 450.0, 250.0);
        toque(vcx, 2, TouchPhase::Ended, 700.0, 250.0);
        assert_eq!(
            tomar(&anotado),
            [
                "zona Started 1 50",
                "zona Started 2 150",
                "zona Moved 2 300",
                "zona Ended 1 50",
                "zona Ended 2 300",
            ]
        );
        // El botón dibujado encima recibe su toque como un clic.
        toque(vcx, 3, TouchPhase::Started, 410.0, 110.0);
        toque(vcx, 3, TouchPhase::Ended, 410.0, 110.0);
        assert_eq!(tomar(&anotado), ["encima"]);
    }

    #[gpui::test]
    fn el_modo_tactil_agranda_solo_si_corresponde(cx: &mut TestAppContext) {
        let (_, _, vcx) = banco(cx);
        vcx.update(|window, _| {
            anotar(window, ModoTactil::Automatico);
            assert!(!activo());
            assert_eq!(alto(40.0), 40.0);
            anotar(window, ModoTactil::Siempre);
            assert_eq!(alto(40.0), MINIMO);
            assert_eq!(alto(60.0), 60.0);
            anotar(window, ModoTactil::Nunca);
            assert_eq!(alto(40.0), 40.0);
        });
        toque(vcx, 1, TouchPhase::Started, 700.0, 500.0);
        toque(vcx, 1, TouchPhase::Ended, 700.0, 500.0);
        vcx.update(|window, cx| {
            anotar(window, ModoTactil::Automatico);
            assert!(activo());
            let campo = cx.focus_handle();
            campo.focus(window);
            assert!(pedir_teclado(window, &campo));
            assert_eq!(window.test_virtual_keyboard_visible(), Some(true));
            // Con el foco en el campo sigue a la vista; al salir se esconde.
            anotar(window, ModoTactil::Automatico);
            assert_eq!(window.test_virtual_keyboard_visible(), Some(true));
            window.blur();
            anotar(window, ModoTactil::Automatico);
            assert_eq!(window.test_virtual_keyboard_visible(), Some(false));
            anotar(window, ModoTactil::Nunca);
            campo.focus(window);
            assert!(!pedir_teclado(window, &campo));
            assert_eq!(window.test_virtual_keyboard_visible(), Some(false));
        });
    }
}
