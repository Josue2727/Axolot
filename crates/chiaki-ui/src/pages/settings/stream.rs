//! Settings-Kategorie „Stream“ (QML: `SettingsStream.qml`): Auflösung/FPS/
//! Bitrate/Codec je Konsole (PS4/PS5) und Richtung (Lokal = Playback auf
//! diesem PC, Remote = Playback über Internet). Bitrate resettet auf Auto (0),
//! wenn die Auflösung wechselt — wie im Alt-UI.

use chiaki_i18n::t;
use chiaki_settings::settings::{Codec, ResolutionPreset};

use crate::app::AppShell;

use super::{info_row, opts, select_row, slider_row, ui_select_row, Section};

/// Preset-Bitrate je Auflösungs-Index (0=360p..3=1080p) in kbit/s.
const AUTO_BITRATES: [u64; 4] = [2000, 6000, 10000, 15000];

fn resolution_value(r: ResolutionPreset) -> &'static str {
    match r {
        ResolutionPreset::P360 => "360p",
        ResolutionPreset::P540 => "540p",
        ResolutionPreset::P720 => "720p",
        ResolutionPreset::P1080 => "1080p",
    }
}

fn resolution_index(value: &str) -> usize {
    match value {
        "360p" => 0,
        "540p" => 1,
        "720p" => 2,
        _ => 3,
    }
}

fn codec_value(c: Codec) -> &'static str {
    match c {
        Codec::H264 => "h264",
        Codec::H265 => "h265",
        Codec::H265Hdr => "h265_hdr",
    }
}

pub(crate) fn sections(
    shell: &mut AppShell,
    _needle: &str,
    cx: &mut gpui::Context<AppShell>,
) -> Vec<Section> {
    use super::SettingsUiState;
    let is_ps5 = cx
        .try_global::<SettingsUiState>()
        .map(|s| s.stream_target_ps5)
        .unwrap_or(true);

    let s = shell.backend.settings().lock().unwrap_or_else(|e| e.into_inner());
    let (res_local, res_remote) = if is_ps5 {
        (s.resolution_local_ps5(), s.resolution_remote_ps5())
    } else {
        (s.resolution_local_ps4(), s.resolution_remote_ps4())
    };
    let (fps_local, fps_remote) = if is_ps5 {
        (s.fps_local_ps5(), s.fps_remote_ps5())
    } else {
        (s.fps_local_ps4(), s.fps_remote_ps4())
    };
    let (bitrate_local, bitrate_remote) = if is_ps5 {
        (s.bitrate_local_ps5(), s.bitrate_remote_ps5())
    } else {
        (s.bitrate_local_ps4(), s.bitrate_remote_ps4())
    };
    let codec_local = if is_ps5 { codec_value(s.codec_local_ps5()) } else { "" };
    let codec_remote = if is_ps5 { codec_value(s.codec_remote_ps5()) } else { "" };
    let opengl = s.render_backend() == chiaki_settings::settings::RenderBackend::OpenGL;
    drop(s);

    // Auflösungs-Labels wie im QML (mit Default-Hinweis je Richtung/Target).
    let res_options_local: Vec<_> = if is_ps5 {
        opts(&[
            ("360p", "360p"),
            ("540p", "540p"),
            ("720p", "720p"),
            ("1080p", t!("settings.stream.res_1080_default")),
        ])
    } else {
        opts(&[
            ("360p", "360p"),
            ("540p", "540p"),
            ("720p", t!("settings.stream.res_720_default")),
            ("1080p", "1080p (PS4 Pro)"),
        ])
    };
    let res_options_remote: Vec<_> = if is_ps5 {
        opts(&[
            ("360p", "360p"),
            ("540p", "540p"),
            ("720p", t!("settings.stream.res_720_default")),
            ("1080p", "1080p"),
        ])
    } else {
        res_options_local.clone()
    };

    let codec_options: Vec<_> = if opengl {
        opts(&[("h264", "H264"), ("h265", t!("settings.stream.h265_default"))])
    } else {
        opts(&[
            ("h264", "H264"),
            ("h265", t!("settings.stream.h265_default")),
            ("h265_hdr", "H265 HDR"),
        ])
    };

    // Extra: resolución, fps, códec y extras según lo que puede hacer este PC.
    let mut pc = Section::new(t!("settings.stream.section_pc"));
    pc.push(super::action_row(
        "stream-auto-pc",
        t!("settings.stream.auto"),
        Some(t!("settings.stream.auto_desc")),
        "auto pc hardware gpu detect recommended ajustar automatico automático equipo recomendado tarjeta grafica gráfica",
        true,
        t!("settings.stream.auto_button"),
        false,
        |shell, cx| {
            use crate::components::{ToastData, ToastKind};
            let settings = shell.backend.settings().clone();
            let mut s = settings.lock().unwrap_or_else(|e| e.into_inner());
            let (r, cambios) = crate::plus::ajustar_al_equipo(&mut s, true);
            let guardado = s.save();
            drop(s);
            tracing::info!("plus: set up for this PC: {r:?}; changed: {cambios:?}");
            let toast = match guardado {
                Ok(()) => {
                    let (titulo, motivo) = crate::plus::aviso_del_equipo(&r, !cambios.is_empty());
                    let toast = ToastData::new(ToastKind::Success, titulo)
                        .timeout(std::time::Duration::from_secs(8));
                    match motivo {
                        Some(m) => toast.message(m),
                        None => toast,
                    }
                }
                Err(e) => ToastData::new(
                    ToastKind::Danger,
                    t!("settings.stream.auto_save_failed", error = e),
                ),
            };
            shell.push_toast(toast, cx);
        },
    ));

    let mut target = Section::new(t!("settings.stream.section_target"));
    target.push(ui_select_row(
        "stream-target",
        t!("settings.stream.target"),
        None,
        "console ps4 ps5 consola",
        true,
        opts(&[("ps4", "PS4"), ("ps5", "PS5")]),
        if is_ps5 { "ps5" } else { "ps4" },
        |v, state| state.stream_target_ps5 = v == "ps5",
    ));

    let mut local = Section::new(t!("settings.stream.section_local"));
    let set_local_res = move |v: &str, s: &mut chiaki_settings::settings::Settings| {
        let r = match v {
            "360p" => ResolutionPreset::P360,
            "540p" => ResolutionPreset::P540,
            "1080p" => ResolutionPreset::P1080,
            _ => ResolutionPreset::P720,
        };
        if is_ps5 {
            s.set_resolution_local_ps5(r);
            s.set_bitrate_local_ps5(0); // Auflösungswechsel → Bitrate auf Auto
        } else {
            s.set_resolution_local_ps4(r);
            s.set_bitrate_local_ps4(0);
        }
    };
    local.push(select_row(
        "stream-res-local",
        t!("settings.stream.resolution"),
        None,
        "resolution 360 540 720 1080 resolucion resolución",
        true,
        res_options_local,
        resolution_value(res_local),
        set_local_res,
    ));
    local.push(select_row(
        "stream-fps-local",
        t!("settings.stream.fps"),
        None,
        "framerate 30 60 cuadros",
        true,
        opts(&[("30", "30 fps"), ("60", t!("settings.stream.fps_60_default"))]),
        if fps_local == chiaki_settings::settings::FpsPreset::Fps30 { "30" } else { "60" },
        move |v, s| {
            let fps = if v == "30" {
                chiaki_settings::settings::FpsPreset::Fps30
            } else {
                chiaki_settings::settings::FpsPreset::Fps60
            };
            if is_ps5 {
                s.set_fps_local_ps5(fps);
            } else {
                s.set_fps_local_ps4(fps);
            }
        },
    ));
    local.push(bitrate_row(
        "stream-bitrate-local",
        bitrate_local,
        AUTO_BITRATES[resolution_index(resolution_value(res_local))],
        is_ps5,
        false,
    ));
    local.push(select_row(
        "stream-codec-local",
        t!("settings.stream.codec"),
        None,
        "codec h264 h265 hdr hevc códec",
        is_ps5, // Codec-Row nur für PS5 (wie QML)
        codec_options.clone(),
        codec_local,
        |v, s| {
            let codec = match v {
                "h265" => Codec::H265,
                "h265_hdr" => Codec::H265Hdr,
                _ => Codec::H264,
            };
            s.set_codec_local_ps5(codec);
        },
    ));

    let mut remote = Section::new(t!("settings.stream.section_remote"));
    remote.push(select_row(
        "stream-res-remote",
        t!("settings.stream.resolution"),
        None,
        "resolution 360 540 720 1080 remote resolucion resolución remoto",
        true,
        res_options_remote,
        resolution_value(res_remote),
        move |v, s| {
            let r = match v {
                "360p" => ResolutionPreset::P360,
                "540p" => ResolutionPreset::P540,
                "1080p" => ResolutionPreset::P1080,
                _ => ResolutionPreset::P720,
            };
            if is_ps5 {
                s.set_resolution_remote_ps5(r);
                s.set_bitrate_remote_ps5(0);
            } else {
                s.set_resolution_remote_ps4(r);
                s.set_bitrate_remote_ps4(0);
            }
        },
    ));
    remote.push(select_row(
        "stream-fps-remote",
        t!("settings.stream.fps"),
        None,
        "framerate 30 60 remote cuadros remoto",
        true,
        opts(&[("30", "30 fps"), ("60", t!("settings.stream.fps_60_default"))]),
        if fps_remote == chiaki_settings::settings::FpsPreset::Fps30 { "30" } else { "60" },
        move |v, s| {
            let fps = if v == "30" {
                chiaki_settings::settings::FpsPreset::Fps30
            } else {
                chiaki_settings::settings::FpsPreset::Fps60
            };
            if is_ps5 {
                s.set_fps_remote_ps5(fps);
            } else {
                s.set_fps_remote_ps4(fps);
            }
        },
    ));
    remote.push(bitrate_row(
        "stream-bitrate-remote",
        bitrate_remote,
        AUTO_BITRATES[resolution_index(resolution_value(res_remote))],
        is_ps5,
        true,
    ));
    remote.push(select_row(
        "stream-codec-remote",
        t!("settings.stream.codec"),
        None,
        "codec h264 h265 hdr hevc remote códec remoto",
        is_ps5,
        codec_options,
        codec_remote,
        |v, s| {
            let codec = match v {
                "h265" => Codec::H265,
                "h265_hdr" => Codec::H265Hdr,
                _ => Codec::H264,
            };
            s.set_codec_remote_ps5(codec);
        },
    ));

    let mut notes = Section::new(t!("settings.stream.section_notes"));
    notes.push(info_row(
        t!("settings.stream.notes"),
        "local remote explanation lan internet remoto red casa",
    ));

    vec![pc, target, local, remote, notes]
}

/// Bitrate-Slider (2..100 Mbps, Anzeige „Auto (n Mbps)“ bei 0).
// Extra: `remote` (antes el deslizador de «Remoto» guardaba en la clave de «Local»).
fn bitrate_row(
    id: &'static str,
    current_kbps: u64,
    auto_kbps: u64,
    is_ps5: bool,
    remote: bool,
) -> super::SRow {
    let value = if current_kbps != 0 { current_kbps } else { auto_kbps } as f64 / 1000.0;
    let value_text = if current_kbps != 0 {
        t!("settings.stream.bitrate_mbps", n = current_kbps / 1000)
    } else {
        t!("settings.stream.bitrate_auto", n = auto_kbps / 1000)
    };
    slider_row(
        id,
        t!("settings.stream.bitrate"),
        None,
        "bitrate quality mbps auto calidad automatico",
        true,
        value,
        2.0,
        100.0,
        1.0,
        value_text,
        move |v, s| {
            let kbps = (v * 1000.0).round() as u64;
            match (is_ps5, remote) {
                (true, false) => s.set_bitrate_local_ps5(kbps),
                (true, true) => s.set_bitrate_remote_ps5(kbps),
                (false, false) => s.set_bitrate_local_ps4(kbps),
                (false, true) => s.set_bitrate_remote_ps4(kbps),
            }
        },
    )
}
