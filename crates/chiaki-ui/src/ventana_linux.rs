// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! Barra de título propia para los escritorios de Wayland que no la ponen.
//!
//! En Wayland cada compositor decide quién dibuja el marco de la ventana. KDE, sway y casi
//! todos los demás lo dibujan ellos (xdg-decoration, «del servidor»); GNOME no: espera que lo
//! haga la app. gpui 0.2.2 avisa con [`Decorations::Client`] y no dibuja nada, así que sin esta
//! barra la ventana de Axolot en GNOME no se podía mover, maximizar ni cerrar con el ratón.
//!
//! En Windows, en X11 y con marco del servidor [`con_barra`] devuelve la interfaz tal cual.

use gpui::{
    div, prelude::*, px, AnyElement, Context, CursorStyle, Decorations, MouseButton, ResizeEdge,
    Window,
};

use crate::app::{AppShell, Route};
use crate::{icons, theme};

/// Alto de la barra de título.
const ALTO: f32 = 32.0;
/// Grosor de la franja invisible del borde con la que se cambia el tamaño.
const BORDE: f32 = 5.0;

/// Envuelve la interfaz con la barra de título y los bordes para cambiar el tamaño cuando el
/// escritorio pide que el marco lo dibuje la app. A pantalla completa no hay marco.
pub(crate) fn con_barra(
    raiz: impl IntoElement,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let cliente = matches!(window.window_decorations(), Decorations::Client { .. });
    if cfg!(windows) || !cliente || window.is_fullscreen() {
        return raiz.into_any_element();
    }
    let maximizada = window.is_maximized();

    let boton = |id: &'static str, dibujo: AnyElement| {
        div()
            .id(id)
            .w(px(44.0))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(theme::surface2()))
            .child(dibujo)
    };
    let barra = div()
        .id("barra-titulo")
        .h(px(ALTO))
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .bg(theme::bg())
        .border_b_1()
        .border_color(theme::outline())
        .child(
            // Zona de arrastre: mover, doble clic para maximizar y el menú de la ventana.
            div()
                .id("barra-arrastre")
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .px(px(theme::SP_3))
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::text_secondary())
                .child("Axolot")
                .on_mouse_down(MouseButton::Left, |ev, window, _cx| {
                    if ev.click_count >= 2 {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                })
                .on_mouse_down(MouseButton::Right, |ev, window, _cx| {
                    window.show_window_menu(ev.position);
                }),
        )
        .child(
            boton(
                "barra-minimizar",
                div()
                    .w(px(10.0))
                    .h(px(1.5))
                    .bg(theme::text_secondary())
                    .into_any_element(),
            )
            .on_click(|_ev, window, _cx| window.minimize_window()),
        )
        .child(
            boton(
                "barra-maximizar",
                icons::icon(icons::paths::MAXIMIZE, 13.0, theme::text_secondary())
                    .into_any_element(),
            )
            .on_click(|_ev, window, _cx| window.zoom_window()),
        )
        .child(
            boton(
                "barra-cerrar",
                icons::icon(icons::paths::CLOSE, 14.0, theme::text_secondary()).into_any_element(),
            )
            .on_click(cx.listener(|shell, _ev, window, cx| cerrar(shell, window, cx))),
        );

    let mut marco = div()
        .id("marco-ventana")
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(theme::bg())
        .child(barra)
        .child(div().flex_1().min_h_0().w_full().child(raiz));
    if !maximizada {
        marco = marco.children(bordes());
    }
    marco.into_any_element()
}

/// Lo mismo que hace la X del escritorio (ver `on_window_should_close` en `lib.rs`): en pleno
/// stream lo corta y vuelve a Inicio; fuera del stream apaga el backend y cierra la ventana.
fn cerrar(shell: &mut AppShell, window: &mut Window, cx: &mut Context<AppShell>) {
    if matches!(shell.route, Route::Stream(_)) {
        shell.navigate(Route::Home, cx);
        return;
    }
    crate::plus::al_salir();
    shell
        .backend
        .shutdown_bounded(std::time::Duration::from_secs(4));
    window.remove_window();
}

/// Franjas invisibles en los cuatro bordes y las cuatro esquinas para cambiar el tamaño.
fn bordes() -> Vec<AnyElement> {
    let franja = |id: &'static str, borde: ResizeEdge, cursor: CursorStyle| {
        div().id(id).absolute().cursor(cursor).on_mouse_down(
            MouseButton::Left,
            move |_ev, window, _cx| {
                window.start_window_resize(borde);
            },
        )
    };
    let b = px(BORDE);
    let esquina = px(BORDE * 2.0);
    vec![
        franja("borde-arriba", ResizeEdge::Top, CursorStyle::ResizeUpDown)
            .top_0()
            .left_0()
            .right_0()
            .h(b)
            .into_any_element(),
        franja("borde-abajo", ResizeEdge::Bottom, CursorStyle::ResizeUpDown)
            .bottom_0()
            .left_0()
            .right_0()
            .h(b)
            .into_any_element(),
        franja(
            "borde-izquierda",
            ResizeEdge::Left,
            CursorStyle::ResizeLeftRight,
        )
        .top_0()
        .bottom_0()
        .left_0()
        .w(b)
        .into_any_element(),
        franja(
            "borde-derecha",
            ResizeEdge::Right,
            CursorStyle::ResizeLeftRight,
        )
        .top_0()
        .bottom_0()
        .right_0()
        .w(b)
        .into_any_element(),
        franja(
            "esquina-arriba-izquierda",
            ResizeEdge::TopLeft,
            CursorStyle::ResizeUpLeftDownRight,
        )
        .top_0()
        .left_0()
        .size(esquina)
        .into_any_element(),
        franja(
            "esquina-arriba-derecha",
            ResizeEdge::TopRight,
            CursorStyle::ResizeUpRightDownLeft,
        )
        .top_0()
        .right_0()
        .size(esquina)
        .into_any_element(),
        franja(
            "esquina-abajo-izquierda",
            ResizeEdge::BottomLeft,
            CursorStyle::ResizeUpRightDownLeft,
        )
        .bottom_0()
        .left_0()
        .size(esquina)
        .into_any_element(),
        franja(
            "esquina-abajo-derecha",
            ResizeEdge::BottomRight,
            CursorStyle::ResizeUpLeftDownRight,
        )
        .bottom_0()
        .right_0()
        .size(esquina)
        .into_any_element(),
    ]
}

/// Qué marco pedir al abrir la ventana. gpui 0.2.2 pide marco del servidor y, si el compositor
/// no sabe ponerlo (GNOME), se queda creyendo que lo tiene: la ventana sale sin marco y
/// [`con_barra`] no se entera. Por eso en GNOME sobre Wayland se pide el del cliente desde el
/// principio. En los demás escritorios (y en X11, donde lo pone el gestor de ventanas) no se
/// pide nada y queda el del escritorio.
pub(crate) fn marco_pedido() -> Option<gpui::WindowDecorations> {
    if cfg!(windows) {
        return None;
    }
    let escritorio = std::env::var("XDG_CURRENT_DESKTOP").ok();
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    pide_marco_propio(escritorio.as_deref(), wayland).then_some(gpui::WindowDecorations::Client)
}

/// GNOME (también «ubuntu:GNOME» o «GNOME-Classic:GNOME») en una sesión de Wayland.
fn pide_marco_propio(escritorio: Option<&str>, wayland: bool) -> bool {
    wayland
        && escritorio.is_some_and(|e| {
            e.split(':')
                .any(|parte| parte.to_ascii_lowercase().starts_with("gnome"))
        })
}

#[cfg(test)]
mod pruebas {
    use super::pide_marco_propio;

    #[test]
    fn solo_gnome_en_wayland_pide_marco_propio() {
        assert!(pide_marco_propio(Some("GNOME"), true));
        assert!(pide_marco_propio(Some("ubuntu:GNOME"), true));
        assert!(pide_marco_propio(Some("GNOME-Classic:GNOME"), true));
        // En X11 el marco lo pone el gestor de ventanas.
        assert!(!pide_marco_propio(Some("GNOME"), false));
        // KDE, sway y compañía ponen el suyo.
        assert!(!pide_marco_propio(Some("KDE"), true));
        assert!(!pide_marco_propio(Some("sway"), true));
        assert!(!pide_marco_propio(None, true));
    }
}
