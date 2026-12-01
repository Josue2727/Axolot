//! Settings-Kategorie „Controls“ (QML: `SettingsControls.qml`): Tastatur-
//! Mapping mit Key-Capture („Aufzeichnen“ → nächster Tastendruck wird
//! übernommen, gespeichert als Qt-KeySequence-Name via
//! `chiaki_input::keyboard::Key::to_qt_name()`), Dpad-Touchpad, Haptics.

use chiaki_i18n::t;
use chiaki_input::keyboard::Key;

use crate::app::AppShell;
use crate::theme;

use super::{
    action_row, combo_select, custom_row, inactive, label_col, opts, select_row, slider_row, slider_row_campo,
    toggle_row, Section, SRow,
};

pub(crate) fn sections(
    shell: &mut AppShell,
    _needle: &str,
    _cx: &mut gpui::Context<AppShell>,
) -> Vec<Section> {
    let settings = shell.backend.settings().clone();
    let s = settings.lock().unwrap_or_else(|e| e.into_inner());

    let keyboard = s.keyboard_enabled();
    let mouse_touch = s.mouse_touch_enabled();
    let keymap = s.controller_mapping();
    let background_events = s.allow_joystick_background_events();
    let buttons_by_pos = s.buttons_by_position();
    let touchpad_touch = s.touchpad_touch_enabled();
    let dpad_touch = s.dpad_touch_enabled();
    let dpad_increment = s.dpad_touch_increment();
    let dpad_combos = [
        s.dpad_touch_shortcut1(),
        s.dpad_touch_shortcut2(),
        s.dpad_touch_shortcut3(),
        s.dpad_touch_shortcut4(),
    ];
    let rumble = rumble_value(s.rumble_haptics_intensity());
    let haptic = s.haptic_override();
    let deadzone = s.stick_deadzone();
    let tactil = Tactil::de(&s);
    let raton = crate::pages::stream::raton::ajustes_de(&s);
    drop(s);

    let mut keyboard_section = Section::new(t!("settings.controls.section_keyboard"));
    keyboard_section.push(toggle_row(
        "controls-keyboard-enabled",
        t!("settings.controls.keyboard_enabled"),
        None,
        "keyboard keys input teclado teclas control",
        true,
        keyboard,
    ));
    keyboard_section.push(inactive(toggle_row(
        "controls-mouse-touch",
        t!("settings.controls.mouse_touch"),
        Some(t!("settings.controls.mouse_touch_desc")),
        "mouse touchpad pointer raton ratón panel tactil táctil",
        true,
        mouse_touch,
    ), t!("settings.controls.mouse_touch_reason")));
    keyboard_section.push(action_row(
        "controls-reset-keys",
        t!("settings.controls.reset_keys"),
        Some(t!("settings.controls.reset_keys_desc")),
        "keyboard reset default teclado restablecer teclas",
        true,
        t!("settings.controls.reset"),
        true,
        |shell, cx| {
            let settings = shell.backend.settings().clone();
            let result = settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .update(|s| s.clear_key_mapping());
            let kind = if result.is_ok() {
                crate::components::ToastKind::Success
            } else {
                crate::components::ToastKind::Danger
            };
            shell.push_toast(crate::components::ToastData::new(kind, t!("settings.controls.keymap_reset")), cx);
        },
    ));

    // Key Mapping: eine Row pro Button (Label + aktuell gedrückte Taste).
    // Klick öffnet das Capture-Overlay (nächster Tastendruck wird übernommen).
    let mut keymap_section = Section::new(t!("settings.controls.section_keymap"));
    for (button, key) in &keymap {
        keymap_section.push(key_capture_row(*button, key));
    }

    let mut controller = Section::new(t!("settings.controls.section_controller"));
    // Extra: la pantalla de asignación (`super::asignacion`).
    controller.push(action_row(
        "controls-open-mapping",
        t!("asignacion.abrir"),
        Some(t!("asignacion.abrir_desc")),
        "controller mapping keyboard profiles deadzone control asignacion asignación botones perfiles teclado",
        true,
        t!("asignacion.abrir_boton"),
        false,
        super::asignacion::abrir,
    ));
    controller.push(action_row(
        "controls-reset-mapping",
        t!("settings.controls.reset_mapping"),
        Some(t!("asignacion.restablecer_mandos_desc")),
        "controller mapping reset default control restablecer asignacion asignación",
        true,
        t!("settings.controls.reset"),
        true,
        |shell, cx| {
            let kind = if super::asignacion::restablecer_mandos(&shell.backend) {
                crate::components::ToastKind::Success
            } else {
                crate::components::ToastKind::Danger
            };
            shell.push_toast(
                crate::components::ToastData::new(kind, t!("asignacion.restablecer_mandos_hecho")),
                cx,
            );
        },
    ));
    controller.push(toggle_row(
        "controls-background-events",
        t!("settings.controls.background_events"),
        Some(t!("asignacion.segundo_plano_desc")),
        "background controller input segundo plano control",
        true,
        background_events,
    ));
    // Extra: vale en caliente (`chiaki_input::sdl::set_botones_por_posicion`).
    controller.push(super::toggle_row_with(
        "controls-buttons-by-pos",
        t!("settings.controls.buttons_by_pos"),
        Some(t!("asignacion.por_posicion_desc")),
        "layout abxy botones posicion posición letras",
        true,
        buttons_by_pos,
        |v, s| {
            s.set_buttons_by_position(v);
            chiaki_input::sdl::set_botones_por_posicion(v);
        },
    ));
    // chiaki-ng #894: hay juegos (GTA 6) que abren el mapa con solo apoyar el dedo.
    controller.push(toggle_row(
        "controls-touchpad-touch",
        t!("settings.controls.touchpad_touch"),
        Some(t!("settings.controls.touchpad_touch_desc")),
        "touchpad touch finger map click gta panel tactil táctil dedo mapa clic",
        true,
        touchpad_touch,
    ));
    // Stick-Deadzone: wird live im Stream-Input-Loop auf den kombinierten
    // Controller-State angewendet (Rescale oberhalb der Zone; 0 = aus).
    // Extra: se arrastra o se escribe el % (0–100).
    controller.push(slider_row_campo(
        "controls-stick-deadzone",
        t!("settings.controls.deadzone"),
        Some(t!("settings.controls.deadzone_desc")),
        "deadzone stick axis analog drift zona muerta palanca porcentaje percent",
        true,
        deadzone as f64,
        (0.0, 100.0, 1.0),
        "%",
        |v, s| s.set_stick_deadzone(v.round() as i64),
    ));

    let mut dpad = Section::new(t!("settings.controls.section_dpad"));
    dpad.push(inactive(toggle_row(
        "controls-dpad-touch-enabled",
        t!("settings.controls.dpad_touch"),
        Some(t!("settings.controls.dpad_touch_desc")),
        "dpad touch cursor cruceta panel tactil táctil",
        true,
        dpad_touch,
    ), t!("settings.controls.dpad_reason")));
    dpad.push(inactive(slider_row(
        "controls-dpad-touch-increment",
        t!("settings.controls.dpad_increment"),
        None,
        "dpad speed mm cruceta velocidad paso",
        dpad_touch,
        dpad_increment as f64,
        1.0,
        1079.0,
        1.0,
        t!("settings.controls.dpad_increment_value", mm = format!("{:.2}", dpad_increment as f64 / 100.0)),
        |v, s| s.set_dpad_touch_increment(v.round().clamp(1.0, u16::MAX as f64) as u16),
    ), t!("settings.controls.dpad_reason")));
    for (index, value) in dpad_combos.iter().enumerate() {
        let id: &'static str = match index {
            0 => "controls-dpad-touch-combo-1",
            1 => "controls-dpad-touch-combo-2",
            2 => "controls-dpad-touch-combo-3",
            _ => "controls-dpad-touch-combo-4",
        };
        dpad.push(inactive(combo_select(
            id,
            &t!("settings.controls.dpad_combo", n = index + 1),
            "dpad combo controller button cruceta combinacion combinación control boton botón",
            dpad_touch,
            *value,
            move |v, s| match index {
                0 => s.set_dpad_touch_shortcut1(v),
                1 => s.set_dpad_touch_shortcut2(v),
                2 => s.set_dpad_touch_shortcut3(v),
                _ => s.set_dpad_touch_shortcut4(v),
            },
        ), t!("settings.controls.dpad_reason")));
    }

    let mut haptics = Section::new(t!("settings.controls.section_haptics"));
    haptics.push(select_row(
        "controls-rumble-intensity",
        t!("settings.controls.rumble"),
        None,
        "rumble vibration force feedback vibracion vibración",
        true,
        opts(&[
            ("Off", t!("settings.controls.rumble_off")),
            ("Very weak", t!("settings.controls.rumble_very_weak")),
            ("Weak", t!("settings.controls.rumble_weak")),
            ("Normal", t!("settings.controls.rumble_normal")),
            ("Strong", t!("settings.controls.rumble_strong")),
            ("Very Strong", t!("settings.controls.rumble_very_strong")),
        ]),
        rumble,
        |v, s| {
            s.set_rumble_haptics_intensity(match v {
                "Off" => chiaki_settings::settings::RumbleHapticsIntensity::Off,
                "Very weak" => chiaki_settings::settings::RumbleHapticsIntensity::VeryWeak,
                "Weak" => chiaki_settings::settings::RumbleHapticsIntensity::Weak,
                "Strong" => chiaki_settings::settings::RumbleHapticsIntensity::Strong,
                "Very Strong" => chiaki_settings::settings::RumbleHapticsIntensity::VeryStrong,
                _ => chiaki_settings::settings::RumbleHapticsIntensity::Normal,
            });
        },
    ));
    haptics.push(slider_row(
        "controls-haptic-override",
        t!("settings.controls.haptic"),
        Some(t!("settings.controls.haptic_desc")),
        "dualsense haptics adaptive vibracion vibración haptica háptica",
        true,
        haptic,
        0.0,
        2.0,
        0.1,
        if (haptic - 1.0).abs() < 0.011 {
            t!("settings.controls.haptic_console").to_string()
        } else {
            t!("settings.controls.haptic_percent", n = (haptic * 100.0).round() as i64)
        },
        |v, s| s.set_haptic_override((v * 10.0).round() / 10.0),
    ));

    let mut v = vec![keyboard_section, keymap_section, controller, dpad, haptics, seccion_tactil(tactil)];
    // Extra: el mouse como stick (solo en Windows por ahora), después del teclado.
    if crate::pages::stream::raton::DISPONIBLE {
        v.insert(1, seccion_raton(raton));
    }
    v
}

/// Extra: «Mouse como mando»: el perfil (con su hoja de referencia), la sensibilidad, el
/// suavizado y el eje vertical. Vale en caliente, también con el stream abierto.
fn seccion_raton(a: chiaki_input::raton::Ajustes) -> Section {
    use crate::pages::stream::raton::{ayuda, nombre};
    use chiaki_input::raton::{Perfil, SENSIBILIDAD_MAX, SENSIBILIDAD_MIN, SUAVIZADO_MAX};
    let encendido = a.perfil != Perfil::Apagado;
    let mut sec = Section::new(t!("raton.seccion"));
    sec.push(select_row(
        "controls-raton-perfil",
        t!("raton.perfil"),
        Some(ayuda(a.perfil)),
        "mouse raton ratón stick camara cámara conducir volante kbm teclado y mouse",
        true,
        Perfil::TODOS
            .iter()
            .map(|p| crate::components::SelectOption::new(p.clave(), nombre(*p)))
            .collect(),
        a.perfil.clave(),
        |v, s| s.set_plus_raton_perfil(v.to_owned()),
    ));
    sec.push(slider_row(
        "controls-raton-sensibilidad",
        t!("raton.sensibilidad"),
        None,
        "mouse raton ratón sensibilidad sensitivity dpi",
        encendido,
        f64::from(a.sensibilidad),
        SENSIBILIDAD_MIN,
        SENSIBILIDAD_MAX,
        0.1,
        format!("{:.1}×", a.sensibilidad),
        |v, s| s.set_plus_raton_sensibilidad(v),
    ));
    sec.push(slider_row(
        "controls-raton-suavizado",
        t!("raton.suavizado"),
        Some(t!("raton.suavizado_desc")),
        "mouse raton ratón suavizado smoothing",
        encendido,
        f64::from(a.suavizado),
        0.0,
        SUAVIZADO_MAX,
        0.05,
        if a.suavizado < 0.01 {
            t!("raton.sin_suavizar").to_owned()
        } else {
            format!("{:.0} %", a.suavizado * 100.0)
        },
        |v, s| s.set_plus_raton_suavizado(v),
    ));
    // En «Conducir» el mouse no sube ni baja nada.
    sec.push(super::toggle_row_with(
        "controls-raton-invertir-y",
        t!("raton.invertir_y"),
        None,
        "mouse raton ratón invertir invert eje vertical",
        a.perfil == Perfil::APie,
        a.invertir_y,
        |v, s| s.set_plus_raton_invertir_y(v),
    ));
    sec
}

/// Extra: lo de las pantallas táctiles (ver `crate::tactil` y `pages::stream::pantalla`).
struct Tactil {
    modo: chiaki_settings::settings::ModoTactil,
    en_juego: chiaki_settings::settings::PantallaEnJuego,
    mando: chiaki_settings::settings::MandoEnPantalla,
    opacidad: u8,
    perfiles: Vec<String>,
    perfil: String,
}

impl Tactil {
    fn de(s: &chiaki_settings::settings::Settings) -> Self {
        Tactil {
            modo: s.modo_tactil(),
            en_juego: s.pantalla_en_juego(),
            mando: s.mando_en_pantalla(),
            opacidad: s.mando_en_pantalla_opacidad(),
            perfiles: s.perfiles_mando_pantalla().into_iter().map(|(nombre, _)| nombre).collect(),
            perfil: s.perfil_mando_pantalla(),
        }
    }
}

fn seccion_tactil(t: Tactil) -> Section {
    use chiaki_settings::settings::{MandoEnPantalla, ModoTactil, PantallaEnJuego};
    let auto_si_no = || {
        opts(&[
            ("auto", t!("tactil.auto")),
            ("siempre", t!("tactil.siempre")),
            ("nunca", t!("tactil.nunca")),
        ])
    };
    let mut sec = Section::new(t!("tactil.seccion"));
    sec.push(select_row(
        "controls-touch-mode",
        t!("tactil.modo"),
        Some(t!("tactil.modo_desc")),
        "touch touchscreen tablet finger keyboard tactil táctil pantalla tableta dedo teclado",
        true,
        auto_si_no(),
        match t.modo {
            ModoTactil::Automatico => "auto",
            ModoTactil::Siempre => "siempre",
            ModoTactil::Nunca => "nunca",
        },
        |v, s| {
            s.set_modo_tactil(match v {
                "siempre" => ModoTactil::Siempre,
                "nunca" => ModoTactil::Nunca,
                _ => ModoTactil::Automatico,
            })
        },
    ));
    sec.push(select_row(
        "controls-touch-ingame",
        t!("tactil.en_juego"),
        Some(t!("tactil.en_juego_desc")),
        "touch touchscreen touchpad trackpad game tactil táctil pantalla panel juego",
        true,
        opts(&[
            ("directo", t!("tactil.directo")),
            ("trackpad", t!("tactil.trackpad")),
            ("nada", t!("tactil.nada")),
        ]),
        match t.en_juego {
            PantallaEnJuego::PanelDirecto => "directo",
            PantallaEnJuego::PanelTrackpad => "trackpad",
            PantallaEnJuego::Nada => "nada",
        },
        |v, s| {
            s.set_pantalla_en_juego(match v {
                "trackpad" => PantallaEnJuego::PanelTrackpad,
                "nada" => PantallaEnJuego::Nada,
                _ => PantallaEnJuego::PanelDirecto,
            })
        },
    ));
    sec.push(select_row(
        "controls-touch-gamepad",
        t!("tactil.mando"),
        Some(t!("tactil.mando_desc")),
        "touch on-screen controller gamepad buttons tactil táctil control mando pantalla botones",
        true,
        auto_si_no(),
        match t.mando {
            MandoEnPantalla::Automatico => "auto",
            MandoEnPantalla::Siempre => "siempre",
            MandoEnPantalla::Nunca => "nunca",
        },
        |v, s| {
            s.set_mando_en_pantalla(match v {
                "siempre" => MandoEnPantalla::Siempre,
                "nunca" => MandoEnPantalla::Nunca,
                _ => MandoEnPantalla::Automatico,
            })
        },
    ));
    let mando_posible = t.mando != MandoEnPantalla::Nunca;
    sec.push(slider_row_campo(
        "controls-touch-gamepad-opacity",
        t!("tactil.opacidad"),
        None,
        "touch on-screen controller opacity transparency tactil táctil control opacidad transparencia",
        mando_posible,
        f64::from(t.opacidad),
        (10.0, 100.0, 5.0),
        "%",
        |v, s| s.set_mando_en_pantalla_opacidad(v.round().clamp(10.0, 100.0) as u8),
    ));
    // La disposición se edita en el juego («Editar» sobre el mando en pantalla) y se guarda
    // como perfil; acá se elige cuál usar o se borra.
    let mut opciones = vec![crate::components::SelectOption::new("", t!("tactil.de_fabrica"))];
    opciones.extend(
        t.perfiles
            .iter()
            .map(|n| crate::components::SelectOption::new(n.clone(), n.clone())),
    );
    let elegido = if t.perfiles.contains(&t.perfil) { t.perfil.clone() } else { String::new() };
    let hay_perfil = !elegido.is_empty();
    sec.push(select_row(
        "controls-touch-gamepad-profile",
        t!("tactil.perfil"),
        Some(t!("tactil.perfil_desc")),
        "touch on-screen controller layout profile tactil táctil control disposicion disposición perfil",
        mando_posible,
        opciones,
        elegido,
        |v, s| s.set_perfil_mando_pantalla(v.to_owned()),
    ));
    sec.push(action_row(
        "controls-touch-gamepad-delete",
        t!("tactil.borrar_perfil"),
        None,
        "touch on-screen controller layout delete tactil táctil disposicion disposición borrar",
        mando_posible && hay_perfil,
        t!("tactil.borrar"),
        true,
        |shell, cx| {
            let settings = shell.backend.settings().clone();
            let result = settings.lock().unwrap_or_else(|e| e.into_inner()).update(|s| {
                let perfil = s.perfil_mando_pantalla();
                let quedan: Vec<_> =
                    s.perfiles_mando_pantalla().into_iter().filter(|(n, _)| *n != perfil).collect();
                s.set_perfiles_mando_pantalla(&quedan);
                s.set_perfil_mando_pantalla(String::new());
            });
            if let Err(e) = result {
                tracing::warn!("on-screen controller: could not delete the layout: {e}");
            }
            cx.notify();
        },
    ));
    sec
}

/// Eine Keymap-Row: Button-Name links, Taste rechts als „Aufzeichnen“-Button.
fn key_capture_row(button: u32, key: &str) -> SRow {
    use gpui::{div, px, IntoElement as _, ParentElement as _, Styled as _};
    use crate::components::Button;

    let button_name = button_label(button);
    let key_display = Key::from_qt_name(key)
        .map(|k| k.to_qt_name())
        .unwrap_or_else(|| key.to_string());

    let control = Button::new(
        gpui::ElementId::Name(format!("key-capture-{button:08x}").into()),
        t!("settings.controls.key_record", key = key_display),
    )
    .on_click(move |_: &gpui::ClickEvent, window, cx| {
        super::start_key_capture(cx, window, button);
    })
    .into_any_element();

    let label = label_col(button_name, Some(&t!("settings.controls.key_label", key = key_display)));
    custom_row(
        &format!("{button_name} key {key_display}"),
        None,
        "key mapping capture tecla asignar",
        true,
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme::SP_4))
            // Extra: igual que las demás filas, el control no se aprieta.
            .child(label.flex_1())
            .child(div().flex_shrink_0().child(control))
            .into_any_element(),
    )
}

/// Nombre visible de un botón del control, traducido. Sigue la misma correspondencia que
/// `chiaki_settings::settings::controller_button_name` (que da el nombre interno del INI,
/// incluidas las direcciones de las palancas tal como las asigna el C++).
pub(crate) fn button_label(button: u32) -> &'static str {
    use chiaki_settings::settings::buttons::*;
    match button {
        CROSS => t!("settings.controls.button.cross"),
        MOON => t!("settings.controls.button.moon"),
        BOX => t!("settings.controls.button.box"),
        PYRAMID => t!("settings.controls.button.pyramid"),
        DPAD_LEFT => t!("settings.controls.button.dpad_left"),
        DPAD_RIGHT => t!("settings.controls.button.dpad_right"),
        DPAD_UP => t!("settings.controls.button.dpad_up"),
        DPAD_DOWN => t!("settings.controls.button.dpad_down"),
        OPTIONS => t!("settings.controls.button.options"),
        SHARE => t!("settings.controls.button.share"),
        TOUCHPAD => t!("settings.controls.button.touchpad"),
        EXT_ANALOG_STICK_LEFT_X_UP => t!("settings.controls.button.left_stick_right"),
        EXT_ANALOG_STICK_LEFT_Y_UP => t!("settings.controls.button.left_stick_up"),
        EXT_ANALOG_STICK_RIGHT_X_UP => t!("settings.controls.button.right_stick_right"),
        EXT_ANALOG_STICK_RIGHT_Y_UP => t!("settings.controls.button.right_stick_up"),
        EXT_ANALOG_STICK_LEFT_X_DOWN => t!("settings.controls.button.left_stick_left"),
        EXT_ANALOG_STICK_LEFT_Y_DOWN => t!("settings.controls.button.left_stick_down"),
        EXT_ANALOG_STICK_RIGHT_X_DOWN => t!("settings.controls.button.right_stick_left"),
        EXT_ANALOG_STICK_RIGHT_Y_DOWN => t!("settings.controls.button.right_stick_down"),
        EXT_ANALOG_STICK_LEFT_X => t!("settings.controls.button.left_stick_x"),
        EXT_ANALOG_STICK_LEFT_Y => t!("settings.controls.button.left_stick_y"),
        EXT_ANALOG_STICK_RIGHT_X => t!("settings.controls.button.right_stick_x"),
        EXT_ANALOG_STICK_RIGHT_Y => t!("settings.controls.button.right_stick_y"),
        EXT_MISC1 => t!("settings.controls.button.mic"),
        // L1, R1, L2, R2, L3, R3, PS: iguales en todos los idiomas.
        _ => match chiaki_settings::settings::controller_button_name(button) {
            "Unknown" => t!("settings.controls.button.unknown"),
            name => name,
        },
    }
}

/// gpui-Keystroke-Key → neutrales [`Key`]-Enum (für die Keymap).
pub(crate) fn key_from_gpui(key: &str) -> Option<Key> {
    use Key::*;
    let k = match key {
        "enter" => Return,
        "escape" => Escape,
        "backspace" => Backspace,
        "tab" => Tab,
        "space" => Space,
        "up" => Up,
        "down" => Down,
        "left" => Left,
        "right" => Right,
        "insert" => Insert,
        "delete" => Delete,
        "home" => Home,
        "end" => End,
        "pageup" => PageUp,
        "pagedown" => PageDown,
        "shift" => Shift,
        "control" => Control,
        "alt" => Alt,
        "platform" => Meta,
        "f1" => F1,
        "f2" => F2,
        "f3" => F3,
        "f4" => F4,
        "f5" => F5,
        "f6" => F6,
        "f7" => F7,
        "f8" => F8,
        "f9" => F9,
        "f10" => F10,
        "f11" => F11,
        "f12" => F12,
        "[" => BracketLeft,
        "]" => BracketRight,
        "\\" => Backslash,
        "-" => Minus,
        "=" => Equal,
        "," => Comma,
        "." => Period,
        "/" => Slash,
        ";" => Semicolon,
        "'" => Quote,
        "`" => GraveAccent,
        single if single.chars().count() == 1 => {
            let c = single.chars().next().unwrap_or('\0');
            if ('a'..='z').contains(&c) {
                letter(c)
            } else if ('0'..='9').contains(&c) {
                digit(c)
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some(k)
}

fn letter(c: char) -> Key {
    use Key::*;
    match c {
        'a' => A,
        'b' => B,
        'c' => C,
        'd' => D,
        'e' => E,
        'f' => F,
        'g' => G,
        'h' => H,
        'i' => I,
        'j' => J,
        'k' => K,
        'l' => L,
        'm' => M,
        'n' => N,
        'o' => O,
        'p' => P,
        'q' => Q,
        'r' => R,
        's' => S,
        't' => T,
        'u' => U,
        'v' => V,
        'w' => W,
        'x' => X,
        'y' => Y,
        _ => Z,
    }
}

fn digit(c: char) -> Key {
    use Key::*;
    match c {
        '0' => Num0,
        '1' => Num1,
        '2' => Num2,
        '3' => Num3,
        '4' => Num4,
        '5' => Num5,
        '6' => Num6,
        '7' => Num7,
        '8' => Num8,
        _ => Num9,
    }
}

fn rumble_value(i: chiaki_settings::settings::RumbleHapticsIntensity) -> &'static str {
    use chiaki_settings::settings::RumbleHapticsIntensity as I;
    match i {
        I::Off => "Off",
        I::VeryWeak => "Very weak",
        I::Weak => "Weak",
        I::Normal => "Normal",
        I::Strong => "Strong",
        I::VeryStrong => "Very Strong",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// gpui-Key-Namen müssen auf das neutrale Key-Enum mappen; die
    /// Speicherung läuft über die Qt-Namen der C++-Settings.
    #[test]
    fn gpui_keys_map_to_qt_names() {
        assert_eq!(key_from_gpui("enter").unwrap().to_qt_name(), "Return");
        assert_eq!(key_from_gpui("a").unwrap().to_qt_name(), "A");
        assert_eq!(key_from_gpui("5").unwrap().to_qt_name(), "5");
        assert_eq!(key_from_gpui("[").unwrap().to_qt_name(), "[");
        assert_eq!(key_from_gpui("pageup").unwrap().to_qt_name(), "PgUp");
        assert_eq!(key_from_gpui("escape").unwrap().to_qt_name(), "Esc");
        // C++-Default-Belegungen rücklesen (from_qt_name → to_qt_name).
        for stored in ["Return", "Backspace", "Backslash", "C", "Left", "Right", "Up", "Down", "2", "3", "5", "6", "O", "F", "T", "Escape", "1", "4", "]", "[", "Insert", "Delete", "=", "-", "PgUp", "PgDown"] {
            assert!(
                Key::from_qt_name(stored).is_some(),
                "C++-Default-Key {stored} muss parsebar sein"
            );
        }
        assert_eq!(key_from_gpui("f13"), None);
        assert_eq!(key_from_gpui("menu"), None);
    }
}
