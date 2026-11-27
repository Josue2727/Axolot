//! Settings-Kategorie „Audio & Latency“ (QML: `SettingsAudio.qml`): Geräte
//! (Laufzeit-Enumeration über chiaki-media `AudioOutput::devices()` /
//! `AudioInput::devices()`), Puffer, Lautstärke, Mikrofon/Speech-Processing,
//! WiFi-/Packet-Loss-Hinweise, Reorder-Timeout.

use chiaki_i18n::t;
use chiaki_media::audio::{AudioInput, AudioOutput};

use crate::app::AppShell;

use super::{action_row, inactive, info_row, select_row, slider_row, toggle_row, Section};

pub(crate) fn sections(
    shell: &mut AppShell,
    _needle: &str,
    cx: &mut gpui::Context<AppShell>,
) -> Vec<Section> {
    use super::SettingsUiState;

    // Geräte-Enumeration zur Laufzeit (gecacht; „Refresh devices“ leert den
    // Cache — Enumeration pro Frame wäre zu teuer).
    {
        let needs_scan = cx
            .try_global::<SettingsUiState>()
            .map(|s| s.audio_out_devices.is_empty() && s.audio_in_devices.is_empty())
            .unwrap_or(true);
        if needs_scan {
            let out = AudioOutput::devices();
            let input = AudioInput::devices();
            let state = cx.global_mut::<SettingsUiState>();
            state.audio_out_devices = out;
            state.audio_in_devices = input;
        }
    }
    let (out_devices, in_devices) = cx
        .try_global::<SettingsUiState>()
        .map(|s| (s.audio_out_devices.clone(), s.audio_in_devices.clone()))
        .unwrap_or_default();

    let settings = shell.backend.settings().clone();
    let s = settings.lock().unwrap_or_else(|e| e.into_inner());

    let out_current = s.audio_out_device();
    let in_current = s.audio_in_device();
    let buffer_raw = s.audio_buffer_size_raw();
    let buffer = s.audio_buffer_size();
    let volume = s.audio_volume();
    let mic_unmuted = s.start_mic_unmuted();
    let speech = s.speech_processing_enabled();
    let noise = s.noise_suppress_level();
    let echo = s.echo_suppress_level();
    let wifi = s.wifi_dropped_notif();
    let loss = s.packet_loss_reported_max();
    let reorder = s.reorder_timeout_ms();
    let idr = s.idr_on_fec_failure_enabled();
    drop(s);

    // „Auto“ + gefundene Geräte (Wert = Geräte-Name, „“ = Auto).
    let out_options = device_options(&out_devices);
    let in_options = device_options(&in_devices);

    let mut devices = Section::new(t!("settings.audio.section_devices"));
    devices.push(select_row(
        "audio-out-device",
        t!("settings.audio.out_device"),
        Some(t!("settings.audio.out_device_desc")),
        "speaker headphones output sound bocinas audifonos audífonos salida sonido",
        true,
        out_options,
        &out_current,
        |v, s| s.set_audio_out_device(v.to_string()),
    ));
    devices.push(select_row(
        "audio-in-device",
        t!("settings.audio.in_device"),
        Some(t!("settings.audio.in_device_desc")),
        "microphone mic input voice microfono micrófono entrada voz",
        true,
        in_options,
        &in_current,
        |v, s| s.set_audio_in_device(v.to_string()),
    ));
    devices.push(action_row(
        "audio-refresh-devices",
        t!("settings.audio.refresh_devices"),
        Some(t!("settings.audio.refresh_devices_desc")),
        "refresh audio devices scan actualizar dispositivos buscar",
        true,
        t!("settings.audio.refresh"),
        false,
        |_shell, cx| {
            let state = cx.global_mut::<SettingsUiState>();
            state.audio_out_devices.clear();
            state.audio_in_devices.clear();
        },
    ));

    let mut audio = Section::new(t!("settings.audio.section_audio"));
    audio.push(slider_row(
        "audio-buffer-size",
        t!("settings.audio.buffer_size"),
        Some(t!("settings.audio.buffer_size_desc")),
        "buffer latency delay bufer búfer latencia retraso",
        true,
        (if buffer_raw != 0 { buffer_raw } else { 9600 }) as f64 / 1920.0,
        1.0,
        10.0,
        1.0,
        format!("{} ms", buffer * 10 / 1920),
        |v, s| s.set_audio_buffer_size((v.round() as u64).max(1) * 1920),
    ));
    audio.push(slider_row(
        "audio-volume",
        t!("settings.audio.volume"),
        None,
        "volume loudness volumen",
        true,
        volume as f64,
        0.0,
        128.0,
        1.0,
        format!("{} %", (volume as f64 / 128.0 * 100.0).round() as i64),
        |v, s| s.set_audio_volume(v.round() as i64),
    ));
    audio.push(toggle_row(
        "audio-start-mic-unmuted",
        t!("settings.audio.mic_unmuted"),
        None,
        "mic voice chat microfono micrófono voz",
        true,
        mic_unmuted,
    ));
    audio.push(inactive(toggle_row(
        "audio-speech-processing",
        t!("settings.audio.speech_processing"),
        Some(t!("settings.audio.speech_processing_desc")),
        "speex noise echo cancel ruido eco voz",
        true,
        speech,
    ), t!("settings.audio.speex_reason")));
    audio.push(inactive(slider_row(
        "audio-noise-suppress",
        t!("settings.audio.noise_suppress"),
        None,
        "noise suppression db ruido suprimir",
        speech,
        noise as f64,
        0.0,
        60.0,
        1.0,
        t!("settings.audio.noise_suppress_value", db = noise),
        |v, s| s.set_noise_suppress_level(v.round() as i64),
    ), t!("settings.audio.speex_reason")));
    audio.push(inactive(slider_row(
        "audio-echo-suppress",
        t!("settings.audio.echo_suppress"),
        None,
        "echo cancellation db eco suprimir",
        speech,
        echo as f64,
        0.0,
        60.0,
        1.0,
        t!("settings.audio.echo_suppress_value", db = echo),
        |v, s| s.set_echo_suppress_level(v.round() as i64),
    ), t!("settings.audio.speex_reason")));

    let mut network = Section::new(t!("settings.audio.section_network"));
    // wifi_dropped_notif_percent: Frame-Verlust im 5-Sekunden-Fenster >
    // X % → EINMALIG pro Session ein Warn-Toast im Stream (live gelesen).
    network.push(slider_row(
        "audio-wifi-dropped",
        t!("settings.audio.wifi_dropped"),
        Some(t!("settings.audio.wifi_dropped_desc")),
        "wifi packet loss indicator warning aviso perdida pérdida paquetes debil débil",
        true,
        wifi as f64,
        0.0,
        100.0,
        1.0,
        t!("settings.audio.wifi_dropped_value", n = wifi),
        |v, s| s.set_wifi_dropped_notif(v.round() as u64),
    ));
    network.push(slider_row(
        "audio-packet-loss-max",
        t!("settings.audio.packet_loss_max"),
        None,
        "packet loss report perdida pérdida paquetes",
        true,
        (loss * 100.0).round(),
        0.0,
        100.0,
        1.0,
        t!("settings.audio.packet_loss_max_value", n = (loss * 100.0).round() as i64),
        |v, s| s.set_packet_loss_reported_max(v.round() / 100.0),
    ));
    network.push(slider_row(
        "audio-reorder-timeout",
        t!("settings.audio.reorder_timeout"),
        Some(t!("settings.audio.reorder_timeout_desc")),
        "jitter reorder buffer latency reordenar espera latencia",
        true,
        reorder as f64,
        1.0,
        200.0,
        1.0,
        t!("settings.audio.reorder_timeout_value", ms = reorder),
        |v, s| s.set_reorder_timeout_ms(v.round() as i64),
    ));
    network.push(toggle_row(
        "audio-idr-on-fec-failure",
        t!("settings.audio.idr_on_fec"),
        Some(t!("settings.audio.idr_on_fec_desc")),
        "keyframe recovery corruption cuadro clave recuperar",
        true,
        idr,
    ));

    let mut notes = Section::new(t!("settings.audio.section_notes"));
    notes.push(info_row(
        t!("settings.audio.buffer_note"),
        "buffer auto default 9600 bufer búfer automatico automático",
    ));

    vec![devices, audio, network, notes]
}

/// „Auto“ (= leerer Wert) + Geräte-Liste.
fn device_options(devices: &[String]) -> Vec<crate::components::SelectOption> {
    let mut options = vec![crate::components::SelectOption::new("", t!("settings.audio.auto"))];
    for device in devices {
        options.push(crate::components::SelectOption::new(device.clone(), device.clone()));
    }
    options
}
