//! Settings-Kategorie „PSN & Network“ (QML: `SettingsPsn.qml`): PSN-Konto-
//! Status, Login über den wry/WebView2-Flow (`crate::psn_login::
//! start_psn_login_for_settings` — Tokens + Account-ID landen in den
//! Settings, das Ergebnis kommt als Toast-UiEvent zurück), Token-Verwaltung
//! (Sign-out löscht alle vier PSN-Werte), Hole-Punching-Einstellungen.

use chiaki_i18n::t;

use crate::app::AppShell;
use crate::theme;

use super::{action_row, info_row, slider_row, toggle_row, Section};

pub(crate) fn sections(
    shell: &mut AppShell,
    _needle: &str,
    cx: &mut gpui::Context<AppShell>,
) -> Vec<Section> {
    let settings = shell.backend.settings().clone();
    let s = settings.lock().unwrap_or_else(|e| e.into_inner());

    let refresh = s.psn_refresh_token();
    let auth = s.psn_auth_token();
    let expiry = s.psn_auth_token_expiry();
    // Extra: en modo streamer no se enseña el ID de cuenta.
    let account = if s.streamer_mode() && !s.psn_account_id().is_empty() {
        t!("settings.psn.account_hidden").to_owned()
    } else {
        s.psn_account_id()
    };
    let port_guessing = s.port_guessing_enabled();
    let guess_count = s.port_guess_count();
    let socket_count = s.port_guess_socket_count();
    drop(s);

    // Wie QML: verbunden = alle vier Werte gesetzt.
    let connected = !refresh.is_empty()
        && !auth.is_empty()
        && !expiry.is_empty()
        && !account.is_empty();

    let mut account_section = Section::new(t!("settings.psn.section_account"));
    account_section.push(info_row_status(connected, expiry, account));
    if connected {
        account_section.push(info_row(
            t!("settings.psn.remote_info"),
            "psn remote internet wake remoto encender",
        ));
        account_section.push(action_row(
            "psn-refresh-devices",
            t!("settings.psn.refresh_consoles"),
            Some(t!("settings.psn.refresh_consoles_desc")),
            "psn devices refresh remote actualizar consolas",
            true,
            t!("settings.psn.refresh"),
            false,
            |shell, cx| {
                // C++ updatePsnHosts: Geräteliste in einem Thread laden;
                // Ergebnis landet als UiEvent::Psn(Devices) im Backend und
                // aktualisiert die PSN-Kacheln der Konsolen-Seite.
                let settings = shell.backend.settings().clone();
                let events = shell.backend.event_sender();
                shell.backend.psn().list_devices(settings, events, false);
                shell.push_toast(
                    crate::components::ToastData::new(
                        crate::components::ToastKind::Info,
                        t!("settings.psn.loading_consoles"),
                    ),
                    cx,
                );
            },
        ));
        account_section.push(action_row(
            "psn-clear-token",
            t!("settings.psn.clear_token"),
            Some(t!("settings.psn.clear_token_desc")),
            "psn logout token clear cerrar sesion sesión borrar",
            true,
            t!("settings.psn.sign_out"),
            true,
            cerrar_sesion,
        ));
    } else {
        account_section.push(action_row(
            "psn-login",
            t!("settings.psn.login"),
            Some(t!("settings.psn.login_desc")),
            "psn login account sign iniciar sesion sesión cuenta",
            true,
            t!("settings.psn.login_button"),
            false,
            |shell, _cx| {
                // wry/WebView2-Login-Flow (psn_login.rs); Tokens + Account-ID
                // landen in den Settings, das Ergebnis kommt als Toast-UiEvent
                // zurück und frischt die Status-Row auf.
                crate::psn_login::start_psn_login_for_settings(
                    shell.backend.settings().clone(),
                    shell.backend.event_sender(),
                );
            },
        ));
    }

    let mut holepunch = Section::new(t!("settings.psn.section_holepunch"));
    holepunch.push(toggle_row(
        "psn-port-guessing",
        t!("settings.psn.port_guessing"),
        Some(t!("settings.psn.port_guessing_desc")),
        "stun nat port guessing puertos adivinar router",
        true,
        port_guessing,
    ));
    holepunch.push(slider_row(
        "psn-port-guess-count",
        t!("settings.psn.guess_count"),
        None,
        "port guesses nat puertos intentos",
        port_guessing,
        guess_count as f64,
        0.0,
        75.0,
        1.0,
        t!("settings.psn.guess_count_value", n = guess_count),
        |v, s| s.set_port_guess_count(v.round() as i64),
    ));
    holepunch.push(slider_row(
        "psn-port-guess-sockets",
        t!("settings.psn.socket_count"),
        None,
        "sockets nat firewall puertos",
        port_guessing,
        socket_count as f64,
        0.0,
        500.0,
        1.0,
        t!("settings.psn.socket_count_value", n = socket_count),
        |v, s| s.set_port_guess_socket_count(v.round() as i64),
    ));
    // Extra: la prueba de la red para jugar fuera de casa, en su sección (de lo básico).
    let mut lejos = Section::new(chiaki_i18n::t!("red.seccion"));
    for fila in super::red::filas(port_guessing, cx) {
        lejos.push(fila);
    }

    vec![account_section, holepunch, lejos]
}

/// Status-Zeile: Punkt (success/warn) + Text + Ablaufdatum/Account-ID.
fn info_row_status(connected: bool, expiry: String, account: String) -> super::SRow {
    use gpui::{div, px, IntoElement as _, ParentElement as _, Styled as _};

    let dot = div()
        .size(px(8.0))
        .rounded_full()
        .bg(if connected { theme::success() } else { theme::warn() });
    let text = div()
        .text_size(px(theme::SIZE_BODY))
        .text_color(theme::text_primary())
        .child(if connected {
            t!("settings.psn.connected").to_string()
        } else {
            t!("settings.psn.not_connected").to_string()
        });
    let detail = if connected {
        let expiry_display = if expiry.is_empty() { "\u{2013}".to_string() } else { expiry };
        let account_display = if account.is_empty() { "\u{2013}".to_string() } else { account };
        t!("settings.psn.token_detail", expiry = expiry_display, account = account_display)
    } else {
        t!("settings.psn.login_hint").to_string()
    };
    let detail = div()
        .text_size(px(theme::SIZE_CAPTION))
        .text_color(theme::text_secondary())
        .child(detail);

    super::custom_row(
        &format!("{} {}", t!("settings.psn.connected"), t!("settings.psn.not_connected")),
        None,
        "psn account status token expiry connected cuenta estado conectada vence",
        true,
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme::SP_4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(dot)
                    .child(text)
                    .child(detail),
            )
            .into_any_element(),
    )
}

/// Sign-out: alle vier PSN-Werte löschen (wie das C++ im Logout-Pfad) und die Status-Row
/// per Toast-Notify auffrischen. Extra: también lo usa la tarjeta de Ajustes › Cuentas.
pub(crate) fn cerrar_sesion(shell: &mut AppShell, cx: &mut gpui::Context<AppShell>) {
    let settings = shell.backend.settings().clone();
    let result = settings.lock().unwrap_or_else(|e| e.into_inner()).update(|s| {
        s.set_psn_refresh_token(String::new());
        s.set_psn_auth_token(String::new());
        s.set_psn_auth_token_expiry(String::new());
        s.set_psn_account_id(String::new());
    });
    if let Err(err) = result {
        tracing::warn!("Could not save PSN sign-out: {err}");
    }
    shell.push_toast(
        crate::components::ToastData::new(
            crate::components::ToastKind::Info,
            t!("settings.psn.signed_out"),
        )
        .message(t!("settings.psn.token_cleared")),
        cx,
    );
}
