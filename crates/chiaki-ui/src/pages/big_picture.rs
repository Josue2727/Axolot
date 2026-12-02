//! Extra (rediseño): Big Picture. Pantalla completa para la tele: tarjetas grandes con el foco
//! a la vista, L1/R1 cambian de pestaña (Consolas, Clips y Ajustes) y abajo las pistas ✕ △ ○.
//!
//! Se usa entero con el mando o con el teclado: flechas para moverse, Enter (✕) para elegir,
//! O (△) para las opciones, Esc (○) para salir y Q/E o Re Pág/Av Pág (L1/R1) para las pestañas.
//! Mientras está abierta no se dibujan la barra ni la página de atrás (así el foco no se va a
//! algo que no se ve). Al jugar, el stream va encima como siempre y al terminar se vuelve aquí.

use chiaki_i18n::t;
use chiaki_plus::miniaturas::Medida;
use gpui::{
    div, img, linear_color_stop, linear_gradient, prelude::FluentBuilder as _, px, relative,
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
};

use crate::app::{AppShell, Route};
use crate::components::Focos;
use crate::dispositivos::{self, Clase, Dispositivo};
use crate::icons;
use crate::pages::settings::pestanas::{aplicar_modo, modo_actual, Modo};
use crate::theme;

/// Las pestañas (ids internos).
pub const PESTANAS: [&str; 3] = ["consolas", "clips", "ajustes"];

/// Grupos de focos (cada tarjeta tiene el suyo; así el foco sobrevive a un repintado).
const FOCO_TARJETA: usize = 0;
const FOCO_AGREGAR: usize = 60;
const FOCO_CLIP: usize = 100;
const FOCO_MODO: usize = 200;
const FOCO_TODOS_AJUSTES: usize = 210;
const FOCO_SALIR: usize = 211;

/// Clips que se muestran (los más nuevos).
const CLIPS: usize = 12;

pub struct Estado {
    pub pestana: usize,
    /// ¿La ventana ya estaba en pantalla completa al entrar? (al salir se deja como estaba).
    estaba_completa: bool,
    /// El dispositivo con el foco (su id), para la portada de arriba.
    elegido: Option<String>,
    focos: Focos,
    /// Pone el foco en la primera tarjeta en el próximo cuadro.
    enfocar: bool,
}

/// Entra a Big Picture (desde el botón de la barra).
pub fn entrar(shell: &mut AppShell, window: &mut Window, cx: &mut Context<AppShell>) {
    let completa = window.is_fullscreen();
    if !completa {
        window.toggle_fullscreen();
    }
    shell.menu_perfil = false;
    shell.big_picture = Some(Estado {
        pestana: 0,
        estaba_completa: completa,
        elegido: None,
        focos: Focos::default(),
        enfocar: true,
    });
    tracing::info!("big picture: opened");
    cx.notify();
}

/// Sale de Big Picture y deja la ventana como estaba.
pub fn salir(shell: &mut AppShell, window: &mut Window, cx: &mut Context<AppShell>) {
    if let Some(e) = shell.big_picture.take() {
        if !e.estaba_completa && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        tracing::info!("big picture: closed");
    }
    // El foco vuelve al botón de la barra.
    shell.foco_perfil.focus(window);
    cx.notify();
}

/// Pasa a la pestaña de al lado (`paso` = -1 o 1).
pub fn cambiar_pestana(shell: &mut AppShell, paso: isize, cx: &mut Context<AppShell>) {
    if let Some(e) = shell.big_picture.as_mut() {
        let n = PESTANAS.len() as isize;
        e.pestana = ((e.pestana as isize + paso).rem_euclid(n)) as usize;
        e.enfocar = true;
        cx.notify();
    }
}

/// △: las opciones del dispositivo con el foco. Las de la capturadora y las Xbox están en
/// Ajustes, así que primero se sale de Big Picture.
pub fn opciones(shell: &mut AppShell, window: &mut Window, cx: &mut Context<AppShell>) {
    let Some(e) = shell.big_picture.as_ref() else {
        return;
    };
    if e.pestana != 0 {
        return;
    }
    let id = e.elegido.clone();
    let todos = dispositivos::todos(shell, cx);
    let Some(d) = id
        .and_then(|id| todos.iter().find(|d| d.id == id).cloned())
        .or_else(|| todos.first().cloned())
    else {
        return;
    };
    if !matches!(d.clase, Clase::Ps(_)) {
        salir(shell, window, cx);
    }
    d.opciones(shell, cx);
}

/// Las teclas de Big Picture. `false` = que siga el manejo de siempre (flechas, Tab…).
pub fn tecla(
    shell: &mut AppShell,
    tecla: &str,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> bool {
    // Con un diálogo, «Agregar consola» o «¿Quién juega?» delante, las teclas son de ellos.
    if shell.big_picture.is_none()
        || shell.has_dialog()
        || shell.show_regist_wizard
        || shell.quien_juega.is_some()
    {
        return false;
    }
    match tecla {
        "q" | "pageup" => cambiar_pestana(shell, -1, cx),
        "e" | "pagedown" => cambiar_pestana(shell, 1, cx),
        "o" => opciones(shell, window, cx),
        "escape" => salir(shell, window, cx),
        _ => return false,
    }
    true
}

// ---------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------

fn nombre_pestana(i: usize) -> &'static str {
    match PESTANAS.get(i).copied() {
        Some("clips") => t!("bigpicture.clips"),
        Some("ajustes") => t!("bigpicture.ajustes"),
        _ => t!("bigpicture.consolas"),
    }
}

/// Un botón del mando dibujado («L1», «✕»…).
fn tecla_mando(s: &'static str) -> gpui::Div {
    div()
        .min_w(px(34.0))
        .h(px(32.0))
        .px(px(10.0))
        .rounded(px(8.0))
        .border_2()
        .border_color(theme::text_secondary())
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(16.0))
        .font_weight(FontWeight(700.0))
        .text_color(theme::text_secondary())
        .child(s)
}

/// La pista de abajo: el botón del mando, la tecla y qué hace.
fn pista(mando: &'static str, teclado: &'static str, que: &str) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(tecla_mando(mando))
        .child(
            div()
                .text_size(px(theme::SIZE_BODY))
                .text_color(theme::text_primary())
                .child(que.to_owned()),
        )
        .child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::text_secondary())
                .child(teclado),
        )
}

/// La capa entera (va en lugar de la barra y la página).
pub fn capa(shell: &mut AppShell, window: &mut Window, cx: &mut Context<AppShell>) -> AnyElement {
    let Some(pestana) = shell.big_picture.as_ref().map(|e| e.pestana) else {
        return div().into_any_element();
    };
    let enfocar = shell.big_picture.as_ref().is_some_and(|e| e.enfocar);

    let mut accion: &'static str = t!("bigpicture.elegir_accion");
    let cuerpo: AnyElement = match PESTANAS.get(pestana).copied() {
        Some("clips") => clips(shell, enfocar, window, cx),
        Some("ajustes") => ajustes(shell, enfocar, window, cx),
        _ => {
            let (el, a) = consolas(shell, enfocar, window, cx);
            accion = a;
            el
        }
    };
    if let Some(e) = shell.big_picture.as_mut() {
        e.enfocar = false;
    }
    // Como en la maqueta: en Consolas, de fondo lo último que se jugó en la que tiene el foco
    // (ver `crate::miniaturas`); en las otras pestañas (o sin clips), el fondo del tema.
    let del_juego = if matches!(PESTANAS.get(pestana).copied(), Some("clips" | "ajustes")) {
        None
    } else {
        shell
            .big_picture
            .as_ref()
            .and_then(|e| e.elegido.clone())
            .or_else(|| dispositivos::todos(shell, cx).first().map(|d| d.id.clone()))
            .and_then(|id| crate::miniaturas::de_dispositivo(&id, Medida::Portada, shell, cx))
    };

    // Arriba: el ajolote, las pestañas entre L1 y R1, y la batería del mando.
    let pestanas: Vec<AnyElement> = (0..PESTANAS.len())
        .map(|i| {
            let activa = i == pestana;
            // Como en la maqueta: 24 px, subrayada de rosa la de ahora.
            div()
                .id(("bp-pestana", i))
                .pb(px(6.0))
                .border_b(px(4.0))
                .border_color(if activa {
                    theme::accent()
                } else {
                    gpui::transparent_black()
                })
                .cursor_pointer()
                .text_size(px(24.0))
                .font_weight(FontWeight(if activa { 700.0 } else { 600.0 }))
                .text_color(if activa {
                    theme::text_primary()
                } else {
                    theme::text_secondary()
                })
                .hover(|s| s.text_color(theme::text_primary()))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    if let Some(e) = shell.big_picture.as_mut() {
                        e.pestana = i;
                        e.enfocar = true;
                    }
                    cx.notify();
                }))
                .child(nombre_pestana(i))
                .into_any_element()
        })
        .collect();
    let cabecera = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(theme::SP_4))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::SP_3))
                .when(crate::mascota::en_pantallas(), |el| {
                    el.child(crate::mascota::imagen(
                        crate::mascota::Pose::Cabeza,
                        84.0,
                        56.0,
                    ))
                })
                .child(
                    div()
                        .text_size(px(32.0))
                        .font_family(theme::FONT_DISPLAY)
                        .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                        .text_color(theme::text_primary())
                        .child("Axolot"),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::SP_2))
                .gap(px(28.0))
                .child(tecla_mando("L1"))
                .children(pestanas)
                .child(tecla_mando("R1")),
        )
        .child(
            div()
                .min_w(px(160.0))
                .flex()
                .justify_end()
                .text_size(px(20.0))
                .text_color(theme::text_secondary())
                .child(crate::bateria::lista().unwrap_or_default()),
        );

    // Abajo: las pistas.
    let pie = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(theme::SP_4))
        .child(
            div()
                .text_size(px(theme::SIZE_BODY))
                .text_color(theme::text_secondary())
                .child(t!("bigpicture.elegir")),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(theme::SP_5))
                .child(pista("✕", "Enter", accion))
                .when(pestana == 0, |el| {
                    el.child(pista("△", "O", t!("bigpicture.opciones")))
                })
                .child(pista("○", "Esc", t!("bigpicture.salir")))
                .child(pista("L1 R1", "Q E", t!("bigpicture.pestanas"))),
        );

    let mut capa = div()
        .id("big-picture")
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(theme::bg());
    if let Some(ruta) = del_juego {
        // Oscuro abajo (donde van las tarjetas y las pistas) y casi nada arriba: 97 % → 70 % a
        // los 45 % → 25 %. gpui pone dos colores por degradado, así que van dos, uno encima del
        // otro.
        capa = capa
            .child(
                img(ruta)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(relative(0.45))
                    .bg(linear_gradient(
                        0.0,
                        linear_color_stop(theme::bg().opacity(0.97), 0.0),
                        linear_color_stop(theme::bg().opacity(0.70), 1.0),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top_0()
                    .bottom(relative(0.45))
                    .bg(linear_gradient(
                        0.0,
                        linear_color_stop(theme::bg().opacity(0.70), 0.0),
                        linear_color_stop(theme::bg().opacity(0.25), 1.0),
                    )),
            );
    } else if let Some((imagen, opacidad)) = crate::fondos::imagen() {
        capa = capa.child(
            img(imagen)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .opacity(opacidad * 0.6),
        );
    }
    capa.child(
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(theme::SP_5))
            .p(px(40.0))
            .child(cabecera)
            .child(
                div()
                    .id("bp-cuerpo")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(cuerpo),
            )
            .child(pie),
    )
    .into_any_element()
}

/// Pone el foco en `foco` en el próximo cuadro.
fn enfocar_en(foco: gpui::FocusHandle, window: &mut Window, cx: &mut Context<AppShell>) {
    window.defer(cx, move |w, _| foco.focus(w));
}

// -- Consolas ---------------------------------------------------------------

fn consolas(
    shell: &mut AppShell,
    enfocar: bool,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> (AnyElement, &'static str) {
    let todos = dispositivos::todos(shell, cx);
    let Some(estado) = shell.big_picture.as_mut() else {
        return (div().into_any_element(), "");
    };
    let focos: Vec<gpui::FocusHandle> = (0..todos.len())
        .map(|i| estado.focos.de(FOCO_TARJETA + i, cx))
        .collect();
    let foco_agregar = estado.focos.de(FOCO_AGREGAR, cx);
    // La tarjeta con el foco manda en la portada de arriba.
    if let Some(i) = focos.iter().position(|f| f.is_focused(window)) {
        estado.elegido = Some(todos[i].id.clone());
    }
    let elegido = estado
        .elegido
        .as_ref()
        .and_then(|id| todos.iter().position(|d| &d.id == id))
        .unwrap_or(0);
    if enfocar {
        enfocar_en(
            focos.get(elegido).cloned().unwrap_or(foco_agregar.clone()),
            window,
            cx,
        );
    }
    let modo_streamer = crate::plus::modo_streamer(&shell.backend);

    let portada: AnyElement = match todos.get(elegido) {
        Some(d) => portada(d, modo_streamer),
        None => vacio(),
    };
    let mut fila = div().flex().flex_wrap().items_end().gap(px(theme::SP_5));
    for (i, d) in todos.iter().enumerate() {
        fila = fila.child(tarjeta(i, d, i == elegido, focos[i].clone(), cx));
    }
    fila = fila.child(
        div()
            .id("bp-agregar")
            .track_focus(&foco_agregar)
            .w(px(200.0))
            .h(px(300.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(theme::SP_3))
            .rounded(px(theme::RADIUS_LG))
            .border_2()
            .border_dashed()
            .border_color(theme::outline())
            .cursor_pointer()
            .focus(|s| s.border_color(theme::accent()).bg(theme::surface()))
            .hover(|s| s.bg(theme::surface()))
            .on_click(cx.listener(|shell, _, _, cx| crate::pages::regist_wizard::open(shell, cx)))
            .child(icons::icon(icons::paths::PLUS, 40.0, theme::accent_soft()))
            .child(
                div()
                    .max_w_full()
                    .px(px(theme::SP_3))
                    .text_center()
                    .text_size(px(theme::SIZE_HEADLINE))
                    .text_color(theme::text_primary())
                    .child(t!("bigpicture.agregar")),
            ),
    );
    let accion = todos
        .get(elegido)
        .map_or(t!("bigpicture.agregar"), |d| d.boton().texto());
    (
        div()
            .flex()
            .flex_col()
            .gap(px(theme::SP_6))
            .child(portada)
            .child(fila)
            .into_any_element(),
        accion,
    )
}

fn portada(d: &Dispositivo, modo_streamer: bool) -> AnyElement {
    let (_, estado) = d.estado();
    let modelo = d.modelo().unwrap_or_default();
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_2))
        .min_h(px(180.0))
        .justify_end()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::SP_2))
                .gap(px(theme::SP_3))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .h(px(40.0))
                        .px(px(18.0))
                        .rounded_full()
                        .bg(theme::glass())
                        .border_1()
                        .border_color(theme::outline())
                        .text_size(px(20.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(theme::text_primary())
                        .child(div().size(px(12.0)).rounded_full().bg(d.estado().0.color()))
                        .child(estado),
                )
                // El modelo, en la etiqueta amarilla (como en la maqueta).
                .when(!modelo.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .h(px(40.0))
                            .px(px(18.0))
                            .rounded_full()
                            .bg(theme::etiqueta())
                            .text_size(px(20.0))
                            .font_weight(FontWeight(700.0))
                            .text_color(theme::etiqueta_texto())
                            .child(modelo),
                    )
                }),
        )
        .child(
            div()
                .text_size(px(112.0))
                .line_height(px(112.0))
                .font_family(theme::FONT_DISPLAY)
                .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                .text_color(theme::text_primary())
                .child(d.nombre()),
        )
        .child(
            div()
                .text_size(px(30.0))
                .font_weight(FontWeight(500.0))
                .text_color(theme::text_primary())
                .child(d.linea()),
        )
        .child(
            div()
                .text_size(px(20.0))
                .text_color(theme::text_secondary())
                .child(d.detalle(modo_streamer)),
        )
        .into_any_element()
}

fn vacio() -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(theme::SP_6))
        .min_h(px(180.0))
        .when(crate::mascota::en_pantallas(), |el| {
            el.child(crate::mascota::imagen(
                crate::mascota::Pose::Cuerpo,
                150.0,
                150.0,
            ))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme::SP_2))
                .child(
                    div()
                        .text_size(px(theme::SIZE_DISPLAY))
                        .font_family(theme::FONT_DISPLAY)
                        .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                        .text_color(theme::text_primary())
                        .child(t!("bigpicture.sin_consolas")),
                )
                .child(
                    div()
                        .text_size(px(theme::SIZE_TITLE))
                        .text_color(theme::text_secondary())
                        .child(t!("bigpicture.sin_consolas_desc")),
                ),
        )
        .into_any_element()
}

fn tarjeta(
    i: usize,
    d: &Dispositivo,
    con_foco: bool,
    foco: gpui::FocusHandle,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let (lado, alto) = if con_foco {
        (340.0, 340.0)
    } else {
        (280.0, 300.0)
    };
    let (de_estado, estado) = d.estado();
    let punto = de_estado.color();
    let usar = d.clone();
    div()
        .id(("bp-tarjeta", i))
        .track_focus(&foco)
        .w(px(lado))
        .h(px(alto))
        .flex_none()
        .flex()
        .flex_col()
        .items_start()
        .justify_between()
        .p(px(26.0))
        .rounded(px(24.0))
        .cursor_pointer()
        .bg(if con_foco {
            theme::surface2().opacity(0.95)
        } else {
            theme::surface().opacity(0.85)
        })
        .border(px(4.0))
        .border_color(if con_foco {
            theme::accent()
        } else {
            gpui::transparent_black()
        })
        .focus(|s| s.border_color(theme::accent()))
        .hover(|s| s.bg(theme::surface2()))
        .on_click(cx.listener(move |shell, _, _, cx| usar.usar(shell, cx)))
        .child(
            div()
                .size(px(84.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(18.0))
                .bg(theme::surface2())
                .child(crate::pages::portada::icono(d, 50.0)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .min_w_0()
                .max_w_full()
                .child(
                    div()
                        .truncate()
                        .text_size(px(28.0))
                        .font_weight(FontWeight(700.0))
                        .text_color(theme::text_primary())
                        .child(d.nombre()),
                )
                // Extra: el estado se parte en dos líneas como mucho («பதிவுசெய்யப்படவில்லை»,
                // «Hali ya kupumzika»): antes se salía de la tarjeta.
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::SP_2))
                        .text_size(px(20.0))
                        .text_color(theme::text_secondary())
                        .child(div().flex_none().size(px(10.0)).rounded_full().bg(punto))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .line_clamp(2)
                                .text_ellipsis()
                                .child(estado),
                        ),
                ),
        )
        .into_any_element()
}

// -- Clips --------------------------------------------------------------------

fn clips(
    shell: &mut AppShell,
    enfocar: bool,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let lista = crate::clips_recientes::lista(shell, cx);
    if lista.is_empty() {
        // Nada que enfocar: que el foco no quede en una tarjeta de otra pestaña.
        if enfocar {
            window.blur();
        }
        return div()
            .flex()
            .items_center()
            .gap(px(theme::SP_6))
            .when(crate::mascota::en_pantallas(), |el| {
                el.child(crate::mascota::imagen(
                    crate::mascota::Pose::Cuerpo,
                    150.0,
                    150.0,
                ))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SP_2))
                    .child(
                        div()
                            .text_size(px(theme::SIZE_DISPLAY))
                            .font_family(theme::FONT_DISPLAY)
                            .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                            .text_color(theme::text_primary())
                            .child(t!("bigpicture.sin_clips")),
                    )
                    .child(
                        div()
                            .text_size(px(theme::SIZE_TITLE))
                            .text_color(theme::text_secondary())
                            .child(t!("bigpicture.sin_clips_desc")),
                    ),
            )
            .into_any_element();
    }
    let Some(estado) = shell.big_picture.as_mut() else {
        return div().into_any_element();
    };
    let focos: Vec<gpui::FocusHandle> = (0..lista.len().min(CLIPS))
        .map(|i| estado.focos.de(FOCO_CLIP + i, cx))
        .collect();
    if enfocar {
        if let Some(f) = focos.first() {
            enfocar_en(f.clone(), window, cx);
        }
    }
    let mut fila = div().flex().flex_wrap().gap(px(theme::SP_5));
    for (i, c) in lista.iter().take(CLIPS).enumerate() {
        fila = fila.child(crate::pages::portada::miniatura_clip_con(
            ("bp-clip", i),
            c,
            320.0,
            Some(focos[i].clone()),
            cx,
        ));
    }
    fila.into_any_element()
}

// -- Ajustes ------------------------------------------------------------------

fn ajustes(
    shell: &mut AppShell,
    enfocar: bool,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let actual = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        modo_actual(&s)
    };
    let Some(estado) = shell.big_picture.as_mut() else {
        return div().into_any_element();
    };
    let focos: Vec<gpui::FocusHandle> = (0..Modo::TODOS.len())
        .map(|i| estado.focos.de(FOCO_MODO + i, cx))
        .collect();
    let foco_todos = estado.focos.de(FOCO_TODOS_AJUSTES, cx);
    let foco_salir = estado.focos.de(FOCO_SALIR, cx);
    if enfocar {
        let i = actual
            .and_then(|m| Modo::TODOS.iter().position(|x| *x == m))
            .unwrap_or(1);
        enfocar_en(focos[i].clone(), window, cx);
    }
    let tarjetas: Vec<AnyElement> = Modo::TODOS
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let elegido = actual == Some(m);
            div()
                .id(("bp-modo", i))
                .track_focus(&focos[i])
                .w(px(300.0))
                .flex()
                .flex_col()
                .gap(px(theme::SP_2))
                .p(px(theme::SP_5))
                .rounded(px(theme::RADIUS_LG))
                .cursor_pointer()
                .bg(if elegido {
                    theme::surface2()
                } else {
                    theme::surface()
                })
                .border_2()
                .border_color(if elegido {
                    theme::accent_soft()
                } else {
                    gpui::transparent_black()
                })
                .focus(|s| s.border_color(theme::accent()))
                .hover(|s| s.bg(theme::surface2()))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    let r = shell
                        .backend
                        .settings()
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .update(|s| aplicar_modo(s, m));
                    if let Err(e) = r {
                        tracing::warn!("big picture: could not save the stream mode: {e}");
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .when(elegido, |el| {
                            el.child(icons::icon(icons::paths::CHECK, 20.0, theme::accent_soft()))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(theme::SIZE_TITLE))
                                .font_family(theme::FONT_DISPLAY)
                                .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                                .text_color(theme::text_primary())
                                .child(m.nombre()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(theme::SIZE_BODY))
                        .text_color(theme::text_secondary())
                        .child(m.resumen()),
                )
                .child(
                    div()
                        .text_size(px(theme::SIZE_BODY))
                        .text_color(theme::accent_soft())
                        .child(m.linea()),
                )
                .into_any_element()
        })
        .collect();
    let boton =
        |id: &'static str, foco: &gpui::FocusHandle, icono: &'static str, texto: &'static str| {
            div()
                .id(id)
                .track_focus(foco)
                .flex()
                .items_center()
                .gap(px(theme::SP_3))
                .px(px(theme::SP_5))
                .py(px(theme::SP_4))
                .rounded(px(theme::RADIUS_LG))
                .cursor_pointer()
                .bg(theme::surface())
                .border_2()
                .border_color(gpui::transparent_black())
                .focus(|s| s.border_color(theme::accent()))
                .hover(|s| s.bg(theme::surface2()))
                .child(icons::icon(icono, 22.0, theme::accent_soft()))
                .child(
                    div()
                        .text_size(px(theme::SIZE_HEADLINE))
                        .text_color(theme::text_primary())
                        .child(texto),
                )
        };
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_6))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme::SP_3))
                .child(
                    div()
                        .text_size(px(theme::SIZE_TITLE))
                        .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                        .text_color(theme::text_primary())
                        .child(t!("ajustes.modo")),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(theme::SP_5))
                        .children(tarjetas),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme::SP_4))
                .child(
                    boton(
                        "bp-todos-ajustes",
                        &foco_todos,
                        icons::paths::SETTINGS,
                        t!("bigpicture.todos_ajustes"),
                    )
                    .on_click(cx.listener(|shell, _, window, cx| {
                        salir(shell, window, cx);
                        shell.navigate(Route::Settings, cx);
                    })),
                )
                .child(
                    boton(
                        "bp-salir",
                        &foco_salir,
                        icons::paths::MAXIMIZE_BP,
                        t!("bigpicture.salir"),
                    )
                    .on_click(cx.listener(|shell, _, window, cx| salir(shell, window, cx))),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_grupos_de_focos_no_se_pisan() {
        // Hasta 60 dispositivos, 100 clips como mucho (se muestran 12) y 3 modos.
        const { assert!(FOCO_TARJETA + 60 <= FOCO_AGREGAR) };
        const { assert!(FOCO_CLIP + CLIPS <= FOCO_MODO) };
        const { assert!(FOCO_MODO + Modo::TODOS.len() <= FOCO_TODOS_AJUSTES) };
        assert_ne!(FOCO_TODOS_AJUSTES, FOCO_SALIR);
        assert_eq!(PESTANAS.len(), 3);
    }
}
