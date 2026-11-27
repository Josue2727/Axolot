//! Extra: la sección Clips de la barra lateral: los últimos clips y grabaciones (de la carpeta
//! elegida en Ajustes, la de OBS o Videos, más las versiones verticales), para abrirlos con un
//! clic, y la carpeta a mano.

use chiaki_i18n::t;
use gpui::{div, px, Context, FontWeight, IntoElement, ParentElement as _, Styled, Window};

use crate::app::AppShell;
use crate::clips_recientes;
use crate::components::{Button, ButtonVariant, Card, EmptyState};
use crate::icons;
use crate::pages::page_scaffold;
use crate::pages::portada::{miniatura_clip, pista_f9};
use crate::theme;

pub fn page(
    shell: &mut AppShell,
    _window: &mut Window,
    cx: &mut Context<AppShell>,
) -> impl IntoElement {
    let clips = clips_recientes::lista(shell, cx);
    let carpeta = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        clips_recientes::carpeta(&s.plus_clips_carpeta())
    };
    let modo_streamer = crate::plus::modo_streamer(&shell.backend);
    let mut hijos = vec![div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(theme::SP_4))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .min_w_0()
                .child(
                    div()
                        .text_size(px(28.0))
                        .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                        .text_color(theme::text_primary())
                        .child(t!("clips.titulo")),
                )
                .child(
                    div()
                        .text_color(theme::text_secondary())
                        .child(if modo_streamer {
                            t!("clips.desc").to_owned()
                        } else {
                            t!("clips.desc_carpeta", carpeta = carpeta.display())
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(
                    Button::new("clips-carpeta", t!("clips.abrir_carpeta"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|shell, _, _, cx| {
                            crate::pages::inicio::abrir_clips(shell, cx)
                        })),
                )
                .child(
                    Button::new("clips-ajustes", t!("clips.ajustes"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|shell, _, _, cx| {
                            crate::pages::settings::abrir_categoria(shell, "Extras", cx)
                        })),
                ),
        )
        .into_any_element()];

    let ancho = 240.0;
    if clips.is_empty() {
        hijos.push(
            Card::new("clips-vacio")
                .child(EmptyState::new(
                    icons::paths::FILM,
                    t!("clips.vacio_titulo"),
                    t!("clips.vacio_desc"),
                ))
                .into_any_element(),
        );
        hijos.push(pista_f9(ancho));
    } else {
        hijos.push(
            div()
                .flex()
                .flex_wrap()
                .gap(px(14.0))
                .children(
                    clips
                        .iter()
                        .enumerate()
                        .map(|(i, c)| miniatura_clip(("clips-clip", i), c, ancho, cx)),
                )
                .child(pista_f9(ancho))
                .into_any_element(),
        );
    }
    page_scaffold(hijos)
}
