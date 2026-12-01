//! Extra: la barra lateral del rediseño: el ajolote y «Axolot», las secciones, «Recientes»
//! (lo último que jugaste), el botón de perfil con su menú hacia arriba y, abajo del todo,
//! «Acerca de» con la versión. Arriba del perfil, la versión nueva cuando hay una
//! ([`crate::actualizacion`]).

use chiaki_i18n::t;
use gpui::{
    deferred, div, prelude::FluentBuilder as _, px, AnyElement, Context, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    StyledImage as _, Styled, Window,
};

use crate::app::{AppShell, Route};
use crate::components::{ToastData, ToastKind};
use crate::icons;
use crate::mascota::{self, Pose};
use crate::perfiles::{self, Perfil};
use crate::recientes::{self, Reciente};
use crate::theme;

/// Ancho de la barra.
pub const ANCHO: f32 = 232.0;

/// El ícono del perfil en un círculo con su color: su imagen o su ajolote. Si la imagen ya no
/// está (o no se puede leer), el ajolote con gorrito.
pub fn avatar(p: &Perfil, lado: f32) -> gpui::Div {
    let pelaje = p.pelaje();
    let tema = mascota::tema_actual();
    let ajolote = move |pose: Pose| {
        // Entero, el ajolote es más alto que ancho: un poco más grande para que se vea igual.
        let escala = if pose == Pose::Cuerpo { 0.8 } else { 0.72 };
        mascota::imagen_con(pose, tema, pelaje, lado * escala, lado * escala).into_any_element()
    };
    let dentro = match &p.icono {
        perfiles::Icono::Imagen(nombre) => match crate::avatares::ruta(nombre) {
            Some(ruta) => gpui::img(ruta)
                .size(px(lado - 4.0))
                .flex_none()
                .rounded_full()
                .object_fit(gpui::ObjectFit::Cover)
                .with_fallback(move || ajolote(Pose::Cabeza))
                .into_any_element(),
            None => ajolote(Pose::Cabeza),
        },
        perfiles::Icono::Ajolote(pose) => ajolote(*pose),
    };
    // El color del aro es el del ajolote del perfil (lo elige cada uno); el fondo, ese mismo
    // color pero muy oscuro, como en la maqueta.
    let aro: gpui::Hsla = gpui::rgb(pelaje.halo).into();
    let fondo = gpui::Hsla { s: aro.s * 0.5, l: 0.13, a: 1.0, ..aro };
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(lado))
        .rounded_full()
        .overflow_hidden()
        .bg(fondo)
        .border(px(if lado >= 100.0 { 4.0 } else { 2.0 }))
        .border_color(aro)
        .when(p.invitado, |el| el.opacity(0.85))
        .child(dentro)
}

fn icono_reciente(r: &Reciente) -> &'static str {
    match r.clase {
        recientes::Clase::Ps5 => icons::paths::CONSOLA_VERTICAL,
        recientes::Clase::Ps4 => icons::paths::CONSOLA_PLANA,
        recientes::Clase::Xbox => icons::paths::CONSOLA_CAJA,
        recientes::Clase::Captura => icons::paths::CAPTURA,
        recientes::Clase::Ps3 => icons::paths::CONSOLA_CURVA,
    }
}

/// Juega lo de «Recientes»: si está en Inicio ahora, como su botón grande; si no, lo avisa.
fn jugar_reciente(shell: &mut AppShell, id: &str, nombre: &str, cx: &mut Context<AppShell>) {
    let d = crate::dispositivos::todos(shell, cx)
        .into_iter()
        .find(|d| d.id == id);
    match d {
        Some(d) => d.usar(shell, cx),
        None => shell.push_toast(
            ToastData::new(ToastKind::Warn, t!("barra.no_disponible", nombre = nombre))
                .message(t!("barra.no_disponible_desc")),
            cx,
        ),
    }
}

fn fila_seccion(
    i: usize,
    ruta: Route,
    icono: &'static str,
    texto: &'static str,
    activa: bool,
    shell: &AppShell,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let foco = shell.rail_focus[i].clone();
    div()
        .id(("barra-seccion", i))
        .flex()
        .items_center()
        .gap(px(theme::SP_3))
        .w_full()
        // Extra: 48 en modo táctil (`crate::tactil`).
        .h(px(crate::tactil::alto(40.0)))
        .px(px(theme::SP_3))
        .rounded(px(theme::RADIUS_MD))
        .cursor_pointer()
        .text_color(if activa {
            theme::text_primary()
        } else {
            theme::text_secondary()
        })
        .when(activa, |el| el.bg(theme::surface2()))
        .when(!activa, |el| {
            el.hover(|s| s.bg(theme::surface()).text_color(theme::text_primary()))
        })
        .track_focus(&foco)
        .focus(|s| theme::con_foco(s, theme::accent()))
        .child(icons::icon(
            icono,
            18.0,
            if activa {
                theme::accent_soft()
            } else {
                theme::text_secondary()
            },
        ))
        .child(
            div()
                .text_size(px(theme::SIZE_BODY))
                .font_weight(FontWeight(if activa { 600.0 } else { 500.0 }))
                .child(texto),
        )
        .on_click(cx.listener(move |shell, _, _, cx| shell.navigate(ruta.clone(), cx)))
        .into_any_element()
}

fn fila_reciente(i: usize, r: &Reciente, shell: &AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    // Un cuadro de lo último que se jugó ahí (como en la maqueta); si no hay, su ícono.
    let cuadro =
        crate::miniaturas::de_dispositivo(&r.id, chiaki_plus::miniaturas::Medida::Miniatura, shell, cx);
    let id = r.id.clone();
    let nombre = r.nombre.clone();
    let linea = format!(
        "{} · {}",
        r.clase.modelo(),
        crate::pages::inicio::hace(recientes::hace(r.hora))
    );
    div()
        .id(("barra-reciente", i))
        .flex()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .px(px(theme::SP_3))
        .py(px(6.0))
        .rounded(px(theme::RADIUS_MD))
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface()))
        .tab_index(0)
        .focus(|s| theme::con_foco(s, theme::accent()))
        .child(
            div()
                .flex_none()
                .size(px(32.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .overflow_hidden()
                .bg(theme::surface2())
                .child(match cuadro {
                    Some(cuadro) => {
                        let icono = icono_reciente(r);
                        gpui::img(cuadro)
                            .size_full()
                            .object_fit(gpui::ObjectFit::Cover)
                            .with_fallback(move || {
                                icons::icon(icono, 18.0, theme::accent_soft()).into_any_element()
                            })
                            .into_any_element()
                    }
                    None => icons::icon(icono_reciente(r), 18.0, theme::accent_soft()).into_any_element(),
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
                        .child(r.nombre.clone()),
                )
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(linea),
                ),
        )
        .on_click(cx.listener(move |shell, _, _, cx| jugar_reciente(shell, &id, &nombre, cx)))
        .into_any_element()
}

/// El menú de perfiles, hacia arriba del botón.
fn menu_perfiles(
    shell: &mut AppShell,
    actual: &Perfil,
    todos: &[Perfil],
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let otros: Vec<&Perfil> = todos.iter().filter(|p| p.nombre != actual.nombre).collect();
    let mut menu = div()
        .id("barra-menu-perfil")
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(60.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .p(px(6.0))
        .rounded(px(12.0))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::outline())
        .shadow_lg()
        .on_mouse_down_out(cx.listener(|shell, _, _, cx| {
            shell.menu_perfil = false;
            cx.notify();
        }))
        .child(
            div()
                .px(px(8.0))
                .pt(px(6.0))
                .pb(px(4.0))
                .text_size(px(theme::SIZE_CAPTION))
                .font_weight(FontWeight(600.0))
                .text_color(theme::text_secondary())
                .child(t!("barra.cambiar_perfil_pregunta")),
        );
    if otros.is_empty() {
        menu = menu.child(
            div()
                .px(px(8.0))
                .py(px(6.0))
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::text_secondary())
                .child(t!("barra.sin_otros_perfiles")),
        );
    }
    for (i, p) in otros.iter().enumerate() {
        let foco = shell.focos_menu_perfil.de(i, cx);
        let perfil = Perfil::clone(p);
        menu = menu.child(
            div()
                .id(("barra-perfil", i))
                .flex()
                .items_center()
                .gap(px(10.0))
                .p(px(8.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .hover(|s| s.bg(theme::surface2()))
                .track_focus(&foco)
                .focus(|s| theme::con_foco(s, theme::accent()))
                .child(avatar(p, 30.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_color(theme::text_primary())
                        .child(p.visible.clone()),
                )
                .on_click(cx.listener(move |shell, _, _, cx| {
                    shell.menu_perfil = false;
                    crate::pages::quien_juega::desde_menu(shell, &perfil, cx);
                })),
        );
    }
    let foco_admin = shell.focos_menu_perfil.de(otros.len(), cx);
    menu = menu
        .child(div().h(px(1.0)).my(px(4.0)).bg(theme::outline()))
        .child(
            div()
                .id("barra-administrar-perfiles")
                .flex()
                .items_center()
                .gap(px(10.0))
                .p(px(8.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .font_weight(FontWeight(600.0))
                .text_color(theme::accent_soft())
                .hover(|s| s.bg(theme::surface2()))
                .track_focus(&foco_admin)
                .focus(|s| theme::con_foco(s, theme::accent()))
                .child(icons::icon(icons::paths::USERS, 16.0, theme::accent_soft()))
                .child(t!("barra.administrar_perfiles"))
                .on_click(cx.listener(|shell, _, _, cx| {
                    shell.menu_perfil = false;
                    crate::perfiles::administrar(shell, cx);
                })),
        );
    deferred(menu).with_priority(1).into_any_element()
}

/// La barra entera.
pub fn barra(shell: &mut AppShell, _window: &mut Window, cx: &mut Context<AppShell>) -> AnyElement {
    let (recientes, mostrar_recientes, actual, todos) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        (
            recientes::lista(&s),
            s.plus_inicio_ultima(),
            perfiles::perfil_actual(&s),
            perfiles::lista(&s),
        )
    };
    let ruta = shell.route.clone();
    let secciones: Vec<AnyElement> = crate::app::Route::nav_items()
        .into_iter()
        .enumerate()
        .map(|(i, (r, icono, texto))| {
            let activa = r == ruta;
            fila_seccion(i, r, icono, texto, activa, shell, cx)
        })
        .collect();

    let mut col = div()
        .id("barra")
        .w(px(ANCHO))
        .h_full()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(22.0))
        .px(px(14.0))
        .pt(px(theme::SP_5))
        .pb(px(theme::SP_4))
        .bg(theme::sidebar())
        .border_r_1()
        .border_color(theme::hairline())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .px(px(theme::SP_2))
                .child(mascota::imagen(Pose::Cabeza, mascota::TAM_MENU.0, mascota::TAM_MENU.1))
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_family(theme::FONT_DISPLAY)
                        .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                        .text_color(theme::text_primary())
                        .child("Axolot"),
                ),
        )
        .child(div().flex().flex_col().gap(px(2.0)).children(secciones));

    if mostrar_recientes && !recientes.is_empty() {
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .min_h_0()
                .overflow_hidden()
                .child(
                    div()
                        .px(px(theme::SP_3))
                        .pb(px(6.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(theme::text_secondary())
                        .child(t!("barra.recientes")),
                )
                .children(
                    recientes
                        .iter()
                        .enumerate()
                        .map(|(i, r)| fila_reciente(i, r, shell, cx)),
                ),
        );
    }

    let abierto = shell.menu_perfil;
    let foco_boton = shell.foco_perfil.clone();
    let menu = abierto.then(|| menu_perfiles(shell, &actual, &todos, cx));
    let boton = div()
        .id("barra-perfil-boton")
        .flex()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(if abierto {
            theme::accent()
        } else {
            theme::hairline()
        })
        .bg(theme::surface())
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface2()))
        .track_focus(&foco_boton)
        .focus(|s| theme::con_foco(s, theme::accent()))
        .child(avatar(&actual, 36.0))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .font_weight(FontWeight(600.0))
                        .text_color(theme::text_primary())
                        .child(actual.visible.clone()),
                )
                .child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(t!("barra.cambiar_perfil")),
                ),
        )
        .child(icons::icon(
            if abierto {
                icons::paths::CHEVRON_DOWN
            } else {
                icons::paths::CHEVRON_UP
            },
            16.0,
            theme::text_secondary(),
        ))
        .on_click(cx.listener(|shell, _, window, cx| {
            shell.menu_perfil = !shell.menu_perfil;
            if shell.menu_perfil {
                // Con el teclado o el mando, el foco entra al menú.
                shell.focos_menu_perfil.de(0, cx).focus(window);
            }
            cx.notify();
        }));

    let actualizacion = crate::actualizacion::tarjeta(shell, cx);
    col.child(div().flex_1().min_h_0())
        .children(actualizacion)
        .child(div().relative().w_full().child(boton).children(menu))
        // Extra (rediseño): Big Picture (pantalla completa para la tele, con el mando).
        .child(
            div()
                .id("barra-big-picture")
                // Como en la maqueta: un botón de 44 px, centrado, con el fondo de las tarjetas y
                // la tele en rosa.
                .flex()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .w_full()
                .h(px(44.0))
                .mt(px(theme::SP_2))
                .rounded(px(12.0))
                .border_1()
                .border_color(theme::outline())
                .bg(theme::surface())
                .cursor_pointer()
                .tab_index(0)
                .hover(|s| s.bg(theme::surface2()))
                .focus(|s| theme::con_foco(s, theme::accent()))
                .child(icons::icon(icons::paths::MAXIMIZE_BP, 18.0, theme::accent_soft()))
                .child(
                    div()
                        .font_weight(FontWeight(600.0))
                        .text_color(theme::text_primary())
                        .child(t!("bigpicture.boton")),
                )
                .on_click(cx.listener(|shell, _, window, cx| {
                    crate::pages::big_picture::entrar(shell, window, cx)
                })),
        )
        // Extra: «Acerca de» (créditos y licencia AGPL) sigue a un clic.
        .child(
            div()
                .id("barra-acerca")
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(theme::SP_2))
                .py(px(2.0))
                .rounded(px(theme::RADIUS_SM))
                .cursor_pointer()
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(if ruta == Route::Info {
                    theme::text_primary()
                } else {
                    theme::text_secondary()
                })
                .hover(|s| s.text_color(theme::text_primary()))
                .tab_index(0)
                .focus(|s| s.border_1().border_color(theme::accent()))
                .child(icons::icon(
                    icons::paths::INFO,
                    12.0,
                    theme::text_secondary(),
                ))
                .child(format!(
                    "{} · v{}",
                    t!("barra.acerca"),
                    env!("CARGO_PKG_VERSION")
                ))
                .on_click(cx.listener(|shell, _, _, cx| shell.navigate(Route::Info, cx))),
        )
        .into_any_element()
}
