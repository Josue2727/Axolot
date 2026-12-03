//! Extra: Inicio rediseñado, al estilo de una consola: la portada grande cambia con lo que
//! elegís en la fila de dispositivos (PlayStation, Xbox y la capturadora), y debajo los clips
//! recientes. Con el teclado o el mando, mover el foco por la fila ya cambia la portada; Enter
//! (o ✕) juega y △ abre las opciones.

use chiaki_i18n::t;
use chiaki_plus::miniaturas::Medida;
use gpui::{
    div, img, linear_color_stop, linear_gradient, prelude::FluentBuilder as _, px, relative,
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    ParentElement as _, StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
};

use crate::app::{AppShell, Route};
use crate::clips_recientes::{self, Clip};
use crate::components::{Button, ButtonVariant, Card, EmptyState, ToastData, ToastKind};
use crate::dispositivos::{self, Boton, Clase, Dispositivo};
use crate::icons;
use crate::mascota::{self, Pose};
use crate::pages::page_scaffold;
use crate::theme;

/// Cuántos clips se ven en Inicio (el resto, en la sección Clips).
const CLIPS_EN_INICIO: usize = 3;

/// El tamaño de las tarjetas de la fila, según Apariencia (`s`, `m` o `l`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tamano {
    Chico,
    Mediano,
    Grande,
}

impl Tamano {
    pub fn de(id: &str) -> Tamano {
        match id {
            "s" => Tamano::Chico,
            "l" => Tamano::Grande,
            _ => Tamano::Mediano,
        }
    }

    fn ancho(self) -> f32 {
        match self {
            Tamano::Chico => 200.0,
            Tamano::Mediano => 240.0,
            Tamano::Grande => 300.0,
        }
    }

    fn icono(self) -> f32 {
        match self {
            Tamano::Chico => 44.0,
            Tamano::Mediano => 52.0,
            Tamano::Grande => 64.0,
        }
    }
}

/// El dibujo de un dispositivo (la capturadora usa su ícono).
pub fn dibujo(d: &Dispositivo, ancho: f32, alto: f32) -> AnyElement {
    match d.tipo() {
        Some(tipo) => crate::consola::ilustracion_consola(tipo, ancho, alto).into_any_element(),
        None => div()
            .w(px(ancho))
            .h(px(alto))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(icons::icon(
                if matches!(d.clase, Clase::Captura(..)) {
                    icons::paths::CAPTURA
                } else {
                    icons::paths::CONSOLE
                },
                ancho.min(alto) * 0.6,
                theme::accent_soft(),
            ))
            .into_any_element(),
    }
}

/// El ícono chico de un dispositivo, para la fila y Big Picture.
pub fn icono(d: &Dispositivo, lado: f32) -> AnyElement {
    match d.tipo() {
        Some(tipo) => {
            crate::consola::icono_consola(tipo, lado, theme::accent_soft()).into_any_element()
        }
        None => icons::icon(
            if matches!(d.clase, Clase::Captura(..)) {
                icons::paths::CAPTURA
            } else {
                icons::paths::CONSOLE
            },
            lado,
            theme::accent_soft(),
        )
        .into_any_element(),
    }
}

/// Una píldora de la portada (estado o modelo).
fn pastilla(punto: Option<gpui::Hsla>, texto: String, acento: bool) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme::SP_2))
        .h(px(28.0))
        .px(px(theme::SP_3))
        .rounded_full()
        .text_size(px(13.0))
        .font_weight(FontWeight(if acento { 700.0 } else { 600.0 }))
        // El modelo va en una etiqueta amarilla con texto oscuro, como en la maqueta.
        .when(acento, |el| {
            el.bg(theme::etiqueta()).text_color(theme::etiqueta_texto())
        })
        .when(!acento, |el| {
            el.bg(theme::glass())
                .border_1()
                .border_color(theme::outline())
                .text_color(theme::text_primary())
        })
        .children(punto.map(|c| div().size(px(8.0)).rounded_full().bg(c)))
        .child(texto)
}

/// La portada: lo último que se jugó en `d` de fondo (un cuadro de su último clip o
/// grabación, ver [`crate::miniaturas`]) o, si todavía no hay, su dibujo grande a la derecha.
fn portada(
    d: &Dispositivo,
    fondo: Option<std::path::PathBuf>,
    modo_streamer: bool,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let (estado, etiqueta) = d.estado();
    let boton = d.boton();
    let usar = d.clone();
    let opciones = d.clone();
    let dibujo_grande = {
        let d = d.clone();
        move || {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right(px(theme::SP_6))
                .flex()
                .items_center()
                .child(dibujo(&d, 240.0, 330.0))
                .into_any_element()
        }
    };
    let detras = match fondo {
        Some(ruta) => {
            let si_falla = dibujo_grande.clone();
            div()
                .absolute()
                .inset_0()
                .child(
                    img(ruta)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .with_fallback(si_falla),
                )
                .into_any_element()
        }
        None => dibujo_grande(),
    };
    div()
        .id("inicio-portada")
        .relative()
        .w_full()
        .min_h(px(420.0))
        .overflow_hidden()
        .rounded(px(20.0))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::hairline())
        .flex()
        .items_end()
        .child(detras)
        // Para que el texto se lea sobre la imagen: oscuro a la izquierda, casi nada a la
        // derecha (como en la maqueta: 94 % → 78 % a los 42 % → 12 % a los 78 %; gpui pone dos
        // colores por degradado, así que van dos, uno al lado del otro).
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left_0()
                .w(relative(0.42))
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(theme::sidebar().opacity(0.94), 0.0),
                    linear_color_stop(theme::sidebar().opacity(0.78), 1.0),
                )),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(0.42))
                .right_0()
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(theme::sidebar().opacity(0.78), 0.0),
                    linear_color_stop(theme::sidebar().opacity(0.12), 0.62),
                )),
        )
        .child(
            div()
                .relative()
                .max_w(px(640.0))
                .flex()
                .flex_col()
                .gap(px(theme::SP_4))
                .px(px(44.0))
                .py(px(40.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(theme::SP_2))
                        .child(pastilla(Some(estado.color()), etiqueta.to_owned(), false))
                        .children(d.modelo().map(|m| pastilla(None, m, true))),
                )
                .child(
                    div()
                        .text_size(px(60.0))
                        .line_height(px(60.0))
                        .font_family(theme::FONT_DISPLAY)
                        .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                        .text_color(theme::text_primary())
                        .child(d.nombre()),
                )
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_weight(FontWeight(500.0))
                        .text_color(theme::text_primary())
                        .child(d.linea()),
                )
                .child(
                    div()
                        .text_color(theme::text_secondary())
                        .child(d.detalle(modo_streamer)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(theme::SP_3))
                        .pt(px(theme::SP_2))
                        .child(
                            div()
                                .id("inicio-jugar")
                                .flex()
                                .items_center()
                                .gap(px(theme::SP_3))
                                .h(px(56.0))
                                .px(px(32.0))
                                .rounded(px(14.0))
                                .text_size(px(19.0))
                                .font_weight(FontWeight(700.0))
                                .when(boton != Boton::NoDisponible, |el| {
                                    el.bg(theme::accent())
                                        .text_color(theme::accent_text())
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme::accent_hover()))
                                })
                                .when(boton == Boton::NoDisponible, |el| {
                                    el.bg(theme::surface2()).text_color(theme::text_secondary())
                                })
                                .tab_index(0)
                                .focus(|s| theme::con_foco(s, theme::text_primary()))
                                .child(icons::icon(
                                    match boton {
                                        Boton::Encender => icons::paths::POWER,
                                        Boton::Vincular => icons::paths::LINK,
                                        _ => icons::paths::PLAY,
                                    },
                                    20.0,
                                    if boton == Boton::NoDisponible {
                                        theme::text_secondary()
                                    } else {
                                        theme::accent_text()
                                    },
                                ))
                                .child(boton.texto())
                                .on_click(cx.listener(move |shell, _, _, cx| usar.usar(shell, cx))),
                        )
                        .child(
                            div()
                                .id("inicio-opciones")
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(56.0))
                                .rounded(px(14.0))
                                .bg(theme::glass())
                                .border_1()
                                .border_color(theme::outline())
                                .cursor_pointer()
                                .hover(|s| s.bg(theme::surface2()))
                                .tab_index(0)
                                .focus(|s| theme::con_foco(s, theme::accent()))
                                .child(icons::icon(icons::paths::MORE, 22.0, theme::text_primary()))
                                .on_click(
                                    cx.listener(move |shell, _, _, cx| {
                                        opciones.opciones(shell, cx)
                                    }),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

/// Una tarjeta de la fila.
#[allow(clippy::too_many_arguments)]
fn tarjeta(
    i: usize,
    d: &Dispositivo,
    elegida: bool,
    con_portada: bool,
    tamano: Tamano,
    foco: gpui::FocusHandle,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let (estado, etiqueta) = d.estado();
    let al_clic = d.clone();
    let al_menu = d.clone();
    let linea = match d.modelo() {
        Some(m) => format!("{etiqueta} · {m}"),
        None => etiqueta.to_owned(),
    };
    div()
        .id(("inicio-tarjeta", i))
        .flex()
        .items_center()
        .gap(px(14.0))
        // Como en la maqueta: parten del ancho elegido y crecen hasta llenar la fila.
        .flex_grow()
        .flex_basis(px(tamano.ancho()))
        .min_w(px(tamano.ancho()))
        .px(px(theme::SP_4))
        .py(px(14.0))
        .rounded(px(theme::RADIUS_LG))
        .bg(if elegida {
            theme::surface2()
        } else {
            theme::surface()
        })
        .border_2()
        .border_color(if elegida {
            theme::accent()
        } else {
            theme::hairline()
        })
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface2()))
        .track_focus(&foco)
        .focus(|s| s.border_color(theme::text_primary()))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |shell, _, _, cx| al_menu.opciones(shell, cx)),
        )
        .child(
            div()
                .flex_none()
                .size(px(tamano.icono()))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.0))
                .bg(theme::surface2())
                .child(icono(d, tamano.icono() * 0.6)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .min_w_0()
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(15.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(theme::text_primary())
                        .child(d.nombre()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .min_w_0()
                        .text_size(px(13.0))
                        .text_color(theme::text_secondary())
                        .child(
                            div()
                                .flex_none()
                                .size(px(8.0))
                                .rounded_full()
                                .bg(estado.color()),
                        )
                        .child(div().overflow_hidden().whitespace_nowrap().child(linea)),
                ),
        )
        .on_click(cx.listener(move |shell, ev: &gpui::ClickEvent, _, cx| {
            // Con la portada: el primer clic elige y el segundo (o Enter) juega.
            let con_teclado = matches!(ev, gpui::ClickEvent::Keyboard(_));
            if con_portada && !con_teclado && shell.inicio_sel.as_deref() != Some(&al_clic.id) {
                shell.inicio_sel = Some(al_clic.id.clone());
                cx.notify();
            } else {
                al_clic.usar(shell, cx);
            }
        }))
        .into_any_element()
}

/// Título de sección con un enlace a la derecha («Administrar», «Ver todos»).
fn titulo_seccion(
    id: &'static str,
    titulo: &'static str,
    enlace: &'static str,
    ir: Route,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(theme::SP_3))
        .child(
            div()
                .text_size(px(18.0))
                .font_weight(FontWeight(600.0))
                .text_color(theme::text_primary())
                .child(titulo),
        )
        .child(
            div()
                .id(id)
                .px(px(theme::SP_2))
                .rounded(px(theme::RADIUS_SM))
                .font_weight(FontWeight(600.0))
                .text_color(theme::accent_soft())
                .cursor_pointer()
                .hover(|s| s.text_color(theme::text_primary()))
                .tab_index(0)
                .focus(|s| s.border_1().border_color(theme::accent()))
                .child(enlace)
                .on_click(cx.listener(move |shell, _, _, cx| shell.navigate(ir.clone(), cx))),
        )
        .into_any_element()
}

/// La miniatura de un clip (sin cuadros: un marco con su ícono). Clic lo abre.
///
/// Ocupa la celda de la cuadrícula que la contiene (ver [`cuadricula_clips`]).
pub fn miniatura_clip(
    id: (&'static str, usize),
    c: &Clip,
    window: &Window,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    miniatura(id, c, None, alto_marco(ancho_celda_clips(window)), None, cx)
}

/// Lo mismo, de un ancho fijo y con un foco propio (para enfocarla desde el código, como en
/// Big Picture).
pub fn miniatura_clip_con(
    id: (&'static str, usize),
    c: &Clip,
    ancho: f32,
    foco: Option<gpui::FocusHandle>,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    miniatura(id, c, Some(ancho), alto_marco(ancho), foco, cx)
}

/// Extra: la cuadrícula de clips de la maqueta (`repeat(auto-fill, minmax(220px, 1fr))`,
/// 14 px entre una y otra): tantas columnas como quepan, todas del mismo ancho.
pub fn cuadricula_clips(window: &Window) -> gpui::Div {
    let n = crate::pages::columnas(crate::pages::ancho_contenido(window), 220.0, 14.0);
    div().grid().grid_cols(n).gap(px(14.0))
}

/// Extra: the width of one column of [`cuadricula_clips`].
pub fn ancho_celda_clips(window: &Window) -> f32 {
    celda(crate::pages::ancho_contenido(window))
}

/// The width of one column when the grid is `total` wide (220 px or more, 14 px apart).
fn celda(total: f32) -> f32 {
    let n = f32::from(crate::pages::columnas(total, 220.0, 14.0));
    ((total - 14.0 * (n - 1.0)) / n).max(1.0)
}

/// Extra: the height of a 16:9 frame `ancho` wide. The frames get it as a number, not as an
/// aspect ratio: in a grid, taffy sized the row with the aspect ratio of the whole grid's width
/// (a 549 px row for a 976 px grid) and stretched every card to it, which left an invisible
/// ~400 px click area under each clip that opened it.
pub fn alto_marco(ancho: f32) -> f32 {
    (ancho * 9.0 / 16.0).round()
}

fn miniatura(
    id: (&'static str, usize),
    c: &Clip,
    ancho: Option<f32>,
    alto: f32,
    foco: Option<gpui::FocusHandle>,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let ruta = c.ruta.clone();
    let cuadro = crate::miniaturas::de(c, Medida::Miniatura, cx);
    let con_cuadro = cuadro.is_some();
    let marco = div().h(px(alto));
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(theme::SP_2))
        .min_w_0()
        .when_some(ancho, |el, a| el.w(px(a)).flex_none())
        .rounded(px(12.0))
        .cursor_pointer()
        .tab_index(0)
        .when_some(foco, |el, f| el.track_focus(&f))
        .focus(|s| theme::con_foco(s, theme::accent()))
        .child(
            marco
                .relative()
                .w_full()
                .rounded(px(12.0))
                .overflow_hidden()
                .bg(linear_gradient(
                    135.0,
                    linear_color_stop(theme::surface2(), 0.0),
                    linear_color_stop(theme::surface(), 1.0),
                ))
                .border_1()
                .border_color(theme::hairline())
                .hover(|s| s.border_color(theme::accent()))
                .flex()
                .items_center()
                .justify_center()
                .when_some(cuadro, |el, cuadro| {
                    el.child(
                        img(cuadro)
                            .absolute()
                            .inset_0()
                            .size_full()
                            // Los verticales, enteros (con bandas); los demás llenan el marco.
                            .object_fit(if c.vertical {
                                ObjectFit::Contain
                            } else {
                                ObjectFit::Cover
                            }),
                    )
                })
                .when(!con_cuadro, |el| {
                    el.child(
                        div()
                            .size(px(44.0))
                            .rounded_full()
                            .bg(theme::glass())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::paths::PLAY, 20.0, theme::text_primary())),
                    )
                })
                .when(c.vertical, |el| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(8.0))
                            .bottom(px(8.0))
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .bg(theme::etiqueta())
                            .text_color(theme::etiqueta_texto())
                            .text_size(px(theme::SIZE_CAPTION))
                            .font_weight(FontWeight(700.0))
                            .child(t!("clips.vertical")),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .font_weight(FontWeight(500.0))
                        .text_color(theme::text_primary())
                        .child(c.nombre.clone()),
                )
                .child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(crate::pages::inicio::hace(clips_recientes::hace(c.hora))),
                ),
        )
        .on_click(cx.listener(move |shell, _, _, cx| {
            if let Err(e) = clips_recientes::abrir(&ruta) {
                tracing::warn!("clips: could not open the clip: {e}");
                shell.push_toast(
                    ToastData::new(ToastKind::Danger, t!("clips.no_se_abrio"))
                        .message(e.to_string()),
                    cx,
                );
            }
        }))
        .into_any_element()
}

/// La tarjeta «F9 guarda un clip» (16:9 of its cell: `alto` comes from [`alto_marco`]).
pub fn pista_f9(alto: f32) -> AnyElement {
    div()
        .h(px(alto))
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme::SP_2))
        .p(px(theme::SP_3))
        .rounded(px(12.0))
        .border_1()
        .border_dashed()
        .border_color(theme::outline())
        .text_color(theme::text_secondary())
        .child(icons::icon(
            icons::paths::SCISSORS,
            20.0,
            theme::accent_soft(),
        ))
        .child(
            div()
                .font_weight(FontWeight(600.0))
                .text_color(theme::text_primary())
                .child(t!("clips.f9_titulo")),
        )
        .child(div().text_size(px(13.0)).child(t!("clips.f9_desc")))
        .into_any_element()
}

fn vacio(cx: &mut Context<AppShell>) -> AnyElement {
    Card::new("inicio-vacio")
        .hero()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::SP_6))
                .p(px(theme::SP_4))
                .when(mascota::en_pantallas(), |el| {
                    el.child(mascota::imagen(
                        Pose::Cuerpo,
                        mascota::TAM_INICIO.0,
                        mascota::TAM_INICIO.1,
                    ))
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(theme::SP_3))
                        .max_w(px(460.0))
                        .child(
                            div()
                                .text_size(px(theme::SIZE_DISPLAY))
                                .font_family(theme::FONT_DISPLAY)
                                .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                                .text_color(theme::text_primary())
                                .child(t!("inicio.vacio_titulo")),
                        )
                        .child(
                            div()
                                .text_color(theme::text_secondary())
                                .child(t!("inicio.vacio_desc")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(theme::SP_3))
                                .pt(px(theme::SP_2))
                                .child(
                                    Button::new(
                                        "inicio-vacio-agregar",
                                        t!("inicio.agregar_consola"),
                                    )
                                    .variant(ButtonVariant::Primary)
                                    .on_click(
                                        cx.listener(|shell, _, _, cx| agregar_consola(shell, cx)),
                                    ),
                                )
                                .child(
                                    Button::new(
                                        "inicio-vacio-visor",
                                        t!("inicio.abrir_visor_captura"),
                                    )
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(cx.listener(
                                        |shell, _, _, cx| {
                                            crate::pages::settings::extras::abrir_capturadora(
                                                shell, cx,
                                            )
                                        },
                                    )),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

/// «Agregar consola»: el asistente nuevo, que primero pregunta qué conectas (`pages::agregar`).
pub fn agregar_consola(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    crate::pages::regist_wizard::open(shell, cx);
}

pub fn page(
    shell: &mut AppShell,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> impl IntoElement {
    let (con_portada, con_clips, tamano) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        (
            s.plus_inicio_portada(),
            s.plus_inicio_clips(),
            Tamano::de(&s.plus_inicio_tamano()),
        )
    };
    let modo_streamer = crate::plus::modo_streamer(&shell.backend);
    let todos = dispositivos::todos(shell, cx);
    let query = shell.home_search.trim().to_lowercase();
    let lista: Vec<Dispositivo> = todos
        .iter()
        .filter(|d| query.is_empty() || d.nombre().to_lowercase().contains(&query))
        .cloned()
        .collect();
    let listos = todos.iter().filter(|d| d.listo()).count();

    // Mover el foco por la fila (teclado o mando) cambia la portada, como en la consola.
    let focos: Vec<gpui::FocusHandle> = (0..lista.len())
        .map(|i| shell.focos_inicio.de(i, cx))
        .collect();
    if let Some(i) = shell
        .focos_inicio
        .enfocado(window)
        .filter(|i| *i < lista.len())
    {
        if shell.inicio_sel.as_deref() != Some(&lista[i].id) {
            shell.inicio_sel = Some(lista[i].id.clone());
        }
    }
    let elegido = shell
        .inicio_sel
        .as_ref()
        .and_then(|id| lista.iter().position(|d| &d.id == id))
        .unwrap_or(0);

    let mut hijos: Vec<AnyElement> = Vec::new();

    // Cabecera.
    let con_buscador = todos.len() > 3 || !query.is_empty();
    let resumen = if todos.is_empty() {
        t!("inicio.resumen_vacio").to_owned()
    } else {
        t!("inicio.resumen", n = todos.len(), listos = listos)
    };
    hijos.push(
        div()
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
                    .child(
                        div()
                            .text_size(px(28.0))
                            .font_family(theme::FONT_DISPLAY)
                            .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                            .text_color(theme::text_primary())
                            .child(t!("inicio.titulo")),
                    )
                    .child(div().text_color(theme::text_secondary()).child(resumen)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.0))
                    .when(con_buscador, |el| {
                        el.child(
                            crate::components::TextField::new("inicio-buscar")
                                .icono(icons::paths::SEARCH)
                                .placeholder(t!("inicio.buscar"))
                                .value(shell.home_search.clone())
                                .width(260.0)
                                .focus_handle(shell.home_search_focus.clone())
                                .on_change(cx.listener(|shell, v: &gpui::SharedString, _, cx| {
                                    shell.home_search = v.to_string();
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        Button::new("inicio-agregar", t!("inicio.agregar_consola"))
                            .icono(icons::paths::PLUS)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|shell, _, _, cx| agregar_consola(shell, cx))),
                    ),
            )
            .into_any_element(),
    );

    if todos.is_empty() {
        hijos.push(vacio(cx));
    } else if lista.is_empty() {
        hijos.push(
            Card::new("inicio-sin-resultados")
                .child(EmptyState::new(
                    icons::paths::SEARCH,
                    t!("home.no_matches"),
                    t!("home.no_matches_desc", query = query),
                ))
                .into_any_element(),
        );
    } else {
        // Extra: «What you played last» as the background is this same picture, with or
        // without the cover.
        if con_portada || crate::fondos::quiere_ultimo() {
            let fondo =
                crate::miniaturas::de_dispositivo(&lista[elegido].id, Medida::Portada, shell, cx);
            crate::fondos::fijar_ultimo(fondo.clone());
            if con_portada {
                hijos.push(portada(&lista[elegido], fondo, modo_streamer, cx));
            }
        }
        hijos.push(
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(titulo_seccion(
                    "inicio-administrar",
                    t!("inicio.tus_consolas"),
                    t!("inicio.administrar"),
                    Route::Consoles,
                    cx,
                ))
                .child(div().flex().flex_wrap().gap(px(14.0)).children(
                    lista.iter().enumerate().map(|(i, d)| {
                        tarjeta(
                            i,
                            d,
                            con_portada && i == elegido,
                            con_portada,
                            tamano,
                            focos[i].clone(),
                            cx,
                        )
                    }),
                ))
                .into_any_element(),
        );
        // Una capturadora conectada que no es la principal: se sugiere.
        let principal_vacio = {
            let s = shell
                .backend
                .settings()
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            s.plus_inicio_principal().is_empty()
        };
        let hay_captura = lista.iter().any(|d| d.id == dispositivos::ID_CAPTURA);
        let solo_captura = todos.iter().all(|d| d.id == dispositivos::ID_CAPTURA);
        if hay_captura && principal_vacio && !solo_captura && !shell.sugerencia_captura_vista {
            hijos.push(sugerencia_captura(cx));
        }
    }

    if con_clips {
        let clips = clips_recientes::lista(shell, cx);
        let mut fila = cuadricula_clips(window);
        for (i, c) in clips.iter().take(CLIPS_EN_INICIO).enumerate() {
            fila = fila.child(miniatura_clip(("inicio-clip", i), c, window, cx));
        }
        fila = fila.child(pista_f9(alto_marco(ancho_celda_clips(window))));
        hijos.push(
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(titulo_seccion(
                    "inicio-ver-clips",
                    t!("inicio.clips_recientes"),
                    t!("inicio.ver_todos"),
                    Route::Clips,
                    cx,
                ))
                .child(fila)
                .into_any_element(),
        );
    }

    hijos.push(
        div()
            .text_size(px(theme::SIZE_CAPTION))
            .text_color(theme::text_secondary())
            .child(t!("inicio.pista_teclas"))
            .into_any_element(),
    );

    page_scaffold(hijos)
}

fn sugerencia_captura(cx: &mut Context<AppShell>) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(theme::SP_4))
        .p(px(theme::SP_4))
        .rounded(px(theme::RADIUS_LG))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::hairline())
        .child(icons::icon(
            icons::paths::CAPTURA,
            22.0,
            theme::accent_soft(),
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(220.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .font_weight(FontWeight(600.0))
                        .text_color(theme::text_primary())
                        .child(t!("inicio.sugerir_captura")),
                )
                .child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(t!("inicio.sugerir_captura_desc")),
                ),
        )
        .child(
            Button::new("inicio-captura-principal", t!("inicio.hacer_principal"))
                .variant(ButtonVariant::Primary)
                .on_click(cx.listener(|shell, _, _, cx| {
                    hacer_principal(shell, dispositivos::ID_CAPTURA, cx);
                })),
        )
        .child(
            Button::new("inicio-captura-no", t!("inicio.ahora_no"))
                .variant(ButtonVariant::Ghost)
                .on_click(cx.listener(|shell, _, _, cx| {
                    shell.sugerencia_captura_vista = true;
                    cx.notify();
                })),
        )
        .into_any_element()
}

/// Deja `id` como lo principal de Inicio (sale primero y en la portada).
pub fn hacer_principal(shell: &mut AppShell, id: &str, cx: &mut Context<AppShell>) {
    let r = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .update(|s| s.set_plus_inicio_principal(id.to_owned()));
    if let Err(e) = r {
        tracing::warn!("home: could not save the main device: {e}");
    }
    shell.inicio_sel = Some(id.to_owned());
    cx.notify();
}

/// Las opciones (△) de lo que está en la portada.
pub fn opciones_elegido(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let todos = dispositivos::todos(shell, cx);
    let d = shell
        .inicio_sel
        .as_ref()
        .and_then(|id| todos.iter().find(|d| &d.id == id))
        .or(todos.first())
        .cloned();
    if let Some(d) = d {
        d.opciones(shell, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{alto_marco, celda, Tamano};
    use gpui::{
        div, px, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled,
        TestAppContext, Window,
    };

    #[test]
    fn tamano_de_las_tarjetas() {
        assert_eq!(Tamano::de("s"), Tamano::Chico);
        assert_eq!(Tamano::de("l"), Tamano::Grande);
        assert_eq!(Tamano::de(""), Tamano::Mediano);
        assert_eq!(Tamano::de("m"), Tamano::Mediano);
        assert!(Tamano::Chico.ancho() < Tamano::Grande.ancho());
    }

    #[test]
    fn celdas_de_la_cuadricula() {
        // 976 px: four 233.5 px columns; 700 px: three; narrower than one column: one.
        assert_eq!(celda(976.0), 233.5);
        assert_eq!(celda(700.0), (700.0 - 28.0) / 3.0);
        assert_eq!(celda(150.0), 150.0);
        assert_eq!(alto_marco(233.5), 131.0);
        assert_eq!(alto_marco(240.0), 135.0);
    }

    /// A row of clip cards as Home draws it (a frame, a title that doesn't wrap, the age) plus
    /// the real «F9 saves a clip» card.
    struct Fila;

    impl Render for Fila {
        fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let alto = alto_marco(celda(976.0));
            let tarjeta = |i: usize| {
                div()
                    .debug_selector(move || format!("tarjeta-{i}"))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .min_w_0()
                    .child(div().h(px(alto)).relative().w_full())
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child("Clip AV1_2026-12-02_10-40-04 vertical"),
                    )
                    .child(div().child("8 h ago"))
            };
            div().w(px(976.0)).flex().flex_col().child(
                div()
                    .debug_selector(|| "fila".into())
                    .grid()
                    .grid_cols(4)
                    .gap(px(14.0))
                    .child(tarjeta(0))
                    .child(tarjeta(1))
                    .child(tarjeta(2))
                    .child(super::pista_f9(alto)),
            )
        }
    }

    /// The cards are as tall as what they show: no click area below them.
    #[gpui::test]
    fn las_tarjetas_no_se_estiran(cx: &mut TestAppContext) {
        let (_fila, vcx) = cx.add_window_view(|_, _| Fila);
        vcx.run_until_parked();
        let fila = vcx.debug_bounds("fila").expect("the row was drawn");
        let tarjeta = vcx.debug_bounds("tarjeta-0").expect("the card was drawn");
        let alto = f32::from(tarjeta.size.height);
        // The frame (131 px), two lines of text and the gaps between them: well under 200 px.
        assert!(alto > 131.0 && alto < 200.0, "card {alto} px tall");
        assert_eq!(fila.size.height, tarjeta.size.height);
    }
}
