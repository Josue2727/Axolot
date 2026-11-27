//! Extra: lo nuevo de Inicio.
//!
//! - La última sesión de verdad (consola y hace cuánto) con «Volver a jugar».
//! - Al abrir Axolot: quedarse en Inicio, abrir la capturadora o conectar a la última consola.
//! - Despertar la consola al abrir.
//! - El acceso a la carpeta de clips.
//!
//! Todo se puede apagar en Ajustes → Extras → Inicio.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chiaki_i18n::t;
use gpui::{div, px, Context, FontWeight, IntoElement, ParentElement as _, Styled};

use crate::app::AppShell;
use crate::components::{Button, ButtonVariant, Card, StatusKind, ToastData, ToastKind};
use crate::icons;
use crate::pages::home::{connect_entry, console_entries, wake_entry, ConsoleEntry};
use crate::theme;

/// Cuánto se espera a que la consola aparezca en la red al abrir Axolot.
const ESPERA_AL_ABRIR: Duration = Duration::from_secs(20);

/// Identificador estable de una consola: su MAC, el DUID de PSN o la dirección.
pub(crate) fn id_de(e: &ConsoleEntry) -> String {
    if let Some(mac) = e.mac {
        return mac.iter().map(|b| format!("{b:02x}")).collect();
    }
    if let Some(duid) = &e.duid {
        return format!("psn:{duid}");
    }
    e.addr.clone()
}

fn ahora_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Guarda la consola a la que te estás conectando como la última sesión.
pub(crate) fn recordar_sesion(shell: &AppShell, e: &ConsoleEntry) {
    let id = id_de(e);
    if id.is_empty() {
        return;
    }
    let nombre = e.name.clone();
    let r = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .update(|s| {
            s.set_plus_ultima_id(id);
            s.set_plus_ultima_nombre(nombre);
            s.set_plus_ultima_hora(ahora_unix());
        });
    if let Err(err) = r {
        tracing::warn!("startup: could not save the last session: {err}");
    }
}

/// «hace 5 min», «hace 2 h», «ayer», «hace 3 días».
fn hace(segundos: i64) -> String {
    let s = segundos.max(0);
    match s {
        0..=59 => t!("home.ago_now").to_owned(),
        60..=3599 => t!("home.ago_minutes", n = s / 60),
        3600..=86_399 => t!("home.ago_hours", n = s / 3600),
        86_400..=172_799 => t!("home.ago_yesterday").to_owned(),
        _ => t!("home.ago_days", n = s / 86_400),
    }
}

/// La tarjeta «Última sesión», o `None` si está apagada o todavía no jugaste.
pub(crate) fn ultima_sesion(
    shell: &AppShell,
    entradas: &[ConsoleEntry],
    cx: &mut Context<AppShell>,
) -> Option<gpui::AnyElement> {
    let (activa, id, nombre, hora) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        (
            s.plus_inicio_ultima(),
            s.plus_ultima_id(),
            s.plus_ultima_nombre(),
            s.plus_ultima_hora(),
        )
    };
    if !activa || id.is_empty() || hora <= 0 {
        return None;
    }
    let en_red = entradas
        .iter()
        .any(|e| id_de(e) == id && !matches!(e.status, StatusKind::Offline));
    let accion: gpui::AnyElement = if en_red {
        let id = id.clone();
        Button::new("home-play-again", t!("home.play_again"))
            .variant(ButtonVariant::Primary)
            .on_click(cx.listener(move |shell, _ev, _w, cx| {
                let entrada = console_entries(shell).into_iter().find(|e| id_de(e) == id);
                match entrada {
                    Some(e) => connect_entry(shell, &e, cx),
                    None => shell.push_toast(
                        ToastData::new(ToastKind::Warn, t!("home.last_session"))
                            .message(t!("home.last_session_missing")),
                        cx,
                    ),
                }
            }))
            .into_any_element()
    } else {
        div()
            .text_size(px(theme::SIZE_CAPTION))
            .text_color(theme::text_disabled())
            .child(t!("home.last_session_missing"))
            .into_any_element()
    };
    Some(
        Card::new("home-last-session")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SP_4))
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(px(40.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(theme::RADIUS_MD))
                            .bg(theme::surface2())
                            .child(icons::icon(icons::paths::CLOCK, 18.0, theme::accent_soft())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(theme::SIZE_CAPTION))
                                    .text_color(theme::text_secondary())
                                    .child(t!("home.last_session")),
                            )
                            .child(
                                div()
                                    .text_size(px(theme::SIZE_TITLE))
                                    .font_weight(FontWeight(theme::WEIGHT_TITLE))
                                    .text_color(theme::text_primary())
                                    .truncate()
                                    .child(nombre),
                            )
                            .child(
                                div()
                                    .text_size(px(theme::SIZE_CAPTION))
                                    .text_color(theme::text_secondary())
                                    .child(hace(ahora_unix() - hora)),
                            ),
                    )
                    .child(div().flex_shrink_0().child(accion)),
            )
            .into_any_element(),
    )
}

/// ¿Se muestra el acceso a Clips en Inicio?
pub(crate) fn mostrar_clips(shell: &AppShell) -> bool {
    shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .plus_inicio_clips()
}

/// ¿Ya hay sesión de PSN? (entonces sobra el acceso para configurarla)
pub(crate) fn psn_conectado(shell: &AppShell) -> bool {
    !shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .psn_refresh_token()
        .is_empty()
}

/// Abre la carpeta de clips: la elegida en Ajustes, la del perfil de OBS o la de Videos.
pub(crate) fn abrir_clips(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let elegida = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .plus_clips_carpeta();
    let carpeta = if elegida.trim().is_empty() {
        chiaki_plus::obs::perfil()
            .and_then(|p| p.carpeta)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
                    .join("Videos")
            })
    } else {
        std::path::PathBuf::from(elegida.trim())
    };
    if let Err(e) = chiaki_plus::grabacion::abrir_carpeta(&carpeta) {
        shell.push_toast(
            ToastData::new(ToastKind::Danger, t!("home.qa_clips"))
                .message(t!("home.clips_open_failed", error = e)),
            cx,
        );
    }
}

/// Lo pendiente al abrir: despertar y/o conectar a la última consola.
struct AlAbrir {
    hasta: Instant,
    despertar: bool,
    conectar: bool,
    id: String,
}

static EMPEZADO: AtomicBool = AtomicBool::new(false);
static PENDIENTE: Mutex<Option<AlAbrir>> = Mutex::new(None);

/// Se llama cada 100 ms desde el bucle de eventos. La primera vez lee «Al abrir Axolot» y
/// «Despertar al abrir»; después espera (como mucho [`ESPERA_AL_ABRIR`]) a que la consola
/// aparezca en la red para despertarla o conectarse.
pub(crate) fn al_abrir(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    // Con la bienvenida abierta se espera a que termine (puede cambiar estos ajustes).
    if shell.bienvenida.is_some() {
        return;
    }
    if !EMPEZADO.swap(true, Ordering::SeqCst) {
        let (modo, despertar, id) = {
            let s = shell
                .backend
                .settings()
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            (
                s.plus_al_abrir(),
                s.plus_despertar_al_abrir(),
                s.plus_ultima_id(),
            )
        };
        if modo == "capturadora" {
            tracing::info!("startup: on open → capture card");
            crate::pages::settings::extras::abrir_capturadora(shell, cx);
        }
        let conectar = modo == "ultima" && !id.is_empty();
        if despertar || conectar {
            tracing::info!("startup: on open → wake={despertar} connect={conectar}");
            *PENDIENTE.lock().unwrap_or_else(|p| p.into_inner()) = Some(AlAbrir {
                hasta: Instant::now() + ESPERA_AL_ABRIR,
                despertar,
                conectar,
                id,
            });
        }
        return;
    }

    enum Hacer {
        Conectar(ConsoleEntry),
        Despertar(ConsoleEntry),
    }
    let hacer = {
        let mut guarda = PENDIENTE.lock().unwrap_or_else(|p| p.into_inner());
        let Some(p) = guarda.as_mut() else {
            return;
        };
        if Instant::now() > p.hasta {
            tracing::info!("startup: the console did not show up on the network in time");
            *guarda = None;
            return;
        }
        let entradas = console_entries(shell);
        // La última consola, o (solo para despertar) la primera registrada en la red.
        let objetivo = if p.id.is_empty() {
            entradas
                .iter()
                .find(|e| e.registered.is_some() && !e.psn)
                .cloned()
        } else {
            entradas.iter().find(|e| id_de(e) == p.id).cloned()
        };
        let Some(e) = objetivo else {
            return;
        };
        let estado = e.status;
        // (qué hacer, ya no queda nada pendiente)
        let (hacer, listo) = match estado {
            StatusKind::Offline | StatusKind::Unregistered => (None, false),
            // Conectar también la despierta.
            _ if p.conectar => (Some(Hacer::Conectar(e)), true),
            StatusKind::Standby if p.despertar => (Some(Hacer::Despertar(e)), true),
            // Ya está encendida: no hay nada que despertar.
            StatusKind::Ready => (None, true),
            _ => (None, false),
        };
        if listo {
            *guarda = None;
        }
        hacer
    };
    match hacer {
        Some(Hacer::Conectar(e)) => connect_entry(shell, &e, cx),
        Some(Hacer::Despertar(e)) => wake_entry(shell, &e, cx),
        None => {}
    }
}

#[cfg(test)]
mod pruebas {
    use super::hace;
    use chiaki_i18n::t;

    #[test]
    fn dice_hace_cuanto_fue() {
        assert_eq!(hace(5), t!("home.ago_now"));
        assert_eq!(hace(-10), t!("home.ago_now"));
        assert_eq!(hace(5 * 60), t!("home.ago_minutes", n = 5));
        assert_eq!(hace(2 * 3600 + 10), t!("home.ago_hours", n = 2));
        assert_eq!(hace(30 * 3600), t!("home.ago_yesterday"));
        assert_eq!(hace(4 * 86_400), t!("home.ago_days", n = 4));
    }
}
