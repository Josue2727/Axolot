//! Settings-Kategorie „General“ (QML: `SettingsGeneral.qml`): Verhalten beim
//! Trennen/Anhalten, Streamer-Mode, Auto-Connect/Discovery, Stream-Menü +
//! Controller-Kombos, Diagnostics (Log-Ordner).

use chiaki_i18n::t;

use crate::app::AppShell;

use super::{action_row, combo_select, inactive, opts, select_row, toggle_row, Section};

pub(crate) fn sections(
    shell: &mut AppShell,
    _needle: &str,
    _cx: &mut gpui::Context<AppShell>,
) -> Vec<Section> {
    let s = shell.backend.settings().lock().unwrap_or_else(|e| e.into_inner());

    // Enum → INI-String (Namen wie in chiaki-settings).
    let disconnect = match s.disconnect_action() {
        chiaki_settings::settings::DisconnectAction::AlwaysNothing => "nothing",
        chiaki_settings::settings::DisconnectAction::AlwaysSleep => "sleep",
        chiaki_settings::settings::DisconnectAction::Ask => "ask",
    };
    let suspend = match s.suspend_action() {
        chiaki_settings::settings::SuspendAction::Nothing => "nothing",
        chiaki_settings::settings::SuspendAction::Sleep => "sleep",
    };
    let audio_video = s.audio_video_disabled_raw().to_string();
    let streamer_mode = s.streamer_mode();
    let auto_discovery = s.discovery_enabled();
    let remote_play_ask = s.remote_play_ask();
    let add_steam_ask = s.add_steam_shortcut_ask();
    let stream_menu = s.stream_menu_enabled();
    let menu_combos = [
        s.stream_menu_shortcut1(),
        s.stream_menu_shortcut2(),
        s.stream_menu_shortcut3(),
        s.stream_menu_shortcut4(),
    ];
    let log_dir = chiaki_settings::app_paths::log_dir();
    drop(s);

    let mut behaviour = Section::new(t!("settings.general.section_behaviour"));
    // disconnect_action: wirkt im Stream-Quit (sauberes Ende → "sleep" fährt
    // die Konsole automatisch in den Ruhemodus, "nothing" tut nichts, "ask"
    // öffnet den Trennen-Dialog per Esc) und im Trennen-Knopf des Dialogs.
    behaviour.push(select_row(
        "general-disconnect-action",
        t!("settings.general.disconnect_action"),
        Some(t!("settings.general.disconnect_action_desc")),
        "quit sleep ask close desconectar salir reposo preguntar cerrar",
        true,
        opts(&[
            ("nothing", t!("settings.general.action_nothing")),
            ("sleep", t!("settings.general.action_sleep")),
            ("ask", t!("settings.general.action_ask")),
        ]),
        disconnect,
        |v, s| {
            s.set_disconnect_action(match v {
                "sleep" => chiaki_settings::settings::DisconnectAction::AlwaysSleep,
                "nothing" => chiaki_settings::settings::DisconnectAction::AlwaysNothing,
                _ => chiaki_settings::settings::DisconnectAction::Ask,
            });
        },
    ));
    behaviour.push(inactive(select_row(
        "general-suspend-action",
        t!("settings.general.suspend_action"),
        Some(t!("settings.general.suspend_action_desc")),
        "sleep pc suspend suspender reposo computadora",
        true,
        opts(&[
            ("nothing", t!("settings.general.action_nothing")),
            ("sleep", t!("settings.general.action_sleep")),
        ]),
        suspend,
        |v, s| {
            s.set_suspend_action(match v {
                "sleep" => chiaki_settings::settings::SuspendAction::Sleep,
                _ => chiaki_settings::settings::SuspendAction::Nothing,
            });
        },
    ), t!("settings.general.suspend_action_reason")));
    behaviour.push(select_row(
        "general-audio-video",
        t!("settings.general.audio_video"),
        Some(t!("settings.general.audio_video_desc")),
        "mute sound picture silenciar sonido imagen apagar",
        true,
        opts(&[
            ("0", t!("settings.general.audio_video_0")),
            ("1", t!("settings.general.audio_video_1")),
            ("2", t!("settings.general.audio_video_2")),
            ("3", t!("settings.general.audio_video_3")),
        ]),
        &audio_video,
        |v, s| {
            s.set_audio_video_disabled_raw(v.parse().unwrap_or(0));
        },
    ));
    behaviour.push(toggle_row(
        "general-streamer-mode",
        t!("settings.general.streamer_mode"),
        Some(t!("settings.general.streamer_mode_desc")),
        "privacy hide twitch privacidad ocultar streamer",
        true,
        streamer_mode,
    ));
    // „Automatically connect on discovery“ (settings/automatic_connect)
    // bewusst ENTFERNT: Auto-Connect beim App-Start wurde auf Benutzerwunsch
    // zurückgebaut — der Client verbindet nur noch manuell per Klick. Der
    // INI-Key bleibt als Kompatibilitätsspeicher ohne Funktion (siehe
    // SETTINGS-AUDIT.md).
    // auto_discovery: steuert, ob der Discovery-Service beim App-Start
    // LAN-Broadcasts sendet (Backend::new liest den Key; Änderung wird beim
    // nächsten App-Start wirksam).
    behaviour.push(toggle_row(
        "general-auto-discovery",
        t!("settings.general.auto_discovery"),
        Some(t!("settings.general.auto_discovery_desc")),
        "discovery broadcast network buscar busqueda búsqueda red local",
        true,
        auto_discovery,
    ));
    behaviour.push(inactive(toggle_row(
        "general-remote-play-ask",
        t!("settings.general.remote_play_ask"),
        Some(t!("settings.general.remote_play_ask_desc")),
        "remote play confirm psn confirmar preguntar",
        true,
        remote_play_ask,
    ), t!("settings.general.remote_play_ask_reason")));
    behaviour.push(inactive(toggle_row(
        "general-add-steam-shortcut-ask",
        t!("settings.general.steam_shortcut_ask"),
        Some(t!("settings.general.steam_shortcut_ask_desc")),
        "steam shortcut library acceso directo biblioteca",
        true,
        add_steam_ask,
    ), t!("settings.general.steam_shortcut_ask_reason")));

    let mut menu = Section::new(t!("settings.general.section_stream_menu"));
    menu.push(inactive(toggle_row(
        "general-stream-menu-enabled",
        t!("settings.general.stream_menu_enabled"),
        Some(t!("settings.general.stream_menu_enabled_desc")),
        "overlay menu combo menú atajo combinacion combinación",
        true,
        stream_menu,
    ), t!("settings.general.stream_menu_enabled_reason")));
    for (combo, value) in menu_combos.iter().enumerate() {
        let id: &'static str = match combo {
            0 => "general-stream-menu-combo-1",
            1 => "general-stream-menu-combo-2",
            2 => "general-stream-menu-combo-3",
            _ => "general-stream-menu-combo-4",
        };
        menu.push(inactive(combo_select(
            id,
            &t!("settings.general.stream_menu_combo", n = combo + 1),
            "controller button control boton botón combinacion",
            stream_menu,
            *value,
            move |index, s| match combo {
                0 => s.set_stream_menu_shortcut1(index),
                1 => s.set_stream_menu_shortcut2(index),
                2 => s.set_stream_menu_shortcut3(index),
                _ => s.set_stream_menu_shortcut4(index),
            },
        ), t!("settings.general.stream_menu_combo_reason")));
    }

    let mut diagnostics = Section::new(t!("settings.general.section_diagnostics"));
    diagnostics.push(action_row(
        "general-open-log-dir",
        t!("settings.general.log_dir"),
        Some(&log_dir.display().to_string()),
        "logs folder files registros carpeta archivos",
        true,
        t!("settings.general.open"),
        false,
        move |_shell, _cx| {
            let _ = std::process::Command::new("explorer").arg(&log_dir).spawn();
        },
    ));

    vec![behaviour, menu, diagnostics]
}
