//! Extra: bienvenida del primer arranque. Antes de usar Axolot por primera vez pide, paso a paso,
//! el idioma, el estilo (tema, color del ajolote y fondo de Inicio), cómo se juega (qué hacer
//! al abrir, el mando del PC con la capturadora y despertar la consola) y si guardar un clip solo
//! al reírse o gritar (momentos automáticos, apagados si no se dice que sí). Cada elección se aplica
//! y se guarda al momento; «Saltar» deja lo que haya. Se marca hecha con `plus/bienvenida_hecha`
//! y se puede repetir desde Ajustes › Extras › Apariencia.
//!
//! Teclado: ← → (o ↑ ↓) cambian la elección principal del paso, Enter sigue y Esc vuelve atrás.

use chiaki_i18n::t;
use chiaki_settings::settings::Settings;
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, ElementId, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled,
};

use crate::app::AppShell;
use crate::components::{Button, ButtonVariant, Toggle};
use crate::{icons, theme};

/// Pasos: idioma, estilo, cómo juegas, reacciones y listo.
pub const PASOS: u8 = 5;

/// Valores de «Al abrir Axolot» (`plus/al_abrir`).
const AL_ABRIR: [&str; 3] = ["inicio", "capturadora", "ultima"];

/// ¿Hay que enseñar la bienvenida al arrancar?
pub fn pendiente(s: &Settings) -> bool {
    !s.plus_bienvenida_hecha()
}

fn guardar(shell: &mut AppShell, cx: &mut Context<AppShell>, f: impl FnOnce(&mut Settings)) {
    let r = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update(f);
    if let Err(e) = r {
        tracing::warn!("welcome: could not save settings: {e}");
    }
    cx.notify();
}

/// Idiomas a elegir: «auto» (el de Windows) y los que hay.
fn idiomas() -> Vec<(String, String)> {
    let mut v = vec![("auto".to_owned(), crate::plus::idioma_automatico().to_owned())];
    v.extend(
        chiaki_i18n::idiomas()
            .iter()
            .map(|i| (i.id.to_owned(), i.nombre.clone())),
    );
    v
}

fn idioma_guardado(shell: &AppShell) -> String {
    let s = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .plus_idioma();
    if s.trim().is_empty() {
        "auto".to_owned()
    } else {
        s
    }
}

fn al_abrir_guardado(shell: &AppShell) -> String {
    let s = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .plus_al_abrir();
    if AL_ABRIR.contains(&s.as_str()) {
        s
    } else {
        "inicio".to_owned()
    }
}

fn nombre_al_abrir(id: &str) -> &'static str {
    match id {
        "capturadora" => t!("settings.extras.open_capture"),
        "ultima" => t!("settings.extras.open_last"),
        _ => t!("settings.extras.open_home"),
    }
}

fn elegir_idioma(shell: &mut AppShell, id: &str, cx: &mut Context<AppShell>) {
    chiaki_i18n::usar(id);
    let guardado = if id == "auto" {
        String::new()
    } else {
        id.to_owned()
    };
    guardar(shell, cx, |s| s.set_plus_idioma(guardado));
}

fn elegir_tema(shell: &mut AppShell, id: &str, cx: &mut Context<AppShell>) {
    theme::usar(id);
    let id = id.to_owned();
    guardar(shell, cx, |s| s.set_plus_tema(id));
}

fn elegir_ajolote(shell: &mut AppShell, id: &str, cx: &mut Context<AppShell>) {
    crate::mascota::usar(id);
    let guardado = if id == crate::mascota::SEGUN_TEMA {
        String::new()
    } else {
        id.to_owned()
    };
    guardar(shell, cx, |s| s.set_plus_ajolote(guardado));
}

fn elegir_fondo(shell: &mut AppShell, id: &str, cx: &mut Context<AppShell>) {
    crate::fondos::usar(id);
    // Extra: a gallery picture is downloaded now (its preview shows meanwhile).
    if let Some(tarea) = crate::fondos::asegurar(true, cx) {
        tarea.detach();
    }
    let id = id.to_owned();
    guardar(shell, cx, |s| s.set_plus_fondo(id));
}

fn elegir_al_abrir(shell: &mut AppShell, id: &str, cx: &mut Context<AppShell>) {
    let id = id.to_owned();
    guardar(shell, cx, |s| s.set_plus_al_abrir(id));
}

fn reacciones_guardadas(shell: &AppShell) -> bool {
    shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .plus_reacciones()
}

/// Sí: momentos automáticos y clips encendidos, y el modelo de sonidos se empieza a bajar.
fn elegir_reacciones(shell: &mut AppShell, si: bool, cx: &mut Context<AppShell>) {
    guardar(shell, cx, |s| {
        s.set_plus_reacciones(si);
        if si {
            s.set_plus_clips(true);
        }
    });
    if si && !cfg!(test) {
        chiaki_plus::sonidos::preparar();
    }
}

/// Abre la bienvenida en el primer paso (desde Ajustes).
pub fn abrir(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    shell.bienvenida = Some(0);
    cx.notify();
}

/// Termina (o salta) la bienvenida: no vuelve a salir al arrancar.
fn terminar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    shell.bienvenida = None;
    guardar(shell, cx, |s| s.set_plus_bienvenida_hecha(true));
    // Extra: ya configurado, ¿agregarlo a Steam? (una sola vez).
    crate::pages::settings::steam::ofrecer(shell, cx);
}

fn ir(shell: &mut AppShell, paso: u8, cx: &mut Context<AppShell>) {
    if paso >= PASOS {
        terminar(shell, cx);
    } else {
        shell.bienvenida = Some(paso);
        cx.notify();
    }
}

/// La opción siguiente/anterior de una lista (con vuelta).
fn vecina<'a>(ids: &'a [&'a str], actual: &str, mas: bool) -> &'a str {
    let n = ids.len();
    let i = ids.iter().position(|x| *x == actual).unwrap_or(0);
    let j = if mas { (i + 1) % n } else { (i + n - 1) % n };
    ids[j]
}

/// Teclas con la bienvenida abierta. `true` = la tecla era suya.
pub fn tecla(shell: &mut AppShell, tecla: &str, cx: &mut Context<AppShell>) -> bool {
    let Some(paso) = shell.bienvenida else {
        return false;
    };
    let mas = match tecla {
        "right" | "down" => Some(true),
        "left" | "up" => Some(false),
        _ => None,
    };
    match tecla {
        "enter" => ir(shell, paso + 1, cx),
        "escape" | "backspace" => {
            if paso > 0 {
                ir(shell, paso - 1, cx);
            }
        }
        _ => match (paso, mas) {
            (0, Some(mas)) => {
                let lista = idiomas();
                let ids: Vec<&str> = lista.iter().map(|(id, _)| id.as_str()).collect();
                let actual = idioma_guardado(shell);
                let nuevo = vecina(&ids, &actual, mas).to_owned();
                elegir_idioma(shell, &nuevo, cx);
            }
            (1, Some(mas)) => {
                let ids: Vec<&str> = theme::paletas().iter().map(|p| p.id).collect();
                let nuevo = vecina(&ids, theme::actual().id, mas).to_owned();
                elegir_tema(shell, &nuevo, cx);
            }
            (2, Some(mas)) => {
                let actual = al_abrir_guardado(shell);
                let nuevo = vecina(&AL_ABRIR, &actual, mas).to_owned();
                elegir_al_abrir(shell, &nuevo, cx);
            }
            (3, Some(_)) => {
                let si = !reacciones_guardadas(shell);
                elegir_reacciones(shell, si, cx);
            }
            // En el último paso las flechas no hacen nada; Tab, letras… siguen su camino.
            _ => return mas.is_some(),
        },
    }
    true
}

/// Una opción para elegir (borde del color de acento y ✓ si es la elegida).
fn opcion(
    id: impl Into<ElementId>,
    elegida: bool,
    contenido: impl IntoElement,
    cx: &mut Context<AppShell>,
    al_elegir: impl Fn(&mut AppShell, &mut Context<AppShell>) + 'static,
) -> gpui::AnyElement {
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap_2()
        .px(px(theme::SP_4))
        .py(px(theme::SP_3))
        .rounded(px(theme::RADIUS_MD))
        .bg(if elegida {
            theme::accent().opacity(0.16)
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
        .hover(|s| s.border_color(theme::accent()))
        .on_click(cx.listener(move |shell, _ev, _w, cx| al_elegir(shell, cx)))
        .child(contenido)
        .when(elegida, |el| {
            el.child(icons::icon(icons::paths::CHECK, 16.0, theme::accent()))
        })
        .into_any_element()
}

fn texto(s: impl Into<SharedString>) -> gpui::Div {
    div().child(s.into())
}

fn paso_idioma(shell: &AppShell, cx: &mut Context<AppShell>) -> gpui::AnyElement {
    let actual = idioma_guardado(shell);
    div()
        .flex()
        .flex_wrap()
        .gap_3()
        .children(idiomas().into_iter().map(|(id, nombre)| {
            let elegida = id == actual;
            let clave = id.clone();
            opcion(
                SharedString::from(format!("bienvenida-idioma-{id}")),
                elegida,
                texto(nombre).text_size(px(theme::SIZE_HEADLINE)),
                cx,
                move |shell, cx| elegir_idioma(shell, &clave, cx),
            )
        }))
        .into_any_element()
}

/// Muestra de un tema: su fondo con una franja del color de acento.
fn muestra(p: &theme::Paleta) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .w(px(44.0))
        .h(px(28.0))
        .rounded(px(theme::RADIUS_SM))
        .overflow_hidden()
        .border_1()
        .border_color(theme::hairline())
        .child(div().flex_1().bg(p.bg))
        .child(div().w(px(12.0)).bg(p.surface2))
        .child(div().w(px(12.0)).bg(p.accent))
}

fn paso_estilo(cx: &mut Context<AppShell>) -> gpui::AnyElement {
    use crate::mascota::{self, Pose};
    let tema = theme::actual().id;
    let fondo = crate::fondos::actual().id;
    let tema_hex = chiaki_settings::temas::buscar(tema);
    let ajolote = mascota::elegido_id();
    // Extra: «Según el tema» y cada color, cada uno con su ajolote.
    let mut colores = vec![(
        mascota::SEGUN_TEMA,
        t!("mascot.by_theme"),
        mascota::buscar(tema_hex.ajolote),
    )];
    colores.extend(
        mascota::PELAJES
            .iter()
            .map(|p| (p.id, chiaki_i18n::t(p.nombre), p)),
    );
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .children(theme::paletas().iter().map(|p| {
                    let id = p.id;
                    opcion(
                        SharedString::from(format!("bienvenida-tema-{id}")),
                        id == tema,
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            // Extra: el ajolote de ese tema.
                            .child(mascota::imagen_de(
                                Pose::Cabeza,
                                chiaki_settings::temas::buscar(id),
                                40.0,
                                26.0,
                            ))
                            .child(muestra(p))
                            .child(texto(p.nombre_visible())),
                        cx,
                        move |shell, cx| elegir_tema(shell, id, cx),
                    )
                })),
        )
        .child(
            texto(t!("mascot.color"))
                .text_size(px(theme::SIZE_HEADLINE))
                .font_weight(FontWeight(theme::WEIGHT_HEADLINE)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(colores.into_iter().map(|(id, nombre, pelaje)| {
                    opcion(
                        SharedString::from(format!("bienvenida-ajolote-{id}")),
                        id == ajolote,
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(mascota::imagen_con(Pose::Cabeza, tema_hex, pelaje, 40.0, 26.0))
                            .child(texto(nombre)),
                        cx,
                        move |shell, cx| elegir_ajolote(shell, id, cx),
                    )
                })),
        )
        .child(
            texto(t!("settings.extras.background"))
                .text_size(px(theme::SIZE_HEADLINE))
                .font_weight(FontWeight(theme::WEIGHT_HEADLINE)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(crate::fondos::todos().into_iter().map(|f| {
                    let id = f.id;
                    opcion(
                        SharedString::from(format!("bienvenida-fondo-{id}")),
                        id == fondo,
                        texto(f.nombre_visible()),
                        cx,
                        move |shell, cx| elegir_fondo(shell, id, cx),
                    )
                })),
        )
        .into_any_element()
}

/// Fila con interruptor: título, explicación y el interruptor a la derecha.
fn fila_interruptor(
    id: &'static str,
    titulo: &'static str,
    detalle: &'static str,
    activo: bool,
    cx: &mut Context<AppShell>,
    cambiar: impl Fn(&mut Settings, bool) + 'static,
) -> gpui::AnyElement {
    let shell = cx.entity().downgrade();
    let cambiar = std::rc::Rc::new(cambiar);
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(texto(titulo).font_weight(FontWeight(theme::WEIGHT_HEADLINE)))
                .child(
                    texto(detalle)
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary()),
                ),
        )
        .child(Toggle::new(id, activo).on_change(move |on, _w, cx| {
            let cambiar = cambiar.clone();
            let _ = shell.update(cx, |shell, cx| guardar(shell, cx, |s| cambiar(s, on)));
        }))
        .into_any_element()
}

fn paso_juego(shell: &AppShell, cx: &mut Context<AppShell>) -> gpui::AnyElement {
    let al_abrir = al_abrir_guardado(shell);
    let (mando, despertar) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        (s.plus_mando_remoto(), s.plus_despertar_al_abrir())
    };
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            texto(t!("settings.extras.open_on_start"))
                .text_size(px(theme::SIZE_HEADLINE))
                .font_weight(FontWeight(theme::WEIGHT_HEADLINE)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .children(AL_ABRIR.iter().map(|&id| {
                    opcion(
                        SharedString::from(format!("bienvenida-al-abrir-{id}")),
                        id == al_abrir,
                        texto(nombre_al_abrir(id)),
                        cx,
                        move |shell, cx| elegir_al_abrir(shell, id, cx),
                    )
                })),
        )
        .child(fila_interruptor(
            "bienvenida-mando-remoto",
            t!("settings.extras.remote_controller"),
            t!("settings.extras.remote_controller_desc"),
            mando,
            cx,
            |s, on| s.set_plus_mando_remoto(on),
        ))
        .child(fila_interruptor(
            "bienvenida-despertar",
            t!("settings.extras.wake_on_start"),
            t!("settings.extras.wake_on_start_desc"),
            despertar,
            cx,
            |s, on| s.set_plus_despertar_al_abrir(on),
        ))
        .into_any_element()
}

fn paso_reacciones(shell: &AppShell, cx: &mut Context<AppShell>) -> gpui::AnyElement {
    let si = reacciones_guardadas(shell);
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(opcion(
            "bienvenida-reacciones-si",
            si,
            texto(t!("welcome.clips_yes")),
            cx,
            |shell, cx| elegir_reacciones(shell, true, cx),
        ))
        .child(opcion(
            "bienvenida-reacciones-no",
            !si,
            texto(t!("welcome.clips_no")),
            cx,
            |shell, cx| elegir_reacciones(shell, false, cx),
        ))
        .child(
            texto(t!("welcome.clips_note"))
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::text_secondary()),
        )
        .into_any_element()
}

fn paso_listo(shell: &AppShell) -> gpui::AnyElement {
    let idioma = chiaki_i18n::actual().nombre.clone();
    let linea = |s: String| {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(icons::icon(icons::paths::CHECK, 16.0, theme::accent()))
            .child(texto(s))
    };
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(linea(t!("welcome.summary_language", name = idioma)))
        .child(linea(t!(
            "welcome.summary_theme",
            name = theme::actual().nombre_visible()
        )))
        .child(linea(t!(
            "welcome.summary_open",
            name = nombre_al_abrir(&al_abrir_guardado(shell))
        )))
        .child(linea(t!(
            "welcome.summary_video",
            detail = video_del_equipo(shell)
        )))
        .child(linea(
            if reacciones_guardadas(shell) {
                t!("welcome.summary_reactions_on")
            } else {
                t!("welcome.summary_reactions_off")
            }
            .to_owned(),
        ))
        .into_any_element()
}

/// El video que quedó para este PC (Axolot lo ajusta solo al abrir, ver
/// `plus::ajustes_del_equipo`) y con qué GPU.
fn video_del_equipo(shell: &AppShell) -> String {
    let s = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut v = crate::plus::resumen_video(
        s.resolution_local_ps5(),
        s.fps_local_ps5(),
        s.codec_local_ps5(),
    );
    if let Some(g) = &chiaki_nvidia::resumen::resumen().gpu {
        v.push_str(&format!(" ({})", g.nombre));
    }
    v
}

/// Puntos de avance (el paso actual, alargado).
fn puntos(paso: u8) -> gpui::Div {
    div().flex().gap_1().children((0..PASOS).map(|i| {
        div()
            .h(px(6.0))
            .w(px(if i == paso { 22.0 } else { 6.0 }))
            .rounded(px(3.0))
            .bg(if i <= paso {
                theme::accent()
            } else {
                theme::surface2()
            })
    }))
}

/// La capa de la bienvenida (encima de todo menos avisos y diálogos).
pub fn capa(shell: &mut AppShell, paso: u8, cx: &mut Context<AppShell>) -> gpui::AnyElement {
    let paso = paso.min(PASOS - 1);
    let (titulo, detalle, cuerpo) = match paso {
        0 => (
            t!("welcome.language_title"),
            t!("welcome.language_desc"),
            paso_idioma(shell, cx),
        ),
        1 => (
            t!("welcome.theme_title"),
            t!("welcome.theme_desc"),
            paso_estilo(cx),
        ),
        2 => (
            t!("welcome.play_title"),
            t!("welcome.play_desc"),
            paso_juego(shell, cx),
        ),
        3 => (
            t!("welcome.clips_title"),
            t!("welcome.clips_desc"),
            paso_reacciones(shell, cx),
        ),
        _ => (
            t!("welcome.done_title"),
            t!("welcome.done_desc"),
            paso_listo(shell),
        ),
    };
    let ultimo = paso + 1 == PASOS;
    let botones = div()
        .flex()
        .items_center()
        .gap_2()
        .when(!ultimo, |el| {
            el.child(
                Button::new("bienvenida-saltar", t!("welcome.skip"))
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|shell, _ev, _w, cx| terminar(shell, cx))),
            )
        })
        .when(paso > 0, |el| {
            el.child(
                Button::new("bienvenida-atras", t!("welcome.back"))
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(move |shell, _ev, _w, cx| ir(shell, paso - 1, cx))),
            )
        })
        .child(
            Button::new(
                "bienvenida-seguir",
                if ultimo {
                    t!("welcome.start")
                } else {
                    t!("welcome.next")
                },
            )
            .variant(ButtonVariant::Primary)
            .on_click(cx.listener(move |shell, _ev, _w, cx| ir(shell, paso + 1, cx))),
        );

    div()
        .id("bienvenida")
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        // El margen va aquí y no en la tarjeta: con margen propio, su alto máximo (todo el
        // alto de la ventana) más el margen se salía por abajo y cortaba los botones.
        .p(px(theme::SP_5))
        .bg(theme::bg())
        .child(
            div()
                .id("bienvenida-tarjeta")
                .flex()
                .flex_col()
                .gap_5()
                .w_full()
                .max_w(px(760.0))
                .max_h_full()
                .overflow_hidden()
                .p(px(theme::SP_6))
                .rounded(px(theme::RADIUS_LG))
                .bg(theme::surface())
                .border_1()
                .border_color(theme::outline())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        // Extra: el ajolote con los colores del tema (cambia al elegir otro).
                        .child(crate::mascota::imagen(crate::mascota::Pose::Cuerpo, 88.0, 88.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_3()
                                        .child(puntos(paso))
                                        .child(
                                            texto(t!("welcome.step", n = paso + 1, total = PASOS))
                                                .text_size(px(theme::SIZE_CAPTION))
                                                .text_color(theme::text_secondary()),
                                        ),
                                )
                                .child(
                                    texto(titulo)
                                        .text_size(px(theme::SIZE_DISPLAY))
                                        .font_family(theme::FONT_DISPLAY)
                                        .font_weight(FontWeight(theme::WEIGHT_DISPLAY)),
                                )
                                .child(texto(detalle).text_color(theme::text_secondary())),
                        ),
                )
                // En una ventana baja (1280×800 con la barra del escritorio) se desplaza el
                // contenido del paso; el título y los botones se quedan a la vista.
                .child(
                    div()
                        .id("bienvenida-cuerpo")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(cuerpo),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .pt(px(theme::SP_2))
                        .child(
                            texto(t!("welcome.keys"))
                                .text_size(px(theme::SIZE_CAPTION))
                                .text_color(theme::text_secondary()),
                        )
                        .child(botones),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vecina_da_la_vuelta() {
        let ids = ["a", "b", "c"];
        assert_eq!(vecina(&ids, "a", true), "b");
        assert_eq!(vecina(&ids, "c", true), "a");
        assert_eq!(vecina(&ids, "a", false), "c");
        // Si la actual no está, se parte de la primera.
        assert_eq!(vecina(&ids, "x", true), "b");
    }

    fn ajustes_de_prueba() -> Settings {
        let base = std::env::temp_dir().join(format!(
            "chiaki-ui-bienvenida-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        Settings::open_at(chiaki_settings::settings::SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.default.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base,
        })
        .unwrap()
    }

    /// La bienvenida pregunta por las reacciones (apagadas de fábrica); Sí las enciende con los
    /// clips, No las apaga, y con las flechas se cambia. Se dibuja cada paso.
    #[gpui::test]
    fn pregunta_por_las_reacciones_y_vienen_apagadas(cx: &mut gpui::TestAppContext) {
        let settings = std::sync::Arc::new(std::sync::Mutex::new(ajustes_de_prueba()));
        let backend = crate::backend::Backend::de_prueba(settings.clone());
        let (shell, vcx) = cx.add_window_view(|_, cx| AppShell::new(backend, cx));
        vcx.run_until_parked();
        let paso = |vcx: &mut gpui::VisualTestContext| vcx.update(|_, cx| shell.read(cx).bienvenida);
        assert_eq!(paso(vcx), Some(0), "sale en el primer arranque");
        let estado = || {
            let s = settings.lock().unwrap();
            (s.plus_reacciones(), s.plus_clips())
        };
        assert_eq!(estado(), (false, false), "de fábrica, apagadas");
        for n in 1..=3u8 {
            vcx.update(|_, cx| shell.update(cx, |s, cx| assert!(tecla(s, "enter", cx))));
            vcx.run_until_parked();
            assert_eq!(paso(vcx), Some(n));
        }
        vcx.update(|_, cx| shell.update(cx, |s, cx| elegir_reacciones(s, true, cx)));
        vcx.run_until_parked();
        assert_eq!(estado(), (true, true), "sí: reacciones y clips");
        vcx.update(|_, cx| shell.update(cx, |s, cx| assert!(tecla(s, "right", cx))));
        vcx.run_until_parked();
        assert_eq!(estado(), (false, true), "con la flecha, no (los clips quedan)");
        vcx.update(|_, cx| shell.update(cx, |s, cx| assert!(tecla(s, "left", cx))));
        assert!(estado().0);
        // Al último paso y a terminar.
        for _ in 0..2 {
            vcx.update(|_, cx| shell.update(cx, |s, cx| assert!(tecla(s, "enter", cx))));
            vcx.run_until_parked();
        }
        assert_eq!(paso(vcx), None);
        assert!(settings.lock().unwrap().plus_bienvenida_hecha());
    }

    #[test]
    fn al_abrir_tiene_nombre() {
        for id in AL_ABRIR {
            assert!(!nombre_al_abrir(id).is_empty());
        }
    }
}
