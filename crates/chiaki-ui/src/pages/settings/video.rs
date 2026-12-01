//! Settings-Kategorie „Video“ (QML: `SettingsVideo.qml` + v1-Dialoge
//! `DisplaySettingsDialog.qml` / `PlaceboSettingsDialog.qml`): Fenster,
//! Rendering/Decoder, NVIDIA VSR, Stream-Overlay, Display-Feintuning und
//! libplacebo-Renderparameter (`placebo_render_params.ini`, Sektion
//! `placebo_settings` — schreibbar über die chiaki-settings-API).

use chiaki_i18n::t;
use chiaki_settings::settings::{
    Decoder, PlaceboColorAdjustmentPreset, PlaceboColorMappingPreset,
    PlaceboDebandPreset, PlaceboDeinterlaceAlgorithm, PlaceboDownscaler,
    PlaceboFrameMixer, PlaceboGamutMappingFunction, PlaceboPeakDetectionPreset,
    PlaceboPreset, PlaceboSigmoidPreset, PlaceboToneMappingFunction,
    PlaceboToneMappingMetadata, PlaceboUpscaler, RenderBackend, Settings, WindowType,
};

use gpui::IntoElement as _;

use crate::app::AppShell;
use crate::components::{SelectOption, ToastData, ToastKind};

use super::{
    action_row, inactive, opts, select_row, slider_row, text_row, toggle_row, toggle_row_with,
    info_row, Section, SRow,
};

pub(crate) fn sections(
    shell: &mut AppShell,
    needle: &str,
    cx: &mut gpui::Context<AppShell>,
) -> Vec<Section> {
    use super::SettingsUiState;
    let advanced_open = cx
        .try_global::<SettingsUiState>()
        .map(|s| s.advanced_open)
        .unwrap_or(false);
    let searching = !needle.is_empty();

    // Arc klonen, damit der Guard nicht an `shell` borrows.
    let settings = shell.backend.settings().clone();
    let s = settings.lock().unwrap_or_else(|e| e.into_inner());

    let window_custom = s.window_type() == WindowType::CustomResolution;

    // Info-Banner (nur wenn die Video-Kategorie aktiv und keine Suche
    // aktiv ist — bei Suche wird die Kategorie-Liste durchsucht, dort
    // wäre der Hinweis nur Lärm): Rust-Renderer rendert ohne libplacebo.
    let mut sections: Vec<Section> = Vec::new();
    if !searching {
        let mut banner = Section::new(t!("settings.video.section_note"));
        banner.push(super::info_row(
            t!("settings.video.note"),
            "rust renderer libplacebo inactive note nota inactivo",
        ));
        sections.push(banner);
    }

    let mut window = Section::new(t!("settings.video.section_window"));
    window.push(select_row(
        "video-window-type",
        t!("settings.video.window_type"),
        Some(t!("settings.video.window_type_desc")),
        "fullscreen zoom stretch windowed resizable ventana pantalla completa estirar",
        true,
        opts(&[
            ("Selected Resolution", t!("settings.video.window_selected")),
            ("Custom Resolution", t!("settings.video.window_custom")),
            ("Adjust Manually", t!("settings.video.window_adjust")),
            ("Fullscreen", t!("settings.video.window_fullscreen")),
            ("Zoom", t!("settings.video.window_zoom")),
            ("Stretch", t!("settings.video.window_stretch")),
        ]),
        window_type_value(s.window_type()),
        |v, s: &mut Settings| {
            s.set_window_type(match v {
                "Selected Resolution" => WindowType::SelectedResolution,
                "Custom Resolution" => WindowType::CustomResolution,
                "Adjust Manually" => WindowType::AdjustableResolution,
                "Fullscreen" => WindowType::Fullscreen,
                "Zoom" => WindowType::Zoom,
                _ => WindowType::Stretch,
            });
        },
    ));
    // Custom-Auflösung: nur bei window_type = Custom Resolution wirksam —
    // dann nutzt das Connect-Video-Profil width/height statt des Presets
    // (geklemt 360p..1080p — Extra: mehr streamt die PS5 nicht —, gerade Maße; siehe backend::sessions).
    window.push(text_row(
        "video-custom-width",
        t!("settings.video.custom_width"),
        Some(t!("settings.video.custom_width_desc")),
        "width pixels ancho pixeles píxeles",
        window_custom,
        s.custom_resolution_width().to_string(),
        "1920",
        focus_for(cx, "video-custom-width"),
        |v, s| {
            let digits: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
            s.set_custom_resolution_width(digits.parse().unwrap_or(0));
        },
    ));
    window.push(text_row(
        "video-custom-height",
        t!("settings.video.custom_height"),
        Some(t!("settings.video.custom_height_desc")),
        "height pixels alto pixeles píxeles",
        window_custom,
        s.custom_resolution_height().to_string(),
        "1080",
        focus_for(cx, "video-custom-height"),
        |v, s| {
            let digits: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
            s.set_custom_resolution_height(digits.parse().unwrap_or(0));
        },
    ));
    // Doppelklick auf die Video-Fläche → Vollbild-Toggle (Stream-Seite,
    // ClickEvent.click_count ≥ 2 — wie der C++-Double-Click-Handler).
    window.push(toggle_row(
        "video-fullscreen-doubleclick",
        t!("settings.video.fullscreen_doubleclick"),
        Some(t!("settings.video.fullscreen_doubleclick_desc")),
        "double click fullscreen doble clic pantalla completa",
        true,
        s.fullscreen_double_click_enabled(),
    ));
    // Cursor-Hiding: im Stream wird der Mauszeiger über der Video-Fläche
    // versteckt (Stream-Seite, CursorStyle::None), solange gestreamt wird.
    window.push(toggle_row(
        "video-hide-cursor",
        t!("settings.video.hide_cursor"),
        Some(t!("settings.video.hide_cursor_desc")),
        "mouse pointer cursor raton ratón ocultar",
        true,
        s.hide_cursor(),
    ));
    // Benutzerdefinierter Zoom (settings/zoom_factor): > 0 startet den Stream
    // im Zoom-Modus mit Fit-Skala × Faktor; linker Anschlag (−1) = Auto/aus.
    let zoom_factor = s.zoom_factor();
    window.push(slider_row(
        "video-zoom-factor",
        t!("settings.video.zoom_factor"),
        Some(t!("settings.video.zoom_factor_desc")),
        "zoom scale content custom escala personalizado",
        true,
        if zoom_factor > 0.0 { zoom_factor } else { -1.0 },
        -1.0,
        3.0,
        0.25,
        if zoom_factor > 0.0 {
            format!("{} %", (zoom_factor * 100.0).round() as i64)
        } else {
            t!("settings.video.zoom_auto").to_string()
        },
        |v, s| {
            // Alles unter 1.0 gilt als Auto/aus (Key wird auf -1 gesetzt).
            s.set_zoom_factor(if v < 1.0 { -1.0 } else { (v * 100.0).round() / 100.0 });
        },
    ));

    let backend_opengl = s.render_backend() == RenderBackend::OpenGL;
    let mut rendering = Section::new(t!("settings.video.section_rendering"));
    // Video-Ausgabe (GPU-Pfad, settings/video_output): "gpu" erzwingt das
    // D3D11-Sink-Fenster (Zero-Copy), "cpu" den Kompatibilitäts-Pfad,
    // "auto" nur bei Zero-Copy-Kombination — wirksam beim nächsten
    // Session-Start.
    rendering.push(select_row(
        "video-output",
        t!("settings.video.video_output"),
        // Extra (Linux): allí «GPU» es el renderer de gpui (Vulkan), no el sink de D3D11.
        Some(if cfg!(windows) {
            t!("settings.video.video_output_desc")
        } else {
            t!("settings.video.video_output_desc_linux")
        }),
        "video output gpu cpu d3d11 zero copy sink salida",
        true,
        opts(&[
            ("auto", t!("settings.video.auto")),
            (
                "gpu",
                if cfg!(windows) {
                    t!("settings.video.video_output_gpu")
                } else {
                    t!("settings.video.video_output_gpu_linux")
                },
            ),
            ("cpu", t!("settings.video.video_output_cpu")),
        ]),
        &s.video_output(),
        |v, s| s.set_video_output(v),
    ));
    rendering.push(select_row(
        "video-hw-decoder",
        t!("settings.video.hw_decoder"),
        Some(t!("settings.video.hw_decoder_desc")),
        "nvdec cuda d3d11 vaapi hardware decoder decodificador",
        true,
        // Extra (Linux): VA-API en lugar de D3D11VA.
        if cfg!(windows) {
            opts(&[
                ("auto", t!("settings.video.auto")),
                ("cuda", "NVDEC (CUDA)"),
                ("d3d11va", "D3D11VA"),
                ("vulkan", "Vulkan Video"),
                ("none", t!("settings.video.hw_decoder_none")),
            ])
        } else {
            opts(&[
                ("auto", t!("settings.video.auto")),
                ("vaapi", "VA-API"),
                ("cuda", "NVDEC (CUDA)"),
                ("vulkan", "Vulkan Video"),
                ("none", t!("settings.video.hw_decoder_none")),
            ])
        },
        &s.hw_decoder(),
        |v, s| s.set_hardware_decoder(v.to_string()),
    ));
    rendering.push(inactive(
        select_row(
            "video-decoder",
            t!("settings.video.decoder"),
            Some(t!("settings.video.decoder_desc")),
            "decoder ffmpeg pi software decodificador",
            true,
            opts(&[("ffmpeg", "FFmpeg"), ("pi", t!("settings.video.decoder_pi"))]),
            decoder_value(s.decoder()),
            |v, s| {
                s.set_decoder(if v == "pi" { Decoder::Pi } else { Decoder::Ffmpeg });
            },
        ),
        t!("settings.video.decoder_reason"),
    ));
    // vsync: steuert das Present-Interval des D3D11-Sink-Fensters (GPU-Pfad,
    // wirksam beim Session-Start). Aus = Present(0) ohne Sync (niedrigste
    // Latenz); an = SyncInterval 1 — der Inhaltswechsel rückt auf Vblank-
    // Grenzen (gleichmäßige Kadenz, +bis 1 Refresh-Intervall Latenz).
    let solo_win_video_vsync = rendering.filas(); // Extra (Linux): ver Section::solo_windows
    rendering.push(toggle_row(
        "video-vsync",
        t!("settings.video.vsync"),
        Some(t!("settings.video.vsync_desc")),
        "vsync tearing fluent sync interval sincronizacion sincronización vertical",
        true,
        s.vsync_enabled(),
    ));
    // frame_pacing: Der Sink präsentiert Frames an einem gleichmäßigen
    // 1/FPS-Takt statt bei Netzwerk-Ankunft — Burst-Paare werden auf
    // Folge-Ticks verteilt (das libplacebo-Frame-Mixer-Verhalten des
    // C++-Clients). Kostet im Mittel ~8 ms Latenz bei 60 fps.
    rendering.push(toggle_row(
        "video-frame-pacing",
        t!("settings.video.frame_pacing"),
        Some(t!("settings.video.frame_pacing_desc")),
        "frame pacing smooth judder cadence timing ritmo cuadros fluido",
        true,
        s.frame_pacing(),
    ));
    rendering.solo_windows(solo_win_video_vsync);
    rendering.push(inactive(
        select_row(
            "video-render-backend",
            t!("settings.video.render_backend"),
            Some(t!("settings.video.render_backend_desc")),
            "vulkan opengl gpu motor renderizado",
            true,
            opts(&[("vulkan", "Vulkan"), ("opengl", "OpenGL")]),
            if backend_opengl { "opengl" } else { "vulkan" },
            |v, s| {
                s.set_render_backend(if v == "opengl" {
                    RenderBackend::OpenGL
                } else {
                    RenderBackend::Vulkan
                });
            },
        ),
        t!("settings.video.render_backend_reason"),
    ));
    rendering.push(inactive(
        toggle_row(
            "video-vulkan-deferred-swap",
            t!("settings.video.vulkan_deferred_swap"),
            None,
            "swapchain vulkan",
            !backend_opengl,
            s.vulkan_deferred_swap(),
        ),
        t!("settings.video.vulkan_deferred_swap_reason"),
    ));
    rendering.push(inactive(
        select_row(
            "video-render-preset",
            t!("settings.video.render_preset"),
            Some(t!("settings.video.render_preset_desc")),
            "quality upscaling preset placebo calidad preajuste escalado",
            true,
            opts(&[
                ("fast", t!("settings.video.preset_fast")),
                ("default", t!("settings.video.preset_default")),
                ("high_quality", t!("settings.video.preset_high_quality")),
                ("high_quality_spatial", t!("settings.video.preset_high_quality_spatial")),
                ("high_quality_advanced_spatial", t!("settings.video.preset_high_quality_advanced_spatial")),
                ("custom", t!("settings.video.preset_custom")),
            ]),
            preset_value(s.placebo_preset()),
            |v, s| {
                s.set_placebo_preset(match v {
                    "fast" => PlaceboPreset::Fast,
                    "default" => PlaceboPreset::Default,
                    "high_quality" => PlaceboPreset::HighQuality,
                    "high_quality_spatial" => PlaceboPreset::HighQualitySpatial,
                    "high_quality_advanced_spatial" => PlaceboPreset::HighQualityAdvancedSpatial,
                    _ => PlaceboPreset::Custom,
                });
            },
        ),
        t!("settings.video.render_preset_reason"),
    ));
    rendering.push(inactive(
        select_row(
            "video-frame-mixer",
            t!("settings.video.frame_mixer"),
            Some(t!("settings.video.frame_mixer_desc")),
            "interpolation motion interpolacion interpolación movimiento mezclador",
            true,
            opts(&[
                ("none", t!("settings.video.mixer_none")),
                ("oversample", "Oversample"),
                ("hermite", "Hermite"),
                ("linear", t!("settings.video.mixer_linear")),
                ("cubic", t!("settings.video.mixer_cubic")),
            ]),
            frame_mixer_value(s.placebo_frame_mixer()),
            |v, s| {
                s.set_placebo_frame_mixer(match v {
                    "oversample" => PlaceboFrameMixer::Oversample,
                    "hermite" => PlaceboFrameMixer::Hermite,
                    "linear" => PlaceboFrameMixer::Linear,
                    "cubic" => PlaceboFrameMixer::Cubic,
                    _ => PlaceboFrameMixer::None,
                });
            },
        ),
        t!("settings.video.placebo_reason"),
    ));

    let vsr = s.nv_vsr_enabled();
    let amd_sr = s.amd_vsr_enabled();
    let mut vsr_section = Section::new(t!("settings.video.section_vsr"));
    // Extra: qué GPU usa Axolot y qué tiene (calculado una vez por proceso), y RTX Video del
    // driver NVIDIA antes que AMD y Maxine.
    let gpu = chiaki_nvidia::resumen::resumen();
    vsr_section.push(info_row(
        &gpu_en_uso(gpu),
        "gpu graphics card tarjeta grafica gráfica nvidia amd intel driver integrada",
    ));
    let rtx_vsr = s.nv_rtx_vsr_enabled();
    let rtx_hdr = s.nv_rtx_hdr_enabled();
    vsr_section.push(toggle_row_with(
        "video-nv-rtx-vsr",
        t!("settings.video.rtx_vsr"),
        Some(t!("settings.video.rtx_vsr_desc")),
        "rtx video super resolution vsr nvidia ai upscale 4k escalado nitido nítido superresolucion superresolución",
        true,
        rtx_vsr,
        |v, s| s.set_nv_rtx_vsr_enabled(v),
    ));
    vsr_section.push(toggle_row_with(
        "video-nv-rtx-hdr",
        t!("settings.video.rtx_hdr"),
        Some(t!("settings.video.rtx_hdr_desc")),
        "rtx video hdr truehdr nvidia sdr brillo",
        true,
        rtx_hdr,
        |v, s| s.set_nv_rtx_hdr_enabled(v),
    ));
    vsr_section.push(info_row(&estado_rtx(gpu), "rtx status estado nvidia driver listo"));
    // Extra: superresolución de Intel (Arc o integrada Xe), por el mismo camino que RTX Video.
    let intel_vsr = s.intel_vsr_enabled();
    vsr_section.push(toggle_row_with(
        "video-intel-vsr",
        t!("settings.video.intel_vsr"),
        Some(t!("settings.video.intel_vsr_desc")),
        "intel arc xe vsr super resolution upscale integrated igpu integrada escalado nitido nítido superresolucion superresolución",
        true,
        intel_vsr,
        |v, s| s.set_intel_vsr_enabled(v),
    ));
    vsr_section.push(info_row(&estado_intel(gpu), "intel status estado arc xe listo"));
    vsr_section.push(toggle_row(
        "video-amd-vsr",
        t!("settings.video.amd_sr"),
        Some(t!("settings.video.amd_sr_desc")),
        "amd radeon videosr fsr upscale sharp escalado nitido nítido superresolucion superresolución",
        true,
        amd_sr,
    ));
    vsr_section.push(info_row(&estado_amd(gpu), "amd status estado radeon listo")); // Extra
    // Extra: fluidez AMD (imágenes intermedias con AMF FRC; F6 durante el stream).
    let amd_frc = s.amd_frc_enabled();
    vsr_section.push(toggle_row_with(
        "video-amd-frc",
        t!("settings.video.amd_frc"),
        Some(t!("settings.video.amd_frc_desc")),
        "amd radeon fluidez smoothness frame generation interpolation interpolacion interpolación frc fps fluido 60 120",
        true,
        amd_frc,
        |v, s| s.set_amd_frc_enabled(v),
    ));
    vsr_section.push(toggle_row(
        "video-nv-vsr",
        t!("settings.video.vsr"),
        Some(t!("settings.video.vsr_desc")),
        "vsr ai upscale sharp rtx ia escalado nitido nítido",
        true,
        vsr,
    ));
    vsr_section.push(select_row(
        "video-nv-vsr-scale",
        t!("settings.video.vsr_scale"),
        Some(t!("settings.video.vsr_scale_desc")),
        "scale factor resolution escalado factor resolucion resolución",
        vsr,
        opts(&[
            ("0", t!("settings.video.vsr_scale_auto")),
            ("150", "1.5x"),
            ("200", "2x"),
            ("300", "3x"),
            ("400", "4x"),
        ]),
        &s.nv_vsr_scale().to_string(),
        |v, s| s.set_nv_vsr_scale(v.parse().unwrap_or(0)),
    ));
    // QualityLevel des VSR-Netzes (SDK: 1 low, 2 medium, 3 high); Auto
    // entspricht dem C++-Verhalten (high ab 3x Scale, sonst medium).
    vsr_section.push(select_row(
        "video-nv-vsr-quality",
        t!("settings.video.vsr_quality"),
        Some(t!("settings.video.vsr_quality_desc")),
        "vsr quality level ai network calidad ia",
        vsr,
        opts(&[
            ("0", t!("settings.video.auto")),
            ("1", t!("settings.video.quality_low")),
            ("2", t!("settings.video.quality_medium")),
            ("3", t!("settings.video.quality_high")),
        ]),
        &s.nv_vsr_quality().to_string(),
        |v, s| s.set_nv_vsr_quality(v.parse().unwrap_or(0)),
    ));
    vsr_section.push(text_row(
        "video-nv-vsr-sdk-path",
        t!("settings.video.vsr_sdk_path"),
        Some(t!("settings.video.vsr_sdk_path_desc")),
        "sdk path dll ruta carpeta",
        vsr,
        s.nv_vsr_sdk_path(),
        "C:\\Program Files\\NVIDIA Corporation\\VFXSDK\\VideoFX\\bin",
        focus_for(cx, "video-nv-vsr-sdk-path"),
        |v, s| s.set_nv_vsr_sdk_path(v),
    ));
    // Verfügbarkeits-Status (dieselbe Prüfung wie das Session-Gate): der User
    // soll direkt sehen, WARUM VSR aus bleibt, statt im Stream nur nach dem
    // fehlenden Badge zu suchen.
    let vsr_sdk = chiaki_media::vsr::sdk_dir_resolvable({
        let path = s.nv_vsr_sdk_path();
        (!path.trim().is_empty()).then_some(std::path::PathBuf::from(path))
    }
    .as_deref());
    let vsr_cuda = chiaki_media::vsr::cuda_available();
    vsr_section.push(info_row(
        if !vsr_cuda {
            t!("settings.video.vsr_status_no_cuda")
        } else if !vsr_sdk {
            t!("settings.video.vsr_status_no_sdk")
        } else {
            t!("settings.video.vsr_status_ready")
        },
        "vsr status sdk nvidia ready available estado listo",
    ));
    vsr_section.push(toggle_row(
        "video-show-vsr-badge",
        t!("settings.video.vsr_badge"),
        Some(t!("settings.video.vsr_badge_desc")),
        "vsr badge indicator overlay hud insignia indicador",
        vsr || amd_sr || rtx_vsr || rtx_hdr || amd_frc || intel_vsr, // Extra: RTX Video, fluidez AMD, Intel
        s.show_vsr_badge(),
    ));
    vsr_section.push(super::info_row(
        t!("settings.video.vsr_requirement"),
        "vsr requirement rtx requisito",
    ));

    // Stream Overlay: Master + pro-Badge-Einzel-Toggles + Debug-Zeile —
    // alle live wirksam (das Stream-HUD liest die Keys 1×/Frame live aus
    // dem Settings-Lock; kein Session-Neustart nötig). Der VSR-Badge-Toggle
    // bleibt bewusst in der VSR-Sektion (Abhängigkeit `visible: vsr`).
    let mut overlay = Section::new(t!("settings.video.section_overlay"));
    overlay.push(toggle_row(
        "video-show-stream-stats",
        t!("settings.video.show_stats"),
        Some(t!("settings.video.show_stats_desc")),
        "hud overlay stats debug bitrate fps latency master estadisticas estadísticas latencia",
        true,
        s.show_stream_stats(),
    ));
    overlay.push(toggle_row(
        "video-overlay-bitrate",
        t!("settings.video.badge_bitrate"),
        Some(t!("settings.video.badge_bitrate_desc")),
        "hud overlay badge bitrate mbit insignia",
        true,
        s.overlay_bitrate(),
    ));
    overlay.push(toggle_row(
        "video-overlay-rtt",
        t!("settings.video.badge_rtt"),
        Some(t!("settings.video.badge_rtt_desc")),
        "hud overlay badge rtt latency ping insignia latencia",
        true,
        s.overlay_rtt(),
    ));
    overlay.push(toggle_row(
        "video-overlay-loss",
        t!("settings.video.badge_loss"),
        Some(t!("settings.video.badge_loss_desc")),
        "hud overlay badge loss packet insignia perdida pérdida paquetes",
        true,
        s.overlay_loss(),
    ));
    overlay.push(toggle_row(
        "video-overlay-frametime",
        t!("settings.video.badge_frametime"),
        Some(t!("settings.video.badge_frametime_desc")),
        "hud overlay badge frame time insignia tiempo cuadro",
        true,
        s.overlay_frametime(),
    ));
    overlay.push(toggle_row(
        "video-overlay-fps",
        t!("settings.video.badge_fps"),
        Some(t!("settings.video.badge_fps_desc")),
        "hud overlay badge fps framerate insignia cuadros",
        true,
        s.overlay_fps(),
    ));
    overlay.push(toggle_row(
        "video-overlay-audio",
        t!("settings.video.badge_audio"),
        Some(t!("settings.video.badge_audio_desc")),
        "hud overlay badge audio buffer insignia bufer búfer",
        true,
        s.overlay_audio(),
    ));
    overlay.push(toggle_row(
        "video-overlay-decoder",
        t!("settings.video.badge_decoder"),
        Some(t!("settings.video.badge_decoder_desc")),
        "hud overlay badge decoder backend insignia decodificador",
        true,
        s.overlay_decoder(),
    ));
    overlay.push(toggle_row(
        "video-overlay-haptics",
        t!("settings.video.badge_haptics"),
        Some(t!("settings.video.badge_haptics_desc")),
        "hud overlay badge haptics rumble insignia vibracion vibración",
        true,
        s.overlay_haptics(),
    ));
    overlay.push(toggle_row(
        "video-overlay-debug",
        t!("settings.video.debug_line"),
        Some(t!("settings.video.debug_line_desc")),
        "hud overlay debug line drops p95 sink slot conv depuracion depuración",
        true,
        s.overlay_debug(),
    ));

    // Virtuelle Kamera (HANDOFF §8): Stream-Inhalt in die „OBS Virtual
    // Camera“ feeden — Discord/OBS binden sie als normale Webcam ein.
    // Verfügbarkeit einmalig pro Seitenaufruf im Seiten-Zustand cachen
    // (RegOpenKey, nicht pro Frame).
    let cam_available = {
        let state = cx.global_mut::<SettingsUiState>();
        if state.virtualcam_available.is_none() {
            state.virtualcam_available = Some(chiaki_virtualcam::obs_virtualcam_available());
        }
        state.virtualcam_available.unwrap_or(false)
    };
    let mut virtualcam = Section::new(t!("settings.video.section_virtualcam"));
    virtualcam.push(toggle_row(
        "video-virtualcam-enabled",
        t!("settings.video.virtualcam"),
        Some(t!("settings.video.virtualcam_desc")),
        "virtual camera webcam obs discord stream feed camara cámara virtual",
        true,
        s.virtualcam_enabled(),
    ));
    virtualcam.push(select_row(
        "video-virtualcam-resolution",
        t!("settings.video.camera_resolution"),
        Some(t!("settings.video.camera_resolution_desc")),
        "virtual camera resolution 720 1080 downscale camara cámara resolucion resolución",
        true,
        opts(&[
            ("stream", t!("settings.video.camera_res_stream")),
            ("720p", "720p"),
            ("1080p", "1080p"),
        ]),
        &s.virtualcam_resolution(),
        |v, s| s.set_virtualcam_resolution(v),
    ));
    virtualcam.push(info_row(
        if cam_available {
            t!("settings.video.cam_found")
        } else {
            t!("settings.video.cam_missing")
        },
        "virtual camera status obs installed discord camara cámara estado instalada",
    ));
    virtualcam.push(toggle_row_with(
        "video-virtualcam-autostart",
        // Extra (Linux): el arranque es el de la sesión (autostart XDG), no el de Windows.
        if cfg!(windows) { t!("settings.video.autostart") } else { t!("settings.video.autostart_session") },
        Some(if cfg!(windows) {
            t!("settings.video.autostart_desc")
        } else {
            t!("settings.video.autostart_session_desc")
        }),
        "virtual camera autostart windows headless background inicio camara cámara sin ventana",
        true,
        s.virtualcam_autostart(),
        |v, s| {
            s.set_virtualcam_autostart(v);
            if let Err(err) = chiaki_virtualcam::set_autostart(v) {
                tracing::warn!("Virtual camera autostart: {err}");
            }
        },
    ));
    // Headless-Feed JETZT starten/stoppen (separater, fensterloser Prozess
    // mit Kamera — bei VSR mit VSR-Output — und lokalem Ton). Liveness
    // über den Instanz-Mutex (auch nach hartem Kill korrekt).
    let headless_running = chiaki_virtualcam::is_running();
    if headless_running {
        let pid = chiaki_virtualcam::ipc::running_pid(&chiaki_virtualcam::ipc::default_pid_path());
        virtualcam.push(info_row(
            &match pid {
                Some(p) => t!("settings.video.headless_running_pid", pid = p),
                None => t!("settings.video.headless_running").to_string(),
            },
            "headless feed running status sin ventana estado",
        ));
        virtualcam.push(action_row(
            "video-virtualcam-headless-stop",
            t!("settings.video.headless"),
            Some(t!("settings.video.headless_stop_desc")),
            "headless feed stop quit detener parar sin ventana",
            true,
            t!("settings.video.headless_stop"),
            false,
            |shell, cx| {
                // WICHTIG: shell.push_toast (NICHT super::push_toast) — wir
                // sind bereits in shell.update() (action_row-Wrapper); ein
                // zweites update() auf dieselbe Entity panickt (gpui
                // Re-Entry, siehe HANDOFF Fix-Runde 7) und reißt die App ab.
                if chiaki_virtualcam::request_stop() {
                    shell.push_toast(
                        ToastData::new(ToastKind::Info, t!("settings.video.headless")).message(
                            t!("settings.video.headless_stop_sent"),
                        ),
                        cx,
                    );
                } else {
                    shell.push_toast(
                        ToastData::new(ToastKind::Warn, t!("settings.video.headless")).message(
                            t!("settings.video.headless_not_running"),
                        ),
                        cx,
                    );
                }
            },
        ));
    } else {
        virtualcam.push(action_row(
            "video-virtualcam-headless-start",
            t!("settings.video.headless"),
            Some(t!("settings.video.headless_start_desc")),
            "headless feed start now windowless iniciar sin ventana",
            true,
            t!("settings.video.headless_start"),
            false,
            |shell, cx| {
                // shell.push_toast statt super::push_toast (Re-Entry, siehe oben).
                match crate::backend::vcam::start_headless_now(&shell.backend) {
                    Ok(pid) => shell.push_toast(
                        ToastData::new(ToastKind::Success, t!("settings.video.headless_started")).message(
                            t!("settings.video.headless_started_msg", pid = pid),
                        ),
                        cx,
                    ),
                    Err(err) => shell.push_toast(
                        ToastData::new(ToastKind::Warn, t!("settings.video.headless")).message(err),
                        cx,
                    ),
                }
            },
        ));
    }

    let ft_display_reason = t!("settings.video.display_reason");
    let mut display = Section::new(t!("settings.video.section_display"));
    display.push(inactive(
        select_row(
            "video-display-prim",
            t!("settings.video.display_prim"),
            Some(t!("settings.video.display_prim_desc")),
            "hdr display primaries gamut color pantalla primarios gama",
            true,
            indexed_options(primaries_labels()),
            &s.display_target_prim().to_string(),
            |v, s| s.set_display_target_prim(v.parse().unwrap_or(0)),
        ),
        ft_display_reason,
    ));
    display.push(inactive(
        select_row(
            "video-display-trc",
            t!("settings.video.display_trc"),
            Some(t!("settings.video.display_trc_desc")),
            "hdr display trc gamma transfer pantalla transferencia curva",
            true,
            indexed_options(trc_labels()),
            &s.display_target_trc().to_string(),
            |v, s| s.set_display_target_trc(v.parse().unwrap_or(0)),
        ),
        ft_display_reason,
    ));
    let peak = s.display_target_peak();
    display.push(inactive(
        select_row(
            "video-display-peak-mode",
            t!("settings.video.display_peak"),
            Some(t!("settings.video.display_peak_desc")),
            "hdr peak nits sdr pico brillo",
            true,
            opts(&[("0", t!("settings.video.auto")), ("1000", t!("settings.video.numeric_value"))]),
            if peak == 0 { "0" } else { "1000" },
            |v, s| s.set_display_target_peak(if v == "0" { 0 } else { 1000 }),
        ),
        ft_display_reason,
    ));
    display.push(inactive(
        slider_row(
            "video-display-peak-value",
            t!("settings.video.display_peak_value"),
            Some(t!("settings.video.display_peak_value_desc")),
            "hdr peak nits pico valor",
            peak != 0,
            peak.max(10) as f64,
            10.0,
            10000.0,
            10.0,
            format!("{peak} nits"),
            |v, s| s.set_display_target_peak(v.round() as i64),
        ),
        ft_display_reason,
    ));
    let contrast = s.display_target_contrast();
    display.push(inactive(
        select_row(
            "video-display-contrast-mode",
            t!("settings.video.display_contrast"),
            Some(t!("settings.video.display_contrast_desc")),
            "hdr contrast infinity contraste infinito",
            true,
            opts(&[
                ("0", t!("settings.video.auto")),
                ("-1", t!("settings.video.infinity")),
                ("1000", t!("settings.video.numeric_value")),
            ]),
            &match contrast {
                -1 => "-1".to_string(),
                0 => "0".to_string(),
                other => other.to_string(),
            },
            |v, s| {
                let value: i64 = v.parse().unwrap_or(0);
                // „Numeric Value“ startet bei 1000 (wie im v1-Dialog).
                s.set_display_target_contrast(if value > 0 { 1000 } else { value });
            },
        ),
        ft_display_reason,
    ));
    display.push(inactive(
        slider_row(
            "video-display-contrast-value",
            t!("settings.video.display_contrast_value"),
            None,
            "hdr contrast value contraste valor",
            contrast > 0,
            contrast.max(10) as f64,
            10.0,
            1000000.0,
            1000.0,
            format!("{contrast}"),
            |v, s| s.set_display_target_contrast(v.round() as i64),
        ),
        ft_display_reason,
    ));

    // Extra (Linux): las mejoras de imagen (RTX Video, AMD, Maxine) viven en el sink de D3D11.
    // En Linux la sección queda en una nota hasta que haya un sink por GPU.
    vsr_section.solo_windows(0);
    if !cfg!(windows) {
        vsr_section.push(super::info_row(
            t!("settings.video.linux_enhance_note"),
            "linux rtx vsr hdr amd fsr upscale escalado mejoras imagen",
        ));
    }
    sections.extend([window, rendering, vsr_section, virtualcam, overlay, display]);
    // Extra: «Pantalla grande en VR» (solo en las compilaciones con OpenXR).
    sections.extend(super::vr::seccion(&s));

    // Rendering-Fine-Tuning (libplacebo) — nur beim Custom-Preset sichtbar
    // (wie QML `visible: filterMatch && videoPreset === 5`); die
    // „Erweitert“-Sektionen sind eingeklappt und öffnen sich bei der Suche.
    if s.placebo_preset() == PlaceboPreset::Custom {
        sections.push(fine_tuning_upscaling(&s));
        sections.push(fine_tuning_deband(&s));
        sections.push(fine_tuning_sigmoid(&s));
        if advanced_open || searching {
            sections.push(fine_tuning_deinterlace(&s));
            sections.push(fine_tuning_color_adjustment(&s));
            sections.push(fine_tuning_peak_detection(&s));
            sections.push(fine_tuning_color_mapping(&s));
            sections.push(fine_tuning_tone_mapping(&s));
        }
    }
    drop(s);

    // „Erweitert“-Umschalter für die Fine-Tuning-Sektionen.
    let mut advanced = Section::new(t!("settings.video.section_advanced"));
    advanced.push(SRow {
        search: "advanced show more fine tuning placebo avanzado mostrar ajuste fino".to_string(),
        visible: true,
        element: crate::components::Button::new("video-advanced-toggle", if advanced_open { t!("settings.video.advanced_hide") } else { t!("settings.video.advanced_show") })
            .variant(crate::components::ButtonVariant::Ghost)
            .on_click(|_, _w, cx| {
                super::mutate_state(cx, |s| s.advanced_open = !s.advanced_open);
            })
            .into_any_element(),
        inactive: None,
    });
    sections.push(advanced);

    sections
}
// Index-basierte Select-Optionen (Wert = Index-String, z. B. Display-Enums).
fn indexed_options(labels: Vec<String>) -> Vec<SelectOption> {
    labels
        .into_iter()
        .enumerate()
        .map(|(i, label)| SelectOption::new(i.to_string(), label))
        .collect()
}

/// Opciones de «Target primaries» (el valor es el índice que guarda el INI).
fn primaries_labels() -> Vec<String> {
    let estandar = |n: &str| t!("settings.video.gamut_standard", name = n);
    let wide = |n: &str| t!("settings.video.gamut_wide", name = n);
    vec![
        t!("settings.video.auto").to_string(),
        estandar("ITU-R Rec. BT.601 NTSC"),
        estandar("ITU-R Rec. BT.601 PAL"),
        estandar("ITU-R Rec. BT.709"),
        estandar("ITU-R Rec. BT.470 M"),
        estandar("EBU Tech. 3213-E"),
        wide("ITU-R Rec. BT.2020"),
        wide("Apple RGB"),
        wide("Adobe RGB"),
        wide("ProPhoto RGB"),
        wide(t!("settings.video.prim_cie1931")),
        wide("DCI-P3"),
        wide(t!("settings.video.prim_dci_p3_d65")),
        wide("Panasonic V-Gamut"),
        wide("Sony S-Gamut"),
        wide(t!("settings.video.prim_film_c")),
        wide("ACES Primaries #0"),
        wide("ACES Primaries #1"),
    ]
}

/// Opciones de «Target transfer characteristics» (el valor es el índice del INI).
fn trc_labels() -> Vec<String> {
    let gamma = |n: &str| t!("settings.video.trc_pure_gamma", n = n);
    vec![
        t!("settings.video.auto").to_string(),
        "ITU-R Rec. BT.1886 (SDR)".to_string(),
        "IEC 61966-2-4 sRGB (SDR)".to_string(),
        t!("settings.video.trc_linear").to_string(),
        gamma("1.8"),
        gamma("2.0"),
        gamma("2.2"),
        gamma("2.4"),
        gamma("2.6"),
        gamma("2.8"),
        "ProPhoto RGB (SDR)".to_string(),
        "Digital Cinema Distribution Master (SDR)".to_string(),
        "ITU-R BT.2100 PQ / SMPTE ST2048 (HDR)".to_string(),
        "ITU-R BT.2100 HLG / ARIB STD-B67 (HDR)".to_string(),
        "Panasonic V-Log (HDR)".to_string(),
        "Sony S-Log1 (HDR)".to_string(),
        "Sony S-Log2 (HDR)".to_string(),
    ]
}
// ---------------------------------------------------------------------------
// Fine-Tuning-Sektionen (placebo_render_params.ini → placebo_settings/*)
// ---------------------------------------------------------------------------

const UPSCALERS: [(&str, PlaceboUpscaler); 14] = [
    ("none", PlaceboUpscaler::None),
    ("nearest", PlaceboUpscaler::Nearest),
    ("bilinear", PlaceboUpscaler::Bilinear),
    ("oversample", PlaceboUpscaler::Oversample),
    ("bicubic", PlaceboUpscaler::Bicubic),
    ("gaussian", PlaceboUpscaler::Gaussian),
    ("catmull_rom", PlaceboUpscaler::CatmullRom),
    ("lanczos", PlaceboUpscaler::Lanczos),
    ("ewa_lanczos", PlaceboUpscaler::EwaLanczos),
    ("ewa_lanczossharp", PlaceboUpscaler::EwaLanczosSharp),
    ("ewa_lanczos4sharpest", PlaceboUpscaler::EwaLanczos4Sharpest),
    ("fsr", PlaceboUpscaler::Fsr),
    ("fsrcnnx_x2_8_0_4_1", PlaceboUpscaler::Fsrcnnx8),
    ("fsrcnnx_x2_16_0_4_1", PlaceboUpscaler::Fsrcnnx16),
];

const DOWNSCALERS: [(&str, PlaceboDownscaler); 9] = [
    ("none", PlaceboDownscaler::None),
    ("box", PlaceboDownscaler::Box),
    ("hermite", PlaceboDownscaler::Hermite),
    ("bilinear", PlaceboDownscaler::Bilinear),
    ("bicubic", PlaceboDownscaler::Bicubic),
    ("gaussian", PlaceboDownscaler::Gaussian),
    ("catmull_rom", PlaceboDownscaler::CatmullRom),
    ("mitchell", PlaceboDownscaler::Mitchell),
    ("lanczos", PlaceboDownscaler::Lanczos),
];

const GAMUTS: [(&str, PlaceboGamutMappingFunction); 10] = [
    ("clip", PlaceboGamutMappingFunction::Clip),
    ("perceptual", PlaceboGamutMappingFunction::Perceptual),
    ("softclip", PlaceboGamutMappingFunction::SoftClip),
    ("relative", PlaceboGamutMappingFunction::Relative),
    ("saturation", PlaceboGamutMappingFunction::Saturation),
    ("absolute", PlaceboGamutMappingFunction::Absolute),
    ("desaturate", PlaceboGamutMappingFunction::Desaturate),
    ("darken", PlaceboGamutMappingFunction::Darken),
    ("highlight", PlaceboGamutMappingFunction::Highlight),
    ("linear", PlaceboGamutMappingFunction::Linear),
];

const TONES: [(&str, PlaceboToneMappingFunction); 12] = [
    ("clip", PlaceboToneMappingFunction::Clip),
    ("spline", PlaceboToneMappingFunction::Spline),
    ("st2094-40", PlaceboToneMappingFunction::St209440),
    ("st2094-10", PlaceboToneMappingFunction::St209410),
    ("bt2390", PlaceboToneMappingFunction::Bt2390),
    ("bt2446a", PlaceboToneMappingFunction::Bt2446a),
    ("reinhard", PlaceboToneMappingFunction::Reinhard),
    ("mobius", PlaceboToneMappingFunction::Mobius),
    ("hable", PlaceboToneMappingFunction::Hable),
    ("gamma", PlaceboToneMappingFunction::Gamma),
    ("linear", PlaceboToneMappingFunction::Linear),
    ("linearlight", PlaceboToneMappingFunction::LinearLight),
];

const TONE_METADATA: [(&str, PlaceboToneMappingMetadata); 5] = [
    ("any", PlaceboToneMappingMetadata::Any),
    ("none", PlaceboToneMappingMetadata::None),
    ("hdr10", PlaceboToneMappingMetadata::Hdr10),
    ("hdr10plus", PlaceboToneMappingMetadata::Hdr10Plus),
    ("cie_y", PlaceboToneMappingMetadata::CieY),
];

const DEINTERLACE_ALGOS: [(&str, PlaceboDeinterlaceAlgorithm); 4] = [
    ("weave", PlaceboDeinterlaceAlgorithm::Weave),
    ("bob", PlaceboDeinterlaceAlgorithm::Bob),
    ("yadif", PlaceboDeinterlaceAlgorithm::Yadif),
    ("bwdif", PlaceboDeinterlaceAlgorithm::Bwdif),
];



/// Presets/Enums ohne „None = leerer String“-Semantik.
fn no_empty_name<E>(_: E) -> Option<&'static str> {
    None
}

// Die generischen Helfer für Placebo-Rows (direkt über die Settings-API).
// Jede Fine-Tuning-Row ist im Rust-Build inaktiv (kein libplacebo) und wird
// zentral hier mit dem Inaktiv-Hinweis markiert.
mod ft {
    use super::Settings;
    use crate::pages::settings::{inactive, select_row, slider_row, toggle_row_with, SRow};
    use chiaki_i18n::t;

    pub(super) fn bool_row(
        id: &'static str,
        label: &str,
        subtitle: Option<&str>,
        value: bool,
        set: fn(&mut Settings, bool),
    ) -> SRow {
        inactive(
            toggle_row_with(
                id,
                label,
                subtitle,
                "placebo fine tuning ajuste fino",
                true,
                value,
                move |v, s| set(s, v),
            ),
            t!("settings.video.placebo_reason"),
        )
    }

    pub(super) fn enum_row<E: Copy + PartialEq>(
        id: &'static str,
        label: &str,
        subtitle: Option<&str>,
        pairs: &'static [(&'static str, E)],
        current: E,
        name_of: fn(E) -> Option<&'static str>, // INI-Name ("" = Key entfernt)
        set: fn(&mut Settings, E),
    ) -> SRow {
        let options: Vec<crate::components::SelectOption> =
            pairs.iter().map(|(name, _)| crate::components::SelectOption::new(*name, *name)).collect();
        inactive(
            select_row(
                id,
                label,
                subtitle,
                "placebo fine tuning ajuste fino",
                true,
                options,
                name_of(current).unwrap_or("").to_string(),
                move |v, s| {
                    if let Some((_, e)) = pairs.iter().find(|(name, _)| *name == v) {
                        set(s, *e);
                    }
                },
            ),
            t!("settings.video.placebo_reason"),
        )
    }

    pub(super) fn float_row(
        id: &'static str,
        label: &str,
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        suffix: &str,
        set: fn(&mut Settings, f64),
    ) -> SRow {
        inactive(
            slider_row(
                id,
                label,
                None,
                "placebo fine tuning ajuste fino",
                true,
                value,
                min,
                max,
                step,
                format!("{value:.2}{suffix}"),
                move |v, s| set(s, v),
            ),
            t!("settings.video.placebo_reason"),
        )
    }

    pub(super) fn int_row(
        id: &'static str,
        label: &str,
        value: i64,
        min: i64,
        max: i64,
        step: i64,
        suffix: &str,
        set: fn(&mut Settings, i64),
    ) -> SRow {
        inactive(
            slider_row(
                id,
                label,
                None,
                "placebo fine tuning ajuste fino",
                true,
                value as f64,
                min as f64,
                max as f64,
                step as f64,
                format!("{value}{suffix}"),
                move |v, s| set(s, v.round() as i64),
            ),
            t!("settings.video.placebo_reason"),
        )
    }
}

fn fine_tuning_upscaling(s: &Settings) -> Section {
    let mut section = Section::new(t!("settings.video.section_ft_upscaling"));
    section.push(ft::enum_row(
        "video-ft-upscaler",
        t!("settings.video.ft_upscaler"),
        Some(t!("settings.video.ft_upscaler_desc")),
        &UPSCALERS,
        s.placebo_upscaler(),
        no_empty_name,
        Settings::set_placebo_upscaler,
    ));
    section.push(ft::enum_row(
        "video-ft-plane-upscaler",
        t!("settings.video.ft_plane_upscaler"),
        None,
        &UPSCALERS,
        s.placebo_plane_upscaler(),
        no_empty_name,
        Settings::set_placebo_plane_upscaler,
    ));
    section.push(ft::enum_row(
        "video-ft-downscaler",
        t!("settings.video.ft_downscaler"),
        None,
        &DOWNSCALERS,
        s.placebo_downscaler(),
        no_empty_name,
        Settings::set_placebo_downscaler,
    ));
    section.push(ft::enum_row(
        "video-ft-plane-downscaler",
        t!("settings.video.ft_plane_downscaler"),
        None,
        &DOWNSCALERS,
        s.placebo_plane_downscaler(),
        no_empty_name,
        Settings::set_placebo_plane_downscaler,
    ));
    section.push(ft::float_row(
        "video-ft-antiringing",
        t!("settings.video.ft_antiringing"),
        s.placebo_antiringing_strength(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_antiringing_strength,
    ));
    section
}

fn fine_tuning_deband(s: &Settings) -> Section {
    let mut section = Section::new(t!("settings.video.section_ft_deband"));
    section.push(ft::bool_row(
        "video-ft-deband",
        t!("settings.video.ft_deband"),
        Some(t!("settings.video.ft_deband_desc")),
        s.placebo_deband_enabled(),
        Settings::set_placebo_deband_enabled,
    ));
    section.push(ft::enum_row(
        "video-ft-deband-preset",
        t!("settings.video.ft_deband_preset"),
        None,
        &[("", PlaceboDebandPreset::None), ("default", PlaceboDebandPreset::Default)],
        s.placebo_deband_preset(),
        deband_preset_value_opt,
        Settings::set_placebo_deband_preset,
    ));
    section.push(ft::int_row(
        "video-ft-deband-iterations",
        t!("settings.video.ft_deband_iterations"),
        s.placebo_deband_iterations(),
        1,
        4,
        1,
        "",
        Settings::set_placebo_deband_iterations,
    ));
    section.push(ft::float_row(
        "video-ft-deband-threshold",
        t!("settings.video.ft_deband_threshold"),
        s.placebo_deband_threshold(),
        0.0,
        20.0,
        0.5,
        "",
        Settings::set_placebo_deband_threshold,
    ));
    section.push(ft::float_row(
        "video-ft-deband-radius",
        t!("settings.video.ft_deband_radius"),
        s.placebo_deband_radius(),
        1.0,
        64.0,
        1.0,
        "",
        Settings::set_placebo_deband_radius,
    ));
    section.push(ft::float_row(
        "video-ft-deband-grain",
        t!("settings.video.ft_deband_grain"),
        s.placebo_deband_grain(),
        0.0,
        64.0,
        1.0,
        "",
        Settings::set_placebo_deband_grain,
    ));
    section
}

fn fine_tuning_sigmoid(s: &Settings) -> Section {
    let mut section = Section::new(t!("settings.video.section_ft_sigmoid"));
    section.push(ft::bool_row(
        "video-ft-sigmoid",
        t!("settings.video.ft_sigmoid"),
        Some(t!("settings.video.ft_sigmoid_desc")),
        s.placebo_sigmoid_enabled(),
        Settings::set_placebo_sigmoid_enabled,
    ));
    section.push(ft::enum_row(
        "video-ft-sigmoid-preset",
        t!("settings.video.ft_sigmoid_preset"),
        None,
        &[("", PlaceboSigmoidPreset::None), ("default", PlaceboSigmoidPreset::Default)],
        s.placebo_sigmoid_preset(),
        sigmoid_preset_value_opt,
        Settings::set_placebo_sigmoid_preset,
    ));
    section.push(ft::float_row(
        "video-ft-sigmoid-center",
        t!("settings.video.ft_sigmoid_center"),
        s.placebo_sigmoid_center(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_sigmoid_center,
    ));
    section.push(ft::float_row(
        "video-ft-sigmoid-slope",
        t!("settings.video.ft_sigmoid_slope"),
        s.placebo_sigmoid_slope(),
        1.0,
        20.0,
        0.5,
        "",
        Settings::set_placebo_sigmoid_slope,
    ));
    section
}

fn fine_tuning_deinterlace(s: &Settings) -> Section {
    let mut section = Section::new(t!("settings.video.section_ft_deinterlace"));
    section.push(ft::bool_row(
        "video-ft-deinterlace",
        t!("settings.video.ft_deinterlace"),
        None,
        s.placebo_deinterlace_enabled(),
        Settings::set_placebo_deinterlace_enabled,
    ));
    section.push(ft::bool_row(
        "video-ft-deinterlace-skip-spatial",
        t!("settings.video.ft_deinterlace_skip_spatial"),
        None,
        s.placebo_deinterlace_skip_spatial(),
        Settings::set_placebo_deinterlace_skip_spatial,
    ));
    section.push(ft::enum_row(
        "video-ft-deinterlace-algo",
        t!("settings.video.ft_deinterlace_algo"),
        None,
        &DEINTERLACE_ALGOS,
        s.placebo_deinterlace_algorithm(),
        no_empty_name,
        Settings::set_placebo_deinterlace_algorithm,
    ));
    section
}

fn fine_tuning_color_adjustment(s: &Settings) -> Section {
    let mut section = Section::new(t!("settings.video.section_ft_color_adjustment"));
    section.push(ft::bool_row(
        "video-ft-color-adjustment",
        t!("settings.video.ft_color_adjustment"),
        None,
        s.placebo_color_adjustment_enabled(),
        Settings::set_placebo_color_adjustment_enabled,
    ));
    section.push(ft::enum_row(
        "video-ft-color-adjustment-preset",
        t!("settings.video.ft_color_adjustment_preset"),
        None,
        &[("", PlaceboColorAdjustmentPreset::None), ("neutral", PlaceboColorAdjustmentPreset::Neutral)],
        s.placebo_color_adjustment_preset(),
        color_adjustment_preset_value_opt,
        Settings::set_placebo_color_adjustment_preset,
    ));
    section.push(ft::float_row(
        "video-ft-brightness",
        t!("settings.video.ft_brightness"),
        s.placebo_color_adjustment_brightness(),
        -1.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_color_adjustment_brightness,
    ));
    section.push(ft::float_row(
        "video-ft-contrast",
        t!("settings.video.ft_contrast"),
        s.placebo_color_adjustment_contrast(),
        0.0,
        2.0,
        0.1,
        "",
        Settings::set_placebo_color_adjustment_contrast,
    ));
    section.push(ft::float_row(
        "video-ft-saturation",
        t!("settings.video.ft_saturation"),
        s.placebo_color_adjustment_saturation(),
        0.0,
        3.0,
        0.1,
        "",
        Settings::set_placebo_color_adjustment_saturation,
    ));
    section.push(ft::float_row(
        "video-ft-hue",
        t!("settings.video.ft_hue"),
        s.placebo_color_adjustment_hue(),
        -3.15,
        3.15,
        0.1,
        "",
        Settings::set_placebo_color_adjustment_hue,
    ));
    section.push(ft::float_row(
        "video-ft-gamma",
        t!("settings.video.ft_gamma"),
        s.placebo_color_adjustment_gamma(),
        0.0,
        3.0,
        0.1,
        "",
        Settings::set_placebo_color_adjustment_gamma,
    ));
    section.push(ft::float_row(
        "video-ft-temperature",
        t!("settings.video.ft_temperature"),
        s.placebo_color_adjustment_temperature(),
        -1.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_color_adjustment_temperature,
    ));
    section
}

fn fine_tuning_peak_detection(s: &Settings) -> Section {
    let mut section = Section::new(t!("settings.video.section_ft_peak_detection"));
    section.push(ft::bool_row(
        "video-ft-peak-detect",
        t!("settings.video.ft_peak_detect"),
        Some(t!("settings.video.ft_peak_detect_desc")),
        s.placebo_peak_detection_enabled(),
        Settings::set_placebo_peak_detection_enabled,
    ));
    section.push(ft::enum_row(
        "video-ft-peak-detect-preset",
        t!("settings.video.ft_peak_detect_preset"),
        None,
        &[
            ("", PlaceboPeakDetectionPreset::None),
            ("default", PlaceboPeakDetectionPreset::Default),
            ("high_quality", PlaceboPeakDetectionPreset::HighQuality),
        ],
        s.placebo_peak_detection_preset(),
        peak_detection_preset_value_opt,
        Settings::set_placebo_peak_detection_preset,
    ));
    section.push(ft::float_row(
        "video-ft-peak-smoothing",
        t!("settings.video.ft_peak_smoothing"),
        s.placebo_peak_smoothing_period(),
        0.0,
        100.0,
        1.0,
        "",
        Settings::set_placebo_peak_smoothing_period,
    ));
    section.push(ft::float_row(
        "video-ft-scene-threshold-low",
        t!("settings.video.ft_scene_threshold_low"),
        s.placebo_scene_threshold_low(),
        0.0,
        10.0,
        0.5,
        "",
        Settings::set_placebo_scene_threshold_low,
    ));
    section.push(ft::float_row(
        "video-ft-scene-threshold-high",
        t!("settings.video.ft_scene_threshold_high"),
        s.placebo_scene_threshold_high(),
        0.0,
        10.0,
        0.5,
        "",
        Settings::set_placebo_scene_threshold_high,
    ));
    section.push(ft::float_row(
        "video-ft-peak-percentile",
        t!("settings.video.ft_peak_percentile"),
        s.placebo_peak_percentile(),
        0.0,
        100.0,
        1.0,
        "",
        Settings::set_placebo_peak_percentile,
    ));
    section.push(ft::float_row(
        "video-ft-black-cutoff",
        t!("settings.video.ft_black_cutoff"),
        s.placebo_black_cutoff(),
        0.0,
        100.0,
        1.0,
        "",
        Settings::set_placebo_black_cutoff,
    ));
    section.push(ft::bool_row(
        "video-ft-allow-delayed-peak",
        t!("settings.video.ft_allow_delayed_peak"),
        None,
        s.placebo_allow_delayed_peak(),
        Settings::set_placebo_allow_delayed_peak,
    ));
    section
}

fn fine_tuning_color_mapping(s: &Settings) -> Section {
    let mut section = Section::new(t!("settings.video.section_ft_color_mapping"));
    section.push(ft::bool_row(
        "video-ft-color-map",
        t!("settings.video.ft_color_map"),
        Some(t!("settings.video.ft_color_map_desc")),
        s.placebo_color_mapping_enabled(),
        Settings::set_placebo_color_mapping_enabled,
    ));
    section.push(ft::enum_row(
        "video-ft-color-map-preset",
        t!("settings.video.ft_color_map_preset"),
        None,
        &[
            ("", PlaceboColorMappingPreset::None),
            ("default", PlaceboColorMappingPreset::Default),
            ("high_quality", PlaceboColorMappingPreset::HighQuality),
        ],
        s.placebo_color_mapping_preset(),
        color_mapping_preset_value_opt,
        Settings::set_placebo_color_mapping_preset,
    ));
    section.push(ft::enum_row(
        "video-ft-gamut-mapping",
        t!("settings.video.ft_gamut_mapping"),
        None,
        &GAMUTS,
        s.placebo_gamut_mapping_function(),
        no_empty_name,
        Settings::set_placebo_gamut_mapping_function,
    ));
    section.push(ft::float_row(
        "video-ft-perceptual-deadzone",
        t!("settings.video.ft_perceptual_deadzone"),
        s.placebo_perceptual_deadzone(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_perceptual_deadzone,
    ));
    section.push(ft::float_row(
        "video-ft-perceptual-strength",
        t!("settings.video.ft_perceptual_strength"),
        s.placebo_perceptual_strength(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_perceptual_strength,
    ));
    section.push(ft::float_row(
        "video-ft-colorimetric-gamma",
        t!("settings.video.ft_colorimetric_gamma"),
        s.placebo_colorimetric_gamma(),
        0.0,
        4.0,
        0.1,
        "",
        Settings::set_placebo_colorimetric_gamma,
    ));
    section.push(ft::float_row(
        "video-ft-softclip-knee",
        t!("settings.video.ft_softclip_knee"),
        s.placebo_softclip_knee(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_softclip_knee,
    ));
    section.push(ft::float_row(
        "video-ft-softclip-desat",
        t!("settings.video.ft_softclip_desat"),
        s.placebo_softclip_desat(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_softclip_desat,
    ));
    section.push(ft::int_row(
        "video-ft-lut3d-size-i",
        t!("settings.video.ft_lut3d_size_i"),
        s.placebo_lut3d_size_i(),
        2,
        64,
        2,
        "",
        Settings::set_placebo_lut3d_size_i,
    ));
    section.push(ft::int_row(
        "video-ft-lut3d-size-c",
        t!("settings.video.ft_lut3d_size_c"),
        s.placebo_lut3d_size_c(),
        2,
        64,
        2,
        "",
        Settings::set_placebo_lut3d_size_c,
    ));
    section.push(ft::int_row(
        "video-ft-lut3d-size-h",
        t!("settings.video.ft_lut3d_size_h"),
        s.placebo_lut3d_size_h(),
        16,
        512,
        16,
        "",
        Settings::set_placebo_lut3d_size_h,
    ));
    section.push(ft::bool_row(
        "video-ft-lut3d-tricubic",
        t!("settings.video.ft_lut3d_tricubic"),
        None,
        s.placebo_lut3d_tricubic_enabled(),
        Settings::set_placebo_lut3d_tricubic_enabled,
    ));
    section.push(ft::bool_row(
        "video-ft-gamut-expansion",
        t!("settings.video.ft_gamut_expansion"),
        None,
        s.placebo_gamut_expansion_enabled(),
        Settings::set_placebo_gamut_expansion_enabled,
    ));
    section
}

fn fine_tuning_tone_mapping(s: &Settings) -> Section {
    let mut section = Section::new(t!("settings.video.section_ft_tone_mapping"));
    section.push(ft::enum_row(
        "video-ft-tone-mapping",
        t!("settings.video.ft_tone_mapping"),
        None,
        &TONES,
        s.placebo_tone_mapping_function(),
        no_empty_name,
        Settings::set_placebo_tone_mapping_function,
    ));
    section.push(ft::float_row(
        "video-ft-knee-adaptation",
        t!("settings.video.ft_knee_adaptation"),
        s.placebo_knee_adaptation(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_knee_adaptation,
    ));
    section.push(ft::float_row(
        "video-ft-knee-minimum",
        t!("settings.video.ft_knee_minimum"),
        s.placebo_knee_minimum(),
        0.0,
        0.5,
        0.025,
        "",
        Settings::set_placebo_knee_minimum,
    ));
    section.push(ft::float_row(
        "video-ft-knee-maximum",
        t!("settings.video.ft_knee_maximum"),
        s.placebo_knee_maximum(),
        0.5,
        1.0,
        0.025,
        "",
        Settings::set_placebo_knee_maximum,
    ));
    section.push(ft::float_row(
        "video-ft-knee-default",
        t!("settings.video.ft_knee_default"),
        s.placebo_knee_default(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_knee_default,
    ));
    section.push(ft::float_row(
        "video-ft-knee-offset",
        t!("settings.video.ft_knee_offset"),
        s.placebo_knee_offset(),
        0.0,
        2.0,
        0.05,
        "",
        Settings::set_placebo_knee_offset,
    ));
    section.push(ft::float_row(
        "video-ft-slope-tuning",
        t!("settings.video.ft_slope_tuning"),
        s.placebo_slope_tuning(),
        0.0,
        10.0,
        0.1,
        "",
        Settings::set_placebo_slope_tuning,
    ));
    section.push(ft::float_row(
        "video-ft-slope-offset",
        t!("settings.video.ft_slope_offset"),
        s.placebo_slope_offset(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_slope_offset,
    ));
    section.push(ft::float_row(
        "video-ft-spline-contrast",
        t!("settings.video.ft_spline_contrast"),
        s.placebo_spline_contrast(),
        0.0,
        1.5,
        0.05,
        "",
        Settings::set_placebo_spline_contrast,
    ));
    section.push(ft::float_row(
        "video-ft-reinhard-contrast",
        t!("settings.video.ft_reinhard_contrast"),
        s.placebo_reinhard_contrast(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_reinhard_contrast,
    ));
    section.push(ft::float_row(
        "video-ft-linear-knee",
        t!("settings.video.ft_linear_knee"),
        s.placebo_linear_knee(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_linear_knee,
    ));
    section.push(ft::float_row(
        "video-ft-exposure",
        t!("settings.video.ft_exposure"),
        s.placebo_exposure(),
        0.0,
        10.0,
        0.1,
        "",
        Settings::set_placebo_exposure,
    ));
    section.push(ft::bool_row(
        "video-ft-inverse-tone-mapping",
        t!("settings.video.ft_inverse_tone_mapping"),
        Some(t!("settings.video.ft_inverse_tone_mapping_desc")),
        s.placebo_inverse_tone_mapping_enabled(),
        Settings::set_placebo_inverse_tone_mapping_enabled,
    ));
    section.push(ft::enum_row(
        "video-ft-tone-metadata",
        t!("settings.video.ft_tone_metadata"),
        None,
        &TONE_METADATA,
        s.placebo_tone_mapping_metadata(),
        no_empty_name,
        Settings::set_placebo_tone_mapping_metadata,
    ));
    section.push(ft::int_row(
        "video-ft-tone-lut-size",
        t!("settings.video.ft_tone_lut_size"),
        s.placebo_tone_lut_size(),
        16,
        1024,
        16,
        "",
        Settings::set_placebo_tone_lut_size,
    ));
    section.push(ft::float_row(
        "video-ft-contrast-recovery",
        t!("settings.video.ft_contrast_recovery"),
        s.placebo_contrast_recovery(),
        0.0,
        1.0,
        0.05,
        "",
        Settings::set_placebo_contrast_recovery,
    ));
    section.push(ft::float_row(
        "video-ft-contrast-smoothness",
        t!("settings.video.ft_contrast_smoothness"),
        s.placebo_contrast_smoothness(),
        0.0,
        20.0,
        0.5,
        "",
        Settings::set_placebo_contrast_smoothness,
    ));
    section
}

fn deband_preset_value_opt(p: PlaceboDebandPreset) -> Option<&'static str> {
    match p {
        PlaceboDebandPreset::None => Some(""), // leerer String = Key entfernt (C++-Semantik)
        PlaceboDebandPreset::Default => Some("default"),
    }
}

fn sigmoid_preset_value_opt(p: PlaceboSigmoidPreset) -> Option<&'static str> {
    match p {
        PlaceboSigmoidPreset::None => Some(""),
        PlaceboSigmoidPreset::Default => Some("default"),
    }
}

fn color_adjustment_preset_value_opt(p: PlaceboColorAdjustmentPreset) -> Option<&'static str> {
    match p {
        PlaceboColorAdjustmentPreset::None => Some(""),
        PlaceboColorAdjustmentPreset::Neutral => Some("neutral"),
    }
}

fn peak_detection_preset_value_opt(p: PlaceboPeakDetectionPreset) -> Option<&'static str> {
    match p {
        PlaceboPeakDetectionPreset::None => Some(""),
        PlaceboPeakDetectionPreset::Default => Some("default"),
        PlaceboPeakDetectionPreset::HighQuality => Some("high_quality"),
    }
}

fn color_mapping_preset_value_opt(p: PlaceboColorMappingPreset) -> Option<&'static str> {
    match p {
        PlaceboColorMappingPreset::None => Some(""),
        PlaceboColorMappingPreset::Default => Some("default"),
        PlaceboColorMappingPreset::HighQuality => Some("high_quality"),
    }
}

// ---------------------------------------------------------------------------
// Mapping-Helfer (Enum → INI-String)
// ---------------------------------------------------------------------------

fn window_type_value(t: WindowType) -> &'static str {
    match t {
        WindowType::SelectedResolution => "Selected Resolution",
        WindowType::CustomResolution => "Custom Resolution",
        WindowType::AdjustableResolution => "Adjust Manually",
        WindowType::Fullscreen => "Fullscreen",
        WindowType::Zoom => "Zoom",
        WindowType::Stretch => "Stretch",
    }
}

fn decoder_value(d: Decoder) -> &'static str {
    match d {
        Decoder::Ffmpeg => "ffmpeg",
        Decoder::Pi => "pi",
    }
}

fn preset_value(p: PlaceboPreset) -> &'static str {
    match p {
        PlaceboPreset::Fast => "fast",
        PlaceboPreset::Default => "default",
        PlaceboPreset::HighQuality => "high_quality",
        PlaceboPreset::HighQualitySpatial => "high_quality_spatial",
        PlaceboPreset::HighQualityAdvancedSpatial => "high_quality_advanced_spatial",
        PlaceboPreset::Custom => "custom",
    }
}

fn frame_mixer_value(m: PlaceboFrameMixer) -> &'static str {
    match m {
        PlaceboFrameMixer::None => "none",
        PlaceboFrameMixer::Oversample => "oversample",
        PlaceboFrameMixer::Hermite => "hermite",
        PlaceboFrameMixer::Linear => "linear",
        PlaceboFrameMixer::Cubic => "cubic",
    }
}

/// Focus-Handle pro Text-Row (aus dem Seiten-Zustand).
fn focus_for(cx: &mut gpui::Context<AppShell>, name: &str) -> gpui::FocusHandle {
    use super::SettingsUiState;
    let state = cx.global_mut::<SettingsUiState>();
    match name {
        "video-custom-width" => state.custom_width_focus.clone(),
        "video-custom-height" => state.custom_height_focus.clone(),
        "video-nv-vsr-sdk-path" => state.vsr_path_focus.clone(),
        _ => state.search_focus.clone(),
    }
}

/// Extra: «Axolot usa: NVIDIA GeForce RTX 5070 Ti (driver 621.40). Sin usar: AMD Radeon…».
fn gpu_en_uso(r: &chiaki_nvidia::resumen::Resumen) -> String {
    let Some(g) = &r.gpu else {
        return t!("settings.video.gpu_ninguna").to_owned();
    };
    let mut texto = t!("settings.video.gpu_en_uso", gpu = g.nombre, driver = g.driver());
    if !r.otras.is_empty() {
        let otras: Vec<&str> = r.otras.iter().map(|o| o.nombre.as_str()).collect();
        texto.push(' ');
        texto.push_str(&t!("settings.video.gpu_otras", gpus = otras.join(", ")));
    }
    texto
}

/// Extra: qué pasa con RTX Video en esta PC y por qué.
fn estado_rtx(r: &chiaki_nvidia::resumen::Resumen) -> String {
    match &r.gpu {
        None => t!("settings.video.rtx_status_no_nvidia", gpu = "—"),
        Some(g) if !g.es_nvidia() => t!("settings.video.rtx_status_no_nvidia", gpu = g.nombre),
        Some(_) if r.rtx_vsr() && r.vsr_actua == Some(false) => {
            t!("settings.video.rtx_status_nvidia_app").to_owned()
        }
        Some(_) if r.rtx_vsr() && r.rtx_hdr() => t!("settings.video.rtx_status_ready").to_owned(),
        Some(g) if r.rtx_vsr() => t!("settings.video.rtx_status_no_hdr", driver = g.driver()),
        Some(g) => t!("settings.video.rtx_status_old_driver", driver = g.driver()),
    }
}

/// Extra: si AMD VideoSR puede funcionar (solo cuando la GPU en uso es Radeon).
/// Extra: estado de la superresolución de Intel (y hasta qué tamaño de video actúa aquí).
fn estado_intel(r: &chiaki_nvidia::resumen::Resumen) -> String {
    match (&r.gpu, r.intel_hasta) {
        (Some(_), Some((w, h))) if r.intel_vsr() => {
            t!("settings.video.intel_status_ready", tam = format!("{w}×{h}"))
        }
        (Some(_), _) if r.es_intel() => t!("settings.video.intel_status_nada").to_owned(),
        (Some(g), _) => t!("settings.video.intel_status_no_intel", gpu = g.nombre),
        (None, _) => t!("settings.video.intel_status_no_intel", gpu = "—"),
    }
}

fn estado_amd(r: &chiaki_nvidia::resumen::Resumen) -> String {
    match &r.gpu {
        Some(g) if g.es_amd() => t!("settings.video.amd_status_ready").to_owned(),
        Some(g) => t!("settings.video.amd_status_no_amd", gpu = g.nombre),
        None => t!("settings.video.amd_status_no_amd", gpu = "—"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_settings() -> Settings {
        let base = std::env::temp_dir().join(format!(
            "chiaki-ui-settings-video-test-{}-{}",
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

    /// Die UI-Wertetabellen müssen exakt die INI-Namen der Settings-Setter
    /// schreiben (Roundtrip über `placebo_values()`).
    #[test]
    fn placebo_name_tables_match_settings_ini_names() {
        let mut s = test_settings();

        for (name, value) in UPSCALERS {
            s.set_placebo_upscaler(value);
            assert_eq!(s.placebo_values().get("upscaler"), Some(&name.to_string()));
        }
        for (name, value) in UPSCALERS {
            s.set_placebo_plane_upscaler(value);
            assert_eq!(s.placebo_values().get("plane_upscaler"), Some(&name.to_string()));
        }
        for (name, value) in DOWNSCALERS {
            s.set_placebo_downscaler(value);
            assert_eq!(s.placebo_values().get("downscaler"), Some(&name.to_string()));
        }
        for (name, value) in DOWNSCALERS {
            s.set_placebo_plane_downscaler(value);
            assert_eq!(s.placebo_values().get("plane_downscaler"), Some(&name.to_string()));
        }
        for (name, value) in GAMUTS {
            s.set_placebo_gamut_mapping_function(value);
            assert_eq!(s.placebo_values().get("gamut_mapping"), Some(&name.to_string()));
        }
        for (name, value) in TONES {
            s.set_placebo_tone_mapping_function(value);
            assert_eq!(s.placebo_values().get("tone_mapping"), Some(&name.to_string()));
        }
        for (name, value) in TONE_METADATA {
            s.set_placebo_tone_mapping_metadata(value);
            assert_eq!(s.placebo_values().get("tone_map_metadata"), Some(&name.to_string()));
        }
        for (name, value) in DEINTERLACE_ALGOS {
            s.set_placebo_deinterlace_algorithm(value);
            assert_eq!(s.placebo_values().get("deinterlace_algo"), Some(&name.to_string()));
        }
    }

    /// Presets mit C++-""-Semantik: „None“ entfernt den Key.
    #[test]
    fn empty_preset_semantics() {
        let mut s = test_settings();
        s.set_placebo_deband_preset(PlaceboDebandPreset::Default);
        assert_eq!(s.placebo_values().get("deband_preset"), Some(&"default".to_string()));
        s.set_placebo_deband_preset(PlaceboDebandPreset::None);
        assert!(!s.placebo_values().contains_key("deband_preset"));

        s.set_placebo_sigmoid_preset(PlaceboSigmoidPreset::Default);
        assert_eq!(s.placebo_values().get("sigmoid_preset"), Some(&"default".to_string()));
        s.set_placebo_sigmoid_preset(PlaceboSigmoidPreset::None);
        assert!(!s.placebo_values().contains_key("sigmoid_preset"));

        s.set_placebo_color_adjustment_preset(PlaceboColorAdjustmentPreset::Neutral);
        assert_eq!(
            s.placebo_values().get("color_adjustment_preset"),
            Some(&"neutral".to_string())
        );
        s.set_placebo_color_adjustment_preset(PlaceboColorAdjustmentPreset::None);
        assert!(!s.placebo_values().contains_key("color_adjustment_preset"));

        s.set_placebo_peak_detection_preset(PlaceboPeakDetectionPreset::HighQuality);
        assert_eq!(
            s.placebo_values().get("peak_detect_preset"),
            Some(&"high_quality".to_string())
        );
        s.set_placebo_peak_detection_preset(PlaceboPeakDetectionPreset::None);
        assert!(!s.placebo_values().contains_key("peak_detect_preset"));

        s.set_placebo_color_mapping_preset(PlaceboColorMappingPreset::HighQuality);
        assert_eq!(
            s.placebo_values().get("color_map_preset"),
            Some(&"high_quality".to_string())
        );
        s.set_placebo_color_mapping_preset(PlaceboColorMappingPreset::None);
        assert!(!s.placebo_values().contains_key("color_map_preset"));
    }
}
